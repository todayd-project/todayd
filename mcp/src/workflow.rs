//! A workflow in a local journal (docs/epics/local-agent.md, LOCAL-16 to
//! LOCAL-20): a task of several changes to my notes, planned as steps,
//! shown to me to start, and carried out by code, as a pod's is
//! (`pod/src/agent/workflows.rs`). The plan as it is kept and shown, and
//! the words on its post, are the core's (`todayd_core::workflows`), so the
//! app draws the same post and the same buttons for both.
//!
//! What differs from a pod's:
//!
//! - **The program plans.** There is no model of Todayd's here: the
//!   program I asked reads what it needs and hands the steps in with
//!   `start_workflow`, each a call to one of this server's tools that
//!   write to my notes (`TOOLS`), its input whole. A step can't ask a
//!   model, so a merge's text is written when the plan is made.
//! - **The app runs it.** Nothing runs without the app: `look` is called
//!   by the app at a button's press, when a run ends, and when a change is
//!   approved or rejected, and runs the steps that can run now. The
//!   server, a process a run, only keeps the plan and my word
//!   (`steer_workflow`, kept in `pressed/` for the next look).
//! - **A step is put back from the files.** What a step may change is
//!   read before it runs and after: a note it made is deleted while it is
//!   as made, a file it changed is put back while it is as the step left
//!   it, and a change it drafted is withdrawn or, once approved, offered
//!   back as suggestions.
//!
//! The plans are kept beside the journal's other state, in
//! `.todayd/workflows/`: `active/<id>.json`, and once finished
//! `done/<id>.json` for 30 days.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde_json::Value;
use todayd_core::{
    daylog::{self, DayLog},
    indexes,
    journal::{FileText, Journal},
    local, merge, notes, requests,
    sync::api,
    workflows::{
        self, ALL, BUTTONS, CANCEL, CHECK, KEEP, KEPT_DAYS, MOST_STEPS, PAUSE, RESUME, START, Status, Step, StepState, WORD, Workflow, entry_of, find_post, fingerprint_of, finish, pause, stop,
        undo::{self, Effect, Undo},
    },
};

use crate::{
    note,
    rpc::{self, Server, text},
};

/// The tools a plan's step may call, and whether what it does waits for
/// me: those that change my notes and can be put back. A move between two
/// notes and a merge's reading are the program's own two calls
/// (`move_content`, `merge_note`), so in a plan they are the changes
/// themselves, written out: an `edit_note` for each note.
const TOOLS: [(&str, bool); 9] = [("create_note", false), ("create_index", false), ("edit_note", true), ("set_note", false), ("add_to_note", false), ("remove_from_note", false), ("merge_note", false), ("file_in_index", false), ("edit_index", false)];

/// The link to the workflows' view, as the pod's agent gives it.
pub const MANAGE: &str = "[Workflows](todayd:workflows)";

/// Why a workflow whose thread is gone paused.
const ORPHANED: &str = "Its thread is gone.";

/// Tries at a write of the thread's file, as `post::TRIES`.
const TRIES: usize = 5;

/// One look at a time in this process: the app looks at a press, at a
/// run's end and at an approval, which may come together.
static LOOKING: Mutex<()> = Mutex::new(());

// ---- Kept ---------------------------------------------------------------------

fn dir(root: &Path) -> PathBuf {
    root.join(".todayd").join("workflows")
}

fn read_all(folder: &Path) -> Vec<Workflow> {
    let Ok(items) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<Workflow> = items.flatten().filter(|item| item.file_name().to_string_lossy().ends_with(".json")).filter_map(|item| serde_json::from_str(&std::fs::read_to_string(item.path()).ok()?).ok()).collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// The workflows not finished, oldest first.
pub fn all_active(root: &Path) -> Vec<Workflow> {
    read_all(&dir(root).join("active"))
}

fn is_started(status: Status) -> bool {
    matches!(status, Status::Running | Status::Waiting | Status::Paused)
}

/// Keeps `wf`: among the active ones, or once finished among those done,
/// where the old ones are dropped.
fn save(root: &Path, wf: &Workflow) -> Result<(), String> {
    let (active, done) = (dir(root).join("active"), dir(root).join("done"));
    let folder = if wf.status == Status::Finished { &done } else { &active };
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let file = folder.join(format!("{}.json", wf.id));
    // Whole or not at all: a look that reads half a plan would drop it.
    let part = folder.join(format!(".{}.part", wf.id));
    std::fs::write(&part, serde_json::to_string_pretty(wf).map_err(|e| e.to_string())?).and_then(|()| std::fs::rename(&part, &file)).map_err(|e| e.to_string())?;
    if wf.status == Status::Finished {
        let _ = std::fs::remove_file(active.join(format!("{}.json", wf.id)));
        let _ = std::fs::remove_file(pressed_path(root, &wf.id));
        prune(&done);
    }
    Ok(())
}

/// Drops the finished workflows ended more than `KEPT_DAYS` ago.
fn prune(done: &Path) {
    let oldest = chrono::Utc::now() - chrono::Duration::days(KEPT_DAYS);
    for wf in read_all(done) {
        let ended = wf.ended.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
        if ended.is_some_and(|at| at < oldest) {
            let _ = std::fs::remove_file(done.join(format!("{}.json", wf.id)));
        }
    }
}

/// A new workflow's id: when it was planned, to the millisecond, with a
/// count after it if that is taken.
fn new_id(root: &Path) -> String {
    let base = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f").to_string();
    let taken = |id: &str| ["active", "done"].iter().any(|folder| dir(root).join(folder).join(format!("{id}.json")).exists());
    (0..).map(|n| if n == 0 { base.clone() } else { format!("{base}-{n}") }).find(|id| !taken(id)).expect("a free id")
}

fn pressed_path(root: &Path, id: &str) -> PathBuf {
    dir(root).join("pressed").join(id)
}

/// Keeps `word` for workflow `id`, for the next look to take as its
/// post's: a button of the workflows' view, or my word in its thread.
fn press(root: &Path, id: &str, word: &str) -> Result<(), String> {
    let path = pressed_path(root, id);
    std::fs::create_dir_all(path.parent().expect("a folder")).and_then(|()| std::fs::write(&path, word)).map_err(|e| e.to_string())
}

fn take_pressed(root: &Path, id: &str) -> Option<String> {
    let path = pressed_path(root, id);
    let word = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    BUTTONS.contains(&word.trim()).then(|| word.trim().to_owned())
}

// ---- The thread's file -----------------------------------------------------------

/// The file of the thread keyed `key`: a day's, or a note's threads.
fn read_thread(journal: &Journal, key: &str) -> Option<FileText> {
    match notes::threads_of(key) {
        Some(name) => journal.read_threads(name).ok(),
        None => journal.read_day(key).ok(),
    }
}

/// Reads the thread's file, applies `next` and writes it, again if the
/// file changed in between (the app saves the day I write on). Whether it
/// was written: `next` giving `None` changes nothing.
fn change_thread(journal: &Journal, key: &str, next: impl Fn(&str) -> Option<String>) -> Result<bool, String> {
    for _ in 0..TRIES {
        let Some(file) = read_thread(journal, key) else { return Ok(false) };
        let Some(after) = next(&file.content).filter(|after| *after != file.content) else { return Ok(false) };
        let wrote = match notes::threads_of(key) {
            Some(name) => journal.write_threads(name, &after, file.mtime, false),
            None => journal.write_day(key, &after, file.mtime, false),
        };
        match wrote {
            Ok(_) => return Ok(true),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e.message),
        }
    }
    Err(format!("{key} kept changing on disk"))
}

/// A post's stamp in the file of `key`: the time on its own day, the date
/// and time on another or under a note.
fn stamp(key: &str) -> String {
    let now = chrono::Local::now();
    if now.format("%Y-%m-%d").to_string() == key { now.format("%H:%M").to_string() } else { now.format("%Y-%m-%d %H:%M").to_string() }
}

fn waits(step: &Step) -> bool {
    TOOLS.iter().any(|(tool, waits)| *tool == step.tool && *waits)
}

fn shown(wf: &Workflow) -> String {
    workflows::render(wf, &waits)
}

/// Writes the plan's post again as `wf` stands.
fn repost(journal: &Journal, wf: &Workflow) -> Result<(), String> {
    change_thread(journal, &wf.key, |text| workflows::reposted(text, wf, &shown(wf))).map(|_| ())
}

/// Keeps `wf` as it is now and shows it on its post, mid-run: the state
/// first, as a post ahead of it would run a step again.
fn show(journal: &Journal, wf: &Workflow) {
    if let Err(e) = save(journal.root(), wf).and_then(|()| repost(journal, wf)) {
        eprintln!("todayd: workflow {} couldn't be shown as it runs: {e}", wf.id);
    }
}

