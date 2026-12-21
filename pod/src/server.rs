//! The pod's HTTP API. `/health` is open, so Docker and a reverse proxy can
//! check the pod is up; it says nothing about the journal. Everything under
//! `/api/` needs a device's token as `Authorization: Bearer <token>`
//! (devices.rs). The journals' routes are described in the core
//! (`todayd_core::sync::api`), which the devices' client shares.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Path, Query, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::json;
use tokio::sync::broadcast;
use todayd_core::{
    journal::{self, Journal},
    tools,
    runner::{self, RunEvent, Runner},
    search::{SearchIndex, meaning::{Profile, Vectors}},
    settings,
    sync::{
        api::{self, Changed, JournalInfo, Moved, NewJournal, Pair, Paired, PairingCode, Pushed, RunStarted, SecretChange, Secrets, Stored},
        live,
    },
};

use crate::{
    agent::{self, Agent},
    devices::{self, Device},
    durable::Durable,
    journals::{self, Entry},
    nsm, pairing, secrets, storage,
    store::{self, Expect, Store},
};

/// The largest file a device can send: a big photo, with room to spare.
const MAX_UPLOAD: usize = 64 << 20;
/// The same for a pod that keeps its journals in an object store (a private
/// pod, in a sandbox of 1 GB): a body is held about six times over while it
/// is read, sealed and sent, and 64 MB ended a sandbox in the stress run
/// (docs/epics/private-pod-memory.md, PM-4). Sent in pieces, it could be
/// larger: a story in private-pod-store.md.
const KEPT_MAX_UPLOAD: usize = 24 << 20;
/// The most text a journal kept in an object store may hold: all of it is
/// loaded at a start, into folders that are a sandbox's memory, about 3 to
/// 4 MB of it a MB of text at an unlock's peak (an estimate from
/// docs/epics/private-pod-memory.md, PM-15: five years, 64 MB, left 263 MB
/// of 1 GB available).
const KEPT_TEXT_ROOM: u64 = 100 << 20;
/// The largest body pairing reads, from a caller with no token: a code and
/// a device's name fit many times over.
const MAX_PAIR: usize = 4 << 10;

pub struct Pod {
    /// The journals folder: one subfolder per journal (journals.rs).
    pub parent: PathBuf,
    /// The pod's own files: devices, the registry of journals, and each
    /// journal's index, history and tool secrets under `journals/<id>/`.
    pub data: PathBuf,
    limits: runner::Limits,
    find: runner::Find,
    /// The journals open, as the registry last read lists them.
    open: Mutex<Open>,
    /// What runs beside each journal once `run_in_background` is called.
    background: Mutex<Option<Background>>,
    /// Wrong pairing codes lately, to slow down guessing.
    tries: pairing::Tries,
    /// A hosted pod: the ticket of its session (locked.rs), and the wrong
    /// codes of callers who didn't bring it, counted apart, so a
    /// stranger's tries don't keep the owner's new device from pairing.
    session: Option<crate::agent::service::Tickets>,
    strangers: pairing::Tries,
    /// What it answers without a token, held to so many a minute (limit.rs).
    doors: crate::limit::Doors,
    /// The pod's one agent, shared by its journals (agent epic).
    pub agent: Arc<Agent>,
    /// The hash of the certificate its TLS is served with, when TLS ends in
    /// the pod (tls.rs): bound into its attestation documents.
    certificate_hash: Option<[u8; 32]>,
    /// Gives the attestation documents in place of the sandbox's device (tests).
    attester: Option<Attester>,
    /// The pod's lasting copy in an object store, for a pod with no disk
    /// of its own (durable/).
    durable: Option<Arc<Durable>>,
    /// Where notes are shared on the web, once the pod is told
    /// (`with_shares`); shared with each journal (shares.rs).
    shares: crate::shares::Offered,
}

pub type Attester = Arc<dyn Fn(&nsm::Bound) -> std::io::Result<Vec<u8>> + Send + Sync>;

/// The work that runs beside each journal while the pod serves.
#[derive(Debug, Clone, Copy)]
pub struct Background {
    /// Take in changes made to its folder by hand as they happen.
    pub watch: bool,
    /// Thin its history every hour (SYNC-7).
    pub thin: bool,
    /// Keep it in step with its storage, if it has one (STOR-1).
    pub storage: Option<StorageTimes>,
    /// Answer the requests to the agent in today (AGT-2).
    pub agent: bool,
    /// Give past days their subtitles (the day-subtitle guide).
    pub subtitles: bool,
    /// Learn from past days into the agent's memory (the memory guide).
    pub memories: bool,
    /// Keep each note's summary current (TC-1). Off in tests that script
    /// the model, whose answers it would take first.
    pub summaries: bool,
    /// Route today's threads to notes by itself, search a new note's
    /// earlier days and offer a grown log's update (TOP-2). Off since
    /// 2026-11-12 (the developer: periodic routing is a gimmick; I press →N),
    /// the logic kept while that is tried; on in the tests of its own.
    pub routing: bool,
    /// Match each day that ended to my notes and list what fits as
    /// logs proposed (epic proposals; `agent::notes::proposals`).
    pub proposing: bool,
}

/// How often the pod looks at a journal's storage.
#[derive(Debug, Clone, Copy)]
pub struct StorageTimes {
    /// How often it checks whether the journal has been connected or
    /// disconnected (from the command line) and whether its quiet time is
    /// over.
    pub tick: Duration,
    /// How often it takes in changes made in the storage.
    pub check: Duration,
}

impl Default for StorageTimes {
    fn default() -> Self {
        Self { tick: Duration::from_secs(10), check: Duration::from_secs(5 * 60) }
    }
}

#[derive(Default)]
struct Open {
    /// The registry's mtime and size when it was last read; `None` before
    /// the first read.
    stamp: Option<Option<(SystemTime, u64)>>,
    journals: BTreeMap<String, Arc<PodJournal>>,
    /// The journal also reached as `main` (journals.rs, `migrate`).
    main: Option<String>,
}

/// One journal the pod keeps: its folder, its store, its runner.
pub struct PodJournal {
    pub entry: Entry,
    pub journal: Journal,
    pub store: Store,
    /// Runs the journal's tools (SYNC-6). Nothing is open in an editor
    /// here, so it writes every result into the day itself.
    pub runner: Runner,
    /// The runner's events, for the devices' WebSockets.
    runs: broadcast::Sender<RunEvent>,
    /// The agent's answers as they are written (AGT-3).
    pub answers: agent::answers::Board,
    pub secrets: secrets::Secrets,
    /// Its folder in the pod's data (`journals::data_dir`).
    dir: PathBuf,
    /// Its storage as last opened, by connection: held for a whole storage
    /// sync, so there is one at a time.
    storage: Mutex<Option<(String, Box<dyn storage::Storage>)>>,
    /// Wakes its storage schedule at once (a check passed).
    storage_now: tokio::sync::Notify,
    /// How far the export running now is, for the status (`api::Progress`).
    export_progress: Mutex<Option<api::Progress>>,
    /// Wakes its workflows' runner at once (a word pressed in the
    /// workflows' view, WF-8).
    pub workflows_now: tokio::sync::Notify,
    /// Its background work, stopped when the journal is removed.
    tasks: Mutex<Vec<tokio::task::AbortHandle>>,
    /// Its search index, for the agent (AGT-6): opened at the first search.
    search: Mutex<Option<Arc<SearchIndex>>>,
    /// Its vectors for search by meaning, for the model last asked for.
    vectors: Mutex<Option<Arc<Vectors>>>,
    /// The pod's agent, which holds the model for search by meaning.
    agent: Arc<Agent>,
    /// Its jobs as a wake sees them (app-driven jobs, WAKE-1).
    pub jobs: agent::jobs::Board,
    /// Where its notes are shared on the web, if the pod shares (shares.rs).
    pub shares: crate::shares::Offered,
}

impl PodJournal {
    /// Opens the journal of `entry`. Its runner fills agent sections with
    /// the pod's agent (AGT-9), which reads the journal through its scope:
    /// so the journal is made already shared, its runner holding it weakly.
    fn open(pod: &Pod, entry: Entry) -> std::io::Result<Arc<Self>> {
        let folder = pod.parent.join(&entry.folder);
        let dir = journals::data_dir(&pod.data, &entry.id);
        // From its lasting copy first, before anything is made in its folder.
        let kept = match &pod.durable {
            Some(durable) => {
                let started = std::time::Instant::now();
                let kept = durable.journal(&entry.id)?;
                let month = chrono::Local::now().format("%Y-%m").to_string();
                if let Some(loaded) = store::prepare(&folder, &dir, &kept, &month)? {
                    eprintln!(
                        "Read {} from its lasting copy in {} ms: {} files, {} KB, in {} packs and {} apart; {} left until asked for",
                        entry.folder,
                        started.elapsed().as_millis(),
                        loaded.files,
                        loaded.bytes / 1024,
                        loaded.packs,
                        loaded.apart,
                        loaded.left
                    );
                }
                Some(kept)
            }
            None => None,
        };
        let journal = Journal::create(&folder).map_err(|e| std::io::Error::other(format!("{}: {}", folder.display(), e.message)))?;
        let store = match kept {
            Some(kept) => Store::kept(journal.root(), &dir, kept),
            None => Store::new(journal.root(), &dir),
        };
        // Files for the agent the folder still holds whole (a journal
        // brought to a pod that keeps one): their bytes go to the copy.
        if let Some(kept) = store.lasting() {
            let moved = crate::uploads::keep_local(crate::uploads::Place::kept(&dir, kept))?;
            if moved > 0 {
                eprintln!("Moved {moved} uploaded files of {} into its lasting copy", entry.folder);
            }
        }
        // Take in what changed while the pod was stopped (or the identity
        // just written), so the first rev a device hears is current.
        store.list()?;
        let (runs, _) = broadcast::channel(256);
        let emit: runner::Emit = {
            let runs = runs.clone();
            Arc::new(move |event| {
                let _ = runs.send(event);
            })
        };
        let started = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let secrets = secrets::Secrets::new(dir.clone());
        let answers = agent::answers::Board::open(&dir);
        Ok(Arc::new_cyclic(|me: &std::sync::Weak<Self>| {
            let find: runner::Find = {
                let (built_in, agent, me) = (pod.find.clone(), pod.agent.clone(), me.clone());
                // A skill, built in or the journal's own, is written by the
                // agent; a tool is the core's.
                Arc::new(move |root, name| match todayd_core::skills::skill_in(root, name) {
                    Some(skill) => Some(Arc::new(agent::sections::SkillSection::new(agent.clone(), me.clone(), skill)) as Arc<dyn tools::Fill>),
                    None => built_in(root, name),
                })
            };
            let runner = Runner::new(emit, find, pod.limits, tools::Context::new(Some(dir.clone())))
                .with_write_lock(store.write_lock())
                .with_first_run_id(started);
            Self { entry, journal, store, runner, runs, answers, secrets, dir, storage: Mutex::default(), storage_now: tokio::sync::Notify::new(), export_progress: Mutex::default(), workflows_now: tokio::sync::Notify::new(), tasks: Mutex::default(), search: Mutex::default(), vectors: Mutex::default(), agent: pod.agent.clone(), jobs: agent::jobs::Board::default(), shares: pod.shares.clone() }
        }))
    }

    pub fn id(&self) -> &str {
        &self.entry.id
    }

    /// Its id, name and rev, for the list of journals.
    pub fn info(&self) -> JournalInfo {
        let identity = journals::identity(self.journal.root(), &self.entry);
        JournalInfo { id: identity.id, name: identity.name, rev: *self.store.subscribe().borrow() }
    }

    fn start(self: &Arc<Self>, background: Background, agent: &Arc<Agent>) {
        let mut tasks = self.tasks.lock().unwrap();
        if background.watch {
            tasks.push(tokio::spawn(watch_journal(self.clone())).abort_handle());
        }
        if background.thin {
            tasks.push(tokio::spawn(thin_history(self.clone())).abort_handle());
            tasks.push(tokio::spawn(sweep_unlinked(self.clone())).abort_handle());
        }
        if background.subtitles {
            tasks.push(tokio::spawn(agent::subtitles::write_subtitles(agent.clone(), self.clone())).abort_handle());
        }
        if background.memories {
            tasks.push(tokio::spawn(agent::reflect::learn(agent.clone(), self.clone())).abort_handle());
        }
        // Its shared notes' pages kept up with the notes (shares.rs).
        tasks.push(tokio::spawn(crate::shares::follow(self.clone(), self.shares.clone())).abort_handle());
        // Its usage and prompts kept in it (CRED-8).
        tasks.push(tokio::spawn(agent::records::keep(agent.clone(), self.clone())).abort_handle());
        // Its vectors for search by meaning, while the pod has a model.
        tasks.push(tokio::spawn(crate::meaning::keep_vectors(agent.clone(), self.clone())).abort_handle());
        // A journal with a lasting copy only exports, when asked.
        if let Some(times) = background.storage
            && !self.export_only()
        {
            tasks.push(tokio::spawn(keep_in_storage(self.clone(), times)).abort_handle());
        }
        if background.agent {
            tasks.push(tokio::spawn(agent::answers::answer_requests(agent.clone(), self.clone())).abort_handle());
            // Reminders posted on today when due (REM-5).
            tasks.push(tokio::spawn(agent::due::post_due(agent.clone(), self.clone())).abort_handle());
            // The agent's jobs run at their time (agent jobs epic, JOB-4).
            tasks.push(tokio::spawn(agent::jobs::run_jobs(agent.clone(), self.clone())).abort_handle());
            // Today's threads routed to the notes they fit (topics epic, TOP-2),
            // when `routing`; the notes' moves settled either way.
            tasks.push(tokio::spawn(agent::notes::route(agent.clone(), self.clone(), background.routing, background.proposing)).abort_handle());
            // Each note's summary kept current (topics-by-content, TC-1).
            if background.summaries {
                tasks.push(tokio::spawn(agent::summaries::run(agent.clone(), self.clone())).abort_handle());
            }
            // A task of several steps carried out once I start it (agent-workflows epic, WF-4).
            tasks.push(tokio::spawn(agent::workflows::drive(agent.clone(), self.clone())).abort_handle());
            // A mail the agent drafted, sent when I press Send (drafts.rs).
            tasks.push(tokio::spawn(agent::drafts::drive(self.clone())).abort_handle());
            // The articles among the addresses I post, kept to read (articles.rs).
            tasks.push(tokio::spawn(agent::articles::keep_links(agent.web.clone(), self.clone())).abort_handle());
            // A link to a listed site summarized under it (links.rs).
            tasks.push(tokio::spawn(agent::links::summarize_links(agent.clone(), self.clone())).abort_handle());
        }
    }

