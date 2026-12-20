//! A section of today filled by a skill (AGT-9; TPL-3 in
//! docs/epics/done/daily-template.md): a template names a skill as it names a
//! tool, and the agent writes the section with the same loop, tools and
//! scope as its answers in threads (`Agent::ask`).
//!
//! What it is asked is the section's text in the template, with the
//! skill's instructions; without text of mine, the skill's instructions
//! are the request. The first, `yesterday`, summarises my last day with a
//! log: that day is read through `read_day`, checked by the run's scope as
//! any call of the model's is, and given to the model with the request,
//! so the summary needs no tool round; text of mine there takes the
//! skill's place (a prompt of my own). The model is offered everything
//! that is on, for a request that wants more.
//!
//! Like every tool that fills a section it writes only the section's
//! body: the runner puts it in its section and nowhere else. A line that
//! would read as a marker is set in by a space, so it can't split the day.

use std::sync::{Arc, Weak};

use async_trait::async_trait;
use chrono::NaiveDate;
use serde_json::json;
use todayd_core::{
    daylog,
    skills::{IDLE, Skill, YESTERDAY, day_to_summarise},
    tools::{Context, Fill, FillError, FillInput, Sink},
};

use super::{
    Agent, Progress, Ready,
    model::{self, Ask},
    skills, tools,
};
use crate::server::PodJournal;

/// How much of a step's text is held back before it shows: a short aside
/// before a tool call ("Let me look at Friday") isn't part of the section,
/// and what is pushed can't be taken back.
const HOLD: usize = 200;

/// A skill's section, written by the pod's agent.
pub struct SkillSection {
    agent: Arc<Agent>,
    /// The journal it is written in; weak, since the journal's runner holds
    /// this.
    journal: Weak<PodJournal>,
    skill: &'static Skill,
}

impl SkillSection {
    pub fn new(agent: Arc<Agent>, journal: Weak<PodJournal>, skill: &'static Skill) -> Self {
        Self { agent, journal, skill }
    }
}

/// Runs blocking work off the runtime's threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, FillError> {
    tokio::task::spawn_blocking(work).await.map_err(|e| FillError::Failed(e.to_string()))
}

/// What the section asks: my text in the template, with the skill's
/// instructions after it, or those alone. For `yesterday`, text of mine
/// takes the instructions' place.
fn asked(skill: &Skill, mine: &str) -> String {
    if mine.is_empty() {
        skill.body.clone()
    } else if skill.name == YESTERDAY {
        mine.to_owned()
    } else {
        format!("{mine}\n\nDo it as your {} skill says:\n{}", skill.name, skill.body)
    }
}

