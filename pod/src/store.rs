//! The pod's copy of a journal, with versions (docs/epics/done/pod-sync.md,
//! SYNC-3, SYNC-4 and SYNC-7). The journal folder stays plain files; apart
//! from it, in the journal's folder of the pod's data (`journals/<name>/`),
//! `index.json` holds one revision counter for the journal and each file's
//! rev and hash, `history/<sha256>` keeps the content of versions, once per
//! content, `versions.jsonl` lists each version (path, rev, hash, when), and
//! `seen` the hash of every version ever, never thinned: a restore from a
//! snapshot takes it back too, so a device can tell (`unseen`, CLOUD-4).
//!
//! The history is thinned now and then (`thin`, SYNC-7): each file's
//! current version stays, and older ones by the recovery steps (`keeps`).
//! A deleted file's versions go `DELETED_FOR` after it was deleted
//! (`deleted.json` has since when), so that deleting frees its room.
//! The pod holds nothing back for merging: a device keeps its own copy of
//! each text file as last synced, and sends it when the pod's is gone
//! (`Put::BaseMissing`, `keep_base`). A deleted file stays in the index.
//!
//! The journal is scanned again before every answer, and when it changes
//! on disk (server.rs watches it), so a file changed or deleted on the
//! volume by hand gets a new rev too. Size and mtime are compared first, so
//! unchanged files aren't hashed again. A deleted file stays in the index
//! as deleted, so devices delete their copies. One request at a time
//! touches the files (`lock`); a pod has few devices. The pod's runner
//! takes the same lock to write a day (`write_lock`, SYNC-6).
//!
//! A pod with no disk of its own keeps all of this in an object store too
//! (`Store::kept`, durable/journal.rs). Its folder then holds every text
//! file and only some attachments, up to `ATTACHMENTS_ROOM`: the rest are
//! in the index, and read from the object store when asked for.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use crate::durable::{self, Kept};
use todayd_core::{
    journal, merge,
    sync::{
        api::{FileInfo, Listing},
        paths, sha256_hex,
    },
};

pub const INDEX: &str = "index.json";
pub const HISTORY: &str = "history";
/// Every version kept, one JSON line each (`Version`).
pub const VERSIONS: &str = "versions.jsonl";
const SEEN: &str = "seen";

/// The recovery steps (SYNC-7, agreed 2026-10-25): every version for a
/// week, then the last of each hour up to 30 days, then the last of each
/// day (UTC).
const ALL_FOR: u64 = 7 * DAY;
const HOURLY_FOR: u64 = 30 * DAY;
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// How long a deleted file's versions stay in the history, from the
/// thinning that first saw it deleted (the developer, 2026-12-21: what I
/// delete has to stop taking room, and until then it can be got back).
pub const DELETED_FOR: u64 = 30 * DAY;
/// Since when each deleted file has been seen deleted: journal path to
/// Unix seconds. The index has no time for a deletion.
pub const DELETED: &str = "deleted.json";
/// The journals' folders in the pod's data.
pub const JOURNALS: &str = "journals";
/// The attachments a journal's folder holds at most, in bytes, when the
/// journal has a lasting copy (`Store::kept`): the folder is memory there,
/// and the copy has them all. The rest are read from the copy when asked
/// for (`trim`).
pub const ATTACHMENTS_ROOM: u64 = 32 << 20;

#[derive(Default, Serialize, Deserialize)]
struct Index {
    rev: u64,
    files: BTreeMap<String, Entry>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    rev: u64,
    /// Of the content; of the last content, for a deleted file.
    sha256: String,
    size: u64,
    mtime: u64,
    /// Deleted at `rev`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    /// The device that wrote this version (a merge: the one whose copy was
    /// merged in); `None` for a change found on the volume. For the
    /// storage's commit messages (STOR-2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
}

/// A version of a file, as `VERSIONS` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    path: String,
    rev: u64,
    sha256: String,
    /// When it was made, Unix seconds.
    at: u64,
    /// The device that wrote it (the agent: `agent`), as `Entry::by`;
    /// `None` for a change found on the volume, and for versions from
    /// before 2026-11-13. For a note's history, which tells my versions
    /// from the agent's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
}

/// A past version of a file, as `Store::past` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    pub rev: u64,
    /// When it was made, Unix seconds.
    pub at: u64,
    pub by: Option<String>,
    pub bytes: Vec<u8>,
}

/// Where a walk of the past went (`Store::walk_past`), to be said in the
/// log (docs/epics/private-pod-memory.md, PM-12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Walked {
    pub versions: usize,
    /// Reading the list of versions.
    pub list_ms: u64,
    /// Reading each version's bytes.
    pub read_ms: u64,
    /// The caller's work on each.
    pub each_ms: u64,
}

/// What a thinning removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Thinned {
    pub versions: usize,
    /// Content files gone from the history.
    pub contents: usize,
}

/// The pod's clock, Unix seconds; tests set their own (`Store::set_clock`).
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

fn system_clock() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What an upload expects the pod's copy to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// No file yet, or a deleted one (`If-None-Match: *`).
    New,
    /// This version (`If-Match`).
    Rev(u64),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    Stored(u64),
    /// The pod's copy isn't what the upload expected: its rev, if it has one.
    Moved(Option<u64>),
    /// Merged with the pod's copy, at this rev.
    Merged(u64),
    /// The copy has moved on (its rev) and the base to merge from is gone
    /// from the history: the device sends its own (`keep_base`) and tries
    /// again.
    BaseMissing(u64),
}

pub struct Store {
    journal: PathBuf,
    /// The journal's folder in the pod's data.
    data: PathBuf,
    lock: Arc<Mutex<()>>,
    /// The journal's rev, for the devices' live updates.
    changes: tokio::sync::watch::Sender<u64>,
    /// The empty-folder warning was printed (`scan`).
    warned: AtomicBool,
    clock: Mutex<Clock>,
    /// The journal's lasting copy in an object store, for a pod with no
    /// disk of its own (durable/journal.rs): every change is there before
    /// it is answered, and contents are read from there.
    kept: Option<Arc<Kept>>,
    /// The bytes of attachments the folder may hold, with a lasting copy.
    room: AtomicU64,
    /// With a lasting copy: a count that goes up with each use of an
    /// attachment, and each attachment's count when it was last written or
    /// read. The least lately used leave the folder first.
    used: Mutex<(u64, BTreeMap<String, u64>)>,
    /// A save of the index failed, so the folder may be ahead of the index
    /// on record: until one succeeds, `scan` hashes every file, and takes
    /// none as unchanged by its size and time (`save`).
    behind: AtomicBool,
}

impl Store {
    /// The store of the journal folder `journal`, its index and history in
    /// `data` (the journal's own folder of the pod's data).
    pub fn new(journal: &Path, data: &Path) -> Self {
        Self::open(journal, data, None)
    }

    /// The same store, kept in an object store too. The folders are to be
    /// made ready first (`prepare`).
    pub fn kept(journal: &Path, data: &Path, kept: Arc<Kept>) -> Self {
        Self::open(journal, data, Some(kept))
    }