// ---- The notes a step names ------------------------------------------------------

/// The file's name of the note or index `asked` names by its title; an
/// index first where the step's field takes one.
fn resolve(journal: &Journal, asked: &str, index_first: bool) -> Option<String> {
    let a_note = || note::named(journal, asked).ok().map(|note| note.name);
    let an_index = || note::index_named(journal, asked).ok().map(|(name, _)| name);
    if index_first { an_index().or_else(a_note) } else { a_note().or_else(an_index) }
}

/// The files of `notes/` a step names, by name: what it may change.
fn named(journal: &Journal, step: &Step) -> Vec<String> {
    let index_tool = matches!(step.tool.as_str(), "edit_index" | "create_index");
    let mut found = Vec::new();
    for key in ["title", "item", "index", "within"] {
        let index_first = matches!(key, "index" | "within") || (key == "title" && index_tool);
        if let Some(name) = text(&step.input, key).and_then(|asked| resolve(journal, asked, index_first))
            && !found.contains(&name)
        {
            found.push(name);
        }
    }
    found
}

/// The titles a step names, lowercase: what two plans are compared by.
fn titles(steps: &[Step]) -> BTreeSet<String> {
    steps.iter().flat_map(|step| ["title", "item"].into_iter().filter_map(|key| text(&step.input, key))).map(|title| title.trim().to_lowercase()).collect()
}

fn file_text(root: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(root.join(notes::path(name))).ok()
}

fn fingerprint(root: &Path, name: &str) -> String {
    file_text(root, name).map(|text| fingerprint_of(&notes::path(name), &text)).unwrap_or_default()
}

/// The names of the files in `notes/`.
fn listed(root: &Path) -> BTreeSet<String> {
    let Ok(items) = std::fs::read_dir(root.join(notes::FOLDER)) else { return BTreeSet::new() };
    items.flatten().filter(|item| item.file_type().is_ok_and(|kind| kind.is_file())).filter_map(|item| item.file_name().to_string_lossy().strip_suffix(".md").map(str::to_owned)).collect()
}

/// The agent's changes waiting on note `name`.
fn changes_left(root: &Path, name: &str) -> usize {
    merge::pending(root, &notes::path(name)).map(|pending| pending.iter().filter(|(_, c)| c.by.is_some()).map(|(_, c)| c.conflicts.len()).sum()).unwrap_or(0)
}

/// The title of the note or index in file `name`, as I know it.
fn title_now(journal: &Journal, name: &str) -> String {
    if let Some(note) = journal.notes().ok().and_then(|all| all.into_iter().find(|note| note.name == name)) {
        return note.title;
    }
    journal.pane().ok().and_then(|pane| pane.indexes.into_iter().find(|index| index.name == name)).map_or_else(|| name.to_owned(), |index| if index.name == indexes::TOP { "the top index".to_owned() } else { index.title })
}

/// Another workflow, started and not finished, that changes a note `steps`
/// change too: it and the titles they share.
fn conflict(root: &Path, id: &str, steps: &[Step]) -> Option<(Workflow, Vec<String>)> {
    let mine = titles(steps);
    all_active(root).into_iter().filter(|other| other.id != id && is_started(other.status)).find_map(|other| {
        let shared: Vec<String> = titles(&other.steps).intersection(&mine).cloned().collect();
        (!shared.is_empty()).then_some((other, shared))
    })
}

/// Where `wf` was asked for, as a link.
fn where_is(journal: &Journal, wf: &Workflow) -> String {
    if wf.orphaned {
        return format!("a thread that's gone (managed from {MANAGE})");
    }
    match notes::threads_of(&wf.key) {
        Some(name) => format!("a thread on {}", note::page_link(name, &title_now(journal, name))),
        None => format!("[the {} thread on {}]({})", wf.entry.rsplit(' ').next().unwrap_or(&wf.entry), wf.key, todayd_core::daylinks::entry_target(&wf.key, &wf.entry)),
    }
}

/// Why `wf` can't start while `other` isn't finished, for me.
fn blocked(journal: &Journal, other: &Workflow, shared: &[String]) -> String {
    format!("Blocked: the plan “{}” in {} isn't finished, and both change {}. Resume it, end it here or undo it all first, there or from {MANAGE}.", other.title, where_is(journal, other), shared.join(", "))
}

// ---- Planning --------------------------------------------------------------------

/// The plan in the thread the server was started for, not finished.
fn in_thread(server: &Server) -> Option<Workflow> {
    let (key, entry) = server.asked.as_ref()?;
    all_active(server.journal.root()).into_iter().rfind(|wf| wf.key == *key && wf.entry == *entry)
}

/// Why step `n` (from 1) can't be planned, if it can't: its tool, what it
/// must be given, and the notes it names, which are there now or made by
/// a step before it (`made`, lowercase titles).
fn check(journal: &Journal, n: usize, tool: &str, input: &Value, made: &[String], edited: &[String]) -> Result<(), String> {
    let need = |key: &str| text(input, key).ok_or_else(|| format!("Step {n} ({tool}): `{key}` is missing."));
    let is_made = |title: &str| made.contains(&title.trim().to_lowercase());
    let a_note = |title: &str| if is_made(title) || note::named(journal, title).is_ok() { Ok(()) } else { Err(format!("Step {n} ({tool}): no note is titled {title}, and no step before makes one.")) };
    let an_index = |title: &str| if is_made(title) || title.trim().eq_ignore_ascii_case("top") || note::index_named(journal, title).is_ok() { Ok(()) } else { Err(format!("Step {n} ({tool}): no index is titled {title}, and no step before makes one.")) };
    let a_change = || if text(input, "old").is_some() || text(input, "content").is_some() { Ok(()) } else { Err(format!("Step {n} ({tool}): say what to change: `old` and `new`, or `content`.")) };
    match tool {
        "create_note" => {
            let title = need("title")?;
            if is_made(title) || !note::matching(journal, title)?.is_empty() {
                return Err(format!("Step {n}: there is a note titled {title} already. Change it with an edit_note step, or give another title."));
            }
            text(input, "within").map_or(Ok(()), an_index)
        }
        "create_index" => need("title").and_then(|_| text(input, "within").map_or(Ok(()), an_index)),
        "edit_note" => {
            let title = need("title")?;
            a_note(title)?;
            a_change()?;
            // The text to replace is looked for now, where no step before changes the note.
            if let (Some(old), Ok(note), false) = (text(input, "old"), note::named(journal, title), edited.contains(&title.trim().to_lowercase()) || is_made(title)) {
                let doc = journal.read_note(&note.name).map_err(|e| e.message)?.file.content.replace("\r\n", "\n");
                match doc.matches(&old.replace("\r\n", "\n")).count() {
                    1 => {}
                    0 => return Err(format!("Step {n}: {title} doesn't have that text (`old`). Read it again.")),
                    many => return Err(format!("Step {n}: {title} has that text (`old`) in {many} places. Give more of it, so it names one.")),
                }
            }
            Ok(())
        }
        "set_note" => {
            a_note(need("title")?)?;
            if ["new_title", "summary", "color", "archived"].iter().all(|key| input.get(*key).is_none_or(Value::is_null)) {
                return Err(format!("Step {n} (set_note): say what to change: `new_title`, `summary`, `color` or `archived`."));
            }
            Ok(())
        }
        "add_to_note" | "remove_from_note" => need("log").and_then(|_| a_note(need("title")?)),
        "merge_note" => {
            a_note(need("title")?)?;
            if input.get("written").and_then(Value::as_bool) != Some(true) {
                return Err(format!("Step {n}: in a plan, merge_note is a merge's last call, with `written` true: the step before it is the edit_note that writes the merged text, which you compose now from what merge_note gives you to read."));
            }
            Ok(())
        }
        "file_in_index" => {
            let item = need("item")?;
            if !is_made(item) && resolve(journal, item, false).is_none() {
                return Err(format!("Step {n}: there is no note or index called {item}, and no step before makes one."));
            }
            an_index(need("index")?)
        }
        "edit_index" => an_index(need("title")?).and_then(|()| a_change()),
        other => Err(format!("Step {n}: {other} isn't a tool a plan can call. A plan's steps are calls to {}.", TOOLS.map(|(tool, _)| tool).join(", "))),
    }
}