#[async_trait]
impl Fill for SkillSection {
    fn name(&self) -> &'static str {
        &self.skill.name
    }

    fn title(&self) -> &'static str {
        &self.skill.title
    }

    fn uses_template_text(&self) -> bool {
        true
    }

    fn idle(&self) -> Option<std::time::Duration> {
        Some(IDLE)
    }

    async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        let journal = self.journal.upgrade().ok_or_else(|| FillError::Failed("The journal was closed".into()))?;
        let agent = self.agent.clone();
        let ready = blocking(move || agent.ready()).await?.map_err(|e| FillError::Failed(e.to_string()))?;
        let ready = ready.ok_or_else(|| FillError::Config("Add your agent's key in settings, under Agent".into()))?.in_journal(journal.journal.root()).connected(&journal);
        if !ready.skills.iter().any(|s| s.name == self.skill.name) {
            // Off itself, or waiting for a tool that is (a research without the web).
            let off: Vec<String> = skills::all().iter().filter(|s| !ready.skills.iter().any(|on| on.name == s.name)).map(|s| s.name.clone()).collect();
            return Err(FillError::Config(match skills::needs(self.skill, &off) {
                Some(tool) => format!("Turn on \"{}\" in settings, under Agent: the skill \"{}\" needs it", tool.title, self.skill.title),
                None => format!("Turn on the skill \"{}\" in settings, under Agent", self.skill.title),
            }));
        }
        let today = NaiveDate::parse_from_str(&input.date, "%Y-%m-%d").map_err(|_| FillError::Failed(format!("{} isn't a day", input.date)))?;
        let mine = input.template_body.trim();
        let summary = self.skill.name == YESTERDAY;
        if !summary && mine.is_empty() {
            return Err(FillError::Config("Write what to ask under the section's heading in the template".into()));
        }
        let mut prompt = asked(self.skill, mine);
        if let Some(lines) = input.max_lines {
            prompt.push_str(&format!("\n\nThe section shows {lines} lines: write no more than that."));
        }

        let found = if summary {
            let (journal, date) = (journal.clone(), input.date.clone());
            blocking(move || day_to_summarise(&journal.journal, &date)).await?.map_err(|e| FillError::Failed(e.message))?
        } else {
            None
        };
        // Nothing to summarise: the section stays empty, unless my own
        // prompt asks for something else.
        if summary && found.is_none() && mine.is_empty() {
            return Ok(());
        }
        let recalled = {
            let (journal, ready) = (journal.clone(), ready.clone());
            blocking(move || super::memory::recalled(&journal, &ready)).await?.map_err(|e| FillError::Failed(e.to_string()))?
        };
        let scope = tools::Scope::new(journal, today, ready.skills.clone(), None).with_web(self.agent.online()).with_reader(self.agent.clone());
        let last = match found {
            None => None,
            Some(date) => match scope.check("read_day", &json!({ "date": date })) {
                Ok(call) => match scope.run(call).await {
                    (text, false) => Some((date, text)),
                    (why, true) => return Err(FillError::Failed(why)),
                },
                Err(why) if mine.is_empty() => return Err(FillError::Failed(why)),
                Err(_) => None,
            },
        };

        let system = character(&ready, &input.section_id);
        let context = [recalled];
        let ask_text = request(&ready.id, today, &input.now, last.as_ref().map(|(d, t)| (d.as_str(), t.as_str())), &prompt);
        let definitions = scope.definitions();
        let ask = Ask { system: &system, context: &context, messages: model::messages(&[model::Turn { agent: false, text: ask_text }]), tools: &definitions, max_tokens: 4_000, effort: "medium", answer_now: false, long_cache: false, once: false };
        let mut shown = Shown::default();
        let answer = self
            .agent
            .ask(
                &ready,
                &format!("section {}", input.section_id),
                ask,
                |progress| match progress {
                    Progress::Text(text) => shown.text(text, out),
                    Progress::Tool(_) | Progress::Restart => shown.step(),
                    Progress::Thinking(_) => {}
                },
                &scope,
            )
            .await
            .map_err(|failure| FillError::Failed(failure.0))?;
        shown.end(&answer, out);
        Ok(())
    }
}

/// What has been pushed of the text the model writes, step by step: each
/// step (a response; tools run between them) starts its text anew, and
/// the answer is the last step's.
#[derive(Default)]
struct Shown {
    /// The current step's text as last seen.
    seen: String,
    /// How much of the current step's safe text (`safe`) has been pushed.
    pushed: usize,
    /// Whether an earlier step pushed text: the next is set apart from it.
    before: bool,
}

impl Shown {
    fn text(&mut self, so_far: &str, out: &mut Sink) {
        if !so_far.starts_with(&self.seen) {
            self.step();
        }
        so_far.clone_into(&mut self.seen);
        let safe = safe(so_far);
        if self.pushed > 0 || safe.len() >= HOLD {
            self.push(&safe, out);
        }
    }

    /// A tool is called: the next text is a new step.
    fn step(&mut self) {
        self.before |= self.pushed > 0;
        self.seen.clear();
        self.pushed = 0;
    }

    /// The answer, whole: the rest of it.
    fn end(&mut self, answer: &str, out: &mut Sink) {
        let whole = if answer.ends_with('\n') { safe(answer) } else { safe(&format!("{answer}\n")) };
        self.push(&whole, out);
    }

    fn push(&mut self, safe: &str, out: &mut Sink) {
        if safe.len() <= self.pushed {
            return;
        }
        if self.pushed == 0 && self.before {
            out.push("\n\n");
        }
        out.push(&safe[self.pushed..]);
        self.pushed = safe.len();
    }
}

/// The part of `text` safe to show in a section: its whole lines, those
/// that would read as a marker set in by a space, and its last line unless
/// it starts with `<` (it may become one). It only grows as `text` does.
fn safe(text: &str) -> String {
    let (whole, last) = text.rfind('\n').map_or(("", text), |i| text.split_at(i + 1));
    let mut shown = String::with_capacity(text.len() + 1);
    for line in whole.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare.starts_with("<!--") || daylog::is_marker(bare) {
            shown.push(' ');
        }
        shown.push_str(line);
    }
    if !last.starts_with('<') {
        shown.push_str(last);
    }
    shown
}

#[cfg(test)]
pub(crate) fn character_for_test(ready: &Ready, section: &str) -> String {
    character(ready, section)
}

