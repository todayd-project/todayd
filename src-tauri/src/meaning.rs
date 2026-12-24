//! Search by meaning in a local journal (docs/epics/done/search-by-meaning.md;
//! docs/epics/local-agent.md): the app runs the embedding model itself, the
//! one a pod runs (runtime.rs), and keeps the open journal's vectors with it.
//!
//! Off until it is switched on, under This computer → Tools (`meaning_set`),
//! and then only for a local journal: nothing is downloaded and the model is
//! never started while the open journal is a pod's, whose search by meaning
//! stays the pod's (search.rs). `wanted` is that rule, and `look` applies it
//! whenever the open journal or the switch changes.
//!
//! While it is wanted, one task keeps the journal (`keep`): it has the files
//! downloaded, then looks at the journal's days and notes every little while
//! and embeds those that changed, with the core's own functions and cache
//! format, as a pod does (`embed::catch_up`). The model is started only when
//! there is something to embed, a search to answer or a run of the agent
//! (`for_run`: the journal's server is given its address for the run), and
//! stopped after some minutes with none of them. Another journal opened, the
//! switch turned off or the app ending stops it at once.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use todayd_core::{
    journal::{Error, Result},
    search::{
        embed::{self, Embedder},
        meaning::{self, NoteHit, Vectors},
    },
    sync::state,
};

use crate::{
    AppState, config_dir, local, prefs,
    runtime::{self, Files, Running, Trouble, What},
};

/// The switch, among this computer's preferences: off unless `true`.
const ON: &str = "search_by_meaning";

/// How often the journal's files are looked at for changes (their sizes and
/// times only), and the model for having been idle.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// How long after a change is seen it is embedded, so a day being typed in
/// isn't embedded at every pause; only the entries that changed are.
const QUIET: Duration = Duration::from_secs(20);
/// How long the model stays up with nothing asked of it.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// How long a start waits for the model to load its file and answer.
const START_WAIT: Duration = Duration::from_secs(60);
/// How long after a download or a start failed it is tried again.
const AFTER_FAILURE: Duration = Duration::from_secs(5 * 60);
/// How long after the model failed to start nothing tries it again.
const AFTER_FAILED_START: Duration = Duration::from_secs(60);
/// How long a search waits for its query's vector.
const QUERY_WAIT: Duration = Duration::from_secs(20);

/// Whether the model is to be downloaded and run now: the switch is on,
/// this kind of computer has a program for it, and the open journal is a
/// local one. A pod's journal, or none open, wants nothing of it.
pub(crate) fn wanted(offered: bool, on: bool, local_open: bool) -> bool {
    offered && on && local_open
}

/// How far the open local journal's model is.
#[derive(Debug, Clone, PartialEq, Default)]
enum Stage {
    /// Not looked at yet.
    #[default]
    Starting,
    Downloading(What, u64, u64),
    Ready,
    Failed(Trouble),
}

/// The model, started.
struct Up {
    running: Running,
    embedder: Arc<embed::Server>,
}

/// The local journal being kept.
struct Kept {
    root: PathBuf,
    task: tauri::async_runtime::JoinHandle<()>,
    stage: Stage,
    /// Once downloaded.
    files: Option<Files>,
    /// The journal's vectors, once open: the search box reads the same ones
    /// the task writes.
    vectors: Option<Arc<Vectors>>,
}

#[derive(Default)]
struct Inner {
    kept: Option<Kept>,
    up: Option<Up>,
    /// When the model was last asked for something.
    used: Option<Instant>,
    /// The agent's runs under way that were given the model's address: it
    /// isn't stopped for being idle while there are any.
    runs: usize,
    /// When the model last failed to start: for `AFTER_FAILED_START` it
    /// isn't started again, so each search doesn't wait on one that won't.
    failed: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Meaning {
    inner: Mutex<Inner>,
    /// One start at a time.
    starting: tokio::sync::Mutex<()>,
}

fn on(app: &AppHandle) -> bool {
    config_dir(app).is_ok_and(|dir| prefs::value(&dir, ON).and_then(|v| v.as_bool()).unwrap_or(false))
}

/// The open journal's folder, if it is a local one.
fn local_open(app: &AppHandle) -> Option<PathBuf> {
    let root = app.state::<AppState>().journal().ok()?.root().to_owned();
    local::is_local(app, &root).then_some(root)
}

/// Where the model's files are kept: this computer's, with the app's data.
fn files_dir(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_local_data_dir().map_err(|e| Error::new("io", format!("No data folder: {e}")))?.join("meaning"))
}

