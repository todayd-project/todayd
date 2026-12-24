//! A workflow as it is kept and shown (docs/epics/done/agent-workflows.md,
//! WF-4 to WF-6): a task of several changes, planned as steps and carried
//! out by code. What is here is what a pod's workflows and a local
//! journal's (docs/epics/local-agent.md, LOCAL-16) share, and none of it
//! reads or writes a file: the plan and its steps, the words on its post
//! and what the app's buttons write there, the checklist the post shows,
//! and what a step keeps to be put back (`undo`). The pod plans with its
//! own model and runs the steps through its store
//! (`pod/src/agent/workflows.rs`); a local journal's plan is the program's,
//! run on the journal's files by the app (`mcp/src/workflow.rs`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{daylog::{self, DayLog}, notes};
use undo::Undo;

/// The word on the plan's post.
pub const WORD: &str = "workflow";
/// The words the app's buttons write on it.
pub const START: &str = "wf-start";
pub const CANCEL: &str = "wf-cancel";
pub const CHECK: &str = "wf-check";
pub const RESUME: &str = "wf-resume";
pub const KEEP: &str = "wf-keep";
/// My word in the thread only: pause, and do the rest.
pub const PAUSE: &str = "wf-pause";
pub const ALL: &str = "wf-all";
pub const BUTTONS: [&str; 7] = [START, CANCEL, CHECK, RESUME, KEEP, PAUSE, ALL];

/// How long a finished workflow's record is kept.
pub const KEPT_DAYS: i64 = 30;
/// The most steps in a plan.
pub const MOST_STEPS: usize = 12;
/// A program's plan with every step done, waiting for me to keep it or
/// undo it.
pub const ALL_MADE: &str = "All made.";
/// The word on its post then: the app offers End here and Undo all, no Resume.
pub const MADE_WORD: &str = "made";

pub fn all_made(wf: &Workflow) -> bool {
    wf.status == Status::Paused && wf.note == ALL_MADE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Posted for me to start.
    Planned,
    Running,
    /// A step waits for me.
    Waiting,
    /// I paused it, or it stopped to ask.
    Paused,
    Finished,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Planned => "planned",
            Status::Running => "running",
            Status::Waiting => "waiting",
            Status::Paused => "paused",
            Status::Finished => "finished",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    ToDo,
    /// Ran, and waits for me to settle what it drafted.
    WaitsForMe,
    Done,
    /// Ran and changed nothing, or failed: the workflow stopped there.
    Failed,
    /// Undone by Cancel.
    Undone,
    /// Dropped by Keep as is, or by a Cancel before it ran.
    Dropped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub tool: String,
    pub input: Value,
    /// The steps it depends on, from 0.
    #[serde(default)]
    pub after: Vec<usize>,
    pub says: String,
    pub state: StepState,
    /// What the tool said.
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub undo: Option<Undo>,
    /// The notes it waits on me for, by file name, once run.
    #[serde(default)]
    pub waits_on: Vec<String>,
    /// For each of those, its title and how many changes wait there, as of
    /// the runner's last look: what the checklist says is left.
    #[serde(default)]
    pub left: Vec<(String, String, usize)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workflow {
    pub id: String,
    /// What I asked, in my words.
    pub asked: String,
    pub title: String,
    /// The thread's file key and entry.
    pub key: String,
    pub entry: String,
    /// The entry's own text as planned: tells it from another entry of the
    /// same minute (`entry_of`).
    #[serde(default)]
    pub text: String,
    /// The plan's post: its creation stamp, as its marker has it.
    pub post: String,
    pub status: Status,
    pub steps: Vec<Step>,
    /// Each item's fingerprint as the workflow last saw it (`fingerprint`).
    #[serde(default)]
    pub seen: BTreeMap<String, String>,
    /// Why it stopped, or how it ended, for the post.
    #[serde(default)]
    pub note: String,
    /// I approved every step left by my word ("do the rest"): a step that
    /// would wait for me has its suggestions approved by the pod.
    #[serde(default)]
    pub approved_all: bool,
    /// Its thread, or its plan's post, is gone: it is managed from the
    /// workflows' view only (WF-8).
    #[serde(default)]
    pub orphaned: bool,
    pub made: String,
    #[serde(default)]
    pub ended: Option<String>,
    /// Its steps are a program's calls, not the planner's
    /// (docs/epics/done/uploads.md, UP-5): what its post says of them.
    #[serde(default)]
    pub program: Option<Program>,
    /// Undone after it had finished, at my word in its thread
    /// (`undo_finished`): when. It can't be undone twice.
    #[serde(default)]
    pub undone: Option<String>,
    /// How many posts of mine its thread held when the agent last said
    /// what undoing it would do: it is undone only at a later post of mine.
    #[serde(default)]
    pub undo_said_at: Option<usize>,
}

/// A plan whose steps a program wrote: too many to list, so its post says
/// what my journal will hold after, and shows a few.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Program {
    /// The upload the program worked on.
    pub upload: String,
    /// The end result, in a sentence or two.
    pub summary: String,
    /// A lot at once (`LARGE`, or anything that exists changed): the post
    /// warns, and Start asks once more.
    pub large: bool,
    /// A few notes as they would be made: title and text, cut.
    pub samples: Vec<(String, String)>,
    /// The calls left out, each with why; and how many more.
    pub left_out: Vec<String>,
    pub left_out_more: usize,
}