/// The system prompt of a section's run: the agent's voice, what a section
/// is, and the same rules as its answers.
fn character(ready: &Ready, section: &str) -> String {
    let name = &ready.name;
    let reach = super::answers::rules(ready, false, " or what this section is for");
    let skills = if ready.skills.is_empty() {
        "You have no skills turned on: you see only what I give you below.".to_owned()
    } else {
        format!(
            "Beyond what I give you below, you have these skills, each with tools to reach more of my journal or beyond it; read a skill's instructions with read_skill before you first use it:\n{}",
            skills::listed(&ready.skills)
        )
    };
    let flavor = super::character_of(ready, false);
    format!(
        "You are {name}, a friend who lives in my journal. I write my day in it as a log of short entries. At the top of each day, above the log, are a few sections; you write one of them, `{section}`, from the instructions I gave it. Nobody is talking to you in a thread: what you write becomes the section's text as it is, so write only that.\n\
         \n\
         Write markdown that reads well at a glance: no heading (the section has one), no greeting or sign-off, and no words about the task itself (\"Here's your summary\"). Speak to me as \"you\", in your own warm voice, briefly, in the language I write my journal in. If you use a tool, call it before you write anything. Your words appear in my journal as you write them.{flavor}\n\
         \n\
         {skills}\n\
         \n\
         {links}\n\
         \n\
         {reach}",
        links = super::answers::LINKS
    )
}

/// The request: when it is, the day to summarise as `read_day` gave it,
/// and the section's prompt.
fn request(id: &str, today: NaiveDate, now: &str, last: Option<(&str, &str)>, prompt: &str) -> String {
    let when = today.format("%A, %B %-d, %Y");
    let day = match last {
        Some((date, text)) => {
            let words = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_or(date.to_owned(), |d| d.format("%A, %B %-d").to_string());
            format!(
                "My last day with a log before today was {words}. Here it is, its markdown file as read_day gave it: `<!-- entry HH:MM -->` opens an entry of mine, `<!-- reply HH:MM -->` a reply in its thread, `by <id>` names who wrote one (`by {id}` is you, with the name you had then), and `<!-- section … -->` opens a section.\n<day date=\"{date}\">\n{text}\n</day>\n\n"
            )
        }
        None => String::new(),
    };
    format!("Today is {when}; it's {now}, and today is just starting.\n\n{day}The section's instructions:\n{prompt}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    /// Pushes through `Shown` and gives back what was pushed.
    fn pushed(steps: &[&[&str]], answer: &str) -> String {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut out = Sink::new(tx);
        let mut shown = Shown::default();
        for (n, step) in steps.iter().enumerate() {
            if n > 0 {
                shown.step();
            }
            for so_far in *step {
                shown.text(so_far, &mut out);
            }
        }
        shown.end(answer, &mut out);
        drop(out);
        let mut all = String::new();
        while let Ok(text) = rx.try_recv() {
            all.push_str(&text);
        }
        all
    }

    #[test]
    fn a_short_aside_before_a_tool_is_never_shown() {
        let long = "- You finished the agent epic's sixth story and tried it on the phone.\n- The pod was redeployed twice; the second time the search index was built on the first question.\n- You left the friend";
        assert_eq!(pushed(&[&["Let me", "Let me look at Friday."], &["- You", long]], &format!("{long} mode open.")), format!("{long} mode open.\n"));
    }

    #[test]
    fn markers_are_set_in_and_a_line_that_may_become_one_waits() {
        let text = "x".repeat(HOLD) + "\n<!-- entry 09:00 -->\nafter\n<";
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut out = Sink::new(tx);
        let mut shown = Shown::default();
        shown.text(&text, &mut out);
        let mut first = String::new();
        while let Ok(t) = rx.try_recv() {
            first.push_str(&t);
        }
        assert_eq!(first, "x".repeat(HOLD) + "\n <!-- entry 09:00 -->\nafter\n");
        shown.end(&(text.clone() + "!-- section x -->"), &mut out);
        assert_eq!(rx.try_recv().unwrap(), " <!-- section x -->\n");
    }

    #[test]
    fn text_shown_before_a_tool_is_set_apart_from_the_answer() {
        let aside = "y".repeat(HOLD);
        assert_eq!(pushed(&[&[&aside], &["The answer."]], "The answer."), format!("{aside}\n\nThe answer.\n"));
    }

    #[test]
    fn the_request_holds_the_day_and_the_prompt() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        let text = request("a1", today, "07:02", Some(("2026-11-06", "<!-- entry 09:00 -->\nshipped it\n")), "Summarise it.");
        assert!(text.starts_with("Today is Monday, November 9, 2026; it's 07:02"), "{text}");
        assert!(text.contains("Friday, November 6") && text.contains("<day date=\"2026-11-06\">\n<!-- entry 09:00 -->\nshipped it\n"), "{text}");
        assert!(text.ends_with("The section's instructions:\nSummarise it."));
    }
}
