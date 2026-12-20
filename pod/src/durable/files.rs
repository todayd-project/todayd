//! The pod's other files, kept in the object store a few seconds behind
//! (docs/epics/private-pod-store.md, Q1): everything in its data folder
//! that isn't a journal's own (those are journal.rs's) or left out on
//! purpose. The agent's state, the vectors, the search index, secrets,
//! devices, the registry of journals.
//!
//! `files/catalog` lists each file's parts; a file that only grew (a log)
//! gets a new part for what was added, so a line more isn't the whole log
//! sent again. Parts are put before the catalog that names them, and
//! deleted after the one that doesn't.
//!
//! Not guarded against an old copy put back: nothing a device remembers
//! names the catalog. Not built: logs cut by month and read when asked,
//! finished work read when asked; all of it is loaded at a start, but for
//! the bytes of the files for the agent (`skipped`).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use todayd_core::sync::{paths::mtime_ms, sha256_hex};

use super::{Scope, objects::When};

const CATALOG: &str = "files/catalog";
/// Parts a file may have before it is put again as one.
const MAX_PARTS: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Catalog {
    v: u32,
    files: BTreeMap<String, Filed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Filed {
    /// Of the whole file.
    sha256: String,
    size: u64,
    parts: Vec<Part>,
    /// Kept without encryption: the prompts log and the usage until
    /// 2026-11-19, sealed at the next flush (`flush`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Part {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Default)]
struct State {
    catalog: Catalog,
    /// Each file's size and mtime when it was last kept or loaded.
    stamps: BTreeMap<String, (u64, u64)>,
}

/// What a flush did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Flushed {
    pub files: usize,
    pub bytes: u64,
    pub gone: usize,
}

pub struct Mirror {
    root: PathBuf,
    /// Under the pod's key, if it has one.
    scope: Scope,
    /// For the files kept readable.
    open: Scope,
    state: Mutex<State>,
}

/// Files of the data folder that aren't kept: pairing codes (good for ten
/// minutes), each journal's index and history (journal.rs keeps them), the
/// GitHub storage's clone and state (its connection and deploy key are
/// kept: `storage::lasting`), journals set aside, and temp files. Of a file
/// for the agent (`journals/<id>/uploads/<upload>/`): its bytes, which
/// journal.rs keeps as they are added, and what was laid out of them, which
/// is made again when needed; its meta, its look and its calls are kept.
pub fn skipped(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.iter().any(|p| p.starts_with('.')) || path == crate::pairing::FILE_NAME || parts[0] == "restoring" {
        return true;
    }
    if parts[0] != crate::store::JOURNALS || parts.len() < 3 {
        return false;
    }
    if parts[2] == "uploads" {
        return parts.len() >= 5 && crate::uploads::made_again(parts[4]);
    }
    if parts[2] == "storage" {
        return parts.len() > 3 && !(parts.len() == 4 && crate::storage::lasting(parts[3]));
    }
    parts[2] == crate::store::INDEX || parts[2] == crate::store::HISTORY
}

/// Whether a catalog's `path` stays in the data folder when joined to it:
/// relative, of plain names only.
fn inside(path: &str) -> bool {
    use std::path::Component;
    !path.is_empty() && std::path::Path::new(path).components().all(|part| matches!(part, Component::Normal(_)))
}

fn refused(what: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn walk(dir: &Path, prefix: &str, found: &mut Vec<(String, u64, u64)>) {
    let Ok(items) = fs::read_dir(dir) else { return };
    for item in items.flatten() {
        let (Ok(name), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else { continue };
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if skipped(&path) {
            continue;
        }
        if kind.is_dir() {
            walk(&item.path(), &path, found);
        } else if kind.is_file()
            && let Ok(meta) = item.metadata()
        {
            found.push((path, meta.len(), mtime_ms(&meta)));
        }
    }
}

impl Mirror {
    pub fn new(root: &Path, scope: Scope, open: Scope) -> Self {
        Self { root: root.to_owned(), scope, open, state: Mutex::default() }
    }

    fn scope_of(&self, plain: bool) -> &Scope {
        if plain { &self.open } else { &self.scope }
    }

    /// Reads the catalog. With `write`, every file it lists is written into
    /// the folder (a start from nothing); without, the folder is taken as
    /// it is and the next flush keeps what differs. The files written.
    pub fn load(&self, write: bool) -> io::Result<usize> {
        let mut state = self.state.lock().unwrap();
        let Some(object) = self.scope.get(CATALOG)? else {
            return Ok(0);
        };
        let catalog: Catalog = serde_json::from_slice(&object.bytes).map_err(|e| refused(format!("The catalog of the pod's files can't be read: {e}")))?;
        let mut written = 0;
        if write {
            for plain in [false, true] {
                let files: Vec<(&String, &Filed)> = catalog.files.iter().filter(|(_, f)| f.plain == plain).collect();
                let names: Vec<String> = files.iter().flat_map(|(_, f)| f.parts.iter().map(|p| p.name.clone())).collect();
                let mut read = self.scope_of(plain).get_many(&names).into_iter();
                for (path, file) in files {
                    let mut bytes = Vec::with_capacity(file.size as usize);
                    for part in &file.parts {
                        let got = read.next().expect("one per name")?.ok_or_else(|| refused(format!("A part of {path} is gone")))?.bytes;
                        if sha256_hex(&got) != part.sha256 {
                            return Err(refused(format!("A part of {path} isn't the one the catalog names")));
                        }
                        bytes.extend_from_slice(&got);
                    }
                    // The catalog is the store's word, and the store is whoever unlocked's: a path of
                    // it that isn't plainly under the data folder is refused, not joined (an absolute
                    // one would replace the folder, `..` would climb out of it).
                    if !inside(path) {
                        return Err(refused(format!("The catalog names a file outside the pod's folder: {path}")));
                    }
                    let full = self.root.join(path);
                    fs::create_dir_all(full.parent().expect("inside the data folder"))?;
                    fs::write(&full, &bytes)?;
                    let meta = fs::metadata(&full)?;
                    state.stamps.insert(path.clone(), (meta.len(), mtime_ms(&meta)));
                    written += 1;
                }
            }
        }
        state.catalog = catalog;
        Ok(written)
    }

    /// Keeps what changed in the folder since the last flush.
    pub fn flush(&self) -> io::Result<Flushed> {
        let mut state = self.state.lock().unwrap();
        let mut found = Vec::new();
        walk(&self.root, "", &mut found);
        let mut catalog = state.catalog.clone();
        let mut stamps = BTreeMap::new();
        let mut flushed = Flushed::default();
        let mut old_parts: Vec<(bool, String)> = Vec::new();
        for (path, size, mtime) in found {
            // Unchanged since it was last kept or loaded; one still kept
            // plain is sent again all the same, sealed (below).
            if state.stamps.get(&path) == Some(&(size, mtime)) && catalog.files.get(&path).is_some_and(|f| !f.plain) {
                stamps.insert(path, (size, mtime));
                continue;
            }
            // Gone, or being written: the next flush takes it.
            let Ok(bytes) = fs::read(self.root.join(&path)) else { continue };
            let sha256 = sha256_hex(&bytes);
            // Every file is sealed. The prompts log and the usage were kept
            // plain until 2026-11-19 (the prompts log holds the journal's
            // text): a file marked plain is sent again sealed here, and its
            // plain parts deleted. Reading `plain` in the catalog can go
            // once every pod has flushed since.
            let plain = false;
            let old = catalog.files.get(&path);
            if old.is_some_and(|f| f.sha256 == sha256 && f.plain == plain) {
                stamps.insert(path, (size, mtime));
                continue;
            }
            // Only grown: what was added is one more part.
            let grown = old.filter(|f| {
                f.plain == plain && f.parts.len() < MAX_PARTS && (f.size as usize) < bytes.len() && f.size > 0 && sha256_hex(&bytes[..f.size as usize]) == f.sha256
            });
            let (mut parts, from) = match grown {
                Some(f) => (f.parts.clone(), f.size as usize),
                None => {
                    old_parts.extend(old.iter().flat_map(|f| f.parts.iter().map(|p| (f.plain, p.name.clone()))));
                    (Vec::new(), 0)
                }
            };
            let tail = &bytes[from..];
            let part = Part { name: format!("files/{path}/{from}-{}", &sha256_hex(tail)[..16]), size: tail.len() as u64, sha256: sha256_hex(tail) };
            self.scope_of(plain).put(&part.name, tail.to_vec(), When::Always)?;
            flushed.files += 1;
            flushed.bytes += part.size;
            parts.push(part);
            catalog.files.insert(path.clone(), Filed { sha256, size: bytes.len() as u64, parts, plain });
            // The stamp from before the read: a write since then shows again.
            stamps.insert(path, (size, mtime));
        }
        let gone: Vec<String> = catalog.files.keys().filter(|path| !stamps.contains_key(*path) && !self.root.join(path).exists()).cloned().collect();
        for path in gone {
            let file = catalog.files.remove(&path).expect("listed");
            old_parts.extend(file.parts.into_iter().map(|p| (file.plain, p.name)));
            flushed.gone += 1;
        }
        if catalog != state.catalog {
            catalog.v = 1;
            self.scope.put(CATALOG, serde_json::to_vec(&catalog).map_err(io::Error::other)?, When::Always)?;
            state.catalog = catalog;
        }
        state.stamps = stamps;
        // A part put again under the same name is still named.
        let named: std::collections::BTreeSet<(bool, &str)> = state.catalog.files.values().flat_map(|f| f.parts.iter().map(|p| (f.plain, p.name.as_str()))).collect();
        for (plain, name) in &old_parts {
            if !named.contains(&(*plain, name.as_str()))
                && let Err(e) = self.scope_of(*plain).delete(name)
            {
                eprintln!("Could not delete {name} of the pod's files: {e}");
            }
        }
        Ok(flushed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_catalogs_path_stays_in_the_data_folder() {
        for path in ["devices.json", "journals/j_1/index.json", "a/b/c"] {
            assert!(inside(path), "{path}");
        }
        for path in ["", "/etc/passwd", "../outside", "a/../../outside", "a/.."] {
            assert!(!inside(path), "{path}");
        }
    }
    use crate::durable::{objects::Memory, seal::Keys};

    /// A pod from before 2026-11-19 kept its prompts log plain: the first
    /// flush after a start seals it, unchanged as it is, and takes the plain
    /// part out of the store.
    #[test]
    fn a_file_kept_plain_before_is_sealed_at_the_first_flush() {
        let objects = Arc::new(Memory::new());
        let keys = Some(Arc::new(Keys::new(&[7; 32])));
        let mirror = |dir: &Path| Mirror::new(dir, Scope::new(objects.clone(), "me/pod", keys.clone()), Scope::new(objects.clone(), "me/pod/plain", None));
        let text = b"a prompt with my day in it\n".to_vec();
        // The store as the old code left it: the log's part in the plain
        // scope, the catalog naming it plain.
        let path = "agent/prompts/2026-11-18.jsonl";
        let part = Part { name: format!("files/{path}/0-{}", &sha256_hex(&text)[..16]), size: text.len() as u64, sha256: sha256_hex(&text) };
        let open = Scope::new(objects.clone(), "me/pod/plain", None);
        open.put(&part.name, text.clone(), When::Always).unwrap();
        let catalog = Catalog { v: 1, files: BTreeMap::from([(path.to_owned(), Filed { sha256: sha256_hex(&text), size: text.len() as u64, parts: vec![part], plain: true })]) };
        Scope::new(objects.clone(), "me/pod", keys.clone()).put(CATALOG, serde_json::to_vec(&catalog).unwrap(), When::Always).unwrap();
        let readable = || objects.names().into_iter().filter(|name| objects.raw(name).unwrap().windows(6).any(|w| w == b"my day")).collect::<Vec<_>>();
        assert_eq!(readable().len(), 1);

        // A start reads it back; the first flush, the log untouched, seals it.
        let dir = tempfile::tempdir().unwrap();
        let pod = mirror(dir.path());
        assert_eq!(pod.load(true).unwrap(), 1);
        assert_eq!(std::fs::read(dir.path().join(path)).unwrap(), text);
        assert_eq!(pod.flush().unwrap().files, 1);
        assert_eq!(readable(), Vec::<String>::new());
        assert!(objects.names().iter().all(|name| !name.contains("/plain/")), "{:?}", objects.names());
        assert_eq!(pod.flush().unwrap().files, 0);

        // And it comes back from the sealed copy.
        let again = tempfile::tempdir().unwrap();
        assert_eq!(mirror(again.path()).load(true).unwrap(), 1);
        assert_eq!(std::fs::read(again.path().join(path)).unwrap(), text);
    }
}
