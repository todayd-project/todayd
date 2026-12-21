//! How much of the object store a pod's lasting copy takes, and how much
//! it may (docs/epics/beta-seeded-key.md, LIMIT-5; the developer,
//! 2026-12-21: a hosted pod has room for so many bytes, and everything of
//! the account's that S3 keeps counts, its history too).
//!
//! Nothing but a listing knows all of it: what a save killed midway left
//! behind is named by no index. So the pod lists its prefix once, in the
//! background after a start (`Counted::count`), and counts its own writes
//! and deletions from then on. Until the listing is in, what is taken
//! isn't known, and nothing is refused for room.
//!
//! An object is remembered as a hash of its name and its size: a pod at
//! its room has tens of thousands of objects, and their names would be
//! megabytes of a sandbox's memory.
//!
//! The room is said by whoever starts the pod's session (`set_room`), so a
//! device that wants more can lie; who runs the bucket counts it again.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use super::objects::{Object, Objects, Put, When};

/// What is taken, once counted, and the room there is, where one was said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Room {
    pub used: Option<u64>,
    pub room: Option<u64>,
}

impl Room {
    /// Whether `more` bytes would go over the room. Never while either
    /// number is unknown.
    pub fn over_with(&self, more: u64) -> bool {
        matches!((self.used, self.room), (Some(used), Some(room)) if used.saturating_add(more) > room)
    }

    pub fn full(&self) -> bool {
        self.over_with(0)
    }
}

#[derive(Default)]
struct Count {
    /// Each object known, by the hash of its name: its size.
    sizes: HashMap<u64, u64>,
    bytes: u64,
    /// The listing is in: `bytes` is all of it.
    listed: bool,
    /// Written or deleted before the listing is in: what the listing says
    /// of these is older than what is known.
    touched: HashSet<u64>,
}

impl Count {
    fn set(&mut self, name: u64, size: Option<u64>) {
        let was = match size {
            Some(size) => self.sizes.insert(name, size),
            None => self.sizes.remove(&name),
        };
        self.bytes = self.bytes - was.unwrap_or(0) + size.unwrap_or(0);
    }
}

/// An object store that counts what is kept under `prefix`.
pub struct Counted {
    inner: Arc<dyn Objects>,
    prefix: String,
    count: Mutex<Count>,
    /// The room in bytes; 0 is none said.
    room: AtomicU64,
}

fn hashed(name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

impl Counted {
    pub fn new(inner: Arc<dyn Objects>, prefix: &str) -> Self {
        Self { inner, prefix: format!("{}/", prefix.trim_matches('/')), count: Mutex::default(), room: AtomicU64::new(0) }
    }

    /// Says how many bytes there is room for; `None` is no limit.
    pub fn set_room(&self, bytes: Option<u64>) {
        self.room.store(bytes.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn room(&self) -> Room {
        let count = self.count.lock().unwrap();
        let room = self.room.load(Ordering::Relaxed);
        Room { used: count.listed.then_some(count.bytes), room: (room > 0).then_some(room) }
    }

    /// Lists the prefix and takes what it says, but for the objects
    /// written or deleted since this pod started: of those it knows more.
    /// Blocks for the listing, a request per thousand objects.
    pub fn count(&self) -> io::Result<Room> {
        let mut found: Vec<(u64, u64)> = Vec::new();
        self.inner.list(&self.prefix, &mut |name, size| found.push((hashed(name), size)))?;
        let mut count = self.count.lock().unwrap();
        let mut seen: HashSet<u64> = HashSet::with_capacity(found.len());
        for (name, size) in found {
            seen.insert(name);
            if !count.touched.contains(&name) {
                count.set(name, Some(size));
            }
        }
        // Counted before and no longer listed: gone by another hand.
        if count.listed {
            let gone: Vec<u64> = count.sizes.keys().filter(|name| !seen.contains(name) && !count.touched.contains(name)).copied().collect();
            for name in gone {
                count.set(name, None);
            }
        }
        count.listed = true;
        count.touched.clear();
        drop(count);
        Ok(self.room())
    }

    fn wrote(&self, name: &str, size: Option<u64>) {
        if !name.starts_with(&self.prefix) {
            return;
        }
        let name = hashed(name);
        let mut count = self.count.lock().unwrap();
        count.touched.insert(name);
        count.set(name, size);
    }
}

impl Objects for Counted {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        self.inner.get(name)
    }

    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        self.inner.get_many(names)
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        let size = bytes.len() as u64;
        let put = self.inner.put(name, bytes, when)?;
        if matches!(put, Put::Done(_)) {
            self.wrote(name, Some(size));
        }
        Ok(put)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)?;
        self.wrote(name, None);
        Ok(())
    }

    fn list(&self, prefix: &str, each: &mut dyn FnMut(&str, u64)) -> io::Result<()> {
        self.inner.list(prefix, each)
    }
}

