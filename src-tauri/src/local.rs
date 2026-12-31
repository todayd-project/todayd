//! A local journal's agent, in the app (docs/epics/local-agent.md,
//! LOCAL-2): on Send in a journal with no pod, the program picked for this
//! computer is started for each request sent (`todayd_core::local`), and
//! what it answers is written under the post.
//!
//! The page is told as it is by a pod's agent, with the same event
//! (`agent-answers`: being written, with what the program is doing; then
//! written, ended or failed), and the day's change as any write of the
//! app's own (`written-here`), so the editor needs nothing of its own for
//! a local journal. Stop and "ask again" come in by the pod's commands
//! (`pod::agent_stop`, `pod::agent_again`), which turn here for a journal
//! with no pod.
//!
//! Which program answers, and the agent's name, are this computer's
//! (`state.json`, beside its preferences): the program is the computer's,
//! and one pick serves its local journals. Off until one is picked. So are
//! the model it answers with and the depth of its thought, kept for each
//! program, so that a change of program and back loses neither.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use chrono::Local;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use todayd_core::{
    journal::{Error, Journal, Result},
    local::{self, Ask, Asked, Failure, Program, Progress},
    notes,
    requests::Triggers,
    settings,
    sync::api::{AnswerState, ThreadAnswer},
};
use tokio::sync::Notify;

use crate::{AppState, config_dir, meaning, pod, prefs};

/// The program that answers in this computer's local journals: its id
/// (`claude`), or nothing for none.
const PROGRAM: &str = "local_agent";
/// The agent's name in them.
const NAME: &str = "local_agent_name";
/// The model each program answers with, by the program's id: a name of the
/// program's, or "" for the program's own choice. A program with none kept
/// is given the middle model of those it offers (`local::preferred`).
const MODELS: &str = "local_agent_models";
/// The depth of thought each program is asked for, by its id; the middle
/// one where none is kept (`local::effort`).
const EFFORTS: &str = "local_agent_efforts";
/// Whether the agent may run Python on this computer (`run_python`, in a
/// sandbox: `todayd_mcp`'s `python`): off until I turn it on.
const PYTHON: &str = "local_python";
/// Whether the offer of an agent was answered on this computer, with a
/// pick or with "Not now": it is made once (`offer`).
const ASKED: &str = "local_agent_asked";
/// The row over today that says an agent can be set up, once the offer
/// was turned down (`nudge_due`): how many times its × was pressed
/// (`closed`) and the day of the last (`at`, `YYYY-MM-DD`).
const NUDGE: &str = "local_agent_nudge";
/// The days after each × at which the row is back, each counted from that
/// ×; after the last it stays away (the developer, 2026-12-31: "a few
/// reminders: 1 days later, 3 days, 7 days, 14 days, and 30 days later").
const NUDGE_WAITS: [i64; 5] = [1, 3, 7, 14, 30];
/// Its name until I give it one: the one a pod has (`DEFAULT_NAME` in `pod/src/agent/mod.rs`).
const DEFAULT_NAME: &str = "Ada";

/// Tries at a write of the day: the editor may save it between our read
/// and our write (`journal::write_text`, by the file's mtime).
const TRIES: usize = 5;

/// How many days back a local journal's days get their subtitle and
/// summary: yesterday and the 13 before it (the developer, 2026-12-25:
/// each is a run on my account with the program, so the last 14 days to
/// start, not the whole journal).
const SUBTITLES_BACK: u32 = 14;
/// How often the open local journal is looked at for days without a
/// subtitle: a day that ends is given one within this.
const SUBTITLES_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Tells the subtitles' routine to look now: a journal was opened.
static SUBTITLES_LOOK: LazyLock<Notify> = LazyLock::new(Notify::new);

/// The runs under way, each with what stops it: by journal, day and the
/// thread's entry's time.
static RUNNING: LazyLock<Mutex<HashMap<(PathBuf, String, String), Arc<Notify>>>> = LazyLock::new(Mutex::default);

/// The program picked on this computer, if it is one Todayd knows.
fn picked(dir: &Path) -> Option<Program> {
    Program::from_id(prefs::value(dir, PROGRAM)?.as_str()?)
}

fn name(dir: &Path) -> String {
    prefs::value(dir, NAME).and_then(|v| v.as_str().map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned)).unwrap_or_else(|| DEFAULT_NAME.to_owned())
}

/// What is kept under `key` for `program`.
fn kept(dir: &Path, key: &str, program: Program) -> Option<String> {
    Some(prefs::value(dir, key)?.get(program.id())?.as_str()?.to_owned())
}

fn keep(dir: &Path, key: &str, program: Program, value: &str) -> Result<()> {
    let mut all = prefs::value(dir, key).filter(Value::is_object).unwrap_or_else(|| json!({}));
    all[program.id()] = json!(value);
    prefs::set_value(dir, key, all)
}

