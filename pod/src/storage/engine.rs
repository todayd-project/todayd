//! One sync between a journal on the pod and its storage (STOR-1). The pod
//! plays the device's part in core `sync::plan`: its journal is "here", the
//! storage "there" (the plan's "pod"), and `State` holds each file as last
//! synced. The differences from a device:
//!
//! - Storage can't merge, so the pod does: a day changed on both sides is
//!   merged into the pod's journal (`Store::merge_in`, conflicts and all) and
//!   the result written to the storage. The base is the pod's own copy of
//!   the file as last synced with the storage, in `bases/`.
//! - A file not mergeable and changed on both sides takes the storage's
//!   copy; the pod's history keeps the one it replaced, so no backup.
//! - Storage keeps no record of deletions: a file synced before and gone
//!   from the storage was deleted there. A storage with no files at all,
//!   though files were synced to it, is taken as a mistake (the wrong
//!   folder, a volume not mounted): nothing is synced.
//! - A storage holding another journal (its `.todayd.json` has another
//!   id) is a mistake too: nothing is synced, so two journals never mix.
//! - The storage's changes go into the store like a device's, so devices
//!   hear of them at once. `push: false` only takes changes in: the pod's
//!   own changes wait for their quiet time (server.rs).
//!
//! Every change the storage refuses because it moved on is planned again
//! from a new snapshot, a few times at most.

use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
};

use todayd_core::{
    journal, merge, settings,
    sync::{
        plan::{self, Action},
        sha256_hex,
    },
};

use super::{Batch, Change, Held, State, Storage, Summary, Synced, Version};
use crate::store::{Expect, Put, Store};

/// Who changed a file, for the conflicts a merge leaves.
pub const WRITER: &str = "storage";

const PASSES: usize = 3;
const CHANGED_DURING_SYNC: &str = "Changed during the sync; tried again at the next one";
const CHANGED_THERE: &str = "Changed in the storage during the sync; tried again at the next one";
const EMPTIED: &str = "The storage has no files, though files were synced to it: nothing was synced. Check that it is the right place, and that it is mounted";
const EMPTY_POD: &str = "Deleted on the pod, but the pod's copy of the journal is empty, so nothing was deleted in the storage";
const OTHER_JOURNAL: &str = "These settings are another journal's, or have lost this journal's id";

/// Why a sync or a check stops when the storage holds the journal `other`
/// (named `name` there) and not this one, `id`: with what to change in the
/// repo (the developer, 2026-11-21: My Journal, moved to a new pod as a
/// local copy, had a new id, and its repo still named the old one).
/// `check`: said by Check, which is pressed again after; a sync tries
/// again by itself.
pub fn another_journal(other: &str, name: Option<&str>, id: &str, check: bool) -> String {
    let which = match name {
        Some(name) => format!("another journal, \u{201c}{name}\u{201d} (id {other}), most often an earlier copy of this one"),
        None => format!("another journal (id {other})"),
    };
    format!(
        "This repo holds {which}, so nothing was written to it. To use it for this journal, change \"id\" in the repo's .todayd.json to {id}{}. Or use an empty repo instead",
        if check { ", then press Check" } else { "" }
    )
}

/// Syncs the journal in `store`, whose id is `id`, with `storage`, updating
/// `state` (the caller saves it). `bases` is where the pod keeps its copy of
/// each text file as last synced with the storage. With `push` false, only
/// the storage's changes are taken in.
pub fn sync(store: &Store, id: &str, storage: &dyn Storage, state: &mut State, bases: &Path, push: bool) -> Summary {
    let time = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let mut summary = Summary { time: time.clone(), ..Summary::default() };
    let mut result = Ok(true);
    for pass in 1..=PASSES {
        let last = pass == PASSES;
        result = run(store, id, storage, state, bases, push, last, &mut summary);
        if !matches!(result, Ok(true)) {
            break;
        }
    }
    match result {
        Ok(_) => {
            state.reached = Some(time.clone());
            state.failing_since = None;
        }
        Err(e) => {
            summary.error = Some(e.to_string());
            state.failing_since.get_or_insert(time);
        }
    }
    // Best effort: without its copy, a merge takes the storage's copy.
    let _ = prune_bases(state, bases);
    if summary.did_something() || summary.error.is_some() || !summary.held.is_empty() || state.last.is_none() {
        state.last = Some(summary.clone());
    }
    summary
}

/// What a change sent to the storage was.
enum Sent {
    Upload,
    Merged,
    Delete,
}

