//! A pod with no disk of its own: everything it must not lose is in an
//! object store (docs/epics/private-pod-store.md, PP-B1), here one in
//! memory that can fail, be changed, and be put back to an earlier state,
//! as a host could. The same against a real bucket: `kept_s3.rs`.

use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, atomic::Ordering},
};

use tempfile::TempDir;
use todayd_core::sync::{api::Listing, sha256_hex};
use todayd_pod::{
    durable::{
        Durable, Kept, Mode, Scope,
        objects::{Memory, Objects},
        seal::Keys,
    },
    store::{self, Expect, Put, Store},
};

const KEY: [u8; 32] = [7; 32];
const NOW: &str = "2026-11";

/// A pod's store of one journal, on folders of its own.
struct Pod {
    journal: TempDir,
    _data: TempDir,
    store: Store,
    kept: Arc<Kept>,
}

fn scope(objects: &Arc<Memory>, key: Option<[u8; 32]>) -> Scope {
    Scope::new(objects.clone(), "pod/j/j1", key.map(|k| Arc::new(Keys::new(&k))))
}

/// A pod started from nothing but the object store (and the key).
fn start_with(objects: &Arc<Memory>, key: Option<[u8; 32]>, at_least: Option<u64>) -> io::Result<Pod> {
    let (journal, data) = (TempDir::new()?, TempDir::new()?);
    let kept = Kept::open(scope(objects, key), "j1", at_least)?;
    store::prepare(journal.path(), data.path(), &kept, NOW)?;
    let store = Store::kept(journal.path(), data.path(), kept.clone());
    Ok(Pod { journal, _data: data, store, kept })
}

fn start(objects: &Arc<Memory>) -> Pod {
    start_with(objects, Some(KEY), None).unwrap()
}

impl Pod {
    fn put(&self, path: &str, text: &str) -> u64 {
        match self.try_put(path, text).unwrap() {
            Put::Stored(rev) => rev,
            other => panic!("{path}: {other:?}"),
        }
    }

    /// Writes over whatever version the pod has.
    fn try_put(&self, path: &str, text: &str) -> io::Result<Put> {
        let rev = self.store.list()?.files.iter().find(|f| f.path == path && !f.deleted).map(|f| f.rev);
        self.store.put(path, text.as_bytes(), rev.map_or(Expect::New, Expect::Rev), None, "desk")
    }

    fn text(&self, path: &str) -> Option<String> {
        self.store.read(path).unwrap().map(|(bytes, _)| String::from_utf8(bytes).unwrap())
    }

    fn on_disk(&self, path: &str) -> bool {
        self.journal.path().join(path).exists()
    }
}

fn files(listing: &Listing) -> BTreeMap<String, (u64, String, bool)> {
    listing.files.iter().map(|f| (f.path.clone(), (f.rev, f.sha256.clone(), f.deleted))).collect()
}

#[test]
fn a_journal_comes_back_from_the_object_store_alone() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.put("2026-09-30.md", "## 09:00\nSeptember\n");
    pod.put("2026-11-17.md", "## 09:00\nYesterday\n");
    pod.put("2026-11-18.md", "## 09:00\nFirst\n");
    pod.put("2026-11-18.md", "## 09:00\nFirst\n\n## 10:00\nSecond\n");
    pod.put("notes/Trips.md", "# Trips\nKotor in spring\n");
    pod.put("attachments/2026-11-18/photo.png", "not really a png");
    let gone = pod.put("2026-11-16.md", "## 08:00\nA mistake\n");
    pod.store.delete("2026-11-16.md", gone, "desk").unwrap();
    let before = pod.store.list().unwrap();
    drop(pod);

    // New folders, the same key and bucket.
    let pod = start(&objects);
    let after = pod.store.list().unwrap();
    assert_eq!(after.rev, before.rev);
    assert_eq!(files(&after), files(&before));
    assert_eq!(pod.text("2026-11-18.md").as_deref(), Some("## 09:00\nFirst\n\n## 10:00\nSecond\n"));
    assert_eq!(pod.text("2026-09-30.md").as_deref(), Some("## 09:00\nSeptember\n"));
    assert_eq!(pod.text("notes/Trips.md").as_deref(), Some("# Trips\nKotor in spring\n"));
    assert_eq!(pod.text("2026-11-16.md"), None);
    // The text is in the folder, as the pod's code expects; an attachment
    // is left in the object store until asked for, and is no deletion.
    assert!(pod.on_disk("2026-11-18.md") && pod.on_disk("notes/Trips.md"));
    assert!(!pod.on_disk("attachments/2026-11-18/photo.png"));
    assert_eq!(pod.text("attachments/2026-11-18/photo.png").as_deref(), Some("not really a png"));
    assert_eq!(files(&pod.store.list().unwrap()), files(&before));

    // Revs go on from where they were, and an earlier version is still
    // there to merge from: another device's copy of the first version.
    let first = sha256_hex(b"## 09:00\nFirst\n");
    let other = "## 09:00\nFirst\n\n## 09:30\nFrom the phone\n";
    let rev = before.files.iter().find(|f| f.path == "2026-11-18.md").unwrap().rev;
    let merged = pod.store.put("2026-11-18.md", other.as_bytes(), Expect::Rev(rev - 1), Some(&first), "phone").unwrap();
    assert_eq!(merged, Put::Merged(before.rev + 1));
    let text = pod.text("2026-11-18.md").unwrap();
    assert!(text.contains("From the phone") && text.contains("Second"), "{text}");
}