    fn open(journal: &Path, data: &Path, kept: Option<Arc<Kept>>) -> Self {
        let mut store = Self {
            journal: journal.to_owned(),
            data: data.to_owned(),
            lock: Arc::default(),
            changes: tokio::sync::watch::Sender::new(0),
            warned: AtomicBool::new(false),
            clock: Mutex::new(Arc::new(system_clock)),
            kept,
            room: AtomicU64::new(ATTACHMENTS_ROOM),
            used: Mutex::default(),
            behind: AtomicBool::new(false),
        };
        let index = store.load().unwrap_or_default();
        if let Err(e) = store.start_log(&index) {
            eprintln!("Could not start {VERSIONS}: {e}");
        }
        if let Err(e) = store.start_seen(&index) {
            eprintln!("Could not start {SEEN}: {e}");
        }
        if store.kept.is_some()
            && let Err(e) = store.mend_seen(&index)
        {
            eprintln!("Could not complete {SEEN}: {e}");
        }
        let rev = index.rev;
        store.changes = tokio::sync::watch::Sender::new(rev);
        store
    }

    /// The journal's lasting copy, if it has one.
    pub fn lasting(&self) -> Option<&Kept> {
        self.kept.as_deref()
    }

    /// Sets how many bytes of attachments the folder may hold, for a store
    /// with a lasting copy; one without keeps them all, whatever this says.
    pub fn set_room(&self, bytes: u64) {
        self.room.store(bytes, Ordering::Relaxed);
    }

    /// Sets the clock the versions are timed by (tests).
    pub fn set_clock(&self, clock: Clock) {
        *self.clock.lock().unwrap() = clock;
    }

    fn now(&self) -> u64 {
        (self.clock.lock().unwrap())()
    }

    /// A pod from before SYNC-7 has a history but no list of versions: it
    /// starts with each file's current version.
    fn start_log(&self, index: &Index) -> io::Result<()> {
        if self.data.join(VERSIONS).exists() || index.files.is_empty() {
            return Ok(());
        }
        let at = self.now();
        let versions: Vec<Version> = index
            .files
            .iter()
            .filter(|(_, e)| !e.deleted)
            .map(|(path, e)| Version { path: path.clone(), rev: e.rev, sha256: e.sha256.clone(), at, by: e.by.clone() })
            .collect();
        self.write_log(&versions)
    }

    /// The journal's rev, now and as it changes.
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// The lock the store takes for each request, for the runner to take
    /// around its own writes into the journal.
    pub fn write_lock(&self) -> Arc<Mutex<()>> {
        self.lock.clone()
    }

    /// Raises the journal's rev with no file changed, so devices sync: the
    /// tools' secrets changed (SYNC-6).
    pub fn bump(&self) -> io::Result<u64> {
        let _guard = self.lock.lock().unwrap();
        let mut index = self.scan()?;
        index.rev += 1;
        self.save(&index)?;
        Ok(index.rev)
    }

    /// Every synced file, deleted ones included, as the journal is now.
    pub fn list(&self) -> io::Result<Listing> {
        let _guard = self.lock.lock().unwrap();
        let index = self.scan()?;
        let files = index
            .files
            .iter()
            .map(|(path, e)| FileInfo { path: path.clone(), rev: e.rev, sha256: e.sha256.clone(), size: e.size, deleted: e.deleted })
            .collect();
        Ok(Listing { rev: index.rev, files })
    }

    /// The file's bytes and rev; `None` if the pod has no such file. An
    /// attachment the folder doesn't hold is read from the lasting copy,
    /// and left in the folder for the next read if there is room.
    pub fn read(&self, path: &str) -> io::Result<Option<(Vec<u8>, u64)>> {
        let full = paths::resolve(&self.journal, path)?;
        let _guard = self.lock.lock().unwrap();
        let mut index = self.scan()?;
        let Some(entry) = index.files.get(path).filter(|e| !e.deleted).cloned() else {
            return Ok(None);
        };
        let lazy = self.kept.is_some() && durable::journal::lazy(path);
        match fs::read(&full) {
            Ok(bytes) => {
                if lazy {
                    self.touch(path);
                }
                Ok(Some((bytes, entry.rev)))
            }
            // Left in the object store until asked for.
            Err(e) if e.kind() == io::ErrorKind::NotFound && self.kept.is_some() => {
                let kept = self.kept.as_ref().expect("checked");
                let bytes = kept.content(&entry.sha256)?.ok_or_else(|| io::Error::other(format!("The content of {path} is gone from the object store")))?;
                if lazy && !durable::journal::prompts(path) && bytes.len() as u64 <= self.room.load(Ordering::Relaxed) {
                    // A cache: a read that can't leave it there is still a read.
                    if let Err(e) = self.hold(&mut index, path, &full, &bytes) {
                        eprintln!("Could not keep {path} in the folder for the next read: {e}");
                    }
                }
                Ok(Some((bytes, entry.rev)))
            }
            Err(e) => Err(e),
        }
    }

    /// Notes a use of the attachment `path`, now.
    fn touch(&self, path: &str) {
        let mut used = self.used.lock().unwrap();
        used.0 += 1;
        let now = used.0;
        used.1.insert(path.to_owned(), now);
    }

    /// Writes an attachment read from the lasting copy into the folder,
    /// as the version the index has, and makes room for it.
    fn hold(&self, index: &mut Index, path: &str, full: &Path, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(full.parent().expect("inside the journal"))?;
        journal::atomic_write(full, bytes)?;
        let meta = fs::metadata(full)?;
        // The index knows the file as it is now, so the next scan doesn't
        // read it all to find the version it already has.
        if let Some(entry) = index.files.get_mut(path) {
            entry.mtime = paths::mtime_ms(&meta);
        }
        self.save(index)?;
        self.touch(path);
        self.trim(index)
    }

    /// With a lasting copy: takes the attachments used least lately out of
    /// the folder until those left fit its room. Only a file that is the
    /// version the index has, which the copy has too. They stay in the
    /// index and are read from the copy when asked for. Call with the lock
    /// held, after a save.
    fn trim(&self, index: &Index) -> io::Result<()> {
        if self.kept.is_none() {
            return Ok(());
        }
        let room = self.room.load(Ordering::Relaxed);
        let mut used = self.used.lock().unwrap();
        // One that can never fit goes first, then by use.
        let mut held: Vec<(bool, u64, &String, u64)> = Vec::new();
        for (path, entry) in index.files.iter().filter(|(p, e)| !e.deleted && durable::journal::lazy(p)) {
            match fs::metadata(self.journal.join(path)) {
                // A part of the prompts log never stays: it is for a computer's copy, not the pod's memory.
                Ok(meta) if meta.len() == entry.size && paths::mtime_ms(&meta) == entry.mtime && durable::journal::prompts(path) => fs::remove_file(self.journal.join(path))?,
                Ok(meta) if meta.len() == entry.size && paths::mtime_ms(&meta) == entry.mtime => held.push((entry.size <= room, used.1.get(path).copied().unwrap_or(0), path, entry.size)),
                Ok(_) => {}
                Err(_) => {
                    used.1.remove(path);
                }
            }
        }
        let mut total: u64 = held.iter().map(|(_, _, _, size)| size).sum();
        held.sort();
        for (_, _, path, size) in held {
            if total <= room {
                break;
            }
            fs::remove_file(self.journal.join(path))?;
            used.1.remove(path);
            total -= size;
        }
        Ok(())
    }

