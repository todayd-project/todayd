//! Workflows (docs/epics/done/agent-workflows.md, WF-4 to WF-6): a task of
//! several changes, handed by the day's or a note's role to the workflow
//! role, planned as steps and carried out by code.
//!
//! - **Planning** (`plan`): the reasoning model, with the planner's prompt
//!   (`workflow-plan.md`) as its system prompt and only the tools that read, writes
//!   the steps as JSON: each a call to a tool that writes, its input, what
//!   it depends on. Code checks the plan: every tool is on, keeps the tool
//!   contract (it can be undone), and takes its input.
//! - **The plan's post**: one reply of the agent's in the thread asked in,
//!   marked `workflow`, a checklist the pod keeps up to date in place. Its
//!   marker carries the workflow's state (`planned`, `running`, `waiting`,
//!   `paused`, `finished`) for the app's buttons, and the buttons write a
//!   word back into it (`wf-start`, `wf-cancel`, `wf-check`, `wf-resume`,
//!   `wf-keep`), as Send writes `sent`: the runner reads it at the next
//!   change of the journal. My word in the thread starts it too
//!   (`run_workflow`).
//! - **Running** (`drive`, a routine per journal): code runs each step once
//!   what it depends on is done, keeps its result and undo, and checks
//!   first that what the step will change hasn't changed under it since the
//!   plan read it, or since the workflow's own last step on it (a note's
//!   settings and document, not its New: a log routed in meanwhile doesn't
//!   stop a step). A step that waits for me (suggestions on a note) waits
//!   until they are all settled, approved or rejected.
//! - **State**: `workflows/active/<id>.json` in the journal's pod data, one
//!   file a workflow not finished; any number planned, one started at a
//!   time (a plan not started has changed nothing, so it blocks nothing:
//!   the developer, 2026-11-09, blocked by an old plan in another thread).
//!   Once finished it moves to `workflows/done/<id>.json`, kept 30 days.

use std::{collections::BTreeMap, io, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use todayd_core::{daylog, daylog::DayLog, journal, requests, settings, notes};

use super::{
    Agent, Ready,
    model::{self, Ask, Turn},
    skills,
    tools::{self, Lands, ThreadScope, undo::Undo, workflow::Asked},
};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// The planner's system prompt: the tool's own, never listed to the agent
/// in a thread (its guide, `core/guides/workflows.md`, is what that reads).
const PLAN: &str = include_str!("workflow-plan.md");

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
const BUTTONS: [&str; 7] = [START, CANCEL, CHECK, RESUME, KEEP, PAUSE, ALL];

/// How long a finished workflow's record is kept.
const KEPT_DAYS: i64 = 30;
/// The most steps in a plan.
const MOST_STEPS: usize = 12;
/// A program's plan with every step done, waiting for me to keep it or
/// undo it.
const ALL_MADE: &str = "All made.";
/// The word on its post then: the app offers End here and Undo all, no Resume.
pub const MADE_WORD: &str = "made";

fn all_made(wf: &Workflow) -> bool {
    wf.status == Status::Paused && wf.note == ALL_MADE
}

/// How often a program's plan shows how far it is, in steps.
const SHOW_EVERY_STEPS: usize = 50;
/// How often the runner looks without a change: a step waiting for me is
/// noticed within this.
const LOOK_EVERY: Duration = Duration::from_secs(30);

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

fn dir(journal: &PodJournal) -> std::path::PathBuf {
    journal.data_dir().join("workflows")
}

/// The workflows not finished, oldest first. One kept as `active.json`
/// (before there could be several) is moved into `active/` first.
pub fn all_active(journal: &PodJournal) -> Vec<Workflow> {
    let dir = dir(journal);
    let old = dir.join("active.json");
    if let Some(wf) = std::fs::read(&old).ok().and_then(|b| serde_json::from_slice::<Workflow>(&b).ok())
        && save(journal, &wf).is_ok()
    {
        let _ = std::fs::remove_file(&old);
    }
    let mut all: Vec<Workflow> = std::fs::read_dir(dir.join("active")).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| std::fs::read(e.path()).ok()).filter_map(|b| serde_json::from_slice(&b).ok()).collect();
    all.iter_mut().for_each(|wf| take_in_log(journal, wf));
    all.sort_by(|a, b| a.made.cmp(&b.made));
    all
}

/// The workflows started and not finished (running, waiting or paused):
/// any number, on different notes (WF-8).
pub fn started(journal: &PodJournal) -> Vec<Workflow> {
    all_active(journal).into_iter().filter(|w| is_started(w.status)).collect()
}

/// The notes `steps` change, each as a key (its file's name, or for a note
/// a step makes, the title it gives, in lower case) and its title.
fn notes_of(journal: &PodJournal, steps: &[Step]) -> Vec<(String, String)> {
    let all: Vec<(String, String)> = journal.journal.notes().map(|t| t.into_iter().map(|t| (t.name, t.title)).collect()).unwrap_or_default();
    let mut out: Vec<(String, String)> = Vec::new();
    for step in steps {
        // A title is a note's only in the note tools that name one by it.
        let keys: &[&str] = if matches!(step.tool.as_str(), "create_note" | "set_note") { &["note", "from", "to", "title"] } else { &["note", "from", "to"] };
        for asked in keys.iter().filter_map(|k| step.input.get(*k).and_then(Value::as_str)) {
            let found = all.iter().find(|(n, t)| n == asked || n.eq_ignore_ascii_case(asked) || t.eq_ignore_ascii_case(asked));
            let (key, title) = match found {
                Some((n, t)) => (n.to_lowercase(), t.clone()),
                None => (asked.to_lowercase(), asked.to_owned()),
            };
            if !out.iter().any(|(k, _)| *k == key) {
                out.push((key, title));
            }
        }
    }
    out
}

/// A workflow started and not finished, other than `id`, that changes a
/// note `steps` change too: it, and the titles of the notes both change.
/// Workflows on different notes run side by side; on the same note, the
/// later is blocked until the earlier is resolved (WF-8, the developer).
fn conflict(journal: &PodJournal, id: &str, steps: &[Step]) -> Option<(Workflow, Vec<String>)> {
    let mine = notes_of(journal, steps);
    started(journal).into_iter().filter(|w| w.id != id).find_map(|other| {
        let theirs = notes_of(journal, &other.steps);
        let shared: Vec<String> = mine.iter().filter(|(k, _)| theirs.iter().any(|(o, _)| o == k)).map(|(_, t)| t.clone()).collect();
        (!shared.is_empty()).then_some((other, shared))
    })
}

/// `a`, `a and b`, `a, b and c`.
fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn is_started(status: Status) -> bool {
    matches!(status, Status::Running | Status::Waiting | Status::Paused)
}

/// The link to the workflows' view (WF-8), which the app opens: put in what
/// the agent says when a workflow is in the way, or when I ask about them.
pub const MANAGE: &str = "[Workflows](todayd:workflows)";

/// Why an orphan paused. The view says it with `gone`, so leaves it out.
const ORPHANED: &str = "Its thread is gone.";

/// What I asked, in my words: the thread's first post, its `//` taken off,
/// as the view quotes it; the task the role handed in for a workflow
/// planned before the post was kept (its words, not mine: the developer's
/// second pass, 2026-11-09, read "no time given, so 09:00").
fn in_my_words(wf: &Workflow) -> String {
    let lines: Vec<&str> = wf.text.lines().map(|l| l.trim().trim_start_matches("//").trim()).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() { wf.asked.clone() } else { lines.join(" ") }
}

/// Why a plan is blocked by `other`, started and not finished, which
/// changes the notes `shared` too: the cause, where it is, and the link to
/// resolve it (WF-8).
pub fn blocked(journal: &PodJournal, other: &Workflow, shared: &[String]) -> String {
    format!(
        "Blocked: the plan \"{}\" also changes {} and isn't finished ({}, in {}). Two plans can't change the same note at once, so this one can't start until that one is resolved: resume it, end it here or undo it all, there or from {MANAGE}, which shows what Undo all would put back.",
        other.title,
        and(shared),
        other.status.word(),
        where_is(journal, other)
    )
}

/// The workflow not finished whose step waits for me on note `name`, if
/// any: why the note isn't settled, when it is a workflow's.
pub fn waiting_on(journal: &PodJournal, name: &str) -> Option<Workflow> {
    all_active(journal).into_iter().find(|w| w.steps.iter().any(|s| s.state == StepState::WaitsForMe && s.waits_on.iter().any(|n| n == name)))
}

/// The workflow not finished asked for in `asked`'s thread, if any.
fn in_thread(journal: &PodJournal, asked: &Asked) -> Option<Workflow> {
    all_active(journal).into_iter().find(|w| w.key == asked.key && w.entry == asked.entry && (w.text.is_empty() || w.text == asked.text))
}

/// The place in `log` of the entry a workflow was asked in: created at
/// `entry`, and of those (two entries started in the same minute share it,
/// the developer's 16:18 try, 2026-11-09), the one with its `text`, else the
/// one holding its plan's post (`post`), else the only one.
fn entry_of(log: &DayLog, entry: &str, text: &str, post: &str) -> Option<usize> {
    let same: Vec<usize> = log.entries.iter().enumerate().filter(|(_, e)| e.created == entry).map(|(i, _)| i).collect();
    let by_text = same.iter().copied().find(|&i| !text.is_empty() && log.entries[i].body.trim() == text);
    let by_post = same.iter().copied().find(|&i| !post.is_empty() && log.entries[i].replies.iter().any(|r| r.created == post && r.rest.split(' ').any(|w| w == WORD)));
    by_text.or(by_post).or_else(|| (same.len() == 1 || text.is_empty()).then(|| same.first().copied()).flatten())
}

/// Where workflow `wf` was asked for, as a link to it: its thread on a day,
/// or a thread under a note.
pub fn where_is(journal: &PodJournal, wf: &Workflow) -> String {
    if wf.orphaned {
        return format!("a thread that's gone (managed from {MANAGE})");
    }
    match notes::threads_of(&wf.key) {
        Some(name) => {
            let text = journal.store.read(&notes::path(name)).ok().flatten().map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            format!("[a thread on {}](notes/{}.md)", notes::title_of(name, &notes::meta(&text)), name.replace(' ', "%20"))
        }
        None => format!("[the {} thread on {}]({})", wf.entry.rsplit(' ').next().unwrap_or(&wf.entry), wf.key, todayd_core::daylinks::entry_target(&wf.key, &wf.entry)),
    }
}