#[test]
fn a_part_of_the_prompts_log_is_never_in_the_folder_and_is_read_when_asked_for() {
    // CRED-8: a sandbox's folder is memory; a part is for a computer's copy.
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    let part = ".todayd/prompts/2026-11-27/09-30-05.jsonl";
    pod.put(part, "{\"ask\":{}}\n");
    pod.put(".todayd/usage/2026-11-27/09-30-05.jsonl", "{\"what\":\"reply\"}\n");
    assert!(!pod.on_disk(part) && pod.on_disk(".todayd/usage/2026-11-27/09-30-05.jsonl"));
    assert_eq!(pod.text(part).as_deref(), Some("{\"ask\":{}}\n"));
    // Read, it isn't left there either, and isn't taken for deleted.
    assert!(!pod.on_disk(part));
    assert!(files(&pod.store.list().unwrap()).get(part).is_some_and(|f| !f.2));
    drop(pod);
    // A start lays out the usage, and leaves the part in the object store.
    let pod = start(&objects);
    assert!(!pod.on_disk(part) && pod.on_disk(".todayd/usage/2026-11-27/09-30-05.jsonl"));
    assert_eq!(pod.text(part).as_deref(), Some("{\"ask\":{}}\n"));
}

#[test]
fn the_object_store_holds_nothing_readable() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.put("2026-11-18.md", "## 09:00\nA secret about Kotor\n");
    pod.put("notes/Kotor.md", "# Kotor\nA secret\n");
    pod.put("2026-09-30.md", "## 09:00\nAn old secret\n");
    drop(pod);
    // September is packed at the next start.
    drop(start(&objects));
    assert!(!objects.names().is_empty());
    for name in objects.names() {
        let bytes = objects.raw(&name).unwrap();
        for word in ["secret", "Kotor", "2026-11-18", "notes", "desk", "sha256"] {
            assert!(!name.contains(word), "{name}");
            assert!(!bytes.windows(word.len()).any(|w| w == word.as_bytes()), "{word} in {name}");
        }
    }
}

#[test]
fn a_pod_killed_in_the_middle_of_a_save_loses_nothing_it_confirmed() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.put("2026-11-18.md", "## 09:00\nConfirmed\n");
    let confirmed = pod.store.list().unwrap();
    drop(pod);

    // Killed after the content, after the index, and before anything: the
    // device hears an error each time, and the journal is as it was.
    for writes in [0, 1, 2] {
        let pod = start(&objects);
        objects.fail_after(Some(writes));
        assert!(pod.try_put("2026-11-18.md", "## 09:00\nConfirmed\n\n## 10:00\nNever confirmed\n").is_err(), "{writes} writes");
        drop(pod);
        objects.fail_after(None);
        let pod = start(&objects);
        assert_eq!(files(&pod.store.list().unwrap()), files(&confirmed), "{writes} writes");
        assert_eq!(pod.text("2026-11-18.md").as_deref(), Some("## 09:00\nConfirmed\n"));
    }

    // The device sends it again, and it is kept.
    let pod = start(&objects);
    let rev = pod.put("2026-11-18.md", "## 09:00\nConfirmed\n\n## 10:00\nSent again\n");
    drop(pod);
    let pod = start(&objects);
    assert_eq!(pod.store.list().unwrap().rev, rev);
    assert!(pod.text("2026-11-18.md").unwrap().contains("Sent again"));
}

#[test]
fn a_save_the_pod_could_not_keep_is_kept_by_the_next() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.put("2026-11-18.md", "one\n");
    // Its content is kept, its index is not.
    objects.fail_after(Some(1));
    let written = std::fs::metadata(pod.journal.path().join("2026-11-18.md")).unwrap().modified().unwrap();
    assert!(pod.try_put("2026-11-18.md", "two\n").is_err());
    objects.fail_after(None);
    // As when both were written in one tick of the clock: the same size at
    // the same time, which made this test fail once in some hundreds of
    // runs. Only its hash tells the file from the one the index names.
    std::fs::File::options().write(true).open(pod.journal.path().join("2026-11-18.md")).unwrap().set_modified(written).unwrap();
    // The same pod goes on: the file it wrote and couldn't keep is found
    // in its folder, and kept with the next change.
    pod.put("2026-11-17.md", "another day\n");
    drop(pod);
    let pod = start(&objects);
    assert_eq!(pod.text("2026-11-18.md").as_deref(), Some("two\n"));
    assert_eq!(pod.text("2026-11-17.md").as_deref(), Some("another day\n"));
}

#[test]
fn an_old_copy_put_back_is_refused_by_the_rev_a_device_saw() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.put("2026-11-18.md", "## 09:00\nMorning\n");
    let old = objects.snapshot();
    let rev = pod.put("2026-11-18.md", "## 09:00\nMorning\n\n## 18:00\nEvening\n");
    drop(pod);
    let now = objects.snapshot();

    // The host puts the morning's bucket back: everything in it is whole
    // and rightly sealed, and only what a device remembers tells.
    objects.restore(&old);
    let error = start_with(&objects, Some(KEY), Some(rev)).err().expect("refused");
    assert!(error.to_string().contains("old copy"), "{error}");
    // The manifest alone put back, the rest as it is now: the same.
    let manifest = old.iter().find(|(name, bytes)| now.get(*name).is_some_and(|b| b != *bytes)).expect("the manifest is the one object written over");
    objects.restore(&now);
    objects.set_raw(manifest.0, manifest.1.clone());
    assert!(start_with(&objects, Some(KEY), Some(rev)).is_err());
    // As it was left, it is taken.
    objects.restore(&now);
    assert!(start_with(&objects, Some(KEY), Some(rev)).is_ok());
}