    /// Its folder in the pod's data, for what the pod keeps about it.
    pub fn data_dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Where its files for the agent are: in that folder, their bytes in
    /// the journal's lasting copy if it has one.
    pub fn uploads(&self) -> crate::uploads::Place<'_> {
        match self.store.lasting() {
            Some(kept) => crate::uploads::Place::kept(&self.dir, kept),
            None => crate::uploads::Place::from(self.dir.as_path()),
        }
    }

    /// A tool's secret as the runner reads it (`calendar.ics_urls`): for
    /// the agent's tools that read through a tool's access, never shown
    /// to the model.
    pub fn tool_secret(&self, key: &str) -> Option<String> {
        todayd_core::secrets::get(&self.dir, key)
    }

    /// The Gmail account the agent may read, if one is connected: kept
    /// with the tools' secrets but the pod's alone, never synced.
    pub fn mail_account(&self) -> Option<crate::agent::mail::Account> {
        use crate::agent::mail::{ADDRESS, Account, MAILBOX, PASSWORD};
        Account::new(&self.tool_secret(ADDRESS)?, &self.tool_secret(PASSWORD)?, self.tool_secret(MAILBOX).as_deref()).ok()
    }

    /// The way to my Gmail: the pod's one (`Agent::mail`).
    pub fn mail(&self) -> Arc<crate::agent::mail::Mail> {
        self.agent.mail.clone()
    }

    /// The account as settings shows it: never its password.
    pub fn mail_info(&self) -> api::MailInfo {
        use crate::agent::mail::{ADDRESS, MAILBOX, PASSWORD};
        api::MailInfo { connected: self.tool_secret(PASSWORD).is_some(), address: self.tool_secret(ADDRESS), mailbox: self.tool_secret(MAILBOX) }
    }

    /// Its search index, caught up with the day files. The index is a cache
    /// in the journal's pod data, as a device's is in its cache folder: made
    /// at the first search, rebuilt whenever it is missing or unusable.
    /// Blocks: the first build reads every day.
    pub fn search_index(&self) -> std::io::Result<Arc<SearchIndex>> {
        let index = {
            let mut open = self.search.lock().unwrap();
            match open.as_ref() {
                Some(index) => index.clone(),
                None => {
                    let index = Arc::new(SearchIndex::open(&self.dir.join("search"), self.journal.root()).map_err(|e| std::io::Error::other(e.message))?.with_link_index(&self.journal));
                    open.insert(index).clone()
                }
            }
        };
        index.catch_up().map_err(|e| std::io::Error::other(e.message))?;
        Ok(index)
    }

    /// The pod's model for search by meaning, if it has one.
    pub fn embedder(&self) -> Option<Arc<dyn crate::meaning::Embedder>> {
        self.agent.embedder()
    }

    /// Its vectors for the model `profile`, kept in the journal's pod data
    /// (`vectors/<model>/`); opened again for another model.
    pub fn vectors(&self, profile: &'static Profile) -> std::io::Result<Arc<Vectors>> {
        let mut open = self.vectors.lock().unwrap();
        if let Some(vectors) = open.as_ref().filter(|v| v.profile == profile) {
            return Ok(vectors.clone());
        }
        let vectors = Arc::new(Vectors::open(&self.dir.join("vectors"), self.journal.root(), profile).map_err(|e| std::io::Error::other(e.message))?);
        Ok(open.insert(vectors).clone())
    }

    /// Its storage's folder in the pod's data.
    pub fn storage_dir(&self) -> PathBuf {
        storage::dir(&self.dir)
    }

    /// Syncs the journal with its storage, taking in the storage's changes
    /// and, with `push`, writing its own there. `None` if it has no
    /// storage. Blocks.
    pub fn sync_storage(&self, push: bool) -> std::io::Result<Option<storage::Summary>> {
        let mut open = self.storage.lock().unwrap();
        let dir = self.storage_dir();
        let Some(config) = storage::config(&dir)? else {
            *open = None;
            return Ok(None);
        };
        if open.as_ref().is_none_or(|(connection, _)| *connection != config.connection) {
            *open = Some((config.connection.clone(), config.backend.open(&dir)));
        }
        let (_, backend) = open.as_ref().expect("just opened");
        let mut state = storage::state(&dir, &config);
        let summary = storage::engine::sync(&self.store, self.id(), backend.as_ref(), &mut state, &storage::bases(&dir), push);
        storage::save_state(&dir, &state)?;
        Ok(Some(summary))
    }

    /// Checks the pod can read and write the journal's storage, then has
    /// its schedule sync at once, in the background. Doesn't wait for a sync
    /// under way: a check only asks the storage. Blocks.
    pub fn check_storage(&self) -> std::io::Result<()> {
        let dir = self.storage_dir();
        let config = storage::config(&dir)?.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "This journal isn't kept in a storage"))?;
        storage::check(&dir, &config, self.id())?;
        storage::retry(&self.dir)?;
        self.storage_now.notify_one();
        Ok(())
    }

    /// Whether the pod only exports this journal to its storage, when
    /// asked: one with a lasting copy (private-pod-store, PP-B2).
    pub fn export_only(&self) -> bool {
        self.store.lasting().is_some()
    }

    /// Brings the journal's repo to the journal as it is now, in one
    /// commit; nothing comes from the repo. `None` if it has no storage.
    /// Blocks, for as long as the attachments take the first time.
    pub fn export_storage(&self) -> std::io::Result<Option<storage::git::Exported>> {
        let _one = self.storage.lock().unwrap();
        let listing = self.store.list()?;
        let files = listing.files.iter().filter(|f| !f.deleted && storage::exported(&f.path)).map(|f| (f.path.clone(), storage::git::Have { sha256: f.sha256.clone(), size: f.size })).collect();
        let read = |path: &str| self.store.read(path)?.map(|(bytes, _)| bytes).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("{path} was deleted while the export ran: try again")));
        let progress = |step: &str, done: usize, total: usize| {
            *self.export_progress.lock().unwrap() = Some(api::Progress { step: step.to_owned(), done: done as u64, total: total as u64 });
        };
        let exported = storage::export(&self.storage_dir(), &files, &read, &progress);
        *self.export_progress.lock().unwrap() = None;
        exported
    }

    /// Where the journal is kept, and whether a sync with it is running.
    pub fn storage_info(&self) -> std::io::Result<api::StorageInfo> {
        let mut info = storage::info(&self.dir, self.export_only())?;
        info.syncing = info.connected && self.storage.try_lock().is_err();
        if info.export_only && info.connected {
            info.progress = self.export_progress.lock().unwrap().clone().filter(|_| info.syncing);
            // What waits, but not while an export sends it.
            if info.progress.is_none() {
                info.pending = storage::pending(&self.storage_dir(), &self.store.list()?)?;
            }
        }
        Ok(info)
    }

    /// Whether the journal has changes its storage doesn't: `None` if it
    /// has no storage. Blocks.
    pub fn storage_behind(&self) -> std::io::Result<Option<bool>> {
        let dir = self.storage_dir();
        let Some(config) = storage::config(&dir)? else {
            return Ok(None);
        };
        let state = storage::state(&dir, &config);
        Ok(Some(storage::behind(&self.store.list()?, &state)))
    }

    fn stop(&self) {
        self.tasks.lock().unwrap().drain(..).for_each(|task| task.abort());
        self.runner.stop_all();
    }
}

impl Pod {
    /// The pod for the journals folder `parent` and the data folder `data`.
    /// A pod from before the journals epic is migrated first.
    pub fn new(parent: PathBuf, data: PathBuf) -> std::io::Result<Self> {
        Self::with_limits(parent, data, runner::Limits::default(), Arc::new(tools::find_in))
    }

    /// A pod whose runners have these limits and tools (tests).
    pub fn with_limits(parent: PathBuf, data: PathBuf, limits: runner::Limits, find: runner::Find) -> std::io::Result<Self> {
        Self::build(parent, data, limits, find, None)
    }

    /// The pod with a lasting copy in an object store: its other files are
    /// to be back already (`Durable::start`); each journal comes back as
    /// it is opened.
    pub fn kept(parent: PathBuf, data: PathBuf, durable: Arc<Durable>) -> std::io::Result<Self> {
        Self::build(parent, data, runner::Limits::default(), Arc::new(tools::find_in), Some(durable))
    }

    /// The same, with these limits and tools (tests).
    pub fn kept_with_limits(parent: PathBuf, data: PathBuf, limits: runner::Limits, find: runner::Find, durable: Arc<Durable>) -> std::io::Result<Self> {
        Self::build(parent, data, limits, find, Some(durable))
    }

    fn build(parent: PathBuf, data: PathBuf, limits: runner::Limits, find: runner::Find, durable: Option<Arc<Durable>>) -> std::io::Result<Self> {
        std::fs::create_dir_all(&parent)?;
        if let Some(entry) = journals::migrate(&parent, &data)? {
            eprintln!("Moved the pod's journal into {} and gave it the id {}", parent.join(&entry.folder).display(), entry.id);
        }
        let agent = Arc::new(Agent::new(&data, agent::model::ANTHROPIC_URL));
        let pod = Self { parent, data, limits, find, open: Mutex::default(), background: Mutex::default(), tries: pairing::Tries::default(), session: None, strangers: pairing::Tries::default(), shares: Default::default(), doors: crate::limit::Doors::default(), agent, certificate_hash: None, attester: None, durable };
        pod.refresh()?;
        Ok(pod)
    }

    /// The largest body a device can send: smaller in a pod whose journals
    /// are kept in an object store.
    /// What the lasting copy takes and may take; none for a pod with disks.
    pub fn room(&self) -> Option<crate::durable::room::Room> {
        self.durable.as_ref().map(|durable| durable.room())
    }

    /// Why a new file of `bytes` isn't taken, when the lasting copy has no
    /// room for it (LIMIT-5). Text is never refused by this, nor a
    /// deletion: nothing I write is lost to a full pod, and room can be made.
    fn no_room_for(&self, bytes: u64) -> Option<Response> {
        let room = self.room()?;
        if !room.over_with(bytes) {
            return None;
        }
        let message = format!("Your storage is full ({} of {}). This file isn't kept on the pod; text still is. Delete photos or files to make room", size_words(room.used?), size_words(room.room?));
        Some(error(StatusCode::INSUFFICIENT_STORAGE, api::FULL, &message))
    }

    pub fn max_upload(&self) -> usize {
        if self.durable.is_some() { KEPT_MAX_UPLOAD } else { MAX_UPLOAD }
    }

    /// The pod sharing notes on the web through the control plane of
    /// `at` (docs/epics/share-note.md): the one its image names.
    pub fn with_shares(self, at: crate::shares::At) -> Self {
        let _ = self.shares.set(at);
        self
    }

    /// The pod with its agent calling Anthropic at `url` (tests: a fake).
    pub fn with_anthropic(self, url: &str) -> Self {
        self.agent.set_anthropic(url);
        self
    }

    /// The pod with its agent calling Google at `url` (tests: a fake).
    pub fn with_google(self, url: &str) -> Self {
        self.agent.set_google(url);
        self
    }

    /// The pod as one whose TLS ends in itself, with this certificate.
    /// The pod counting what it does in `activity`, the one its host asks
    /// (activity.rs; main.rs makes it before the pod, which a locked pod
    /// only has once unlocked).
    pub fn with_activity(self, activity: Arc<crate::activity::Activity>) -> Self {
        self.agent.set_activity(activity);
        self
    }

    /// Ends what runs beside each journal, at a stop: nothing new starts,
    /// and what was cut is upkeep, done again at the next start.
    pub fn stop_background(&self) {
        self.background.lock().unwrap().take();
        self.open.lock().unwrap().journals.values().for_each(|j| j.stop());
    }

    /// The pod's end, once it serves no more (main.rs, at a signal or the
    /// host's stop): its routines stopped, then its storage and its other
    /// files written, within Docker's 10 seconds and the host's 30.
    pub async fn end(&self) {
        self.stop_background();
        // Each journal's records of the session put into it (CRED-8), before its files are written.
        let (agent, journals) = (self.agent.clone(), self.journals());
        let _ = tokio::task::spawn_blocking(move || {
            for journal in journals {
                if let Err(e) = agent::records::flush(&agent, &journal, true) {
                    eprintln!("Could not keep the records of {} at the end: {e}", journal.id());
                }
            }
        })
        .await;
        self.sync_storage_on_stop(Duration::from_secs(5)).await;
        self.keep_files_now().await;
        // The credits' last report, once nothing more runs (CRED-3).
        let agent = self.agent.clone();
        let _ = tokio::task::spawn_blocking(move || agent.end_session()).await;
    }

    pub fn with_certificate(mut self, hash: [u8; 32]) -> Self {
        self.certificate_hash = Some(hash);
        self
    }

    /// The pod with `attester` as its attestation device (tests: no pod of
    /// a test runs in a sandbox).
    pub fn with_attester(mut self, attester: Attester) -> Self {
        self.attester = Some(attester);
        self
    }