/// The tools a program's plan may call: those that only add.
pub const PROGRAM_TOOLS: [&str; 3] = ["create_note", "create_index", "file_in_index"];
/// The most calls a program's plan may hold.
pub const MOST_CALLS: usize = 5_000;
/// More files than this made at once is a large change.
pub const LARGE: usize = 20;
/// The word on a large plan's post: the app asks once more at Start.
pub const LARGE_WORD: &str = "large";

/// What of the file at `path`, written `text`, a step must find as it was:
/// a note's settings and document (not its New, which merges and a log
/// put in change), or the whole file.
pub fn fingerprint_of(path: &str, text: &str) -> String {
    let part = if notes::is_note_file(path) && path.ends_with(".md") && !path.contains("/threads") {
        let meta = notes::meta(text);
        // `false` was whether it was a plain note, until one-note: kept, so
        // a step made before reads as unchanged.
        format!("{:?}\n{}", (meta.title, meta.status, false), notes::content_of(text).trim())
    } else {
        text.to_owned()
    };
    Sha256::digest(part.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The checklist, as the plan's post shows it. `waits` says whether a step
/// not yet run will wait for me: by its tool, which the pod and a local
/// journal each know their own way.
pub fn render(wf: &Workflow, waits: &dyn Fn(&Step) -> bool) -> String {
    let mut out = format!("**Plan: {}**\n", wf.title);
    if let Some(program) = &wf.program {
        // What my journal will hold after, not hundreds of lines.
        out.push_str(&format!("{}{}\n", if program.large { "⚠ A lot at once. " } else { "" }, program.summary));
        let count = |state: StepState| wf.steps.iter().filter(|s| s.state == state).count();
        let (done, failed) = (count(StepState::Done), count(StepState::Failed));
        if wf.status == Status::Finished {
        } else if wf.status != Status::Planned {
            out.push_str(&format!("{done} of {} done{}.\n", wf.steps.len(), if failed > 0 { format!("; one didn't go: {}", wf.steps.iter().find(|s| s.state == StepState::Failed).map(|s| s.result.as_str()).unwrap_or_default()) } else { String::new() }));
        } else {
            for (title, text) in &program.samples {
                out.push_str(&format!("\n> **{title}**\n{}\n", text.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n")));
            }
            if !program.left_out.is_empty() {
                out.push_str(&format!("\nLeft out, {} of the program's calls:\n", program.left_out.len() + program.left_out_more));
                program.left_out.iter().for_each(|why| out.push_str(&format!("- {why}\n")));
                if program.left_out_more > 0 {
                    out.push_str(&format!("- and {} more\n", program.left_out_more));
                }
            }
        }
    }
    for (i, s) in wf.steps.iter().enumerate().filter(|_| wf.program.is_none()) {
        // Plain marks, not a task list's boxes: the checklist is the pod's to
        // tick, not mine (the developer, 2026-11-09: unsure whether to tick it).
        let (mark, open, close) = match s.state {
            StepState::Done => ("✓ ", "", ""),
            StepState::Failed => ("✗ ", "", ""),
            StepState::Undone | StepState::Dropped => ("○ ", "~~", "~~"),
            _ => ("○ ", "", ""),
        };
        let tail = match s.state {
            StepState::WaitsForMe => format!(" ⟵ waits for you: {}", left_words(s)),
            StepState::Failed => format!(" ⟵ didn't go: {}", s.result),
            StepState::Undone => " (undone)".into(),
            StepState::Done if s.result.ends_with("Approved by your word in the thread.") => " (approved by your word)".into(),
            _ if s.state == StepState::ToDo && wf.status == Status::Planned && waits(s) => " ⟵ will wait for you".into(),
            _ => String::new(),
        };
        out.push_str(&format!("{mark}{open}{}. {}{close}{tail}\n", i + 1, s.says));
    }
    let line = match wf.status {
        Status::Planned if wf.note.is_empty() => "Start it, or say go ahead; nothing changes before.".to_owned(),
        Status::Planned => format!("{} Nothing has changed.", wf.note),
        Status::Running => "Running…".to_owned(),
        Status::Waiting => "Waiting for you: once you've approved or rejected each change, it carries on by itself. Check now looks at once.".to_owned(),
        Status::Paused if wf.note == ALL_MADE => "All of it is made. Look it over: End here keeps it, Undo all takes it out again.".to_owned(),
        Status::Paused if wf.note.is_empty() => "Paused: Resume, End here, or Undo all.".to_owned(),
        Status::Paused => format!("Paused: {} Resume, End here, or Undo all.", wf.note),
        Status::Finished => wf.note.clone(),
    };
    if !line.is_empty() {
        out.push('\n');
        out.push_str(&line);
    }
    out
}

/// What a step waiting for me has left, page by page, by each note's
/// title (the developer, 2026-11-09: the plan named the file, and "am I
/// done?" had no answer on it).
pub fn left_words(step: &Step) -> String {
    let link = |name: &str, title: &str| format!("[{title}](notes/{}.md)", name.replace(' ', "%20"));
    let pages: Vec<String> = match step.left.is_empty() {
        true => step.waits_on.iter().map(|n| format!("approve or reject the changes on {}", link(n, n))).collect(),
        false => step
            .left
            .iter()
            .map(|(name, title, n)| match n {
                0 => format!("{} is settled", link(name, title)),
                1 => format!("1 change to approve or reject on {}", link(name, title)),
                n => format!("{n} changes to approve or reject on {}", link(name, title)),
            })
            .collect(),
    };
    pages.join("; ")
}

pub fn finish(wf: &mut Workflow, note: &str) {
    wf.status = Status::Finished;
    wf.note = note.to_owned();
    wf.ended = Some(chrono::Utc::now().to_rfc3339());
}

/// The workflow stops at step `i`, which didn't go: paused, to ask.
pub fn stop(wf: &mut Workflow, i: usize, why: &str) {
    wf.steps[i].state = StepState::Failed;
    wf.steps[i].result = notes::one_line(why);
    wf.status = Status::Paused;
    wf.note = format!("Step {} didn't go.", i + 1);
}

pub fn pause(wf: &mut Workflow, why: &str) {
    wf.status = Status::Paused;
    wf.note = why.to_owned();
}

/// The entry of `log` a workflow was asked in: created at `entry`, and of
/// several of that minute the one whose text is `text`, or that holds the
/// plan's post `post`.
pub fn entry_of(log: &DayLog, entry: &str, text: &str, post: &str) -> Option<usize> {
    let same: Vec<usize> = log.entries.iter().enumerate().filter(|(_, e)| e.created == entry).map(|(i, _)| i).collect();
    let by_text = same.iter().copied().find(|&i| !text.is_empty() && log.entries[i].body.trim() == text);
    let by_post = same.iter().copied().find(|&i| !post.is_empty() && log.entries[i].replies.iter().any(|r| r.created == post && r.rest.split(' ').any(|w| w == WORD)));
    by_text.or(by_post).or_else(|| (same.len() == 1 || text.is_empty()).then(|| same.first().copied()).flatten())
}

/// The plan's post in `text`: its entry's and its place (as
/// `daylog::mark_post` takes them), and its marker's words.
pub fn find_post(text: &str, wf: &Workflow) -> Option<(usize, usize, Vec<String>)> {
    let log = DayLog::parse(text);
    let i = entry_of(&log, &wf.entry, &wf.text, &wf.post)?;
    let n = log.entries[i].replies.iter().position(|r| r.created == wf.post && r.rest.split(' ').any(|w| w == WORD))?;
    Some((i, n + 1, log.entries[i].replies[n].rest.split(' ').map(str::to_owned).collect()))
}

/// The thread's file `text` with the plan's post written again as `wf`
/// stands: its checklist (`body`, from `render`), its state's word, and no
/// button's word left. `None` when the post isn't there.
pub fn reposted(text: &str, wf: &Workflow, body: &str) -> Option<String> {
    let (i, post, words) = find_post(text, wf)?;
    let mut after = daylog::with_post_body(text, i, post, body).unwrap_or_else(|| text.to_owned());
    for word in words.iter().filter(|w| BUTTONS.contains(&w.as_str()) || [Status::Planned, Status::Running, Status::Waiting, Status::Paused, Status::Finished].iter().any(|s| s.word() == w.as_str())) {
        after = daylog::set_post_word(&after, i, post, word, false).unwrap_or(after);
    }
    after = daylog::set_post_word(&after, i, post, wf.status.word(), true).unwrap_or(after);
    // All made and resting: nothing is left to resume, so the app shows no Resume.
    after = daylog::set_post_word(&after, i, post, MADE_WORD, all_made(wf)).unwrap_or(after);
    Some(after)
}

/// What puts back a step's change, as a workflow keeps it with the step,
/// and what putting it back would do, in words. How each is put back is
/// the pod's (`pod/src/agent/tools/undo.rs`, through its store) or a local
/// journal's (`mcp/src/workflow.rs`, on the files).
pub mod undo {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Undo {
        /// Note `note`'s front matter fields as they were: `None` for a field
        /// it didn't have.
        Fields { note: String, was: Vec<(String, Option<String>)> },
        /// A log the step put in New: taken out again, not dismissed.
        OutOfNew { note: String, log: String },
        /// A log the step took out of New: put back.
        IntoNew { note: String, label: String, log: String },
        /// A note the step made: deleted while it is as the step wrote it
        /// (`text`), its versions kept in the pod's history.
        Made { note: String, text: String },
        /// A note's whole file as it was (`before`), put back while it is as the
        /// step left it (`after`): for a topic made a plain note and back, while there were two kinds.
        File { note: String, before: String, after: String },
        /// A merge or take-out: the merge's Undo (`agent::notes::undo`).
        Merge { note: String },
        /// A change to a note's document drafted for me (suggestions):
        /// those still waiting are withdrawn, and what I approved is offered back
        /// as suggestions of the reverse change, from the document as it was.
        Draft { note: String, before: String },
        /// A reminder the step added (WF-6): taken out of its list while it is
        /// there as added, word for word.
        Reminder { list: String, line: String },
        /// A row the step put in an index (`create_note`): taken out again,
        /// whatever else the index holds by then.
        OutOfIndex { index: String, name: String },
        /// Several, undone last first.
        Many { all: Vec<Undo> },
    }

    /// The files `undo` deletes when applied: what the step made, by name.
    pub fn made_by(undo: &Undo) -> Vec<String> {
        match undo {
            Undo::Made { note, .. } => vec![note.clone()],
            Undo::Many { all } => all.iter().flat_map(made_by).collect(),
            _ => Vec::new(),
        }
    }

    /// What an undo would do, told before Cancel (WF-8): found by reading what
    /// `apply` would read, writing nothing.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Effect {
        /// A note the workflow made, deleted.
        Deletes { note: String },
        /// Something the undo leaves as it is, and why.
        Stays { what: String, why: String },
        Fields { note: String, fields: Vec<String> },
        OutOfNew { note: String },
        IntoNew { note: String },
        FileBack { note: String },
        MergeBack { note: String },
        /// Suggestions of the agent's still waiting, withdrawn.
        Withdraws { note: String, n: usize },
        /// Changes I approved, offered back as suggestions.
        OffersBack { note: String, n: usize },
        RemovesReminder { list: String },
        /// A row taken out of an index.
        Unfiles { index: String },
    }

    /// `effects` in words, one line each, alike ones counted together ("removes
    /// 2 reminders from Default Reminders"), in the order they come.
    pub fn words(effects: &[Effect]) -> Vec<String> {
        // Each line's key, and what it counts.
        let mut lines: Vec<(Effect, usize)> = Vec::new();
        for effect in effects {
            let same = |e: &Effect| match (e, effect) {
                (Effect::OutOfNew { note: a }, Effect::OutOfNew { note: b }) | (Effect::IntoNew { note: a }, Effect::IntoNew { note: b }) => a == b,
                (Effect::Withdraws { note: a, .. }, Effect::Withdraws { note: b, .. }) | (Effect::OffersBack { note: a, .. }, Effect::OffersBack { note: b, .. }) => a == b,
                (Effect::Fields { note: a, .. }, Effect::Fields { note: b, .. }) => a == b,
                (Effect::RemovesReminder { list: a }, Effect::RemovesReminder { list: b }) => a == b,
                (Effect::Unfiles { index: a }, Effect::Unfiles { index: b }) => a == b,
                (Effect::Deletes { note: a }, Effect::Deletes { note: b }) => a == b,
                _ => false,
            };
            let n = match effect {
                Effect::Withdraws { n, .. } | Effect::OffersBack { n, .. } => *n,
                _ => 1,
            };
            match lines.iter_mut().find(|(e, _)| same(e)) {
                Some((Effect::Fields { fields, .. }, _)) => {
                    if let Effect::Fields { fields: more, .. } = effect {
                        fields.extend(more.iter().filter(|f| !fields.contains(f)).cloned().collect::<Vec<_>>());
                    }
                }
                Some((_, count)) => *count += n,
                None => lines.push((effect.clone(), n)),
            }
        }
        let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        lines
            .into_iter()
            .map(|(effect, n)| match effect {
                Effect::Deletes { note } => format!("deletes the note {note}"),
                Effect::Stays { what, why } => format!("leaves {what} as it is: {why}"),
                Effect::Fields { note, fields } => format!("puts back {note}'s {}", and(&fields)),
                Effect::OutOfNew { note } => format!("takes {} out of {note}'s New", plural(n, "log", "logs")),
                Effect::IntoNew { note } => format!("puts {} back in {note}'s New", plural(n, "log", "logs")),
                Effect::FileBack { note } => format!("puts {note} back as it was"),
                Effect::MergeBack { note } => format!("undoes the change to {note}'s document"),
                Effect::Withdraws { note, .. } => format!("withdraws {} waiting on {note}", plural(n, "suggestion", "suggestions")),
                Effect::OffersBack { note, .. } => format!("offers {} back on {note}, for you to approve", plural(n, "change", "changes")),
                Effect::RemovesReminder { list } => format!("removes {} from {list}", plural(n, "reminder", "reminders")),
                Effect::Unfiles { index } => format!("takes {} out of the index {index}", plural(n, "row", "rows")),
            })
            .collect()
    }

    /// `a`, `a and b`, `a, b and c`.
    fn and(items: &[String]) -> String {
        match items {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn s(t: &str) -> String {
            t.to_owned()
        }

        #[test]
        fn cancel_says_what_it_will_undo_alike_changes_counted_together() {
            let effects = [
                Effect::OffersBack { note: s("Kotor"), n: 2 },
                Effect::RemovesReminder { list: s("Default Reminders") },
                Effect::Deletes { note: s("Ostia") },
                Effect::RemovesReminder { list: s("Default Reminders") },
                Effect::OffersBack { note: s("Kotor"), n: 1 },
                Effect::Fields { note: s("Kotor"), fields: vec![s("title")] },
                Effect::Fields { note: s("Kotor"), fields: vec![s("description"), s("title")] },
                Effect::OutOfNew { note: s("Kotor") },
                Effect::OutOfNew { note: s("Kotor") },
                Effect::Withdraws { note: s("Kotor"), n: 1 },
            ];
            assert_eq!(words(&effects), [
                "offers 3 changes back on Kotor, for you to approve",
                "removes 2 reminders from Default Reminders",
                "deletes the note Ostia",
                "puts back Kotor's title and description",
                "takes 2 logs out of Kotor's New",
                "withdraws 1 suggestion waiting on Kotor",
            ]);
        }

        #[test]
        fn what_an_undo_leaves_is_said_with_why() {
            let effects = [Effect::Stays { what: s("the note Ostia"), why: s("changed since it was made") }, Effect::Fields { note: s("Kotor"), fields: vec![s("title"), s("description"), s("format")] }, Effect::IntoNew { note: s("Kotor") }];
            assert_eq!(words(&effects), ["leaves the note Ostia as it is: changed since it was made", "puts back Kotor's title, description and format", "puts 1 log back in Kotor's New"]);
            assert!(words(&[]).is_empty());
        }
    }
}