fn save(journal: &PodJournal, wf: &Workflow) -> io::Result<()> {
    let dir = dir(journal);
    std::fs::create_dir_all(dir.join("active"))?;
    let json = serde_json::to_vec_pretty(wf).map_err(io::Error::other)?;
    let file = dir.join("active").join(format!("{}.json", wf.id));
    if wf.status == Status::Finished {
        std::fs::create_dir_all(dir.join("done"))?;
        todayd_core::journal::atomic_write(&dir.join("done").join(format!("{}.json", wf.id)), &json)?;
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(log_path(journal, &wf.id));
        prune(&dir.join("done"));
        return Ok(());
    }
    todayd_core::journal::atomic_write(&file, &json)?;
    // The state holds every step the log did.
    let _ = std::fs::remove_file(log_path(journal, &wf.id));
    Ok(())
}

/// A long plan's steps as they finish, a line each, between two saves of
/// its whole state: a pod stopped midway goes on from the step after the
/// last one done, and makes no note twice.
fn log_path(journal: &PodJournal, id: &str) -> std::path::PathBuf {
    dir(journal).join("active").join(format!("{id}.log"))
}

#[derive(Serialize, Deserialize)]
struct Logged {
    step: usize,
    result: String,
    undo: Option<Undo>,
}

fn log_step(journal: &PodJournal, wf: &Workflow, i: usize) {
    use std::io::Write;
    let line = serde_json::to_string(&Logged { step: i, result: wf.steps[i].result.clone(), undo: wf.steps[i].undo.clone() }).expect("serializes");
    let written = std::fs::OpenOptions::new().create(true).append(true).open(log_path(journal, &wf.id)).and_then(|mut file| writeln!(file, "{line}"));
    if let Err(e) = written {
        eprintln!("todayd: a workflow's step couldn't be logged: {e}");
    }
}

/// Takes in the steps `wf`'s log says are done since its state was saved.
fn take_in_log(journal: &PodJournal, wf: &mut Workflow) {
    let Ok(text) = std::fs::read_to_string(log_path(journal, &wf.id)) else { return };
    for logged in text.lines().filter_map(|line| serde_json::from_str::<Logged>(line).ok()) {
        if let Some(step) = wf.steps.get_mut(logged.step).filter(|s| s.state == StepState::ToDo) {
            step.state = StepState::Done;
            step.result = logged.result;
            step.undo = logged.undo;
        }
    }
}

/// Removes finished workflows' records older than `KEPT_DAYS`.
fn prune(done: &std::path::Path) {
    let Ok(items) = std::fs::read_dir(done) else { return };
    let cutoff = chrono::Utc::now() - chrono::Duration::days(KEPT_DAYS);
    for item in items.flatten() {
        let old = std::fs::read(item.path()).ok().and_then(|b| serde_json::from_slice::<Workflow>(&b).ok()).and_then(|w| w.ended).and_then(|e| chrono::DateTime::parse_from_rfc3339(&e).ok()).is_some_and(|e| e < cutoff);
        if old {
            let _ = std::fs::remove_file(item.path());
        }
    }
}

