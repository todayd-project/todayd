//! Keeping a journal in step with the pod (docs/epics/done/pod-sync.md, SYNC-3
//! and SYNC-4).
//! A sync lists the pod's files, scans this device's journal, plans what
//! to do with each file against the version last synced (plan.rs), and
//! carries the plan out. Shared by every app, so the Android app gets it
//! too; the pod uses the path rule (paths.rs) and the API types (api.rs).
//!
//! Each text file's content as last synced is kept outside the journal
//! (`state::bases`), so a merge has its base even when the pod has thinned
//! it from its history (SYNC-7): one copy per file, replaced as it syncs.
//!
//! File safety: a download replaces a local file only if it is still the
//! copy the plan was made from (hashed again just before writing), and
//! atomically. A copy with changes the pod doesn't have is saved to a
//! backup outside the journal first. A deletion from the pod removes a
//! local file only if it is still the copy last synced.

pub mod api;
pub mod client;
pub mod live;
pub mod paths;
pub mod plan;
pub mod pods;
pub mod secrets;
pub mod state;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::{journal, merge};
use client::{Client, Put};
use plan::Action;
use state::{Held, State, Summary, Synced};

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

const CHANGED_DURING_SYNC: &str = "Changed during the sync; tried again at the next one";

/// How many files new to this device are fetched from the pod at once:
/// most of a first sync's time is a round trip per file.
const FETCHES_AT_ONCE: usize = 6;

/// How a sync goes about files new to this device (pods-and-journals,
/// PJ-9): `later` leaves the photos and other attachments for the next
/// sync, so a journal ticked here is ready once its text is; `progress`
/// hears each one written, `(done, total, an attachment)`. `sending` hears
/// each file as it starts for the pod, `(which, of how many)`: a journal
/// put on a pod goes up whole, one file after another (the developer,
/// 2026-11-20: it took a while, with no count).
#[derive(Default)]
pub struct Options<'a> {
    pub later: bool,
    pub progress: Option<&'a (dyn Fn(usize, usize, bool) + Send + Sync)>,
    pub sending: Option<&'a (dyn Fn(usize, usize) + Send + Sync)>,
}

fn is_attachment(path: &str) -> bool {
    path.starts_with("attachments/")
}

/// Syncs the journal at `root` with the pod, updating `state` (the caller
/// saves it) and returning what was done, also kept as `state.last`.
/// `backups` is the folder for this journal's backups (`state::backups`),
/// `bases` for its copies of the files as last synced (`state::bases`).
/// An error that stops the sync (the pod can't be reached) is in the
/// summary; files done before it stay recorded.
pub async fn run(root: &Path, client: &Client, state: &mut State, backups: &Path, bases: &Path) -> Summary {
    run_with(root, client, state, backups, bases, &Options::default()).await
}

/// `run`, with `options` for the files new to this device.
pub async fn run_with(root: &Path, client: &Client, state: &mut State, backups: &Path, bases: &Path, options: &Options<'_>) -> Summary {
    let now = chrono::Local::now();
    let mut summary = Summary { time: now.format("%Y-%m-%d %H:%M").to_string(), ..Summary::default() };
    let backup_dir = backups.join(now.format("%Y-%m-%d_%H%M%S").to_string());
    match sync(root, client, state, &backup_dir, bases, &mut summary, options).await {
        Ok(()) => state.reached = Some(summary.time.clone()),
        Err(e) => {
            summary.refused = e.kind == api::UNAUTHORIZED || e.kind == api::REMOVED;
            summary.unreached = e.kind == "offline";
            summary.error = Some(e.message);
        }
    }
    // Best effort: without its copy, a merge falls back to the pod's
    // history, and failing that to the pod's copy with a backup.
    let _ = keep_bases(root, state, bases);
    if !summary.overwritten.is_empty() {
        summary.backup = Some(backup_dir.to_string_lossy().into_owned());
    }
    state.last = Some(summary.clone());
    summary
}