    /// Holds what it answers without a token to `limits` (limit.rs).
    /// A hosted pod: pairing tells a caller with its session's ticket,
    /// kept in `session` by the unlock, from one without.
    pub fn with_session_ticket(mut self, session: crate::agent::service::Tickets) -> Self {
        self.session = Some(session);
        self
    }

    pub fn with_door_limits(mut self, limits: crate::limit::DoorLimits) -> Self {
        self.doors = crate::limit::Doors::new(limits);
        self
    }

    /// Embeds with `embedder` for search by meaning (tests: a fake).
    pub fn with_embedder(self, embedder: Arc<dyn crate::meaning::Embedder>) -> Self {
        self.agent.set_embedder(embedder);
        self
    }

    /// Searches the web at a fake Brave at `brave`, and reads pages on
    /// loopback addresses (tests' fake sites): for tests only.
    /// `with_pdf_reader` too, for a test that reads a PDF.
    pub fn with_fake_web(self, brave: &str) -> Self {
        self.agent.web.set_brave(brave);
        // X too, so no test asks the real one.
        self.agent.web.set_x(brave);
        self.agent.web.allow_loopback_pages();
        self
    }

    /// Reads PDFs with `program`'s `pdf-text` command: tests, which run from
    /// their own binary, give the pod's.
    pub fn with_pdf_reader(self, program: &std::path::Path) -> Self {
        self.agent.web.set_pdf_reader(program);
        self
    }

    /// Starts the background work beside every journal, now and as
    /// journals are added. Call from within the runtime.
    pub fn run_in_background(&self, background: Background) {
        *self.background.lock().unwrap() = Some(background);
        if let Some(durable) = self.durable.clone() {
            tokio::spawn(keep_files(durable.clone()));
            tokio::spawn(count_room(durable));
        }
        self.open.lock().unwrap().journals.values().for_each(|j| j.start(background, &self.agent));
    }

    /// Reads the registry again if it changed (a journal added or removed
    /// from the command line or by a device): opens new journals and stops
    /// removed ones.
    fn refresh(&self) -> std::io::Result<()> {
        let meta = std::fs::metadata(self.data.join(journals::FILE_NAME)).ok();
        let stamp = meta.and_then(|m| Some((m.modified().ok()?, m.len())));
        let mut open = self.open.lock().unwrap();
        if open.stamp == Some(stamp) {
            return Ok(());
        }
        let entries = journals::list(&self.data)?;
        open.journals.retain(|id, journal| {
            let kept = entries.iter().any(|e| &e.id == id);
            if !kept {
                journal.stop();
            }
            kept
        });
        let background = *self.background.lock().unwrap();
        for entry in &entries {
            if open.journals.contains_key(&entry.id) {
                continue;
            }
            let journal = PodJournal::open(self, entry.clone())?;
            if let Some(background) = background {
                journal.start(background, &self.agent);
            }
            open.journals.insert(entry.id.clone(), journal);
        }
        open.main = entries.iter().find(|e| e.main).map(|e| e.id.clone());
        open.stamp = Some(stamp);
        Ok(())
    }

    /// The journal named in a route, by its id (or `main`), if the pod has it.
    pub fn journal(&self, id: &str) -> Option<Arc<PodJournal>> {
        if let Err(e) = self.refresh() {
            eprintln!("Could not read the journals: {e}");
        }
        let open = self.open.lock().unwrap();
        let id = if id == api::ONE_JOURNAL { open.main.as_deref()? } else { id };
        open.journals.get(id).cloned()
    }

    /// Every journal the pod keeps.
    pub fn journals(&self) -> Vec<Arc<PodJournal>> {
        if let Err(e) = self.refresh() {
            eprintln!("Could not read the journals: {e}");
        }
        self.open.lock().unwrap().journals.values().cloned().collect()
    }

    /// Each open journal's folders by kind, for `/memory` (readings.rs).
    pub fn folder_sizes(&self) -> Vec<todayd_core::attest::readings::Folder> {
        let open: Vec<Arc<PodJournal>> = self.open.lock().unwrap().journals.values().cloned().collect();
        open.iter().map(|j| crate::readings::folder(&j.entry.id, j.journal.root(), &j.dir)).collect()
    }
}

/// Takes in changes made to a journal's folder on the volume (by hand, a
/// script, a backup restored) as they happen, so devices hear of them at
/// once rather than at their next sync. Runs until the pod stops or the
/// journal is removed.
async fn watch_journal(journal: Arc<PodJournal>) {
    let (_watcher, mut changes) = match live::watch(journal.journal.root()) {
        Ok(watching) => watching,
        Err(e) => {
            eprintln!("Not watching {} for changes: {e}", journal.journal.root().display());
            return;
        }
    };
    while changes.recv().await.is_some() {
        // A save is a few events: wait for them to settle.
        tokio::time::sleep(Duration::from_millis(300)).await;
        while changes.try_recv().is_ok() {}
        let journal = journal.clone();
        if let Err(e) = blocking(move || journal.store.list()).await {
            eprintln!("Could not scan the journal: {e}");
        }
    }
}

/// Keeps a journal in step with its storage (STOR-1): its own changes go
/// out once it has been quiet for the connection's `quiet` minutes, or
/// `max_wait` minutes after the first of them while it keeps changing; the
/// storage's come in every `check`. Both at the start, and when a journal
/// is connected. A failed sync is tried again after 1, 2, 4… minutes, up
/// to an hour. Runs until the pod stops or the journal is removed.
async fn keep_in_storage(journal: Arc<PodJournal>, times: StorageTimes) {
    use tokio::time::Instant;
    let mut changes = journal.store.subscribe();
    let name = journal.entry.folder.clone();
    let mut connection: Option<(String, u64)> = None;
    // When the journal first and last changed with the storage behind it.
    let mut behind: Option<(Instant, Instant)> = None;
    let mut next_check = Instant::now();
    let mut failures = 0u32;
    let mut retry_at: Option<Instant> = None;
    let mut changed = false;
    loop {
        let config = {
            let dir = journal.storage_dir();
            blocking(move || storage::config(&dir)).await
        };
        let config = match config {
            Ok(Some(config)) => config,
            Ok(None) => {
                connection = None;
                changed = false;
                tokio::select! {
                    _ = changes.changed() => {}
                    () = journal.storage_now.notified() => {}
                    () = tokio::time::sleep(times.tick) => {}
                }
                continue;
            }
            Err(e) => {
                eprintln!("Could not read the storage settings of {name}: {e}");
                tokio::time::sleep(times.tick).await;
                continue;
            }
        };
        let now = Instant::now();
        // A new connection, or a check asking for a sync now.
        let new = connection.as_ref() != Some(&(config.connection.clone(), config.retry));
        if new {
            connection = Some((config.connection.clone(), config.retry));
            (failures, retry_at) = (0, None);
            behind = Some((now, now));
        } else if changed {
            let j = journal.clone();
            if let Ok(Some(true)) = blocking(move || j.storage_behind()).await {
                behind = Some((behind.map_or(now, |(first, _)| first), now));
            }
        }
        changed = false;
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let push = new || behind.is_some_and(|(first, last)| now >= last + minutes(config.quiet) || now >= first + minutes(config.max_wait));
        let due = (push || now >= next_check) && retry_at.is_none_or(|at| now >= at);
        if due {
            let j = journal.clone();
            match blocking(move || j.sync_storage(push)).await {
                Ok(Some(summary)) => {
                    next_check = Instant::now() + times.check;
                    if let Some(error) = &summary.error {
                        failures += 1;
                        let wait = Duration::from_secs(60 << (failures - 1).min(6)).min(Duration::from_secs(3600));
                        retry_at = Some(Instant::now() + wait);
                        eprintln!("Could not sync {name} with its storage (tried again in {} min): {error}", wait.as_secs() / 60);
                    } else {
                        if failures > 0 {
                            eprintln!("{name} is in step with its storage again");
                        }
                        (failures, retry_at) = (0, None);
                        if summary.did_something() {
                            eprintln!("Synced {name} with its storage: {}", storage::describe(&summary));
                        }
                    }
                    let j = journal.clone();
                    if !matches!(blocking(move || j.storage_behind()).await, Ok(Some(true))) {
                        behind = None;
                    } else if push && summary.error.is_none() {
                        // Changed again during the sync, or held: from now.
                        behind = Some((Instant::now(), Instant::now()));
                    }
                }
                Ok(None) => connection = None,
                Err(e) => eprintln!("Could not sync {name} with its storage: {e}"),
            }
        }
        tokio::select! {
            r = changes.changed() => changed = r.is_ok(),
            () = journal.storage_now.notified() => {}
            () = tokio::time::sleep(times.tick) => {}
        }
    }
}

impl Pod {
    /// Keeps the pod's other files in its lasting copy, before the pod
    /// stops or when asked (tests).
    pub async fn keep_files_now(&self) {
        let Some(durable) = self.durable.clone() else { return };
        if let Err(e) = blocking(move || durable.flush()).await {
            eprintln!("Could not keep the pod's files in its lasting copy: {e}");
        }
    }

    /// Writes each journal's changes its storage doesn't have yet, before
    /// the pod stops; whatever isn't done within `limit` waits for the next
    /// start.
    pub async fn sync_storage_on_stop(&self, limit: Duration) {
        let work = async {
            for journal in self.journals().into_iter().filter(|j| !j.export_only()) {
                let name = journal.entry.folder.clone();
                let j = journal.clone();
                if !matches!(blocking(move || j.storage_behind()).await, Ok(Some(true))) {
                    continue;
                }
                match blocking(move || journal.sync_storage(true)).await {
                    Ok(Some(summary)) if summary.error.is_none() => eprintln!("Synced {name} with its storage before stopping"),
                    Ok(Some(summary)) => eprintln!("Could not sync {name} with its storage before stopping: {}", summary.error.unwrap_or_default()),
                    Ok(None) => {}
                    Err(e) => eprintln!("Could not sync {name} with its storage before stopping: {e}"),
                }
            }
        };
        if tokio::time::timeout(limit, work).await.is_err() {
            eprintln!("Stopped before every journal was synced with its storage; the rest syncs at the next start");
        }
    }
}

/// How far behind the pod's other files are kept in its lasting copy.
const KEEP_FILES_EVERY: Duration = Duration::from_secs(5);

/// Keeps the pod's other files in its lasting copy as they change.
async fn keep_files(durable: Arc<Durable>) {
    let mut every = tokio::time::interval(KEEP_FILES_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let durable = durable.clone();
        if let Err(e) = blocking(move || durable.flush()).await {
            eprintln!("Could not keep the pod's files in its lasting copy: {e}");
        }
    }
}

/// How long after the pod's start what its lasting copy takes is counted:
/// the listing is a request per thousand objects, and the start's own
/// reads come first.
const COUNT_AFTER: Duration = Duration::from_secs(5);
/// How often it is counted again: the pod counts its own writes, and a day
/// on a pod that runs for days also finds what went by another hand.
const COUNT_EVERY: Duration = Duration::from_secs(24 * 3600);

/// Counts what the lasting copy takes (durable/room.rs), a little after
/// the start and once a day; a count that fails is tried at the next minute.
async fn count_room(durable: Arc<Durable>) {
    tokio::time::sleep(COUNT_AFTER).await;
    loop {
        let counting = durable.clone();
        let wait = match blocking(move || counting.count()).await {
            Ok(room) => {
                eprintln!("The lasting copy takes {}{}", size_words(room.used.unwrap_or(0)), room.room.map(|r| format!(" of {}", size_words(r))).unwrap_or_default());
                COUNT_EVERY
            }
            Err(e) => {
                eprintln!("Could not count what the lasting copy takes: {e}");
                Duration::from_secs(60)
            }
        };
        tokio::time::sleep(wait).await;
    }
}

/// Whether a text file going from `was` bytes to `new` takes a journal's
/// text, `total` now, past `room`. A change that makes the text smaller
/// is never over: a journal past the room can still be cut down.
fn text_over(total: u64, was: u64, new: u64, room: u64) -> bool {
    new > was && total.saturating_sub(was).saturating_add(new) > room
}