/// Every object changed in turn, by one bit, in a journal kept `key`ed or
/// plain: a start, or the first read of what was changed, refuses it.
fn every_changed_object_is_refused(key: Option<[u8; 32]>) {
    let objects = Arc::new(Memory::new());
    let pod = start_with(&objects, key, None).unwrap();
    pod.put("2026-09-30.md", "## 09:00\nSeptember\n");
    pod.put("2026-11-18.md", "## 09:00\nToday\n");
    pod.put("attachments/2026-11-18/photo.png", "not really a png");
    drop(pod);
    // Packs September.
    drop(start_with(&objects, key, None).unwrap());
    let whole = objects.snapshot();
    assert!(whole.len() >= 7, "{:?}", whole.keys());
    for (name, bytes) in &whole {
        objects.restore(&whole);
        let mut changed = bytes.clone();
        let at = changed.len() / 2;
        changed[at] ^= 1;
        objects.set_raw(name, changed);
        let refused = match start_with(&objects, key, None) {
            Err(_) => true,
            // Read when asked for: an attachment, an earlier version.
            Ok(pod) => {
                let past = ["## 09:00\nSeptember\n", "## 09:00\nToday\n"].iter().any(|text| {
                    let base = sha256_hex(text.as_bytes());
                    pod.store.put("2026-11-18.md", b"x\n", Expect::Rev(0), Some(&base), "phone").is_err()
                });
                pod.store.read("attachments/2026-11-18/photo.png").is_err() || past
            }
        };
        assert!(refused, "{name} changed and taken");
    }
}

#[test]
fn a_changed_object_is_refused() {
    every_changed_object_is_refused(Some(KEY));
}

#[test]
fn a_changed_object_of_a_plain_journal_is_refused_too_but_for_its_manifest() {
    // With no key nothing vouches for the manifest; everything it leads to
    // is still held to its hash.
    let objects = Arc::new(Memory::new());
    let pod = start_with(&objects, None, None).unwrap();
    pod.put("2026-09-30.md", "## 09:00\nSeptember\n");
    pod.put("2026-11-18.md", "## 09:00\nToday\n");
    drop(pod);
    drop(start_with(&objects, None, None).unwrap());
    let whole = objects.snapshot();
    // Plain: the names say what they are, and the text is there to read.
    assert!(whole.contains_key("pod/j/j1/manifest"));
    assert!(whole.iter().any(|(name, bytes)| name.starts_with("pod/j/j1/pack/2026-09/") && bytes == b"## 09:00\nSeptember\n"));
    for (name, bytes) in whole.iter().filter(|(name, _)| !name.ends_with("/manifest")) {
        objects.restore(&whole);
        let mut changed = bytes.clone();
        changed[0] ^= 1;
        objects.set_raw(name, changed);
        let refused = match start_with(&objects, None, None) {
            Err(_) => true,
            Ok(pod) => [&b"## 09:00\nSeptember\n"[..], b"## 09:00\nToday\n"].iter().any(|text| pod.store.put("2026-11-18.md", b"x\n", Expect::Rev(0), Some(&sha256_hex(text)), "phone").is_err()),
        };
        assert!(refused, "{name} changed and taken");
    }
}

#[test]
fn another_key_reads_nothing() {
    let objects = Arc::new(Memory::new());
    start(&objects).put("2026-11-18.md", "## 09:00\nMine\n");
    // Its names are other names: it finds no journal, and writes beside it.
    let other = start_with(&objects, Some([8; 32]), None).unwrap();
    assert!(other.store.list().unwrap().files.is_empty());
    // The same names read with no key are no manifest.
    let names = objects.names();
    let plain = Arc::new(Memory::new());
    for name in &names {
        plain.set_raw(name, objects.raw(name).unwrap());
    }
    assert!(start_with(&plain, None, None).unwrap().store.list().unwrap().files.is_empty());
}

#[test]
fn two_pods_cant_both_write_a_journal() {
    let objects = Arc::new(Memory::new());
    let first = start(&objects);
    first.put("2026-11-18.md", "one\n");
    let second = start(&objects);
    second.put("2026-11-18.md", "one\ntwo, by the second\n");
    // The first read the journal before the second wrote: it is told, and
    // nothing of the second's is written over.
    let error = first.try_put("2026-11-18.md", "one\ntwo, by the first\n").err().expect("refused");
    assert!(error.to_string().contains("Another pod"), "{error}");
    drop((first, second));
    assert_eq!(start(&objects).text("2026-11-18.md").as_deref(), Some("one\ntwo, by the second\n"));
}