async fn sync(root: &Path, client: &Client, state: &mut State, backup_dir: &Path, bases: &Path, summary: &mut Summary, options: &Options<'_>) -> journal::Result<()> {
    let listing = client.list().await?;
    let found: BTreeMap<String, paths::Found> = paths::scan(root)?.into_iter().map(|f| (f.path.clone(), f)).collect();
    let mut local = BTreeMap::new();
    // Found but not readable: not synced this time, and never taken for
    // deleted.
    let mut unreadable = BTreeMap::new();
    for (path, file) in found.iter().filter(|(path, _)| paths::taken_here(path)) {
        // A file unchanged since it was last synced isn't hashed again.
        let hash = match state.files.get(path) {
            Some(s) if s.size == file.size && s.mtime == file.mtime => s.sha256.clone(),
            _ => match fs::read(root.join(path)) {
                Ok(bytes) => sha256_hex(&bytes),
                Err(e) => {
                    unreadable.insert(path.clone(), e);
                    continue;
                }
            },
        };
        local.insert(path.clone(), hash);
    }
    let mut base: BTreeMap<String, plan::Base> =
        state.files.iter().filter(|(p, _)| paths::taken_here(p)).map(|(p, s)| (p.clone(), plan::Base { rev: s.rev, sha256: s.sha256.clone() })).collect();
    let remote: BTreeMap<String, plan::Remote> = listing
        .files
        .iter()
        .filter(|f| paths::taken_here(&f.path))
        .map(|f| (f.path.clone(), plan::Remote { rev: f.rev, sha256: f.sha256.clone(), deleted: f.deleted }))
        .collect();
    // A base the pod never had: the pod went back in time (restored from a
    // snapshot), so its copy is older than this one, whatever its rev says.
    // Without the base these files count as never synced: days merge from
    // an empty day, keeping every entry, and other files take the pod's copy
    // with this one backed up. Asked only about files that differ, so a
    // sync with nothing new asks nothing.
    let differ: BTreeSet<String> =
        base.iter().filter(|(path, b)| remote.get(*path).is_some_and(|r| r.sha256 != b.sha256)).map(|(_, b)| b.sha256.clone()).collect();
    if !differ.is_empty() {
        let unseen: BTreeSet<String> = client.unseen(differ.into_iter().collect()).await?.into_iter().collect();
        base.retain(|_, b| !unseen.contains(&b.sha256));
    }

    // The pod's rev as this sync leaves it, as far as is known: its own
    // uploads count, while each comes right after the last (nothing from
    // another device in between). Else the pod's news of them would bring
    // another sync, finding nothing.
    let mut reached = Some(listing.rev);
    let mut stored = |rev: u64| {
        reached = reached.and_then(|at| match rev {
            r if r <= at => Some(at),
            r if r == at + 1 => Some(r),
            _ => None,
        });
    };
    // Files new to this device, fetched together after the rest, text first.
    let mut fresh: Vec<(String, u64, String)> = Vec::new();
    let actions = plan::plan(&local, &base, &remote);
    let (uploads, mut sent) = (actions.iter().filter(|action| matches!(action, Action::Upload { .. })).count(), 0);
    for action in actions {
        if let Some(e) = unreadable.get(action.path()) {
            summary.held.push(Held { path: action.path().to_owned(), reason: format!("Could not read it: {e}") });
            continue;
        }
        match action {
            Action::Record { path, rev, sha256 } => {
                if let Some(file) = found.get(&path) {
                    state.files.insert(path, Synced { rev, sha256, size: file.size, mtime: file.mtime });
                }
            }
            Action::Forget { path } => {
                state.files.remove(&path);
            }
            Action::Hold { path, reason } => summary.held.push(Held { path, reason: reason.to_owned() }),
            Action::Upload { path, base, sha256 } => {
                sent += 1;
                if let Some(sending) = options.sending {
                    sending(sent, uploads);
                }
                // The metadata before the bytes: if the file changes in
                // between, its new mtime gets it hashed again next time.
                let read = paths::resolve(root, &path).and_then(|full| Ok((fs::metadata(&full)?, fs::read(&full)?)));
                let (meta, bytes) = match read {
                    Ok(read) => read,
                    Err(e) => {
                        summary.held.push(Held { path, reason: format!("Could not read it: {e}") });
                        continue;
                    }
                };
                if sha256_hex(&bytes) != sha256 {
                    summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
                    continue;
                }
                keep_base(bases, &path, &sha256, &bytes);
                let put = match client.put(&path, bytes, base).await {
                    // A rename to a name another journal on the pod has:
                    // this file waits, the rest syncs.
                    Err(e) if e.kind == api::NAME_TAKEN => {
                        summary.held.push(Held { path, reason: e.message });
                        continue;
                    }
                    // A file larger than the pod takes: it waits, saying
                    // why, and the rest syncs.
                    Err(e) if e.kind == api::TOO_LARGE => {
                        summary.held.push(Held { path, reason: e.message });
                        continue;
                    }
                    // No room for it on the pod: it waits, saying so, and
                    // the rest syncs (text and deletions still do).
                    Err(e) if e.kind == api::FULL => {
                        summary.held.push(Held { path, reason: e.message });
                        continue;
                    }
                    // A file the pod doesn't take (a reminder list, on a pod
                    // not updated yet): it waits, the rest syncs.
                    Err(e) if e.kind == api::INVALID => {
                        summary.held.push(Held { path, reason: format!("The pod doesn't take it: {}", e.message) });
                        continue;
                    }
                    put => put?,
                };
                match put {
                    Put::Stored(rev) => {
                        stored(rev);
                        state.files.insert(path.clone(), Synced { rev, sha256, size: meta.len(), mtime: paths::mtime_ms(&meta) });
                        summary.sent.push(path);
                    }
                    Put::Moved(_) | Put::Merged(_) | Put::BaseMissing => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                }
            }
            Action::Download { path, rev, sha256, local: None, backup: false } => {
                if options.later && is_attachment(&path) {
                    summary.later += 1;
                } else {
                    fresh.push((path, rev, sha256));
                }
            }
            Action::Download { path, rev, sha256, local, backup } => {
                download(root, client, state, backup_dir, bases, summary, path, rev, sha256, local, backup).await?;
            }
            Action::Merge { path, base, base_sha256, sha256, rev, pod_sha256 } => {
                let read = paths::resolve(root, &path).and_then(fs::read);
                let bytes = match read {
                    Ok(bytes) if sha256_hex(&bytes) == sha256 => bytes,
                    Ok(_) => {
                        summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
                        continue;
                    }
                    Err(e) => {
                        summary.held.push(Held { path, reason: format!("Could not read it: {e}") });
                        continue;
                    }
                };
                // Rev 0, which no file has: a day never synced, merged from
                // the empty text.
                let base = base.unwrap_or(0);
                let mut put = client.put_to_merge(&path, bytes.clone(), base, &base_sha256).await?;
                if put == Put::BaseMissing
                    && let Ok(copy) = fs::read(bases.join(&base_sha256))
                    && sha256_hex(&copy) == base_sha256
                {
                    client.put_base(&base_sha256, copy).await?;
                    put = client.put_to_merge(&path, bytes, base, &base_sha256).await?;
                }
                match put {
                    // The pod had this copy already.
                    Put::Stored(rev) => {
                        stored(rev);
                        if let Ok(meta) = paths::resolve(root, &path).and_then(fs::metadata) {
                            state.files.insert(path.clone(), Synced { rev, sha256, size: meta.len(), mtime: paths::mtime_ms(&meta) });
                        }
                        summary.sent.push(path);
                    }
                    Put::Merged(rev) => {
                        // A rev of its own, and perhaps one for a file of
                        // conflicts: the pod's news of them brings a sync.
                        let merged = client.get(&path).await?;
                        let merged_sha256 = sha256_hex(&merged);
                        keep_base(bases, &path, &merged_sha256, &merged);
                        match write_download(root, &path, &merged, Some(&sha256), None) {
                            Ok(Some(meta)) => {
                                let synced = Synced { rev, sha256: merged_sha256, size: meta.len(), mtime: paths::mtime_ms(&meta) };
                                state.files.insert(path.clone(), synced);
                                summary.merged.push(path);
                            }
                            // Changed again meanwhile: merged from the old
                            // base again next time, the pod's copy holding
                            // what was sent.
                            Ok(None) => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                            Err(e) => summary.held.push(Held { path, reason: format!("Could not write it: {e}") }),
                        }
                    }
                    // Not mergeable there (its base is gone here and there,
                    // or it isn't text): the pod's copy, this one backed up.
                    Put::Moved(_) | Put::BaseMissing => {
                        download(root, client, state, backup_dir, bases, summary, path, rev, pod_sha256, Some(sha256), true).await?
                    }
                }
            }
            Action::DeleteHere { path, local } => match delete_local(root, &path, &local) {
                Ok(true) => {
                    state.files.remove(&path);
                    summary.removed.push(path);
                }
                Ok(false) => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                Err(e) => summary.held.push(Held { path, reason: format!("Could not delete it: {e}") }),
            },
            Action::DeleteOnPod { path, base } => match client.delete(&path, base).await? {
                Put::Stored(rev) => {
                    stored(rev);
                    state.files.remove(&path);
                    summary.removed_on_pod.push(path);
                }
                Put::Moved(_) | Put::Merged(_) | Put::BaseMissing => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
            },
        }
    }
    fetch_fresh(root, client, state, bases, summary, fresh, options).await?;
    // Everything up to here has been seen; a change made since shows as a
    // higher rev and brings another sync. Files left for later are taken
    // as not seen: the next sync brings them.
    state.rev = if summary.later > 0 { 0 } else { reached.unwrap_or(listing.rev) };
    Ok(())
}