/// A size for people: `535 MB`, `4.9 GB`.
pub(crate) fn size_words(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    match bytes {
        b if b >= GB && b % GB == 0 => format!("{} GB", b / GB),
        b if b >= GB => format!("{:.1} GB", b as f64 / GB as f64),
        b if b >= MB => format!("{} MB", b / MB),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

async fn room(State(pod): State<Arc<Pod>>) -> Response {
    match pod.room() {
        Some(room) => Json(api::Room { used: room.used, room: room.room }).into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found", "This pod keeps its journals on its own disks"),
    }
}

/// How often the history is thinned (SYNC-7).
const THIN_EVERY: Duration = Duration::from_secs(3600);

/// Thins a journal's history now and every `THIN_EVERY`.
async fn thin_history(journal: Arc<PodJournal>) {
    let mut every = tokio::time::interval(THIN_EVERY);
    loop {
        every.tick().await;
        let self_journal = journal.clone();
        let journal = journal.clone();
        let name = journal.entry.folder.clone();
        match blocking(move || journal.store.thin()).await {
            Ok(thinned) if thinned.versions > 0 || thinned.contents > 0 => {
                eprintln!("Thinned the history of {name}: {} versions, {} files of content", thinned.versions, thinned.contents);
            }
            Ok(_) => {}
            Err(e) => eprintln!("Could not thin the history of {name}: {e}"),
        }
        // Files for the agent go after 30 days (docs/epics/done/uploads.md).
        let (journal, name) = (self_journal.clone(), self_journal.entry.folder.clone());
        match blocking(move || crate::uploads::sweep(journal.uploads())).await {
            Ok(0) => {}
            Ok(gone) => eprintln!("Deleted {gone} uploaded files of {name}, kept {} days", todayd_core::uploads::KEPT_DAYS),
            Err(e) => eprintln!("Could not delete old uploaded files of {name}: {e}"),
        }
    }
}

/// How long after a journal's start its images are first looked at: a pod
/// just started has its first work to do, and the look lists the journal,
/// which takes in what changed on the volume (the agent's tests write a
/// day and watch).
const UNLINKED_AFTER: Duration = Duration::from_secs(120);

/// Images nothing links go 30 days after their last link went
/// (`unlinked.rs`): looked for a little after the start and every
/// `THIN_EVERY`, and done when the last look is a day old. The day is kept
/// in the journal's pod data, so a pod that only ever runs for minutes (a
/// sandbox ends when idle) still looks once a day: from the hour after a
/// start alone, as it was until 2026-12-21, such a pod never did.
async fn sweep_unlinked(journal: Arc<PodJournal>) {
    tokio::time::sleep(UNLINKED_AFTER).await;
    loop {
        let (swept, name) = (journal.clone(), journal.entry.folder.clone());
        match blocking(move || crate::unlinked::sweep_if_due(&swept.store, &swept.dir)).await {
            Ok(Some(swept)) => {
                if !swept.found.is_empty() {
                    eprintln!("{} images of {name} have no link, deleted in {} days unless linked again: {}", swept.found.len(), crate::unlinked::KEPT_DAYS, swept.found.join(", "));
                }
                if !swept.gone.is_empty() {
                    eprintln!("Deleted {} images of {name} with no link for {} days: {}", swept.gone.len(), crate::unlinked::KEPT_DAYS, swept.gone.join(", "));
                }
            }
            Ok(None) => {}
            Err(e) => eprintln!("Could not look for images of {name} with no link: {e}"),
        }
        tokio::time::sleep(THIN_EVERY).await;
    }
}

pub fn router(pod: Arc<Pod>) -> Router {
    let api = Router::new()
        .route("/v1/device", get(device))
        .route(&format!("/v1/{}", api::ROOM), get(room))
        .route("/v1/pairing-codes", post(new_pairing_code))
        .route("/v1/journals", get(list_journals).post(create_journal))
        .route("/v1/journals/{journal}/files", get(list_files))
        .route("/v1/journals/{journal}/files/{*path}", get(get_file).put(put_file).delete(delete_file))
        .route("/v1/journals/{journal}/events", get(events))
        .route("/v1/journals/{journal}/days/{date}/start", post(start_day))
        .route("/v1/journals/{journal}/days/{date}/pending", post(run_pending))
        .route("/v1/journals/{journal}/days/{date}/sections/{id}/refresh", post(refresh_section))
        .route("/v1/journals/{journal}/days/{date}/again", post(ask_again))
        .route("/v1/journals/{journal}/days/{date}/stop", post(stop_answer))
        .route("/v1/journals/{journal}/secrets", get(get_secrets).put(put_secrets))
        .route("/v1/journals/{journal}/vectors", get(list_vectors))
        .route("/v1/journals/{journal}/vectors/query", post(embed_query))
        .route("/v1/journals/{journal}/search/answer", post(answer_search))
        .route("/v1/journals/{journal}/notes/again", post(ask_again_in_note))
        .route("/v1/journals/{journal}/notes/stop", post(stop_answer_in_note))
        .route("/v1/journals/{journal}/notes/check", post(check_note))
        .route("/v1/journals/{journal}/notes/merge", post(merge_note))
        .route("/v1/journals/{journal}/notes/undo", post(undo_note))
        .route("/v1/journals/{journal}/notes/last-merge", post(last_merge_note))
        .route("/v1/journals/{journal}/notes/summary", post(refresh_note_summary))
        .route("/v1/journals/{journal}/articles/keep", post(keep_article))
        .route("/v1/journals/{journal}/notes/line", post(note_line))
        .route("/v1/journals/{journal}/notes/plans", post(note_plans))
        .route("/v1/journals/{journal}/notes/history", post(note_history))
        .route("/v1/journals/{journal}/notes/changes", post(note_changes))
        .route("/v1/journals/{journal}/notes/version", post(note_version))
        .route("/v1/journals/{journal}/notes/route", post(route_note))
        .route("/v1/journals/{journal}/notes/keep", post(keep_proposal))
        .route("/v1/journals/{journal}/notes/drop", post(drop_proposal))
        .route("/v1/journals/{journal}/notes/take-out", post(take_out_of_note))
        .route("/v1/journals/{journal}/notes/share", post(share_note))
        .route("/v1/journals/{journal}/notes/share-describe", post(describe_share))
        .route("/v1/journals/{journal}/notes/share-state", post(share_state))
        .route("/v1/journals/{journal}/notes/shares", get(shares_list))
        .route("/v1/journals/{journal}/notes/share-stop", post(stop_share))
        .route("/v1/journals/{journal}/uploads", get(list_uploads).post(add_upload))
        .route("/v1/journals/{journal}/uploads/{id}", axum::routing::delete(delete_upload))
        .route("/v1/journals/{journal}/workflows", get(list_workflows))
        .route("/v1/journals/{journal}/workflows/{id}", post(act_on_workflow))
        .route("/v1/journals/{journal}/vectors/{date}", get(get_vectors_day))
        .route("/v1/journals/{journal}/bases/{sha256}", put(put_base))
        .route("/v1/journals/{journal}/unseen", post(unseen))
        .route("/v1/journals/{journal}/storage", get(get_storage).put(put_storage).delete(delete_storage))
        .route("/v1/journals/{journal}/mail", get(get_mail).put(put_mail).delete(delete_mail))
        .route("/v1/journals/{journal}/storage/check", post(check_storage))
        .route("/v1/journals/{journal}/storage/export", post(export_storage))
        .route("/v1/restore", post(restore))
        .route("/v1/agent", get(get_agent).put(put_agent))
        .route("/v1/agent/check", post(check_agent))
        .route("/v1/agent/usage", get(agent_usage))
        .route("/v1/present", post(present))
        .route("/v1/wake", post(wake))
        .route_layer(middleware::from_fn_with_state(pod.clone(), authorize))
        .layer(DefaultBodyLimit::max(pod.max_upload()))
        // Pairing is how a device gets its token, so it needs none: a
        // code and a name, and no more read from a stranger than that.
        .route("/v1/pair", post(pair).layer(DefaultBodyLimit::max(MAX_PAIR)));
    Router::new()
        .route("/health", get(health))
        .route("/attestation", get(attestation))
        .nest("/api", api)
        .layer(middleware::from_fn_with_state(pod.clone(), ending))
        .layer(middleware::from_fn(crate::readings::count_bodies))
        .layer(middleware::from_fn_with_state(pod.clone(), too_large))
        .with_state(pod)
}

/// What a private pod answers outside TLS, to its host only: that it is
/// up, whether it is in use, and its stop (activity.rs). Its API is
/// reached through TLS only.
pub fn plain(activity: Arc<crate::activity::Activity>) -> Router {
    plain_with(activity, crate::readings::Source::none())
}

/// The same, with `/memory` (readings.rs) sizing the folders of `readings`.
pub fn plain_with(activity: Arc<crate::activity::Activity>, readings: Arc<crate::readings::Source>) -> Router {
    let memory = get(move || {
        let readings = readings.clone();
        async move { Json(tokio::task::spawn_blocking(move || readings.read()).await.unwrap_or_default()) }
    });
    Router::new().route("/health", get(health)).route("/activity", get(activity_report)).route("/stop", post(stop)).with_state(activity).route("/memory", memory)
}

async fn activity_report(State(activity): State<Arc<crate::activity::Activity>>) -> Json<crate::activity::Report> {
    Json(activity.report())
}

/// The host's stop: taken if its numbers still hold, `409` if they don't.
async fn stop(State(activity): State<Arc<crate::activity::Activity>>, Json(asked): Json<crate::activity::Stop>) -> Response {
    if activity.stop(asked) {
        eprintln!("Stopping: asked by the host ({:?})", activity.report());
        StatusCode::ACCEPTED.into_response()
    } else {
        (StatusCode::CONFLICT, Json(activity.report())).into_response()
    }
}

/// Once the pod is stopping, it takes no more requests: an app told so
/// opens another session (`api::ENDING`).
/// A body larger than the pod takes, refused by its stated length, in the
/// pod's own words. The body is read and thrown away as it comes, a piece
/// at a time, before the answer: answered while the device still sends, the
/// connection was closed under it and the words never arrived (PM-11). Past
/// `DRAIN_MOST` the connection is closed as before. One sent without a
/// length is cut off at the same size by `DefaultBodyLimit`. The outermost
/// layer, so a refused body is never counted as held (`count_bodies`).
async fn too_large(State(pod): State<Arc<Pod>>, request: Request, next: Next) -> Response {
    let length = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(0);
    let most = pod.max_upload() as u64;
    if length > most {
        let mb = |bytes: u64| bytes.div_ceil(1 << 20);
        let message = format!("This file is {} MB; this pod takes files of {} MB at most", mb(length), mb(most));
        if length <= DRAIN_MOST {
            use futures_util::StreamExt;
            let mut body = request.into_body().into_data_stream();
            let mut read = 0u64;
            while let Some(Ok(piece)) = body.next().await {
                read += piece.len() as u64;
                if read > DRAIN_MOST {
                    break;
                }
            }
        }
        return error(StatusCode::PAYLOAD_TOO_LARGE, api::TOO_LARGE, &message);
    }
    next.run(request).await
}

/// The most of a refused body read and thrown away before its answer.
const DRAIN_MOST: u64 = 128 << 20;

async fn ending(State(pod): State<Arc<Pod>>, request: Request, next: Next) -> Response {
    if pod.agent.activity().is_stopping() && request.uri().path().starts_with("/api/") {
        return error(StatusCode::SERVICE_UNAVAILABLE, api::ENDING, "The pod's session is ending");
    }
    next.run(request).await
}

/// An app says I am there, on real input (`api::PRESENT`): `authorize`
/// counts it.
async fn present() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// The longest a wake waits for the runs it took up.
const WAKE_MOST: Duration = Duration::from_secs(15 * 60);

/// A device woke the pod for a job due (app-driven jobs, WAKE-1): each
/// journal's jobs are looked at now, and the answer says what was taken
/// up and, once those runs end or `wait_secs` passes, which posted. Not a
/// word of mine: a session only wakes used ends a minute after its work.
async fn wake(State(pod): State<Arc<Pod>>, Json(ask): Json<api::WakeAsk>) -> Json<api::Woken> {
    pod.agent.activity().woken();
    let wait = Duration::from_secs(ask.wait_secs).min(WAKE_MOST);
    let journals = pod.journals();
    let found = futures_util::future::join_all(journals.iter().map(|j| j.jobs.wake(wait))).await;
    let mut woken = api::Woken { finished: true, journals: Vec::new() };
    for (journal, found) in journals.iter().zip(found) {
        woken.finished &= found.finished;
        if !found.taken.is_empty() {
            eprintln!("A wake took up {} jobs in {}, {} posted", found.taken.len(), journal.entry.folder, found.posted.len());
            woken.journals.push(api::WokenJournal { id: journal.id().to_owned(), taken: found.taken, posted: found.posted });
        }
    }
    Json(woken)
}

/// Whether a request is a word of mine for the pod's activity: what
/// changes something, and an app saying I am there. Reads, what a sync
/// asks before it knows it has anything to send, and a device's wake for
/// a job, are not.
fn is_mine(method: &axum::http::Method, path: &str) -> bool {
    const READS: [&str; 7] = ["/unseen", "/notes/plans", "/notes/history", "/notes/changes", "/notes/version", "/notes/last-merge", "/v1/wake"];
    let read = *method == axum::http::Method::GET || *method == axum::http::Method::HEAD || READS.iter().any(|r| path.ends_with(r));
    !read
}

/// Runs the store's blocking file work off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> std::io::Result<T> + Send + 'static) -> std::io::Result<T> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

fn io_error(e: std::io::Error) -> Response {
    if e.kind() == std::io::ErrorKind::InvalidInput {
        return error(StatusCode::BAD_REQUEST, "invalid", &e.to_string());
    }
    eprintln!("Sync failed: {e}");
    error(StatusCode::INTERNAL_SERVER_ERROR, "io", "The pod could not read or write its files")
}

pub(crate) fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (status, Json(json!({ "kind": kind, "message": message }))).into_response()
}

fn no_journal() -> Response {
    error(StatusCode::NOT_FOUND, "not_found", "The pod has no such journal")
}

async fn list_files(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || j.store.list()).await {
        Ok(listing) => Json(listing).into_response(),
        Err(e) => io_error(e),
    }
}

async fn get_file(State(pod): State<Arc<Pod>>, Path((journal, path)): Path<(String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || j.store.read(&path)).await {
        Ok(Some((bytes, rev))) => ([(header::ETAG, format!("\"{rev}\""))], bytes).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "The pod has no such file"),
        Err(e) => io_error(e),
    }
}