#[test]
fn a_closed_month_is_one_object_to_read_and_a_save_is_three_to_write() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    for month in ["2026-07", "2026-08", "2026-09", "2026-10"] {
        for day in 1..=28 {
            pod.put(&format!("{month}-{day:02}.md"), &format!("## 09:00\n{month} {day}\n"));
        }
    }
    for n in 0..20 {
        pod.put(&format!("notes/Note {n}.md"), &format!("# Note {n}\n"));
    }
    pod.put("2026-11-01.md", "## 09:00\nThis month\n");
    drop(pod);
    // The first start after packs the closed months and the notes.
    drop(start(&objects));

    objects.gets.store(0, Ordering::Relaxed);
    let pod = start(&objects);
    // The manifest, six indexes, five packs, and this month's one day.
    assert_eq!(objects.gets.load(Ordering::Relaxed), 1 + 6 + 5 + 1);
    assert_eq!(pod.store.list().unwrap().files.len(), 4 * 28 + 20 + 1);
    assert_eq!(pod.text("2026-08-15.md").as_deref(), Some("## 09:00\n2026-08 15\n"));
    assert_eq!(pod.text("notes/Note 7.md").as_deref(), Some("# Note 7\n"));

    // A save: its content, its month's index, the manifest. An old day's
    // is the same, whatever the journal's size.
    for (path, text) in [("2026-11-18.md", "## 09:00\nToday\n"), ("2026-08-15.md", "## 09:00\nChanged later\n")] {
        objects.puts.store(0, Ordering::Relaxed);
        pod.put(path, text);
        assert_eq!(objects.puts.load(Ordering::Relaxed), 3, "{path}");
    }
    drop(pod);
    // The old day changed is read apart until its month is packed again,
    // which the next start does.
    let pod = start(&objects);
    assert_eq!(pod.text("2026-08-15.md").as_deref(), Some("## 09:00\nChanged later\n"));
    drop(pod);
    objects.gets.store(0, Ordering::Relaxed);
    let pod = start(&objects);
    assert_eq!(objects.gets.load(Ordering::Relaxed), 1 + 6 + 5 + 2);
    assert_eq!(pod.text("2026-08-15.md").as_deref(), Some("## 09:00\nChanged later\n"));
    assert_eq!(pod.kept.rev(), pod.store.list().unwrap().rev);
}

#[test]
fn thinning_takes_the_contents_no_version_needs_out_of_the_object_store() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    let day = 24 * 3600;
    let clock = Arc::new(std::sync::atomic::AtomicU64::new(1_800_000_000));
    let now = clock.clone();
    pod.store.set_clock(Arc::new(move || now.load(Ordering::Relaxed)));
    // Three versions within the hour, then nine days pass: the last of
    // the hour stays, with the current one.
    pod.put("2026-11-18.md", "one\n");
    pod.put("2026-11-18.md", "one\ntwo\n");
    pod.put("2026-11-18.md", "one\ntwo\nthree\n");
    clock.fetch_add(9 * day, Ordering::Relaxed);
    pod.put("2026-11-18.md", "one\ntwo\nthree\nfour\n");
    let before = objects.names().len();
    let thinned = pod.store.thin().unwrap();
    assert_eq!((thinned.versions, thinned.contents), (2, 2));
    assert_eq!(objects.names().len(), before - 2);
    assert_eq!(pod.kept.content(&sha256_hex(b"one\n")).unwrap(), None);
    assert!(pod.kept.content(&sha256_hex(b"one\ntwo\nthree\n")).unwrap().is_some());
    drop(pod);
    assert_eq!(start(&objects).text("2026-11-18.md").as_deref(), Some("one\ntwo\nthree\nfour\n"));
}

#[test]
fn a_journal_the_pod_already_has_is_kept_with_its_revs_and_history() {
    // A pod with disks, then started with a bucket on the same folders.
    let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let store = Store::new(journal.path(), data.path());
    store.put("2026-11-18.md", b"one\n", Expect::New, None, "desk").unwrap();
    store.put("2026-11-18.md", b"one\ntwo\n", Expect::Rev(1), None, "desk").unwrap();
    let before = store.list().unwrap();
    drop(store);
    let objects = Arc::new(Memory::new());
    let kept = Kept::open(scope(&objects, Some(KEY)), "j1", None).unwrap();
    store::prepare(journal.path(), data.path(), &kept, NOW).unwrap();
    drop(Store::kept(journal.path(), data.path(), kept));

    let pod = start(&objects);
    assert_eq!(files(&pod.store.list().unwrap()), files(&before));
    assert_eq!(pod.kept.content(&sha256_hex(b"one\n")).unwrap().as_deref(), Some(&b"one\n"[..]));
}

#[test]
fn folders_that_are_no_copy_of_what_is_kept_are_refused() {
    let objects = Arc::new(Memory::new());
    start(&objects).put("2026-11-18.md", "kept\n");
    let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    std::fs::write(journal.path().join("2026-11-18.md"), "something else\n").unwrap();
    let kept = Kept::open(scope(&objects, Some(KEY)), "j1", None).unwrap();
    let error = store::prepare(journal.path(), data.path(), &kept, NOW).err().expect("refused");
    assert!(error.to_string().contains("empty folders"), "{error}");
    assert_eq!(std::fs::read_to_string(journal.path().join("2026-11-18.md")).unwrap(), "something else\n");
}