/// Whether I turned Python on for this computer.
fn python_on(dir: &Path) -> bool {
    prefs::value(dir, PYTHON).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// The model a run of `program`, installed as `file`, is given: the one
/// kept, or the middle one of those it offers; `None` leaves the program
/// its own choice, which I picked or which is all there is until I pick.
async fn model(dir: &Path, program: Program, file: &Path) -> Option<String> {
    match kept(dir, MODELS, program) {
        Some(name) => Some(name).filter(|name| local::model_name(name)),
        None => local::preferred(program, &local::models(program, file).await),
    }
}

/// Whether the journal at `root` is answered here: it has no pod.
pub(crate) fn is_local(app: &AppHandle, root: &Path) -> bool {
    config_dir(app).is_ok_and(|dir| !pod::has_pod(&dir, root))
}

/// The agent of the open journal, if it is a local one with a program
/// picked: its id and name, as a pod gives its agent's, so the editor
/// offers Ask and shows its answers' name.
#[derive(Debug, Serialize)]
pub struct LocalAgent {
    id: &'static str,
    name: String,
    program: Program,
    title: &'static str,
}

#[tauri::command(async)]
pub fn local_agent(app: AppHandle, state: State<AppState>) -> Result<Option<LocalAgent>> {
    let dir = config_dir(&app)?;
    let journal = state.journal()?;
    if pod::has_pod(&dir, journal.root()) {
        return Ok(None);
    }
    Ok(picked(&dir).map(|program| LocalAgent { id: local::AGENT, name: name(&dir), program, title: program.title() }))
}

/// The text of the day `date`, or of a note's threads when `date` is their
/// key (`notes::threads_key`), which stands for a date wherever a run
/// takes one, as on the pod (LOCAL-11).
fn read(journal: &Journal, date: &str) -> Result<todayd_core::journal::FileText> {
    match notes::threads_of(date) {
        Some(note) => journal.read_threads(note),
        None => journal.read_day(date),
    }
}

/// What a run in the thread created at `created` of `date` is given
/// beside the thread: its day in outline, or under a note the note.
fn given(journal: &Journal, date: &str, created: &str) -> local::Outline {
    match notes::threads_of(date) {
        Some(name) => journal.read_note(name).map(|note| local::note(notes::title_of(name, &note.meta), &note.meta.summary, &note.file.content)).unwrap_or_default(),
        None => journal.read_day(date).map(|day| local::outline(&day.content, created)).unwrap_or_default(),
    }
}

/// Starts a run for each request of the day `date` (or of the note's
/// threads it is the key of) that was sent and isn't being answered. Nothing for a journal with a pod, or with no program
/// picked. The page calls it once the day is saved, after Send.
#[tauri::command]
pub async fn local_ask(app: AppHandle, state: State<'_, AppState>, date: String) -> Result<()> {
    let dir = config_dir(&app)?;
    let journal = state.journal()?;
    if pod::has_pod(&dir, journal.root()) {
        return Ok(());
    }
    // A plan's button pressed on the page is saved as a request sent is: its word is on the plan's post, for the look to take.
    workflows_look(&app, journal.root()).await;
    let name = name(&dir);
    let triggers = Triggers::new(&settings::read(journal.root()).triggers, &name);
    let text = read(&journal, &date)?.content;
    let Some(program) = picked(&dir) else {
        // No program is picked, so nothing will answer: said where each request is, which waits for Ask again as after a run that failed, and isn't left `sent` to be answered whenever one is picked.
        for asked in local::asked(&text, &triggers) {
            change(&journal, &date, |day| local::waiting_again(day, &asked))?;
            written(&app, journal.root(), &date);
            if pod::is_open(&app, journal.root()) {
                let answer = ThreadAnswer { date: date.clone(), entry: asked.entry, created: asked.created.clone(), state: AnswerState::Failed { message: local::NO_AGENT.to_owned(), instead: None } };
                let _ = app.emit("agent-answers", json!({ "answers": [answer], "all": false }));
            }
        }
        return Ok(());
    };
    for asked in local::asked(&text, &triggers) {
        let key = (journal.root().to_owned(), date.clone(), asked.created.clone());
        let stop = Arc::new(Notify::new());
        {
            // One run a thread: a request sent while its thread is being answered waits for the next Send.
            let mut running = RUNNING.lock().unwrap();
            if running.contains_key(&key) {
                continue;
            }
            running.insert(key.clone(), stop.clone());
        }
        let (app, journal, date, name) = (app.clone(), journal.clone(), date.clone(), name.clone());
        tauri::async_runtime::spawn(async move {
            answer(&app, &journal, &date, program, &name, &asked, &stop).await;
            RUNNING.lock().unwrap().remove(&key);
        });
    }
    Ok(())
}

/// Stops the run in the thread of the entry created at `created`, if one
/// is under way.
pub(crate) fn stop(root: &Path, date: &str, created: &str) {
    if let Some(stop) = RUNNING.lock().unwrap().get(&(root.to_owned(), date.to_owned(), created.to_owned())) {
        stop.notify_one();
    }
}

/// Asks again in the thread of the entry created at `created`, after a run
/// that failed: its request, which the failure left unsent, is sent again.
pub(crate) async fn again(app: &AppHandle, state: State<'_, AppState>, date: &str, created: &str) -> Result<()> {
    let dir = config_dir(app)?;
    let journal = state.journal()?;
    let triggers = Triggers::new(&settings::read(journal.root()).triggers, &name(&dir));
    change(&journal, date, |text| local::sent_again(text, created, &triggers))?;
    written(app, journal.root(), date);
    local_ask(app.clone(), state, date.to_owned()).await
}

/// One run, from its first word to the page to the day's change.
async fn answer(app: &AppHandle, journal: &Journal, date: &str, program: Program, name: &str, asked: &Asked, stop: &Notify) {
    let tell = |state: AnswerState| {
        if pod::is_open(app, journal.root()) {
            let answer = ThreadAnswer { date: date.to_owned(), entry: asked.entry, created: asked.created.clone(), state };
            let _ = app.emit("agent-answers", json!({ "answers": [answer], "all": false }));
        }
    };
    let started = std::time::SystemTime::now();
    let writing = |tools: Vec<String>| AnswerState::Writing { replies: Vec::new(), post: asked.post, tools, thinking: None, stop: true };
    tell(writing(Vec::new()));
    let thread_key = format!("{date} {}", asked.created);
    // The program's name for this run's session, once it says it.
    let mut session: Option<String> = None;
    // The day as the run was given it, kept with the session.
    let mut day = local::Outline::default();
    // Whether the session had read strangers' writing before this run, and the file the journal's server makes if this run does (`todayd-mcp --mark`).
    let mut read_before = false;
    let mut mark: Option<PathBuf> = None;
    // What stands before the prompt whatever is asked, as the pod's agent has it at the start of every conversation: my memory, and the skills I wrote.
    let standing = local::standing(journal);
    let result = match (local::find(program), mcp(), folder(app, journal.root()), config_dir(app)) {
        (None, ..) => Err(Failure::NotFound),
        (_, None, ..) => Err(Failure::Other("the app couldn't find its own program, which gives it the journal".to_owned())),
        (_, _, Err(e), _) | (_, _, _, Err(e)) => Err(Failure::Other(e.message)),
        (Some(file), Some(mut mcp), Ok(folder), Ok(dir)) => {
            // What the journal's server is told beside the journal: where this computer keeps the journal's tool secrets, for my calendar; and the thread asked in, which a memory made in it links to (none under a note, which is no day's, as on the pod).
            mcp.extend(["--secrets".to_owned(), todayd_core::registry::secrets_dir(&dir, journal.root()).to_string_lossy().into_owned()]);
            if notes::threads_of(date).is_none() {
                mcp.extend(["--thread".to_owned(), todayd_core::daylinks::entry_target(date, &asked.created)]);
            }
            // And the thread itself, under a note too: where a plan of several steps is posted (LOCAL-18).
            mcp.extend(["--asked-in".to_owned(), format!("{date}#{}", asked.created)]);
            // What a page says stays in a session: the server is to say when this run reads one, and a session that did starts marked (below).
            let made = folder.join(format!("read-{}-{}", std::process::id(), started.duration_since(std::time::UNIX_EPOCH).map(|at| at.as_nanos()).unwrap_or_default()));
            mcp.extend(["--mark".to_owned(), made.to_string_lossy().into_owned()]);
            mark = Some(made);
            let model = model(&dir, program, &file).await;
            let effort = local::effort(program, kept(&dir, EFFORTS, program).as_deref());
            // Python only where I turned it on and a program can run in the sandbox: never offered to fail, never run outside one.
            let python = python_on(&dir) && tauri::async_runtime::spawn_blocking(todayd_mcp::python_unavailable).await.is_ok_and(|why| why.is_none());
            let now = Local::now();
            let (today, weekday) = (now.format("%Y-%m-%d").to_string(), now.format("%A").to_string());
            // A follow-up in a thread the program answered goes on with that session, sent only what is new (LOCAL-8).
            let kept = local::session(&folder, &thread_key);
            let more = kept.as_ref().and_then(|session| Some((session, session.more(program, &asked.thread)?)));
            // The thread's day in outline, or its note, as the pod's agent is given them with every reply: whole to a new session, what changed to one that goes on.
            let note = notes::threads_of(date).is_some();
            day = given(journal, date, &asked.created);
            // Search by meaning, if it is on for this journal: the model is up before the program starts and
            // isn't stopped for being idle while this is held, to the run's end (meaning.rs).
            let embedding = meaning::for_run(app, journal.root()).await;
            let meant = embedding.as_ref().map(|model| (model.url.as_str(), model.vectors.as_path()));
            let mut tools: Vec<String> = Vec::new();
            let mut progress = |step| match step {
                // What it does now, once while it goes on doing it.
                Progress::Tool(words) => {
                    if tools.last().map(String::as_str) != Some(words) {
                        tools.push(words.to_owned());
                        tell(writing(tools.clone()));
                    }
                }
                Progress::Session(id) => session = Some(id),
            };
            let mut result = None;
            if let Some((kept, more)) = more {
                let since = kept.since(&day, &asked.created);
                let prompt = if note { local::prompt_more_note(&today, &weekday, &since, more) } else { local::prompt_more(&today, &weekday, &since, more) };
                // My memory and my skills again only if they read otherwise than the session was given them.
                let prompt = local::with_standing_since(kept.standing_since(&standing), &prompt);
                let marked: Vec<String> = mcp.iter().cloned().chain(kept.outside.then(|| "--outside".to_owned())).collect();
                let ask = Ask { program: &file, mcp: &marked, journal: journal.root(), folder: &folder, name, prompt: &prompt, model: model.as_deref(), effort, resume: Some(&kept.id), meaning: meant, python };
                // A session that is gone, or refused, is no failure of the ask: the thread is sent whole to a new one.
                result = Some(local::run(program, &ask, &mut progress, stop).await).filter(|result| !matches!(result, Err(Failure::Other(_) | Failure::Empty)));
                read_before = result.is_some() && kept.outside;
            }
            match result {
                Some(result) => result,
                None => {
                    let prompt = if note { local::prompt_note(&today, &weekday, &day, &asked.thread) } else { local::prompt(&today, &weekday, date, &day, &asked.thread) };
                    let prompt = local::with_standing(&standing, &prompt);
                    let ask = Ask { program: &file, mcp: &mcp, journal: journal.root(), folder: &folder, name, prompt: &prompt, model: model.as_deref(), effort, resume: None, meaning: meant, python };
                    local::run(program, &ask, &mut progress, stop).await
                }
            }
        }
    };
    // Whether the session holds strangers' writing now; the server's file has said its one thing.
    let outside = read_before || mark.as_ref().is_some_and(|mark| mark.exists());
    if let Some(mark) = &mark {
        let _ = std::fs::remove_file(mark);
    }
    let rest = local::rest(name, program);
    // The day as the run left it: what it suggested deleting there is found by this text (below).
    let before = notes::threads_of(date).is_none().then(|| read(journal, date).ok()).flatten().map(|day| day.content);
    let outcome = match result {
        Ok(text) => {
            let now = Local::now().naive_local();
            let stamp = if now.format("%Y-%m-%d").to_string() == date { now.format("%H:%M").to_string() } else { now.format("%Y-%m-%d %H:%M").to_string() };
            // Its links to notes put right, as the pod's agent's and `todayd-mcp`'s are.
            let text = journal.note_links_found("", &text, None).text;
            // A plan made ends the run with its post, as on the pod: the post says it all, and the request is answered by it.
            let planned = todayd_mcp::workflow::planned_since(journal.root(), date, &asked.created, started);
            match change(journal, date, |day| if planned { local::passed(day, asked) } else { local::answered(day, asked, &stamp, &rest, &text) }) {
                Ok(()) => {
                    // The session has seen the thread as it now stands, the answer with it, and the day, my memory and my skills as the run was given them (a memory the run itself wrote is given again with the next follow-up).
                    if let (Some(id), Ok(folder), Ok(now)) = (&session, folder(app, journal.root()), read(journal, date)) {
                        let seen = local::thread(&now.content, &asked.created).map(|thread| local::Session::new(program, id, &thread, &day).knowing(&standing).having_read(outside));
                        let _ = local::keep_session(&folder, &thread_key, seen);
                    }
                    AnswerState::Written
                }
                Err(e) => AnswerState::Failed { message: format!("The answer couldn't be written: {}", e.message), instead: None },
            }
        }
        Err(why) => {
            // The request waits for Ask again.
            let _ = change(journal, date, |day| local::waiting_again(day, asked));
            match why {
                Failure::Stopped => AnswerState::Ended,
                why => AnswerState::Failed { message: why.said(program), instead: None },
            }
        }
    };
    // A deletion the program suggested on the day is kept as it ran, by the day's text then (`todayd-mcp`'s `propose_delete`):
    // the request's marker changed since, and an answer joined its thread, so it is made to stand by the day as it is now,
    // as the pod does for its agent's (`suggestions::carried`). Else "delete this thread" left nothing to confirm.
    if let (Some(before), Ok(now)) = (before, read(journal, date)) {
        let _ = todayd_core::suggestions::carry(journal.root(), &format!("{date}.md"), local::AGENT, &before, &now.content);
    }
    // And what the program wrote through the journal's server, another process: a note, a change drafted to one.
    let mut paths = local::written_since(journal.root(), started);
    paths.retain(|path| *path != format!("{date}.md"));
    if !paths.is_empty() && pod::is_open(app, journal.root()) {
        let _ = app.emit("written-here", paths);
    }
    written(app, journal.root(), date);
    tell(outcome);
    // My word on a plan in the run (`steer_workflow`) is taken now that the answer is in.
    workflows_look(app, journal.root()).await;
}

/// Gives the open local journal's past days their subtitle and summary
/// while the app runs (docs/epics/local-agent.md, LOCAL-21), as a pod's
/// routine does for its journals (`pod/src/agent/subtitles.rs`): at start,
/// when a journal is opened (`look_subtitles`) and every
/// `SUBTITLES_EVERY`, each of the last `SUBTITLES_BACK` days with a log
/// and no subtitle or no summary is asked of the program picked, the
/// latest first, one at a time, with no tools (`local::subtitle`). A day
/// that failed is tried again the next day. Nothing for a journal with a
/// pod, or with no program picked. Started once, at the app's start.
pub(crate) fn write_subtitles(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Days whose subtitle failed today, by journal: tried again tomorrow.
        let mut failed: (String, std::collections::HashSet<(PathBuf, chrono::NaiveDate)>) = (String::new(), Default::default());
        loop {
            subtitles_look(&app, &mut failed).await;
            tokio::select! {
                () = SUBTITLES_LOOK.notified() => {}
                () = tokio::time::sleep(SUBTITLES_EVERY) => {}
            }
        }
    });
}