/// Fetches the files new to this device, `FETCHES_AT_ONCE` at a time, the
/// text before the attachments, and writes each as it comes, in that
/// order. A failure stops it there; what was written stays recorded.
async fn fetch_fresh(
    root: &Path,
    client: &Client,
    state: &mut State,
    bases: &Path,
    summary: &mut Summary,
    mut fresh: Vec<(String, u64, String)>,
    options: &Options<'_>,
) -> journal::Result<()> {
    use futures_util::StreamExt;
    fresh.sort_by_key(|(path, _, _)| is_attachment(path));
    let total = fresh.len();
    let mut fetched = futures_util::stream::iter(fresh.into_iter().map(|(path, rev, sha256)| async move {
        let bytes = client.get(&path).await;
        (path, rev, sha256, bytes)
    }))
    .buffered(FETCHES_AT_ONCE);
    let mut done = 0;
    while let Some((path, rev, sha256, bytes)) = fetched.next().await {
        let bytes = bytes?;
        done += 1;
        let attachment = is_attachment(&path);
        if sha256_hex(&bytes) != sha256 {
            summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
        } else {
            keep_base(bases, &path, &sha256, &bytes);
            match write_download(root, &path, &bytes, None, None) {
                Ok(Some(meta)) => {
                    state.files.insert(path.clone(), Synced { rev, sha256, size: meta.len(), mtime: paths::mtime_ms(&meta) });
                    summary.received.push(path);
                }
                Ok(None) => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
                Err(e) => summary.held.push(Held { path, reason: format!("Could not write it: {e}") }),
            }
        }
        if let Some(progress) = options.progress {
            progress(done, total, attachment);
        }
    }
    Ok(())
}