/// Where the vectors of the journal at `root` are kept: where a copy of a
/// pod's would be (search.rs), in the app's cache.
fn vectors_dir(app: &AppHandle, root: &Path) -> Result<PathBuf> {
    Ok(app.path().app_cache_dir().map_err(|e| Error::new("io", format!("No cache folder: {e}")))?.join("vectors").join(state::key(root)))
}

/// Applies `wanted`: called when a journal is opened or closed and when the
/// switch changes, and by the keeping task at each look (a journal put on a
/// pod while open). Starts keeping the open local journal, or stops
/// everything: the task, any download under way, the model.
pub(crate) fn look(app: &AppHandle) {
    let local = local_open(app);
    let root = if wanted(runtime::program().is_some(), on(app), local.is_some()) { local } else { None };
    {
        let meaning = app.state::<Meaning>();
        let mut inner = meaning.inner.lock().unwrap();
        if inner.kept.as_ref().map(|kept| &kept.root) == root.as_ref() {
            return;
        }
        halt(&mut inner);
        if let Some(root) = root {
            let task = tauri::async_runtime::spawn(keep(app.clone(), root.clone()));
            inner.kept = Some(Kept { root, task, stage: Stage::Starting, files: None, vectors: None });
        }
    }
    tell(app);
}

/// Stops the task and the model. A download under way stops where it is
/// (its part is kept for the next time); an embedding under way is dropped
/// between two requests, and what it had finished is on disk whole
/// (`Vectors::finish` writes a day's file at once).
fn halt(inner: &mut Inner) {
    if let Some(kept) = inner.kept.take() {
        kept.task.abort();
    }
    if let Some(up) = inner.up.take() {
        up.running.stop();
    }
    inner.used = None;
    inner.failed = None;
}

/// The app is ending: the model ends with it. (Were this never reached, a
/// crash or a kill, the model's own shell ends it: `runtime::start`.)
pub(crate) fn shutdown(app: &AppHandle) {
    if let Some(meaning) = app.try_state::<Meaning>() {
        halt(&mut meaning.inner.lock().unwrap());
    }
}

/// Changes the stage of the journal at `root`, if it is still the one kept.
fn stage(app: &AppHandle, root: &Path, next: Stage) {
    let changed = {
        let meaning = app.state::<Meaning>();
        let mut inner = meaning.inner.lock().unwrap();
        match inner.kept.as_mut().filter(|kept| kept.root == root) {
            Some(kept) if kept.stage != next => {
                kept.stage = next;
                true
            }
            _ => false,
        }
    };
    if changed {
        tell(app);
    }
}

/// Whether the journal at `root` is still to be kept.
fn still(app: &AppHandle, root: &Path) -> bool {
    look(app);
    app.state::<Meaning>().inner.lock().unwrap().kept.as_ref().is_some_and(|kept| kept.root == root)
}