/// Has the subtitles' routine look now.
pub(crate) fn look_subtitles() {
    SUBTITLES_LOOK.notify_one();
}

async fn subtitles_look(app: &AppHandle, failed: &mut (String, std::collections::HashSet<(PathBuf, chrono::NaiveDate)>)) {
    let (Ok(dir), Ok(journal)) = (config_dir(app), app.state::<AppState>().journal()) else { return };
    if pod::has_pod(&dir, journal.root()) {
        return;
    }
    let Some(program) = picked(&dir) else { return };
    let (Some(file), Ok(folder)) = (local::find(program), folder(app, journal.root())) else { return };
    // Apart from a thread's runs: no file one leaves (its server's, its rules) is read here.
    let folder = folder.join("subtitles");
    let today = todayd_core::journal::today(settings::read(journal.root()).day_start);
    if failed.0 != today {
        *failed = (today.clone(), Default::default());
    }
    let Ok(today) = todayd_core::journal::parse_date(&today) else { return };
    let days = {
        let journal = journal.clone();
        tauri::async_runtime::spawn_blocking(move || todayd_core::subtitles::wanting(&journal, today, SUBTITLES_BACK)).await.unwrap_or_default()
    };
    let root = journal.root().to_owned();
    let days: Vec<_> = days.into_iter().filter(|(date, _)| !failed.1.contains(&(root.clone(), *date))).collect();
    if days.is_empty() {
        return;
    }
    let (name, model) = (name(&dir), model(&dir, program, &file).await);
    let stop = Notify::new();
    for (date, keep) in days {
        // The journal may have been closed or another opened meanwhile, or the program changed.
        if app.state::<AppState>().journal().ok().is_none_or(|open| open.root() != root) || picked(&dir) != Some(program) {
            return;
        }
        let day = date.format("%Y-%m-%d").to_string();
        let Ok(text) = journal.read_day(&day).map(|file| file.content) else { continue };
        match local::subtitle(program, &file, &folder, &name, model.as_deref(), date, &text, &stop).await {
            Ok((words, summary)) => {
                let (journal, w) = (journal.clone(), (!keep).then(|| words.clone()));
                match tauri::async_runtime::spawn_blocking(move || todayd_core::subtitles::write(&journal, date, w.as_deref(), &summary)).await {
                    Ok(Ok(_)) => written(app, &root, &day),
                    Ok(Err(e)) => eprintln!("todayd: could not write {day}'s subtitle: {}", e.message),
                    Err(e) => eprintln!("todayd: could not write {day}'s subtitle: {e}"),
                }
            }
            Err(why) => {
                eprintln!("todayd: could not make {day}'s subtitle: {why}");
                failed.1.insert((root.clone(), date));
            }
        }
    }
}