/// `start_workflow`: keeps the plan the program hands in and posts it in
/// the thread I asked in, for me to start. Nothing of my notes changes.
pub fn plan(server: &Server, args: &Value) -> Result<String, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    let (Some((key, entry)), Some(name)) = (&server.asked, &server.drafts) else {
        return Err("A plan is made only when I ask in a thread in Todayd: here the changes are made one by one.".into());
    };
    let title = text(args, "title").map(notes::one_line).ok_or("`title` is missing: a few words naming the task.")?;
    let planned = args.get("steps").and_then(Value::as_array).filter(|steps| !steps.is_empty()).ok_or("`steps` is missing: the plan's steps, in order.")?;
    if planned.len() > MOST_STEPS {
        return Err(format!("A plan has at most {MOST_STEPS} steps: this has {}. Plan the first part, and the rest once it is done.", planned.len()));
    }
    // This thread's plan: one not started is replaced, one started is steered.
    let before = in_thread(server);
    if let Some(wf) = before.as_ref().filter(|wf| wf.status != Status::Planned) {
        return Err(format!("This thread's plan “{}” is {} already. Steer it with steer_workflow, or ask me to start a new thread for another task.", wf.title, wf.status.word()));
    }
    let (mut steps, mut made, mut edited) = (Vec::new(), Vec::new(), Vec::new());
    for (i, step) in planned.iter().enumerate() {
        let n = i + 1;
        let tool = text(step, "tool").ok_or_else(|| format!("Step {n}: `tool` is missing."))?;
        let says = text(step, "says").map(notes::one_line).ok_or_else(|| format!("Step {n}: `says` is missing: what the step does, in a few words for me."))?;
        let input = step.get("input").filter(|input| input.is_object()).cloned().ok_or_else(|| format!("Step {n}: `input` is missing: the tool's arguments."))?;
        check(journal, n, tool, &input, &made, &edited)?;
        // The steps it comes after, by their numbers from 1; kept from 0.
        let after = match step.get("after").filter(|after| !after.is_null()) {
            None => Vec::new(),
            Some(after) => after.as_array().and_then(|all| all.iter().map(|a| a.as_u64().filter(|a| (1..n as u64).contains(a)).map(|a| a as usize - 1)).collect::<Option<Vec<usize>>>()).ok_or_else(|| format!("Step {n}: `after` is the numbers of earlier steps it needs done first, as [1, 2]."))?,
        };
        if let Some(title) = text(&input, "title") {
            match tool {
                "create_note" | "create_index" => made.push(title.trim().to_lowercase()),
                "edit_note" => edited.push(title.trim().to_lowercase()),
                _ => {}
            }
        }
        steps.push(Step { tool: tool.to_owned(), input, after, says, state: StepState::ToDo, result: String::new(), undo: None, waits_on: Vec::new(), left: Vec::new() });
    }
    let id = new_id(root);
    if let Some((other, shared)) = conflict(root, &id, &steps) {
        return Err(blocked(journal, &other, &shared));
    }
    // The thread it was asked in, known by its entry's time and text.
    let file = read_thread(journal, key).ok_or("The thread's file is gone.")?;
    let log = DayLog::parse(&file.content);
    let at = entry_of(&log, entry, "", "").ok_or("The thread this was asked in is gone.")?;
    let asked = text(args, "asked").map_or_else(|| notes::one_line(log.entries[at].body.trim()), notes::one_line);
    let mut wf = Workflow {
        id,
        asked,
        title,
        key: key.clone(),
        entry: entry.clone(),
        text: log.entries[at].body.trim().to_owned(),
        post: String::new(),
        status: Status::Planned,
        steps,
        seen: Default::default(),
        note: String::new(),
        approved_all: false,
        orphaned: false,
        made: chrono::Utc::now().to_rfc3339(),
        ended: None,
        program: None,
        undone: None,
        undo_said_at: None,
    };
    // Each note as the plan read it: a step finds it so, or the plan pauses.
    for step in &wf.steps {
        for name in named(journal, step) {
            wf.seen.insert(notes::path(&name), fingerprint(root, &name));
        }
    }
    // The plan it takes the place of ends, its post saying so.
    if let Some(mut old) = before {
        finish(&mut old, "Replaced by the plan below.");
        let _ = save(root, &old).and_then(|()| repost(journal, &old));
    }
    let posted = stamp(key);
    let rest = format!("{} {WORD} {}", requests::by(local::AGENT, name), wf.status.word());
    wf.post = posted.clone();
    save(root, &wf)?;
    let body = shown(&wf);
    let wrote = change_thread(journal, key, |text| {
        let log = DayLog::parse(text);
        daylog::append_reply_to(text, entry_of(&log, &wf.entry, &wf.text, "")?, &posted, &rest, &body)
    });
    if !matches!(wrote, Ok(true)) {
        let _ = std::fs::remove_file(dir(root).join("active").join(format!("{}.json", wf.id)));
        return Err(format!("The plan couldn't be posted in the thread{}. Nothing was planned.", wrote.err().map(|why| format!(": {why}")).unwrap_or_default()));
    }
    let n = wf.steps.len();
    Ok(format!("Planned: {n} step{}, posted in this thread with Start under it. Nothing changes before I start it. End your turn now and say nothing more: the plan's post says it all, and your reply isn't shown.", if n == 1 { "" } else { "s" }))
}

/// Whether a plan was made since `since` in the thread of the entry
/// created at `entry` of `key`: the run that made it ends with its post,
/// and has no reply of its own.
pub fn planned_since(root: &Path, key: &str, entry: &str, since: std::time::SystemTime) -> bool {
    let since: chrono::DateTime<chrono::Utc> = since.into();
    all_active(root).iter().any(|wf| wf.key == key && wf.entry == entry && wf.status == Status::Planned && chrono::DateTime::parse_from_rfc3339(&wf.made).is_ok_and(|made| made >= since))
}

// ---- My word ---------------------------------------------------------------------

/// Whether `word` applies to `wf` as it stands.
fn fits(wf: &Workflow, word: &str) -> bool {
    match word {
        START => wf.status == Status::Planned,
        RESUME => wf.status == Status::Paused,
        PAUSE => matches!(wf.status, Status::Running | Status::Waiting),
        KEEP => is_started(wf.status),
        CHECK => wf.status == Status::Waiting,
        CANCEL => wf.status != Status::Finished,
        _ => false,
    }
}

/// The buttons `wf` shows now, as their words.
fn actions(wf: &Workflow) -> Vec<&'static str> {
    match wf.status {
        Status::Planned => vec![START, CANCEL],
        Status::Running => vec![CANCEL],
        Status::Waiting => vec![CHECK, CANCEL],
        Status::Paused => vec![RESUME, KEEP, CANCEL],
        Status::Finished => Vec::new(),
    }
}

/// `steer_workflow`: what I said of the plan in this thread, kept for the
/// app to act on once the answer is in.
pub fn steer(server: &Server, args: &Value) -> Result<String, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    let action = text(args, "action").ok_or("`action` is missing: start, pause, resume, keep, cancel or check.")?;
    let word = match action {
        "start" => START,
        "pause" => PAUSE,
        "resume" => RESUME,
        "keep" => KEEP,
        "cancel" => CANCEL,
        "check" => CHECK,
        // Approving is mine here: no code of Todayd's writes a suggestion in for me.
        "all" => return Ok("In a journal on this computer each change is mine to approve or reject, on its note's page: the plan carries on once they are settled.".into()),
        _ => return Err("`action` is one of start, pause, resume, keep, cancel, check.".into()),
    };
    let Some(wf) = in_thread(server) else {
        return Ok(format!("There's no plan in this thread. Each plan is steered from its own thread, or from {MANAGE}, which lists them all with what Undo all would put back."));
    };
    if !fits(&wf, word) {
        return Ok(format!("It's {}: that doesn't apply now.", wf.status.word()));
    }
    if matches!(word, START | RESUME)
        && let Some((other, shared)) = conflict(root, &wf.id, &wf.steps)
    {
        return Ok(blocked(journal, &other, &shared));
    }
    press(root, &wf.id, word)?;
    Ok(match word {
        START => "Started: the steps run once your answer is in, ticked in the plan as they finish.",
        PAUSE => "Paused: nothing more runs. Resume, keep it as it is, or cancel it.",
        RESUME => "Resumed: the next steps run once your answer is in.",
        KEEP => "Ended, keeping what's done.",
        CANCEL => "Cancelled: what it did is put back once your answer is in.",
        _ => "It is looked at once your answer is in.",
    }
    .into())
}