    /// Writes `bytes` as `path` if the pod's copy is what `expect` says.
    /// Bytes the pod already has are stored whatever `expect` says. If the
    /// copy has moved on from `expect`'s rev and `base`, that version's
    /// hash, is given, a text file is merged three-way (SYNC-5): `Merged`,
    /// with any conflicts in a new file of `merge::CONFLICTS`, from
    /// `device`.
    ///
    /// For every writer but me: the agent, its routines and the pod's own.
    /// A write that would change what a shared note's page shows is
    /// refused (`shares::WAITS_FOR_ME`; docs/epics/share-note.md, SHARE-5):
    /// text the agent read somewhere must not reach the web unread. What a
    /// device or my storage sends goes through `put_mine`.
    pub fn put(&self, path: &str, bytes: &[u8], expect: Expect, base: Option<&str>, device: &str) -> io::Result<Put> {
        self.guard_shared(path, bytes)?;
        self.put_mine(path, bytes, expect, base, device)
    }

    /// Refuses `bytes` as `path` when that is a note this journal shares
    /// and its page would show something else for them.
    fn guard_shared(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let Some(name) = todayd_core::notes::name_of(path) else { return Ok(()) };
        if !crate::shares::is_shared(&self.data, name) {
            return Ok(());
        }
        let now = match fs::read(paths::resolve(&self.journal, path)?) {
            Ok(now) => now,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let shown = |bytes: &[u8]| todayd_core::share::shown(name, &String::from_utf8_lossy(bytes));
        if shown(&now) == shown(bytes) {
            return Ok(());
        }
        Err(io::Error::new(io::ErrorKind::PermissionDenied, crate::shares::WAITS_FOR_ME))
    }

    /// `put` for what is mine: a device's copy, or my storage's.
    pub fn put_mine(&self, path: &str, bytes: &[u8], expect: Expect, base: Option<&str>, device: &str) -> io::Result<Put> {
        paths::resolve(&self.journal, path)?;
        let _guard = self.lock.lock().unwrap();
        let mut index = self.scan()?;
        let sha256 = sha256_hex(bytes);
        let current = index.files.get(path);
        if let Some(current) = current
            && current.sha256 == sha256
            && !current.deleted
        {
            return Ok(Put::Stored(current.rev));
        }
        let matches = match expect {
            Expect::New => current.is_none_or(|c| c.deleted),
            Expect::Rev(rev) => current.is_some_and(|c| c.rev == rev),
        };
        if matches {
            return self.write(&mut index, path, bytes, device).map(Put::Stored);
        }
        let moved = Put::Moved(current.map(|c| c.rev));
        let Some(current) = current.filter(|c| !c.deleted).cloned() else {
            return Ok(moved);
        };
        if !matches!(expect, Expect::Rev(_)) || !merge::can_merge(path) {
            return Ok(moved);
        }
        let Some(base) = base else {
            return Ok(moved);
        };
        let Some(base) = self.version(base)? else {
            return Ok(Put::BaseMissing(current.rev));
        };
        Ok(self.merge_into(&mut index, path, &current, &base, bytes, device)?.map_or(moved, |(rev, _)| Put::Merged(rev)))
    }

    /// Merges `other`, another writer's copy of `path` changed from `base`,
    /// into the pod's copy, if that is still the one with hash `expect`
    /// (STOR-1: the pod's storage, whose copy can't be sent with a rev). The
    /// pod's copy after it, with its rev; the same rev if the merge changed
    /// nothing. `None` if the pod's copy changed or isn't text that merges.
    pub fn merge_in(&self, path: &str, other: &[u8], base: &[u8], expect: &str, device: &str) -> io::Result<Option<(u64, Vec<u8>)>> {
        paths::resolve(&self.journal, path)?;
        let _guard = self.lock.lock().unwrap();
        let mut index = self.scan()?;
        let Some(current) = index.files.get(path).filter(|c| !c.deleted && c.sha256 == expect).cloned() else {
            return Ok(None);
        };
        if !merge::can_merge(path) {
            return Ok(None);
        }
        self.merge_into(&mut index, path, &current, base, other, device)
    }

    /// Merges `other` into the pod's copy of `path`, version `current`,
    /// from `base`; lines both changed go to a new file of `merge::CONFLICTS`
    /// from `device`. `None` if the copy on disk isn't `current` any more
    /// (changed on the volume since the scan: the next sync merges it), or
    /// isn't text.
    fn merge_into(&self, index: &mut Index, path: &str, current: &Entry, base: &[u8], other: &[u8], device: &str) -> io::Result<Option<(u64, Vec<u8>)>> {
        let kept = fs::read(paths::resolve(&self.journal, path)?)?;
        if sha256_hex(&kept) != current.sha256 {
            return Ok(None);
        }
        let (Ok(base), Ok(kept), Ok(other)) = (std::str::from_utf8(base), String::from_utf8(kept), std::str::from_utf8(other)) else {
            return Ok(None);
        };
        let merged = merge::merge(path, base, &kept, other);
        if merged.text == kept && merged.conflicts.is_empty() {
            return Ok(Some((current.rev, kept.into_bytes())));
        }
        let rev = self.write(index, path, merged.text.as_bytes(), device)?;
        if !merged.conflicts.is_empty() {
            let conflicts = merge::Conflicts {
                by: None,
                asked_in: None,
                file: path.to_owned(),
                device: device.to_owned(),
                at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                conflicts: merged.conflicts,
            };
            let at = (0..).map(|n| conflicts.path(n)).find(|p| index.files.get(p).is_none_or(|e| e.deleted)).expect("some name is free");
            let json = serde_json::to_vec_pretty(&conflicts).map_err(io::Error::other)?;
            self.write(index, &at, &json, device)?;
        }
        Ok(Some((rev, merged.text.into_bytes())))
    }

    /// The device that made the current version of `path` (or deleted it);
    /// `None` if it was changed on the volume, or the pod doesn't know.
    pub fn writer(&self, path: &str) -> io::Result<Option<String>> {
        let _guard = self.lock.lock().unwrap();
        Ok(self.load()?.files.get(path).and_then(|e| e.by.clone()))
    }

    /// The content of a version in the history, by its hash. The empty
    /// text needs none: the base of a day two devices made before either
    /// synced.
    fn version(&self, sha256: &str) -> io::Result<Option<Vec<u8>>> {
        if sha256.eq_ignore_ascii_case(&sha256_hex(b"")) {
            return Ok(Some(Vec::new()));
        }
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        match fs::read(self.data.join(HISTORY).join(sha256.to_ascii_lowercase())) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => match &self.kept {
                Some(kept) => kept.content(&sha256.to_ascii_lowercase()),
                None => Ok(None),
            },
            Err(e) => Err(e),
        }
    }

    /// The versions of `path` the history still has, made at `since` (Unix
    /// seconds) or later, oldest first, the current one last: a note's
    /// history (`agent::notes::history`). What is kept is `thin`'s to say.
    pub fn past(&self, path: &str, since: u64) -> io::Result<Vec<Past>> {
        let mut out = Vec::new();
        self.walk_past(path, since, |p| out.push(p))?;
        Ok(out)
    }

