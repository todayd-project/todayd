//! Keeping a journal in a storage the user picks (docs/epics/done/storage.md,
//! docs/areas/storage.md): the pod writes the journal's plain files there
//! and takes in changes made there, merging a day changed on both sides.
//!
//! The pod is a client of the storage, as a device is of the pod: the same
//! plan (core `sync::plan`) with the pod's journal as "here" and the storage
//! as "there" (engine.rs). Each backend is a module implementing `Storage`;
//! the engine sees only the trait.
//!
//! Per journal, in `journals/<id>/storage/` of the pod's data: `storage.json`,
//! the connection (written by `todayd-pod storage connect`), `state.json`,
//! each file as last synced and the last sync's summary (written by the
//! engine), and `bases/`, the pod's copy of each text file as last synced
//! with the storage, to merge from.
//!
//! A pod with no disk of its own (its journals kept in an object store)
//! only exports (docs/epics/private-pod-store.md, PP-B2): nothing goes to
//! the repo by itself and nothing comes from it; when asked, `export`
//! brings the repo to the journal in one commit. The engine, the state and
//! the bases aren't used there; `export.json` says how the last one went.

pub mod engine;
pub mod folder;
pub mod git;
pub mod restore;

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use todayd_core::{
    journal,
    sync::api::{Listing, Pending, StorageInfo},
};

/// A file's version in the storage, opaque to the engine: a content hash
/// for a folder, a blob id for git, an ETag for S3.
pub type Version = String;

/// A storage a journal is kept in. Calls block (files, and later git's
/// commands); the pod runs them off its async threads.
pub trait Storage: Send + Sync {
    /// The storage as it is now. An error if it can't be reached.
    fn snapshot(&self) -> io::Result<Snapshot>;
    /// A file's bytes at a version from the snapshot.
    fn read(&self, path: &str, version: &Version) -> io::Result<Vec<u8>>;
    /// Writes a whole sync at once: git makes it one commit. Each change
    /// names the version it expects to replace; a change whose file has
    /// moved on is refused, and the engine plans it again.
    fn write(&self, batch: Batch) -> io::Result<Written>;
}