/// Takes the pod's copy of `path` (see `Action::Download`).
#[allow(clippy::too_many_arguments)]
async fn download(
    root: &Path,
    client: &Client,
    state: &mut State,
    backup_dir: &Path,
    bases: &Path,
    summary: &mut Summary,
    path: String,
    rev: u64,
    sha256: String,
    local: Option<String>,
    backup: bool,
) -> journal::Result<()> {
    let bytes = client.get(&path).await?;
    if sha256_hex(&bytes) != sha256 {
        summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() });
        return Ok(());
    }
    keep_base(bases, &path, &sha256, &bytes);
    match write_download(root, &path, &bytes, local.as_deref(), backup.then_some(backup_dir)) {
        Ok(Some(meta)) => {
            state.files.insert(path.clone(), Synced { rev, sha256, size: meta.len(), mtime: paths::mtime_ms(&meta) });
            if backup {
                summary.overwritten.push(path.clone());
            }
            summary.received.push(path);
        }
        Ok(None) => summary.held.push(Held { path, reason: CHANGED_DURING_SYNC.into() }),
        Err(e) => summary.held.push(Held { path, reason: format!("Could not write it: {e}") }),
    }
    Ok(())
}

/// Keeps `bytes`, with hash `sha256`, as a base for `path` if it is a text
/// file that merges. Best effort, like `keep_bases`.
fn keep_base(bases: &Path, path: &str, sha256: &str, bytes: &[u8]) {
    let copy = bases.join(sha256);
    if merge::can_merge(path) && !copy.exists() {
        let _ = fs::create_dir_all(bases).and_then(|()| journal::atomic_write(&copy, bytes));
    }
}

