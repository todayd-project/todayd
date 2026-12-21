//! A journal as the object store keeps it (docs/epics/private-pod-store.md,
//! Q1), under the pod's store (store.rs), which goes on working on files.
//!
//! - `manifest`: the journal's rev and, per group, the hash of its index.
//!   The one object written over in place, and only on the condition that
//!   it is still the one this pod read: two pods can't both write a journal.
//! - `index/<group>/<hash>`: a group's files (path, rev, hash, size, and
//!   where the content is if it is in a pack). A group is a month, by the
//!   date in the file's path, or `undated` (notes, skills, settings…).
//! - `pack/<group>/<hash>`: a group's files, current versions, end to end.
//! - `content/<sha256>`: one content, as it was saved: a file's current
//!   version until its group is packed, and a past version after.
//! - `upload/<id>`: a file for the agent (uploads.rs), which is no file of
//!   the journal: written once, read when the agent works on it, deleted
//!   with the upload. The manifest doesn't lead to it; its hash is kept
//!   beside its meta, among the pod's other files.
//!
//! A save puts the content and the changed group's index, under a new
//! name, together, then the manifest: a pod killed anywhere before the manifest
//! leaves the journal as it was, and the device wasn't told "saved".
//! Everything read is checked against the hash the manifest leads to; the
//! manifest itself is guarded by the journal's rev, which devices remember.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use todayd_core::sync::sha256_hex;

use super::{
    Scope,
    objects::{Put, When},
};

const MANIFEST: &str = "manifest";
pub const UNDATED: &str = "undated";
/// Objects written at once in a save.
const TOGETHER: usize = 16;
/// Files of the undated group kept apart from its pack before it is made
/// again.
const UNDATED_LOOSE: usize = 16;

/// A file of the journal, as the store's index has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub rev: u64,
    pub sha256: String,
    pub size: u64,
    pub deleted: bool,
    pub by: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Manifest {
    v: u32,
    journal: String,
    rev: u64,
    /// Each group's index, by its hash.
    groups: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Group {
    files: BTreeMap<String, Filed>,
    /// The group's pack, by its hash, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pack: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Filed {
    rev: u64,
    sha256: String,
    size: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    /// Where it starts in the group's pack; apart, as a content, if `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<u64>,
}

struct State {
    manifest: Manifest,
    /// The manifest's tag in the object store; `None` before the first save.
    tag: Option<String>,
    groups: BTreeMap<String, Group>,
    /// Contents put in this session.
    put: BTreeSet<String>,
    /// Contents to put with the next save, beside its index.
    pending: Vec<(String, Vec<u8>)>,
}

/// What a start read, to be said in the log.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Loaded {
    pub files: usize,
    pub bytes: u64,
    pub packs: usize,
    /// Files read one by one.
    pub apart: usize,
    /// Files left in the object store until asked for.
    pub left: usize,
}

pub struct Kept {
    scope: Scope,
    id: String,
    state: Mutex<State>,
}

fn refused(what: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// The group a file is kept in: the month of the first date in its path
/// (`2026-11-18.md`, `attachments/2026-11-18/a.png`), or `undated`.
pub fn group(path: &str) -> &str {
    for part in path.split('/') {
        let b = part.as_bytes();
        let date = b.len() >= 10 && b[..10].iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() });
        if date {
            return &part[..7];
        }
    }
    UNDATED
}

/// Whether a file is left in the object store until asked for, and never
/// packed: attachments, but for the notes kept beside them; and the
/// prompts log's parts (CRED-8).
pub fn lazy(path: &str) -> bool {
    (path.starts_with("attachments/") && !path.ends_with(".json") && !path.ends_with(".md")) || prompts(path)
}

/// Whether a file is a part of the prompts log: lazy, and never left in
/// the folder (a sandbox's folder is memory), read from the store when
/// asked for.
pub fn prompts(path: &str) -> bool {
    path.starts_with(todayd_core::sync::paths::PROMPTS)
}

