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
//! and one pick serves its local journals. Off until one is picked.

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
    requests::Triggers,
    settings,
    sync::api::{AnswerState, ThreadAnswer},
};
use tokio::sync::Notify;

use crate::{AppState, config_dir, pod, prefs};

/// The program that answers in this computer's local journals: its id
/// (`claude`), or nothing for none.
const PROGRAM: &str = "local_agent";
/// The agent's name in them.
const NAME: &str = "local_agent_name";
/// Its name until I give it one: the one a pod offers.
const DEFAULT_NAME: &str = "Iris";

/// Tries at a write of the day: the editor may save it between our read
/// and our write (`journal::write_text`, by the file's mtime).
const TRIES: usize = 5;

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

/// Starts a run for each request of the day `date` that was sent and isn't
/// being answered. Nothing for a journal with a pod, or with no program
/// picked. The page calls it once the day is saved, after Send.
#[tauri::command]
pub async fn local_ask(app: AppHandle, state: State<'_, AppState>, date: String) -> Result<()> {
    let dir = config_dir(&app)?;
    let journal = state.journal()?;
    if pod::has_pod(&dir, journal.root()) {
        return Ok(());
    }
    let Some(program) = picked(&dir) else { return Ok(()) };
    let name = name(&dir);
    let triggers = Triggers::new(&settings::read(journal.root()).triggers, &name);
    let text = journal.read_day(&date)?.content;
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
    let writing = |tools: Vec<String>| AnswerState::Writing { replies: Vec::new(), post: asked.post, tools, thinking: None, stop: true };
    tell(writing(Vec::new()));
    let result = match (local::find(program), mcp(), folder(app, journal.root())) {
        (None, ..) => Err(Failure::NotFound),
        (_, None, _) => Err(Failure::Other("todayd-mcp, which gives it the journal, wasn't found beside the app".to_owned())),
        (_, _, Err(e)) => Err(Failure::Other(e.message)),
        (Some(file), Some(mcp), Ok(folder)) => {
            let now = Local::now();
            let prompt = local::prompt(&now.format("%Y-%m-%d").to_string(), &now.format("%A").to_string(), date, &asked.thread);
            let ask = Ask { program: &file, mcp: &mcp, journal: journal.root(), folder: &folder, name, prompt: &prompt };
            let mut tools: Vec<String> = Vec::new();
            let progress = |Progress::Tool(words)| {
                // What it does now, once while it goes on doing it.
                if tools.last().map(String::as_str) != Some(words) {
                    tools.push(words.to_owned());
                    tell(writing(tools.clone()));
                }
            };
            local::run(program, &ask, progress, stop).await
        }
    };
    let rest = local::rest(name, program);
    let outcome = match result {
        Ok(text) => {
            let now = Local::now().naive_local();
            let stamp = if now.format("%Y-%m-%d").to_string() == date { now.format("%H:%M").to_string() } else { now.format("%Y-%m-%d %H:%M").to_string() };
            // Its links to notes put right, as the pod's agent's and `todayd-mcp`'s are.
            let text = journal.note_links_found("", &text, None).text;
            match change(journal, date, |day| local::answered(day, asked, &stamp, &rest, &text)) {
                Ok(()) => AnswerState::Written,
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
    written(app, journal.root(), date);
    tell(outcome);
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
        let day = journal.read_day(date)?;
        let Some(text) = next(&day.content) else { return Ok(()) };
        match journal.write_day(date, &text, day.mtime, false) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::new("conflict", format!("{date} kept changing on disk")))
}

/// `todayd-mcp`: beside the app's own program, where a build and a bundle
/// put it; else where it is installed by hand.
fn mcp() -> Option<PathBuf> {
    let name = if cfg!(windows) { "todayd-mcp.exe" } else { "todayd-mcp" };
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name)));
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin").join(name));
    beside.into_iter().chain(home).find(|file| file.is_file())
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
#[derive(Debug, Serialize)]
pub struct ProgramFound {
    id: &'static str,
    title: &'static str,
    provider: &'static str,
    found: bool,
    sign_in: &'static str,
}

/// This computer's local agent as settings shows it: the programs Todayd
/// knows and whether each is here, which is picked, and the name.
#[derive(Debug, Serialize)]
pub struct LocalAgentSettings {
    programs: Vec<ProgramFound>,
    picked: Option<&'static str>,
    name: String,
}

#[tauri::command(async)]
pub fn local_agent_settings(app: AppHandle) -> Result<LocalAgentSettings> {
    let dir = config_dir(&app)?;
    let programs = Program::ALL.into_iter().map(|p| ProgramFound { id: p.id(), title: p.title(), provider: p.provider(), found: local::find(p).is_some(), sign_in: p.sign_in() }).collect();
    Ok(LocalAgentSettings { programs, picked: picked(&dir).map(Program::id), name: name(&dir) })
}

/// Picks the program (`null` for none) and names the agent.
#[tauri::command(async)]
pub fn local_agent_set(app: AppHandle, program: Option<String>, name: Option<String>) -> Result<LocalAgentSettings> {
    let dir = config_dir(&app)?;
    match program.as_deref() {
        None => prefs::set_value(&dir, PROGRAM, Value::Null)?,
        Some(id) => {
            let program = Program::from_id(id).ok_or_else(|| Error::new("invalid", format!("Not an agent program Todayd knows: {id}")))?;
            prefs::set_value(&dir, PROGRAM, json!(program.id()))?;
        }
    }
    if let Some(name) = name {
        prefs::set_value(&dir, NAME, json!(name.trim()))?;
    }
    local_agent_settings(app)
}
