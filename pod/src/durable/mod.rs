//! The pod's lasting copy in an object store, for a pod with no disk of
//! its own: a private pod's sandbox (docs/areas/private-pod.md, The data;
//! docs/epics/private-pod-store.md). The pod's code goes on working on
//! files, in folders that are memory there; this keeps them.
//!
//! - A journal's files, with their revs and past versions: journal.rs,
//!   called by the store (store.rs) so that a save is in the object store
//!   before a device is told it is.
//! - The pod's other files: files.rs, a few seconds behind.
//!
//! Each journal is kept encrypted or plain, said once when it is first
//! kept (`store-modes.json` in the pod's data, itself kept encrypted when
//! the pod has a key, so a host can't change it). Off unless the pod is
//! started with a bucket: a pod with disks is as it was.

pub mod files;
pub mod journal;
pub mod objects;
pub mod room;
pub mod s3;
pub mod seal;

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use objects::{Object, Objects, Put, When};
use seal::Keys;
use todayd_core::journal::atomic_write;

pub use journal::{Kept, Record};

pub const MODES: &str = "store-modes.json";

/// Whether a journal is kept encrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Encrypted,
    Plain,
}

/// A place in the object store, with or without a key: names under a
/// prefix, hidden and their objects sealed when it has one.
#[derive(Clone)]
pub struct Scope {
    objects: Arc<dyn Objects>,
    prefix: String,
    keys: Option<Arc<Keys>>,
}

impl Scope {
    pub fn new(objects: Arc<dyn Objects>, prefix: &str, keys: Option<Arc<Keys>>) -> Self {
        Self { objects, prefix: prefix.trim_matches('/').to_owned(), keys }
    }

    /// The prefix, without slashes at its ends.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The name as said under the prefix, and as kept.
    fn names(&self, name: &str) -> (String, String) {
        let full = format!("{}/{name}", self.prefix);
        let kept = match &self.keys {
            Some(keys) => format!("{}/{}", self.prefix, keys.hidden(&full)),
            None => full.clone(),
        };
        (full, kept)
    }

    fn opened(&self, full: &str, object: Option<Object>) -> io::Result<Option<Object>> {
        match (object, &self.keys) {
            (Some(object), Some(keys)) => Ok(Some(Object { bytes: keys.open(full, &object.bytes)?, tag: object.tag })),
            (object, _) => Ok(object),
        }
    }

    pub fn get(&self, name: &str) -> io::Result<Option<Object>> {
        let (full, kept) = self.names(name);
        self.opened(&full, self.objects.get(&kept)?)
    }

    pub fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        let (full, kept): (Vec<String>, Vec<String>) = names.iter().map(|name| self.names(name)).unzip();
        self.objects.get_many(&kept).into_iter().zip(full).map(|(read, full)| self.opened(&full, read?)).collect()
    }

    pub fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        let (full, kept) = self.names(name);
        let bytes = match &self.keys {
            Some(keys) => keys.seal(&full, &bytes),
            None => bytes,
        };
        self.objects.put(&kept, bytes, when)
    }

    /// `put` for bytes the caller keeps: sealed straight from them, with
    /// no copy made first (a file of tens of MB, in a sandbox's memory).
    pub fn put_from(&self, name: &str, bytes: &[u8], when: When) -> io::Result<Put> {
        let (full, kept) = self.names(name);
        let bytes = match &self.keys {
            Some(keys) => keys.seal(&full, bytes),
            None => bytes.to_vec(),
        };
        self.objects.put(&kept, bytes, when)
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        self.objects.delete(&self.names(name).1)
    }
}

/// The pod's lasting copy.
pub struct Durable {
    objects: Arc<dyn Objects>,
    /// `objects`, as what counts them.
    counted: Arc<room::Counted>,
    prefix: String,
    keys: Option<Arc<Keys>>,
    /// How a journal first kept in this run is kept.
    new: Mode,
    data: PathBuf,
    files: files::Mirror,
    modes: Mutex<()>,
    /// The last rev a device saw of each journal, where something told
    /// the pod (`with_seen`).
    seen: BTreeMap<String, u64>,
}