/// One pass; `true` if the storage refused a change because it moved on,
/// so another pass is worth it. On the `last` pass such changes are held.
#[allow(clippy::too_many_arguments)]
fn run(store: &Store, id: &str, storage: &dyn Storage, state: &mut State, bases: &Path, push: bool, last: bool, summary: &mut Summary) -> io::Result<bool> {
    let snapshot = storage.snapshot()?;
    if snapshot.files.is_empty() && snapshot.unreadable.is_empty() && !state.files.is_empty() {
        return Err(io::Error::other(EMPTIED));
    }
    // Read again only when it changed since it was synced.
    if let Some(stored) = snapshot.files.get(settings::FILE_NAME)
        && state.files.get(settings::FILE_NAME).is_none_or(|s| s.version != stored.version)
        && let bytes = storage.read(settings::FILE_NAME, &stored.version)?
        && let Some(other) = settings::id_in(&bytes)
        && other != id
    {
        return Err(io::Error::other(another_journal(&other, settings::name_in(&bytes).as_deref(), id, false)));
    }
    let listing = store.list()?;
    let pod: BTreeMap<&str, (u64, &str)> =
        // The prompts log stays out of the storage (CRED-8).
        listing.files.iter().filter(|f| !f.deleted && !f.path.starts_with(todayd_core::sync::paths::PROMPTS)).map(|f| (f.path.as_str(), (f.rev, f.sha256.as_str()))).collect();
    let local: BTreeMap<String, String> = pod.iter().map(|(path, (_, sha256))| ((*path).to_owned(), (*sha256).to_owned())).collect();

    let mut remote = BTreeMap::new();
    for (path, stored) in &snapshot.files {
        let sha256 = match (&stored.sha256, state.files.get(path)) {
            (Some(sha256), _) => sha256.clone(),
            (None, Some(synced)) if synced.version == stored.version => synced.sha256.clone(),
            (None, _) => sha256_hex(&storage.read(path, &stored.version)?),
        };
        remote.insert(path.clone(), plan::Remote { rev: stored.version.clone(), sha256, deleted: false });
    }
    // Gone from the storage since it was synced: deleted there.
    for (path, synced) in &state.files {
        if !snapshot.files.contains_key(path) && !snapshot.unreadable.contains_key(path) {
            remote.insert(path.clone(), plan::Remote { rev: synced.version.clone(), sha256: synced.sha256.clone(), deleted: true });
        }
    }
    let base: BTreeMap<String, plan::Base<Version>> =
        state.files.iter().map(|(path, s)| (path.clone(), plan::Base { rev: s.version.clone(), sha256: s.sha256.clone() })).collect();
    let rev_of = |path: &str| pod.get(path).map(|(rev, _)| *rev);

    let mut batch = Batch::default();
    let mut sending: BTreeMap<String, (String, Sent)> = BTreeMap::new();
    for action in plan::plan(&local, &base, &remote) {
        if let Some(e) = snapshot.unreadable.get(action.path()) {
            summary.held.push(Held { path: action.path().to_owned(), reason: format!("Could not read it in the storage: {e}") });
            continue;
        }
        match action {
            Action::Record { path, rev, sha256 } => {
                state.files.insert(path, Synced { version: rev, sha256 });
            }
            Action::Forget { path } => {
                state.files.remove(&path);
            }
            Action::Hold { path, reason } => {
                let reason = if reason == plan::EMPTY_JOURNAL { EMPTY_POD } else { reason };
                summary.held.push(Held { path, reason: reason.to_owned() });
            }
            Action::Upload { path, base, sha256 } => {
                if !push {
                    continue;
                }
                let Some((bytes, _)) = store.read(&path)?.filter(|(bytes, _)| sha256_hex(bytes) == sha256) else {
                    summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
                    continue;
                };
                keep_base(bases, &path, &sha256, &bytes);
                batch.changes.push(Change::Put { path: path.clone(), bytes, expect: base });
                sending.insert(path, (sha256, Sent::Upload));
            }
            Action::Download { path, rev, sha256, local, backup } => {
                let bytes = storage.read(&path, &rev)?;
                if sha256_hex(&bytes) != sha256 {
                    summary.held.push(Held { path, reason: CHANGED_THERE.into() });
                    continue;
                }
                if let Some(reason) = refuse(&path, &bytes, id) {
                    summary.held.push(Held { path, reason: reason.into() });
                    continue;
                }
                let expect = match (&local, rev_of(&path)) {
                    (Some(_), Some(at)) => Expect::Rev(at),
                    _ => Expect::New,
                };
                match store.put_mine(&path, &bytes, expect, None, WRITER)? {
                    Put::Stored(_) => {
                        keep_base(bases, &path, &sha256, &bytes);
                        state.files.insert(path.clone(), Synced { version: rev, sha256 });
                        if backup {
                            summary.overwritten.push(path.clone());
                        }
                        summary.received.push(path);
                    }
                    Put::Moved(_) | Put::Merged(_) | Put::BaseMissing(_) => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                }
            }
            Action::Merge { path, base, base_sha256, sha256, rev, pod_sha256 } => {
                // Here `sha256` is the pod's copy, `rev` and `pod_sha256`
                // the storage's.
                let theirs = storage.read(&path, &rev)?;
                if sha256_hex(&theirs) != pod_sha256 {
                    summary.held.push(Held { path, reason: CHANGED_THERE.into() });
                    continue;
                }
                let base_bytes = match base {
                    None => Some(Vec::new()),
                    Some(_) => fs::read(bases.join(&base_sha256)).ok().filter(|b| sha256_hex(b) == base_sha256),
                };
                let Some(base_bytes) = base_bytes else {
                    // No base to merge from: the storage's copy, the pod's
                    // kept in its history.
                    match store.put_mine(&path, &theirs, Expect::Rev(rev_of(&path).unwrap_or(0)), None, WRITER)? {
                        Put::Stored(_) => {
                            keep_base(bases, &path, &pod_sha256, &theirs);
                            state.files.insert(path.clone(), Synced { version: rev, sha256: pod_sha256 });
                            summary.overwritten.push(path.clone());
                            summary.received.push(path);
                        }
                        _ => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                    }
                    continue;
                };
                let Some((_, merged)) = store.merge_in(&path, &theirs, &base_bytes, &sha256, WRITER)? else {
                    summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
                    continue;
                };
                // The storage's copy is in the pod's now: the base from here
                // on, until the merged copy is written there too.
                keep_base(bases, &path, &pod_sha256, &theirs);
                state.files.insert(path.clone(), Synced { version: rev.clone(), sha256: pod_sha256 });
                summary.merged.push(path.clone());
                let merged_sha256 = sha256_hex(&merged);
                if push && merged != theirs {
                    keep_base(bases, &path, &merged_sha256, &merged);
                    batch.changes.push(Change::Put { path: path.clone(), bytes: merged, expect: Some(rev) });
                    sending.insert(path, (merged_sha256, Sent::Merged));
                }
            }
            Action::DeleteHere { path, local } => {
                let deleted = match rev_of(&path) {
                    Some(at) if pod.get(path.as_str()).is_some_and(|(_, sha256)| *sha256 == local) => store.delete(&path, at, WRITER)?,
                    _ => Put::Moved(None),
                };
                match deleted {
                    Put::Stored(_) => {
                        state.files.remove(&path);
                        summary.removed.push(path);
                    }
                    _ => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                }
            }
            Action::DeleteOnPod { path, base } => {
                if !push {
                    continue;
                }
                batch.changes.push(Change::Delete { path: path.clone(), expect: base });
                sending.insert(path, (String::new(), Sent::Delete));
            }
        }
    }
    if batch.changes.is_empty() {
        return Ok(false);
    }
    for change in &batch.changes {
        batch.writers.insert(change.path().to_owned(), store.writer(change.path())?);
    }
    let written = storage.write(batch)?;
    for (path, version) in written.done {
        let Some((sha256, sent)) = sending.remove(&path) else { continue };
        match (version, sent) {
            (Some(version), sent) => {
                state.files.insert(path.clone(), Synced { version, sha256 });
                if matches!(sent, Sent::Upload) {
                    summary.sent.push(path);
                }
            }
            (None, _) => {
                state.files.remove(&path);
                summary.removed_there.push(path);
            }
        }
    }
    summary.held.extend(written.failed.into_iter().map(|(path, reason)| Held { path, reason }));
    if last {
        summary.held.extend(written.refused.iter().map(|path| Held { path: path.clone(), reason: CHANGED_THERE.into() }));
    }
    Ok(!written.refused.is_empty())
}