/// The threads a workflow was planned in, as their targets
/// (`2026-11-09.md#12:07`): a request about my journal, not a log for its
/// notes, so the router and the earlier days' search leave them out (the
/// developer, 2026-11-09: the request to make "Porto move" was routed into
/// it, and merged as if it were a log). The workflows kept: the one going
/// and those finished in the last `KEPT_DAYS`; and the threads where the
/// agent looked up or steered workflows (`note_thread`).
pub fn planned_threads(journal: &PodJournal) -> std::collections::HashSet<String> {
    let dir = dir(journal);
    let asked: BTreeMap<String, String> = std::fs::read(dir.join(THREADS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let done = std::fs::read_dir(dir.join("done")).into_iter().flatten().flatten().map(|e| e.path());
    let active = std::fs::read_dir(dir.join("active")).into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(dir.join("active.json"))
        .chain(active)
        .chain(done)
        .filter_map(|p| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Workflow>(&b).ok()))
        .filter(|w| notes::threads_of(&w.key).is_none())
        .map(|w| todayd_core::daylinks::entry_target(&w.key, &w.entry))
        .chain(asked.into_keys())
        .collect()
}

/// Whether a plan is in play for a reply in the thread `target`
/// (`2026-11-09.md#12:07`): one not finished, waiting on my word or going,
/// or one planned or looked up in that thread. A reply given tools with
/// their skill is then given the workflows' too, so "go ahead" or "undo
/// that" finds them without the decision model's pick.
pub fn in_play(journal: &PodJournal, target: &str) -> bool {
    !all_active(journal).is_empty() || planned_threads(journal).contains(target)
}

/// Where the threads in which the agent looked up or steered workflows are
/// kept: each target and the day it was noted.
const THREADS: &str = "threads.json";

/// Notes the thread of day `key`, entry `entry`, as one about my workflows
/// (`list_workflows`, `steer_workflow`), so it isn't routed into a note
/// (the developer's 15:16 "what plans are open?", 2026-11-09, routed into
/// Household budget 2026 for naming it). A note's thread isn't a log anyway.
pub fn note_thread(journal: &PodJournal, key: &str, entry: &str) -> io::Result<()> {
    if notes::threads_of(key).is_some() {
        return Ok(());
    }
    let path = dir(journal).join(THREADS);
    let mut asked: BTreeMap<String, String> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let cutoff = (chrono::Local::now() - chrono::Duration::days(KEPT_DAYS)).format("%Y-%m-%d").to_string();
    asked.retain(|_, day| *day >= cutoff);
    asked.insert(todayd_core::daylinks::entry_target(key, entry), chrono::Local::now().format("%Y-%m-%d").to_string());
    std::fs::create_dir_all(dir(journal))?;
    todayd_core::journal::atomic_write(&path, &serde_json::to_vec_pretty(&asked).map_err(io::Error::other)?)
}

/// The notes the workflows started are changing, by file name: the
/// summary routine passes them by while a plan runs.
pub fn busy_notes(journal: &PodJournal) -> Vec<String> {
    busy_notes_but(journal, "")
}

/// `busy_notes` of the workflows other than `id`.
fn busy_notes_but(journal: &PodJournal, id: &str) -> Vec<String> {
    let names: Vec<String> = journal.journal.notes().map(|t| t.into_iter().map(|t| t.name).collect()).unwrap_or_default();
    started(journal).iter().filter(|wf| wf.id != id).flat_map(|wf| wf.steps.iter()).flat_map(|s| ["note", "from", "to"].map(|k| s.input.get(k).and_then(Value::as_str).map(str::to_owned))).flatten().filter_map(|asked| resolve(journal, &names, &asked)).collect()
}

/// A note asked by its name or title, as its file's name.
fn resolve(journal: &PodJournal, names: &[String], asked: &str) -> Option<String> {
    if names.iter().any(|n| n == asked) {
        return Some(asked.to_owned());
    }
    journal.journal.notes().ok()?.into_iter().find(|t| t.title.eq_ignore_ascii_case(asked) || t.name.eq_ignore_ascii_case(asked)).map(|t| t.name)
}

/// What of `path` a step must find as it was: a note's settings and
/// document (not its New, which the router and merges change),
/// or the whole file; empty when there is none.
fn fingerprint(journal: &PodJournal, path: &str) -> String {
    let Some((bytes, _)) = journal.store.read(path).ok().flatten() else { return String::new() };
    fingerprint_of(path, &String::from_utf8_lossy(&bytes))
}

/// `fingerprint` of `path` written `text`.
fn fingerprint_of(path: &str, text: &str) -> String {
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

/// Takes the pod's own changes to notes (`notes::settle_moves`: a move
/// settled) as `wf` having seen them: where it last saw a note as it was
/// before one, it sees it as after, and an undo that waits for the note
/// as it was then waits for it as it is now. Else the next step found the
/// note "changed since the plan read it" and paused, again at each Resume,
/// and Cancel left the notes it made (the developer's reading notes split,
/// 2026-12-03). A change of mine in between still reads as one.
fn rebase(wf: &mut Workflow, changes: &[crate::agent::notes::OwnChange]) {
    fn undo_of(undo: &mut Undo, c: &crate::agent::notes::OwnChange) {
        match undo {
            Undo::File { note, after, .. } if *note == c.note && *after == c.before => *after = c.after.clone(),
            Undo::Made { note, text } if *note == c.note && text.trim_end() == c.before.trim_end() => *text = c.after.clone(),
            Undo::Many { all } => all.iter_mut().for_each(|u| undo_of(u, c)),
            _ => {}
        }
    }
    for c in changes {
        let path = notes::path(&c.note);
        if wf.seen.get(&path).is_some_and(|was| *was == fingerprint_of(&path, &c.before)) {
            let now = fingerprint_of(&path, &c.after);
            wf.seen.insert(path, now);
        }
        for step in wf.steps.iter_mut() {
            if let Some(undo) = step.undo.as_mut() {
                undo_of(undo, c);
            }
        }
    }
}

// ---- Planning --------------------------------------------------------------

#[derive(Deserialize)]
struct Planned {
    #[serde(default)]
    title: String,
    #[serde(default)]
    steps: Vec<PlannedStep>,
    #[serde(default)]
    refuse: Option<String>,
}

#[derive(Deserialize)]
struct PlannedStep {
    tool: String,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    after: Vec<usize>,
    #[serde(default)]
    says: String,
}

/// The tools a plan may call: those that write, can be undone, of the
/// skills on, but the workflows' own.
fn plannable(name: &str, skills: &[&'static skills::Skill]) -> Result<&'static dyn tools::Tool, String> {
    let tool = tools::find(name).ok_or_else(|| format!("there is no tool {name}"))?;
    if !skills.iter().any(|s| s.tools.iter().any(|t| t == name)) {
        return Err(format!("{name} is switched off"));
    }
    if tool.lands() == Lands::Read || matches!(name, "start_workflow" | "run_workflow") {
        return Err(format!("{name} changes nothing: a step changes something"));
    }
    if !tool.undoable() {
        return Err(format!("{name} can't be undone, so a workflow can't use it"));
    }
    Ok(tool)
}

/// The scope the steps run in: the thread asked in, my skills, the agent.
/// With the thread gone (an orphan resumed, WF-8), a step runs without one:
/// a tool that needs it says so, and the workflow stops there.
fn scope(agent: &Arc<Agent>, journal: &Arc<PodJournal>, ready: &Ready, key: &str, entry: &str, text: &str, post: &str) -> Result<tools::Scope, String> {
    let log = journal.store.read(&format!("{key}.md")).map_err(|e| e.to_string())?.map(|(bytes, _)| DayLog::parse(&String::from_utf8_lossy(&bytes)));
    let thread = log.as_ref().and_then(|l| entry_of(l, entry, text, post).map(|i| &l.entries[i])).map(|found| Arc::new(ThreadScope::new(found)));
    let today = journal::parse_date(key).or_else(|_| journal::parse_date(&journal::today(settings::read(journal.journal.root()).day_start))).map_err(|e| e.message)?;
    let scope = tools::Scope::new(journal.clone(), today, ready.skills.clone(), thread).with_agent(agent.clone()).with_item(&format!("{key}.md#{entry}"));
    Ok(match notes::threads_of(key) {
        Some(name) => scope.in_note(name),
        None => scope,
    })
}

/// Checks a planned step against the tools: its tool, and its input as
/// the tool takes it; the path of what it changes.
/// The step's own label when it doesn't say (`says` empty): what its call says it does.
fn check_step(step: &PlannedStep, scope: &tools::Scope, ready: &Ready) -> Result<String, String> {
    let tool = plannable(&step.tool, &ready.skills)?;
    let call = tool.check(&step.input, scope.bounds()).map_err(|why| format!("{}: {why}", step.tool))?;
    let label = call.label();
    let mut chars = label.chars();
    Ok(chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default())
}

/// Plans the task `words`, asked in `asked`'s thread (WF-4): the plan is
/// kept and posted in the thread for me to start. What to tell the role.
pub async fn plan(agent: &Arc<Agent>, journal: &Arc<PodJournal>, asked: &Asked, words: &str) -> Result<(String, bool), String> {
    let ready = agent.ready().map_err(|e| e.to_string())?.ok_or("The agent has no key yet")?.in_journal(journal.journal.root()).connected(&journal);
    let ready = Ready { chat_model: ready.model.clone(), ..ready };
    // This thread's own plan, started, isn't replaced. Elsewhere, a plan
    // started blocks this one only on a note both change: known once it is
    // planned (below). A plan not started blocks nothing.
    if let Some(wf) = in_thread(journal, asked).filter(|w| is_started(w.status)) {
        return Ok((format!("This thread's plan \"{}\" is {}: resume it, end it here or undo it all before a new one ({MANAGE} shows what Undo all would put back).", wf.title, wf.status.word()), false));
    }
    let mut tools_list = String::new();
    for name in ready.skills.iter().flat_map(|s| s.tools.iter()) {
        if let Ok(tool) = plannable(name, &ready.skills) {
            let lands = if tool.lands() == Lands::WaitsForMe { "waits for my approval" } else { "lands at once" };
            tools_list.push_str(&format!("- {name} ({lands}): {}\n  input: {}\n", tool.description(), tool.input()));
        }
    }
    let skills_text: String = ready.skills.iter().filter(|s| s.tools.iter().any(|t| plannable(t, &ready.skills).is_ok())).map(|s| format!("<skill name=\"{}\">\n{}\n</skill>\n", s.name, s.body)).collect();
    let request = format!("<tools>\n{tools_list}</tools>\n\n{skills_text}\n<task>{}</task>", words.trim());
    let step_scope = scope(agent, journal, &ready, &asked.key, &asked.entry, &asked.text, "")?;
    let read_scope = tools::Scope::new(journal.clone(), step_scope.bounds().today, ready.skills.clone(), None).reads_only().with_item(&format!("{}.md#{}", asked.key, asked.entry));
    let ask = Ask { system: PLAN, context: &[], messages: model::messages(&[Turn { agent: false, text: request }]), tools: &read_scope.definitions(), max_tokens: 8_000, effort: "medium", answer_now: false, long_cache: false, once: false };
    let answer = agent.ask(&ready, "workflow", ask, |_| {}, &read_scope).await.map_err(|f| f.0)?;
    // Handed in by submit_plan; else a JSON object in its answer, if there is one.
    let submitted = read_scope.bounds().plan.lock().unwrap().take();
    let planned: Planned = match submitted {
        Some(plan) => serde_json::from_value(plan).map_err(|e| format!("The plan couldn't be read ({e}): ask me again"))?,
        None => {
            let json = answer.find('{').zip(answer.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &answer[a..=b]).unwrap_or_default();
            serde_json::from_str(json).map_err(|_| {
                eprintln!("todayd: a workflow's plan couldn't be read: {}", answer.chars().take(400).collect::<String>());
                "The plan couldn't be read: ask me again".to_owned()
            })?
        }
    };
    if let Some(why) = planned.refuse {
        return Ok((format!("No plan: {why}"), false));
    }
    if planned.steps.is_empty() {
        return Ok(("No plan: nothing to change.".into(), false));
    }
    if planned.steps.len() > MOST_STEPS {
        return Ok((format!("No plan: it took more than {MOST_STEPS} steps; ask for less at a time."), false));
    }
    let mut steps = Vec::new();
    for (i, s) in planned.steps.iter().enumerate() {
        let label = check_step(s, &step_scope, &ready).map_err(|why| format!("The plan's step {} doesn't hold ({why}): ask me again", i + 1))?;
        let after: Vec<usize> = s.after.iter().filter(|&&n| (1..=i).contains(&n)).map(|&n| n - 1).collect();
        if after.len() != s.after.len() {
            return Err(format!("The plan's step {} depends on a step after it: ask me again", i + 1));
        }
        steps.push(Step { tool: s.tool.clone(), input: s.input.clone(), after, says: Some(notes::one_line(&s.says)).filter(|w| !w.is_empty()).unwrap_or(label), state: StepState::ToDo, result: String::new(), undo: None, waits_on: Vec::new(), left: Vec::new() });
    }
    // Blocked from the start: not kept, so asked again later it is planned
    // from my notes as they are then.
    if let Some((other, shared)) = conflict(journal, "", &steps) {
        return Ok((format!("Not planned. {} Tell me the cause in a line or two, with that link, and ask me to ask again once it's resolved.", blocked(journal, &other, &shared)), false));
    }
    let now = chrono::Utc::now();
    let (j, a, words) = (journal.clone(), asked.clone(), words.to_owned());
    let title = if planned.title.trim().is_empty() { words.chars().take(60).collect() } else { notes::one_line(&planned.title) };
    let (id, name) = (ready.id.clone(), ready.name.clone());
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        // A plan waiting in this thread is replaced: its post says so.
        if let Some(mut old) = in_thread(&j, &a) {
            for s in old.steps.iter_mut() {
                s.state = StepState::Dropped;
            }
            finish(&mut old, "Replaced by the plan below.");
            repost(&j, &old, &name).map_err(|e| e.to_string())?;
            save(&j, &old).map_err(|e| e.to_string())?;
        }
        // Posted by the runner once the role's reply is in (`look`): posted
        // now, it would take the reply's place as the thread's answer.
        let wf = Workflow { id: new_id(&j, now), asked: words, title, key: a.key.clone(), entry: a.entry.clone(), text: a.text.clone(), post: String::new(), status: Status::Planned, steps, seen: BTreeMap::new(), note: String::new(), approved_all: false, orphaned: false, made: now.to_rfc3339(), ended: None, program: None, undone: None, undo_said_at: None };
        let _ = (&id, &name);
        save(&j, &wf).map_err(|e| e.to_string())?;
        Ok(format!("Planned {} {}: the plan is posted in this thread, for me to start (Start, or I say go ahead). Nothing changes before.", wf.steps.len(), if wf.steps.len() == 1 { "step" } else { "steps" }))
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|said| (said, true))
}

/// A program's calls as a plan (docs/epics/done/uploads.md, UP-5): the calls
/// the last `run_python` on upload `file` left (`calls.jsonl`), each
/// checked by its tool as the planner's steps are, kept as a workflow and
/// posted in `asked`'s thread for me to start. A call that isn't one of
/// `PROGRAM_TOOLS`, or that its tool refuses, is left out and listed. What
/// to tell the role. Blocks.
pub fn plan_calls(agent: &Arc<Agent>, journal: &Arc<PodJournal>, asked: &Asked, file: &str, title: &str) -> Result<String, String> {
    let ready = agent.ready().map_err(|e| e.to_string())?.ok_or("The agent has no key yet")?.in_journal(journal.journal.root()).connected(&journal);
    if let Some(wf) = in_thread(journal, asked).filter(|w| is_started(w.status)) {
        return Ok(format!("This thread's plan \"{}\" is {}: resume it, end it here or undo it all before a new one.", wf.title, wf.status.word()));
    }
    let upload = match tools::uploads::find(journal, file) {
        Ok(upload) => upload,
        Err(why) => return Ok(why),
    };
    let kept = crate::uploads::folder(journal.data_dir()).join(&upload.id).join(tools::python::CALLS);
    let Ok(text) = std::fs::read_to_string(&kept) else {
        return Ok(format!("No calls are kept for {}: have a program write them to output/{} first (run_python with `file`), one JSON object a line.", upload.name, tools::python::CALLS));
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Ok("No plan: the program left no calls.".into());
    }
    if lines.len() > MOST_CALLS {
        return Ok(format!("No plan: {} calls, more than the {MOST_CALLS} one plan may hold. Ask me how to split it.", lines.len()));
    }
    let step_scope = scope(agent, journal, &ready, &asked.key, &asked.entry, &asked.text, "")?;
    let (mut steps, mut left_out) = (Vec::new(), Vec::new());
    for (n, line) in lines.iter().enumerate() {
        let checked = serde_json::from_str::<PlannedStep>(line).map_err(|e| format!("not a call ({e})")).and_then(|call| {
            if !PROGRAM_TOOLS.contains(&call.tool.as_str()) {
                return Err(format!("{} isn't for a program's plan: only {} are, which add and change nothing that exists", call.tool, PROGRAM_TOOLS.join(", ")));
            }
            let tool = tools::find(&call.tool).ok_or_else(|| format!("there is no tool {}", call.tool))?;
            let label = tool.check(&call.input, step_scope.bounds())?.label();
            Ok((call, label))
        });
        match checked {
            Ok((call, label)) => steps.push(Step { tool: call.tool, input: call.input, after: Vec::new(), says: label, state: StepState::ToDo, result: String::new(), undo: None, waits_on: Vec::new(), left: Vec::new() }),
            Err(why) => left_out.push(format!("call {}: {}", n + 1, notes::one_line(&why).chars().take(200).collect::<String>())),
        }
    }
    if steps.is_empty() {
        return Ok(format!("No plan: none of the {} calls holds. The first: {}", lines.len(), left_out.first().cloned().unwrap_or_default()));
    }
    let program = describe_program(journal, &upload.id, &steps, left_out);
    let (large, summary, left) = (program.large, program.summary.clone(), program.left_out.len() + program.left_out_more);
    // A plan waiting in this thread is replaced: its post says so.
    if let Some(mut old) = in_thread(journal, asked) {
        for s in old.steps.iter_mut() {
            s.state = StepState::Dropped;
        }
        finish(&mut old, "Replaced by the plan below.");
        repost(journal, &old, &ready.name).map_err(|e| e.to_string())?;
        save(journal, &old).map_err(|e| e.to_string())?;
    }
    let now = chrono::Utc::now();
    let wf = Workflow { id: new_id(journal, now), asked: title.to_owned(), title: title.to_owned(), key: asked.key.clone(), entry: asked.entry.clone(), text: asked.text.clone(), post: String::new(), status: Status::Planned, steps, seen: BTreeMap::new(), note: String::new(), approved_all: false, orphaned: false, made: now.to_rfc3339(), ended: None, program: Some(program), undone: None, undo_said_at: None };
    save(journal, &wf).map_err(|e| e.to_string())?;
    Ok(format!(
        "Planned {} calls{}: the plan is posted in this thread after your reply, for me to start. Nothing changes before. It says: {summary}{} Tell me that in a line or two, and that the plan below shows a few of the notes; don't list them.",
        wf.steps.len(),
        if left > 0 { format!(", {left} left out (the plan lists why)") } else { String::new() },
        if large { " It is a lot at once, so the plan warns me and Start asks once more." } else { "" },
    ))
}

/// What a program's plan would leave in my journal, in words, and whether
/// that is a lot at once: more than `LARGE` files made, or anything that
/// exists changed (an index of mine given rows).
fn describe_program(journal: &PodJournal, upload: &str, steps: &[Step], left_out: Vec<String>) -> Program {
    let field = |step: &Step, key: &str| step.input.get(key).and_then(Value::as_str).map(notes::one_line).filter(|v| !v.is_empty());
    let notes: Vec<&Step> = steps.iter().filter(|s| s.tool == "create_note").collect();
    let pane = journal.journal.pane().ok();
    let holds = journal.journal.notes().map(|t| t.len()).unwrap_or(0);
    let exists = |title: &str| pane.as_ref().is_some_and(|p| p.indexes.iter().any(|i| i.title.eq_ignore_ascii_case(title) || i.name.eq_ignore_ascii_case(title)));
    let count = |list: &mut Vec<(String, usize)>, title: String| match list.iter_mut().find(|(t, _)| t.eq_ignore_ascii_case(&title)) {
        Some((_, n)) => *n += 1,
        None => list.push((title, 1)),
    };
    // The indexes named: the rows each gets, and the rows taken out of each.
    let (mut filed, mut taken): (Vec<(String, usize)>, Vec<(String, usize)>) = (Vec::new(), Vec::new());
    // The indexes made, each with the one it goes in, if any.
    let mut made: Vec<(String, Option<String>)> = Vec::new();
    for s in steps {
        match s.tool.as_str() {
            "create_note" => {
                if let Some(index) = field(s, "index") {
                    if !exists(&index) && !made.iter().any(|(m, _)| m.eq_ignore_ascii_case(&index)) {
                        made.push((index.clone(), field(s, "within")));
                    }
                    count(&mut filed, index);
                }
            }
            "create_index" => {
                if let Some(title) = field(s, "title").filter(|t| !made.iter().any(|(m, _)| m.eq_ignore_ascii_case(t))) {
                    made.push((title, field(s, "within").filter(|w| !w.eq_ignore_ascii_case("top"))));
                }
            }
            "file_in_index" => {
                if let Some(index) = field(s, "index") {
                    let remove = s.input.get("remove").and_then(Value::as_bool).unwrap_or(false);
                    count(if remove { &mut taken } else { &mut filed }, index);
                }
            }
            _ => {}
        }
    }
    let is_new = |title: &str| made.iter().any(|(m, _)| m.eq_ignore_ascii_case(title));
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    let names = |list: &[&(String, usize)]| list.iter().map(|(t, n)| format!("{t} ({n})")).collect::<Vec<_>>().join(", ");
    let mut adds = Vec::new();
    if !notes.is_empty() {
        adds.push(plural(notes.len(), "note", "notes"));
    }
    if !made.is_empty() {
        let said: Vec<String> = made.iter().map(|(m, within)| within.as_ref().map_or_else(|| m.clone(), |w| format!("{m}, inside {w}"))).collect();
        adds.push(format!("{} ({})", plural(made.len(), "index", "indexes"), said.join("; ")));
    }
    let mut summary = match adds.is_empty() {
        true => "This makes nothing new.".to_owned(),
        false => format!("This adds {} to a journal of {}.", adds.join(" and "), plural(holds, "note", "notes")),
    };
    let (new_rows, old_rows): (Vec<&(String, usize)>, Vec<&(String, usize)>) = filed.iter().partition(|(t, _)| is_new(t));
    if !new_rows.is_empty() {
        summary.push_str(&format!(" Filed in the new {}: {}.", if new_rows.len() == 1 { "index" } else { "indexes" }, names(&new_rows)));
    }
    let unfiled = notes.iter().filter(|s| field(s, "index").is_none()).count();
    if unfiled > 0 {
        summary.push_str(&format!(" {} in no index: they show under Unsorted.", plural(unfiled, "note is", "notes are")));
    }
    if !old_rows.is_empty() {
        summary.push_str(&format!(" Changed: rows are added to your {}: {}.", if old_rows.len() == 1 { "index" } else { "indexes" }, names(&old_rows)));
    }
    let taken_refs: Vec<&(String, usize)> = taken.iter().collect();
    if !taken.is_empty() {
        summary.push_str(&format!(" Changed: rows are taken out of your {}: {} (the notes themselves stay).", if taken.len() == 1 { "index" } else { "indexes" }, names(&taken_refs)));
    }
    // An index made inside one of mine adds a row there.
    let inside: Vec<&str> = made.iter().filter_map(|(_, w)| w.as_deref()).filter(|w| !is_new(w)).collect();
    let touched = !old_rows.is_empty() || !taken.is_empty() || !inside.is_empty();
    summary.push_str(match touched {
        false => " Nothing that exists is changed or removed.",
        true => " No note that exists is changed or removed.",
    });
    let cut = |text: &str, most: usize| {
        let mut end = most.min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if end < text.len() { format!("{}…", &text[..end]) } else { text.to_owned() }
    };
    let samples = notes.iter().take(3).map(|s| (field(s, "title").unwrap_or_default(), cut(s.input.get("text").and_then(Value::as_str).unwrap_or_default().trim(), 500))).collect();
    let more = left_out.len().saturating_sub(5);
    Program { upload: upload.to_owned(), summary, large: notes.len() + made.len() > LARGE || touched, samples, left_out: left_out.into_iter().take(5).collect(), left_out_more: more }
}

/// A new workflow's id: when it was planned, to the millisecond, with a
/// count after it if that is taken. Two plans made in the same second had
/// the same id, and the second's file replaced the first's (found
/// 2026-11-09, a plan that vanished under a busy test run).
fn new_id(journal: &PodJournal, now: chrono::DateTime<chrono::Utc>) -> String {
    let base = now.format("%Y%m%d-%H%M%S%3f").to_string();
    let dir = dir(journal);
    let taken = |id: &str| dir.join("active").join(format!("{id}.json")).exists() || dir.join("done").join(format!("{id}.json")).exists();
    (0..).map(|n| if n == 0 { base.clone() } else { format!("{base}-{n}") }).find(|id| !taken(id)).expect("a free id")
}

/// Does what I said of the workflow in `asked`'s thread (`steer_workflow`):
/// puts `word` on its plan's post, as its button does; the runner acts on it.
pub fn steer(journal: &PodJournal, asked: &Asked, word: &str) -> Result<String, String> {
    let Some(wf) = in_thread(journal, asked) else {
        return Ok(format!("There's no plan in this thread. Each plan is steered from its own thread, or from {MANAGE}, which lists them all with what Undo all would put back."));
    };
    if !fits(&wf, word) {
        return Ok(format!("It's {}: that doesn't apply now.", wf.status.word()));
    }
    if matches!(word, START | RESUME | ALL)
        && let Some((other, shared)) = conflict(journal, &wf.id, &wf.steps)
    {
        return Ok(blocked(journal, &other, &shared));
    }
    set_word(journal, &wf, word).map_err(|e| e.to_string())?;
    Ok(match word {
        START => "Started: the steps run now, ticked in the plan as they finish.",
        PAUSE => "Paused: nothing more runs. Resume, keep it as it is, or cancel it.",
        RESUME => "Resumed: the next steps run now.",
        KEEP => "Ended, keeping what's done.",
        CANCEL => "Cancelled: what it did is being put back.",
        CHECK => "Looking now.",
        _ => "Approved by your word: the steps left run, those that would wait for you too.",
    }
    .into())
}

/// Whether `word` applies to `wf` as it stands.
fn fits(wf: &Workflow, word: &str) -> bool {
    match word {
        START => wf.status == Status::Planned,
        RESUME => wf.status == Status::Paused && !all_made(wf),
        PAUSE => matches!(wf.status, Status::Running | Status::Waiting),
        KEEP => is_started(wf.status),
        CHECK => wf.status == Status::Waiting,
        ALL => wf.status != Status::Finished,
        CANCEL => wf.status != Status::Finished,
        _ => false,
    }
}

/// The buttons `wf` shows now, as their words: the plan's post's (the
/// app's `BUTTONS`, workflow.ts) and the workflows' view's.
pub fn actions(wf: &Workflow) -> Vec<&'static str> {
    match wf.status {
        Status::Planned => vec![START, CANCEL],
        Status::Running => vec![CANCEL],
        Status::Waiting => vec![CHECK, CANCEL],
        Status::Paused if all_made(wf) => vec![KEEP, CANCEL],
        Status::Paused => vec![RESUME, KEEP, CANCEL],
        Status::Finished => Vec::new(),
    }
}

// ---- The workflows' view (WF-8) -------------------------------------------------

/// A word pressed in the workflows' view, waiting for the runner: kept
/// beside the workflow's state, as the post's marker keeps a button's, so
/// it works with the post gone.
fn pressed_path(journal: &PodJournal, id: &str) -> std::path::PathBuf {
    dir(journal).join("pressed").join(id)
}

/// Takes the word pressed in the view for workflow `id`, if any.
fn take_pressed(journal: &PodJournal, id: &str) -> Option<String> {
    let path = pressed_path(journal, id);
    let taking = path.with_extension("taking");
    std::fs::rename(&path, &taking).ok()?;
    let word = std::fs::read_to_string(&taking).ok();
    let _ = std::fs::remove_file(&taking);
    word.map(|w| w.trim().to_owned()).filter(|w| BUTTONS.contains(&w.as_str()))
}

/// Does what a button of the view does (`word`) to workflow `id`: the word
/// is left for the runner, which takes it as it takes the post's, and woken.
/// What to tell me.
pub fn act(journal: &PodJournal, id: &str, word: &str) -> Result<String, String> {
    let wf = all_active(journal).into_iter().find(|w| w.id == id).ok_or("That workflow is finished or gone.")?;
    if !actions(&wf).contains(&word) {
        return Err(format!("It's {}: that doesn't apply now.", wf.status.word()));
    }
    if matches!(word, START | RESUME)
        && let Some((other, shared)) = conflict(journal, &wf.id, &wf.steps)
    {
        return Err(format!("Blocked: \"{}\" also changes {} and isn't finished ({}). Resolve it first: resume it, end it here or undo it all.", other.title, and(&shared), other.status.word()));
    }
    let path = pressed_path(journal, id);
    std::fs::create_dir_all(path.parent().expect("a folder")).map_err(|e| e.to_string())?;
    todayd_core::journal::atomic_write(&path, word.as_bytes()).map_err(|e| e.to_string())?;
    journal.workflows_now.notify_one();
    Ok(match word {
        START => "Started.",
        CANCEL => "Cancelling: what it did is put back.",
        RESUME => "Resumed.",
        KEEP => "Ended, keeping what's done.",
        _ => "Looking now.",
    }
    .into())
}

/// Every workflow not finished, and those finished in the last 30 days,
/// as the view shows them.
pub fn summaries(journal: &PodJournal) -> todayd_core::sync::api::Workflows {
    let titles: Vec<(String, String)> = journal.journal.notes().map(|t| t.into_iter().map(|t| (t.name, t.title)).collect()).unwrap_or_default();
    let title = |name: &str| titles.iter().find(|(n, _)| n == name).map_or_else(|| name.to_owned(), |(_, t)| t.clone());
    let active = all_active(journal).iter().map(|w| summary(journal, w, &title)).collect();
    let mut done: Vec<Workflow> = std::fs::read_dir(dir(journal).join("done")).into_iter().flatten().flatten().filter_map(|e| std::fs::read(e.path()).ok()).filter_map(|b| serde_json::from_slice(&b).ok()).collect();
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(KEPT_DAYS)).to_rfc3339();
    done.retain(|w| w.ended.as_deref().is_some_and(|e| *e >= *cutoff));
    done.sort_by(|a, b| b.ended.cmp(&a.ended));
    todayd_core::sync::api::Workflows { active, done: done.iter().map(|w| summary(journal, w, &title)).collect() }
}

fn summary(journal: &PodJournal, wf: &Workflow, title: &dyn Fn(&str) -> String) -> todayd_core::sync::api::WorkflowSummary {
    use todayd_core::sync::api::{WorkflowLink, WorkflowStep, WorkflowSummary, WorkflowWait};
    let word = |s: StepState| serde_json::to_value(s).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let page = |name: &str| format!("notes/{}.md", name.replace(' ', "%20"));
    let from = (!wf.orphaned).then(|| match notes::threads_of(&wf.key) {
        Some(name) => WorkflowLink { label: format!("a thread on {}", title(name)), target: page(name) },
        None => WorkflowLink { label: format!("the {} thread on {}", wf.entry.rsplit(' ').next().unwrap_or(&wf.entry), wf.key), target: todayd_core::daylinks::entry_target(&wf.key, &wf.entry) },
    });
    let steps = wf
        .steps
        .iter()
        .map(|s| WorkflowStep {
            says: s.says.clone(),
            state: word(s.state),
            result: if s.state == StepState::Failed { s.result.clone() } else { String::new() },
            waits: match s.state {
                // Counted now, not the count the step kept: that is counted
                // again only while the runner runs it, and a paused one
                // isn't run (an orphan's change rejected still read "1
                // change to approve", 2026-11-09).
                StepState::WaitsForMe => s.waits_on.iter().map(|n| WorkflowWait { title: title(n), target: page(n), left: changes_left(journal, n) }).collect(),
                _ => Vec::new(),
            },
        })
        .collect::<Vec<WorkflowStep>>();
    let effects = match wf.status {
        Status::Finished => Vec::new(),
        _ => effects_of(journal, wf, title),
    };
    // A program's plan (docs/epics/done/uploads.md): hundreds of steps and
    // undos aren't listed one by one, here as in its post: a line a state,
    // a failed step whole, and what Undo all would do, counted.
    let (steps, undoes) = match &wf.program {
        None => (steps, tools::undo::words(&effects)),
        Some(_) => {
            let undoes = counted(&effects);
            let count = |state: StepState| wf.steps.iter().filter(|s| s.state == state).count();
            let line = |n: usize, says: &str, state: StepState| (n > 0).then(|| WorkflowStep { says: format!("{says}: {n} of {}", wf.steps.len()), state: word(state), result: String::new(), waits: Vec::new() });
            let mut lines: Vec<WorkflowStep> = [line(count(StepState::Done), "Made", StepState::Done), line(count(StepState::ToDo), "Still to make", StepState::ToDo), line(count(StepState::Undone), "Taken out again", StepState::Undone), line(count(StepState::Dropped), "Not made", StepState::Dropped)].into_iter().flatten().collect();
            lines.extend(steps.into_iter().filter(|s| s.state == word(StepState::Failed)));
            (lines, undoes)
        }
    };
    WorkflowSummary {
        id: wf.id.clone(),
        title: wf.title.clone(),
        asked: in_my_words(wf),
        status: wf.status.word().to_owned(),
        orphaned: wf.orphaned,
        gone: match (wf.orphaned, notes::threads_of(&wf.key)) {
            (false, _) => String::new(),
            (true, Some(name)) => format!("Its thread on {} is gone", title(name)),
            (true, None) => "Thread deleted".to_owned(),
        },
        from,
        steps,
        note: if wf.note == ORPHANED { String::new() } else if all_made(wf) { "All of it is made. Look it over: End here keeps it, Undo all takes it out again.".to_owned() } else { wf.note.clone() },
        made: wf.made.clone(),
        ended: wf.ended.clone(),
        actions: actions(wf).into_iter().map(str::to_owned).collect(),
        undoes,
    }
}

/// What undoing `wf`'s steps would do, last first. An index the plan made
/// and then filled reads as changed since it was made, one undo at a time;
/// with every row of it one the plan put there, the undo empties it and
/// deletes it, so it is told as deleted.
fn effects_of(journal: &PodJournal, wf: &Workflow, title: &dyn Fn(&str) -> String) -> Vec<tools::undo::Effect> {
    use tools::undo::{Effect, Undo};
    fn flat<'a>(undo: &'a Undo, out: &mut Vec<&'a Undo>) {
        match undo {
            Undo::Many { all } => all.iter().rev().for_each(|u| flat(u, out)),
            one => out.push(one),
        }
    }
    let mut undos = Vec::new();
    wf.steps.iter().rev().filter(|s| matches!(s.state, StepState::Done | StepState::WaitsForMe)).filter_map(|s| s.undo.as_ref()).for_each(|u| flat(u, &mut undos));
    let made: Vec<&str> = undos.iter().filter_map(|u| if let Undo::Made { note, .. } = u { Some(note.as_str()) } else { None }).collect();
    undos
        .iter()
        .flat_map(|undo| {
            if let Undo::Made { note, text } = undo
                && let Some(now) = journal.store.read(&notes::path(note)).ok().flatten().map(|(b, _)| String::from_utf8_lossy(&b).into_owned())
                && now.trim_end() != text.trim_end()
                && notes::meta(&now).index
            {
                let rows = todayd_core::indexes::rows(&now);
                let emptied = rows.iter().fold(now.clone(), |text, row| todayd_core::indexes::without_row(&text, row).unwrap_or(text));
                if rows.iter().all(|row| made.contains(&row.as_str())) && emptied.trim_end() == text.trim_end() {
                    return vec![Effect::Deletes { note: title(note) }];
                }
            }
            tools::undo::preview(journal, undo, title)
        })
        .collect()
}