fn held(pod: &Pod) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(pod.journal.path().join("attachments/2026-11-18")) {
        Ok(entries) => entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

#[test]
fn the_folder_holds_attachments_up_to_its_room_and_the_rest_are_read_when_asked_for() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    pod.store.set_room(100);
    let photo = |name: &str| format!("attachments/2026-11-18/{name}");
    let bytes = |letter: &str| letter.repeat(40);
    pod.put("2026-11-18.md", "## 09:00\nThree photos\n");
    pod.put(&photo("a.png"), &bytes("a"));
    pod.put(&photo("b.png"), &bytes("b"));
    assert_eq!(held(&pod), ["a.png", "b.png"]);
    // A third doesn't fit: the one used least lately leaves the folder,
    // and is no deletion.
    pod.put(&photo("c.png"), &bytes("c"));
    assert_eq!(held(&pod), ["b.png", "c.png"]);
    let before = pod.store.list().unwrap();
    assert_eq!(before.files.iter().filter(|f| !f.deleted).count(), 4);

    // Read from the object store, and left in the folder for the next
    // read, in place of the one read least lately.
    let gets = objects.gets.load(Ordering::Relaxed);
    assert_eq!(pod.text(&photo("a.png")), Some(bytes("a")));
    assert_eq!(objects.gets.load(Ordering::Relaxed), gets + 1);
    assert_eq!(held(&pod), ["a.png", "c.png"]);
    assert_eq!(pod.text(&photo("a.png")), Some(bytes("a")));
    assert_eq!(pod.text(&photo("c.png")), Some(bytes("c")));
    assert_eq!(objects.gets.load(Ordering::Relaxed), gets + 1);
    // A read counts as a use: `c` was read after `a`.
    assert_eq!(pod.text(&photo("b.png")), Some(bytes("b")));
    assert_eq!(held(&pod), ["b.png", "c.png"]);

    // One larger than the room is kept and read, and never in the folder.
    pod.put(&photo("large.png"), &"L".repeat(150));
    assert!(!held(&pod).contains(&"large.png".to_owned()));
    assert_eq!(pod.text(&photo("large.png")), Some("L".repeat(150)));
    assert!(!held(&pod).contains(&"large.png".to_owned()));

    // None of it was a change to the journal, and the text stays.
    let after = pod.store.list().unwrap();
    assert_eq!(after.rev, before.rev + 1);
    assert!(pod.on_disk("2026-11-18.md"));
    assert_eq!(after.files.iter().filter(|f| f.deleted).count(), 0);

    // A deletion is one, in the folder or not.
    let rev = |path: &str| pod.store.list().unwrap().files.iter().find(|f| f.path == path).unwrap().rev;
    pod.store.delete(&photo("a.png"), rev(&photo("a.png")), "desk").unwrap();
    pod.store.delete(&photo("b.png"), rev(&photo("b.png")), "desk").unwrap();
    assert_eq!(pod.text(&photo("a.png")), None);
    assert_eq!(pod.text(&photo("b.png")), None);
    assert_eq!(held(&pod), ["c.png"]);
    drop(pod);

    // A pod started from nothing has them all, and none in its folder.
    let pod = start(&objects);
    pod.store.set_room(100);
    assert!(held(&pod).is_empty());
    assert_eq!(pod.text(&photo("c.png")), Some(bytes("c")));
    assert_eq!(pod.text(&photo("large.png")), Some("L".repeat(150)));
    assert_eq!(pod.text(&photo("a.png")), None);
    assert_eq!(held(&pod), ["c.png"]);
}

#[test]
fn a_file_for_the_agent_is_in_the_object_store_before_it_is_answered_and_read_when_asked_for() {
    use todayd_pod::uploads::{self, Place, look, unpack};
    let no_pdf = |_: Vec<u8>| -> Result<Vec<String>, String> { Err("no reader".into()) };
    let objects = Arc::new(Memory::new());
    let pod = start_with(&objects, None, None).unwrap();
    let dir = pod._data.path();
    let at = Place::kept(dir, &pod.kept);
    let csv = b"month,total\njan,10\nfeb,12\n";
    let upload = uploads::add(at, "spend.csv", csv).unwrap().unwrap();
    // Its bytes are in the store, and not in the folder.
    let name = format!("pod/j/j1/upload/{}", upload.id);
    assert_eq!(objects.raw(&name).as_deref(), Some(&csv[..]));
    let home = dir.join("uploads").join(&upload.id);
    assert!(home.join("meta.json").exists() && !home.join("file").exists());
    assert_eq!(uploads::bytes(at, &upload.id).unwrap(), csv);

    // Laid out from the store when the agent looks, once.
    let gets = objects.gets.load(Ordering::Relaxed);
    let text = look::look(at, &upload, &no_pdf).unwrap();
    assert!(text.contains("jan,10"), "{text}");
    assert_eq!(unpack::unpacked(at, &upload.id, &no_pdf).unwrap().files.len(), 1);
    assert_eq!(objects.gets.load(Ordering::Relaxed), gets + 1);

    // Bytes changed in the store are refused.
    let other = uploads::add(at, "notes.txt", b"my notes\n").unwrap().unwrap();
    objects.set_raw(&format!("pod/j/j1/upload/{}", other.id), b"not my notes\n".to_vec());
    let error = unpack::unpacked(at, &other.id, &no_pdf).unwrap_err();
    assert!(error.to_string().contains("isn't the one that was added"), "{error}");

    // Removed, it is gone from the store too.
    assert!(uploads::remove(at, &upload.id).unwrap());
    assert_eq!(objects.raw(&name), None);

    // A file the folder holds whole, from before the pod kept a copy,
    // goes to the store when the journal is opened.
    let old = uploads::add(dir, "old.txt", b"from before\n").unwrap().unwrap();
    assert!(dir.join("uploads").join(&old.id).join("file").exists());
    assert_eq!(uploads::keep_local(at).unwrap(), 1);
    assert!(!dir.join("uploads").join(&old.id).join("file").exists());
    assert_eq!(objects.raw(&format!("pod/j/j1/upload/{}", old.id)).as_deref(), Some(&b"from before\n"[..]));
    assert_eq!(uploads::bytes(at, &old.id).unwrap(), b"from before\n");
}

/// The pod's lasting copy, on a data folder of its own.
fn durable(objects: &Arc<Memory>, key: Option<[u8; 32]>, new: Mode) -> io::Result<(Durable, TempDir)> {
    let data = TempDir::new()?;
    let durable = Durable::new(objects.clone(), "pod", key.map(|k| Keys::new(&k)), new, data.path())?;
    durable.start()?;
    Ok((durable, data))
}