/// `list_workflows`: every plan not finished, how it stands and where.
pub fn list(server: &Server) -> Result<String, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    let all = all_active(root);
    if all.is_empty() {
        return Ok(format!("No plan is open. Those finished in the last {KEPT_DAYS} days are in {MANAGE}."));
    }
    let mut out = String::new();
    for wf in &all {
        let done = wf.steps.iter().filter(|step| step.state == StepState::Done).count();
        let waiting: Vec<String> = wf.steps.iter().filter(|step| step.state == StepState::WaitsForMe).flat_map(|step| &step.waits_on).map(|name| format!("{} on {}", plural(changes_left(root, name), "change", "changes"), title_now(journal, name))).collect();
        out.push_str(&format!("- “{}”, {}: {done} of {} steps done; asked in {}.", wf.title, state_words(wf.status), wf.steps.len(), where_is(journal, wf)));
        if !waiting.is_empty() {
            out.push_str(&format!(" Waits for me: {}.", waiting.join("; ")));
        }
        if !wf.note.is_empty() {
            out.push_str(&format!(" {}", wf.note));
        }
        out.push('\n');
    }
    out.push_str(&format!("Each is managed in its own thread, or from {MANAGE}: give me that link."));
    Ok(out)
}

/// A state as I'm told it.
fn state_words(status: Status) -> &'static str {
    match status {
        Status::Planned => "not started",
        Status::Running => "running",
        Status::Waiting => "waiting for me",
        Status::Paused => "paused",
        Status::Finished => "finished",
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// `undo_workflow`: this thread's last finished plan, put back. Said
/// first (`confirm` false), and done only in a later run, at my yes.
pub fn undo_finished(server: &Server, args: &Value) -> Result<String, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    let Some((key, entry)) = &server.asked else { return Err("A plan is undone from the thread it was asked in, in Todayd.".into()) };
    let Some(mut wf) = read_all(&dir(root).join("done")).into_iter().rfind(|wf| wf.key == *key && wf.entry == *entry) else {
        return Ok(format!("No finished plan of this thread is kept (one is kept {KEPT_DAYS} days). {MANAGE} lists those there are."));
    };
    if wf.undone.is_some() {
        return Ok(format!("“{}” was undone already.", wf.title));
    }
    let done: Vec<usize> = (0..wf.steps.len()).rev().filter(|&i| wf.steps[i].state == StepState::Done && wf.steps[i].undo.is_some()).collect();
    if done.is_empty() {
        return Ok(format!("“{}” left nothing to put back.", wf.title));
    }
    // This run's own process: a yes comes in a later message, so in a later run.
    let me = std::process::id() as usize;
    if args.get("confirm").and_then(Value::as_bool) != Some(true) || wf.undo_said_at.is_none_or(|said| said == me) {
        let mut later = Later::new();
        let effects: Vec<Effect> = done.iter().flat_map(|&i| preview(journal, wf.steps[i].undo.as_ref().expect("kept"), &mut later)).collect();
        wf.undo_said_at = Some(me);
        save(root, &wf)?;
        let words = undo::words(&effects);
        return Ok(match words.is_empty() {
            true => format!("Undoing “{}” would change nothing now: what it did is gone or changed since.", wf.title),
            false => format!("Undoing “{}” would: {}. Tell me this and ask; undo it only at my yes in a new message, with `confirm` true.", wf.title, words.join("; ")),
        });
    }
    let mut said = Vec::new();
    for i in done {
        said.push(apply(server, wf.steps[i].undo.as_ref().expect("kept")).unwrap_or_else(|why| format!("left: {why}")));
        wf.steps[i].state = StepState::Undone;
    }
    wf.undone = Some(chrono::Utc::now().to_rfc3339());
    wf.note = format!("Undone: {}.", said.join("; "));
    save(root, &wf)?;
    let _ = repost(journal, &wf);
    Ok(wf.note)
}

// ---- Putting a step back ---------------------------------------------------------

/// Withdraws the agent's suggestions still waiting on note `name`: how many.
fn withdraw(root: &Path, name: &str) -> usize {
    let mut n = 0;
    for (path, conflicts) in merge::pending(root, &notes::path(name)).unwrap_or_default() {
        if conflicts.by.is_some() && std::fs::remove_file(root.join(&path)).is_ok() {
            n += conflicts.conflicts.len();
        }
    }
    n
}

/// Puts back what `undo` holds. What was put back, or why it couldn't be:
/// a file that changed since the step is left as it is.
fn apply(server: &Server, undo: &Undo) -> Result<String, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    match undo {
        Undo::Made { note, text } => {
            let named = title_now(journal, note);
            let Some(now) = file_text(root, note) else { return Ok(format!("{named} is gone already")) };
            if now.trim_end() != text.trim_end() {
                return Err(format!("{named} changed since it was made, so it stays"));
            }
            // Into the journal's trash, as a note I delete goes; a note is archived first, as its page asks.
            let is_index = journal.pane().is_ok_and(|pane| pane.indexes.iter().any(|index| index.name == *note));
            let gone = match is_index {
                true => journal.delete_index(note),
                false => journal.set_note_field(note, "status", "archived").and_then(|_| journal.delete_note(note)),
            };
            gone.map(|()| format!("deleted {named}, which the workflow made")).map_err(|e| format!("{named} stays: {}", e.message))
        }
        Undo::File { note, before, after } => {
            let named = title_now(journal, note);
            let path = root.join(notes::path(note));
            let now = file_text(root, note).ok_or_else(|| format!("{named} is gone"))?;
            if now != *after {
                return Err(format!("{named} changed since, so it stays as it is"));
            }
            todayd_core::journal::write_text(&path, before, None, true).map(|_| format!("{named} put back as it was")).map_err(|e| e.message)
        }
        Undo::Draft { note, before } => {
            let named = title_now(journal, note);
            let withdrawn = withdraw(root, note);
            let doc = journal.read_note(note).map(|page| page.file.content.replace("\r\n", "\n")).unwrap_or_default();
            let back = match doc.trim() == before.trim() {
                true => 0,
                false => {
                    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                    merge::drafted(root, &notes::path(note), local::AGENT, server.drafts.as_deref().unwrap_or_default(), &at, &doc, before).map_err(|e| e.to_string())?.0
                }
            };
            Ok(match (withdrawn, back) {
                (0, 0) => format!("{named}'s document is as it was"),
                (w, 0) => format!("withdrew {} waiting on {named}", plural(w, "suggestion", "suggestions")),
                (_, b) => format!("offered {} on {named} to put its document back", plural(b, "change", "changes")),
            })
        }
        Undo::Many { all } => Ok(all.iter().rev().map(|undo| apply(server, undo).unwrap_or_else(|why| format!("left: {why}"))).filter(|said| !said.is_empty()).collect::<Vec<_>>().join("; ")),
        // A pod's steps keep these; no step here does.
        _ => Err("it isn't a change a plan on this computer makes".into()),
    }
}

/// The files a preview has put back so far, by note: the text each would
/// hold then, `None` for one deleted.
type Later = std::collections::HashMap<String, Option<String>>;

/// What `apply` would do with `undo`, last first as it runs, writing
/// nothing. `later` holds what the undos before this one would have left
/// in each file, and each is judged against that, as `apply` meets it: a
/// note a plan made and then coloured read "stays, changed since it was
/// made" while undoing it deleted the note, its colour put back first
/// (found 2026-12-24, the first try in the app).
fn preview(journal: &Journal, undo: &Undo, later: &mut Later) -> Vec<Effect> {
    let root = journal.root();
    let title = |name: &str| title_now(journal, name);
    let text_of = |later: &Later, note: &str| later.get(note).cloned().unwrap_or_else(|| file_text(root, note));
    match undo {
        Undo::Made { note, text } => match text_of(later, note) {
            None => Vec::new(),
            Some(now) if now.trim_end() == text.trim_end() => {
                later.insert(note.clone(), None);
                vec![Effect::Deletes { note: title(note) }]
            }
            Some(_) => vec![Effect::Stays { what: format!("the note {}", title(note)), why: "changed since it was made".into() }],
        },
        Undo::File { note, before, after } => match text_of(later, note) {
            Some(now) if now == *after => {
                later.insert(note.clone(), Some(before.clone()));
                vec![Effect::FileBack { note: title(note) }]
            }
            _ => vec![Effect::Stays { what: title(note), why: "changed since".into() }],
        },
        Undo::Draft { note, before } => {
            let waiting = changes_left(root, note);
            let doc = journal.read_note(note).map(|page| page.file.content.replace("\r\n", "\n")).unwrap_or_default();
            let back = if doc.trim() == before.trim() { 0 } else { merge::hunks(&doc, before).len() };
            let mut out = Vec::new();
            if waiting > 0 {
                out.push(Effect::Withdraws { note: title(note), n: waiting });
            }
            if back > 0 {
                out.push(Effect::OffersBack { note: title(note), n: back });
            }
            out
        }
        Undo::Many { all } => all.iter().rev().flat_map(|undo| preview(journal, undo, later)).collect(),
        _ => Vec::new(),
    }
}