async fn put_file(
    State(pod): State<Arc<Pod>>,
    Extension(device): Extension<Device>,
    Path((journal, path)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let expect = match (if_match(&headers), text(&headers, header::IF_NONE_MATCH)) {
        (Some(Some(rev)), None) => Expect::Rev(rev),
        (Some(None), None) => return bad_tag(),
        (None, Some("*")) => Expect::New,
        _ => return error(StatusCode::PRECONDITION_REQUIRED, "invalid", "Send If-Match with the rev changed from, or If-None-Match: *"),
    };
    // The journal's id is its own for good: settings without it, or with
    // another journal's, are refused rather than stored.
    if path == settings::FILE_NAME && settings::id_in(&body).as_deref() != Some(j.id()) {
        let message = "These settings are another journal's, or have lost this journal's id";
        return error(StatusCode::CONFLICT, api::WRONG_JOURNAL, message);
    }
    // A rename to a name another journal here has is refused; a name
    // shared already (from before names were unique) may stay.
    if path == settings::FILE_NAME
        && let Some(name) = settings::name_in(&body)
        && !settings::same_name(&name, &j.info().name)
        && let Some(other) = pod.journals().iter().map(|other| other.info()).find(|o| o.id != j.id() && settings::same_name(&o.name, &name))
    {
        return error(StatusCode::CONFLICT, api::NAME_TAKEN, &journals::NameTaken(other.name).to_string());
    }
    if let Some(kept) = j.store.lasting() {
        let (now, new) = (kept.size_of(&path).unwrap_or(0), body.len() as u64);
        if crate::durable::journal::lazy(&path) {
            // An attachment new to the pod, or larger than it was.
            if new > now
                && let Some(full) = pod.no_room_for(new - now)
            {
                return full;
            }
        } else if text_over(kept.text_bytes(), now, new, KEPT_TEXT_ROOM) {
            let message = format!("This journal's text is at the most this pod holds ({}). This change isn't kept on the pod", size_words(KEPT_TEXT_ROOM));
            return error(StatusCode::INSUFFICIENT_STORAGE, api::FULL, &message);
        }
    }
    let base = text(&headers, header::HeaderName::from_static(api::BASE)).map(str::to_owned);
    stored(blocking(move || j.store.put_mine(&path, &body, expect, base.as_deref(), &device.name)).await)
}

/// A storage route's refusal: `422` with a reason for people.
fn storage_refused(message: &str) -> Response {
    error(StatusCode::UNPROCESSABLE_ENTITY, api::STORAGE_REFUSED, message)
}

async fn get_storage(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || j.storage_info()).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

/// Connects the journal to a git repo, making its deploy key. The same
/// repo again keeps the connection (and its key) as it is.
async fn put_storage(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(new): Json<api::ConnectStorage>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let url = match storage::git::repo_url(&new.url) {
        Ok(url) => url,
        Err(message) => return storage_refused(message),
    };
    let backend = storage::Backend::Git { url, branch: new.branch.unwrap_or_else(|| "main".into()) };
    let connected = blocking(move || {
        let dir = storage::dir(&j.dir);
        if storage::config(&dir)?.is_none_or(|c| c.backend != backend) {
            storage::connect(&j.dir, backend, storage::QUIET, storage::MAX_WAIT)?;
        }
        storage::git::deploy_key(&dir)?;
        j.storage_info()
    })
    .await;
    match connected {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn delete_storage(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || storage::disconnect(&j.dir).and_then(|_| j.storage_info())).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn get_mail(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || Ok(j.mail_info())).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

fn mail_refused(message: &str) -> Response {
    error(StatusCode::UNPROCESSABLE_ENTITY, api::MAIL_REFUSED, message)
}

/// Connects the journal's agent to a Gmail account (docs/epics/gmail.md,
/// MAIL-1): signs in with what was given, and keeps it only if Google
/// took it. The password is kept on the pod and goes nowhere from it.
async fn put_mail(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(new): Json<api::ConnectMail>) -> Response {
    use crate::agent::mail::{ADDRESS, Account, MAILBOX, PASSWORD};
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let Some(password) = new.password.clone().or_else(|| j.tool_secret(PASSWORD)) else {
        return mail_refused("Give the app password too");
    };
    let account = match Account::new(&new.address, &password, new.mailbox.as_deref()) {
        Ok(account) => account,
        Err(why) => return mail_refused(&why),
    };
    if let Err(why) = pod.agent.mail.sign_in(&account).await {
        return mail_refused(&why.to_string());
    }
    let saved = blocking(move || {
        todayd_core::secrets::set(&j.dir, ADDRESS, &account.address)?;
        todayd_core::secrets::set(&j.dir, PASSWORD, &account.password)?;
        match &account.mailbox {
            Some(mailbox) => todayd_core::secrets::set(&j.dir, MAILBOX, mailbox)?,
            None => todayd_core::secrets::remove(&j.dir, MAILBOX)?,
        }
        Ok(j.mail_info())
    })
    .await;
    match saved {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn delete_mail(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    use crate::agent::mail::{ADDRESS, MAILBOX, PASSWORD};
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let removed = blocking(move || {
        for key in [PASSWORD, ADDRESS, MAILBOX] {
            todayd_core::secrets::remove(&j.dir, key)?;
        }
        Ok(j.mail_info())
    })
    .await;
    match removed {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn check_storage(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let checked = blocking(move || {
        // The check's refusal is the answer; reading the status after it isn't.
        Ok(j.check_storage().map_err(|e| e.to_string()).and_then(|()| j.storage_info().map_err(|e| e.to_string())))
    })
    .await;
    match checked {
        Ok(Ok(info)) => Json(info).into_response(),
        Ok(Err(message)) => storage_refused(&message),
        Err(e) => io_error(e),
    }
}

/// Brings the journal's repo to the journal as it is now, on a pod that
/// only exports, and answers when it is done. A failed export is `422`
/// with why; it is also kept, for the status.
async fn export_storage(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if !j.export_only() {
        return storage_refused("This pod keeps the journal in step with its repo by itself: there is nothing to export");
    }
    let durable = pod.durable.clone();
    let working = pod.agent.activity().work();
    let exported = blocking(move || {
        let _working = working;
        let exported = j.export_storage().map_err(|e| e.to_string());
        // How it went, and a host learned, are among the pod's other files.
        if let Some(durable) = durable {
            let _ = durable.flush();
        }
        Ok(match exported {
            Ok(Some(done)) => {
                eprintln!("Exported {}: {} written, {} removed, {} not sent", j.entry.folder, done.written.len(), done.removed.len(), done.failed.len());
                j.storage_info().map_err(|e| e.to_string())
            }
            Ok(None) => Err("This journal isn't connected to a repo".to_owned()),
            Err(why) => Err(why),
        })
    })
    .await;
    match exported {
        Ok(Ok(info)) => Json(info).into_response(),
        Ok(Err(message)) => storage_refused(&message),
        Err(e) => io_error(e),
    }
}

/// Makes the journal kept in a git repo on the pod (STOR-4), or answers
/// with the key to add to the repo first.
async fn restore(State(pod): State<Arc<Pod>>, Json(from): Json<api::ConnectStorage>) -> Response {
    // A pod that keeps its journals in an object store takes nothing from
    // a repo (private-pod-store, PP-B2).
    if pod.durable.is_some() {
        return storage_refused("This pod doesn't make a journal from a repo: it only exports to one");
    }
    let url = match storage::git::repo_url(&from.url) {
        Ok(url) => url,
        Err(message) => return storage_refused(message),
    };
    let backend = storage::Backend::Git { url: url.clone(), branch: from.branch.unwrap_or_else(|| "main".into()) };
    let place = backend.describe();
    enum Restoring {
        Made(String),
        Waiting { key: String, why: String },
        Refused(String),
    }
    let restoring = {
        let pod = pod.clone();
        blocking(move || match storage::restore::restore(&pod.parent, &pod.data, backend.clone()) {
            Ok(restored) => Ok(Restoring::Made(restored.entry.id)),
            Err(e) if storage::restore::is_unreachable(&e) => Ok(Restoring::Waiting { key: storage::restore::deploy_key(&pod.data, &backend)?, why: e.to_string() }),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::InvalidData) || journals::is_name_taken(&e) => {
                Ok(Restoring::Refused(e.to_string()))
            }
            Err(e) => Err(e),
        })
        .await
    };
    match restoring {
        Ok(Restoring::Made(id)) => match pod.journal(&id) {
            Some(journal) => Json(api::Restore { journal: Some(journal.info()), place, ..api::Restore::default() }).into_response(),
            None => error(StatusCode::INTERNAL_SERVER_ERROR, "io", "The pod made the journal but could not open it"),
        },
        Ok(Restoring::Waiting { key, why }) => {
            Json(api::Restore { place, public_key: Some(key), key_page: storage::git::key_page(&url), waiting: Some(why), ..api::Restore::default() }).into_response()
        }
        Ok(Restoring::Refused(message)) => storage_refused(&message),
        Err(e) => io_error(e),
    }
}

async fn get_agent(State(pod): State<Arc<Pod>>) -> Response {
    match blocking(move || pod.agent.info()).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn put_agent(State(pod): State<Arc<Pod>>, Json(change): Json<api::AgentChange>) -> Response {
    match blocking(move || {
        let was_named = pod.agent.info()?.named;
        let mut info = pod.agent.change(change)?;
        // Named for the first time on a new pod: its one journal gets the welcome's lessons (beta-first-start.md,
        // "The lessons"), if it has no jobs yet.
        if !was_named && info.named {
            if let [journal] = pod.journals().as_slice() {
                info.lessons = crate::agent::lessons::add(journal, chrono::Local::now().naive_local())?;
            }
        }
        Ok::<_, std::io::Error>(info)
    })
    .await
    {
        Ok(info) => Json(info).into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => error(StatusCode::UNPROCESSABLE_ENTITY, api::AGENT_REFUSED, &e.to_string()),
        Err(e) => io_error(e),
    }
}

/// Calls the agent's model once; how it went is in the answer's `check`.
/// What the agent's calls cost over the last `days` days (`?days=N`, 1 by
/// default): by feature, journal and item (`UsageReport`).
async fn agent_usage(State(pod): State<Arc<Pod>>, axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let days = query.get("days").and_then(|d| d.parse().ok()).unwrap_or(1);
    let names: std::collections::HashMap<String, String> = journals::list(&pod.data)
        .unwrap_or_default()
        .iter()
        .map(|entry| (entry.id.clone(), journals::identity(&pod.parent.join(&entry.folder), entry).name))
        .collect();
    match pod.agent.usage(days, &names) {
        Ok(report) => Json(report).into_response(),
        Err(e) => io_error(e),
    }
}

async fn check_agent(State(pod): State<Arc<Pod>>) -> Response {
    match pod.agent.check().await {
        Ok(info) => Json(info).into_response(),
        Err(e) => io_error(e),
    }
}

async fn delete_file(
    State(pod): State<Arc<Pod>>,
    Extension(device): Extension<Device>,
    Path((journal, path)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let rev = match if_match(&headers) {
        Some(Some(rev)) => rev,
        Some(None) => return bad_tag(),
        None => return error(StatusCode::PRECONDITION_REQUIRED, "invalid", "Send If-Match with the rev last synced"),
    };
    stored(blocking(move || j.store.delete(&path, rev, &device.name)).await)
}

/// A device's copy of the version an upload was changed from, which the
/// pod's history no longer has (SYNC-7).
async fn put_base(State(pod): State<Arc<Pod>>, Path((journal, sha256)): Path<(String, String)>, body: Bytes) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || j.store.keep_base(&sha256, &body)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => io_error(e),
    }
}

/// Which of a device's hashes were never a version of the journal.
async fn unseen(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(asked): Json<api::Hashes>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || j.store.unseen(asked.hashes)).await {
        Ok(hashes) => Json(api::Hashes { hashes }).into_response(),
        Err(e) => io_error(e),
    }
}

fn text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim)
}

/// The rev in `If-Match`, if it is sent; `Some(None)` if it isn't a rev.
fn if_match(headers: &HeaderMap) -> Option<Option<u64>> {
    text(headers, header::IF_MATCH).map(|tag| tag.trim_matches('"').parse().ok())
}

fn bad_tag() -> Response {
    error(StatusCode::BAD_REQUEST, "invalid", "If-Match must be a rev, like \"12\"")
}

fn stored(result: std::io::Result<store::Put>) -> Response {
    match result {
        Ok(store::Put::Stored(rev)) => Json(Stored { rev, merged: false }).into_response(),
        Ok(store::Put::Merged(rev)) => Json(Stored { rev, merged: true }).into_response(),
        Ok(store::Put::Moved(rev)) => {
            let message = "The pod's copy has changed; sync again".to_owned();
            (StatusCode::PRECONDITION_FAILED, Json(Moved { kind: api::MOVED.into(), message, rev })).into_response()
        }
        Ok(store::Put::BaseMissing(rev)) => {
            let message = "The pod no longer has the version this was changed from; send it to bases/ and try again".to_owned();
            (StatusCode::PRECONDITION_FAILED, Json(Moved { kind: api::BASE_MISSING.into(), message, rev: Some(rev) })).into_response()
        }
        Err(e) => io_error(e),
    }
}

/// Tools run for today only. A device a time zone away may name the day
/// before or after the pod's today; any further is refused (the answer).
fn not_today(j: &PodJournal, date: &str) -> Option<Response> {
    let today = journal::today(settings::read(j.journal.root()).day_start);
    let day = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
    match (day(date), day(&today)) {
        (Some(d), Some(t)) if (d - t).num_days().abs() <= 1 => None,
        _ => Some(error(StatusCode::BAD_REQUEST, "invalid", "Sections are filled on today only")),
    }
}

/// A runner error as an answer, its kind kept for the device.
fn run_error(e: journal::Error) -> Response {
    let status = match e.kind {
        "invalid" => StatusCode::BAD_REQUEST,
        "not_found" => StatusCode::NOT_FOUND,
        "conflict" => StatusCode::CONFLICT,
        _ => {
            eprintln!("A run failed: {}", e.message);
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, e.kind, &e.message)
}

/// Creates today from the journal's template if it has no file, starting
/// its tools; answers once it is written. Requests from two devices
/// make one day: the runner waits for the first.
async fn start_day(State(pod): State<Arc<Pod>>, Path((journal, date)): Path<(String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if let Some(response) = not_today(&j, &date) {
        return response;
    }
    match j.runner.start_day(&j.journal, &date).await {
        Ok(_) => Json(json!({})).into_response(),
        Err(e) => run_error(e),
    }
}

async fn run_pending(State(pod): State<Arc<Pod>>, Path((journal, date)): Path<(String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if let Some(response) = not_today(&j, &date) {
        return response;
    }
    match j.runner.run_pending(&j.journal, &date) {
        Ok(()) => Json(json!({})).into_response(),
        Err(e) => run_error(e),
    }
}

async fn refresh_section(State(pod): State<Arc<Pod>>, Path((journal, date, id)): Path<(String, String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if let Some(response) = not_today(&j, &date) {
        return response;
    }
    match j.runner.refresh_section(&j.journal, &date, &id) {
        Ok(run_id) => Json(RunStarted { run_id }).into_response(),
        Err(e) => run_error(e),
    }
}

/// What the pod has for search by meaning (docs/epics/done/search-by-meaning.md):
/// its model and each day's vectors file by tag, for devices to copy.
async fn list_vectors(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let Some(embedder) = j.embedder() else {
        return Json(todayd_core::sync::api::VectorsInfo::default()).into_response();
    };
    let profile = embedder.profile();
    match blocking(move || j.vectors(profile)).await {
        Ok(vectors) => Json(todayd_core::sync::api::VectorsInfo { model: Some(profile.id.to_owned()), complete: vectors.complete(), days: vectors.tags() }).into_response(),
        Err(e) => io_error(e),
    }
}

/// A day's vectors file.
async fn get_vectors_day(State(pod): State<Arc<Pod>>, Path((journal, date)): Path<(String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let Some(embedder) = j.embedder() else {
        return error(StatusCode::NOT_FOUND, "not_found", "The pod has no model for search by meaning");
    };
    let profile = embedder.profile();
    match blocking(move || j.vectors(profile)?.day_file(&date).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.message))).await {
        Ok(Some(bytes)) => ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "No vectors for that day"),
        Err(e) => io_error(e),
    }
}

/// How many note sections found by meaning a query is answered with.
const QUERY_NOTES: usize = 20;

/// A device's query embedded by the pod's model, for a search by meaning
/// on the device.
async fn embed_query(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(query): Json<todayd_core::sync::api::QueryText>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let Some(embedder) = j.embedder() else {
        return error(StatusCode::NOT_FOUND, "not_found", "The pod has no model for search by meaning");
    };
    if query.text.trim().is_empty() || query.text.len() > 2_000 {
        return error(StatusCode::BAD_REQUEST, "invalid", "Give a query of up to 2,000 bytes");
    }
    match embedder.embed_query(&query.text).await {
        Ok(vector) => {
            // The notes' sections by meaning too (TOP-7): devices don't copy their vectors.
            let notes = j.vectors(embedder.profile()).map(|v| v.search_notes(&vector, QUERY_NOTES)).unwrap_or_default();
            Json(todayd_core::sync::api::QueryVector { model: embedder.profile().id.to_owned(), vector, notes }).into_response()
        }
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => error(StatusCode::SERVICE_UNAVAILABLE, api::MODEL, &format!("Search by meaning is unavailable now: {e}")),
        Err(e) => error(StatusCode::SERVICE_UNAVAILABLE, api::MODEL, &format!("The model couldn't embed it: {e}")),
    }
}

/// A search answered by the conversation model from the results a device
/// shows (docs/epics/search-answers.md, ASK-4): no answer when they don't
/// hold it.
async fn answer_search(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::SearchAsk>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if ask.query.trim().is_empty() || ask.query.len() > crate::agent::lookup::MAX_QUERY || ask.shown.len() > 200 {
        return error(StatusCode::BAD_REQUEST, "invalid", "Give a query of up to 500 bytes and the results shown");
    }
    match crate::agent::lookup::answer(&pod.agent, &j, &ask).await {
        Ok(answer) => Json(answer).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

/// The agent's name for a new note from the words it starts from (a log;
/// topics-by-content, TC-4).
async fn check_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteText>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if note.words.trim().is_empty() {
        return error(StatusCode::BAD_REQUEST, "invalid", "Give the words the note starts from");
    }
    match crate::agent::notes::check(&pod.agent, &j, &note.words).await {
        Ok(check) => Json(check).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

/// The agent folds a note's New into its document (topics epic, TOP-4).
async fn merge_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteMergeAsk>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let how = crate::agent::notes::MergeHow { note: note.note, only: note.only, notes: note.notes };
    match crate::agent::notes::merge(&pod.agent, &j, &note.name, &how).await {
        Ok(done) => Json(todayd_core::sync::api::NoteMerged { merged: done.merged, left_out: done.left_out, logs: done.logs }).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

/// Takes a log out of a note, its merged text with it (TOP-3).
async fn take_out_of_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::NoteTakeOut>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match crate::agent::notes::take_out(&pod.agent, &j, &ask.name, &ask.target).await {
        Ok(taken) => Json(taken).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

/// Routes one thread now, at my asking: to the notes the agent finds it fits.
async fn route_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::NoteRoute>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match crate::agent::notes::route_now(&pod.agent, &j, &ask.target).await {
        Ok(routed) => Json(routed).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

/// A proposed log kept: the log goes into the note's New.
async fn keep_proposal(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::NoteProposal>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match tokio::task::spawn_blocking(move || crate::agent::notes::proposals::keep(&j, &ask.note, &ask.thread)).await {
        Ok(Ok(kept)) => Json(kept).into_response(),
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, "io", &e.to_string()),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, "io", &e.to_string()),
    }
}

/// A proposed log dropped: a wrong match.
async fn drop_proposal(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::NoteProposal>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match tokio::task::spawn_blocking(move || crate::agent::notes::proposals::drop_row(&j, &ask.note, &ask.thread)).await {
        Ok(Ok(dropped)) => Json(dropped).into_response(),
        Ok(Err(e)) => error(StatusCode::INTERNAL_SERVER_ERROR, "io", &e.to_string()),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, "io", &e.to_string()),
    }
}

/// Keeps the page at an address as an article, at my asking ("Read here",
/// epic `reader.md`): its name, or why it can't be read here.
async fn keep_article(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(ask): Json<todayd_core::sync::api::ArticleAsk>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    Json(match crate::agent::articles::keep(&j, &pod.agent.web, &ask.url, None, true).await {
        Ok(name) => todayd_core::sync::api::ArticleKept { name: Some(name), why: None },
        Err(why) => todayd_core::sync::api::ArticleKept { name: None, why: Some(why.words()) },
    })
    .into_response()
}

/// Writes a note's summary again now, at my asking (TC-8).
async fn refresh_note_summary(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match crate::agent::summaries::refresh(&pod.agent, &j, &note.name).await {
        Ok(outcome) => Json(todayd_core::sync::api::NoteSummary { outcome: outcome.to_owned() }).into_response(),
        Err(why) => error(StatusCode::SERVICE_UNAVAILABLE, "agent", &why),
    }
}

fn shared_answer(answer: Result<todayd_core::sync::api::ShareState, crate::shares::Refused>) -> Response {
    match answer {
        Ok(state) => Json(state).into_response(),
        Err((status, why)) => error(status, todayd_core::sync::api::SHARE_REFUSED, &why),
    }
}

/// A share made at the control plane by this device, kept and published (docs/epics/share-note.md).
async fn share_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(asked): Json<todayd_core::sync::api::ShareAsk>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    shared_answer(crate::shares::share(&j, &j.shares, asked).await)
}

/// A shared note's description changed, its page written again.
async fn describe_share(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(asked): Json<todayd_core::sync::api::ShareDescribe>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    shared_answer(crate::shares::describe(&j, &j.shares, &asked.name, &asked.description).await)
}

/// What the pod shares of a note.
async fn share_state(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    Json(crate::shares::state(&j, &j.shares, &note.name)).into_response()
}

/// Every note the journal shares.
async fn shares_list(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    Json(crate::shares::list(&j, &j.shares)).into_response()
}

/// A note's share stopped.
async fn stop_share(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    shared_answer(crate::shares::stop(&j, &j.shares, &note.name).await)
}

/// Whose a note's line is, the agent's or mine; handed back to the agent at my asking (TC-9).
async fn note_line(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteLine>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match crate::agent::summaries::owner(&j, &note.name, note.hand_back) {
        Ok(owner) => Json(todayd_core::sync::api::NoteSummary { outcome: owner.to_owned() }).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why),
    }
}

/// How the agent would fold each log waiting in a note's New into it.
async fn note_plans(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::agent::notes::plans(&j, &note.name).map_err(std::io::Error::other)).await {
        Ok(plans) => Json(plans).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why.to_string()),
    }
}

/// A note's document as it was, the newest version first.
async fn note_history(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::agent::notes::history(&j, &note.name).map_err(std::io::Error::other)).await {
        Ok(history) => Json(history).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why.to_string()),
    }
}

/// What changed a note's document, and from where (docs/epics/note-threads.md).
async fn note_changes(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    if !todayd_core::notes::is_name(&note.name) {
        return error(StatusCode::NOT_FOUND, "note", "Not a note's name");
    }
    match blocking(move || Ok::<_, std::io::Error>(crate::agent::changes::list(&j, &note.name))).await {
        Ok(changes) => Json(todayd_core::sync::api::NoteChanges { changes }).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why.to_string()),
    }
}

/// A note's document at one earlier version.
async fn note_version(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteRev>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::agent::notes::version(&j, &note.name, note.rev).map_err(std::io::Error::other)).await {
        Ok(version) => Json(version).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why.to_string()),
    }
}