impl Durable {
    /// The copy in `objects` under `prefix`, of the pod whose data folder
    /// is `data`. Without a key nothing can be encrypted, and that has to
    /// be said: `new` must then be `Plain`.
    pub fn new(objects: Arc<dyn Objects>, prefix: &str, keys: Option<Keys>, new: Mode, data: &Path) -> io::Result<Self> {
        if keys.is_none() && new == Mode::Encrypted {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "No key to keep the journals encrypted with. Give one, or say outright that they are kept plain."));
        }
        let keys = keys.map(Arc::new);
        let prefix = prefix.trim_matches('/').to_owned();
        // Everything kept from here on is counted (room.rs).
        let counted = Arc::new(room::Counted::new(objects, &prefix));
        let objects: Arc<dyn Objects> = counted.clone();
        let pod = format!("{prefix}/pod");
        let files = files::Mirror::new(data, Scope::new(objects.clone(), &pod, keys.clone()), Scope::new(objects.clone(), &format!("{pod}/plain"), None));
        Ok(Self { objects, counted, prefix, keys, new, data: data.to_owned(), files, modes: Mutex::new(()), seen: BTreeMap::new() })
    }

    /// The copy with room for `bytes` in the object store; `None` is no limit.
    pub fn with_room(self, bytes: Option<u64>) -> Self {
        self.counted.set_room(bytes);
        self
    }

    /// What the copy takes of the object store, once counted, and its room.
    pub fn room(&self) -> room::Room {
        self.counted.room()
    }

    /// Counts what the copy takes by listing it (`room::Counted::count`). Blocks.
    pub fn count(&self) -> io::Result<room::Room> {
        self.counted.count()
    }

    /// The copy, refusing a journal kept behind the rev a device saw of it
    /// (an old copy put back).
    pub fn with_seen(mut self, seen: BTreeMap<String, u64>) -> Self {
        self.seen = seen;
        self
    }

    /// Brings the pod's other files back. Into a data folder with no
    /// registry of journals they are all written; one that has it is taken
    /// as it is (a pod started again on the same folders).
    pub fn start(&self) -> io::Result<usize> {
        let fresh = !self.data.join(crate::journals::FILE_NAME).exists();
        self.files.load(fresh)
    }

    /// Keeps what changed among the pod's other files.
    pub fn flush(&self) -> io::Result<files::Flushed> {
        self.files.flush()
    }

    fn read_modes(&self) -> io::Result<BTreeMap<String, Mode>> {
        match std::fs::read(self.data.join(MODES)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{MODES}: {e}"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e),
        }
    }

    /// How the journal `id` is kept: as recorded, or, for one never kept,
    /// as new ones are, which is then recorded and kept at once, before
    /// anything of the journal is.
    pub fn mode(&self, id: &str) -> io::Result<Mode> {
        let _guard = self.modes.lock().unwrap();
        let mut modes = self.read_modes()?;
        if let Some(mode) = modes.get(id) {
            if *mode == Mode::Encrypted && self.keys.is_none() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("The journal {id} is kept encrypted, and the pod was started without the key")));
            }
            return Ok(*mode);
        }
        modes.insert(id.to_owned(), self.new);
        std::fs::create_dir_all(&self.data)?;
        atomic_write(&self.data.join(MODES), &serde_json::to_vec_pretty(&modes).map_err(io::Error::other)?)?;
        self.files.flush()?;
        Ok(self.new)
    }

    /// The journal `id` as kept, at the rev a device saw of it at least.
    pub fn journal(&self, id: &str) -> io::Result<Arc<Kept>> {
        let at_least = self.seen.get(id).copied();
        let keys = match self.mode(id)? {
            Mode::Encrypted => self.keys.clone(),
            Mode::Plain => None,
        };
        Kept::open(Scope::new(self.objects.clone(), &format!("{}/j/{id}", self.prefix), keys), id, at_least)
    }
}