/// Keeps the local journal at `root` until `look` stops it: the files, then
/// its vectors in step with its days and notes.
async fn keep(app: AppHandle, root: PathBuf) {
    let (Ok(dir), Ok(kept_in)) = (files_dir(&app), vectors_dir(&app, &root)) else { return };
    // The files, downloaded the first time a local journal is open with the switch on.
    let files = loop {
        if !still(&app, &root) {
            return;
        }
        let heard = |what, done, total| stage(&app, &root, Stage::Downloading(what, done, total));
        match runtime::ensure(&dir, heard).await {
            Ok(files) => break files,
            Err(trouble) => {
                eprintln!("todayd: search by meaning: {} ({})", trouble.said(), trouble.detail());
                stage(&app, &root, Stage::Failed(trouble));
                tokio::time::sleep(AFTER_FAILURE).await;
            }
        }
    };
    let Ok(profile) = meaning::profile(meaning::DEFAULT_MODEL) else { return };
    let opened = {
        let (kept_in, root) = (kept_in.clone(), root.clone());
        tokio::task::spawn_blocking(move || Vectors::open(&kept_in, &root, profile)).await
    };
    let vectors = match opened {
        Ok(Ok(vectors)) => Arc::new(vectors),
        Ok(Err(e)) => return stage(&app, &root, Stage::Failed(Trouble::Disk(e.message))),
        Err(e) => return stage(&app, &root, Stage::Failed(Trouble::Disk(e.to_string()))),
    };
    {
        let meaning = app.state::<Meaning>();
        let mut inner = meaning.inner.lock().unwrap();
        let Some(kept) = inner.kept.as_mut().filter(|kept| kept.root == root) else { return };
        kept.files = Some(files);
        kept.vectors = Some(vectors.clone());
    }
    stage(&app, &root, Stage::Ready);
    // At opening, then a little after each change.
    let mut first = true;
    loop {
        if !still(&app, &root) {
            return;
        }
        if changed(&vectors).await {
            if !first {
                tokio::time::sleep(QUIET).await;
            }
            let embedded = match up(&app, &root).await {
                Ok(embedder) => embed::catch_up(embedder.as_ref(), &vectors).await.map_err(|e| Trouble::Start(e.to_string())),
                Err(trouble) => Err(trouble),
            };
            touch(&app);
            match embedded {
                Ok(done) => {
                    if done > 0 {
                        eprintln!("todayd: vectors up to date ({done} {} embedded)", if done == 1 { "day or note" } else { "days and notes" });
                    }
                    stage(&app, &root, Stage::Ready);
                }
                Err(trouble) => {
                    eprintln!("todayd: search by meaning: embedding failed, trying again in a few minutes: {}", trouble.detail());
                    stage(&app, &root, Stage::Failed(trouble));
                    tokio::time::sleep(AFTER_FAILURE).await;
                }
            }
        }
        first = false;
        rest(&app);
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// Whether a day or a note changed since its vectors were made, by the
/// files' sizes and times.
async fn changed(vectors: &Arc<Vectors>) -> bool {
    let vectors = vectors.clone();
    tokio::task::spawn_blocking(move || !vectors.complete() || vectors.changed_days().is_ok_and(|days| !days.is_empty()) || vectors.changed_notes().is_ok_and(|notes| !notes.is_empty())).await.unwrap_or(false)
}

/// Says the model was asked for something now.
fn touch(app: &AppHandle) {
    app.state::<Meaning>().inner.lock().unwrap().used = Some(Instant::now());
}

/// Whether a model last used `idle` ago, with `runs` of the agent given its
/// address, has nothing left to stay up for.
fn idle(used: Option<Duration>, runs: usize) -> bool {
    runs == 0 && used.is_none_or(|since| since >= IDLE)
}

/// Stops the model if nothing has asked it for a while.
fn rest(app: &AppHandle) {
    let meaning = app.state::<Meaning>();
    let mut inner = meaning.inner.lock().unwrap();
    if inner.up.is_some() && idle(inner.used.map(|at| at.elapsed()), inner.runs) {
        if let Some(up) = inner.up.take() {
            up.running.stop();
        }
    }
}

/// The model for the journal at `root`, started if it isn't up: waits for
/// it to load and answer. Only for the journal being kept, with its files
/// downloaded: otherwise nothing is started.
async fn up(app: &AppHandle, root: &Path) -> std::result::Result<Arc<embed::Server>, Trouble> {
    let meaning = app.state::<Meaning>();
    let _one = meaning.starting.lock().await;
    let not_kept = || Trouble::Start("no local journal is open with search by meaning on".to_owned());
    let (files, old) = {
        let mut inner = meaning.inner.lock().unwrap();
        let files = inner.kept.as_ref().filter(|kept| kept.root == root).and_then(|kept| kept.files.clone()).ok_or_else(not_kept)?;
        // One that ended by itself is started again.
        if inner.up.as_mut().is_some_and(|up| !up.running.alive()) {
            inner.up = None;
        }
        if inner.up.is_none() && inner.failed.is_some_and(|at| at.elapsed() < AFTER_FAILED_START) {
            return Err(Trouble::Start("it didn't start a moment ago".to_owned()));
        }
        (files, inner.up.as_ref().map(|up| up.embedder.clone()))
    };
    if let Some(embedder) = old {
        if embedder.healthy().await {
            meaning.inner.lock().unwrap().used = Some(Instant::now());
            return Ok(embedder);
        }
        // There, and not answering: stopped, and started anew.
        if let Some(up) = meaning.inner.lock().unwrap().up.take() {
            up.running.stop();
        }
    }
    let log = files.server.parent().and_then(Path::parent).unwrap_or(Path::new(".")).join("llama-server.log");
    let running = runtime::start(&files, &log).inspect_err(|_| meaning.inner.lock().unwrap().failed = Some(Instant::now()))?;
    let embedder = Arc::new(embed::Server::local(&running.url, meaning::profile(meaning::DEFAULT_MODEL).map_err(|e| Trouble::Start(e.message))?));
    let healthy = embedder.until_healthy(START_WAIT).await;
    let mut inner = meaning.inner.lock().unwrap();
    // Stopped while it was starting (another journal, the switch): not kept.
    let kept = inner.kept.as_ref().is_some_and(|kept| kept.root == root);
    if let (Ok(()), true) = (&healthy, kept) {
        inner.up = Some(Up { running, embedder: embedder.clone() });
        inner.used = Some(Instant::now());
        return Ok(embedder);
    }
    running.stop();
    if kept {
        inner.failed = Some(Instant::now());
    }
    Err(if kept { Trouble::Start(format!("llama-server didn't answer within {} s; see {}", START_WAIT.as_secs(), log.display())) } else { not_kept() })
}

/// What a run of the agent in the journal at `root` is given of the model:
/// its address and the journal's vectors' folder, for the journal's server
/// (`--meaning`, `--vectors`). While this is held the model isn't stopped
/// for being idle.
pub(crate) struct ForRun {
    app: AppHandle,
    pub url: String,
    pub vectors: PathBuf,
}

impl Drop for ForRun {
    fn drop(&mut self) {
        let meaning = self.app.state::<Meaning>();
        let mut inner = meaning.inner.lock().unwrap();
        inner.runs = inner.runs.saturating_sub(1);
        inner.used = Some(Instant::now());
    }
}

/// The model for a run in the journal at `root`, up before the program is
/// started. `None` when search by meaning isn't on for it, its files aren't
/// downloaded yet or the model didn't start: the run's search is by words.
pub(crate) async fn for_run(app: &AppHandle, root: &Path) -> Option<ForRun> {
    let vectors = vectors_dir(app, root).ok()?;
    let embedder = up(app, root).await.ok()?;
    let meaning = app.state::<Meaning>();
    let mut inner = meaning.inner.lock().unwrap();
    // Still up: it may have been stopped since.
    let url = inner.up.as_ref().filter(|up| Arc::ptr_eq(&up.embedder, &embedder)).map(|up| up.running.url.clone())?;
    inner.runs += 1;
    Some(ForRun { app: app.clone(), url, vectors })
}

/// The search box in the local journal at `root`: the journal's vectors
/// and `words`' own, with the notes' sections most like them. `None` when
/// search by meaning isn't on for it or the model doesn't answer in time:
/// the search is by words.
pub(crate) async fn query(app: &AppHandle, root: &Path, words: &str, notes: usize) -> Option<(Arc<Vectors>, Vec<f32>, Vec<NoteHit>)> {
    let vectors = app.state::<Meaning>().inner.lock().unwrap().kept.as_ref().filter(|kept| kept.root == root).and_then(|kept| kept.vectors.clone())?;
    let asked = async {
        let embedder = up(app, root).await.ok()?;
        embedder.embed_query(words).await.ok()
    };
    let vector = tokio::time::timeout(QUERY_WAIT, asked).await.ok().flatten()?;
    touch(app);
    let found = vectors.search_notes(&vector, notes);
    Some((vectors, vector, found))
}

/// Search by meaning on this computer, as settings shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MeaningSettings {
    /// Whether this kind of computer can run the model: the switch isn't
    /// shown where it can't.
    offered: bool,
    on: bool,
    /// How far it is, in a few plain words; empty when there is nothing to say.
    line: String,
    /// The line is of something that went wrong.
    failed: bool,
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

/// The line under the switch.
fn said(on: bool, local_open: bool, downloaded: bool, stage: Option<&Stage>) -> (String, bool) {
    if !on {
        return (String::new(), false);
    }
    if !local_open {
        // Not at the click: nothing is downloaded or run for a pod's journal.
        return (if downloaded { "Runs when a local journal is open." } else { "Downloads and runs when a local journal is open." }.to_owned(), false);
    }
    match stage {
        None | Some(Stage::Starting) => ("Getting ready…".to_owned(), false),
        Some(Stage::Downloading(what, done, total)) => {
            let what = if *what == What::Model { "the model" } else { "the program" };
            (format!("Downloading {what}: {} of {} MB.", megabytes(*done), megabytes(*total)), false)
        }
        Some(Stage::Ready) => ("Ready.".to_owned(), false),
        Some(Stage::Failed(trouble)) => (format!("{} It is tried again in a few minutes.", trouble.said()), true),
    }
}

/// The line under a search's results in a local journal while search by
/// meaning isn't helping it (the developer, 2026-12-24: say it is off
/// where I search, with results or without), and the words of its link to
/// the switch; `action` is empty where there is nothing to do but wait.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Nudge {
    text: String,
    action: String,
}

/// `None` where there is nothing to say: a computer the model can't run
/// on, a pod's journal (its search by meaning is the pod's), or all ready.
fn nudge(offered: bool, local_open: bool, on: bool, stage: Option<&Stage>) -> Option<Nudge> {
    if !offered || !local_open {
        return None;
    }
    let said = |text: &str, action: &str| Some(Nudge { text: text.to_owned(), action: action.to_owned() });
    match (on, stage) {
        (false, _) => said("Searched by words only.", "Turn on search by meaning"),
        (true, Some(Stage::Ready)) => None,
        (true, Some(Stage::Failed(_))) => said("Searched by words only: search by meaning isn't working.", "See why"),
        (true, _) => said("Searched by words only: search by meaning is getting ready.", ""),
    }
}

/// What the search page says of search by meaning now, if anything.
#[tauri::command(async)]
pub fn meaning_nudge(app: AppHandle) -> Option<Nudge> {
    let stage = app.state::<Meaning>().inner.lock().unwrap().kept.as_ref().map(|kept| kept.stage.clone());
    nudge(runtime::program().is_some(), local_open(&app).is_some(), on(&app), stage.as_ref())
}

fn settings(app: &AppHandle) -> MeaningSettings {
    let (on, local) = (on(app), local_open(app));
    let stage = app.state::<Meaning>().inner.lock().unwrap().kept.as_ref().map(|kept| kept.stage.clone());
    let downloaded = files_dir(app).is_ok_and(|dir| runtime::present(&dir).is_some());
    let (line, failed) = said(on, local.is_some(), downloaded, stage.as_ref());
    MeaningSettings { offered: runtime::program().is_some(), on, line, failed }
}

/// Tells settings, if open, how far it is.
fn tell(app: &AppHandle) {
    let _ = app.emit("meaning-status", settings(app));
}

#[tauri::command(async)]
pub fn meaning_settings(app: AppHandle) -> MeaningSettings {
    settings(&app)
}

/// Turns search by meaning on or off on this computer. On, with a local
/// journal open, the download starts now; with a pod's journal open,
/// nothing happens until a local one is. Off stops the model; the files
/// downloaded stay.
#[tauri::command(async)]
pub fn meaning_set(app: AppHandle, on: bool) -> Result<MeaningSettings> {
    prefs::set_value(&config_dir(&app)?, ON, serde_json::json!(on))?;
    look(&app);
    // The page goes by what it is told, in the order it is told (`tell`), not by this answer: with the files there already,
    // "Ready." is told within a moment, and this answer, made before it, could reach the page after it and stand in its place.
    // So the switch itself is told too, where `look` found nothing to change (a pod's journal open).
    tell(&app);
    Ok(settings(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The developer's rule (2026-12-24): the model is downloaded and run
    /// only while a local journal is in use.
    #[test]
    fn the_model_is_wanted_only_with_the_switch_on_and_a_local_journal_open() {
        // offered, on, a local journal open
        assert!(wanted(true, true, true));
        // A pod's journal open, or none: nothing is downloaded, nothing runs.
        assert!(!wanted(true, true, false));
        // Off.
        assert!(!wanted(true, false, true));
        assert!(!wanted(true, false, false));
        // A computer with no program for it, whatever the preference says.
        assert!(!wanted(false, true, true));
    }

    #[test]
    fn settings_says_in_a_few_words_how_far_it_is() {
        assert_eq!(said(false, true, false, None), (String::new(), false));
        assert_eq!(said(false, false, true, Some(&Stage::Ready)), (String::new(), false));
        // On with a pod's journal open, or none: it waits for a local one, and says so.
        assert_eq!(said(true, false, false, None), ("Downloads and runs when a local journal is open.".to_owned(), false));
        assert_eq!(said(true, false, true, None).0, "Runs when a local journal is open.");
        assert_eq!(said(true, true, false, Some(&Stage::Downloading(What::Program, 5_000_000, 22_934_753))).0, "Downloading the program: 5 of 23 MB.");
        assert_eq!(said(true, true, false, Some(&Stage::Downloading(What::Model, 120_400_000, 333_590_944))).0, "Downloading the model: 121 of 334 MB.");
        assert_eq!(said(true, true, false, Some(&Stage::Ready)), ("Ready.".to_owned(), false));
        assert_eq!(said(true, true, false, Some(&Stage::Failed(Trouble::Different))), ("The download wasn't the expected file, so it was deleted. It is tried again in a few minutes.".to_owned(), true));
        // What failed in detail (an address, a path) is for the log, not the page.
        assert_eq!(said(true, true, false, Some(&Stage::Failed(Trouble::Network("dns error for host".to_owned())))).0, "The download couldn't be reached. It is tried again in a few minutes.");
    }

    #[test]
    fn the_model_rests_after_some_idle_minutes_but_not_during_a_run() {
        assert!(!idle(Some(Duration::from_secs(10)), 0));
        assert!(idle(Some(IDLE), 0));
        assert!(idle(None, 0));
        assert!(!idle(Some(IDLE * 3), 1));
    }

    #[test]
    fn a_search_says_search_by_meaning_is_off_only_in_a_local_journal_that_could_have_it() {
        let off = nudge(true, true, false, None).unwrap();
        assert_eq!((off.text.as_str(), off.action.as_str()), ("Searched by words only.", "Turn on search by meaning"));
        // On: nothing once ready; while it downloads or starts, that it is coming, with nothing to click.
        assert_eq!(nudge(true, true, true, Some(&Stage::Ready)), None);
        for coming in [None, Some(&Stage::Starting), Some(&Stage::Downloading(What::Model, 1, 2))] {
            let said = nudge(true, true, true, coming).unwrap();
            assert!(said.text.ends_with("is getting ready.") && said.action.is_empty(), "{said:?}");
        }
        assert_eq!(nudge(true, true, true, Some(&Stage::Failed(Trouble::Start("no".to_owned())))).unwrap().action, "See why");
        // A pod's journal, or a computer the model can't run on: nothing, on or off.
        for on in [false, true] {
            assert_eq!(nudge(true, false, on, None), None);
            assert_eq!(nudge(false, true, on, None), None);
        }
    }
}