    /// The same, one version at a time, so a long history isn't held at
    /// once (docs/epics/private-pod-memory.md, PM-6). The store's lock is
    /// held only to read the list: a content is fixed by its hash, and on a
    /// private pod each is a read from the object store. One that `thin`
    /// takes away meanwhile is passed over, as one it took before.
    pub fn walk_past(&self, path: &str, since: u64, mut each: impl FnMut(Past)) -> io::Result<Walked> {
        let started = std::time::Instant::now();
        let mut listed: Vec<Version> = {
            let _guard = self.lock.lock().unwrap();
            self.read_log()?.into_iter().filter(|v| v.path == path && v.at >= since).collect()
        };
        listed.sort_by_key(|v| v.rev);
        let list = started.elapsed();
        let (mut read, mut handed) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        let versions = listed.len();
        // A batch read together, as an unlock's are (PM-12): one at a
        // time, 2,000 versions were 2,000 waits on the object store.
        for batch in listed.chunks(crate::durable::objects::GETS_AT_ONCE) {
            let reading = std::time::Instant::now();
            let hashes: Vec<&str> = batch.iter().map(|v| v.sha256.as_str()).collect();
            let contents = self.versions(&hashes);
            read += reading.elapsed();
            for (v, bytes) in batch.iter().zip(contents) {
                if let Some(bytes) = bytes? {
                    let handing = std::time::Instant::now();
                    each(Past { rev: v.rev, at: v.at, by: v.by.clone(), bytes });
                    handed += handing.elapsed();
                }
            }
        }
        let ms = |d: std::time::Duration| d.as_millis() as u64;
        Ok(Walked { versions, list_ms: ms(list), read_ms: ms(read), each_ms: ms(handed) })
    }