#[cfg(test)]
mod tests {
    use super::super::objects::Memory;
    use super::*;

    fn counted() -> (Arc<Memory>, Counted) {
        let memory = Arc::new(Memory::new());
        let counted = Counted::new(memory.clone(), "pods/mine");
        (memory, counted)
    }

    #[test]
    fn nothing_is_known_and_nothing_is_full_until_the_listing_is_in() {
        let (memory, counted) = counted();
        memory.set_raw("pods/mine/a", vec![0; 700]);
        counted.set_room(Some(1000));
        counted.put("pods/mine/b", vec![0; 600], When::Always).unwrap();
        assert_eq!(counted.room(), Room { used: None, room: Some(1000) });
        assert!(!counted.room().full());
        assert_eq!(counted.count().unwrap(), Room { used: Some(1300), room: Some(1000) });
        assert!(counted.room().full());
    }

    #[test]
    fn what_another_account_keeps_isnt_counted() {
        let (memory, counted) = counted();
        memory.set_raw("pods/mine/a", vec![0; 10]);
        memory.set_raw("pods/mine-too/a", vec![0; 1000]);
        memory.set_raw("pods/other/a", vec![0; 1000]);
        assert_eq!(counted.count().unwrap().used, Some(10));
    }

    #[test]
    fn writes_and_deletions_are_counted_as_they_are_made() {
        let (memory, counted) = counted();
        memory.set_raw("pods/mine/old", vec![0; 100]);
        counted.count().unwrap();
        counted.put("pods/mine/new", vec![0; 50], When::Always).unwrap();
        assert_eq!(counted.room().used, Some(150));
        // Written over: its new size, not both.
        counted.put("pods/mine/new", vec![0; 20], When::Always).unwrap();
        assert_eq!(counted.room().used, Some(120));
        // A write refused for its condition changes nothing.
        assert_eq!(counted.put("pods/mine/new", vec![0; 90], When::Absent).unwrap(), Put::Refused);
        counted.delete("pods/mine/old").unwrap();
        counted.delete("pods/mine/never").unwrap();
        assert_eq!(counted.room().used, Some(20));
        assert_eq!(memory.size(), 20);
    }

    #[test]
    fn a_listing_doesnt_undo_what_was_written_while_it_ran() {
        let (memory, counted) = counted();
        memory.set_raw("pods/mine/changed", vec![0; 100]);
        memory.set_raw("pods/mine/deleted", vec![0; 100]);
        memory.set_raw("pods/mine/kept", vec![0; 100]);
        // As if the listing had read these three, then the pod wrote.
        let mut found = Vec::new();
        memory.list("pods/mine/", &mut |name, size| found.push((name.to_owned(), size))).unwrap();
        counted.put("pods/mine/changed", vec![0; 10], When::Always).unwrap();
        counted.delete("pods/mine/deleted").unwrap();
        memory.set_raw("pods/mine/changed", vec![0; 100]);
        memory.set_raw("pods/mine/deleted", vec![0; 100]);
        assert_eq!(counted.count().unwrap().used, Some(110));
    }

    #[test]
    fn a_second_listing_drops_what_went_by_another_hand() {
        let (memory, counted) = counted();
        memory.set_raw("pods/mine/a", vec![0; 100]);
        memory.set_raw("pods/mine/b", vec![0; 100]);
        counted.count().unwrap();
        memory.delete("pods/mine/b").unwrap();
        assert_eq!(counted.count().unwrap().used, Some(100));
    }

    #[test]
    fn room_is_over_only_with_both_numbers() {
        assert!(Room { used: Some(90), room: Some(100) }.over_with(11));
        assert!(!Room { used: Some(90), room: Some(100) }.over_with(10));
        assert!(!Room { used: None, room: Some(100) }.over_with(1000));
        assert!(!Room { used: Some(90), room: None }.over_with(1000));
    }
}