/// Lets the workflows of the local journal at `root` go on
/// (docs/epics/local-agent.md, LOCAL-19): a button's word on a plan's post
/// or kept for it is taken, and the steps that can run now are run, by
/// the journal's own tools (`todayd_mcp::workflow::look`). Called where
/// something may have moved one: a day saved with a button pressed, a
/// run's end, a change approved or rejected, a button of the workflows'
/// view. Nothing for a journal with a pod, whose pod runs its plans.
pub(crate) async fn workflows_look(app: &AppHandle, root: &Path) {
    let Ok(dir) = config_dir(app) else { return };
    if pod::has_pod(&dir, root) {
        return;
    }
    let started = std::time::SystemTime::now();
    let (folder, agent) = (root.to_owned(), name(&dir));
    let mut paths = match tauri::async_runtime::spawn_blocking(move || todayd_mcp::workflow::look(&folder, &agent)).await {
        Ok(Ok(threads)) => threads,
        Ok(Err(why)) => {
            eprintln!("todayd: a workflow couldn't go on: {why}");
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    // What the steps wrote: a note made or changed, a change drafted to one.
    for path in local::written_since(root, started) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    if !paths.is_empty() && pod::is_open(app, root) {
        let _ = app.emit("written-here", paths);
    }
}

/// The local journal's workflows, for the workflows' view.
pub(crate) async fn workflows(root: &Path) -> Result<todayd_core::sync::api::Workflows> {
    let folder = root.to_owned();
    tauri::async_runtime::spawn_blocking(move || todayd_mcp::workflow::summaries(&folder)).await.map_err(|e| Error::new("io", e.to_string()))?.map_err(|why| Error::new("io", why))
}

/// A button of the workflows' view, in a local journal: its word is kept
/// and taken at once.
pub(crate) async fn workflow_act(app: &AppHandle, root: &Path, id: &str, word: &str) -> Result<String> {
    let said = todayd_mcp::workflow::act(root, id, word).map_err(|why| Error::new("invalid", why))?;
    workflows_look(app, root).await;
    Ok(said)
}

/// Tells the page that the day's file was written here, so the open
/// editor takes it in.
fn written(app: &AppHandle, root: &Path, date: &str) {
    if pod::is_open(app, root) {
        let _ = app.emit("written-here", [format!("{date}.md")]);
    }
}

/// Reads the day, applies `next` and writes it, again if the file changed
/// in between. `next` giving `None` changes nothing.
fn change(journal: &Journal, date: &str, next: impl Fn(&str) -> Option<String>) -> Result<()> {
    for _ in 0..TRIES {
        let day = read(journal, date)?;
        let Some(text) = next(&day.content) else { return Ok(()) };
        let wrote = match notes::threads_of(date) {
            Some(note) => journal.write_threads(note, &text, day.mtime, false),
            None => journal.write_day(date, &text, day.mtime, false),
        };
        match wrote {
            Ok(_) => return Ok(()),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::new("conflict", format!("{date} kept changing on disk")))
}

/// What starts the journal's server for a run: this program itself, which
/// is `todayd-mcp` when started with `--mcp` (main.rs), so the app needs
/// no second program beside it or installed by hand (LOCAL-6).
fn mcp() -> Option<Vec<String>> {
    Some(vec![own_program(std::env::current_exe().ok()?)?.to_str()?.to_owned(), "--mcp".to_owned()])
}

/// The file to start this program by, from what the system says it runs
/// from (`exe`). A program replaced while it runs, by an update or a new
/// build, is told on Linux that it runs from `… (deleted)`, which starts
/// nothing: the file now at its path is this app, newer, and is the one to
/// start (found 2026-12-24: a run's answer said it had no way to the
/// journal, the dev app having been rebuilt under it). `None` if no file
/// is there, so a run says so and doesn't go on without the journal.
fn own_program(exe: PathBuf) -> Option<PathBuf> {
    if exe.is_file() {
        return Some(exe);
    }
    let now = PathBuf::from(exe.to_str()?.strip_suffix(" (deleted)")?);
    now.is_file().then_some(now)
}

/// The folder a journal's runs happen in: this computer's, under the app's
/// cache, one per journal by its folder's path.
fn folder(app: &AppHandle, root: &Path) -> Result<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let cache = app.path().app_cache_dir().map_err(|e| Error::new("io", format!("No cache folder: {e}")))?;
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    Ok(cache.join("local-agent").join(format!("{:016x}", hasher.finish())))
}

/// What settings shows of one program: found here or not.
#[derive(Debug, Serialize, PartialEq)]
pub struct ProgramFound {
    id: &'static str,
    title: &'static str,
    provider: &'static str,
    found: bool,
    sign_in: &'static str,
}

/// This computer's local agent as settings shows it: the programs Todayd
/// knows and whether each is here, which is picked, and the name; and of
/// the picked one, the model a run is given ("" for the program's own
/// choice), those it offers, and the depth of thought with those it takes
/// (none for a program with no such setting).
#[derive(Debug, Serialize)]
pub struct LocalAgentSettings {
    programs: Vec<ProgramFound>,
    picked: Option<&'static str>,
    name: String,
    model: String,
    models: Vec<String>,
    effort: Option<&'static str>,
    efforts: &'static [&'static str],
}

/// The offer of an agent in a local journal with none (the developer,
/// 2026-12-31: someone who starts writing with no pod never opens settings,
/// so the app finds the programs and asks on today's page): the programs
/// found on this computer, the name the agent would have, and whether the
/// offer was answered before, a pick or "Not now". Answered, it isn't made
/// again by itself, and a post that asks with no one to answer still leads
/// to it (`send.ts`).
#[derive(Debug, Serialize, PartialEq)]
pub struct LocalAgentOffer {
    programs: Vec<ProgramFound>,
    name: String,
    asked: bool,
    /// The offer was turned down and the row over today is due: it says
    /// the agent can be set up, and leads to the offer.
    nudge: bool,
}

/// Whether the row over today is due on `today`: from the offer being
/// turned down until its × is pressed, then again `NUDGE_WAITS` days after
/// each ×, and not after the last of them. However long the app stayed
/// shut, it comes back once.
fn nudge_due(dir: &Path, today: chrono::NaiveDate) -> bool {
    let kept = prefs::value(dir, NUDGE).unwrap_or(Value::Null);
    let closed = kept.get("closed").and_then(Value::as_u64).unwrap_or(0) as usize;
    if closed == 0 {
        return true;
    }
    let Some(wait) = NUDGE_WAITS.get(closed - 1) else { return false };
    // A day that doesn't read: shown, and its × writes a good one.
    kept.get("at").and_then(Value::as_str).and_then(|at| at.parse::<chrono::NaiveDate>().ok()).is_none_or(|at| today >= at + chrono::Duration::days(*wait))
}

/// The row's × on `today`: one more of them, and the day.
fn close_nudge(dir: &Path, today: chrono::NaiveDate) -> Result<()> {
    let closed = prefs::value(dir, NUDGE).and_then(|kept| kept.get("closed").and_then(Value::as_u64)).unwrap_or(0);
    prefs::set_value(dir, NUDGE, json!({ "closed": closed + 1, "at": today.to_string() }))
}

/// The offer to make where `found` says which programs are here: none
/// while a program is picked, or where none is found.
fn offer(dir: &Path, found: impl Fn(Program) -> bool, today: chrono::NaiveDate) -> Option<LocalAgentOffer> {
    if picked(dir).is_some() {
        return None;
    }
    let programs: Vec<ProgramFound> = Program::ALL.into_iter().filter(|p| found(*p)).map(|p| ProgramFound { id: p.id(), title: p.title(), provider: p.provider(), found: true, sign_in: p.sign_in() }).collect();
    if programs.is_empty() {
        return None;
    }
    let asked = prefs::value(dir, ASKED).and_then(|v| v.as_bool()).unwrap_or(false);
    Some(LocalAgentOffer { programs, name: name(dir), asked, nudge: asked && nudge_due(dir, today) })
}

/// Keeps the program picked, or none. Either answers the offer: someone
/// who turns the agent off in settings knows it is there, and isn't asked
/// (the developer, 2026-12-31: "when I turned the agent off, it immediately
/// started the tutorial"), nor reminded by the row over today, which is
/// for someone who turned the offer down and may not know.
fn keep_pick(dir: &Path, program: Option<Program>) -> Result<()> {
    prefs::set_value(dir, PROGRAM, program.map_or(Value::Null, |program| json!(program.id())))?;
    if program.is_none() {
        prefs::set_value(dir, NUDGE, json!({ "closed": NUDGE_WAITS.len() + 1 }))?;
    }
    prefs::set_value(dir, ASKED, json!(true))
}

/// The offer for the open journal: nothing for a pod's, whose agent is the
/// pod's.
#[tauri::command(async)]
pub fn local_agent_offer(app: AppHandle, state: State<AppState>) -> Result<Option<LocalAgentOffer>> {
    let dir = config_dir(&app)?;
    if pod::has_pod(&dir, state.journal()?.root()) {
        return Ok(None);
    }
    Ok(offer(&dir, |program| local::find(program).is_some(), Local::now().date_naive()))
}

/// The × of the row over today: it is back after the next of its waits.
#[tauri::command(async)]
pub fn local_agent_nudge_closed(app: AppHandle) -> Result<()> {
    close_nudge(&config_dir(&app)?, Local::now().date_naive())
}

/// "Not now": the offer isn't made by itself again on this computer.
#[tauri::command(async)]
pub fn local_agent_offer_answered(app: AppHandle) -> Result<()> {
    prefs::set_value(&config_dir(&app)?, ASKED, json!(true))
}

/// Python on this computer, as settings shows it: whether I turned it on,
/// and why it can't run here when it can't (then there is no switch).
#[derive(Debug, Serialize)]
pub struct PythonHere {
    on: bool,
    unavailable: Option<String>,
}

/// What this computer's agent can do in a local journal and what needs a
/// pod, for settings' Tools (the words are the guides' own, `core/guides`);
/// and of the one with a switch, Python, how it stands here.
#[derive(Debug, Serialize)]
pub struct LocalAgentAbilities {
    #[serde(flatten)]
    said: todayd_core::skills::LocalAbilities,
    python: PythonHere,
}

fn abilities(dir: &Path) -> LocalAgentAbilities {
    // A program is run in the sandbox to know (`todayd_mcp::python_unavailable`).
    LocalAgentAbilities { said: todayd_core::skills::local_abilities(), python: PythonHere { on: python_on(dir), unavailable: todayd_mcp::python_unavailable() } }
}

#[tauri::command(async)]
pub fn local_agent_abilities(app: AppHandle) -> Result<LocalAgentAbilities> {
    Ok(abilities(&config_dir(&app)?))
}

/// Turns Python on or off for this computer's agent. It takes with the
/// next thing I ask: a run under way keeps the tools it started with.
#[tauri::command(async)]
pub fn local_python_set(app: AppHandle, on: bool) -> Result<LocalAgentAbilities> {
    let dir = config_dir(&app)?;
    prefs::set_value(&dir, PYTHON, json!(on))?;
    Ok(abilities(&dir))
}

#[tauri::command]
pub async fn local_agent_settings(app: AppHandle) -> Result<LocalAgentSettings> {
    let dir = config_dir(&app)?;
    let programs = Program::ALL.into_iter().map(|p| ProgramFound { id: p.id(), title: p.title(), provider: p.provider(), found: local::find(p).is_some(), sign_in: p.sign_in() }).collect();
    let picked = picked(&dir);
    let (mut model, mut models) = (String::new(), Vec::new());
    if let Some(program) = picked {
        if let Some(file) = local::find(program) {
            models = local::models(program, &file).await;
        }
        model = kept(&dir, MODELS, program).or_else(|| local::preferred(program, &models)).unwrap_or_default();
    }
    let effort = picked.and_then(|program| local::effort(program, kept(&dir, EFFORTS, program).as_deref()));
    Ok(LocalAgentSettings { programs, picked: picked.map(Program::id), name: name(&dir), model, models, effort, efforts: picked.map_or(&[], Program::efforts) })
}

/// Picks the program (`null` for none) and names the agent; and, of the
/// program picked, the model ("" for the program's own choice) and the
/// depth of thought, each left as it is when not given.
#[tauri::command]
pub async fn local_agent_set(app: AppHandle, program: Option<String>, name: Option<String>, model: Option<String>, effort: Option<String>) -> Result<LocalAgentSettings> {
    let dir = config_dir(&app)?;
    let program = match program.as_deref() {
        None => None,
        Some(id) => Some(Program::from_id(id).ok_or_else(|| Error::new("invalid", format!("Not an agent program Todayd knows: {id}")))?),
    };
    keep_pick(&dir, program)?;
    if let Some(name) = name {
        prefs::set_value(&dir, NAME, json!(name.trim()))?;
    }
    if let Some(program) = program {
        if let Some(model) = model.as_deref().map(str::trim) {
            if !model.is_empty() && !local::model_name(model) {
                return Err(Error::new("invalid", format!("Not a model's name: {model}")));
            }
            keep(&dir, MODELS, program, model)?;
        }
        if let Some(effort) = effort.as_deref() {
            if !program.efforts().contains(&effort) {
                return Err(Error::new("invalid", format!("{} has no such effort: {effort}", program.title())));
            }
            keep(&dir, EFFORTS, program, effort)?;
        }
    }
    local_agent_settings(app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_offered_once_where_a_program_is_found_and_none_is_picked() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let today = "2026-12-31".parse().unwrap();
        let offer = |dir: &Path, found: fn(Program) -> bool| offer(dir, found, today);
        // Nothing found: nothing to offer.
        assert_eq!(offer(dir, |_| false), None);
        // Only those found, in the programs' order, with the name it would have.
        let made = offer(dir, |p| matches!(p, Program::Codex | Program::Claude)).unwrap();
        assert_eq!(made.programs.iter().map(|p| p.id).collect::<Vec<_>>(), ["claude", "codex"]);
        assert_eq!((made.name.as_str(), made.asked, made.nudge), ("Ada", false, false));
        // "Not now" is kept: still there to pick from, and said to be answered.
        prefs::set_value(dir, ASKED, json!(true)).unwrap();
        assert!(offer(dir, |_| true).unwrap().asked);
        // One picked: no offer.
        prefs::set_value(dir, PROGRAM, json!(Program::Claude.id())).unwrap();
        assert_eq!(offer(dir, |_| true), None);
    }

    #[test]
    fn turning_the_agent_off_in_settings_answers_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        keep_pick(dir, Some(Program::Claude)).unwrap();
        keep_pick(dir, None).unwrap();
        // There to pick from, for a post that asks, and not made by itself, nor reminded of over today.
        let made = offer(dir, |_| true, "2026-12-31".parse().unwrap()).unwrap();
        assert!(made.asked && !made.nudge);
    }

    #[test]
    fn the_row_over_today_is_back_one_three_seven_fourteen_and_thirty_days_after_each_close() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let day = |n: i64| "2026-12-31".parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(n);
        let due = |n: i64| offer(dir, |_| true, day(n)).unwrap().nudge;
        // Not while the offer itself is still to be made.
        assert!(!due(0));
        // Turned down: the row, until its × is pressed.
        prefs::set_value(dir, ASKED, json!(true)).unwrap();
        assert!(due(0) && due(40));
        // Each × hides it for the next wait, counted from that ×.
        let mut at = 0;
        for wait in NUDGE_WAITS {
            close_nudge(dir, day(at)).unwrap();
            assert!(!due(at) && !due(at + wait - 1), "{wait} days after day {at}");
            assert!(due(at + wait) && due(at + wait + 100), "{wait} days after day {at}");
            // Closed late, a week after it came back: the next wait runs from then.
            at += wait + 7;
        }
        // The last one closed: never again.
        close_nudge(dir, day(at)).unwrap();
        assert!(!due(at) && !due(at + 1000));
    }

    #[test]
    fn the_apps_own_program_is_found_after_it_was_replaced_while_running() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("todayd");
        assert_eq!(own_program(file.clone()), None);
        std::fs::write(&file, "").unwrap();
        assert_eq!(own_program(file.clone()), Some(file.clone()));
        assert_eq!(own_program(dir.path().join("todayd (deleted)")), Some(file));
        assert_eq!(own_program(dir.path().join("gone (deleted)")), None);
    }

    /// Python is off until turned on for this computer, and settings is
    /// told of it beside the guides' words.
    #[test]
    fn python_is_off_until_turned_on_for_this_computer() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!python_on(dir.path()));
        let said = serde_json::to_value(abilities(dir.path())).unwrap();
        assert_eq!(said["python"]["on"], false);
        assert!(said["python"]["unavailable"].is_null() || said["python"]["unavailable"].as_str().is_some_and(|why| !why.is_empty()));
        assert!(said["works"].as_array().unwrap().iter().any(|a| a["name"] == "python" && a["title"] == "Run Python") && said["pod"].is_array());
        prefs::set_value(dir.path(), PYTHON, json!(true)).unwrap();
        assert!(python_on(dir.path()) && serde_json::to_value(abilities(dir.path())).unwrap()["python"]["on"] == true);
        // Anything but true is off.
        prefs::set_value(dir.path(), PYTHON, json!("yes")).unwrap();
        assert!(!python_on(dir.path()));
    }

    /// A model and an effort are kept for each program; a program with no
    /// model kept is given the middle one of those it offers, and one I
    /// emptied is left its own choice.
    #[tokio::test]
    async fn a_model_and_an_effort_are_kept_for_each_program() {
        let dir = tempfile::tempdir().unwrap();
        let claude = Path::new("/nowhere/claude");
        assert_eq!(kept(dir.path(), MODELS, Program::Claude), None);
        assert_eq!(model(dir.path(), Program::Claude, claude).await.as_deref(), Some("sonnet"));
        // Devin can't be asked here, so nothing is offered: its own choice until I pick.
        assert_eq!(model(dir.path(), Program::Devin, Path::new("/nowhere/devin")).await, None);

        keep(dir.path(), MODELS, Program::Claude, "opus").unwrap();
        keep(dir.path(), MODELS, Program::Devin, "swe-1-6-fast").unwrap();
        keep(dir.path(), EFFORTS, Program::Claude, "high").unwrap();
        assert_eq!(model(dir.path(), Program::Claude, claude).await.as_deref(), Some("opus"));
        assert_eq!(model(dir.path(), Program::Devin, Path::new("/nowhere/devin")).await.as_deref(), Some("swe-1-6-fast"));
        assert_eq!(local::effort(Program::Claude, kept(dir.path(), EFFORTS, Program::Claude).as_deref()), Some("high"));

        keep(dir.path(), MODELS, Program::Claude, "").unwrap();
        assert_eq!(model(dir.path(), Program::Claude, claude).await, None);
        assert_eq!(kept(dir.path(), MODELS, Program::Devin).as_deref(), Some("swe-1-6-fast"));
    }
}