#[test]
fn the_pods_other_files_come_back_a_few_seconds_behind() {
    let objects = Arc::new(Memory::new());
    let (pod, data) = durable(&objects, Some(KEY), Mode::Encrypted).unwrap();
    let write = |dir: &TempDir, path: &str, text: &str| {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    };
    write(&data, "journals.json", r#"{"journals":[]}"#);
    write(&data, "devices.json", "the devices, hashed tokens");
    write(&data, "journals/j1/vectors/m/2026-11-18.vec", "vectors");
    write(&data, "journals/j1/versions.jsonl", "line one\n");
    write(&data, "agent/usage.jsonl", "a call\n");
    write(&data, "agent/prompts/2026-11-18.jsonl", "a prompt with my day in it\n");
    // Not kept: codes good for ten minutes, the journal's own index and
    // history (kept as the journal), the GitHub storage's clone and state
    // (its key is), temp files.
    write(&data, "pairing.json", "codes");
    write(&data, "journals/j1/index.json", "{}");
    write(&data, "journals/j1/history/abc", "a version");
    write(&data, "journals/j1/storage/deploy_key", "a key");
    write(&data, "journals/j1/storage/state.json", "{}");
    write(&data, "journals/j1/storage/repo.git/HEAD", "ref: refs/heads/main");
    write(&data, "journals/j1/.seen.todayd-tmp", "half");
    // Of a file for the agent: its bytes are kept with the journal, and
    // what was laid out of them is made again; the rest is kept here.
    write(&data, "journals/j1/uploads/7f3a9c21/meta.json", "{}");
    write(&data, "journals/j1/uploads/7f3a9c21/look.txt", "what it holds");
    write(&data, "journals/j1/uploads/7f3a9c21/file", "its bytes");
    write(&data, "journals/j1/uploads/7f3a9c21/unpacked.json", "{}");
    write(&data, "journals/j1/uploads/7f3a9c21/input/a/b.txt", "laid out");
    assert_eq!(pod.flush().unwrap().files, 9);
    assert_eq!(pod.flush().unwrap().files, 0);

    // A log that grew sends what was added, not the log again.
    write(&data, "journals/j1/versions.jsonl", "line one\nline two\n");
    let flushed = pod.flush().unwrap();
    assert_eq!((flushed.files, flushed.bytes), (1, "line two\n".len() as u64));
    // A file gone is gone from the copy.
    std::fs::remove_file(data.path().join("devices.json")).unwrap();
    write(&data, "devices.json", "the devices, one removed");
    std::fs::remove_file(data.path().join("journals/j1/vectors/m/2026-11-18.vec")).unwrap();
    assert_eq!(pod.flush().unwrap().gone, 1);

    // Nothing is readable in the store: not the devices, and not the
    // prompts log, which holds the journal's text.
    for name in objects.names() {
        let raw = objects.raw(&name).unwrap();
        assert!(!name.contains("/plain/"), "{name}");
        for word in [&b"devices"[..], b"my day", b"a call"] {
            assert!(!raw.windows(word.len()).any(|w| w == word), "{name}");
        }
    }

    let (_again, back) = durable(&objects, Some(KEY), Mode::Encrypted).unwrap();
    let read = |path: &str| std::fs::read_to_string(back.path().join(path)).ok();
    assert_eq!(read("devices.json").as_deref(), Some("the devices, one removed"));
    assert_eq!(read("journals/j1/versions.jsonl").as_deref(), Some("line one\nline two\n"));
    assert_eq!(read("agent/prompts/2026-11-18.jsonl").as_deref(), Some("a prompt with my day in it\n"));
    assert_eq!(read("agent/usage.jsonl").as_deref(), Some("a call\n"));
    assert_eq!(read("journals/j1/uploads/7f3a9c21/look.txt").as_deref(), Some("what it holds"));
    assert_eq!(read("journals/j1/storage/deploy_key").as_deref(), Some("a key"));
    let upload = "journals/j1/uploads/7f3a9c21";
    for gone in ["pairing.json", "journals/j1/index.json", "journals/j1/history/abc", "journals/j1/storage/state.json", "journals/j1/storage/repo.git/HEAD", "journals/j1/vectors/m/2026-11-18.vec", &format!("{upload}/file"), &format!("{upload}/unpacked.json"), &format!("{upload}/input/a/b.txt")] {
        assert_eq!(read(gone), None, "{gone}");
    }
}

#[test]
fn a_journal_is_kept_encrypted_unless_plain_is_said_and_stays_as_it_began() {
    let objects = Arc::new(Memory::new());
    // No key, and plain not said: refused.
    assert!(durable(&objects, None, Mode::Encrypted).is_err());

    // Encrypted by default; a second journal begun plain in another run.
    let (pod, data) = durable(&objects, Some(KEY), Mode::Encrypted).unwrap();
    std::fs::write(data.path().join("journals.json"), r#"{"journals":[]}"#).unwrap();
    let journal = TempDir::new().unwrap();
    let kept = pod.journal("secret").unwrap();
    store::prepare(journal.path(), &data.path().join("journals/secret"), &kept, NOW).unwrap();
    Store::kept(journal.path(), &data.path().join("journals/secret"), kept).put("2026-11-18.md", b"hidden words\n", Expect::New, None, "desk").unwrap();
    pod.flush().unwrap();
    drop(pod);

    let (pod, data) = durable(&objects, Some(KEY), Mode::Plain).unwrap();
    assert_eq!(pod.mode("secret").unwrap(), Mode::Encrypted);
    let journal = TempDir::new().unwrap();
    let kept = pod.journal("open").unwrap();
    store::prepare(journal.path(), &data.path().join("journals/open"), &kept, NOW).unwrap();
    Store::kept(journal.path(), &data.path().join("journals/open"), kept).put("2026-11-18.md", b"open words\n", Expect::New, None, "desk").unwrap();
    drop(pod);

    let has = |words: &[u8]| objects.names().iter().any(|name| objects.raw(name).unwrap().windows(words.len()).any(|w| w == words));
    assert!(has(b"open words") && !has(b"hidden words"));
    // Each stays as it began, whatever a later run says for new ones.
    let (pod, _data) = durable(&objects, Some(KEY), Mode::Encrypted).unwrap();
    assert_eq!((pod.mode("secret").unwrap(), pod.mode("open").unwrap()), (Mode::Encrypted, Mode::Plain));
    assert_eq!(pod.journal("open").unwrap().rev(), 1);
    assert_eq!(pod.journal("secret").unwrap().rev(), 1);
}

#[test]
fn a_whole_pod_comes_back_with_its_journals_and_devices() {
    use todayd_pod::{devices, journals, server};
    let objects: Arc<Memory> = Arc::new(Memory::new());
    let token;
    let id;
    let upload;
    {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let durable = Arc::new(Durable::new(objects.clone() as Arc<dyn Objects>, "pod", Some(Keys::new(&KEY)), Mode::Encrypted, data.path()).unwrap());
        durable.start().unwrap();
        token = devices::add(data.path(), "desk").unwrap();
        let entry = journals::add(parent.path(), data.path(), None, "Work").unwrap();
        id = entry.id.clone();
        let pod = server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable.clone()).unwrap();
        let journal = pod.journal(&id).unwrap();
        journal.store.put("2026-11-18.md", b"## 09:00\nAt work\n", Expect::New, None, "desk").unwrap();
        journal.store.put("attachments/2026-11-18/desk.png", b"a photo of the desk", Expect::New, None, "desk").unwrap();
        upload = todayd_pod::uploads::add(journal.uploads(), "spend.csv", b"month,total\njan,10\n").unwrap().unwrap();
        durable.flush().unwrap();
    }
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let durable = Arc::new(Durable::new(objects.clone() as Arc<dyn Objects>, "pod", Some(Keys::new(&KEY)), Mode::Encrypted, data.path()).unwrap());
    assert!(durable.start().unwrap() >= 3);
    assert_eq!(devices::list(data.path()).unwrap().len(), 1);
    assert!(devices::find(data.path(), &token).unwrap().is_some());
    let pod = server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable).unwrap();
    let journal = pod.journal(&id).expect("the journal is back");
    assert_eq!(journal.store.read("2026-11-18.md").unwrap().map(|(bytes, _)| bytes).as_deref(), Some(&b"## 09:00\nAt work\n"[..]));
    assert!(parent.path().join("Work").join("2026-11-18.md").exists());
    assert!(parent.path().join("Work").join(".todayd.json").exists());
    // A photo is read the way the agent's tools read one (`view_image`,
    // `images::about`: through the store), though the folder had none.
    assert!(!parent.path().join("Work/attachments/2026-11-18/desk.png").exists());
    assert_eq!(journal.store.read("attachments/2026-11-18/desk.png").unwrap().map(|(bytes, _)| bytes).as_deref(), Some(&b"a photo of the desk"[..]));
    // A file for the agent is listed, and laid out from the store when
    // the agent looks at it.
    assert_eq!(todayd_pod::uploads::list(journal.data_dir()).unwrap(), [upload.clone()]);
    assert!(!journal.data_dir().join("uploads").join(&upload.id).join("file").exists());
    let text = todayd_pod::agent::files::look(journal.uploads(), &upload.id).unwrap();
    assert!(text.contains("jan,10"), "{text}");
}

