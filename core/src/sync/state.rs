//! A device's sync state for one journal: which pod it is connected to,
//! the last sync's summary, and each file as last synced (the merge base).
//! It lives in a folder the caller names (the app's config folder), never
//! in the journal, as `sync/<key>.json`; one pod per journal (decided
//! 2026-10-24). The pod's address and this device's token are the pod's
//! (pods.rs).
//!
//! A journal's key is its id (journals epic, core `settings::identity`),
//! so its state follows the folder when it moves. A folder got from a pod
//! has none until its first sync, and is keyed by its path till then;
//! `settle` moves the path-keyed files to the id once it has one.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{journal, settings};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    /// The pod, in pods.json (pods.rs).
    #[serde(default)]
    pub pod: String,
    /// The journal on the pod this folder follows, by its id. A folder
    /// joined to it gets the id in its `.todayd.json` with the first sync;
    /// until then this names the route. `None`: the first journal of a pod
    /// from before the journals epic (`main`), or the folder's own id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal_id: Option<String>,
    /// The journal's folder, for a person reading the file.
    pub journal: String,
    pub last: Option<Summary>,
    /// When a sync last reached the pod, local `YYYY-MM-DD HH:MM`: how long
    /// a journal whose pod can't be reached has been out of step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<String>,
    /// The pod journal's rev at the last sync that reached the pod: a
    /// higher rev from its live updates means there is something new.
    #[serde(default)]
    pub rev: u64,
    pub files: BTreeMap<String, Synced>,
    /// Tool secrets saved here since the last sync, with when (SYNC-6,
    /// secrets.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secrets_unsent: BTreeMap<String, String>,
    /// Each tool secret's `saved_at` on the pod at the last sync.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secrets_synced: BTreeMap<String, String>,
    /// Secrets here replaced by another device's value, for settings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets_replaced: Vec<super::secrets::Replaced>,
}

/// A file as last synced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Synced {
    /// The pod's version.
    pub rev: u64,
    pub sha256: String,
    /// This device's file then, so a later scan can tell it is unchanged
    /// without hashing it again.
    pub size: u64,
    pub mtime: u64,
}

/// What a sync did, shown in settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    /// Local time, `YYYY-MM-DD HH:MM`.
    pub time: String,
    pub sent: Vec<String>,
    pub received: Vec<String>,
    /// Files whose copy here was replaced by the pod's while it had changes
    /// of its own (changed on both sides); the old copies are in `backup`.
    pub overwritten: Vec<String>,
    /// Files changed here and on the pod, merged (SYNC-5); changes both
    /// made to the same lines wait in `.todayd/conflicts/`.
    #[serde(default)]
    pub merged: Vec<String>,
    /// Files deleted here because they were deleted on the pod.
    #[serde(default)]
    pub removed: Vec<String>,
    /// Files deleted on the pod because they were deleted here.
    #[serde(default)]
    pub removed_on_pod: Vec<String>,
    /// The folder this sync's backups went to, if it made any.
    pub backup: Option<String>,
    /// Files not synced this time, with why.
    pub held: Vec<Held>,
    /// Why the sync stopped, if it did.
    pub error: Option<String>,
    /// It stopped because the pod couldn't be reached (or a private pod
    /// was asleep): what the app says of that is the live link's to say,
    /// once the pod has been out of reach a while (`pod.rs`, `OFFLINE_AFTER`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreached: bool,
    /// It stopped because the pod refused this device's token: its access
    /// was removed, and only pairing again mends it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
    /// Attachments new to this device left for the next sync (`Options::later`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub later: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Held {
    pub path: String,
    pub reason: String,
}

/// The key of the journal at `root`: its id, or failing that a short hash
/// of its path: a journal got from a pod has no id in its folder until its
/// first sync brings `.todayd.json`, and `settle` then moves its files to
/// the id. Names its state file, bases and backups.
pub fn key(root: &Path) -> String {
    settings::identity(root).map_or_else(|| path_key(root), |identity| identity.id)
}

/// The key of a folder without an id, from its path.
pub fn path_key(root: &Path) -> String {
    super::sha256_hex(root.to_string_lossy().as_bytes())[..16].to_owned()
}

fn path(dir: &Path, key: &str) -> PathBuf {
    dir.join("sync").join(format!("{key}.json"))
}

/// Where a sync's backups go: one folder per sync, named by its time.
pub fn backups(dir: &Path, key: &str) -> PathBuf {
    dir.join("sync").join("backups").join(key)
}

/// Where this device keeps its copy of each text file as last synced, by
/// hash: the base to merge from when the pod's history no longer has it
/// (SYNC-7, `sync::keep_bases`).
pub fn bases(dir: &Path, key: &str) -> PathBuf {
    dir.join("sync").join("bases").join(key)
}