    /// Several versions' bytes, as `version` gives one: those not in the
    /// history's folder read from the object store together.
    fn versions(&self, hashes: &[&str]) -> Vec<io::Result<Option<Vec<u8>>>> {
        let Some(kept) = &self.kept else {
            return hashes.iter().map(|hash| self.version(hash)).collect();
        };
        let mut out: Vec<Option<io::Result<Option<Vec<u8>>>>> = Vec::with_capacity(hashes.len());
        let mut asked = Vec::new();
        for hash in hashes {
            let hash = hash.to_ascii_lowercase();
            let local = self.data.join(HISTORY).join(&hash);
            if hash == sha256_hex(b"") || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) || local.exists() {
                out.push(Some(self.version(&hash)));
            } else {
                out.push(None);
                asked.push(hash);
            }
        }
        let mut read = kept.contents(&asked).into_iter();
        out.into_iter().map(|got| got.unwrap_or_else(|| read.next().expect("one per hash asked"))).collect()
    }

    /// The pod's clock now, Unix seconds.
    pub fn clock(&self) -> u64 {
        self.now()
    }

    /// Keeps a base a device sent, for its upload to merge from
    /// (`Put::BaseMissing`). Refused unless `bytes` hash to `sha256`. It
    /// is listed as no version, so `thin` leaves it for a week.
    pub fn keep_base(&self, sha256: &str, bytes: &[u8]) -> io::Result<()> {
        if !sha256.eq_ignore_ascii_case(&sha256_hex(bytes)) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "The bytes don't have that hash"));
        }
        let _guard = self.lock.lock().unwrap();
        // No save follows a base: kept at once.
        if let Some(kept) = &self.kept {
            return kept.put_content_now(&sha256.to_ascii_lowercase(), bytes);
        }
        self.keep(&sha256.to_ascii_lowercase(), bytes)
    }

    /// Writes `path` as a new version, kept in the history; its rev.
    fn write(&self, index: &mut Index, path: &str, bytes: &[u8], device: &str) -> io::Result<u64> {
        let sha256 = sha256_hex(bytes);
        self.keep(&sha256, bytes)?;
        self.log(path, index.rev + 1, &sha256, Some(device))?;
        let full = paths::resolve(&self.journal, path)?;
        fs::create_dir_all(full.parent().expect("inside the journal"))?;
        // Check the way again: the folders may be new.
        let full = paths::resolve(&self.journal, path)?;
        journal::atomic_write(&full, bytes)?;
        let meta = fs::metadata(&full)?;
        index.rev += 1;
        let rev = index.rev;
        let by = Some(device.to_owned());
        index.files.insert(path.to_owned(), Entry { rev, sha256, size: meta.len(), mtime: paths::mtime_ms(&meta), deleted: false, by });
        self.save(index)?;
        // In the copy now: an attachment may leave the folder, and a part
        // of the prompts log does at once (never touched, it goes first).
        if self.kept.is_some() && durable::journal::lazy(path) {
            if !durable::journal::prompts(path) {
                self.touch(path);
            }
            if let Err(e) = self.trim(index) {
                eprintln!("Could not make room among the attachments in {}: {e}", self.journal.display());
            }
        }
        Ok(rev)
    }

    /// Deletes `path` if the pod's copy is version `rev`. A file already
    /// deleted stays so, at the rev it was deleted. Its versions stay in
    /// the history, thinned like any other.
    pub fn delete(&self, path: &str, rev: u64, device: &str) -> io::Result<Put> {
        let full = paths::resolve(&self.journal, path)?;
        let _guard = self.lock.lock().unwrap();
        let mut index = self.scan()?;
        let Some(current) = index.files.get(path) else {
            return Ok(Put::Moved(None));
        };
        if current.deleted {
            return Ok(Put::Stored(current.rev));
        }
        if current.rev != rev {
            return Ok(Put::Moved(Some(current.rev)));
        }
        let entry = Entry { rev: index.rev + 1, deleted: true, by: Some(device.to_owned()), ..current.clone() };
        match fs::remove_file(&full) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        index.rev += 1;
        index.files.insert(path.to_owned(), entry);
        self.save(&index)?;
        Ok(Put::Stored(index.rev))
    }

    /// The index brought up to date with the journal on disk (and saved, if
    /// that changed it). Call with the lock held.
    fn scan(&self) -> io::Result<Index> {
        let mut index = self.load()?;
        // After a save that failed, the index on record may name a file's
        // old content while the folder has its new one, of the same size
        // and written in the same millisecond: not to be told apart but by
        // its hash (a test that wrote "one" then "two" lost "two" once in
        // some hundreds of runs, 2026-12-24).
        let behind = self.behind.load(Ordering::Relaxed);
        let mut changed = false;
        let mut seen = BTreeMap::new();
        for found in paths::scan(&self.journal)? {
            let old = index.files.get(&found.path);
            let entry = match old {
                Some(e) if e.size == found.size && e.mtime == found.mtime && !e.deleted && !behind => e.clone(),
                _ => {
                    let Ok(bytes) = fs::read(self.journal.join(&found.path)) else {
                        // Unreadable for now: as it was, never deleted.
                        if let Some(old) = old {
                            seen.insert(found.path.clone(), old.clone());
                        }
                        continue;
                    };
                    let sha256 = sha256_hex(&bytes);
                    changed = true;
                    match old {
                        Some(e) if e.sha256 == sha256 && !e.deleted => Entry { size: found.size, mtime: found.mtime, ..e.clone() },
                        _ => {
                            self.keep(&sha256, &bytes)?;
                            self.log(&found.path, index.rev + 1, &sha256, None)?;
                            index.rev += 1;
                            Entry { rev: index.rev, sha256, size: found.size, mtime: found.mtime, deleted: false, by: None }
                        }
                    }
                }
            };
            seen.insert(found.path, entry);
        }
        // Files gone from the volume are deleted, unless every file is: an
        // empty journal folder is more likely a volume that isn't mounted.
        // With a lasting copy, a file the folder doesn't have and the copy
        // leaves until asked for (an attachment) isn't gone: not read yet.
        if self.kept.is_some() {
            for (path, entry) in index.files.iter().filter(|(p, e)| !e.deleted && durable::journal::lazy(p)) {
                seen.entry(path.clone()).or_insert_with(|| entry.clone());
            }
        }
        let gone: Vec<String> = index.files.iter().filter(|(p, e)| !e.deleted && !seen.contains_key(*p)).map(|(p, _)| p.clone()).collect();
        if seen.is_empty() && !gone.is_empty() {
            if !self.warned.swap(true, Ordering::Relaxed) {
                eprintln!("The journal folder {} is empty: not taking its files as deleted. Is the volume mounted?", self.journal.display());
            }
            return Ok(index);
        }
        self.warned.store(false, Ordering::Relaxed);
        for path in gone {
            index.rev += 1;
            let entry = Entry { rev: index.rev, deleted: true, by: None, ..index.files[&path].clone() };
            seen.insert(path, entry);
            changed = true;
        }
        for (path, entry) in &index.files {
            if entry.deleted && !seen.contains_key(path) {
                seen.insert(path.clone(), entry.clone());
            }
        }
        index.files = seen;
        if changed {
            self.save(&index)?;
        }
        Ok(index)
    }

    /// Keeps a version's content in the history, once per content.
    fn keep(&self, sha256: &str, bytes: &[u8]) -> io::Result<()> {
        // In the object store alone: the folders are memory there.
        if let Some(kept) = &self.kept {
            kept.put_content(sha256, bytes);
            return Ok(());
        }
        let dir = self.data.join(HISTORY);
        let path = dir.join(sha256);
        if path.exists() {
            return Ok(());
        }
        fs::create_dir_all(&dir)?;
        journal::atomic_write(&path, bytes)
    }

    /// Lists a new version in `VERSIONS`.
    fn log(&self, path: &str, rev: u64, sha256: &str, by: Option<&str>) -> io::Result<()> {
        use io::Write;
        let version = Version { path: path.to_owned(), rev, sha256: sha256.to_owned(), at: self.now(), by: by.map(str::to_owned) };
        let mut line = serde_json::to_string(&version).map_err(io::Error::other)?;
        line.push('\n');
        fs::create_dir_all(&self.data)?;
        fs::OpenOptions::new().create(true).append(true).open(self.data.join(SEEN))?.write_all(format!("{sha256}\n").as_bytes())?;
        fs::OpenOptions::new().create(true).append(true).open(self.data.join(VERSIONS))?.write_all(line.as_bytes())
    }

    /// Starts `SEEN` for a pod from before it, from what is known today. A
    /// version thinned before that counts as never seen, which costs a device
    /// holding it a merge from an empty day.
    fn start_seen(&self, index: &Index) -> io::Result<()> {
        if self.data.join(SEEN).exists() {
            return Ok(());
        }
        let mut hashes: BTreeSet<String> = self.read_log()?.into_iter().map(|v| v.sha256).collect();
        hashes.extend(index.files.values().map(|e| e.sha256.clone()));
        let text: String = hashes.into_iter().map(|h| h + "\n").collect();
        fs::create_dir_all(&self.data)?;
        journal::atomic_write(&self.data.join(SEEN), text.as_bytes())
    }

    /// With a lasting copy, `SEEN` is kept a few seconds behind the journal
    /// (durable/files.rs): after a pod killed, the versions it is missing
    /// that are current are listed again.
    fn mend_seen(&self, index: &Index) -> io::Result<()> {
        use io::Write;
        let seen = fs::read_to_string(self.data.join(SEEN)).unwrap_or_default();
        let seen: BTreeSet<&str> = seen.lines().collect();
        let missing: String = index.files.values().filter(|e| !seen.contains(e.sha256.as_str())).map(|e| format!("{}\n", e.sha256)).collect();
        if missing.is_empty() {
            return Ok(());
        }
        fs::OpenOptions::new().create(true).append(true).open(self.data.join(SEEN))?.write_all(missing.as_bytes())
    }

    /// Those of `hashes` that were never a version of this journal.
    pub fn unseen(&self, hashes: Vec<String>) -> io::Result<Vec<String>> {
        let _guard = self.lock.lock().unwrap();
        let seen = fs::read_to_string(self.data.join(SEEN))?;
        let seen: BTreeSet<&str> = seen.lines().collect();
        Ok(hashes.into_iter().filter(|h| !seen.contains(h.as_str())).collect())
    }

    /// The versions listed. A line that can't be read (a write cut short)
    /// is skipped.
    fn read_log(&self) -> io::Result<Vec<Version>> {
        match fs::read_to_string(self.data.join(VERSIONS)) {
            Ok(text) => Ok(text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn write_log(&self, versions: &[Version]) -> io::Result<()> {
        let mut text = String::new();
        for version in versions {
            text.push_str(&serde_json::to_string(version).map_err(io::Error::other)?);
            text.push('\n');
        }
        fs::create_dir_all(&self.data)?;
        journal::atomic_write(&self.data.join(VERSIONS), text.as_bytes())
    }

    /// Thins the history (SYNC-7): drops the versions the recovery steps
    /// don't keep, then the content no kept version has. Each file's
    /// current version always stays. A file deleted for `DELETED_FOR` keeps
    /// no version: it stays in the index as deleted, and its content goes.
    /// Content listed as no version at all (a pod's history from before
    /// SYNC-7, a base a device sent) goes once it is a week old.
    pub fn thin(&self) -> io::Result<Thinned> {
        let _guard = self.lock.lock().unwrap();
        let index = self.scan()?;
        let now = self.now();
        let versions = self.read_log()?;
        let current = |v: &Version| index.files.get(&v.path).is_some_and(|e| !e.deleted && e.rev == v.rev);
        let mut by_path: BTreeMap<&str, Vec<&Version>> = BTreeMap::new();
        for version in &versions {
            by_path.entry(&version.path).or_default().push(version);
        }
        // Since when each deleted file has been seen deleted; one that is
        // back, or gone from the index, is no longer counted.
        let mut deleted = self.read_deleted()?;
        let before = deleted.clone();
        deleted.retain(|path, _| index.files.get(path).is_some_and(|e| e.deleted));
        for (path, _) in index.files.iter().filter(|(_, e)| e.deleted) {
            deleted.entry(path.clone()).or_insert(now);
        }
        if deleted != before {
            fs::create_dir_all(&self.data)?;
            journal::atomic_write(&self.data.join(DELETED), serde_json::to_string(&deleted).map_err(io::Error::other)?.as_bytes())?;
        }
        let let_go = |path: &str| deleted.get(path).is_some_and(|at| now.saturating_sub(*at) >= DELETED_FOR);
        let mut kept = Vec::new();
        for (path, list) in &by_path {
            if let_go(path) {
                continue;
            }
            for (n, version) in list.iter().enumerate() {
                if current(version) || keeps(version, list.get(n + 1).copied(), now) {
                    kept.push((*version).clone());
                }
            }
        }
        kept.sort_by_key(|v| v.rev);
        let mut thinned = Thinned { versions: versions.len() - kept.len(), contents: 0 };
        if thinned.versions > 0 {
            self.write_log(&kept)?;
        }

        let mut needed: std::collections::BTreeSet<&str> = kept.iter().map(|v| v.sha256.as_str()).collect();
        needed.extend(index.files.values().filter(|e| !e.deleted).map(|e| e.sha256.as_str()));
        let listed: std::collections::BTreeSet<&str> = versions.iter().map(|v| v.sha256.as_str()).collect();
        if let Some(kept) = &self.kept {
            for sha256 in listed.difference(&needed) {
                kept.forget(sha256)?;
                thinned.contents += 1;
            }
        }
        let dir = self.data.join(HISTORY);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(thinned),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.len() != 64 || needed.contains(name) {
                continue;
            }
            if !listed.contains(name) {
                let modified = entry.metadata()?.modified()?;
                let age = std::time::SystemTime::now().duration_since(modified).map_or(0, |d| d.as_secs());
                if age < ALL_FOR {
                    continue;
                }
            }
            fs::remove_file(entry.path())?;
            thinned.contents += 1;
        }
        Ok(thinned)
    }

    fn read_deleted(&self) -> io::Result<BTreeMap<String, u64>> {
        match fs::read(self.data.join(DELETED)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{DELETED}: {e}"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e),
        }
    }

    fn load(&self) -> io::Result<Index> {
        match fs::read_to_string(self.data.join(INDEX)) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{INDEX}: {e}"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::default()),
            Err(e) => Err(e),
        }
    }

    fn save(&self, index: &Index) -> io::Result<()> {
        let saved = self.saved(index);
        // Failed: a file written before this may be in the folder and not
        // in the index on record (`behind`). Saved: the two agree again.
        self.behind.store(saved.is_err(), Ordering::Relaxed);
        saved
    }

    fn saved(&self, index: &Index) -> io::Result<()> {
        // In the object store first: only then is a change answered.
        if let Some(kept) = &self.kept {
            kept.commit(index.rev, &records(index))?;
        }
        let text = serde_json::to_string(index).map_err(io::Error::other)?;
        fs::create_dir_all(&self.data)?;
        journal::atomic_write(&self.data.join(INDEX), text.as_bytes())?;
        self.changes.send_if_modified(|rev| std::mem::replace(rev, index.rev) != index.rev);
        Ok(())
    }
}