/// Not a test: what a start costs on this computer for three years of
/// days, without the object store's own time (it is memory here).
/// `cargo test -p todayd-pod --release --test kept -- --ignored --nocapture`
#[test]
#[ignore]
fn measure_a_start_with_three_years_of_days() {
    let objects = Arc::new(Memory::new());
    let pod = start(&objects);
    let line = "A line of a day, about as long as one I would write, with a [link](https://example.com/a/b) in it.\n";
    let mut bytes = 0;
    for (year, month) in (2024..=2026).flat_map(|y| (1..=12).map(move |m| (y, m))).filter(|ym| *ym <= (2026, 11) && *ym >= (2023, 12)) {
        for day in 1..=30 {
            if (month == 2 && day > 28) || (year, month, day) > (2026, 11, 18) {
                continue;
            }
            // About 0.8 MB a month.
            let text = format!("## 09:00\n{year}-{month:02}-{day:02}\n{}", line.repeat(270));
            bytes += text.len();
            pod.put(&format!("{year}-{month:02}-{day:02}.md"), &text);
        }
    }
    for n in 0..300 {
        pod.put(&format!("notes/Note {n}.md"), &format!("# Note {n}\n{}", line.repeat(40)));
    }
    drop(pod);
    let packing = std::time::Instant::now();
    drop(start(&objects));
    eprintln!("{} MB of days written; the first start after, which packs: {} ms; {} objects, {} MB kept", bytes >> 20, packing.elapsed().as_millis(), objects.names().len(), objects.size() >> 20);
    for _ in 0..3 {
        objects.gets.store(0, Ordering::Relaxed);
        let started = std::time::Instant::now();
        let pod = start(&objects);
        let read = started.elapsed();
        let listed = pod.store.list().unwrap().files.len();
        eprintln!("a start: {} ms to the files in the folder, {} ms to the first listing, {} objects read, {listed} files", read.as_millis(), started.elapsed().as_millis(), objects.gets.load(Ordering::Relaxed));
        let saved = std::time::Instant::now();
        pod.put("2026-11-18.md", &format!("## 09:00\nagain {:?}\n", saved));
        eprintln!("a save: {} µs", saved.elapsed().as_micros());
    }
}