impl Kept {
    /// The journal `id` as `scope` holds it, or a new one if it holds none.
    /// `at_least`: the last rev a device saw of it; a manifest behind that
    /// is an old one put back, and is refused.
    pub fn open(scope: Scope, id: &str, at_least: Option<u64>) -> io::Result<Arc<Self>> {
        let (manifest, tag) = match scope.get(MANIFEST)? {
            Some(object) => {
                let manifest: Manifest = serde_json::from_slice(&object.bytes).map_err(|e| refused(format!("The manifest can't be read: {e}")))?;
                (manifest, Some(object.tag))
            }
            None => (Manifest { v: 1, journal: id.to_owned(), ..Manifest::default() }, None),
        };
        if manifest.journal != id {
            return Err(refused(format!("The manifest is of another journal ({})", manifest.journal)));
        }
        if let Some(least) = at_least
            && manifest.rev < least
        {
            return Err(refused(format!("The journal kept is at rev {}, behind rev {least} that a device saw: an old copy was put back", manifest.rev)));
        }
        let names: Vec<String> = manifest.groups.iter().map(|(group, hash)| format!("index/{group}/{hash}")).collect();
        let mut groups = BTreeMap::new();
        for ((group, hash), read) in manifest.groups.iter().zip(scope.get_many(&names)) {
            let bytes = read?.ok_or_else(|| refused(format!("The index of {group} is gone")))?.bytes;
            if &sha256_hex(&bytes) != hash {
                return Err(refused(format!("The index of {group} isn't the one the manifest names")));
            }
            let index: Group = serde_json::from_slice(&bytes).map_err(|e| refused(format!("The index of {group} can't be read: {e}")))?;
            groups.insert(group.clone(), index);
        }
        Ok(Arc::new(Self { scope, id: id.to_owned(), state: Mutex::new(State { manifest, tag, groups, put: BTreeSet::new(), pending: Vec::new() }) }))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The journal's rev as kept; 0 for a journal never saved.
    pub fn rev(&self) -> u64 {
        self.state.lock().unwrap().manifest.rev
    }

    /// The bytes of the journal's text now: every file that is loaded
    /// whole at a start, so held in a sandbox's memory (not `lazy`).
    pub fn text_bytes(&self) -> u64 {
        let state = self.state.lock().unwrap();
        state.groups.values().flat_map(|g| g.files.iter()).filter(|(path, f)| !f.deleted && !lazy(path)).map(|(_, f)| f.size).sum()
    }

    /// The size of `path` as kept, if it is.
    pub fn size_of(&self, path: &str) -> Option<u64> {
        let state = self.state.lock().unwrap();
        state.groups.values().find_map(|g| g.files.get(path)).filter(|f| !f.deleted).map(|f| f.size)
    }

    /// Whether anything of it is kept yet.
    pub fn is_new(&self) -> bool {
        self.state.lock().unwrap().tag.is_none()
    }

    /// Every file as kept, deleted ones too.
    pub fn records(&self) -> BTreeMap<String, Record> {
        let state = self.state.lock().unwrap();
        state
            .groups
            .values()
            .flat_map(|g| g.files.iter())
            .map(|(path, f)| (path.clone(), Record { rev: f.rev, sha256: f.sha256.clone(), size: f.size, deleted: f.deleted, by: f.by.clone() }))
            .collect()
    }

    /// Writes the journal's files into the empty folder `root`: every pack,
    /// and the files kept apart, but for those left until asked for (`lazy`).
    pub fn load(&self, root: &Path) -> io::Result<Loaded> {
        let state = self.state.lock().unwrap();
        let mut loaded = Loaded::default();
        let write = |path: &str, bytes: &[u8]| -> io::Result<()> {
            let full = todayd_core::sync::paths::resolve(root, path)?;
            fs::create_dir_all(full.parent().expect("inside the journal"))?;
            fs::write(todayd_core::sync::paths::resolve(root, path)?, bytes)
        };

        let packed: Vec<(&String, &String)> = state.groups.iter().filter_map(|(name, g)| Some((name, g.pack.as_ref()?))).collect();
        let names: Vec<String> = packed.iter().map(|(group, hash)| format!("pack/{group}/{hash}")).collect();
        for ((group, hash), read) in packed.iter().zip(self.scope.get_many(&names)) {
            let pack = read?.ok_or_else(|| refused(format!("The pack of {group} is gone")))?.bytes;
            if &sha256_hex(&pack) != *hash {
                return Err(refused(format!("The pack of {group} isn't the one its index names")));
            }
            loaded.packs += 1;
            for (path, file) in &state.groups[*group].files {
                let Some(at) = file.at.filter(|_| !file.deleted) else { continue };
                let bytes = pack.get(at as usize..(at + file.size) as usize).filter(|b| sha256_hex(b) == file.sha256);
                let bytes = bytes.ok_or_else(|| refused(format!("{path} isn't in its pack as its index says")))?;
                write(path, bytes)?;
                loaded.files += 1;
                loaded.bytes += file.size;
            }
        }

        let apart: Vec<(&String, &Filed)> = state.groups.values().flat_map(|g| g.files.iter()).filter(|(_, f)| !f.deleted && f.at.is_none()).collect();
        let (left, apart): (Vec<_>, Vec<_>) = apart.into_iter().partition(|(path, _)| lazy(path));
        loaded.left = left.len();
        let names: Vec<String> = apart.iter().map(|(_, f)| format!("content/{}", f.sha256)).collect();
        for ((path, file), read) in apart.iter().zip(self.scope.get_many(&names)) {
            let bytes = read?.ok_or_else(|| refused(format!("The content of {path} is gone")))?.bytes;
            if sha256_hex(&bytes) != file.sha256 {
                return Err(refused(format!("The content of {path} isn't the one its index names")));
            }
            write(path, &bytes)?;
            loaded.files += 1;
            loaded.apart += 1;
            loaded.bytes += file.size;
        }
        Ok(loaded)
    }

    /// Takes a content to keep, once per session and content. It is put
    /// with the save that follows (`commit`), together with that save's
    /// index: one wait for the two.
    pub fn put_content(&self, sha256: &str, bytes: &[u8]) {
        let mut state = self.state.lock().unwrap();
        if !state.put.contains(sha256) && !state.pending.iter().any(|(hash, _)| hash == sha256) {
            state.pending.push((sha256.to_owned(), bytes.to_vec()));
        }
    }

    /// Keeps a content now, with no save to follow: a base a device sent.
    pub fn put_content_now(&self, sha256: &str, bytes: &[u8]) -> io::Result<()> {
        if self.state.lock().unwrap().put.contains(sha256) {
            return Ok(());
        }
        self.scope.put(&format!("content/{sha256}"), bytes.to_vec(), When::Always)?;
        self.state.lock().unwrap().put.insert(sha256.to_owned());
        Ok(())
    }

    /// A content by its hash; `None` if none is kept.
    pub fn content(&self, sha256: &str) -> io::Result<Option<Vec<u8>>> {
        if let Some((_, bytes)) = self.state.lock().unwrap().pending.iter().find(|(hash, _)| hash == sha256) {
            return Ok(Some(bytes.clone()));
        }
        let Some(object) = self.scope.get(&format!("content/{sha256}"))? else {
            return Ok(None);
        };
        if sha256_hex(&object.bytes) != sha256 {
            return Err(refused(format!("The content {sha256} kept isn't that content")));
        }
        Ok(Some(object.bytes))
    }

    /// Contents by their hashes, read together (`get_many`: a bounded
    /// number in flight), in the order asked; `None` for one not kept.
    pub fn contents(&self, hashes: &[String]) -> Vec<io::Result<Option<Vec<u8>>>> {
        let pending: Vec<Option<Vec<u8>>> = {
            let state = self.state.lock().unwrap();
            hashes.iter().map(|hash| state.pending.iter().find(|(h, _)| h == hash).map(|(_, bytes)| bytes.clone())).collect()
        };
        let names: Vec<String> = hashes.iter().zip(&pending).filter(|(_, p)| p.is_none()).map(|(hash, _)| format!("content/{hash}")).collect();
        let mut read = self.scope.get_many(&names).into_iter();
        hashes
            .iter()
            .zip(pending)
            .map(|(hash, pending)| {
                if let Some(bytes) = pending {
                    return Ok(Some(bytes));
                }
                let Some(object) = read.next().expect("one per name")? else {
                    return Ok(None);
                };
                if &sha256_hex(&object.bytes) != hash {
                    return Err(refused(format!("The content {hash} kept isn't that content")));
                }
                Ok(Some(object.bytes))
            })
            .collect()
    }

    /// Keeps a file for the agent under its id. Returns once the object
    /// store has it.
    pub fn put_upload(&self, id: &str, bytes: &[u8]) -> io::Result<()> {
        self.scope.put_from(&format!("upload/{id}"), bytes, When::Always).map(|_| ())
    }

    /// A file for the agent, which must hash to `sha256`; `None` if none
    /// is kept under that id.
    pub fn upload(&self, id: &str, sha256: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(object) = self.scope.get(&format!("upload/{id}"))? else {
            return Ok(None);
        };
        if sha256_hex(&object.bytes) != sha256 {
            return Err(refused(format!("The file {id} kept isn't the one that was added")));
        }
        Ok(Some(object.bytes))
    }

    /// Drops a file for the agent.
    pub fn forget_upload(&self, id: &str) -> io::Result<()> {
        self.scope.delete(&format!("upload/{id}"))
    }

    /// Drops a content no version needs any more.
    pub fn forget(&self, sha256: &str) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.put.remove(sha256);
        state.pending.retain(|(hash, _)| hash != sha256);
        drop(state);
        self.scope.delete(&format!("content/{sha256}"))
    }