/// Puts back a note's document from before its last merge (TOP-4).
async fn undo_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::agent::notes::undo(&j, &note.name).map_err(std::io::Error::other)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::CONFLICT, "conflict", &e.to_string()),
    }
}

/// A note's last merge, while Undo would still put it back.
async fn last_merge_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(note): Json<todayd_core::sync::api::NoteName>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || Ok::<_, std::io::Error>(crate::agent::notes::last_merge(&j, &note.name))).await {
        Ok(last) => Json(todayd_core::sync::api::NoteLast { last }).into_response(),
        Err(why) => error(StatusCode::NOT_FOUND, "note", &why.to_string()),
    }
}

/// Keeps a file for the agent (docs/epics/done/uploads.md, UP-1): checked by
/// its bytes, and kept in the pod's data, never in the journal.
async fn add_upload(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>, body: Bytes) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let name = query.get("name").cloned().unwrap_or_default();
    if let Some(full) = pod.no_room_for(body.len() as u64) {
        return full;
    }
    let durable = pod.durable.clone();
    let add = move || {
        let added = crate::uploads::add(j.uploads(), &name, &body)?;
        // Its bytes are in the lasting copy; its meta too, before the
        // device is told the file is kept.
        if let (Ok(upload), Some(durable)) = (&added, durable)
            && let Err(e) = durable.flush()
        {
            let _ = crate::uploads::remove(j.uploads(), &upload.id);
            return Err(e);
        }
        Ok(added)
    };
    match blocking(add).await {
        Ok(Ok(upload)) => Json(upload).into_response(),
        Ok(Err(refused)) => error(StatusCode::UNPROCESSABLE_ENTITY, todayd_core::sync::api::UPLOAD_REFUSED, &refused.0),
        Err(e) => io_error(e),
    }
}

async fn list_uploads(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::uploads::list(j.data_dir())).await {
        Ok(uploads) => Json(todayd_core::sync::api::Uploads { uploads }).into_response(),
        Err(e) => io_error(e),
    }
}

/// Deletes a file for the agent; one already gone is fine.
async fn delete_upload(State(pod): State<Arc<Pod>>, Path((journal, id)): Path<(String, String)>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || crate::uploads::remove(j.uploads(), &id)).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => io_error(e),
    }
}

/// The journal's workflows, for the workflows' view (WF-8).
async fn list_workflows(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || Ok(crate::agent::workflows::summaries(&j))).await {
        Ok(all) => Json(all).into_response(),
        Err(e) => io_error(e),
    }
}

/// A button pressed in the workflows' view: the runner takes its word as
/// it takes a plan's post's.
async fn act_on_workflow(State(pod): State<Arc<Pod>>, Path((journal, id)): Path<(String, String)>, Json(act): Json<todayd_core::sync::api::WorkflowAct>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    match blocking(move || Ok(crate::agent::workflows::act(&j, &id, &act.word))).await {
        Ok(Ok(said)) => Json(said).into_response(),
        Ok(Err(why)) => error(StatusCode::CONFLICT, "conflict", &why),
        Err(e) => io_error(e),
    }
}

async fn get_secrets(State(pod): State<Arc<Pod>>, Path(journal): Path<String>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let rev = *j.store.subscribe().borrow();
    match blocking(move || j.secrets.all()).await {
        Ok(secrets) => Json(Secrets { rev, secrets }).into_response(),
        Err(e) => io_error(e),
    }
}

/// Takes the secrets a device saved, each if newer than the pod's; a
/// change raises the journal's rev, so the other devices sync and take it.
async fn put_secrets(
    State(pod): State<Arc<Pod>>,
    Extension(device): Extension<Device>,
    Path(journal): Path<String>,
    Json(changes): Json<Vec<SecretChange>>,
) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let allowed: Vec<String> = tools::config::secret_keys().into_iter().map(|(key, _)| key).collect();
    let result = blocking(move || {
        let (secrets, changed) = j.secrets.put(changes, &device.name, &allowed)?;
        let rev = if changed { j.store.bump()? } else { *j.store.subscribe().borrow() };
        Ok(Secrets { rev, secrets })
    })
    .await;
    match result {
        Ok(secrets) => Json(secrets).into_response(),
        Err(e) => io_error(e),
    }
}

/// Keeps a connection alive through proxies that close quiet ones.
const PING_EVERY: Duration = Duration::from_secs(30);

