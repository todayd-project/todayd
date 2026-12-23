//! The template's tools (docs/areas/templates.md, "The agent and my
//! template"): the agent reads my active daily template and what a section
//! can name, and drafts a change to it, which I approve or reject in the
//! template's editor.
//!
//! A template shapes every day to come, so nothing here writes it: a draft
//! is kept as a suggestion beside the file (`.todayd/conflicts/`, as an
//! edit to my own text is), my text against the agent's, and the template
//! changes only when I approve it there. A draft is checked first as the
//! editor checks what I type (`template::check`): one with a problem goes
//! back to the model to correct, never to me. A new draft takes an
//! earlier one's place. Not a step of a workflow: it always waits for me
//! in its own place. It reaches the active template only, and no secret: a
//! section names `calendar`, never its addresses.

use std::io;

use serde_json::{Value, json};
use todayd_core::{
    merge::{self, Conflict, Conflicts},
    requests, settings, skills, template,
    tools::{self as core_tools, inputs},
};

use super::{Bounds, Checked, Lands, Tool, fields, object, text};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// The link the agent gives to the template's editor (the app's
/// `TEMPLATE_LINK`), as `workflows::MANAGE` is to the Workflows view.
pub const LINK: &str = "[my template](todayd:template)";
/// The most text a template drafted may be.
const MAX_TEXT: usize = 16_000;
const WRITER: &str = "agent";

pub struct ReadTemplate;
pub struct ProposeTemplateChange;

#[derive(Debug)]
pub struct ReadCall;

#[derive(Debug, PartialEq, Eq)]
pub struct ProposeCall {
    /// The whole template as it should be.
    text: String,
    /// Who drafts it: the agent's id and name.
    id: String,
    name: String,
}

impl Tool for ReadTemplate {
    fn name(&self) -> &'static str {
        "read_template"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads my active daily template, the sections at the top of each new day, as its markdown file, and lists what a section can name (each tool and skill, with its inputs). Read only."
    }

    fn input(&self) -> Value {
        object(json!({}), &[])
    }

    fn check(&self, input: &Value, _bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        fields(input, &[], self.name())?;
        Ok(Box::new(ReadCall))
    }
}

impl Tool for ProposeTemplateChange {
    fn name(&self) -> &'static str {
        "propose_template_change"
    }
    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn description(&self) -> &'static str {
        "Drafts a change to my active daily template: give the whole template as it should be. Nothing changes until I approve the draft in the template's editor. Read the template first with read_template."
    }

    fn input(&self) -> Value {
        object(json!({ "text": { "type": "string", "description": "The whole template's markdown as it should be, every section, changed and unchanged." } }), &["text"])
    }

    /// In a thread I asked in: the draft is mine to ask for.
    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let wanted = text(fields(input, &["text"], self.name())?, "text").ok_or("propose_template_change takes text, the whole template")?;
        if wanted.trim().is_empty() {
            return Err("text is the whole template as it should be: it can't be empty".into());
        }
        if wanted.len() > MAX_TEXT {
            return Err(format!("A template is short: at most {MAX_TEXT} characters"));
        }
        let (id, name) = drafter(bounds, self.name())?;
        let mut text = wanted.replace("\r\n", "\n");
        if !text.ends_with('\n') {
            text.push('\n');
        }
        Ok(Box::new(ProposeCall { text, id, name }))
    }
}

/// The active template's name and its file's path in the journal.
fn active(journal: &PodJournal) -> Option<(String, String)> {
    let name = settings::read(journal.journal.root()).template?;
    let path = format!("{}/{name}.md", template::DIR);
    Some((name, path))
}

const NONE_ACTIVE: &str = "No template is active in this journal: I pick one in settings, under Day, and then you can change it.";