fn records(index: &Index) -> BTreeMap<String, durable::Record> {
    index
        .files
        .iter()
        .map(|(path, e)| (path.clone(), durable::Record { rev: e.rev, sha256: e.sha256.clone(), size: e.size, deleted: e.deleted, by: e.by.clone() }))
        .collect()
}

/// Makes a journal's folders ready for a store with a lasting copy
/// (`Store::kept`), before anything else touches them.
///
/// - Nothing kept yet: what the folders hold is kept, with its revs and
///   its history (a journal brought to a pod that keeps one).
/// - Folders at the copy's rev: taken as they are (a pod started again on
///   the same folders).
/// - Empty folders: the journal's files are written from the copy, and the
///   index with them (a start from nothing). What was read.
/// - Anything else is refused: the folders are no copy of what is kept.
///
/// Then the groups due are packed; `month` is the current one, `YYYY-MM`.
pub fn prepare(journal: &Path, data: &Path, kept: &Kept, month: &str) -> io::Result<Option<durable::journal::Loaded>> {
    let local: Option<Index> = match fs::read_to_string(data.join(INDEX)) {
        Ok(text) => Some(serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{INDEX}: {e}")))?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut loaded = None;
    match local {
        local if kept.is_new() => {
            let Some(local) = local.filter(|l| l.rev > 0) else {
                return Ok(None);
            };
            if let Ok(entries) = fs::read_dir(data.join(HISTORY)) {
                for entry in entries.flatten() {
                    if let (Some(name), Ok(bytes)) = (entry.file_name().to_str(), fs::read(entry.path()))
                        && sha256_hex(&bytes) == name
                    {
                        kept.put_content_now(name, &bytes)?;
                    }
                }
            }
            for (path, entry) in local.files.iter().filter(|(_, e)| !e.deleted) {
                let bytes = fs::read(journal.join(path))?;
                if sha256_hex(&bytes) == entry.sha256 {
                    kept.put_content_now(&entry.sha256, &bytes)?;
                }
            }
            kept.commit(local.rev, &records(&local))?;
        }
        Some(local) if local.rev == kept.rev() => {}
        None if !journal.exists() || paths::scan(journal)?.is_empty() => {
            fs::create_dir_all(journal)?;
            loaded = Some(kept.load(journal)?);
            let mut index = Index { rev: kept.rev(), files: BTreeMap::new() };
            for (path, r) in kept.records() {
                let meta = fs::metadata(journal.join(&path)).ok();
                let mtime = meta.as_ref().map_or(0, paths::mtime_ms);
                index.files.insert(path, Entry { rev: r.rev, sha256: r.sha256, size: r.size, mtime, deleted: r.deleted, by: r.by });
            }
            fs::create_dir_all(data)?;
            journal::atomic_write(&data.join(INDEX), serde_json::to_string(&index).map_err(io::Error::other)?.as_bytes())?;
        }
        local => {
            let rev = local.map_or("no index".to_owned(), |l| format!("rev {}", l.rev));
            return Err(io::Error::other(format!(
                "{} is not a copy of what is kept for this journal ({rev} here, rev {} kept): start it with empty folders",
                journal.display(),
                kept.rev()
            )));
        }
    }
    let packed = kept.pack_due(journal, month)?;
    if !packed.is_empty() {
        eprintln!("Packed {} of journal {}", packed.join(", "), kept.id());
    }
    Ok(loaded)
}

/// Whether the recovery steps keep `version`, followed by `next` (the
/// file's next version, if any), at `now`: every version for a week, then
/// the last of each hour up to 30 days, then the last of each day.
fn keeps(version: &Version, next: Option<&Version>, now: u64) -> bool {
    let age = now.saturating_sub(version.at);
    let step = match age {
        a if a < ALL_FOR => return true,
        a if a < HOURLY_FOR => HOUR,
        _ => DAY,
    };
    next.is_none_or(|next| next.at / step != version.at / step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct Fixture {
        journal: TempDir,
        data: TempDir,
        store: Store,
    }

    fn fixture() -> Fixture {
        let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let store = Store::new(journal.path(), data.path());
        Fixture { journal, data, store }
    }

    const DAY: &str = "2026-10-24.md";

    #[test]
    fn what_isnt_mine_cant_change_what_a_shared_notes_page_shows() {
        let f = fixture();
        let note = "notes/Kotor trip.md";
        let text = "---\ntitle: Kotor\nstatus: active\n---\n\n> A week in spring.\n\nFly to TIV.\n";
        f.store.put_mine(note, text.as_bytes(), Expect::New, None, "laptop").unwrap();
        f.store.put_mine("notes/Diary.md", b"Mine.\n", Expect::New, None, "laptop").unwrap();
        // Not shared, the agent writes it as it did.
        assert_eq!(f.store.put(note, text.replace("TIV", "Tivat").as_bytes(), Expect::Rev(1), None, "agent").unwrap(), Put::Stored(3));
        f.store.put_mine(note, text.as_bytes(), Expect::Rev(3), None, "laptop").unwrap();
        fs::write(f.data.path().join(crate::shares::FILE), r#"[{"note":"Kotor trip","id":"AbCdEfGhIjKlMnOpQrStUv","token":"t","link":"l","made":1}]"#).unwrap();

        // Shared: its document and its title change by my hand only.
        for changed in [text.replace("TIV", "Tivat, and my passport number"), text.replace("title: Kotor", "title: Kotor, secretly"), format!("{text}\nA line more.\n"), String::new()] {
            let refused = f.store.put(note, changed.as_bytes(), Expect::Rev(4), None, "agent").unwrap_err();
            assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{changed}");
            assert!(refused.to_string().contains("shared on the web"), "{refused}");
        }
        assert_eq!(f.store.read(note).unwrap().unwrap(), (text.as_bytes().to_vec(), 4));
        // What the page doesn't show, it still writes: New's rows, the summary, the days, the colour.
        let unseen = text.replace("> A week in spring.", "## New\n- [the resort](../2026-11-07.md#13:45)\n\n> A week in Kotor.").replace("status: active", "status: active\ncolor: teal\nupdated: 2026-12-19");
        assert_eq!(f.store.put(note, unseen.as_bytes(), Expect::Rev(4), None, "agent").unwrap(), Put::Stored(5));
        // Mine goes through, and so does the agent's in a note that isn't shared.
        assert_eq!(f.store.put_mine(note, text.replace("TIV", "Tivat").as_bytes(), Expect::Rev(5), None, "laptop").unwrap(), Put::Stored(6));
        assert_eq!(f.store.put("notes/Diary.md", b"The agent's.\n", Expect::Rev(2), None, "agent").unwrap(), Put::Stored(7));
        // A suggestion's own file is no page.
        assert!(matches!(f.store.put(".todayd/conflicts/notes-Kotor trip.json", b"{}", Expect::New, None, "agent").unwrap(), Put::Stored(_)));
    }

    #[test]
    fn put_checks_the_version_it_was_changed_from() {
        let f = fixture();
        assert_eq!(f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap(), Put::Stored(1));
        assert_eq!(f.store.put(DAY, b"two", Expect::New, None, "laptop").unwrap(), Put::Moved(Some(1)));
        assert_eq!(f.store.put(DAY, b"two", Expect::Rev(1), None, "laptop").unwrap(), Put::Stored(2));
        assert_eq!(f.store.put(DAY, b"three", Expect::Rev(1), None, "laptop").unwrap(), Put::Moved(Some(2)));
        // What the pod already has is no change, whatever was expected.
        assert_eq!(f.store.put(DAY, b"two", Expect::New, None, "laptop").unwrap(), Put::Stored(2));
        assert_eq!(fs::read(f.journal.path().join(DAY)).unwrap(), b"two");
        assert_eq!(f.store.read(DAY).unwrap(), Some((b"two".to_vec(), 2)));
        assert_eq!(f.store.read("2026-10-23.md").unwrap(), None);
        // Every version is kept, for the merge.
        for content in [&b"one"[..], b"two"] {
            assert_eq!(fs::read(f.data.path().join(HISTORY).join(sha256_hex(content))).unwrap(), content);
        }
    }

    #[test]
    fn a_hand_edit_on_the_volume_gets_a_new_rev() {
        let f = fixture();
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        fs::write(f.journal.path().join(DAY), b"edited by hand").unwrap();
        fs::write(f.journal.path().join("notes.md"), b"not synced").unwrap();
        let listing = f.store.list().unwrap();
        assert_eq!(listing.rev, 2);
        assert_eq!(listing.files.len(), 1);
        assert_eq!((listing.files[0].rev, listing.files[0].sha256.clone()), (2, sha256_hex(b"edited by hand")));
        // Listed again unchanged, it keeps its rev.
        assert_eq!(f.store.list().unwrap().rev, 2);
    }

    #[test]
    fn paths_that_dont_sync_are_refused() {
        let f = fixture();
        for path in ["../escape.md", "notes.md", "attachments/.x.png", ".git/config"] {
            let e = f.store.put(path, b"x", Expect::New, None, "laptop").unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{path}");
        }
        assert_eq!(fs::read_dir(f.journal.path()).unwrap().count(), 0);
    }

    #[test]
    fn folders_are_made_for_attachments() {
        let f = fixture();
        let path = "attachments/2026-10-18/화이트보드.png";
        assert_eq!(f.store.put(path, b"png", Expect::New, None, "laptop").unwrap(), Put::Stored(1));
        assert_eq!(fs::read(f.journal.path().join(path)).unwrap(), b"png");
    }

    #[test]
    fn a_deletion_is_kept_as_deleted_and_its_content_in_the_history() {
        let f = fixture();
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        f.store.put("2026-10-23.md", b"keep", Expect::New, None, "laptop").unwrap();
        assert_eq!(f.store.delete(DAY, 9, "laptop").unwrap(), Put::Moved(Some(1)));
        assert_eq!(f.store.delete(DAY, 1, "laptop").unwrap(), Put::Stored(3));
        assert!(!f.journal.path().join(DAY).exists());
        assert_eq!(f.store.read(DAY).unwrap(), None);
        // Deleting again changes nothing.
        assert_eq!(f.store.delete(DAY, 1, "laptop").unwrap(), Put::Stored(3));
        let listing = f.store.list().unwrap();
        assert_eq!(listing.rev, 3);
        let day = listing.files.iter().find(|f| f.path == DAY).unwrap();
        assert!(day.deleted && day.rev == 3 && day.sha256 == sha256_hex(b"one"));
        assert!(f.data.path().join(HISTORY).join(sha256_hex(b"one")).exists());
        // A new file at that path, from a device that never had it.
        assert_eq!(f.store.put(DAY, b"again", Expect::New, None, "laptop").unwrap(), Put::Stored(4));
        assert!(!f.store.list().unwrap().files.iter().any(|f| f.deleted));
        assert_eq!(f.store.delete("2026-10-22.md", 1, "laptop").unwrap(), Put::Moved(None));
    }

    #[test]
    fn a_file_deleted_on_the_volume_is_deleted() {
        let f = fixture();
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        f.store.put("2026-10-23.md", b"two", Expect::New, None, "laptop").unwrap();
        fs::remove_file(f.journal.path().join(DAY)).unwrap();
        let listing = f.store.list().unwrap();
        assert_eq!(listing.rev, 3);
        assert!(listing.files.iter().any(|f| f.path == DAY && f.deleted && f.rev == 3));
        // Put back by hand, with the same bytes: there again, at a new rev.
        fs::write(f.journal.path().join(DAY), b"one").unwrap();
        let listing = f.store.list().unwrap();
        assert!(listing.files.iter().any(|f| f.path == DAY && !f.deleted && f.rev == 4));
    }

    #[test]
    fn an_empty_journal_folder_deletes_nothing() {
        let f = fixture();
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        fs::remove_file(f.journal.path().join(DAY)).unwrap();
        let listing = f.store.list().unwrap();
        assert_eq!(listing.rev, 1);
        assert!(!listing.files[0].deleted);
    }

    const D: u64 = super::DAY;

    /// A clock tests move by hand, in seconds.
    fn clock(store: &Store, start: u64) -> Arc<std::sync::atomic::AtomicU64> {
        let now = Arc::new(std::sync::atomic::AtomicU64::new(start));
        let read = now.clone();
        store.set_clock(Arc::new(move || read.load(Ordering::Relaxed)));
        now
    }

    fn history(f: &Fixture) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(f.data.path().join(HISTORY)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn has(f: &Fixture, content: &str) -> bool {
        f.data.path().join(HISTORY).join(sha256_hex(content.as_bytes())).exists()
    }

    #[test]
    fn thinning_keeps_the_recovery_steps_and_the_current_version() {
        let f = fixture();
        let now = clock(&f.store, 0);
        let mut rev = 0;
        let mut put = |text: &str, at: u64| {
            now.store(at, Ordering::Relaxed);
            let expect = if rev == 0 { Expect::New } else { Expect::Rev(rev) };
            let Put::Stored(r) = f.store.put(DAY, text.as_bytes(), expect, None, "laptop").unwrap() else { panic!() };
            rev = r;
        };
        // Day 0: three saves in one day, two in the same hour.
        put("d0 a", 10 * HOUR);
        put("d0 b", 10 * HOUR + 60);
        put("d0 c", 11 * HOUR);
        // Day 20: two saves in one hour, one in the next.
        put("d20 a", 20 * D + HOUR);
        put("d20 b", 20 * D + HOUR + 60);
        put("d20 c", 20 * D + 2 * HOUR);
        // Day 38, today: every save.
        put("d38 a", 38 * D);
        put("d38 b", 38 * D + 60);
        now.store(38 * D + 120, Ordering::Relaxed);

        let thinned = f.store.thin().unwrap();
        // Day 0 is over 30 days old: the day's last. Day 20: each hour's last.
        for gone in ["d0 a", "d0 b", "d20 a"] {
            assert!(!has(&f, gone), "{gone}");
        }
        for kept in ["d0 c", "d20 b", "d20 c", "d38 a", "d38 b"] {
            assert!(has(&f, kept), "{kept}");
        }
        assert_eq!(thinned, Thinned { versions: 3, contents: 3 });
        // Again: nothing more to do.
        assert_eq!(f.store.thin().unwrap(), Thinned::default());
        // A year on: each day's last, the current one among them.
        now.store(400 * D, Ordering::Relaxed);
        f.store.thin().unwrap();
        let mut left: Vec<String> = ["d0 c", "d20 c", "d38 b"].iter().map(|t| sha256_hex(t.as_bytes())).collect();
        left.sort();
        assert_eq!(history(&f), left);
        assert_eq!(f.store.read(DAY).unwrap().unwrap().0, b"d38 b");
    }

    #[test]
    fn content_shared_by_a_kept_version_stays() {
        let f = fixture();
        let now = clock(&f.store, 0);
        f.store.put(DAY, b"same", Expect::New, None, "laptop").unwrap();
        f.store.put(DAY, b"other", Expect::Rev(1), None, "laptop").unwrap();
        f.store.put(DAY, b"last", Expect::Rev(2), None, "laptop").unwrap();
        // Another file with the content the day's first version had.
        f.store.put("2026-10-23.md", b"same", Expect::New, None, "laptop").unwrap();
        now.store(100 * D, Ordering::Relaxed);
        assert_eq!(f.store.thin().unwrap(), Thinned { versions: 2, contents: 1 });
        assert!(has(&f, "same") && has(&f, "last"));
        assert!(!has(&f, "other"));
    }

    #[test]
    fn a_deleted_files_content_goes_thirty_days_after_and_it_stays_deleted() {
        let f = fixture();
        let now = clock(&f.store, 0);
        f.store.put(DAY, b"an older day", Expect::New, None, "laptop").unwrap();
        now.store(2 * D, Ordering::Relaxed);
        f.store.put(DAY, b"gone soon", Expect::Rev(1), None, "laptop").unwrap();
        f.store.put("2026-10-23.md", b"keep", Expect::New, None, "laptop").unwrap();
        f.store.delete(DAY, 2, "laptop").unwrap();
        // Seen deleted at the next thinning; until thirty days from then
        // its versions are kept by the steps, like any other file's.
        now.store(3 * D, Ordering::Relaxed);
        f.store.thin().unwrap();
        now.store(32 * D, Ordering::Relaxed);
        assert_eq!(f.store.thin().unwrap(), Thinned::default());
        assert!(has(&f, "gone soon") && has(&f, "an older day"));
        // Then every version of it goes, and it stays deleted for the devices.
        now.store(33 * D, Ordering::Relaxed);
        assert_eq!(f.store.thin().unwrap(), Thinned { versions: 2, contents: 2 });
        assert!(!has(&f, "gone soon") && !has(&f, "an older day") && has(&f, "keep"));
        let day = f.store.list().unwrap().files.into_iter().find(|f| f.path == DAY).unwrap();
        assert!(day.deleted && day.sha256 == sha256_hex(b"gone soon"));
        assert_eq!(f.store.thin().unwrap(), Thinned::default());
    }

    #[test]
    fn a_file_written_again_after_its_deletion_keeps_its_history() {
        let f = fixture();
        let now = clock(&f.store, 0);
        f.store.put(DAY, b"first", Expect::New, None, "laptop").unwrap();
        f.store.delete(DAY, 1, "laptop").unwrap();
        f.store.thin().unwrap();
        // Back within its days: the count ends, whenever it is deleted next.
        now.store(10 * D, Ordering::Relaxed);
        f.store.put(DAY, b"again", Expect::New, None, "laptop").unwrap();
        now.store(100 * D, Ordering::Relaxed);
        f.store.thin().unwrap();
        assert!(has(&f, "first") && has(&f, "again"));
        assert_eq!(fs::read_to_string(f.data.path().join(DELETED)).unwrap(), "{}");
    }

    #[test]
    fn content_listed_as_no_version_goes_after_a_week() {
        let f = fixture();
        clock(&f.store, 0);
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        // A base a device sent, and a pod's history from before SYNC-7.
        f.store.keep_base(&sha256_hex(b"sent"), b"sent").unwrap();
        let old = f.data.path().join(HISTORY).join(sha256_hex(b"old"));
        fs::write(&old, b"old").unwrap();
        let week_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * D);
        fs::File::options().write(true).open(&old).unwrap().set_modified(week_ago).unwrap();
        assert_eq!(f.store.thin().unwrap(), Thinned { versions: 0, contents: 1 });
        assert!(has(&f, "sent") && has(&f, "one") && !old.exists());
        // Bytes that don't match the hash are refused.
        assert_eq!(f.store.keep_base(&sha256_hex(b"x"), b"y").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn a_pod_from_before_sync_7_lists_its_current_versions() {
        let f = fixture();
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        fs::remove_file(f.data.path().join(VERSIONS)).unwrap();
        let store = Store::new(f.journal.path(), f.data.path());
        store.thin().unwrap();
        assert!(has(&f, "one"));
        assert_eq!(fs::read_to_string(f.data.path().join(VERSIONS)).unwrap().lines().count(), 1);
    }

    #[test]
    fn a_merge_whose_base_was_thinned_asks_for_it() {
        let f = fixture();
        let day = |entries: &str| format!("<!-- entry 09:00 -->\nstart\n{entries}");
        f.store.put(DAY, day("").as_bytes(), Expect::New, None, "desk").unwrap();
        f.store.put(DAY, day("<!-- entry 10:00 -->\ndesk\n").as_bytes(), Expect::Rev(1), None, "desk").unwrap();
        let base = sha256_hex(day("").as_bytes());
        fs::remove_file(f.data.path().join(HISTORY).join(&base)).unwrap();
        let laptop = day("<!-- entry 09:30 -->\nlaptop\n");
        assert_eq!(f.store.put(DAY, laptop.as_bytes(), Expect::Rev(1), Some(&base), "laptop").unwrap(), Put::BaseMissing(2));
        f.store.keep_base(&base, day("").as_bytes()).unwrap();
        assert_eq!(f.store.put(DAY, laptop.as_bytes(), Expect::Rev(1), Some(&base), "laptop").unwrap(), Put::Merged(3));
        let merged = String::from_utf8(f.store.read(DAY).unwrap().unwrap().0).unwrap();
        assert!(merged.contains("laptop") && merged.contains("desk"), "{merged}");
    }

    #[test]
    fn every_change_raises_the_rev_devices_watch() {
        let f = fixture();
        let changes = f.store.subscribe();
        assert_eq!(*changes.borrow(), 0);
        f.store.put(DAY, b"one", Expect::New, None, "laptop").unwrap();
        assert!(changes.has_changed().unwrap());
        assert_eq!(*changes.borrow(), 1);
        // A store opened on the same data starts from its rev.
        assert_eq!(*Store::new(f.journal.path(), f.data.path()).subscribe().borrow(), 1);
    }
}