/// The journal's live updates: its rev at once and after every change.
async fn events(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, upgrade: WebSocketUpgrade) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    let mut changes = j.store.subscribe();
    let mut runs = j.runs.subscribe();
    let activity = pod.agent.activity();
    upgrade.on_upgrade(move |mut socket: WebSocket| async move {
        let mut ping = tokio::time::interval(PING_EVERY);
        let send = async |socket: &mut WebSocket, pushed: &Pushed| socket.send(Message::Text(serde_json::to_string(pushed).expect("serializes").into())).await;
        let (shown, mut answers) = j.answers.subscribe();
        if send(&mut socket, &Pushed::Answers { answers: shown }).await.is_err() {
            return;
        }
        loop {
            let rev = *changes.borrow_and_update();
            if send(&mut socket, &Pushed::Changed(Changed { rev })).await.is_err() {
                return;
            }
            loop {
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        break;
                    }
                    run = runs.recv() => match run {
                        Ok(run) => {
                            let text = serde_json::to_string(&Pushed::Run { run }).expect("serializes");
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                return;
                            }
                        }
                        // Progress events carry the whole body, so the next
                        // one makes up for those missed.
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => return,
                    },
                    answer = answers.recv() => {
                        let pushed = match answer {
                            Ok(answer) => Pushed::Answer { answer },
                            // All of them again, for those missed.
                            Err(broadcast::error::RecvError::Lagged(_)) => Pushed::Answers { answers: j.answers.subscribe().0 },
                            Err(broadcast::error::RecvError::Closed) => return,
                        };
                        if send(&mut socket, &pushed).await.is_err() {
                            return;
                        }
                    }
                    message = socket.recv() => match message {
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                        _ => {}
                    },
                    _ = ping.tick() => {
                        if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                            return;
                        }
                    }
                    // The session ends: the app doesn't open another by
                    // itself, the next thing I do does.
                    () = activity.stopped() => {
                        let _ = send(&mut socket, &Pushed::Ended { ended: true }).await;
                        let _ = socket.send(Message::Close(None)).await;
                        return;
                    }
                }
            }
        }
    })
}

/// Asks the agent again in a thread whose answer failed (AGT-3).
async fn ask_again(State(pod): State<Arc<Pod>>, Path((journal, date)): Path<(String, String)>, Json(again): Json<api::AskAgain>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    j.answers.ask_again(&date, again.entry, &again.created);
    StatusCode::NO_CONTENT.into_response()
}

/// Stops the agent's answer under way in a thread (`Board::stop`).
async fn stop_answer(State(pod): State<Arc<Pod>>, Path((journal, date)): Path<(String, String)>, Json(stop): Json<api::AskAgain>) -> Response {
    let Some(j) = pod.journal(&journal) else {
        return no_journal();
    };
    j.answers.stop(&date, stop.entry, &stop.created);
    StatusCode::NO_CONTENT.into_response()
}

/// `ask_again` in a thread under a note, named in the body: its threads'
/// key is a path, not one part of an address.
async fn ask_again_in_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(again): Json<api::AskAgain>) -> Response {
    let (Some(j), Some(note)) = (pod.journal(&journal), &again.note) else {
        return no_journal();
    };
    j.answers.ask_again(&todayd_core::notes::threads_key(note), again.entry, &again.created);
    StatusCode::NO_CONTENT.into_response()
}

/// `stop_answer` in a thread under a note.
async fn stop_answer_in_note(State(pod): State<Arc<Pod>>, Path(journal): Path<String>, Json(stop): Json<api::AskAgain>) -> Response {
    let (Some(j), Some(note)) = (pod.journal(&journal), &stop.note) else {
        return no_journal();
    };
    j.answers.stop(&todayd_core::notes::threads_key(note), stop.entry, &stop.created);
    StatusCode::NO_CONTENT.into_response()
}

/// The pod's journals, so a device can pick one.
async fn list_journals(State(pod): State<Arc<Pod>>) -> Response {
    let journals: Vec<JournalInfo> = pod.journals().iter().map(|j| j.info()).collect();
    Json(journals).into_response()
}

/// Makes a journal on the pod: a new one, or one born on a device (its id
/// given), which the device then uploads.
async fn create_journal(State(pod): State<Arc<Pod>>, Json(new): Json<NewJournal>) -> Response {
    let made = {
        let pod = pod.clone();
        blocking(move || journals::add(&pod.parent, &pod.data, new.id.as_deref(), &new.name)).await
    };
    match made {
        Ok(entry) => match pod.journal(&entry.id) {
            Some(journal) => (StatusCode::CREATED, Json(journal.info())).into_response(),
            None => error(StatusCode::INTERNAL_SERVER_ERROR, "io", "The pod made the journal but could not open it"),
        },
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => error(StatusCode::CONFLICT, api::EXISTS, &e.to_string()),
        Err(e) if journals::is_name_taken(&e) => error(StatusCode::CONFLICT, api::NAME_TAKEN, &e.to_string()),
        Err(e) => io_error(e),
    }
}

/// A pairing code for another device, made from a paired one.
async fn new_pairing_code(State(pod): State<Arc<Pod>>) -> Response {
    match blocking(move || pairing::create(&pod.data)).await {
        Ok(code) => Json(PairingCode { code, minutes: pairing::VALID_FOR.as_secs() / 60 }).into_response(),
        Err(e) => io_error(e),
    }
}

/// Trades a pairing code for a token for the device. Wrong codes count
/// against every caller (pairing.rs, `Tries`); on a hosted pod, against
/// the callers who brought its session's ticket or against those who
/// didn't, each apart.
async fn pair(State(pod): State<Arc<Pod>>, Json(request): Json<Pair>) -> Response {
    let owner = match &pod.session {
        None => true,
        Some(session) => {
            let kept = session.lock().unwrap().clone();
            matches!((kept, &request.ticket), (Some(kept), Some(brought)) if crate::locked::same_ticket(&kept.ticket, brought))
        }
    };
    let tries = if owner { &pod.tries } else { &pod.strangers };
    if !tries.allowed() {
        return error(StatusCode::TOO_MANY_REQUESTS, "too_many", "Too many wrong codes: wait a minute and try again");
    }
    let redeemed = {
        let pod = pod.clone();
        blocking(move || pairing::redeem(&pod.data, &request.code, &request.device)).await
    };
    match redeemed {
        Ok(Some((token, device))) => Json(Paired { token, device }).into_response(),
        Ok(None) => {
            tries.wrong();
            error(StatusCode::FORBIDDEN, api::BAD_CODE, "That code is wrong or too old: make a new one")
        }
        Err(e) => io_error(e),
    }
}

pub(crate) async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

#[derive(serde::Deserialize)]
pub(crate) struct AttestationQuery {
    /// The caller's random value, in hex.
    nonce: Option<String>,
}

/// What this pod is, for a client to check before it trusts it: a Nitro
/// Sandbox's attestation document with the caller's random value in it, and
/// the hash of the certificate this pod's TLS is served with
/// (docs/areas/private-pod.md). It needs no token: the document says what
/// the server is, to anyone, and nothing of what it holds. A pod that isn't
/// a confidential sandbox has none to give.
async fn attestation(State(pod): State<Arc<Pod>>, Query(query): Query<AttestationQuery>) -> Response {
    attestation_of(&pod.doors, pod.certificate_hash, pod.attester.clone(), query).await
}

/// The same for a pod still locked (locked.rs), which has no `Pod` yet.
/// Each document is the hypervisor's work, so so many a minute, from
/// everyone together (limit.rs).
pub(crate) async fn attestation_of(doors: &crate::limit::Doors, certificate_hash: Option<[u8; 32]>, attester: Option<Attester>, query: AttestationQuery) -> Response {
    if let Err(wait) = doors.attestation.take() {
        return crate::limit::too_many(wait, "Too many asks for the attestation document just now: wait and try again");
    }
    let nonce = match query.nonce.as_deref().map(nsm::from_hex) {
        Some(Some(nonce)) if nonce.len() <= nsm::NONCE_MAX => Some(nonce),
        Some(_) => return error(StatusCode::BAD_REQUEST, "invalid", "The nonce is hex, at most 512 bytes"),
        None => None,
    };
    if attester.is_none() && !nsm::available() {
        return error(StatusCode::NOT_FOUND, "not_attested", "This pod doesn't run as a confidential sandbox");
    }
    let bound = nsm::Bound { nonce, public_key: certificate_hash.map(|hash| hash.to_vec()), user_data: None };
    match blocking(move || attester.map_or_else(|| nsm::attestation(&bound), |attester| attester(&bound))).await {
        Ok(document) => ([(header::CONTENT_TYPE, "application/cbor")], document).into_response(),
        Err(e) => {
            eprintln!("No attestation document: {e}");
            error(StatusCode::INTERNAL_SERVER_ERROR, "io", "The pod could not get its attestation document")
        }
    }
}

/// The device the token belongs to, so an app can check its token works.
async fn device(Extension(device): Extension<Device>) -> Json<serde_json::Value> {
    Json(json!({ "name": device.name }))
}

/// Lets a request through only with a known device's token, and hands the
/// device to the handler. The answer is the same for a missing, malformed
/// or unknown token, so it tells a caller nothing.
async fn authorize(State(pod): State<Arc<Pod>>, mut request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let Some(token) = token else {
        return unauthorized();
    };
    match devices::find(&pod.data, token.trim()) {
        Ok(Some(device)) => {
            if is_mine(request.method(), request.uri().path()) {
                pod.agent.activity().me();
            }
            request.extensions_mut().insert(device);
            next.run(request).await
        }
        Ok(None) if devices::was_removed(&pod.data, token.trim()).unwrap_or(false) => removed(),
        Ok(None) => unauthorized(),
        Err(e) => {
            eprintln!("Could not read the devices: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "kind": "io", "message": "The pod could not read its devices" })))
                .into_response()
        }
    }
}

/// A device dropped by a new password: told so, to scan the new code.
pub(crate) fn removed() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(json!({ "kind": todayd_core::sync::api::REMOVED, "message": "This device's access was removed when the pod's password was replaced on another device: enter the new password" })),
    )
        .into_response()
}