/// The folder of this device's own things for one journal, outside it:
/// the tools' secrets (`secrets.json`), per journal since the journals
/// epic, as on the pod.
pub fn journal_dir(dir: &Path, key: &str) -> PathBuf {
    dir.join("journals").join(key)
}

/// The key of the journal at `root`, after moving its state, bases,
/// backups and folder (`journal_dir`) from its path's key to its id if it
/// has gained one (the first sync after its pod gave it one, after it was
/// connected, or put on a pod).
pub fn settle(dir: &Path, root: &Path) -> io::Result<String> {
    let key = key(root);
    let old = path_key(root);
    if key != old {
        move_key(dir, &old, &key)?;
    }
    Ok(key)
}

/// Moves what is kept under the key `old` (`settle`'s list) to `key`;
/// what is already there stays.
pub(crate) fn move_key(dir: &Path, old: &str, key: &str) -> io::Result<()> {
    let moves = [
        (bases(dir, old), bases(dir, key)),
        (backups(dir, old), backups(dir, key)),
        (journal_dir(dir, old), journal_dir(dir, key)),
        // Last: while it is at the old key, a failed move is tried again.
        (path(dir, old), path(dir, key)),
    ];
    for (from, to) in moves {
        if from.exists() && !to.exists() {
            fs::create_dir_all(to.parent().expect("has a parent"))?;
            fs::rename(from, to)?;
        }
    }
    Ok(())
}

/// Saves the state of a sync of the journal at `root` that began under the
/// key `was`. The journal may have gained its id meanwhile, and its files
/// been moved to it by whoever asked for them (`settle`): what the sync
/// wrote under the old key joins them, and nothing stays there. A second
/// state left at the old key outlived the journal, and its pod couldn't be
/// left for it (2026-12-25).
pub fn finish(dir: &Path, was: &str, root: &Path, state: &State) -> io::Result<()> {
    let key = key(root);
    if key == was {
        return save(dir, &key, state);
    }
    for of in [bases, backups, journal_dir] {
        gather(&of(dir, was), &of(dir, &key))?;
    }
    save(dir, &key, state)?;
    match fs::remove_file(path(dir, was)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Moves what is in the folder `from` into `to`, over what is there, and
/// takes `from` away; nothing with no such folder.
fn gather(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            gather(&entry.path(), &target)?;
        } else {
            fs::rename(entry.path(), target)?;
        }
    }
    fs::remove_dir(from)
}

/// Whether `state`, found by the key of the journal at `root`, is that
/// folder's. Not when another folder, still there, is the same journal
/// (a copy of it on this computer): the two would share one record of
/// what was synced, and a file missing from one would be taken as
/// deleted. A folder moved leaves nothing at its old path, so it keeps
/// its state.
pub fn belongs(state: &State, root: &Path) -> bool {
    let other = Path::new(&state.journal);
    if state.journal.is_empty() || other == root {
        return true;
    }
    let id = |at: &Path| settings::identity(at).map(|identity| identity.id);
    id(other).is_none() || id(other) != id(root)
}

/// The state of the journal keyed `key`; `None` if it isn't connected (or
/// the file can't be read: connecting again starts it afresh).
pub fn load(dir: &Path, key: &str) -> Option<State> {
    serde_json::from_str(&fs::read_to_string(path(dir, key)).ok()?).ok()
}

pub fn save(dir: &Path, key: &str, state: &State) -> io::Result<()> {
    let path = path(dir, key);
    fs::create_dir_all(path.parent().expect("has a parent"))?;
    let text = serde_json::to_string_pretty(state).map_err(io::Error::other)?;
    journal::atomic_write(&path, text.as_bytes())
}

/// Every journal's state in `dir`, by key.
pub fn all(dir: &Path) -> Vec<(String, State)> {
    let Ok(entries) = fs::read_dir(dir.join("sync")) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let key = e.file_name().to_str()?.strip_suffix(".json")?.to_owned();
            Some((key.clone(), load(dir, &key)?))
        })
        .collect()
}