/// What a section can name, with its inputs, for the model.
fn names() -> String {
    let mut listed = String::new();
    for (name, title, skill) in core_tools::names() {
        let Some(tool) = core_tools::find(name) else { continue };
        let takes: Vec<String> = inputs::of(&*tool).iter().map(|i| format!("{} ({})", i.key, i.help)).collect();
        let what = if skill {
            let when = skills::skill(name).map_or("", |s| s.description.as_str());
            format!("skill, written by you each day: {when} The text under the section's heading is what it is asked")
        } else {
            "tool, no model".to_owned()
        };
        listed.push_str(&format!("- {name} (\"{title}\"; {what}). Inputs: {}\n", takes.join("; ")));
    }
    listed
}

impl Checked for ReadCall {
    fn label(&self) -> String {
        "read the daily template".into()
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let Some((name, path)) = active(journal) else { return Ok(NONE_ACTIVE.into()) };
        let Some((bytes, _)) = journal.store.read(&path)? else { return Ok(format!("The active template, {name}, has no file: I pick one again in settings.")) };
        let waiting = merge::pending(journal.journal.root(), &path)?.iter().filter(|(_, c)| c.by.is_some()).count();
        let waiting = if waiting > 0 { "\nA change you drafted waits for my approval there: a new draft takes its place.\n" } else { "" };
        Ok(format!(
            "<template name=\"{name}\">\n{}</template>\n{waiting}\nWhat a section can name, as plugin=<name> on its marker, its inputs right after as key=value with no spaces:\n{}- nothing: a heading I write under, with the text below it as the day's starting text.\n\nAt most {} sections. Each id is its own, lowercase letters, digits and hyphens; keep a section's id when you rename or move it, as the id carries its content from day to day. Colours: {}.",
            String::from_utf8_lossy(&bytes),
            names(),
            template::MAX_SECTIONS,
            template::COLORS.join(", "),
        ))
    }
}

impl Checked for ProposeCall {
    fn label(&self) -> String {
        "drafted a change to the daily template".into()
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        self.run_content(journal).map(|result| match result {
            Ok(Value::String(text)) => text,
            Ok(other) => other.to_string(),
            Err(why) => why,
        })
    }

    fn run_content(&self, journal: &PodJournal) -> io::Result<Result<Value, String>> {
        let Some((_, path)) = active(journal) else { return Ok(Err(NONE_ACTIVE.into())) };
        let Some((bytes, _)) = journal.store.read(&path)? else { return Ok(Err("The active template has no file: I pick one again in settings.".into())) };
        let now = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        if now == self.text {
            return Ok(Err("That is the template as it is: nothing to change.".into()));
        }
        let problems = template::check(&self.text);
        if !problems.is_empty() {
            let listed: String = problems.iter().map(|p| format!("- line {}: {}\n", p.line, p.message)).collect();
            return Ok(Err(format!("The draft has problems, so it wasn't kept. Correct them and call propose_template_change again:\n{listed}")));
        }
        let kept = String::from_utf8_lossy(&bytes).into_owned();
        let other = if kept.contains("\r\n") { self.text.replace('\n', "\r\n") } else { self.text.clone() };
        keep_draft(journal, &path, kept, other, &self.id, &self.name)?;
        Ok(Ok(Value::String(format!(
            "Drafted. Nothing has changed yet: it waits for my approval in the template's editor. Tell me in a line what the change does, and give me this link to it, exactly: {LINK}. Once approved it shapes each new day; today follows it only if I choose so as I leave the editor."
        ))))
    }
}