pub(crate) fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(json!({ "kind": "unauthorized", "message": "A valid device token is needed" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_is_over_its_room_only_as_it_grows_past_it() {
        use super::{size_words, text_over};
        assert!(!text_over(90, 10, 20, 100));
        assert!(text_over(90, 10, 21, 100));
        // New text, and text made smaller on a journal already past it.
        assert!(text_over(100, 0, 1, 100));
        assert!(!text_over(150, 40, 30, 100) && !text_over(150, 40, 40, 100));
        assert_eq!([size_words(5 << 30), size_words(535 << 20), size_words((49 << 30) / 10), size_words(900)], ["5 GB", "535 MB", "4.9 GB", "1 KB"]);
    }

    use super::*;
    use axum::body::{Body, to_bytes};
    use tempfile::TempDir;
    use tower::ServiceExt;

    struct Fixture {
        _journals: TempDir,
        data: TempDir,
        pod: Arc<Pod>,
        router: Router,
    }

    fn fixture() -> Fixture {
        let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let pod = Arc::new(Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap());
        Fixture { router: router(pod.clone()), pod, _journals: journals, data }
    }

    /// A pod with one journal; its id.
    fn with_journal(f: &Fixture) -> String {
        journals::add(&f.pod.parent, f.data.path(), None, "Journal").unwrap().id
    }

    #[test]
    fn a_storage_check_doesnt_wait_for_a_save_and_wakes_the_schedule() {
        let f = fixture();
        let id = with_journal(&f);
        let j = f.pod.journal(&id).unwrap();
        let folder = TempDir::new().unwrap();
        storage::connect(&j.dir, storage::Backend::Folder { path: folder.path().to_owned() }, 30, 120).unwrap();
        // A save under way holds the journal's storage.
        let saving = j.storage.lock().unwrap();
        assert!(j.storage_info().unwrap().syncing);
        let (done, checked) = std::sync::mpsc::channel();
        let k = j.clone();
        std::thread::spawn(move || done.send(k.check_storage().map(|()| k.storage_info().unwrap().checked).unwrap()).unwrap());
        assert_eq!(checked.recv_timeout(Duration::from_secs(5)), Ok(true), "the check answered while the save ran");
        drop(saving);
        assert!(!j.storage_info().unwrap().syncing);
    }

    async fn send(router: &Router, method: &str, path: &str, auth: Option<&str>, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let mut request = Request::builder().method(method).uri(path).header(header::CONTENT_TYPE, "application/json");
        if let Some(auth) = auth {
            request = request.header(header::AUTHORIZATION, auth);
        }
        let response = router.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null))
    }

    async fn get(router: &Router, path: &str, auth: Option<&str>) -> (StatusCode, serde_json::Value) {
        let mut request = Request::get(path);
        if let Some(auth) = auth {
            request = request.header(header::AUTHORIZATION, auth);
        }
        let response = router.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn health_needs_no_token() {
        let f = fixture();
        assert_eq!(get(&f.router, "/health", None).await, (StatusCode::OK, json!({ "status": "ok" })));
    }

    #[tokio::test]
    async fn a_pod_that_is_no_sandbox_has_no_attestation() {
        let f = fixture();
        assert_eq!(get(&f.router, "/attestation?nonce=zz", None).await.0, StatusCode::BAD_REQUEST);
        let (status, body) = get(&f.router, "/attestation?nonce=00ff", None).await;
        assert_eq!((status, body["kind"].as_str()), (StatusCode::NOT_FOUND, Some("not_attested")));
    }

    #[tokio::test]
    async fn the_api_refuses_a_missing_wrong_or_removed_token() {
        let f = fixture();
        let token = devices::add(f.data.path(), "desktop").unwrap();
        for auth in [None, Some("Bearer tdp_wrong"), Some(token.as_str()), Some("Basic abc")] {
            let (status, body) = get(&f.router, "/api/v1/device", auth).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{auth:?}");
            assert_eq!(body["kind"], "unauthorized");
        }
        devices::remove(f.data.path(), "desktop").unwrap();
        let (status, _) = get(&f.router, "/api/v1/device", Some(&format!("Bearer {token}"))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_device_token_lets_the_device_in() {
        let f = fixture();
        let token = devices::add(f.data.path(), "laptop").unwrap();
        let auth = format!("Bearer {token}");
        assert_eq!(get(&f.router, "/api/v1/device", Some(&auth)).await, (StatusCode::OK, json!({ "name": "laptop" })));
    }

    #[tokio::test]
    async fn an_upload_needs_a_precondition_and_a_path_that_syncs() {
        let f = fixture();
        let id = with_journal(&f);
        let auth = format!("Bearer {}", devices::add(f.data.path(), "desk").unwrap());
        let put = |path: &str, precondition: Option<(header::HeaderName, &str)>, text: &'static str| {
            let mut request = Request::put(path).header(header::AUTHORIZATION, &auth);
            if let Some((name, value)) = precondition {
                request = request.header(name, value);
            }
            f.router.clone().oneshot(request.body(Body::from(text)).unwrap())
        };
        let status = |r: Response| r.status();
        let files = format!("/api/v1/journals/{id}/files");
        let put = |path: &str, precondition: Option<(header::HeaderName, &str)>, text: &'static str| put(&format!("{files}/{path}"), precondition, text);
        assert_eq!(status(put("2026-10-24.md", None, "a").await.unwrap()), StatusCode::PRECONDITION_REQUIRED);
        let new = Some((header::IF_NONE_MATCH, "*"));
        assert_eq!(status(put("notes.md", new.clone(), "a").await.unwrap()), StatusCode::BAD_REQUEST);
        assert_eq!(status(put("attachments/%2E%2E/x.md", new.clone(), "a").await.unwrap()), StatusCode::BAD_REQUEST);
        assert_eq!(status(put("2026-10-24.md", new.clone(), "a").await.unwrap()), StatusCode::OK);
        let stale = Some((header::IF_MATCH, "\"7\""));
        let moved = put("2026-10-24.md", stale, "b").await.unwrap();
        assert_eq!(moved.status(), StatusCode::PRECONDITION_FAILED);
        let body: serde_json::Value = serde_json::from_slice(&to_bytes(moved.into_body(), 1 << 16).await.unwrap()).unwrap();
        assert_eq!(body["rev"], 2, "after the journal's .todayd.json");
    }

    #[tokio::test]
    async fn a_token_added_while_running_works_at_once() {
        let f = fixture();
        get(&f.router, "/health", None).await;
        let token = devices::add(f.data.path(), "added later").unwrap();
        let (status, _) = get(&f.router, "/api/v1/device", Some(&format!("Bearer {token}"))).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_journal_the_pod_doesnt_have_is_not_found() {
        let f = fixture();
        let auth = format!("Bearer {}", devices::add(f.data.path(), "desk").unwrap());
        for journal in ["main", "j_0123456789abcdef", "work"] {
            let (status, body) = get(&f.router, &format!("/api/v1/journals/{journal}/files"), Some(&auth)).await;
            assert_eq!((status, body["kind"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")), "{journal}");
        }
        let id = with_journal(&f);
        let (status, body) = get(&f.router, &format!("/api/v1/journals/{id}/files"), Some(&auth)).await;
        assert_eq!((status, body["rev"].as_u64()), (StatusCode::OK, Some(1)), "its .todayd.json");
    }

    #[tokio::test]
    async fn journals_are_listed_made_and_kept_apart() {
        let f = fixture();
        let auth = format!("Bearer {}", devices::add(f.data.path(), "desk").unwrap());
        assert_eq!(get(&f.router, "/api/v1/journals", Some(&auth)).await, (StatusCode::OK, json!([])));

        let (status, work) = send(&f.router, "POST", "/api/v1/journals", Some(&auth), json!({ "name": "Work" })).await;
        assert_eq!((status, work["name"].as_str()), (StatusCode::CREATED, Some("Work")));
        let born_here = json!({ "id": "j_0123456789abcdef", "name": "Personal" });
        assert_eq!(send(&f.router, "POST", "/api/v1/journals", Some(&auth), born_here.clone()).await.0, StatusCode::CREATED);
        let (status, body) = send(&f.router, "POST", "/api/v1/journals", Some(&auth), born_here).await;
        assert_eq!((status, body["kind"].as_str()), (StatusCode::CONFLICT, Some(api::EXISTS)));
        assert_eq!(send(&f.router, "POST", "/api/v1/journals", None, json!({ "name": "x" })).await.0, StatusCode::UNAUTHORIZED);

        let (_, list) = get(&f.router, "/api/v1/journals", Some(&auth)).await;
        let mut names: Vec<&str> = list.as_array().unwrap().iter().map(|j| j["name"].as_str().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["Personal", "Work"]);

        // A file in one is not in the other.
        let work_id = work["id"].as_str().unwrap();
        let day = |id: &str| format!("/api/v1/journals/{id}/files/2026-10-25.md");
        let request = Request::put(day(work_id)).header(header::AUTHORIZATION, &auth).header(header::IF_NONE_MATCH, "*");
        let response = f.router.clone().oneshot(request.body(Body::from("work\n")).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let request = Request::get(day("j_0123456789abcdef")).header(header::AUTHORIZATION, &auth);
        assert_eq!(f.router.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status(), StatusCode::NOT_FOUND);

        // One added from the command line while the pod runs shows at once.
        journals::add(&f.pod.parent, f.data.path(), None, "Later").unwrap();
        assert_eq!(get(&f.router, "/api/v1/journals", Some(&auth)).await.1.as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn settings_that_drop_or_change_the_journals_id_are_refused() {
        let f = fixture();
        let id = with_journal(&f);
        let auth = format!("Bearer {}", devices::add(f.data.path(), "desk").unwrap());
        let (_, listing) = get(&f.router, &format!("/api/v1/journals/{id}/files"), Some(&auth)).await;
        let rev = listing["files"][0]["rev"].as_u64().unwrap();
        let put = |text: String| {
            let request = Request::put(format!("/api/v1/journals/{id}/files/.todayd.json"))
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_MATCH, format!("\"{rev}\""));
            f.router.clone().oneshot(request.body(Body::from(text)).unwrap())
        };
        for text in ["{\"day_start\": 4}".to_owned(), "{\"id\": \"j_0123456789abcdef\"}".to_owned(), "not json".to_owned()] {
            assert_eq!(put(text.clone()).await.unwrap().status(), StatusCode::CONFLICT, "{text}");
        }
        let kept = format!("{{\"id\": \"{id}\", \"name\": \"Renamed\", \"day_start\": 4}}");
        assert_eq!(put(kept).await.unwrap().status(), StatusCode::OK);
        let (_, list) = get(&f.router, "/api/v1/journals", Some(&auth)).await;
        assert_eq!(list[0]["name"], "Renamed");
    }

    #[tokio::test]
    async fn a_pod_from_before_is_still_reached_as_main() {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        std::fs::write(parent.path().join("2026-10-24.md"), "a day\n").unwrap();
        let pod = Arc::new(Pod::new(parent.path().to_owned(), data.path().to_owned()).unwrap());
        let router = router(pod.clone());
        let auth = format!("Bearer {}", devices::add(data.path(), "desk").unwrap());
        let (_, list) = get(&router, "/api/v1/journals", Some(&auth)).await;
        let id = list[0]["id"].as_str().unwrap().to_owned();
        assert_eq!(list[0]["name"], journals::FIRST_NAME);
        for journal in ["main", id.as_str()] {
            let (status, listing) = get(&router, &format!("/api/v1/journals/{journal}/files"), Some(&auth)).await;
            assert_eq!(status, StatusCode::OK);
            let paths: Vec<&str> = listing["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
            assert_eq!(paths, [".todayd.json", "2026-10-24.md"]);
        }
    }

    #[tokio::test]
    async fn a_device_pairs_with_a_code_from_another() {
        let f = fixture();
        let auth = format!("Bearer {}", devices::add(f.data.path(), "desk").unwrap());
        assert_eq!(send(&f.router, "POST", "/api/v1/pairing-codes", None, json!({})).await.0, StatusCode::UNAUTHORIZED);
        let (status, made) = send(&f.router, "POST", "/api/v1/pairing-codes", Some(&auth), json!({})).await;
        assert_eq!((status, made["minutes"].as_u64()), (StatusCode::OK, Some(10)));
        let code = made["code"].as_str().unwrap();

        let (status, paired) = send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": code, "device": "desk" })).await;
        assert_eq!((status, paired["device"].as_str()), (StatusCode::OK, Some("desk 2")));
        let token = format!("Bearer {}", paired["token"].as_str().unwrap());
        assert_eq!(get(&f.router, "/api/v1/device", Some(&token)).await.1["name"], "desk 2");

        let (status, body) = send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": code, "device": "x" })).await;
        assert_eq!((status, body["kind"].as_str()), (StatusCode::FORBIDDEN, Some(api::BAD_CODE)));
        for _ in 0..4 {
            send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": "AAAA-AAAA", "device": "x" })).await;
        }
        let (_, made) = send(&f.router, "POST", "/api/v1/pairing-codes", Some(&auth), json!({})).await;
        let (status, _) = send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": made["code"], "device": "x" })).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "even a good code waits after five wrong ones");
    }

    /// Pairing takes no token, so it reads little: a body past a code and
    /// a name is refused before it is read.
    #[tokio::test]
    async fn pairing_reads_no_more_than_a_code_and_a_name() {
        let f = fixture();
        let long = "x".repeat(MAX_PAIR);
        let (status, _) = send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": "AAAA-AAAA", "device": long })).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        let (status, body) = send(&f.router, "POST", "/api/v1/pair", None, json!({ "code": "AAAA-AAAA", "device": "desk" })).await;
        assert_eq!((status, body["kind"].as_str()), (StatusCode::FORBIDDEN, Some(api::BAD_CODE)), "the refused one wasn't counted as a wrong code");
    }

    /// A private pod takes files of 24 MB at most, refused by their stated
    /// length before they are read, with words saying both sizes; a pod on a
    /// disk takes them up to 64 MB (docs/epics/private-pod-memory.md, PM-4).
    #[tokio::test]
    async fn a_file_over_a_private_pods_limit_is_refused_before_it_is_read() {
        use crate::durable::{Durable, Mode, objects::{Memory, Objects}, seal::Keys};
        let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let objects: Arc<dyn Objects> = Arc::new(Memory::new());
        let durable = Arc::new(Durable::new(objects, "pod", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap());
        durable.start().unwrap();
        let kept = Arc::new(Pod::kept(journals.path().to_owned(), data.path().to_owned(), durable).unwrap());
        let plain = fixture();
        for (pod, data, router) in [(&kept, data.path(), router(kept.clone())), (&plain.pod, plain.data.path(), plain.router.clone())] {
            let id = journals::add(&pod.parent, data, None, "Journal").unwrap().id;
            let auth = format!("Bearer {}", devices::add(data, "desktop").unwrap());
            let send = |path: &str, bytes: Vec<u8>| {
                let request = Request::put(format!("/api/v1/journals/{id}/files/{path}")).header(header::AUTHORIZATION, &auth).header(header::IF_NONE_MATCH, "*");
                // As a device's client sends it: with its length.
                let request = request.header(header::CONTENT_LENGTH, bytes.len());
                router.clone().oneshot(request.body(Body::from(bytes)).unwrap())
            };
            let under = send("attachments/2026-11-21/under.png", vec![1; (24 << 20) - 1]).await.unwrap();
            assert_eq!(under.status(), StatusCode::OK);
            let over = send("attachments/2026-11-21/over.png", vec![2; (24 << 20) + 1]).await.unwrap();
            if pod.durable.is_none() {
                assert_eq!(over.status(), StatusCode::OK);
                continue;
            }
            assert_eq!(over.status(), StatusCode::PAYLOAD_TOO_LARGE);
            let body: serde_json::Value = serde_json::from_slice(&to_bytes(over.into_body(), usize::MAX).await.unwrap()).unwrap();
            assert_eq!(body["kind"], api::TOO_LARGE);
            assert_eq!(body["message"], "This file is 25 MB; this pod takes files of 24 MB at most");
            // An upload for the agent is held to the same.
            let request = Request::post(format!("/api/v1/journals/{id}/uploads?name=big.csv")).header(header::AUTHORIZATION, &auth).header(header::CONTENT_LENGTH, 30 << 20);
            let upload = router.clone().oneshot(request.body(Body::from(vec![b'a'; 30 << 20])).unwrap()).await.unwrap();
            assert_eq!(upload.status(), StatusCode::PAYLOAD_TOO_LARGE);
        }
    }

    /// A pod whose model isn't running answers a query at once, with the
    /// kind a device tells from "no model" (PM-5).
    #[tokio::test]
    async fn a_query_with_the_model_not_running_is_answered_at_once_as_unavailable() {
        let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        // A port nobody listens on.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let profile = todayd_core::search::meaning::profile(todayd_core::search::meaning::DEFAULT_MODEL).unwrap();
        let pod = Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap().with_embedder(Arc::new(crate::meaning::Server::new(&format!("http://{closed}"), profile)));
        let pod = Arc::new(pod);
        let id = journals::add(&pod.parent, data.path(), None, "Journal").unwrap().id;
        let auth = format!("Bearer {}", devices::add(data.path(), "desktop").unwrap());
        let began = std::time::Instant::now();
        let (status, body) = send(&router(pod), "POST", &format!("/api/v1/journals/{id}/vectors/query"), Some(&auth), json!({ "text": "the river" })).await;
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["kind"], api::MODEL);
        assert_eq!(body["message"], "Search by meaning is unavailable now: the model isn't running");
    }
}