/// What undoing would do, in words, the notes and indexes a plan made
/// counted together rather than named one by one.
fn counted(effects: &[tools::undo::Effect]) -> Vec<String> {
    use tools::undo::Effect;
    let deletes = effects.iter().filter(|e| matches!(e, Effect::Deletes { .. })).count();
    let stays = effects.iter().filter(|e| matches!(e, Effect::Stays { .. })).count();
    let rest: Vec<Effect> = effects.iter().filter(|e| !matches!(e, Effect::Deletes { .. } | Effect::Stays { .. })).cloned().collect();
    let mut out = Vec::new();
    if deletes > 0 {
        out.push(format!("deletes the {deletes} notes and indexes it made"));
    }
    if stays > 0 {
        out.push(format!("leaves {stays} as they are: changed since they were made"));
    }
    out.extend(tools::undo::words(&rest));
    out
}

// ---- Undone after it finished (docs/epics/done/uploads.md) -------------------------

/// The finished plan of `asked`'s thread that a late undo is for: the last
/// one ended there that changed something and wasn't undone, while the pod
/// still keeps it (`KEPT_DAYS`).
fn finished_in_thread(journal: &PodJournal, asked: &Asked) -> Option<Workflow> {
    let done = dir(journal).join("done");
    let mut all: Vec<Workflow> = std::fs::read_dir(done).into_iter().flatten().flatten().filter_map(|e| std::fs::read(e.path()).ok()).filter_map(|b| serde_json::from_slice::<Workflow>(&b).ok()).collect();
    all.retain(|w| w.key == asked.key && w.entry == asked.entry && (w.text.is_empty() || w.text == asked.text) && w.undone.is_none() && w.steps.iter().any(|s| s.state == StepState::Done && s.undo.is_some()));
    all.sort_by(|a, b| a.ended.cmp(&b.ended));
    all.pop()
}