/// Brings the bases kept in line with `state` after a sync: a copy of each
/// text file as last synced, and nothing else. A file whose copy is missing
/// (one synced before SYNC-7) is copied if it is still as synced.
fn keep_bases(root: &Path, state: &State, bases: &Path) -> io::Result<()> {
    let wanted: BTreeMap<&str, &str> =
        state.files.iter().filter(|(path, _)| merge::can_merge(path)).map(|(path, s)| (s.sha256.as_str(), path.as_str())).collect();
    for (sha256, path) in &wanted {
        if bases.join(sha256).exists() {
            continue;
        }
        if let Ok(bytes) = paths::resolve(root, path).and_then(fs::read)
            && sha256_hex(&bytes) == *sha256
        {
            keep_base(bases, path, sha256, &bytes);
        }
    }
    let entries = match fs::read_dir(bases) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_none_or(|name| !wanted.contains_key(name)) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Deletes `path` if it is still the copy with hash `expected`. `false` if
/// it changed (or is already gone, which is the same as deleted: `true`).
fn delete_local(root: &Path, path: &str, expected: &str) -> io::Result<bool> {
    let full = paths::resolve(root, path)?;
    match fs::read(&full) {
        Ok(current) if sha256_hex(&current) == expected => {}
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(e),
    }
    fs::remove_file(&full)?;
    // An attachments folder left empty goes too, as the app never keeps one.
    if let Some(parent) = full.parent()
        && parent != root
        && parent.starts_with(root.join("attachments"))
    {
        let _ = fs::remove_dir(parent);
    }
    Ok(true)
}

/// Writes the pod's `bytes` as `path`, if the local file is still the copy
/// with hash `expected` (`None`: no file). Backs the local copy up into
/// `backup_dir` first when one is given. `None` if the file changed.
fn write_download(root: &Path, path: &str, bytes: &[u8], expected: Option<&str>, backup_dir: Option<&Path>) -> io::Result<Option<fs::Metadata>> {
    let full = paths::resolve(root, path)?;
    let current = match fs::read(&full) {
        Ok(current) => Some(current),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if current.as_deref().map(sha256_hex).as_deref() != expected {
        return Ok(None);
    }
    if let (Some(dir), Some(current)) = (backup_dir, &current) {
        let copy: PathBuf = dir.join(path);
        fs::create_dir_all(copy.parent().expect("has a parent"))?;
        fs::write(&copy, current)?;
    }
    fs::create_dir_all(full.parent().expect("inside the journal"))?;
    // A folder made just now could in principle be swapped for a symlink;
    // check the way once more before writing.
    let full = paths::resolve(root, path)?;
    journal::atomic_write(&full, bytes)?;
    fs::metadata(&full).map(Some)
}
