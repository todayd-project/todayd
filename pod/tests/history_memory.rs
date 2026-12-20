//! A note's history read on a private pod without every version in memory
//! at once (docs/epics/private-pod-memory.md, PM-6). In a file of its own,
//! since it counts the process's allocations: the stress run saw a sandbox
//! go silent at 5,000 versions, and the code read every version's bytes
//! and document before keeping the few it lists.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use tempfile::TempDir;
use todayd_pod::{
    agent::notes as pod_notes,
    durable::{Durable, Mode, objects::{Memory, Objects}, seal::Keys},
    journals, server,
    store::Expect,
};

/// The system's allocator, counting the bytes held and their most since
/// `PEAK` was last set.
struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = HELD.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if !q.is_null() {
            if size > layout.size() {
                let now = HELD.fetch_add(size - layout.size(), Ordering::Relaxed) + size - layout.size();
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                HELD.fetch_sub(layout.size() - size, Ordering::Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// How much more than it held before `f` the process held at most while
/// `f` ran, in MB.
fn rise<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = HELD.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let out = f();
    (out, PEAK.load(Ordering::Relaxed).saturating_sub(before) >> 20)
}

const VERSIONS: usize = 2_000;

/// A note of about 40 KB, its version `n`: each differs from the one
/// before, and each is the agent's, so each is listed.
fn note(n: usize) -> String {
    let mut text = format!("# Garden\n\nVersion {n}.\n\n");
    let line = "- The beans by the fence want water every other evening, and the soil a handful of compost.\n";
    while text.len() < 40_000 {
        text.push_str(line);
    }
    text
}

#[test]
fn a_notes_history_of_two_thousand_versions_is_read_without_holding_them_all() {
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let objects: Arc<dyn Objects> = Arc::new(Memory::new());
    let durable = Arc::new(Durable::new(objects, "pod", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap());
    durable.start().unwrap();
    let pod = server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable.clone()).unwrap();
    let id = journals::add(parent.path(), data.path(), None, "Journal").unwrap().id;
    let journal = pod.journal(&id).unwrap();
    let path = "notes/Garden.md";
    let mut rev = None;
    for n in 0..VERSIONS {
        let expect = rev.map_or(Expect::New, Expect::Rev);
        rev = Some(match journal.store.put(path, note(n).as_bytes(), expect, None, "agent").unwrap() {
            todayd_pod::store::Put::Stored(rev) => rev,
            other => panic!("{other:?}"),
        });
    }
    durable.flush().unwrap();

    let (history, mb) = rise(|| pod_notes::history(&journal, "Garden").unwrap());
    eprintln!("history of {VERSIONS} versions: {} listed, the process rose by {mb} MB", history.versions.len());
    assert_eq!(history.versions.len(), VERSIONS - 1);
    assert!(mb < 20, "the history rose by {mb} MB");

    let oldest = history.versions.last().unwrap().rev;
    let (version, mb) = rise(|| pod_notes::version(&journal, "Garden", oldest).unwrap());
    eprintln!("one version read: the process rose by {mb} MB");
    assert!(version.document.contains("Version 0."));
    assert!(mb < 20, "reading one version rose by {mb} MB");
}
