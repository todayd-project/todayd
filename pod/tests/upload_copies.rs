//! Fewer copies of a file on its way in (docs/epics/private-pod-memory.md,
//! PM-13): a photo of 20 MB put on a private pod took the pod up by about
//! 130 MB in the sandbox. Here the process's allocations are counted (as
//! `history_memory.rs` does), from a body already received, as the handler
//! has it, to the put answered. The object store keeps a large object's
//! length only: S3's copy is S3's, not the pod's.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    collections::BTreeMap,
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use tempfile::TempDir;
use todayd_pod::{
    durable::{
        Durable, Mode,
        objects::{Object, Objects, Put, When},
        seal::Keys,
    },
    journals, server,
    store::Expect,
};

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

/// An object store that keeps small objects and only the length of a
/// large one.
#[derive(Default)]
struct Lengths {
    objects: Mutex<BTreeMap<String, (Vec<u8>, u64)>>,
    tags: AtomicUsize,
}

impl Objects for Lengths {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        Ok(self.objects.lock().unwrap().get(name).map(|(bytes, tag)| Object { bytes: bytes.clone(), tag: tag.to_string() }))
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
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
        let tag = self.tags.fetch_add(1, Ordering::Relaxed) as u64 + 1;
        let kept = if bytes.len() > 1 << 20 { Vec::new() } else { bytes };
        objects.insert(name.to_owned(), (kept, tag));
        Ok(Put::Done(tag.to_string()))
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.objects.lock().unwrap().remove(name);
        Ok(())
    }
}

#[test]
fn a_photo_of_20_mb_put_on_a_private_pod_rises_under_70_mb() {
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let objects: Arc<dyn Objects> = Arc::new(Lengths::default());
    let durable = Arc::new(Durable::new(objects, "pod", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap());
    durable.start().unwrap();
    let pod = server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable).unwrap();
    let id = journals::add(parent.path(), data.path(), None, "Journal").unwrap().id;
    let journal = pod.journal(&id).unwrap();
    journal.store.put("2026-11-21.md", b"## 09:00\nA photo\n", Expect::New, None, "phone").unwrap();

    // The body as the handler has it, received already.
    let body: Vec<u8> = (0..20u32 << 20).map(|n| (n % 251) as u8).collect();
    let before = HELD.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let put = journal.store.put("attachments/2026-11-21/photo.png", &body, Expect::New, None, "phone").unwrap();
    let rise = PEAK.load(Ordering::Relaxed).saturating_sub(before) >> 20;
    eprintln!("a photo of 20 MB put: the process rose by {rise} MB above the body");
    assert!(matches!(put, todayd_pod::store::Put::Stored(_)), "{put:?}");
    assert!(rise < 70, "the put rose by {rise} MB");
}