    /// Keeps the journal as it is at `rev`: the indexes of the groups that
    /// changed and the contents taken since the last save (`put_content`),
    /// together, then the manifest. Returns once the object store has it all.
    pub fn commit(&self, rev: u64, files: &BTreeMap<String, Record>) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        for (path, r) in files {
            let name = group(path);
            let old = state.groups.get(name);
            // In the pack still, while it is the content the pack has.
            let at = old.and_then(|g| g.files.get(path)).filter(|f| f.sha256 == r.sha256 && !r.deleted).and_then(|f| f.at);
            let entry = groups.entry(name.to_owned()).or_insert_with(|| Group { files: BTreeMap::new(), pack: old.and_then(|g| g.pack.clone()) });
            entry.files.insert(path.clone(), Filed { rev: r.rev, sha256: r.sha256.clone(), size: r.size, deleted: r.deleted, by: r.by.clone(), at });
        }
        let changed: Vec<String> = groups.iter().filter(|(name, g)| state.groups.get(*name) != Some(g)).map(|(name, _)| name.clone()).collect();
        if changed.is_empty() && rev == state.manifest.rev && groups.len() == state.groups.len() && state.pending.is_empty() {
            return Ok(());
        }
        self.write(&mut state, rev, groups, &changed)
    }

    /// Puts the indexes of the `changed` groups and then the manifest, and
    /// takes `groups` as the journal's state.
    fn write(&self, state: &mut State, rev: u64, groups: BTreeMap<String, Group>, changed: &[String]) -> io::Result<()> {
        let mut manifest = Manifest { v: 1, journal: self.id.clone(), rev, groups: state.manifest.groups.clone() };
        manifest.groups.retain(|name, _| groups.contains_key(name));
        let mut gone = Vec::new();
        let mut indexes: Vec<(String, Vec<u8>)> = Vec::new();
        let mut hashes = Vec::new();
        for name in changed {
            let bytes = serde_json::to_vec(&groups[name]).map_err(io::Error::other)?;
            let hash = sha256_hex(&bytes);
            indexes.push((format!("index/{name}/{hash}"), bytes));
            hashes.push(hash);
        }
        // The contents and the indexes at once: nothing names them yet.
        // Sealed straight from the bytes held, with no copy made first
        // (PM-13: two copies of every content were made here).
        let contents = state.pending.iter().map(|(hash, bytes)| (format!("content/{hash}"), bytes.as_slice()));
        let puts: Vec<(String, &[u8])> = contents.chain(indexes.iter().map(|(name, bytes)| (name.clone(), bytes.as_slice()))).collect();
        for batch in puts.chunks(TOGETHER) {
            let done: Vec<io::Result<Put>> = std::thread::scope(|threads| {
                let running: Vec<_> = batch.iter().map(|(name, bytes)| threads.spawn(|| self.scope.put_from(name, bytes, When::Always))).collect();
                running.into_iter().map(|t| t.join().unwrap_or_else(|_| Err(io::Error::other("A write panicked")))).collect()
            });
            for put in done {
                put?;
            }
        }
        drop(puts);
        let kept: Vec<String> = state.pending.drain(..).map(|(hash, _)| hash).collect();
        state.put.extend(kept);
        for (name, hash) in changed.iter().zip(hashes) {
            if let Some(old) = manifest.groups.insert(name.clone(), hash.clone())
                && old != hash
            {
                gone.push(format!("index/{name}/{old}"));
            }
        }
        gone.extend(state.manifest.groups.iter().filter(|(name, _)| !groups.contains_key(*name)).map(|(name, hash)| format!("index/{name}/{hash}")));
        let when = state.tag.clone().map_or(When::Absent, When::Tag);
        let bytes = serde_json::to_vec(&manifest).map_err(io::Error::other)?;
        let tag = match self.scope.put(MANIFEST, bytes, when)? {
            Put::Done(tag) => tag,
            Put::Refused => return Err(io::Error::other("Another pod has written this journal since this one read it: this pod must stop writing it")),
        };
        // The packs no index names any more, with the old indexes.
        for (name, old) in &state.groups {
            if let Some(pack) = &old.pack
                && groups.get(name).and_then(|g| g.pack.as_ref()) != Some(pack)
            {
                gone.push(format!("pack/{name}/{pack}"));
            }
        }
        state.manifest = manifest;
        state.tag = Some(tag);
        state.groups = groups;
        // Nothing names them now. One left behind by a pod killed here
        // costs its bytes and nothing else.
        for name in gone {
            if let Err(e) = self.scope.delete(&name) {
                eprintln!("Could not delete {name} of journal {}: {e}", self.id);
            }
        }
        Ok(())
    }

    /// Packs the groups that are due, from the files in `root`: a month
    /// before `month` (`YYYY-MM`) with any file kept apart, and the undated
    /// group once enough are. The groups packed.
    pub fn pack_due(&self, root: &Path, month: &str) -> io::Result<Vec<String>> {
        let mut state = self.state.lock().unwrap();
        let apart = |g: &Group| g.files.iter().filter(|(path, f)| !f.deleted && f.at.is_none() && !lazy(path)).count();
        let due: Vec<String> = state
            .groups
            .iter()
            .filter(|(name, g)| match name.as_str() {
                UNDATED => apart(g) >= UNDATED_LOOSE,
                name => name < month && apart(g) > 0,
            })
            .map(|(name, _)| name.clone())
            .collect();
        let mut packed = Vec::new();
        for name in due {
            let mut group = state.groups[&name].clone();
            let mut pack = Vec::new();
            let mut whole = true;
            for (path, file) in &mut group.files {
                file.at = None;
                if file.deleted || lazy(path) {
                    continue;
                }
                // A file changed in the folder since the last save waits
                // for that save: the group is packed another time.
                match fs::read(root.join(path)) {
                    Ok(bytes) if sha256_hex(&bytes) == file.sha256 => {
                        file.at = Some(pack.len() as u64);
                        pack.extend_from_slice(&bytes);
                    }
                    _ => whole = false,
                }
            }
            if !whole {
                continue;
            }
            let hash = sha256_hex(&pack);
            self.scope.put(&format!("pack/{name}/{hash}"), pack, When::Always)?;
            group.pack = Some(hash);
            let mut groups = state.groups.clone();
            groups.insert(name.clone(), group);
            let rev = state.manifest.rev;
            self.write(&mut state, rev, groups, std::slice::from_ref(&name))?;
            packed.push(name);
        }
        Ok(packed)
    }
}