/// How many posts of mine the thread of `asked` holds now.
fn my_posts(journal: &PodJournal, asked: &Asked, agent: &str) -> usize {
    let Some(text) = journal.store.read(&format!("{}.md", asked.key)).ok().flatten().map(|(b, _)| String::from_utf8_lossy(&b).into_owned()) else { return 0 };
    let log = DayLog::parse(&text);
    let Some(i) = entry_of(&log, &asked.entry, &asked.text, "") else { return 0 };
    let entry = &log.entries[i];
    std::iter::once(entry.rest.as_str()).chain(entry.replies.iter().map(|r| r.rest.as_str())).filter(|rest| requests::author(rest) != Some(agent)).count()
}

/// Undoes the last finished plan of `asked`'s thread, at my word, the
/// worst case's way out: a plan I kept and then didn't want (the developer,
/// 2026-11-14: 138 notes imported into the wrong index, kept, and no way
/// back but 23 plans of 6 steps). Only the agent does this, only when I ask
/// in that thread, and in two steps: first it is told what the undo would
/// do, to tell me (`confirm` false); it is done only once I have answered
/// in the thread after that (`confirm` true). Each step is put back by the
/// undo it kept, last first, as Undo all would have: what I changed since
/// stays. Rows left in any index for a note it deleted go too. What to
/// tell the role. Blocks.
pub fn undo_finished(journal: &PodJournal, asked: &Asked, ready: &Ready, confirm: bool) -> Result<String, String> {
    if let Some(wf) = in_thread(journal, asked) {
        return Ok(format!("This thread's plan \"{}\" is {}, not finished: its own buttons, or steer_workflow, undo it (cancel).", wf.title, wf.status.word()));
    }
    let Some(mut wf) = finished_in_thread(journal, asked) else {
        return Ok(format!("There is no finished plan in this thread that can be undone: none ran here, it was undone already, or it ended more than {KEPT_DAYS} days ago and its record is gone."));
    };
    let titles: Vec<(String, String)> = journal.journal.notes().map(|t| t.into_iter().map(|t| (t.name, t.title)).collect()).unwrap_or_default();
    let title = |name: &str| titles.iter().find(|(n, _)| n == name).map_or_else(|| name.to_owned(), |(_, t)| t.clone());
    let would = counted(&effects_of(journal, &wf, &title));
    let posts = my_posts(journal, asked, &ready.id);
    if !confirm {
        wf.undo_said_at = Some(posts);
        save(journal, &wf).map_err(|e| e.to_string())?;
        return Ok(match would.is_empty() {
            true => format!("Undoing the plan \"{}\" would change nothing: what it made is gone or changed already.", wf.title),
            false => format!("Undoing the finished plan \"{}\" would: {}. Nothing is undone yet. Tell me exactly that, with the numbers, and ask whether to go ahead; call undo_workflow with confirm true only after I say yes in a new message.", wf.title, would.join("; ")),
        });
    }
    match wf.undo_said_at {
        Some(said) if posts > said => {}
        _ => return Ok("Not undone: I haven't been told what it would do and answered since. Call undo_workflow with confirm false, tell me what it would do, and wait for my yes.".into()),
    }
    let (mut back, mut stays, mut deleted) = (0, 0, Vec::new());
    for step in wf.steps.iter_mut().rev().filter(|s| s.state == StepState::Done) {
        let Some(undo) = &step.undo else { continue };
        match tools::undo::apply(journal, undo, (&ready.id, &ready.name)) {
            Ok(said) if said.contains("so it stays") => stays += 1,
            Ok(_) => {
                back += 1;
                deleted.extend(tools::undo::made_by(undo));
                step.state = StepState::Undone;
            }
            Err(_) => stays += 1,
        }
    }
    // A note it deleted may have been filed elsewhere since (moved to
    // another index): those rows go too, so no index links nothing.
    let mut rows = 0;
    if let Ok(pane) = journal.journal.pane() {
        for index in pane.indexes.iter().map(|i| i.name.clone()) {
            for name in deleted.iter().filter(|n| **n != index) {
                if journal.store.read(&notes::path(name)).ok().flatten().is_none() && tools::undo::change(journal, &index, |text| todayd_core::indexes::without_row(text, name)).unwrap_or(false) {
                    rows += 1;
                }
            }
        }
    }
    let when = chrono::Local::now().format("%Y-%m-%d").to_string();
    wf.undone = Some(when.clone());
    wf.note = format!("Undone on {when}, at your word: {back} of its steps were put back{}.", if stays > 0 { format!("; {stays} stay, changed since") } else { String::new() });
    save(journal, &wf).map_err(|e| e.to_string())?;
    let _ = repost(journal, &wf, &ready.name);
    Ok(format!("Undone: {back} steps put back{}{}. The plan's post says so. Tell me in a line.", if stays > 0 { format!(", {stays} left as they are because they changed since") } else { String::new() }, if rows > 0 { format!(", and {rows} rows for deleted notes taken out of other indexes") } else { String::new() }))
}