// ---- Running ---------------------------------------------------------------------

/// A server for the app's own look at the journal in `folder`: the tools a
/// plan's steps call, their changes drafted as the agent named `agent`.
fn runner(folder: &Path, agent: &str) -> Result<Server, String> {
    let journal = Journal::open(folder).map_err(|e| e.message)?;
    Ok(Server { journal, cache: crate::cache(), drafts: Some(agent.to_owned()), secrets: None, thread: None, asked: None, changed: Default::default(), outside: rpc::Outside::default(), meaning: None, python: false })
}

/// One look at the workflows of the journal in `folder`, by the app: the
/// buttons' words on each plan's post and those kept for it, then as many
/// steps as can run now. `agent` is the name the changes are drafted by.
/// The files of the threads whose plan moved, for the page to take in;
/// the notes a step wrote are found by their time (`local::written_since`).
pub fn look(folder: &Path, agent: &str) -> Result<Vec<String>, String> {
    let _one = LOOKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut written = Vec::new();
    if all_active(folder).is_empty() {
        return Ok(written);
    }
    let server = runner(folder, agent)?;
    for wf in all_active(folder) {
        let file = format!("{}.md", wf.key);
        if look_one(&server, wf)? && !written.contains(&file) {
            written.push(file);
        }
    }
    Ok(written)
}

/// One workflow's look; whether it moved, so that its post was written again.
fn look_one(server: &Server, mut wf: Workflow) -> Result<bool, String> {
    let (journal, root) = (&server.journal, server.journal.root());
    let text = read_thread(journal, &wf.key).map(|file| file.content);
    // Orphaned: its thread gone, or its plan's post.
    let was_orphaned = wf.orphaned;
    wf.orphaned = text.as_deref().is_none_or(|text| find_post(text, &wf).is_none());
    let mut words = text.and_then(|text| find_post(&text, &wf)).map(|(_, _, words)| words).unwrap_or_default();
    // A word pressed in the workflows' view, or said in the thread, taken as the post's.
    words.extend(take_pressed(root, &wf.id));
    let has = |word: &str| words.iter().any(|w| w == word);
    let before = wf.status;
    if wf.orphaned && !was_orphaned && matches!(wf.status, Status::Running | Status::Waiting) {
        pause(&mut wf, ORPHANED);
    }
    // Started while another not finished changes one of its notes: blocked until I resolve that one.
    let other = (has(START) || has(RESUME)).then(|| conflict(root, &wf.id, &wf.steps)).flatten();
    if let Some((other, shared)) = &other
        && !has(CANCEL)
    {
        wf.note = blocked(journal, other, shared);
    } else if has(CANCEL) {
        cancel(server, &mut wf);
    } else if has(KEEP) && wf.status != Status::Planned {
        for step in wf.steps.iter_mut().filter(|step| step.state == StepState::ToDo) {
            step.state = StepState::Dropped;
        }
        let all = wf.steps.iter().all(|step| step.state == StepState::Done);
        finish(&mut wf, if all { "Kept." } else { "Kept as it is: the steps done stay, the rest were dropped." });
    } else if has(PAUSE) && matches!(wf.status, Status::Running | Status::Waiting) {
        pause(&mut wf, "Paused by you.");
    } else if (has(START) && wf.status == Status::Planned) || (has(RESUME) && wf.status == Status::Paused) {
        if wf.status == Status::Paused {
            // Resumed: go on with my notes as they are now.
            for (path, was) in wf.seen.iter_mut() {
                *was = std::fs::read_to_string(root.join(path.as_str())).map(|text| fingerprint_of(path, &text)).unwrap_or_default();
            }
        }
        wf.status = Status::Running;
        // A step that failed is tried again on Resume.
        for step in wf.steps.iter_mut().filter(|step| step.state == StepState::Failed) {
            step.state = StepState::ToDo;
        }
        wf.note.clear();
    }
    // Started, said before its steps run.
    if before != wf.status && wf.status == Status::Running {
        show(journal, &wf);
    }
    if matches!(wf.status, Status::Running | Status::Waiting) {
        run(server, &mut wf);
    }
    let pressed = words.iter().any(|word| BUTTONS.contains(&word.as_str()));
    if pressed || before != wf.status || wf.status != Status::Planned || wf.orphaned != was_orphaned {
        // The state first: a post ahead of it would run a step again.
        save(root, &wf)?;
        repost(journal, &wf)?;
        return Ok(true);
    }
    Ok(false)
}

/// Whether what `step` waits on me for is settled: no suggestion of the
/// agent's left on its notes.
fn settled(root: &Path, step: &Step) -> bool {
    step.waits_on.iter().all(|name| changes_left(root, name) == 0)
}

/// What `step` waits on me for, by page: each note's title and its
/// changes waiting.
fn count_left(journal: &Journal, step: &mut Step) {
    step.left = step.waits_on.iter().map(|name| (name.clone(), title_now(journal, name), changes_left(journal.root(), name))).collect();
}

/// Runs the steps that can run now, in order; stops at one that waits for
/// me, fails, or finds a note changed since the plan read it.
fn run(server: &Server, wf: &mut Workflow) {
    let (journal, root) = (&server.journal, server.journal.root());
    // A step waiting for me is done once I approved or rejected each change.
    for i in 0..wf.steps.len() {
        if wf.steps[i].state == StepState::WaitsForMe && settled(root, &wf.steps[i]) {
            wf.steps[i].state = StepState::Done;
            for name in wf.steps[i].waits_on.clone() {
                wf.seen.insert(notes::path(&name), fingerprint(root, &name));
            }
        }
    }
    if wf.steps.iter().any(|step| step.state == StepState::WaitsForMe) {
        for step in wf.steps.iter_mut().filter(|step| step.state == StepState::WaitsForMe) {
            count_left(journal, step);
        }
        wf.status = Status::Waiting;
        return;
    }
    wf.status = Status::Running;
    while let Some(i) = wf.steps.iter().position(|step| step.state == StepState::ToDo) {
        if wf.steps[i].after.iter().any(|&a| wf.steps[a].state != StepState::Done) {
            break;
        }
        // What it may change, as the workflow last saw it.
        let its = named(journal, &wf.steps[i]);
        for name in &its {
            let (path, now) = (notes::path(name), fingerprint(root, name));
            match wf.seen.get(&path) {
                Some(was) if *was != now => return pause(wf, &format!("{} changed since the plan read it, so step {} didn't run.", title_now(journal, name), i + 1)),
                Some(_) => {}
                None => {
                    wf.seen.insert(path, now);
                }
            }
        }
        // Each as it is before the step, to put it back by; and what waits on it already: a step waits on what it adds.
        let before: Vec<(String, Option<String>, usize)> = its.iter().map(|name| (name.clone(), file_text(root, name), changes_left(root, name))).collect();
        let files = listed(root);
        let said = match rpc::call(server, &wf.steps[i].tool, &wf.steps[i].input) {
            Some(Ok(said)) => said,
            Some(Err(why)) => return stop(wf, i, &why),
            None => return stop(wf, i, "its tool is gone"),
        };
        let mut undos = Vec::new();
        let mut waits_on = Vec::new();
        for (name, was, waiting) in &before {
            let now = file_text(root, name);
            if let (Some(was), Some(now)) = (was, &now)
                && was != now
            {
                undos.push(Undo::File { note: name.clone(), before: was.clone(), after: now.clone() });
            }
            if changes_left(root, name) > *waiting {
                undos.push(Undo::Draft { note: name.clone(), before: notes::content_of(was.as_deref().unwrap_or_default()) });
                waits_on.push(name.clone());
            }
        }
        // What it made: the files of `notes/` that weren't there.
        let made: Vec<String> = listed(root).difference(&files).cloned().collect();
        for name in &made {
            undos.push(Undo::Made { note: name.clone(), text: file_text(root, name).unwrap_or_default() });
        }
        let step = &mut wf.steps[i];
        step.result = notes::one_line(&said);
        step.undo = Some(Undo::Many { all: undos });
        for name in its.iter().chain(&made) {
            wf.seen.insert(notes::path(name), fingerprint(root, name));
        }
        if !waits_on.is_empty() {
            wf.steps[i].waits_on = waits_on;
            count_left(journal, &mut wf.steps[i]);
            wf.steps[i].state = StepState::WaitsForMe;
            wf.status = Status::Waiting;
            return;
        }
        wf.steps[i].state = StepState::Done;
        // Each step ticked as it is done, while a next one is left to run.
        if wf.steps.iter().any(|step| step.state == StepState::ToDo) {
            show(journal, wf);
        }
    }
    if wf.steps.iter().all(|step| step.state == StepState::Done) {
        let changed: Vec<String> = wf.steps.iter().map(|step| step.says.clone()).collect();
        match changed.len() > 6 {
            true => finish(wf, &format!("Done: all {} steps.", changed.len())),
            false => finish(wf, &format!("Done: {}.", changed.join("; "))),
        }
    }
}

