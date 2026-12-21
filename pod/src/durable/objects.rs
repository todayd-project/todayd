//! Where the pod's lasting copy is kept: named objects, read and written
//! whole. S3 is the real one (s3.rs); `Memory` stands in for it in tests,
//! and can refuse writes or be put back to an earlier state, as a host
//! could.

use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{
        Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

/// An object as read: its bytes, and a tag that changes with every write
/// (S3's ETag), to write on the condition that nobody else has.
pub struct Object {
    pub bytes: Vec<u8>,
    pub tag: String,
}

/// The condition of a write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    Always,
    /// No object has the name yet.
    Absent,
    /// The object is still the one read with this tag.
    Tag(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Put {
    /// Written; its new tag.
    Done(String),
    /// The condition didn't hold: someone else wrote first.
    Refused,
}

/// Gets in flight at once at most, for a store whose gets go out together
/// (S3): an unlock of five years' text asks for 2,326 objects, each a
/// connection while in flight (docs/epics/private-pod-memory.md, PM-9).
pub const GETS_AT_ONCE: usize = 32;

/// `get_many` for a store whose gets go out together: `send` starts one,
/// `wait` has its answer. At most `at_once` are started and not yet
/// waited for; the answers come in the order asked.
pub fn bounded<W, T>(names: &[String], at_once: usize, send: impl Fn(&str) -> W, wait: impl Fn(W, &str) -> T) -> Vec<T> {
    let at_once = at_once.max(1);
    let mut out = Vec::with_capacity(names.len());
    let mut flying: VecDeque<(W, &str)> = VecDeque::new();
    for name in names {
        if flying.len() >= at_once {
            let (w, n) = flying.pop_front().expect("one in flight");
            out.push(wait(w, n));
        }
        flying.push_back((send(name), name));
    }
    out.extend(flying.into_iter().map(|(w, n)| wait(w, n)));
    out
}

/// The interface is synchronous, as the store is (areas/storage.md,
/// Decisions): the pod calls it off its async threads.
pub trait Objects: Send + Sync {
    fn get(&self, name: &str) -> io::Result<Option<Object>>;

    /// Several at once, in the order asked: a start reads its packs together.
    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        names.iter().map(|name| self.get(name)).collect()
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put>;

    /// Deletes the object; one already gone is no error.
    fn delete(&self, name: &str) -> io::Result<()>;

    /// Every object whose name starts with `prefix`: its name and its size
    /// as kept. For counting what is taken (room.rs); nothing is found by
    /// listing. A store that can't list says so.
    fn list(&self, _prefix: &str, _each: &mut dyn FnMut(&str, u64)) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "This object store can't be listed"))
    }
}

/// Objects in memory.
#[derive(Default)]
pub struct Memory {
    objects: Mutex<BTreeMap<String, (Vec<u8>, u64)>>,
    tags: AtomicU64,
    /// Writes left before every write fails (`fail_after`).
    left: Mutex<Option<usize>>,
    pub puts: AtomicUsize,
    pub gets: AtomicUsize,
}

impl Memory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets `writes` more writes through, then fails every one: a pod
    /// killed in the middle of a save. `None` lets all through again.
    pub fn fail_after(&self, writes: Option<usize>) {
        *self.left.lock().unwrap() = writes;
    }

    /// Every object's name.
    pub fn names(&self) -> Vec<String> {
        self.objects.lock().unwrap().keys().cloned().collect()
    }

    /// An object's bytes as kept, with no check.
    pub fn raw(&self, name: &str) -> Option<Vec<u8>> {
        self.objects.lock().unwrap().get(name).map(|(bytes, _)| bytes.clone())
    }

    /// Replaces an object's bytes behind the pod's back.
    pub fn set_raw(&self, name: &str, bytes: Vec<u8>) {
        let tag = self.tags.fetch_add(1, Ordering::Relaxed) + 1;
        self.objects.lock().unwrap().insert(name.to_owned(), (bytes, tag));
    }

    /// Everything kept now, to put back later (`restore`).
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        self.objects.lock().unwrap().iter().map(|(name, (bytes, _))| (name.clone(), bytes.clone())).collect()
    }

    /// Puts an earlier state back, as a host could.
    pub fn restore(&self, snapshot: &BTreeMap<String, Vec<u8>>) {
        let mut objects = self.objects.lock().unwrap();
        objects.clear();
        for (name, bytes) in snapshot {
            let tag = self.tags.fetch_add(1, Ordering::Relaxed) + 1;
            objects.insert(name.clone(), (bytes.clone(), tag));
        }
    }

    /// The bytes kept, all objects together.
    pub fn size(&self) -> usize {
        self.objects.lock().unwrap().values().map(|(bytes, _)| bytes.len()).sum()
    }
}

impl Objects for Memory {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        self.gets.fetch_add(1, Ordering::Relaxed);
        Ok(self.objects.lock().unwrap().get(name).map(|(bytes, tag)| Object { bytes: bytes.clone(), tag: tag.to_string() }))
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        if let Some(left) = self.left.lock().unwrap().as_mut() {
            if *left == 0 {
                return Err(io::Error::other("The object store is gone"));
            }
            *left -= 1;
        }
        self.puts.fetch_add(1, Ordering::Relaxed);
        let mut objects = self.objects.lock().unwrap();
        let current = objects.get(name).map(|(_, tag)| tag.to_string());
        let holds = match &when {
            When::Always => true,
            When::Absent => current.is_none(),
            When::Tag(tag) => current.as_ref() == Some(tag),
        };
        if !holds {
            return Ok(Put::Refused);
        }
        let tag = self.tags.fetch_add(1, Ordering::Relaxed) + 1;
        objects.insert(name.to_owned(), (bytes, tag));
        Ok(Put::Done(tag.to_string()))
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.objects.lock().unwrap().remove(name);
        Ok(())
    }

    fn list(&self, prefix: &str, each: &mut dyn FnMut(&str, u64)) -> io::Result<()> {
        for (name, (bytes, _)) in self.objects.lock().unwrap().range(prefix.to_owned()..).take_while(|(name, _)| name.starts_with(prefix)) {
            each(name, bytes.len() as u64);
        }
        Ok(())
    }
}