/// Forgets the connection and the bases kept. Backups are kept.
pub fn remove(dir: &Path, key: &str) -> io::Result<()> {
    match fs::remove_dir_all(bases(dir, key)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match fs::remove_file(path(dir, key)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Files a folder holds that are worth nothing and go with it: what file
/// managers leave (macOS, Windows, KDE), and the app's own temp files of a
/// write cut short (`journal::atomic_write`). Never counted as a journal's.
fn worthless(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".directory") || (name.starts_with('.') && name.ends_with(".todayd-tmp"))
}

/// Every file in the journal at `root` but folders and worthless ones,
/// by path relative to it, sorted, with its metadata (symlinks not
/// followed).
fn files(root: &Path) -> io::Result<Vec<(String, fs::Metadata)>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, fs::Metadata)>) -> io::Result<()> {
        let mut items: Vec<_> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
        items.sort_by_key(|item| item.file_name());
        for item in items {
            let name = item.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let meta = fs::symlink_metadata(item.path())?;
            if meta.is_dir() {
                walk(&item.path(), &path, out)?;
            } else if !worthless(&name) {
                out.push((path, meta));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, "", &mut out)?;
    Ok(out)
}

/// Whether the file at `path` (relative to its journal) is one that syncs.
fn syncs(path: &str, meta: &fs::Metadata) -> bool {
    meta.is_file() && super::paths::check(path).is_ok()
}

/// What in the journal at `root` the pod doesn't have as of `state`'s
/// last sync, by path relative to the journal: a file that doesn't sync
/// (another kind of file, a symlink, a hidden one), or a synced one
/// changed since or never sent. Empty: the folder can go, the pod has all
/// of it (pods-and-journals, PJ-9). Folders themselves, and worthless
/// files, don't count.
pub fn not_on_pod(root: &Path, state: &State) -> io::Result<Vec<String>> {
    Ok(files(root)?
        .into_iter()
        .filter(|(path, meta)| !(syncs(path, meta) && state.files.get(path).is_some_and(|f| f.size == meta.len() && f.mtime == super::paths::mtime_ms(meta))))
        .map(|(path, _)| path)
        .collect())
}

/// The files in the journal at `root` that never sync, whatever is sent:
/// they stay on this device only (said on a pod journal's Sync row).
pub fn never_sync(root: &Path) -> io::Result<Vec<String>> {
    Ok(files(root)?.into_iter().filter(|(path, meta)| !syncs(path, meta)).map(|(path, _)| path).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_sync_that_ends_after_its_journals_files_moved_leaves_nothing_at_the_old_key() {
        let (config, at) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let (dir, root) = (config.path(), at.path());
        let was = key(root);
        save(dir, &was, &State { pod: "p_1".into(), ..State::default() }).unwrap();
        // The sync brings the journal's id, and someone asks for its connection before the sync ends.
        settings::set_identity(root, &settings::Identity { id: "j_1111111111111111".into(), name: "Garden".into() }).unwrap();
        fs::create_dir_all(bases(dir, &was)).unwrap();
        fs::write(bases(dir, &was).join("aa"), "one").unwrap();
        assert_eq!(settle(dir, root).unwrap(), "j_1111111111111111");
        fs::create_dir_all(bases(dir, &was)).unwrap();
        fs::write(bases(dir, &was).join("bb"), "two").unwrap();
        finish(dir, &was, root, &State { pod: "p_1".into(), rev: 7, ..State::default() }).unwrap();
        let all = all(dir);
        assert_eq!(all.iter().map(|(k, s)| (k.as_str(), s.rev)).collect::<Vec<_>>(), [("j_1111111111111111", 7)]);
        let kept = bases(dir, "j_1111111111111111");
        assert!(kept.join("aa").exists() && kept.join("bb").exists() && !bases(dir, &was).exists());
    }

    #[test]
    fn saved_loaded_and_removed_per_journal() {
        let dir = TempDir::new().unwrap();
        let (a, b) = (Path::new("/home/me/My Journal"), Path::new("/home/me/Other"));
        assert_eq!((key(a), key(b)), (path_key(a), path_key(b)));
        assert_ne!(key(a), key(b));
        assert!(load(dir.path(), &key(a)).is_none());
        let state = State { pod: "p_1".into(), ..State::default() };
        save(dir.path(), &key(a), &state).unwrap();
        assert_eq!(load(dir.path(), &key(a)).unwrap().pod, "p_1");
        assert!(load(dir.path(), &key(b)).is_none());
        assert_eq!(all(dir.path()).len(), 1);
        remove(dir.path(), &key(a)).unwrap();
        assert!(load(dir.path(), &key(a)).is_none());
        remove(dir.path(), &key(a)).unwrap();
    }

    #[test]
    fn a_journal_given_an_id_takes_its_state_bases_and_backups_along() {
        let (dir, journal) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let root = journal.path();
        let old = path_key(root);
        save(dir.path(), &old, &State { pod: "p_1".into(), ..State::default() }).unwrap();
        fs::create_dir_all(bases(dir.path(), &old)).unwrap();
        fs::write(bases(dir.path(), &old).join("abc"), "base").unwrap();
        fs::create_dir_all(backups(dir.path(), &old).join("2026-10-25_120000")).unwrap();
        fs::create_dir_all(journal_dir(dir.path(), &old)).unwrap();
        fs::write(journal_dir(dir.path(), &old).join("secrets.json"), "{}").unwrap();
        assert_eq!(settle(dir.path(), root).unwrap(), old, "no id yet: nothing moves");

        let id = "j_0123456789abcdef";
        settings::set_identity(root, &settings::Identity { id: id.into(), name: "Journal".into() }).unwrap();
        assert_eq!(settle(dir.path(), root).unwrap(), id);
        assert_eq!(load(dir.path(), id).unwrap().pod, "p_1");
        assert_eq!(fs::read_to_string(bases(dir.path(), id).join("abc")).unwrap(), "base");
        assert!(backups(dir.path(), id).join("2026-10-25_120000").is_dir());
        assert!(journal_dir(dir.path(), id).join("secrets.json").is_file());
        assert!(load(dir.path(), &old).is_none() && !bases(dir.path(), &old).exists());
        // Once moved, it stays; and a moved folder finds it by its id.
        assert_eq!(settle(dir.path(), root).unwrap(), id);
        let moved = TempDir::new().unwrap();
        settings::set_identity(moved.path(), &settings::Identity { id: id.into(), name: "Journal".into() }).unwrap();
        assert_eq!(key(moved.path()), id);
    }

    #[test]
    fn a_second_folder_of_the_same_journal_doesnt_take_the_firsts_state() {
        let (first, copy, moved) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
        let identity = settings::Identity { id: "j_0123456789abcdef".into(), name: "J".into() };
        for t in [&first, &copy, &moved] {
            settings::set_identity(t.path(), &identity).unwrap();
        }
        let state = State { journal: first.path().to_string_lossy().into_owned(), ..State::default() };
        assert!(belongs(&state, first.path()));
        assert!(!belongs(&state, copy.path()), "the first folder is still there");
        // The first folder moved away: the state follows the journal.
        let gone = State { journal: "/nowhere/J".into(), ..State::default() };
        assert!(belongs(&gone, moved.path()));
    }

    #[test]
    fn a_folder_can_go_only_when_the_pod_has_all_of_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        fs::write(root.join("2026-11-20.md"), "a day").unwrap();
        fs::create_dir_all(root.join("attachments")).unwrap();
        fs::write(root.join("attachments/a.png"), "png").unwrap();
        let synced = |path: &str| {
            let meta = fs::metadata(root.join(path)).unwrap();
            (path.to_owned(), Synced { rev: 1, sha256: String::new(), size: meta.len(), mtime: super::super::paths::mtime_ms(&meta) })
        };
        let mut state = State { files: [synced("2026-11-20.md"), synced("attachments/a.png")].into(), ..State::default() };
        assert!(not_on_pod(root, &state).unwrap().is_empty());

        // A note that isn't a day, a hidden file, and a day written since.
        fs::write(root.join("welcome.md"), "hi").unwrap();
        fs::write(root.join(".notes"), "x").unwrap();
        fs::write(root.join("2026-11-21.md"), "new").unwrap();
        assert_eq!(not_on_pod(root, &state).unwrap(), [".notes", "2026-11-21.md", "welcome.md"]);
        state.files.insert("2026-11-21.md".into(), synced("2026-11-21.md").1);
        fs::remove_file(root.join("welcome.md")).unwrap();
        fs::remove_file(root.join(".notes")).unwrap();
        assert!(not_on_pod(root, &state).unwrap().is_empty());
        // What file managers and a cut-short write leave doesn't count.
        fs::write(root.join(".DS_Store"), "x").unwrap();
        fs::create_dir_all(root.join("attachments/sub")).unwrap();
        fs::write(root.join("attachments/sub/Thumbs.db"), "x").unwrap();
        fs::write(root.join(".2026-11-20.md.todayd-tmp"), "x").unwrap();
        assert!(not_on_pod(root, &state).unwrap().is_empty());
        fs::write(root.join("welcome.md"), "hi").unwrap();
        fs::create_dir_all(root.join("daily")).unwrap();
        fs::write(root.join("daily/2026-10-12.md"), "a day in a subfolder").unwrap();
        assert_eq!(never_sync(root).unwrap(), ["daily/2026-10-12.md", "welcome.md"]);
        fs::remove_dir_all(root.join("daily")).unwrap();
        fs::remove_file(root.join("welcome.md")).unwrap();
        // Changed after the sync.
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(root.join("2026-11-20.md"), "a longer day").unwrap();
        assert_eq!(not_on_pod(root, &state).unwrap(), ["2026-11-20.md"]);
    }
}