/// Keeps the agent's draft of the journal file `path`, `other` in place of
/// its text `kept`, as a suggestion beside it (`.todayd/conflicts/`) for me
/// to approve or reject where the file opens. An earlier draft of the
/// agent's for that file is taken away: the new one takes its place.
pub(super) fn keep_draft(journal: &PodJournal, path: &str, kept: String, other: String, id: &str, name: &str) -> io::Result<()> {
    for (old, file) in merge::pending(journal.journal.root(), path)? {
        if file.by.is_some()
            && let Some((_, rev)) = journal.store.read(&old)?
        {
            journal.store.delete(&old, rev, WRITER)?;
        }
    }
    let draft = Conflicts {
        file: path.to_owned(),
        device: name.to_owned(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        by: Some(id.to_owned()),
        asked_in: None,
        conflicts: vec![Conflict { block: String::new(), base: kept.clone(), kept, other }],
    };
    let json = serde_json::to_vec_pretty(&draft).map_err(io::Error::other)?;
    for n in 0..100 {
        let at = draft.path(n);
        if journal.store.read(&at)?.is_some() {
            continue;
        }
        if let Put::Stored(_) = journal.store.put(&at, &json, Expect::New, None, WRITER)? {
            return Ok(());
        }
    }
    Err(io::Error::other("no free name for the draft's file"))
}

/// Who drafts, from a run's bounds: the agent's id and name, in an answer
/// to me.
pub(super) fn drafter(bounds: &Bounds, tool: &str) -> Result<(String, String), String> {
    let author = bounds.author.as_deref().ok_or_else(|| format!("{tool} works only in an answer to me"))?;
    let id = requests::author(author).ok_or_else(|| format!("{tool} works only in an answer to me"))?.to_owned();
    Ok((id, author.split('"').nth(1).unwrap_or("Agent").to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::skills;
    use chrono::NaiveDate;
    use std::sync::{Arc, Mutex, atomic::AtomicBool};

    fn bounds(author: Option<&str>) -> Bounds {
        Bounds { today: NaiveDate::from_ymd_opt(2026, 11, 12).unwrap(), skills: skills::on(&[]), thread: Some(Arc::new(super::super::ThreadScope::new(&todayd_core::daylog::DayLog::parse("<!-- entry 09:00 -->\nhi\n").entries[0]))), given: Mutex::default(), private: Mutex::default(), fetched: Default::default(), own_links: Mutex::default(), sources: Default::default(), researched: AtomicBool::new(false), parts: Default::default(), closed: AtomicBool::new(false), round: (AtomicBool::new(true), AtomicBool::new(true)), tainted: AtomicBool::new(false), read_file: AtomicBool::new(false), read_mail: AtomicBool::new(false), note: None, reads_only: false, suggests_only: false, plan: Mutex::default(), ends: Mutex::default(), writes: Default::default(), author: author.map(str::to_owned), lazy: false, loaded: Mutex::default() }
    }

    #[test]
    fn a_draft_is_the_whole_template_from_an_answer_of_the_agents() {
        let iris = bounds(Some("by a1 \"Iris\""));
        let call = super::super::check("propose_template_change", &json!({ "text": "<!-- section a -->\r\n## A" }), &iris).unwrap();
        assert_eq!(call.label(), "drafted a change to the daily template");
        assert!(format!("{call:?}").contains("text: \"<!-- section a -->\\n## A\\n\", id: \"a1\", name: \"Iris\""), "{call:?}");
        let refused = |input: Value, b: &Bounds| super::super::check("propose_template_change", &input, b).err().unwrap_or_default();
        assert!(refused(json!({ "text": "  " }), &iris).contains("can't be empty"));
        assert!(refused(json!({ "text": "x".repeat(MAX_TEXT + 1) }), &iris).contains("at most"));
        assert!(refused(json!({ "text": "x", "name": "other" }), &iris).contains("takes only"));
        assert!(refused(json!({ "text": "x" }), &bounds(None)).contains("only in an answer"));
        // It waits for me, in its own place: never a workflow's step.
        assert_eq!(ProposeTemplateChange.lands(), Lands::WaitsForMe);
        assert!(!ProposeTemplateChange.undoable() && ProposeTemplateChange.needs_thread());
        assert!(super::super::check("read_template", &json!({}), &iris).is_ok());
    }

    #[test]
    fn what_a_section_can_name_is_listed_with_its_inputs() {
        let listed = names();
        assert!(listed.contains("- calendar (\"Calendar\"; tool, no model). Inputs: days ("), "{listed}");
        assert!(listed.contains("- stocks (\"Markets\"; tool, no model). Inputs: symbols ("), "{listed}");
        assert!(listed.contains("- yesterday (\"Summary of yesterday\"; skill, written by you each day"), "{listed}");
        assert!(listed.lines().all(|l| l.contains("lines (")), "{listed}");
    }
}