// ---- The plan's post ----------------------------------------------------------

/// The checklist, as the plan's post shows it.
fn render(wf: &Workflow) -> String {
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
            _ if s.state == StepState::ToDo && wf.status == Status::Planned && is_waiting_kind(s) => " ⟵ will wait for you".into(),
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
fn left_words(step: &Step) -> String {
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

/// Whether a move out of note `name` isn't settled yet.
fn moving(journal: &PodJournal, name: &str) -> bool {
    journal.data_dir().join("notes").join(name).join("moves.json").exists()
}

/// The agent's changes waiting on note `name`.
fn changes_left(journal: &PodJournal, name: &str) -> usize {
    todayd_core::merge::pending(journal.journal.root(), &notes::path(name)).map(|p| p.iter().filter(|(_, c)| c.by.is_some()).map(|(_, c)| c.conflicts.len()).sum()).unwrap_or(0)
}

/// What step `step` waits on me for, by page: each note's title and its
/// changes waiting.
fn count_left(journal: &PodJournal, step: &mut Step) {
    let titles: Vec<(String, String)> = journal.journal.notes().map(|t| t.into_iter().map(|t| (t.name, t.title)).collect()).unwrap_or_default();
    step.left = step.waits_on.iter().map(|n| (n.clone(), titles.iter().find(|(name, _)| name == n).map_or_else(|| n.clone(), |(_, t)| t.clone()), changes_left(journal, n))).collect();
}

fn is_waiting_kind(step: &Step) -> bool {
    tools::find(&step.tool).is_some_and(|t| t.lands() == Lands::WaitsForMe)
}

/// Posts the plan as the agent's reply at the end of its thread: the post's
/// creation stamp.
fn post_plan(journal: &PodJournal, wf: &Workflow, id: &str, name: &str) -> io::Result<String> {
    let path = format!("{}.md", wf.key);
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Err(io::Error::other("the thread's file is gone")) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let log = DayLog::parse(&text);
        let i = entry_of(&log, &wf.entry, &wf.text, "").ok_or_else(|| io::Error::other("the thread is gone"))?;
        let stamp = stamp(&wf.key);
        let large = if wf.program.as_ref().is_some_and(|p| p.large) { format!(" {LARGE_WORD}") } else { String::new() };
        let rest = format!("{} {WORD}{large} {}", requests::by(id, name), wf.status.word());
        let Some(after) = daylog::append_reply_to(&text, i, &stamp, &rest, &render(wf)) else { return Err(io::Error::other("the plan couldn't be posted")) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, name)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(stamp),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// A post's stamp in the file of `key`: a day's time, or under a note the date and time.
fn stamp(key: &str) -> String {
    let now = chrono::Local::now();
    if notes::threads_of(key).is_some() { now.format("%Y-%m-%d %H:%M").to_string() } else { now.format("%H:%M").to_string() }
}

/// The plan's post in `text`: its entry's and its place (as `mark_post`
/// takes them), and its marker's words.
fn find_post(text: &str, wf: &Workflow) -> Option<(usize, usize, Vec<String>)> {
    let log = DayLog::parse(text);
    let i = entry_of(&log, &wf.entry, &wf.text, &wf.post)?;
    let n = log.entries[i].replies.iter().position(|r| r.created == wf.post && r.rest.split(' ').any(|w| w == WORD))?;
    Some((i, n + 1, log.entries[i].replies[n].rest.split(' ').map(str::to_owned).collect()))
}

/// Writes the post again as `wf` stands: its checklist, its state's word,
/// and no button's word left.
fn repost(journal: &PodJournal, wf: &Workflow, name: &str) -> io::Result<()> {
    let path = format!("{}.md", wf.key);
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(()) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some((i, post, words)) = find_post(&text, wf) else { return Ok(()) };
        let mut after = daylog::with_post_body(&text, i, post, &render(wf)).unwrap_or_else(|| text.clone());
        for word in words.iter().filter(|w| BUTTONS.contains(&w.as_str()) || [Status::Planned, Status::Running, Status::Waiting, Status::Paused, Status::Finished].iter().any(|s| s.word() == w.as_str())) {
            after = daylog::set_post_word(&after, i, post, word, false).unwrap_or(after);
        }
        after = daylog::set_post_word(&after, i, post, wf.status.word(), true).unwrap_or(after);
        // All made and resting: nothing is left to resume, so the app shows no Resume.
        after = daylog::set_post_word(&after, i, post, MADE_WORD, all_made(wf)).unwrap_or(after);
        if after == text {
            return Ok(());
        }
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, name)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// Keeps `wf` as it is now and shows it on its post, mid-run: the state
/// first, as a post ahead of it would run a step again. A failure here is
/// left to the look's own save, at its end.
///
/// The post is in a file a step may change too (a section of the day the
/// plan was asked on), read whole for "as the workflow last saw it": the
/// post's own change is then taken as seen, when nothing else had changed.
fn show(journal: &PodJournal, wf: &mut Workflow, name: &str) {
    let path = format!("{}.md", wf.key);
    let as_seen = wf.seen.get(&path).is_some_and(|was| *was == fingerprint(journal, &path));
    let mut shown = save(journal, wf).and_then(|()| repost(journal, wf, name));
    if shown.is_ok() && as_seen {
        wf.seen.insert(path.clone(), fingerprint(journal, &path));
        shown = save(journal, wf);
    }
    if let Err(e) = shown {
        eprintln!("todayd: workflow {} couldn't be shown as it runs: {e}", wf.id);
    }
}

/// Puts a button's word on the plan's post, as the app does.
fn set_word(journal: &PodJournal, wf: &Workflow, word: &str) -> io::Result<()> {
    let path = format!("{}.md", wf.key);
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(()) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some((i, post, _)) = find_post(&text, wf) else { return Ok(()) };
        let Some(after) = daylog::set_post_word(&text, i, post, word, true) else { return Ok(()) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, "agent")? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

// ---- Running -------------------------------------------------------------------

/// A journal's workflow runner: looks at each change of the journal and
/// every `LOOK_EVERY`, and moves the workflow on.
pub async fn drive(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    loop {
        if let Err(e) = look(&agent, &journal).await {
            eprintln!("todayd: a workflow in {} couldn't go on: {e}", journal.id());
        }
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                // Let a burst of writes settle.
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            () = journal.workflows_now.notified() => {}
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}

/// One look: the buttons' words on the plan's post, then as many steps as
/// can run.
pub async fn look(agent: &Arc<Agent>, journal: &Arc<PodJournal>) -> Result<(), String> {
    // With no model to be had (Todayd's credits run out, no key), a plan
    // still takes its buttons' words and settles what I approved: only a
    // step that asks the model fails, saying why, and the plan pauses there.
    // Before, the whole look was skipped: the developer's split of
    // 2026-12-04 sat "waiting" after the credits ran out, Check now and
    // Undo all never taken.
    let ready = match agent.ready() {
        Ok(Some(ready)) => ready,
        Ok(None) | Err(_) => agent.unready().map_err(|e| e.to_string())?,
    };
    for wf in all_active(journal) {
        look_one(agent, journal, &ready, wf).await?;
    }
    Ok(())
}

/// One workflow's look: posted once its role's reply is in, its buttons'
/// words taken in, its steps run if it is the one started.
async fn look_one(agent: &Arc<Agent>, journal: &Arc<PodJournal>, ready: &Ready, mut wf: Workflow) -> Result<(), String> {
    let path = format!("{}.md", wf.key);
    let text = journal.store.read(&path).map_err(|e| e.to_string())?.map(|(b, _)| String::from_utf8_lossy(&b).into_owned());
    // Orphaned (WF-8): its thread gone, or its plan's post once posted.
    let was_orphaned = wf.orphaned;
    wf.orphaned = match (&text, wf.post.is_empty()) {
        (None, _) => true,
        (Some(t), true) => entry_of(&DayLog::parse(t), &wf.entry, &wf.text, "").is_none(),
        (Some(t), false) => find_post(t, &wf).is_none(),
    };
    if wf.post.is_empty() && !wf.orphaned {
        // The plan, posted once the role's reply is in the thread.
        let Some(text) = text else { return Ok(()) };
        let log = DayLog::parse(&text);
        let at = entry_of(&log, &wf.entry, &wf.text, "");
        let triggers = ready.triggers(journal.journal.root());
        let waits = requests::unanswered(&log, &ready.id, &triggers).iter().any(|r| Some(r.entry) == at);
        if waits {
            return Ok(());
        }
        let (j, mut w, (id, name)) = (journal.clone(), wf.clone(), (ready.id.clone(), ready.name.clone()));
        return tokio::task::spawn_blocking(move || -> io::Result<()> {
            w.post = post_plan(&j, &w, &id, &name)?;
            save(&j, &w)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string());
    }
    let mut words = text.and_then(|t| find_post(&t, &wf)).map(|(_, _, w)| w).unwrap_or_default();
    // A word pressed in the workflows' view, taken as the post's.
    words.extend(take_pressed(journal, &wf.id));
    let has = |w: &str| words.iter().any(|x| x == w);
    let before = wf.status;
    if wf.orphaned && !was_orphaned && matches!(wf.status, Status::Running | Status::Waiting) {
        pause(&mut wf, ORPHANED);
    }
    // Started while another not finished changes one of its notes: blocked
    // until I resolve that one (WF-8), saying why and where; nothing changes.
    let other = (has(START) || has(RESUME) || has(ALL)).then(|| conflict(journal, &wf.id, &wf.steps)).flatten();
    if let Some((other, shared)) = &other
        && !has(CANCEL)
    {
        wf.note = blocked(journal, other, shared);
    } else if has(CANCEL) {
        cancel(journal, &mut wf, ready);
    } else if has(KEEP) && wf.status != Status::Planned {
        for s in wf.steps.iter_mut().filter(|s| s.state == StepState::ToDo) {
            s.state = StepState::Dropped;
        }
        let all = wf.steps.iter().all(|s| s.state == StepState::Done);
        finish(&mut wf, if all { "Kept." } else { "Kept as it is: the steps done stay, the rest were dropped." });
    } else if has(PAUSE) && matches!(wf.status, Status::Running | Status::Waiting) {
        pause(&mut wf, "Paused by you.");
    } else if (has(START) && wf.status == Status::Planned) || (has(RESUME) && wf.status == Status::Paused) || (has(ALL) && wf.status != Status::Finished) {
        if has(ALL) {
            wf.approved_all = true;
        }
        if wf.status == Status::Paused {
            // Resumed: go on with my notes as they are now. A step that paused
            // for a note changed since paused again at every Resume, with
            // only Cancel to get past it (the developer's split, 2026-12-03).
            // An undo still finds a note I changed as changed, and leaves it.
            for (path, was) in wf.seen.iter_mut() {
                *was = fingerprint(journal, path);
            }
        }
        if wf.status == Status::Paused || wf.status == Status::Planned {
            wf.status = Status::Running;
            // A step that failed is tried again on Resume.
            for s in wf.steps.iter_mut().filter(|s| s.state == StepState::Failed) {
                s.state = StepState::ToDo;
            }
        }
        wf.note.clear();
    }
    // Started, said before its steps run (the developer's finding,
    // 2026-11-15: a plan of two merges, started in its thread, was "not
    // started" with Start to press in the workflows' view and unticked in
    // its post for the half minute it ran; all was kept only at the end).
    if before != wf.status && wf.status == Status::Running {
        show(journal, &mut wf, &ready.name);
    }
    if matches!(wf.status, Status::Running | Status::Waiting) {
        // A plan's steps are work for me, the ones with no model call too.
        let _working = agent.activity().work();
        run(agent, journal, ready, &mut wf).await;
    }
    let (j, w, name) = (journal.clone(), wf.clone(), ready.name.clone());
    let pressed = words.iter().any(|x| BUTTONS.contains(&x.as_str()));
    if pressed || before != wf.status || wf.status != Status::Planned || wf.orphaned != was_orphaned {
        // The state first: a post ahead of it would run a step again.
        tokio::task::spawn_blocking(move || {
            save(&j, &w)?;
            repost(&j, &w, &name)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn finish(wf: &mut Workflow, note: &str) {
    wf.status = Status::Finished;
    wf.note = note.to_owned();
    wf.ended = Some(chrono::Utc::now().to_rfc3339());
}

/// Whether what step `step` waits on me for is settled: no suggestion of
/// the agent's left on its notes. A move out of them is then settled by
/// the runner (`run`).
fn settled(journal: &PodJournal, step: &Step) -> bool {
    step.waits_on.iter().all(|name| !todayd_core::merge::pending(journal.journal.root(), &notes::path(name)).map(|p| p.iter().any(|(_, c)| c.by.is_some())).unwrap_or(true))
}

/// Runs the steps that can run now, in order; stops at one that waits for
/// me, fails, or finds its item changed.
async fn run(agent: &Arc<Agent>, journal: &Arc<PodJournal>, ready: &Ready, wf: &mut Workflow) {
    // A step waiting for me: done once settled; approved by the pod when I
    // gave my word for the rest.
    // Its moves are settled here, not by the router (which passes a started
    // workflow's notes by), so what that changes is taken as seen.
    let others = busy_notes_but(journal, &wf.id);
    for i in 0..wf.steps.len() {
        if wf.steps[i].state == StepState::WaitsForMe && wf.approved_all {
            for name in wf.steps[i].waits_on.clone() {
                if let Err(why) = crate::agent::notes::approve_all(journal, &name) {
                    return stop(wf, i, &why);
                }
            }
            wf.steps[i].result.push_str(" Approved by your word in the thread.");
        }
        if wf.steps[i].state == StepState::WaitsForMe && settled(journal, &wf.steps[i]) {
            let changes = crate::agent::notes::settle_moves(journal, &others).unwrap_or_default();
            rebase(wf, &changes);
            if wf.steps[i].waits_on.iter().any(|name| moving(journal, name)) {
                continue;
            }
            wf.steps[i].state = StepState::Done;
            for name in wf.steps[i].waits_on.clone() {
                wf.seen.insert(notes::path(&name), fingerprint(journal, &notes::path(&name)));
            }
        }
    }
    if wf.steps.iter().any(|s| s.state == StepState::WaitsForMe) {
        for step in wf.steps.iter_mut().filter(|s| s.state == StepState::WaitsForMe) {
            count_left(journal, step);
        }
        wf.status = Status::Waiting;
        return;
    }
    wf.status = Status::Running;
    while let Some(i) = wf.steps.iter().position(|s| s.state == StepState::ToDo) {
        if wf.steps[i].after.iter().any(|&a| wf.steps[a].state != StepState::Done) {
            break;
        }
        let scope = match scope(agent, journal, ready, &wf.key, &wf.entry, &wf.text, &wf.post) {
            Ok(scope) => scope,
            Err(why) => return stop(wf, i, &why),
        };
        let Some(tool) = tools::find(&wf.steps[i].tool) else { return stop(wf, i, "its tool is gone") };
        let call = match tool.check(&wf.steps[i].input, scope.bounds()) {
            Ok(call) => call,
            Err(why) => return stop(wf, i, &why),
        };
        // A program's calls only add, each under a free name: nothing they
        // touch can have changed under them, and my notes aren't read
        // again for each of hundreds.
        let adds = wf.program.is_some();
        // What it will change, as the workflow last saw it.
        if let Some(item) = call.item().or_else(|| item_of(journal, &wf.steps[i])).filter(|_| !adds) {
            let now = fingerprint(journal, &item);
            match wf.seen.get(&item) {
                Some(was) if *was != now => return pause(wf, &format!("{} changed since the plan read it, so step {} didn't run.", item.trim_start_matches("notes/").trim_end_matches(".md"), i + 1)),
                Some(_) => {}
                None => {
                    wf.seen.insert(item.clone(), now);
                }
            }
        }
        // What waits for me on its notes before it runs: a step waits on what
        // it adds, not on what was there.
        let names: Vec<String> = if adds { Vec::new() } else { journal.journal.notes().map(|t| t.into_iter().map(|t| t.name).collect()).unwrap_or_default() };
        let its_notes: Vec<String> = ["note", "from", "to"].iter().filter(|_| !adds).filter_map(|k| wf.steps[i].input.get(*k).and_then(Value::as_str)).filter_map(|a| resolve(journal, &names, a)).collect();
        let before: Vec<(String, usize, bool)> = its_notes.iter().map(|n| (n.clone(), changes_left(journal, n), moving(journal, n))).collect();
        let (said, undo) = match call.on_agent() {
            Some(act) => match tools::run_call(agent, journal, act).await {
                Ok(done) => done,
                Err(why) => return stop(wf, i, &why),
            },
            None => {
                let j = journal.clone();
                match tokio::task::spawn_blocking(move || call.run(&j).map(|said| (said, call.undo()))).await {
                    Ok(Ok(done)) => done,
                    Ok(Err(e)) => return stop(wf, i, &e.to_string()),
                    Err(e) => return stop(wf, i, &e.to_string()),
                }
            }
        };
        let step = &mut wf.steps[i];
        step.result = said.clone();
        let Some(undo) = undo else { return stop(wf, i, &said) };
        step.undo = Some(undo);
        if adds {
            wf.steps[i].state = StepState::Done;
            log_step(journal, wf, i);
            // Its post says how far it is, now and then.
            if (i + 1) % SHOW_EVERY_STEPS == 0 {
                let _ = save(journal, wf).and_then(|()| repost(journal, wf, &ready.name));
            }
            continue;
        }
        let step = &mut wf.steps[i];
        // Each item it touched, as it left it.
        for item in touched(journal, step) {
            wf.seen.insert(item.clone(), fingerprint(journal, &item));
        }
        // It waits for me when it left changes for my approval on its notes:
        // a tool that waits for me, or one that lands at once but may leave
        // some (a move's removals; until 2026-11-13 also a merge changing
        // points it had linked: the developer's 15:46 try, 2026-11-09, where
        // the next step ran into them, and then took my approving them for a
        // change made under the workflow).
        let on: Vec<String> = before.iter().filter(|(n, count, was_moving)| changes_left(journal, n) > *count || (!was_moving && moving(journal, n))).map(|(n, _, _)| n.clone()).collect();
        if !on.is_empty() {
            wf.steps[i].waits_on = on;
            count_left(journal, &mut wf.steps[i]);
            wf.steps[i].state = StepState::WaitsForMe;
            wf.status = Status::Waiting;
            if wf.approved_all {
                // Approved now, by my word, and on to the next.
                return Box::pin(run(agent, journal, ready, wf)).await;
            }
            return;
        }
        wf.steps[i].state = StepState::Done;
        // Each step ticked as it is done, while a next one is left to run.
        if wf.steps.iter().any(|s| s.state == StepState::ToDo) {
            show(journal, wf, &ready.name);
        }
    }
    if wf.steps.iter().all(|s| s.state == StepState::Done) {
        let changed: Vec<String> = wf.steps.iter().map(|s| s.says.clone()).collect();
        match wf.program.is_some() {
            // Not finished yet: a finished plan can't be undone, and what a
            // program made I may want out again once I've seen it. It rests
            // until I end it, keeping the notes, or undo it all.
            true => pause(wf, ALL_MADE),
            false if changed.len() > 6 => finish(wf, &format!("Done: all {} steps.", changed.len())),
            false => finish(wf, &format!("Done: {}.", changed.join("; "))),
        }
    }
}

/// What a step's item is when its call doesn't say (a note act's own).
fn item_of(journal: &PodJournal, step: &Step) -> Option<String> {
    let names: Vec<String> = journal.journal.notes().ok()?.into_iter().map(|t| t.name).collect();
    step.input.get("note").or_else(|| step.input.get("from")).and_then(Value::as_str).and_then(|a| resolve(journal, &names, a)).map(|n| notes::path(&n))
}

/// The note files a step changed, as their paths.
fn touched(journal: &PodJournal, step: &Step) -> Vec<String> {
    let names: Vec<String> = journal.journal.notes().map(|t| t.into_iter().map(|t| t.name).collect()).unwrap_or_default();
    let mut out: Vec<String> = ["note", "from", "to", "title"].iter().filter_map(|k| step.input.get(*k).and_then(Value::as_str)).filter_map(|a| resolve(journal, &names, a)).map(|n| notes::path(&n)).collect();
    out.dedup();
    out
}

/// The workflow stops at step `i`, which didn't go: paused, to ask.
fn stop(wf: &mut Workflow, i: usize, why: &str) {
    wf.steps[i].state = StepState::Failed;
    wf.steps[i].result = notes::one_line(why);
    wf.status = Status::Paused;
    wf.note = format!("Step {} didn't go.", i + 1);
}

fn pause(wf: &mut Workflow, why: &str) {
    wf.status = Status::Paused;
    wf.note = why.to_owned();
}

/// Cancel (WF-6): every step done is undone, last first, through its undo;
/// those not run are dropped.
fn cancel(journal: &PodJournal, wf: &mut Workflow, ready: &Ready) {
    let mut said = Vec::new();
    for step in wf.steps.iter_mut().rev() {
        match step.state {
            StepState::Done | StepState::WaitsForMe => {
                if let Some(undo) = &step.undo {
                    match tools::undo::apply(journal, undo, (&ready.id, &ready.name)) {
                        Ok(done) => said.push(done),
                        Err(why) => said.push(format!("left: {why}")),
                    }
                }
                step.state = StepState::Undone;
            }
            StepState::ToDo | StepState::Failed => step.state = StepState::Dropped,
            _ => {}
        }
    }
    let note = match (said.is_empty(), wf.program.is_some()) {
        (true, _) => "Cancelled before anything changed.".to_owned(),
        // Hundreds of lines aren't said one by one.
        (false, true) => {
            let stays = said.iter().filter(|s| s.contains("so it stays")).count();
            format!("Cancelled: {} of its steps were put back{}.", said.len() - stays, if stays > 0 { format!("; {stays} notes changed since they were made, and stay") } else { String::new() })
        }
        (false, false) => format!("Cancelled: {}.", said.join("; ")),
    };
    finish(wf, &note);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wf(states: &[StepState], status: Status) -> Workflow {
        Workflow {
            id: "1".into(),
            asked: "split it".into(),
            title: "Split Product issues".into(),
            key: "2026-11-09".into(),
            entry: "09:00".into(),
            text: String::new(),
            post: "09:01".into(),
            status,
            steps: states.iter().enumerate().map(|(i, s)| Step { tool: if i == 2 { "move_content".into() } else { "set_note".into() }, input: Value::Null, after: Vec::new(), says: format!("step {}", i + 1), state: *s, result: String::new(), undo: None, waits_on: vec!["Product issues".into()], left: vec![("Product issues".into(), "Issues and bugs".into(), 2)] }).collect(),
            seen: BTreeMap::new(),
            note: String::new(),
            approved_all: false,
            orphaned: false,
            program: None,
            undone: None,
            undo_said_at: None,
            made: String::new(),
            ended: None,
        }
    }

    #[test]
    fn every_undo_is_kept_with_its_step() {
        let all = Undo::Many { all: vec![
            Undo::Fields { note: "K".into(), was: vec![("title".into(), None), ("description".into(), Some("x".into()))] },
            Undo::OutOfNew { note: "K".into(), log: "2026-11-08.md#09:00".into() },
            Undo::IntoNew { note: "K".into(), label: "a".into(), log: "2026-11-08.md#09:00".into() },
            Undo::Made { note: "K".into(), text: "t".into() },
            Undo::File { note: "K".into(), before: "a".into(), after: "b".into() },
            Undo::Merge { note: "K".into() },
            Undo::Draft { note: "K".into(), before: "d".into() },
            Undo::Reminder { list: "Default Reminders".into(), line: "- [ ] 2026-11-15 09:00 Pay the deposit".into() },
        ] };
        let mut w = wf(&[StepState::Done], Status::Running);
        w.steps[0].undo = Some(all.clone());
        let back: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        assert_eq!(back.steps[0].undo, Some(all));
    }

    #[test]
    fn a_workflow_finds_its_entry_among_those_of_the_same_minute() {
        let log = DayLog::parse("<!-- entry 16:18 -->\n// what plans are open?\n<!-- reply 16:18 by a1 -->\nNone.\n<!-- entry 16:18 -->\n// add a tyres section to Car\n<!-- reply 16:19 by a1 workflow planned -->\n**Plan: Car**\n<!-- entry 16:18 -->\n// add a parking section to Car\n<!-- reply 16:19 by a1 workflow planned -->\n**Plan: Parking**\n");
        // By its text, before and after its plan is posted.
        assert_eq!(entry_of(&log, "16:18", "// add a tyres section to Car", ""), Some(1));
        assert_eq!(entry_of(&log, "16:18", "// add a parking section to Car", "16:19"), Some(2));
        // Its text since changed: by the entry holding its post (the first such).
        assert_eq!(entry_of(&log, "16:18", "// changed", "16:19"), Some(1));
        // Its text changed and nothing posted: not taken for another's.
        assert_eq!(entry_of(&log, "16:18", "// changed", ""), None);
        // One entry of its time, or a workflow from before texts were kept: that one.
        let one = DayLog::parse("<!-- entry 09:00 -->\n// edited since\n");
        assert_eq!(entry_of(&one, "09:00", "// split it", ""), Some(0));
        assert_eq!(entry_of(&log, "16:18", "", ""), Some(0));
    }

    #[test]
    fn the_checklist_says_where_it_stands() {
        let planned = render(&wf(&[StepState::ToDo, StepState::ToDo, StepState::ToDo], Status::Planned));
        assert_eq!(planned, "**Plan: Split Product issues**\n○ 1. step 1\n○ 2. step 2\n○ 3. step 3 ⟵ will wait for you\n\nStart it, or say go ahead; nothing changes before.");
        let waiting = render(&wf(&[StepState::Done, StepState::Done, StepState::WaitsForMe], Status::Waiting));
        assert!(waiting.contains("✓ 1. step 1\n") && waiting.contains("○ 3. step 3 ⟵ waits for you: 2 changes to approve or reject on [Issues and bugs](notes/Product%20issues.md)"), "{waiting}");
        let undone = render(&wf(&[StepState::Undone, StepState::Dropped, StepState::Dropped], Status::Finished));
        assert!(undone.contains("○ ~~1. step 1~~ (undone)\n○ ~~2. step 2~~\n"), "{undone}");
    }
}