#[derive(Debug, Default)]
pub struct Snapshot {
    /// Each file the storage has under the journal's paths.
    pub files: BTreeMap<String, Stored>,
    /// Files found but not readable, with why: not synced, and never taken
    /// for deleted.
    pub unreadable: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Stored {
    pub version: Version,
    /// The content's sha256, when the storage gives it; else the engine
    /// reads the file to hash it, unless the version is one it has synced.
    pub sha256: Option<String>,
}

#[derive(Debug, Default)]
pub struct Batch {
    pub changes: Vec<Change>,
    /// The device that changed each file last (`None`: changed on the
    /// pod's volume), for storage that keeps history (`message`).
    pub writers: BTreeMap<String, Option<String>>,
}

#[derive(Debug)]
pub enum Change {
    /// Write `bytes` as `path`, replacing version `expect` (`None`: no file).
    Put { path: String, bytes: Vec<u8>, expect: Option<Version> },
    /// Delete `path`, if it is still version `expect`.
    Delete { path: String, expect: Version },
}

impl Change {
    pub fn path(&self) -> &str {
        match self {
            Change::Put { path, .. } | Change::Delete { path, .. } => path,
        }
    }
}

#[derive(Debug, Default)]
pub struct Written {
    /// Each path written, with its new version (`None`: deleted).
    pub done: BTreeMap<String, Option<Version>>,
    /// Paths refused because the storage moved on from what was expected.
    pub refused: Vec<String>,
    /// Paths not written, with why (images an LFS server refused): held,
    /// and tried again at the next sync.
    pub failed: Vec<(String, String)>,
}

/// For storage that keeps history: the files a write changes, each with
/// the device that changed it last ("2026-10-28.md (desk)"; nothing for a
/// change made on the pod's volume). Many files: a count and the devices
/// on the first line, the files below.
pub fn message(writers: &[(String, Option<String>)]) -> String {
    let line = |(path, by): &(String, Option<String>)| match by {
        Some(by) => format!("{path} ({by})"),
        None => path.clone(),
    };
    match writers {
        [one] => line(one),
        many => {
            let mut devices: Vec<&str> = many.iter().filter_map(|(_, by)| by.as_deref()).collect();
            devices.sort_unstable();
            devices.dedup();
            let from = if devices.is_empty() { String::new() } else { format!(" from {}", devices.join(", ")) };
            let lines: Vec<String> = many.iter().map(line).collect();
            format!("{} files{from}\n\n{}", many.len(), lines.join("\n"))
        }
    }
}

/// A journal's connection to its storage, `storage.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// Made at connect: a state written for an earlier connection is not
    /// this one's.
    pub connection: String,
    pub backend: Backend,
    /// Out to the storage once the journal has been quiet this long after
    /// a change, in minutes.
    #[serde(default = "default_quiet")]
    pub quiet: u64,
    /// And at most this long after the first change not yet out, while it
    /// keeps changing, in minutes.
    #[serde(default = "default_max_wait")]
    pub max_wait: u64,
    /// Raised by `todayd-pod storage check` after a good check: a running
    /// pod syncs at once instead of waiting out a failed sync's backoff.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retry: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

pub const QUIET: u64 = 30;
pub const MAX_WAIT: u64 = 120;

fn default_quiet() -> u64 {
    QUIET
}

fn default_max_wait() -> u64 {
    MAX_WAIT
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Backend {
    /// A folder on the pod's machine (a mounted volume in Docker).
    Folder { path: PathBuf },
    /// A git repo, reached over SSH with the journal's deploy key (a
    /// private repo on GitHub: `git@github.com:me/journal.git`).
    Git {
        url: String,
        #[serde(default = "default_branch")]
        branch: String,
    },
}

fn default_branch() -> String {
    "main".into()
}

impl Backend {
    /// The storage, for the journal whose storage folder is `dir`.
    pub fn open(&self, dir: &Path) -> Box<dyn Storage> {
        match self {
            Backend::Folder { path } => Box::new(folder::Folder::new(path)),
            Backend::Git { url, branch } => Box::new(git::Git::new(dir, url, branch)),
        }
    }

    /// Where the journal is kept, in a few words.
    pub fn describe(&self) -> String {
        match self {
            Backend::Folder { path } => format!("the folder {}", path.display()),
            Backend::Git { url, branch } => {
                let repo = git::github_https(url).map_or_else(|| url.clone(), |https| https.trim_start_matches("https://").trim_end_matches(".git").to_owned());
                if branch == "main" { repo } else { format!("{repo}, branch {branch}") }
            }
        }
    }
}

/// The engine's record for one connection, `state.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    /// The connection it belongs to (`Config::connection`).
    pub connection: String,
    /// Each file as last synced: the storage's version and the content's
    /// hash, the same on both sides then.
    pub files: BTreeMap<String, Synced>,
    pub last: Option<Summary>,
    /// When a sync last reached the storage, local `YYYY-MM-DD HH:MM`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<String>,
    /// When syncs started failing, if the last one failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_since: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Synced {
    pub version: Version,
    pub sha256: String,
}

/// What a sync did.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Summary {
    /// Local time, `YYYY-MM-DD HH:MM`.
    pub time: String,
    /// Written to the storage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sent: Vec<String>,
    /// Taken into the pod's journal from the storage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub received: Vec<String>,
    /// Changed on both sides and merged; lines both changed wait in
    /// `.todayd/conflicts/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<String>,
    /// Changed on both sides and not mergeable: the storage's copy was
    /// taken, and the pod's history keeps the one it replaced.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overwritten: Vec<String>,
    /// Deleted in the pod's journal because they were deleted in the
    /// storage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Deleted in the storage because they were deleted on the pod.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_there: Vec<String>,
    /// Not synced this time, with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<Held>,
    /// Why the sync stopped, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Summary {
    /// Whether it changed anything on either side.
    pub fn did_something(&self) -> bool {
        [&self.sent, &self.received, &self.merged, &self.overwritten, &self.removed, &self.removed_there].iter().any(|l| !l.is_empty())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Held {
    pub path: String,
    pub reason: String,
}

/// What a sync did, in a line for the pod's log.
pub fn describe(summary: &Summary) -> String {
    let parts = [
        ("sent", &summary.sent),
        ("received", &summary.received),
        ("merged", &summary.merged),
        ("took the storage's copy of", &summary.overwritten),
        ("deleted", &summary.removed),
        ("deleted in the storage", &summary.removed_there),
    ];
    let mut text: Vec<String> = parts.iter().filter(|(_, l)| !l.is_empty()).map(|(what, l)| format!("{what} {}", l.join(", "))).collect();
    if !summary.held.is_empty() {
        text.push(format!("held {}", summary.held.iter().map(|h| h.path.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if text.is_empty() { "nothing to do".into() } else { text.join("; ") }
}

/// How a journal's last export went, `export.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Export {
    /// The connection it was made over (`Config::connection`).
    pub connection: String,
    /// When the repo was last brought to the journal, local
    /// `YYYY-MM-DD HH:MM`; `None`: never yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    /// Attachments the last export couldn't send, each as "path: reason".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
    /// Why the last export failed, if it did, and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_at: Option<String>,
    /// What the repo had of the journal after the last export that went
    /// in: each file's path and its content's hash, as the pod has it. What
    /// differs from it waits for the next (`pending`). Missing before one
    /// on this connection, and kept from the last one when one fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<BTreeMap<String, String>>,
}

const EXPORT: &str = "export.json";

/// What `listing`, the journal as the pod has it, has that the last export
/// of the journal whose storage folder is `dir` didn't send: new, changed
/// and deleted files, by kind. `None` before an export of this connection
/// went in, since the pod can't know what the repo has without asking it.
pub fn pending(dir: &Path, listing: &Listing) -> io::Result<Option<Pending>> {
    let Some(config) = config(dir)? else { return Ok(None) };
    let Some(sent) = read_json::<Export>(&dir.join(EXPORT)).ok().flatten().filter(|e| e.connection == config.connection).and_then(|e| e.sent) else {
        return Ok(None);
    };
    let now: BTreeMap<&str, &str> = listing.files.iter().filter(|f| !f.deleted && exported(&f.path)).map(|f| (f.path.as_str(), f.sha256.as_str())).collect();
    let changed = now.iter().filter(|(path, hash)| sent.get(**path).map(String::as_str) != Some(**hash)).map(|(path, _)| *path);
    let gone = sent.keys().map(String::as_str).filter(|path| !now.contains_key(path));
    Ok(Some(count_kinds(changed.chain(gone))))
}

/// Whether a file of the journal goes in its export, by its path. The
/// prompts log doesn't (CRED-8): it is for a computer of mine, and heavy in
/// git. `pending` counts by the same rule, or it would wait forever.
pub fn exported(path: &str) -> bool {
    !path.starts_with(todayd_core::sync::paths::PROMPTS)
}

/// Files by kind (`Pending`): a note's files (its document, its threads) count once.
fn count_kinds<'a>(paths: impl Iterator<Item = &'a str>) -> Pending {
    let mut pending = Pending::default();
    let mut notes = std::collections::BTreeSet::new();
    for path in paths {
        if let Some(rest) = path.strip_prefix("notes/") {
            let name = rest.split('/').next().unwrap_or(rest);
            notes.insert(name.strip_suffix(".md").unwrap_or(name).to_owned());
        } else if path.starts_with("attachments/") {
            pending.images += 1;
        } else if !path.contains('/') && path.ends_with(".md") {
            pending.days += 1;
        } else {
            pending.other += 1;
        }
    }
    pending.notes = notes.len() as u64;
    pending
}

/// Whether a file of a journal's storage folder is kept in the pod's
/// lasting copy, by its name: the connection, the deploy key, the hosts
/// learned and how the last export went. The clone, the engine's state and
/// its bases are not.
pub fn lasting(name: &str) -> bool {
    matches!(name, CONFIG | EXPORT | "deploy_key" | "deploy_key.pub" | "known_hosts")
}

/// Brings the repo of the journal whose storage folder is `dir` to
/// `files`, the journal as the pod has it (`git::Git::export`), and keeps
/// how it went, and what the repo has after (`Export::sent`). `progress`
/// hears how far it is. `Ok(None)` if the journal has no storage.
pub fn export(dir: &Path, files: &BTreeMap<String, git::Have>, read: &dyn Fn(&str) -> io::Result<Vec<u8>>, progress: &dyn Fn(&str, usize, usize)) -> io::Result<Option<git::Exported>> {
    let Some(config) = config(dir)? else {
        return Ok(None);
    };
    let Backend::Git { url, branch } = &config.backend else {
        return Err(io::Error::other("Only a git repo can be exported to"));
    };
    let now = || chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let before = read_json::<Export>(&dir.join(EXPORT)).ok().flatten().filter(|e| e.connection == config.connection).unwrap_or_default();
    let exported = git::Git::new(dir, url, branch).export(files, read, progress).map_err(|e| io::Error::other(git::export_reason(e.to_string())));
    let record = match &exported {
        Ok(done) => {
            // An image LFS refused isn't in the repo: as it was there before, if it was.
            let mut sent: BTreeMap<String, String> = files.iter().map(|(path, have)| (path.clone(), have.sha256.clone())).collect();
            for (path, _) in &done.failed {
                match before.sent.as_ref().and_then(|s| s.get(path)) {
                    Some(hash) => sent.insert(path.clone(), hash.clone()),
                    None => sent.remove(path),
                };
            }
            Export { connection: config.connection.clone(), done: Some(now()), failed: done.failed.iter().map(|(path, why)| format!("{path}: {why}")).collect(), error: None, failed_at: None, sent: Some(sent) }
        }
        Err(e) => Export { connection: config.connection.clone(), error: Some(e.to_string()), failed_at: Some(now()), ..before },
    };
    // Unless the connection was replaced or removed meanwhile.
    if self::config(dir)?.is_some_and(|c| c.connection == config.connection) {
        write_json(&dir.join(EXPORT), &record)?;
    }
    exported.map(Some)
}

/// Where the journal whose data folder is `journal_data` is kept, for
/// devices (`GET …/storage`). `export_only`: the pod only exports to it.
pub fn info(journal_data: &Path, export_only: bool) -> io::Result<StorageInfo> {
    let dir = dir(journal_data);
    let Some(config) = config(&dir)? else {
        return Ok(StorageInfo { export_only, ..StorageInfo::default() });
    };
    if export_only {
        let (public_key, key_page) = match &config.backend {
            Backend::Git { url, .. } => (fs::read_to_string(dir.join("deploy_key.pub")).ok().map(|k| k.trim().to_owned()), git::key_page(url)),
            Backend::Folder { .. } => (None, None),
        };
        let last = read_json::<Export>(&dir.join(EXPORT)).ok().flatten().filter(|e| e.connection == config.connection).unwrap_or_default();
        return Ok(StorageInfo {
            connected: true,
            export_only,
            place: config.backend.describe(),
            public_key,
            key_page,
            reached: last.done,
            checked: config.retry > 0,
            syncing: false,
            error: last.error,
            failing_since: last.failed_at,
            held: last.failed,
            ..StorageInfo::default()
        });
    }
    let state = state(&dir, &config);
    let (public_key, key_page) = match &config.backend {
        Backend::Git { url, .. } => (fs::read_to_string(dir.join("deploy_key.pub")).ok().map(|k| k.trim().to_owned()), git::key_page(url)),
        Backend::Folder { .. } => (None, None),
    };
    let last = state.last.as_ref();
    Ok(StorageInfo {
        connected: true,
        export_only,
        place: config.backend.describe(),
        public_key,
        key_page,
        reached: state.reached.clone(),
        checked: config.retry > 0,
        // The pod knows; this module doesn't (server.rs fills it in).
        syncing: false,
        error: state.failing_since.as_ref().and(last.and_then(|l| l.error.clone())),
        failing_since: state.failing_since.clone(),
        held: last.map(|l| l.held.iter().map(|h| format!("{}: {}", h.path, h.reason)).collect()).unwrap_or_default(),
        ..StorageInfo::default()
    })
}

/// Whether the pod's journal, as `listing` has it, has changes the storage
/// doesn't, by `state`: a file whose content isn't the one last synced, or
/// a file synced and since deleted.
pub fn behind(listing: &Listing, state: &State) -> bool {
    let mut current = 0;
    for file in listing.files.iter().filter(|f| !f.deleted) {
        current += 1;
        if state.files.get(&file.path).is_none_or(|s| s.sha256 != file.sha256) {
            return true;
        }
    }
    current != state.files.len()
}

const CONFIG: &str = "storage.json";
const STATE: &str = "state.json";
const BASES: &str = "bases";

/// A journal's storage folder in the pod's data, from its data folder
/// (`journals::data_dir`).
pub fn dir(journal_data: &Path) -> PathBuf {
    journal_data.join("storage")
}

pub fn bases(dir: &Path) -> PathBuf {
    dir.join(BASES)
}

/// The journal's connection; `None` if it has none.
pub fn config(dir: &Path) -> io::Result<Option<Config>> {
    read_json(&dir.join(CONFIG))
}

/// The engine's state for `config`: a fresh one if it has none, or one for
/// an earlier connection.
pub fn state(dir: &Path, config: &Config) -> State {
    match read_json::<State>(&dir.join(STATE)) {
        Ok(Some(state)) if state.connection == config.connection => state,
        _ => State { connection: config.connection.clone(), ..State::default() },
    }
}

/// Saves `state`, unless its connection has been replaced or removed
/// meanwhile (from the command line, while a sync ran).
pub fn save_state(dir: &Path, state: &State) -> io::Result<()> {
    if config(dir)?.is_none_or(|c| c.connection != state.connection) {
        return Ok(());
    }
    write_json(&dir.join(STATE), state)
}

/// Connects the journal whose data folder is `journal_data` to `backend`,
/// replacing any connection it had (its state is then started afresh).
pub fn connect(journal_data: &Path, backend: Backend, quiet: u64, max_wait: u64) -> io::Result<Config> {
    disconnect(journal_data)?;
    write_config(&dir(journal_data), backend, quiet, max_wait, 0)
}

/// Writes a new connection to `backend` in the storage folder `dir`.
fn write_config(dir: &Path, backend: Backend, quiet: u64, max_wait: u64, retry: u64) -> io::Result<Config> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let connection = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let config = Config { connection, backend, quiet, max_wait, retry };
    write_json(&dir.join(CONFIG), &config)?;
    Ok(config)
}

/// Checks the pod can read and write the storage of the journal `id`, whose
/// storage folder is `dir`, and that it doesn't hold another journal. For
/// git: the deploy key works, with write access, and the repo is private.
pub fn check(dir: &Path, config: &Config, id: &str) -> io::Result<()> {
    reach(dir, &config.backend)?;
    match restore::journal_in(config.backend.open(dir).as_ref())? {
        Some((other, name)) if other != id => Err(io::Error::other(engine::another_journal(&other, name.as_deref(), id, true))),
        _ => Ok(()),
    }
}

/// Checks the pod can read and write `backend`, whose storage folder is
/// `dir`.
fn reach(dir: &Path, backend: &Backend) -> io::Result<()> {
    match backend {
        Backend::Folder { path } if !path.is_dir() => Err(io::Error::new(io::ErrorKind::NotFound, format!("The folder {} isn't there", path.display()))),
        Backend::Folder { .. } => Ok(()),
        Backend::Git { url, branch } => git::Git::new(dir, url, branch).check(),
    }
}

/// Asks a running pod to sync the journal with its storage at once.
pub fn retry(journal_data: &Path) -> io::Result<()> {
    let dir = dir(journal_data);
    let Some(mut config) = config(&dir)? else {
        return Ok(());
    };
    config.retry += 1;
    write_json(&dir.join(CONFIG), &config)
}

/// Forgets the journal's connection and everything kept for it: its state,
/// its bases, a git backend's clone and deploy key. The files in the
/// storage stay. `false` if it had none.
pub fn disconnect(journal_data: &Path) -> io::Result<bool> {
    let dir = dir(journal_data);
    let had = dir.join(CONFIG).exists();
    // The connection first: a pod syncing meanwhile then saves nothing.
    match fs::remove_file(dir.join(CONFIG)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    Ok(had)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    fs::create_dir_all(path.parent().expect("has a parent"))?;
    journal::atomic_write(path, &text)
}