/// A journal kept in an object store goes to its repo only when asked, and
/// nothing comes from the repo (PP-B2). Of the storage, the connection and
/// its key come back at a start; the clone doesn't, and isn't needed.
#[test]
fn a_kept_journal_is_exported_to_its_repo_when_asked_and_only_then() {
    use todayd_pod::{journals, server, storage};
    let git = |dir: &std::path::Path, args: &[&str]| -> String {
        let out = std::process::Command::new("git").current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = format!("file://{}", remote.path().display());
    let objects: Arc<Memory> = Arc::new(Memory::new());
    let open = |parent: &TempDir, data: &TempDir| {
        let durable = Arc::new(Durable::new(objects.clone() as Arc<dyn Objects>, "pod", Some(Keys::new(&KEY)), Mode::Encrypted, data.path()).unwrap());
        durable.start().unwrap();
        (server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable.clone()).unwrap(), durable)
    };
    let id;
    {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let (pod, durable) = open(&parent, &data);
        id = journals::add(parent.path(), data.path(), None, "Work").unwrap().id;
        let journal = pod.journal(&id).unwrap();
        assert!(journal.export_only());
        journal.store.put("2026-11-18.md", b"## 09:00\nAt work\n", Expect::New, None, "desk").unwrap();
        journal.store.put("attachments/2026-11-18/desk.png", b"a photo of the desk", Expect::New, None, "desk").unwrap();
        // Not connected: nothing to export to.
        assert_eq!(journal.export_storage().unwrap(), None);
        storage::connect(journal.data_dir(), storage::Backend::Git { url: url.clone(), branch: "main".into() }, storage::QUIET, storage::MAX_WAIT).unwrap();
        std::fs::write(journal.storage_dir().join("deploy_key"), "the key").unwrap();
        let info = journal.storage_info().unwrap();
        assert!(info.connected && info.export_only && info.reached.is_none());
        // Before an export of this connection the pod can't know what the repo has: no counts.
        assert_eq!(info.pending, None);
        let exported = journal.export_storage().unwrap().unwrap();
        assert_eq!(exported.written.len(), 3, "{exported:?}");
        assert!(journal.storage_info().unwrap().reached.is_some());
        durable.flush().unwrap();
    }
    assert_eq!(git(remote.path(), &["show", "main:2026-11-18.md"]), "## 09:00\nAt work\n");
    assert_eq!(git(remote.path(), &["rev-list", "--count", "main"]).trim(), "1");

    // A new pod from the object store alone: connected still, with its
    // key and when it last exported, and no clone.
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let (pod, _durable) = open(&parent, &data);
    let journal = pod.journal(&id).unwrap();
    let info = journal.storage_info().unwrap();
    assert!(info.connected && info.export_only && info.reached.is_some(), "{info:?}");
    // What was sent came back with it: nothing waits, and no export runs.
    assert_eq!((info.pending, info.progress.clone()), (Some(Default::default()), None));
    assert_eq!(std::fs::read_to_string(journal.storage_dir().join("deploy_key")).unwrap(), "the key");
    assert!(!journal.storage_dir().join("repo.git").exists());
    // Nothing changed: no commit, and the photo isn't in the folder after.
    let exported = journal.export_storage().unwrap().unwrap();
    assert_eq!((exported.written.len(), exported.removed.len()), (0, 0));
    assert_eq!(git(remote.path(), &["rev-list", "--count", "main"]).trim(), "1");
    assert!(!parent.path().join("Work/attachments/2026-11-18/desk.png").exists());
    // A change goes with the next export, and not before.
    let rev = journal.store.read("2026-11-18.md").unwrap().unwrap().1;
    journal.store.put("2026-11-18.md", b"## 09:00\nAt work\n\n## 10:00\nStill\n", Expect::Rev(rev), None, "desk").unwrap();
    assert_eq!(git(remote.path(), &["rev-list", "--count", "main"]).trim(), "1");
    // What waits, by kind: the day changed; a note's document and its threads, once.
    journal.store.put("notes/Kotor.md", b"# Kotor\n", Expect::New, None, "desk").unwrap();
    journal.store.put("notes/Kotor/threads.md", b"## 10:00\nWhere to stay?\n", Expect::New, None, "desk").unwrap();
    // The prompts log isn't exported, so it never waits.
    journal.store.put(".todayd/prompts/2026-11-18.jsonl", b"{}\n", Expect::New, None, "desk").unwrap();
    let pending = journal.storage_info().unwrap().pending.unwrap();
    assert_eq!((pending.days, pending.notes, pending.images, pending.other), (1, 1, 0, 0));
    assert_eq!(journal.export_storage().unwrap().unwrap().written, ["2026-11-18.md", "notes/Kotor.md", "notes/Kotor/threads.md"]);
    assert_eq!(git(remote.path(), &["rev-list", "--count", "main"]).trim(), "2");
    assert_eq!(journal.storage_info().unwrap().pending, Some(Default::default()));
    // A deleted photo waits too: the repo still has it.
    let rev = journal.store.read("attachments/2026-11-18/desk.png").unwrap().unwrap().1;
    journal.store.delete("attachments/2026-11-18/desk.png", rev, "desk").unwrap();
    assert_eq!(journal.storage_info().unwrap().pending.unwrap().images, 1);
}