/// Cancel: every step done is put back, last first; those not run are dropped.
fn cancel(server: &Server, wf: &mut Workflow) {
    let mut said = Vec::new();
    for step in wf.steps.iter_mut().rev() {
        match step.state {
            StepState::Done | StepState::WaitsForMe => {
                if let Some(undo) = &step.undo {
                    match apply(server, undo) {
                        Ok(done) if done.is_empty() => {}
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
    let note = match said.is_empty() {
        true => "Cancelled before anything changed.".to_owned(),
        false => format!("Cancelled: {}.", said.join("; ")),
    };
    finish(wf, &note);
}

// ---- The workflows' view ---------------------------------------------------------

/// The journal's workflows as the workflows' view shows them: those not
/// finished, and those finished in the last 30 days, latest first.
pub fn summaries(folder: &Path) -> Result<api::Workflows, String> {
    let journal = Journal::open(folder).map_err(|e| e.message)?;
    let mut done: Vec<api::WorkflowSummary> = read_all(&dir(folder).join("done")).iter().map(|wf| summary(&journal, wf)).collect();
    done.reverse();
    Ok(api::Workflows { active: all_active(folder).iter().map(|wf| summary(&journal, wf)).collect(), done })
}

fn summary(journal: &Journal, wf: &Workflow) -> api::WorkflowSummary {
    let root = journal.root();
    let word = |state: StepState| serde_json::to_value(state).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let page = |name: &str| format!("notes/{}.md", todayd_core::links::escaped(name));
    let from = (!wf.orphaned).then(|| match notes::threads_of(&wf.key) {
        Some(name) => api::WorkflowLink { label: format!("a thread on {}", title_now(journal, name)), target: page(name) },
        None => api::WorkflowLink { label: format!("the {} thread on {}", wf.entry.rsplit(' ').next().unwrap_or(&wf.entry), wf.key), target: todayd_core::daylinks::entry_target(&wf.key, &wf.entry) },
    });
    let steps = wf
        .steps
        .iter()
        .map(|step| api::WorkflowStep {
            says: step.says.clone(),
            state: word(step.state),
            result: if step.state == StepState::Failed { step.result.clone() } else { String::new() },
            waits: match step.state {
                StepState::WaitsForMe => step.waits_on.iter().map(|name| api::WorkflowWait { title: title_now(journal, name), target: page(name), left: changes_left(root, name) }).collect(),
                _ => Vec::new(),
            },
        })
        .collect();
    // What Undo all would put back, last first.
    let effects: Vec<Effect> = match wf.status {
        Status::Finished => Vec::new(),
        _ => {
            let mut later = Later::new();
            wf.steps.iter().rev().filter(|step| matches!(step.state, StepState::Done | StepState::WaitsForMe)).filter_map(|step| step.undo.as_ref()).flat_map(|undo| preview(journal, undo, &mut later)).collect()
        }
    };
    api::WorkflowSummary {
        id: wf.id.clone(),
        title: wf.title.clone(),
        asked: wf.asked.clone(),
        status: wf.status.word().to_owned(),
        orphaned: wf.orphaned,
        gone: match (wf.orphaned, notes::threads_of(&wf.key)) {
            (false, _) => String::new(),
            (true, Some(name)) => format!("Its thread on {} is gone", title_now(journal, name)),
            (true, None) => "Thread deleted".to_owned(),
        },
        from,
        steps,
        note: if wf.note == ORPHANED { String::new() } else { wf.note.clone() },
        made: wf.made.clone(),
        ended: wf.ended.clone(),
        actions: actions(wf).into_iter().map(str::to_owned).collect(),
        undoes: undo::words(&effects),
    }
}

/// A button of the workflows' view: its word kept for workflow `id`, for
/// the look the app makes next. What to say of it.
pub fn act(folder: &Path, id: &str, word: &str) -> Result<String, String> {
    let wf = all_active(folder).into_iter().find(|wf| wf.id == id).ok_or("That workflow is finished, or gone.")?;
    if !fits(&wf, word) {
        return Err(format!("It's {}: that doesn't apply now.", wf.status.word()));
    }
    if matches!(word, START | RESUME)
        && let Some((other, shared)) = conflict(folder, id, &wf.steps)
    {
        let journal = Journal::open(folder).map_err(|e| e.message)?;
        return Err(blocked(&journal, &other, &shared));
    }
    // `ALL` isn't a button, and isn't taken here.
    debug_assert_ne!(word, ALL);
    press(folder, id, word)?;
    Ok("ok".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    const DAY: &str = "2026-03-04";

    /// A server as the app starts one for a run in the 09:00 thread of a
    /// day, on a journal with one note to split.
    fn server() -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(format!("{DAY}.md")), "<!-- entry 09:00 sent -->\n// split the ideas out of the trip note\n").unwrap();
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: Some("Otis".to_owned()), secrets: None, thread: None, asked: Some((DAY.to_owned(), "09:00".to_owned())), changed: Default::default(), outside: Default::default(), meaning: None, python: false };
        rpc::call(&server, "create_note", &json!({ "title": "Trip", "content": "## Plan\n\n- Book the ferry\n\n## Ideas\n\n- A kayak day\n" })).unwrap().unwrap();
        (dir, server)
    }

    /// The split, as a program would plan it.
    fn split() -> Value {
        json!({ "title": "Split Trip", "steps": [
            { "tool": "create_note", "input": { "title": "Trip ideas", "content": "- A kayak day\n" }, "says": "Start Trip ideas with the ideas" },
            { "tool": "edit_note", "input": { "title": "Trip", "old": "\n## Ideas\n\n- A kayak day\n", "new": "" }, "says": "Take the ideas out of Trip", "after": [1] },
            { "tool": "set_note", "input": { "title": "Trip ideas", "color": "teal" }, "says": "Make Trip ideas teal", "after": [2] },
        ] })
    }

    fn day(server: &Server) -> String {
        fs::read_to_string(server.journal.root().join(format!("{DAY}.md"))).unwrap()
    }

    fn the_plan(server: &Server) -> Workflow {
        all_active(server.journal.root()).pop().expect("a plan not finished")
    }

    /// Presses a button of the plan and lets the app look.
    fn press_and_look(server: &Server, word: &str) {
        let root = server.journal.root();
        act(root, &the_plan(server).id, word).unwrap();
        look(root, "Otis").unwrap();
    }

    /// I approve what waits on note `name`: its document becomes `doc`, and nothing waits there.
    fn approve(server: &Server, name: &str, doc: &str) {
        let root = server.journal.root();
        let page = server.journal.read_note(name).unwrap();
        server.journal.write_note(name, doc, page.file.mtime, false).unwrap();
        for (path, _) in merge::pending(root, &notes::path(name)).unwrap() {
            fs::remove_file(root.join(path)).unwrap();
        }
    }

    #[test]
    fn a_plan_is_posted_started_waits_for_my_approval_and_finishes() {
        let (_dir, server) = server();
        let root = server.journal.root();
        let started = std::time::SystemTime::now() - std::time::Duration::from_secs(1);
        let said = plan(&server, &split()).unwrap();
        assert!(said.starts_with("Planned: 3 steps, posted in this thread"), "{said}");
        // Posted as the agent's reply, with the pod's words; nothing of my notes changed.
        let posted = day(&server);
        assert!(posted.contains("by a1 \"Otis\" workflow planned -->\n**Plan: Split Trip**\n○ 1. Start Trip ideas with the ideas\n○ 2. Take the ideas out of Trip ⟵ will wait for you\n○ 3. Make Trip ideas teal\n\nStart it, or say go ahead; nothing changes before."), "{posted}");
        assert!(planned_since(root, DAY, "09:00", started) && !planned_since(root, DAY, "10:00", started));
        assert!(!root.join("notes/Trip ideas.md").exists());
        // A look with nothing pressed changes nothing.
        look(root, "Otis").unwrap();
        assert_eq!(day(&server), posted);

        press_and_look(&server, START);
        let wf = the_plan(&server);
        assert_eq!((wf.status, wf.steps[0].state, wf.steps[1].state, wf.steps[2].state), (Status::Waiting, StepState::Done, StepState::WaitsForMe, StepState::ToDo));
        assert!(root.join("notes/Trip ideas.md").exists());
        // The change to Trip waits: the note reads as before.
        assert!(server.journal.read_note("Trip").unwrap().file.content.contains("## Ideas"));
        let waiting = day(&server);
        assert!(waiting.contains("workflow waiting -->") && waiting.contains("✓ 1. Start Trip ideas with the ideas\n○ 2. Take the ideas out of Trip ⟵ waits for you: 1 change to approve or reject on [Trip](notes/Trip.md)\n○ 3."), "{waiting}");
        let view = summaries(root).unwrap();
        assert_eq!((view.active.len(), view.active[0].status.as_str(), view.active[0].actions.clone()), (1, "waiting", vec![CHECK.to_owned(), CANCEL.to_owned()]));
        assert_eq!(view.active[0].undoes, ["withdraws 1 suggestion waiting on Trip", "deletes the note Trip ideas"]);
        assert_eq!(view.active[0].steps[1].waits[0].left, 1);
        // Looked at again before I settled it: it still waits.
        look(root, "Otis").unwrap();
        assert_eq!(the_plan(&server).status, Status::Waiting);

        approve(&server, "Trip", "## Plan\n\n- Book the ferry\n");
        look(root, "Otis").unwrap();
        assert!(all_active(root).is_empty());
        let view = summaries(root).unwrap();
        assert_eq!((view.done.len(), view.done[0].status.as_str(), view.done[0].note.as_str()), (1, "finished", "Done: Start Trip ideas with the ideas; Take the ideas out of Trip; Make Trip ideas teal."));
        assert!(fs::read_to_string(root.join("notes/Trip ideas.md")).unwrap().contains("color: teal"));
        let finished = day(&server);
        assert!(finished.contains("workflow finished -->") && finished.contains("✓ 3. Make Trip ideas teal\n\nDone: "), "{finished}");
    }

    #[test]
    fn undo_all_puts_back_what_the_steps_did_last_first() {
        let (_dir, server) = server();
        let root = server.journal.root();
        plan(&server, &split()).unwrap();
        press_and_look(&server, START);
        // While the change waits: it is withdrawn, and the note made is deleted.
        press_and_look(&server, CANCEL);
        assert!(all_active(root).is_empty());
        assert_eq!(changes_left(root, "Trip"), 0);
        assert!(!root.join("notes/Trip ideas.md").exists());
        let cancelled = day(&server);
        assert!(cancelled.contains("workflow finished -->") && cancelled.contains("○ ~~1. Start Trip ideas with the ideas~~ (undone)") && cancelled.contains("Cancelled: withdrew 1 suggestion waiting on Trip; deleted Trip ideas, which the workflow made."), "{cancelled}");
    }

    #[test]
    fn a_change_i_approved_is_offered_back_and_a_note_i_changed_stays() {
        let (_dir, server) = server();
        let root = server.journal.root();
        plan(&server, &split()).unwrap();
        press_and_look(&server, START);
        approve(&server, "Trip", "## Plan\n\n- Book the ferry\n");
        // I write in the note the plan made, before its last step runs.
        let page = server.journal.read_note("Trip ideas").unwrap();
        server.journal.write_note("Trip ideas", "- A kayak day\n- A lighthouse walk\n", page.file.mtime, false).unwrap();
        look(root, "Otis").unwrap();
        // The step that would change it finds it changed, and the plan pauses there.
        let wf = the_plan(&server);
        assert_eq!((wf.status, wf.note.as_str()), (Status::Paused, "Trip ideas changed since the plan read it, so step 3 didn't run."));
        assert_eq!(summaries(root).unwrap().active[0].undoes, ["offers 1 change back on Trip, for you to approve", "leaves the note Trip ideas as it is: changed since it was made"]);
        press_and_look(&server, CANCEL);
        assert!(root.join("notes/Trip ideas.md").exists());
        assert_eq!(changes_left(root, "Trip"), 1);
        assert!(day(&server).contains("Cancelled: offered 1 change on Trip to put its document back; left: Trip ideas changed since it was made, so it stays."), "{}", day(&server));
    }

    #[test]
    fn a_paused_plan_resumes_with_my_notes_as_they_are_or_ends_keeping_what_is_done() {
        let (_dir, server) = server();
        let root = server.journal.root();
        plan(&server, &split()).unwrap();
        // The note changes between the plan and Start: its step doesn't run.
        let page = server.journal.read_note("Trip").unwrap();
        server.journal.write_note("Trip", "## Plan\n\n- Book the ferry\n- Pack\n\n## Ideas\n\n- A kayak day\n", page.file.mtime, false).unwrap();
        press_and_look(&server, START);
        let wf = the_plan(&server);
        assert_eq!((wf.status, wf.steps[0].state, wf.steps[1].state), (Status::Paused, StepState::Done, StepState::ToDo));
        assert!(day(&server).contains("workflow paused -->") && day(&server).contains("Paused: Trip changed since the plan read it, so step 2 didn't run. Resume, End here, or Undo all."), "{}", day(&server));
        press_and_look(&server, RESUME);
        assert_eq!(the_plan(&server).status, Status::Waiting);
        press_and_look(&server, PAUSE);
        assert_eq!(the_plan(&server).note, "Paused by you.");
        press_and_look(&server, KEEP);
        assert!(all_active(root).is_empty());
        assert!(day(&server).contains("Kept as it is: the steps done stay, the rest were dropped."));
        // What was drafted still waits for me, and the note made stays.
        assert_eq!(changes_left(root, "Trip"), 1);
        assert!(root.join("notes/Trip ideas.md").exists());
    }

    #[test]
    fn a_plan_that_cannot_run_is_refused_and_a_new_one_takes_the_old_ones_place() {
        let (_dir, server) = server();
        let root = server.journal.root();
        let step = |tool: &str, input: Value| json!({ "tool": tool, "input": input, "says": "Do it" });
        let refused = |steps: Vec<Value>| plan(&server, &json!({ "title": "A task", "steps": steps })).unwrap_err();
        assert!(refused(vec![step("reply", json!({ "text": "x" }))]).contains("reply isn't a tool a plan can call"));
        assert!(refused(vec![step("edit_note", json!({ "title": "Nowhere", "content": "x" }))]).contains("no note is titled Nowhere"));
        assert!(refused(vec![step("edit_note", json!({ "title": "Trip", "old": "not in it", "new": "x" }))]).contains("doesn't have that text"));
        assert!(refused(vec![step("create_note", json!({ "title": "Trip" }))]).contains("there is a note titled Trip already"));
        assert!(refused(vec![step("merge_note", json!({ "title": "Trip" }))]).contains("`written` true"));
        assert!(refused(vec![step("file_in_index", json!({ "item": "Trip", "index": "Travel" }))]).contains("no index is titled Travel"));
        assert!(refused((0..13).map(|n| step("create_note", json!({ "title": format!("Note {n}") }))).collect()).contains("at most 12 steps"));
        assert!(plan(&server, &json!({ "title": "A task", "steps": [{ "tool": "create_note", "input": { "title": "Other" }, "says": "x", "after": [1] }] })).unwrap_err().contains("`after` is the numbers of earlier steps"));
        assert!(all_active(root).is_empty() && !day(&server).contains("workflow"));
        // Outside a thread of the app, no plan: the changes are made one by one.
        let outside = Server { asked: None, changed: Default::default(), journal: Journal::open(root).unwrap(), cache: server.cache.clone(), drafts: None, secrets: None, thread: None, outside: Default::default(), meaning: None, python: false };
        assert!(plan(&outside, &split()).unwrap_err().starts_with("A plan is made only when I ask in a thread in Todayd"));
        // A step may name what a step before it makes: an index, and a note filed in it.
        plan(&server, &json!({ "title": "File it", "steps": [step("create_index", json!({ "title": "Travel" })), step("file_in_index", json!({ "item": "Trip", "index": "Travel" }))] })).unwrap();
        let first = the_plan(&server).id;
        // Planned again before it starts: the new plan takes its place.
        plan(&server, &split()).unwrap();
        assert_eq!(all_active(root).len(), 1);
        assert_ne!(the_plan(&server).id, first);
        let text = day(&server);
        assert!(text.contains("workflow finished -->\n**Plan: File it**") && text.contains("Replaced by the plan below.") && text.contains("workflow planned -->\n**Plan: Split Trip**"), "{text}");
        // Once started it is steered, not planned again.
        press_and_look(&server, START);
        assert!(plan(&server, &split()).unwrap_err().contains("is waiting already"));
    }

    #[test]
    fn my_word_in_the_thread_steers_the_plan_at_the_next_look() {
        let (_dir, server) = server();
        let root = server.journal.root();
        assert!(steer(&server, &json!({ "action": "start" })).unwrap().starts_with("There's no plan in this thread."));
        assert_eq!(list(&server).unwrap(), "No plan is open. Those finished in the last 30 days are in [Workflows](todayd:workflows).");
        plan(&server, &split()).unwrap();
        assert_eq!(steer(&server, &json!({ "action": "resume" })).unwrap(), "It's planned: that doesn't apply now.");
        assert!(steer(&server, &json!({ "action": "all" })).unwrap().contains("mine to approve or reject"));
        assert!(steer(&server, &json!({ "action": "start" })).unwrap().starts_with("Started: the steps run once your answer is in"));
        // Nothing ran in the run itself: the app does, once the answer is in.
        assert_eq!(the_plan(&server).status, Status::Planned);
        look(root, "Otis").unwrap();
        assert_eq!(the_plan(&server).status, Status::Waiting);
        let listed = list(&server).unwrap();
        assert!(listed.starts_with(&format!("- “Split Trip”, waiting for me: 1 of 3 steps done; asked in [the 09:00 thread on {DAY}]({DAY}.md#09:00). Waits for me: 1 change on Trip.")) && listed.ends_with("give me that link."), "{listed}");
        // Another plan that changes a note this one changes is blocked until this one is resolved.
        let other = Server { asked: Some((DAY.to_owned(), "11:00".to_owned())), changed: Default::default(), journal: Journal::open(root).unwrap(), cache: server.cache.clone(), drafts: Some("Otis".to_owned()), secrets: None, thread: None, outside: Default::default(), meaning: None, python: false };
        fs::write(root.join(format!("{DAY}.md")), format!("{}\n<!-- entry 11:00 sent -->\n// make the trip note blue\n", day(&server))).unwrap();
        let blocked = plan(&other, &json!({ "title": "Blue Trip", "steps": [{ "tool": "set_note", "input": { "title": "Trip", "color": "blue" }, "says": "Make Trip blue" }] })).unwrap_err();
        assert!(blocked.starts_with("Blocked: the plan “Split Trip”") && blocked.contains("both change trip"), "{blocked}");
    }

    #[test]
    fn a_run_in_a_thread_changes_one_note_three_times_at_most_and_plans_the_rest() {
        let (_dir, server) = server();
        let call = |server: &Server, name: &str, args: Value| rpc::call(server, name, &args).unwrap();
        // The note the journal starts with was made before the run: nothing is counted yet.
        server.changed.borrow_mut().clear();
        call(&server, "set_note", json!({ "title": "Trip", "color": "teal" })).unwrap();
        call(&server, "set_note", json!({ "title": "trip", "color": "blue" })).unwrap();
        // Reading, and filing, which changes no note, are never counted.
        call(&server, "create_index", json!({ "title": "Travel" })).unwrap();
        call(&server, "file_in_index", json!({ "item": "Trip", "index": "Travel" })).unwrap();
        call(&server, "read_note", json!({ "title": "Trip" })).unwrap();
        // A second note is a plan's: nothing is made.
        let second = call(&server, "create_note", json!({ "title": "Trip ideas" })).unwrap_err();
        assert!(second.starts_with("That would be this answer's change to a second note (trip was changed already)") && second.contains("`start_workflow`"), "{second}");
        assert!(!server.journal.root().join("notes/Trip ideas.md").exists());
        // So is a fourth change to the one.
        call(&server, "edit_note", json!({ "title": "Trip", "old": "- Book the ferry", "new": "- Book the early ferry" })).unwrap();
        assert!(call(&server, "set_note", json!({ "title": "Trip", "color": "green" })).unwrap_err().starts_with("That would be this answer's fourth change to one note"));
        // A plan's own steps aren't a run's, and a server outside the app counts nothing.
        plan(&server, &split()).unwrap();
        press_and_look(&server, START);
        assert!(server.journal.root().join("notes/Trip ideas.md").exists());
        let outside = Server { asked: None, changed: Default::default(), journal: Journal::open(server.journal.root()).unwrap(), cache: server.cache.clone(), drafts: None, secrets: None, thread: None, outside: Default::default(), meaning: None, python: false };
        for title in ["One", "Two", "Three"] {
            call(&outside, "create_note", json!({ "title": title })).unwrap();
        }
    }

    #[test]
    fn what_an_undo_would_do_is_said_as_it_will_go_a_note_made_then_changed_by_the_plan_is_deleted() {
        let (_dir, server) = server();
        let made = json!({ "title": "Two kayaks", "steps": [
            { "says": "Make the note Kayak hire", "tool": "create_note", "input": { "title": "Kayak hire" } },
            { "says": "Make Kayak hire teal", "tool": "set_note", "input": { "title": "Kayak hire", "color": "teal" } },
        ] });
        plan(&server, &made).unwrap();
        press_and_look(&server, START);
        let root = server.journal.root();
        let done = read_all(&dir(root).join("done")).pop().unwrap();
        assert_eq!(done.status, Status::Finished);
        // Last first: the colour is put back, and the note, then as it was made, is deleted.
        let mut later = Later::new();
        let effects: Vec<Effect> = done.steps.iter().rev().filter_map(|step| step.undo.as_ref()).flat_map(|undo| preview(&server.journal, undo, &mut later)).collect();
        let words = undo::words(&effects).join("; ");
        assert!(words.contains("deletes the note Kayak hire") && !words.contains("stays"), "{words}");
        assert!(root.join("notes/Kayak hire.md").exists(), "a preview writes nothing");
        // Changed by me since, it stays, and the preview says so.
        let page = server.journal.read_note("Kayak hire").unwrap();
        server.journal.write_note("Kayak hire", "Two seats.\n", page.file.mtime, false).unwrap();
        let mut later = Later::new();
        let effects: Vec<Effect> = done.steps.iter().rev().filter_map(|step| step.undo.as_ref()).flat_map(|undo| preview(&server.journal, undo, &mut later)).collect();
        let words = undo::words(&effects).join("; ");
        assert!(!words.contains("deletes"), "{words}");
    }

    #[test]
    fn a_finished_plan_is_undone_only_at_my_yes_in_a_later_run() {
        let (_dir, server) = server();
        let root = server.journal.root();
        assert!(undo_finished(&server, &json!({ "confirm": true })).unwrap().starts_with("No finished plan of this thread is kept"));
        plan(&server, &json!({ "title": "Start a note", "steps": [{ "tool": "create_note", "input": { "title": "Packing", "content": "- A stove\n" }, "says": "Start Packing" }] })).unwrap();
        press_and_look(&server, START);
        assert!(all_active(root).is_empty() && root.join("notes/Packing.md").exists());
        // Asked to undo: said first, and a yes in the same run does nothing more.
        let would = undo_finished(&server, &json!({ "confirm": false })).unwrap();
        assert_eq!(would, "Undoing “Start a note” would: deletes the note Packing. Tell me this and ask; undo it only at my yes in a new message, with `confirm` true.");
        assert_eq!(undo_finished(&server, &json!({ "confirm": true })).unwrap(), would);
        assert!(root.join("notes/Packing.md").exists());
        // A later run is another process: as if said by one.
        let file = dir(root).join("done").join(format!("{}.json", read_all(&dir(root).join("done"))[0].id));
        fs::write(&file, fs::read_to_string(&file).unwrap().replace(&format!("\"undo_said_at\": {}", std::process::id()), "\"undo_said_at\": 1")).unwrap();
        assert_eq!(undo_finished(&server, &json!({ "confirm": true })).unwrap(), "Undone: deleted Packing, which the workflow made.");
        assert!(!root.join("notes/Packing.md").exists());
        assert_eq!(undo_finished(&server, &json!({ "confirm": true })).unwrap(), "“Start a note” was undone already.");
    }

    #[test]
    fn a_plan_whose_thread_is_gone_pauses_and_is_managed_from_the_view() {
        let (_dir, server) = server();
        let root = server.journal.root();
        plan(&server, &split()).unwrap();
        press_and_look(&server, START);
        fs::write(root.join(format!("{DAY}.md")), "").unwrap();
        look(root, "Otis").unwrap();
        let view = summaries(root).unwrap();
        assert_eq!((view.active[0].status.as_str(), view.active[0].orphaned, view.active[0].gone.as_str(), view.active[0].from.is_none()), ("paused", true, "Thread deleted", true));
        assert!(act(root, &view.active[0].id, START).unwrap_err().contains("doesn't apply now"));
        act(root, &view.active[0].id, CANCEL).unwrap();
        look(root, "Otis").unwrap();
        assert!(all_active(root).is_empty() && !root.join("notes/Trip ideas.md").exists());
    }
}
