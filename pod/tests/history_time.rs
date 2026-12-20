//! A note's history listed in time on a private pod
//! (docs/epics/private-pod-memory.md, PM-12): 2,000 versions took more than
//! the client's 30 s on the host. Here every read of the object store
//! waits 20 ms, about what S3 takes from the host for a small object; its
//! reads together go as S3's do, a bounded number in flight
//! (`objects::bounded`).

use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};

use tempfile::TempDir;
use todayd_pod::{
    agent::notes as pod_notes,
    durable::{
        Durable, Mode,
        objects::{GETS_AT_ONCE, Memory, Object, Objects, Put, When, bounded},
        seal::Keys,
    },
    journals, server,
    store::Expect,
};

const READ: Duration = Duration::from_millis(20);

/// The in-memory store, each read 20 ms away.
struct Far(Memory);

impl Objects for Far {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        std::thread::sleep(READ);
        self.0.get(name)
    }

    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        std::thread::scope(|threads| {
            bounded(
                names,
                GETS_AT_ONCE,
                |name| {
                    let name = name.to_owned();
                    threads.spawn(move || self.get(&name))
                },
                |running, _| running.join().unwrap(),
            )
        })
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        self.0.put(name, bytes, when)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.0.delete(name)
    }
}

const VERSIONS: usize = 2_000;

/// A note of about 40 KB, its version `n`, the agent's: each is listed.
fn note(n: usize) -> String {
    let mut text = format!("# Garden\n\nVersion {n}.\n\n");
    let line = "- The beans by the fence want water every other evening, and the soil a handful of compost.\n";
    while text.len() < 40_000 {
        text.push_str(line);
    }
    text
}

#[test]
fn a_notes_history_of_two_thousand_versions_is_listed_within_three_seconds() {
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let objects: Arc<dyn Objects> = Arc::new(Far(Memory::new()));
    let durable = Arc::new(Durable::new(objects, "pod", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap());
    durable.start().unwrap();
    let pod = server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable.clone()).unwrap();
    let id = journals::add(parent.path(), data.path(), None, "Journal").unwrap().id;
    let journal = pod.journal(&id).unwrap();
    let mut rev = None;
    for n in 0..VERSIONS {
        let expect = rev.map_or(Expect::New, Expect::Rev);
        rev = Some(match journal.store.put("notes/Garden.md", note(n).as_bytes(), expect, None, "agent").unwrap() {
            todayd_pod::store::Put::Stored(rev) => rev,
            other => panic!("{other:?}"),
        });
    }
    durable.flush().unwrap();

    let started = Instant::now();
    let history = pod_notes::history(&journal, "Garden").unwrap();
    let took = started.elapsed();
    eprintln!("history of {VERSIONS} versions, 20 ms a read: {} listed in {} ms", history.versions.len(), took.as_millis());
    assert_eq!(history.versions.len(), VERSIONS - 1);
    assert!(took < Duration::from_secs(3), "{} ms", took.as_millis());
}