/// Why the storage's copy of `path` can't come into the journal `id`.
fn refuse(path: &str, bytes: &[u8], id: &str) -> Option<&'static str> {
    // The journal's id is its own for good, as for devices (server.rs).
    (path == settings::FILE_NAME && settings::id_in(bytes).as_deref() != Some(id)).then_some(OTHER_JOURNAL)
}

/// Keeps `bytes`, with hash `sha256`, as a base for `path` if it is a text
/// file that merges. Best effort: without it, a merge takes the storage's
/// copy.
fn keep_base(bases: &Path, path: &str, sha256: &str, bytes: &[u8]) {
    let copy = bases.join(sha256);
    if merge::can_merge(path) && !copy.exists() {
        let _ = fs::create_dir_all(bases).and_then(|()| journal::atomic_write(&copy, bytes));
    }
}

/// Removes the bases no file needs any more: each text file's copy as last
/// synced stays, and those of changes on their way.
fn prune_bases(state: &State, bases: &Path) -> io::Result<()> {
    let wanted: std::collections::BTreeSet<&str> =
        state.files.iter().filter(|(path, _)| merge::can_merge(path)).map(|(_, s)| s.sha256.as_str()).collect();
    let entries = match fs::read_dir(bases) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_none_or(|name| !wanted.contains(name)) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Snapshot, Written, folder::Folder};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;

    const ID: &str = "j_0123456789abcdef";
    const DAY: &str = "2026-10-28.md";

    struct Fixture {
        pod: TempDir,
        _data: TempDir,
        folder: TempDir,
        bases: TempDir,
        store: Store,
        storage: Folder,
        state: State,
    }

    fn fixture() -> Fixture {
        let dir = || TempDir::new().unwrap();
        let (pod, data, folder, bases) = (dir(), dir(), dir(), dir());
        let store = Store::new(pod.path(), data.path());
        let storage = Folder::new(folder.path());
        Fixture { pod, _data: data, folder, bases, store, storage, state: State::default() }
    }

    impl Fixture {
        fn sync(&mut self, push: bool) -> Summary {
            let summary = sync(&self.store, ID, &self.storage, &mut self.state, self.bases.path(), push);
            assert_eq!(summary.error, None);
            summary
        }

        fn on_pod(&self, path: &str, text: &str) {
            let expect = match self.store.read(path).unwrap() {
                Some((_, rev)) => Expect::Rev(rev),
                None => Expect::New,
            };
            assert!(matches!(self.store.put(path, text.as_bytes(), expect, None, "desk").unwrap(), Put::Stored(_)));
        }

        fn in_folder(&self, path: &str, text: &str) {
            let full = self.folder.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }

        fn pod(&self, path: &str) -> Option<String> {
            self.store.read(path).unwrap().map(|(bytes, _)| String::from_utf8(bytes).unwrap())
        }

        fn folder(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.folder.path().join(path)).ok()
        }
    }

    fn day(entries: &[(&str, &str)]) -> String {
        entries.iter().map(|(time, text)| format!("<!-- entry {time} -->\n{text}\n")).collect()
    }

    #[test]
    fn a_commit_message_names_the_files_and_devices() {
        use crate::storage::message;
        let one = [("2026-10-28.md".to_owned(), Some("desk".to_owned()))];
        assert_eq!(message(&one), "2026-10-28.md (desk)");
        let many = [("2026-10-28.md".to_owned(), Some("laptop".to_owned())), ("2026-10-27.md".to_owned(), None), ("a".to_owned(), Some("desk".to_owned()))];
        assert_eq!(message(&many), "3 files from desk, laptop\n\n2026-10-28.md (laptop)\n2026-10-27.md\na (desk)");
    }

    #[test]
    fn the_journal_is_copied_and_then_nothing_happens() {
        let mut f = fixture();
        f.on_pod(DAY, "hello\n");
        f.on_pod("attachments/2026-10-28/a.png", "png");
        let summary = f.sync(true);
        assert_eq!(summary.sent, ["2026-10-28.md", "attachments/2026-10-28/a.png"]);
        assert_eq!(f.folder(DAY).as_deref(), Some("hello\n"));
        assert_eq!(f.folder("attachments/2026-10-28/a.png").as_deref(), Some("png"));
        assert!(!f.sync(true).did_something());
        // The pod's copy of the day, to merge from.
        assert!(f.bases.path().join(sha256_hex(b"hello\n")).exists());
    }

    #[test]
    fn a_change_in_the_storage_comes_in_even_without_push() {
        let mut f = fixture();
        f.on_pod(DAY, "hello\n");
        f.sync(true);
        f.in_folder(DAY, "edited elsewhere\n");
        f.in_folder("2026-10-27.md", "new there\n");
        let summary = f.sync(false);
        assert_eq!(summary.received, ["2026-10-27.md", DAY]);
        assert_eq!(f.pod(DAY).as_deref(), Some("edited elsewhere\n"));
        // The pod's own change waits for a push.
        f.on_pod(DAY, "edited on the pod\n");
        assert!(!f.sync(false).did_something());
        assert_eq!(f.folder(DAY).as_deref(), Some("edited elsewhere\n"));
        assert_eq!(f.sync(true).sent, [DAY]);
        assert_eq!(f.folder(DAY).as_deref(), Some("edited on the pod\n"));
    }

    #[test]
    fn a_day_changed_on_both_sides_is_merged_and_written_to_both() {
        let mut f = fixture();
        f.on_pod(DAY, &day(&[("09:00", "start")]));
        f.sync(true);
        f.on_pod(DAY, &day(&[("09:00", "start"), ("10:00", "on the pod")]));
        f.in_folder(DAY, &day(&[("09:00", "start"), ("09:30", "in the folder")]));
        let summary = f.sync(true);
        assert_eq!(summary.merged, [DAY]);
        let merged = f.pod(DAY).unwrap();
        assert!(merged.contains("on the pod") && merged.contains("in the folder"), "{merged}");
        assert_eq!(f.folder(DAY).unwrap(), merged);
        assert!(!f.sync(true).did_something());
    }

    #[test]
    fn lines_both_changed_become_a_conflict() {
        let mut f = fixture();
        f.on_pod(DAY, &day(&[("09:00", "start")]));
        f.sync(true);
        f.on_pod(DAY, &day(&[("09:00", "pod's words")]));
        f.in_folder(DAY, &day(&[("09:00", "folder's words")]));
        assert_eq!(f.sync(true).merged, [DAY]);
        let pending = merge::pending(f.pod.path(), DAY).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].1.device, WRITER);
        // The conflict goes to the storage with the next sync.
        assert!(f.sync(true).sent.iter().any(|p| p.starts_with(merge::CONFLICTS)));
    }

    #[test]
    fn a_day_both_made_before_syncing_is_merged_from_nothing() {
        let mut f = fixture();
        f.on_pod(DAY, &day(&[("09:00", "pod")]));
        f.in_folder(DAY, &day(&[("08:00", "folder")]));
        assert_eq!(f.sync(true).merged, [DAY]);
        let merged = f.pod(DAY).unwrap();
        assert!(merged.contains("pod") && merged.contains("folder"), "{merged}");
    }

    #[test]
    fn a_file_that_cant_merge_takes_the_storages_copy() {
        let mut f = fixture();
        let settings = |extra: &str| format!("{{\"id\": \"{ID}\", \"name\": \"J\"{extra}}}");
        f.on_pod(".todayd.json", &settings(""));
        f.sync(true);
        f.on_pod(".todayd.json", &settings(", \"day_start\": 4"));
        f.in_folder(".todayd.json", &settings(", \"day_start\": 5"));
        let summary = f.sync(true);
        assert_eq!(summary.overwritten, [".todayd.json"]);
        assert!(f.pod(".todayd.json").unwrap().contains('5'));
    }

    #[test]
    fn a_storage_holding_another_journal_syncs_nothing() {
        let mut f = fixture();
        f.on_pod("2026-10-27.md", "the pod's\n");
        f.in_folder(".todayd.json", "{\"id\": \"j_ffffffffffffffff\", \"name\": \"Other\"}");
        f.in_folder(DAY, "a day\n");
        let summary = sync(&f.store, ID, &f.storage, &mut f.state, f.bases.path(), true);
        let said = summary.error.clone().unwrap();
        assert_eq!(said, another_journal("j_ffffffffffffffff", Some("Other"), ID, false));
        assert!(said.contains("\u{201c}Other\u{201d} (id j_ffffffffffffffff)") && said.contains(&format!("change \"id\" in the repo's .todayd.json to {ID}")), "{said}");
        assert!(!summary.did_something());
        assert_eq!((f.pod(DAY), f.pod(".todayd.json")), (None, None));
    }

    #[test]
    fn settings_that_lost_the_id_are_held() {
        let mut f = fixture();
        f.in_folder(".todayd.json", "{\"name\": \"Other\"}");
        f.in_folder(DAY, "a day\n");
        let summary = f.sync(true);
        assert_eq!(summary.received, [DAY]);
        assert_eq!(summary.held.len(), 1);
        assert_eq!(summary.held[0].reason, OTHER_JOURNAL);
        assert_eq!(f.pod(".todayd.json"), None);
    }

    #[test]
    fn deletions_go_both_ways_and_a_change_outlives_one() {
        let mut f = fixture();
        for path in [DAY, "2026-10-27.md", "2026-10-26.md", "2026-10-25.md"] {
            f.on_pod(path, path);
        }
        f.sync(true);
        // Deleted in the folder: deleted on the pod.
        fs::remove_file(f.folder.path().join(DAY)).unwrap();
        assert_eq!(f.sync(false).removed, [DAY]);
        assert_eq!(f.pod(DAY), None);
        // Deleted on the pod: deleted in the folder, with a push.
        let rev = f.store.read("2026-10-27.md").unwrap().unwrap().1;
        f.store.delete("2026-10-27.md", rev, "desk").unwrap();
        assert!(!f.sync(false).did_something());
        assert_eq!(f.sync(true).removed_there, ["2026-10-27.md"]);
        assert_eq!(f.folder("2026-10-27.md"), None);
        // Deleted in the folder, changed on the pod: sent again.
        fs::remove_file(f.folder.path().join("2026-10-26.md")).unwrap();
        f.on_pod("2026-10-26.md", "changed");
        assert_eq!(f.sync(true).sent, ["2026-10-26.md"]);
        assert_eq!(f.folder("2026-10-26.md").as_deref(), Some("changed"));
        // Deleted on the pod, changed in the folder: comes back.
        let rev = f.store.read("2026-10-25.md").unwrap().unwrap().1;
        f.store.delete("2026-10-25.md", rev, "desk").unwrap();
        f.in_folder("2026-10-25.md", "changed there");
        assert_eq!(f.sync(true).received, ["2026-10-25.md"]);
        assert_eq!(f.pod("2026-10-25.md").as_deref(), Some("changed there"));
    }

    #[test]
    fn an_emptied_storage_deletes_nothing() {
        let mut f = fixture();
        f.on_pod(DAY, "hello");
        f.sync(true);
        fs::remove_file(f.folder.path().join(DAY)).unwrap();
        let summary = sync(&f.store, ID, &f.storage, &mut f.state, f.bases.path(), true);
        assert_eq!(summary.error.as_deref(), Some(EMPTIED));
        assert!(f.state.failing_since.is_some());
        assert_eq!(f.pod(DAY).as_deref(), Some("hello"));
        // Nor does a folder that isn't there.
        let gone = Folder::new(&f.folder.path().join("unmounted"));
        let summary = sync(&f.store, ID, &gone, &mut f.state, f.bases.path(), true);
        assert!(summary.error.unwrap().contains("isn't there"));
        assert_eq!(f.pod(DAY).as_deref(), Some("hello"));
    }

    /// A folder that changes a file just before the first write, as another
    /// writer would.
    struct Racing {
        folder: Folder,
        root: std::path::PathBuf,
        writes: AtomicUsize,
    }

    impl Storage for Racing {
        fn snapshot(&self) -> io::Result<Snapshot> {
            self.folder.snapshot()
        }
        fn read(&self, path: &str, version: &Version) -> io::Result<Vec<u8>> {
            self.folder.read(path, version)
        }
        fn write(&self, batch: Batch) -> io::Result<Written> {
            if self.writes.fetch_add(1, Ordering::Relaxed) == 0 {
                fs::write(self.root.join(DAY), day(&[("09:00", "start"), ("09:45", "racing")])).unwrap();
            }
            self.folder.write(batch)
        }
    }

    #[test]
    fn a_write_refused_because_the_storage_moved_on_is_merged_again() {
        let mut f = fixture();
        f.on_pod(DAY, &day(&[("09:00", "start")]));
        f.sync(true);
        f.on_pod(DAY, &day(&[("09:00", "start"), ("10:00", "pod")]));
        let racing = Racing { folder: Folder::new(f.folder.path()), root: f.folder.path().to_owned(), writes: AtomicUsize::new(0) };
        let summary = sync(&f.store, ID, &racing, &mut f.state, f.bases.path(), true);
        assert_eq!(summary.error, None);
        assert!(summary.held.is_empty(), "{:?}", summary.held);
        assert_eq!(summary.merged, [DAY]);
        let text = f.folder(DAY).unwrap();
        assert!(text.contains("racing") && text.contains("pod"), "{text}");
        assert_eq!(f.pod(DAY).unwrap(), text);
    }
}
