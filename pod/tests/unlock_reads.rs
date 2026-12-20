//! An unlock reads a bounded number of objects at a time
//! (docs/epics/private-pod-memory.md, PM-9). S3 asks for many objects
//! together, each a connection while in flight; an unlock of five years'
//! text asked for 2,326 at once and ran out of files. The in-memory store
//! answers one after another, so the count is taken in a stand-in that
//! asks as S3 does, through the same bound (`objects::bounded`).

use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use tempfile::TempDir;
use todayd_core::sync::sha256_hex;
use todayd_pod::{
    durable::{
        Kept, Record, Scope,
        objects::{GETS_AT_ONCE, Memory, Object, Objects, Put, When, bounded},
        seal::Keys,
    },
    store,
};

/// The in-memory store, its gets started and waited for as S3's are,
/// counting how many are in flight.
struct InFlight {
    inner: Arc<Memory>,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Objects for InFlight {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        self.inner.get(name)
    }

    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        bounded(
            names,
            GETS_AT_ONCE,
            |name| {
                let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(now, Ordering::SeqCst);
                name.to_owned()
            },
            |name, _| {
                self.now.fetch_sub(1, Ordering::SeqCst);
                self.inner.get(&name)
            },
        )
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        self.inner.put(name, bytes, when)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

const KEY: [u8; 32] = [7; 32];
const FILES: usize = 3_000;

fn scope(objects: Arc<dyn Objects>) -> Scope {
    Scope::new(objects, "pod/j/j1", Some(Arc::new(Keys::new(&KEY))))
}

#[test]
fn an_unlock_of_3000_objects_apart_has_at_most_32_in_flight() {
    // A journal of this month's files, none packed yet: every one a
    // content apart, read one by one at the unlock.
    let memory = Arc::new(Memory::new());
    let kept = Kept::open(scope(memory.clone()), "j1", None).unwrap();
    let mut files = BTreeMap::new();
    for n in 0..FILES {
        let path = format!("notes/2026-11-01 Note {n:04}.md");
        let bytes = format!("# Note {n}\nA few words of note {n}.\n").into_bytes();
        let sha256 = sha256_hex(&bytes);
        kept.put_content(&sha256, &bytes);
        files.insert(path, Record { rev: n as u64 + 1, sha256, size: bytes.len() as u64, deleted: false, by: None });
    }
    kept.commit(FILES as u64, &files).unwrap();
    drop(kept);

    // The unlock: the journal opened and written into empty folders.
    let objects = Arc::new(InFlight { inner: memory, now: AtomicUsize::new(0), most: AtomicUsize::new(0) });
    let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let kept = Kept::open(scope(objects.clone()), "j1", None).unwrap();
    let loaded = store::prepare(&journal.path().join("j"), data.path(), &kept, "2026-11").unwrap().expect("loaded from the store");
    assert_eq!(loaded.apart, FILES);
    assert!(journal.path().join("j/notes/2026-11-01 Note 2999.md").exists());

    let most = objects.most.load(Ordering::SeqCst);
    eprintln!("At most {most} gets in flight for {FILES} objects apart");
    assert!(most <= 32, "{most} gets in flight at once");
    assert_eq!(objects.now.load(Ordering::SeqCst), 0);
}
