//! The pod's lasting copy against a real S3 bucket (docs/epics/private-pod-store.md,
//! PP-B1). Run with a bucket to write under and its credentials:
//!
//! ```text
//! TODAYD_TEST_BUCKET=<bucket> TODAYD_TEST_REGION=ap-northeast-2 \
//!   AWS_ACCESS_KEY_ID=… AWS_SECRET_ACCESS_KEY=… cargo test -p todayd-pod --test kept_s3 -- --nocapture
//! ```
//!
//! Without `TODAYD_TEST_BUCKET` the tests pass without doing anything: the
//! ordinary run uses the store in memory (`kept.rs`). Everything is written
//! under `test/<random>/` and deleted at the end.

use std::{
    io,
    sync::{Arc, Mutex},
    time::Instant,
};

use tempfile::TempDir;
use todayd_core::sync::sha256_hex;
use todayd_pod::{
    durable::{
        Kept, Scope,
        objects::{Object, Objects, Put, When},
        s3::{Config, S3},
        seal::Keys,
    },
    store::{self, Expect, Store},
};

/// The bucket, remembering what was put, to delete it after.
struct Bucket {
    s3: S3,
    put: Mutex<Vec<String>>,
}

impl Objects for Bucket {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        self.s3.get(name)
    }
    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        self.s3.get_many(names)
    }
    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        self.put.lock().unwrap().push(name.to_owned());
        self.s3.put(name, bytes, when)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.s3.delete(name)
    }
}

impl Bucket {
    fn clean(&self) {
        let mut names = std::mem::take(&mut *self.put.lock().unwrap());
        names.sort();
        names.dedup();
        for name in names {
            self.s3.delete(&name).unwrap();
        }
    }
}

fn bucket() -> Option<(Arc<Bucket>, String)> {
    let bucket = std::env::var("TODAYD_TEST_BUCKET").ok().filter(|b| !b.is_empty())?;
    let region = std::env::var("TODAYD_TEST_REGION").unwrap_or_else(|_| "ap-northeast-2".to_owned());
    let s3 = S3::new(Config::from_env(bucket, region, std::env::var("TODAYD_TEST_ENDPOINT").ok()).unwrap()).unwrap();
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).unwrap();
    let prefix = format!("test/{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>());
    Some((Arc::new(Bucket { s3, put: Mutex::default() }), prefix))
}

#[test]
fn s3_keeps_objects_and_holds_a_write_to_its_condition() {
    let Some((bucket, prefix)) = bucket() else { return };
    let name = format!("{prefix}/a name with spaces, ünïcode & signs+=/x.md");
    assert!(bucket.get(&name).unwrap().is_none());
    // Only if absent.
    let Put::Done(first) = bucket.put(&name, b"one".to_vec(), When::Absent).unwrap() else { panic!("refused") };
    assert_eq!(bucket.put(&name, b"other".to_vec(), When::Absent).unwrap(), Put::Refused);
    let got = bucket.get(&name).unwrap().unwrap();
    assert_eq!((got.bytes.as_slice(), &got.tag), (&b"one"[..], &first));
    // Only if still the one read.
    let Put::Done(second) = bucket.put(&name, b"two".to_vec(), When::Tag(first.clone())).unwrap() else { panic!("refused") };
    assert_eq!(bucket.put(&name, b"late".to_vec(), When::Tag(first)).unwrap(), Put::Refused);
    assert_eq!(bucket.get(&name).unwrap().unwrap().bytes, b"two");
    assert_ne!(second, "");
    // Several at once, in the order asked, the missing one among them.
    let other = format!("{prefix}/other");
    bucket.put(&other, vec![7; 3 << 20], When::Always).unwrap();
    let many = bucket.get_many(&[other.clone(), format!("{prefix}/missing"), name.clone()]);
    let sizes: Vec<Option<usize>> = many.into_iter().map(|r| r.unwrap().map(|o| o.bytes.len())).collect();
    assert_eq!(sizes, [Some(3 << 20), None, Some(3)]);
    bucket.delete(&name).unwrap();
    bucket.delete(&name).unwrap();
    assert!(bucket.get(&name).unwrap().is_none());
    bucket.clean();
}

#[test]
fn a_journal_comes_back_from_s3_alone() {
    let Some((bucket, prefix)) = bucket() else { return };
    let objects: Arc<dyn Objects> = bucket.clone();
    let open = || {
        let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let kept = Kept::open(Scope::new(objects.clone(), &format!("{prefix}/j/j1"), Some(Arc::new(Keys::new(&[3; 32])))), "j1", None).unwrap();
        store::prepare(journal.path(), data.path(), &kept, "2026-11").unwrap();
        let store = Store::kept(journal.path(), data.path(), kept.clone());
        (store, kept, journal, data)
    };
    let (store, _kept, _journal, _data) = open();
    store.put("2026-09-30.md", b"## 09:00\nSeptember\n", Expect::New, None, "desk").unwrap();
    store.put("2026-11-18.md", b"## 09:00\nFirst\n", Expect::New, None, "desk").unwrap();
    let saved = Instant::now();
    store.put("2026-11-18.md", b"## 09:00\nFirst\n\n## 10:00\nSecond\n", Expect::Rev(2), None, "desk").unwrap();
    eprintln!("a save, confirmed: {} ms", saved.elapsed().as_millis());
    store.put("attachments/2026-11-18/photo.png", &vec![9u8; 2_500_000], Expect::New, None, "desk").unwrap();
    let before = store.list().unwrap();
    drop(store);

    let started = Instant::now();
    let (store, kept, journal, _data) = open();
    eprintln!("a start from S3: {} ms", started.elapsed().as_millis());
    let after = store.list().unwrap();
    assert_eq!(after.rev, before.rev);
    assert_eq!(after.files.len(), 3);
    assert_eq!(std::fs::read(journal.path().join("2026-11-18.md")).unwrap(), b"## 09:00\nFirst\n\n## 10:00\nSecond\n");
    assert!(!journal.path().join("attachments/2026-11-18/photo.png").exists());
    assert_eq!(store.read("attachments/2026-11-18/photo.png").unwrap().unwrap().0.len(), 2_500_000);
    assert_eq!(kept.content(&sha256_hex(b"## 09:00\nFirst\n")).unwrap().as_deref(), Some(&b"## 09:00\nFirst\n"[..]));
    // A second pod on the same journal: the first is told at its next save.
    let (second, _k, _j, _d) = open();
    second.put("2026-11-17.md", b"by the second\n", Expect::New, None, "desk").unwrap();
    assert!(store.put("2026-11-16.md", b"by the first\n", Expect::New, None, "desk").is_err());
    // Nothing readable in the bucket.
    let names = bucket.put.lock().unwrap().clone();
    for name in &names {
        assert!(!name.contains("2026") && !name.contains("content"), "{name}");
        if let Some(object) = bucket.s3.get(name).unwrap() {
            assert!(!object.bytes.windows(5).any(|w| w == b"First"), "{name}");
        }
    }
    bucket.clean();
}

/// What a pod counts its room from (LIMIT-5): the listing of a prefix,
/// each object's name and size, over more than one page of it.
#[test]
fn s3_lists_a_prefix_with_its_sizes() {
    let Some((bucket, prefix)) = bucket() else { return };
    // Names as a pod's are, with what a query must encode in them.
    let small = [(format!("{prefix}/keyring"), 3usize), (format!("{prefix}/j/a b+c=d/pack"), 70_000), (format!("{prefix}/pod/files"), 1)];
    for (name, size) in &small {
        bucket.put(name, vec![7; *size], When::Always).unwrap();
    }
    // Past a page of a thousand, so the next page's token is asked with.
    for n in 0..1001 {
        bucket.put(&format!("{prefix}/many/{n:04}"), vec![1], When::Always).unwrap();
    }
    bucket.put(&format!("{prefix}-beside/other"), vec![9; 5], When::Always).unwrap();
    let mut found = Vec::new();
    bucket.s3.list(&format!("{prefix}/"), &mut |name, size| found.push((name.to_owned(), size))).unwrap();
    found.sort();
    assert_eq!(found.len(), 1004, "{:?}", &found[..found.len().min(5)]);
    assert_eq!(found.iter().map(|(_, size)| size).sum::<u64>(), 3 + 70_000 + 1 + 1001);
    for (name, size) in &small {
        assert!(found.contains(&(name.clone(), *size as u64)), "{name}");
    }
    bucket.clean();
}

/// Not a test: what a start and a save cost against S3 with three years
/// of days (0.8 MB a month) and 300 notes. Meant to be run where a pod
/// would be, in the bucket's region:
/// `cargo test -p todayd-pod --release --test kept_s3 -- --ignored --nocapture`
#[test]
#[ignore]
fn measure_three_years_in_s3() {
    let Some((bucket, prefix)) = bucket() else { return };
    let objects: Arc<dyn Objects> = bucket.clone();
    let open = || {
        let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let started = Instant::now();
        let kept = Kept::open(Scope::new(objects.clone(), &format!("{prefix}/j/j1"), Some(Arc::new(Keys::new(&[3; 32])))), "j1", None).unwrap();
        store::prepare(journal.path(), data.path(), &kept, "2026-11").unwrap();
        let store = Store::kept(journal.path(), data.path(), kept.clone());
        let files = store.list().unwrap().files.len();
        (store, kept, started.elapsed().as_millis(), files, journal, data)
    };
    let put = |store: &Store, path: &str, text: &str| {
        let rev = store.list().unwrap().files.iter().find(|f| f.path == path).map(|f| f.rev);
        store.put(path, text.as_bytes(), rev.map_or(Expect::New, Expect::Rev), None, "desk").unwrap();
    };
    let line = "A line of a day, about as long as one I would write, with a [link](https://example.com/a/b) in it.\n";
    let (store, _kept, _ms, _files, _journal, _data) = open();
    let (writing, mut bytes, mut saves) = (Instant::now(), 0, 0);
    for (year, month) in (2023..=2026).flat_map(|y| (1..=12).map(move |m| (y, m))).filter(|ym| *ym <= (2026, 11) && *ym >= (2023, 12)) {
        for day in 1..=30 {
            if (month == 2 && day > 28) || (year, month, day) > (2026, 11, 18) {
                continue;
            }
            let text = format!("## 09:00\n{year}-{month:02}-{day:02}\n{}", line.repeat(270));
            bytes += text.len();
            saves += 1;
            put(&store, &format!("{year}-{month:02}-{day:02}.md"), &text);
        }
    }
    for n in 0..300 {
        saves += 1;
        put(&store, &format!("notes/Note {n}.md"), &format!("# Note {n}\n{}", line.repeat(40)));
    }
    put(&store, "attachments/2026-11-18/photo.png", &"p".repeat(2_500_000));
    eprintln!("{} MB of days in {saves} saves: {} ms a save", bytes >> 20, writing.elapsed().as_millis() / saves);
    drop(store);
    let (_store, _kept, ms, _files, _journal, _data) = open();
    eprintln!("the first start after, which packs: {ms} ms");
    for _ in 0..3 {
        let (store, kept, ms, files, _journal, _data) = open();
        eprintln!("a start, to the first listing: {ms} ms, {files} files");
        for _ in 0..3 {
            let saved = Instant::now();
            put(&store, "2026-11-18.md", &format!("## 09:00\nagain {saved:?}\n{}", line.repeat(50)));
            eprintln!("  a save, confirmed: {} ms", saved.elapsed().as_millis());
        }
        let read = Instant::now();
        let photo = store.read("attachments/2026-11-18/photo.png").unwrap().unwrap().0.len();
        eprintln!("  an attachment of {} KB read when asked for: {} ms", photo / 1024, read.elapsed().as_millis());
        let read = Instant::now();
        kept.content(&sha256_hex(format!("# Note 7\n{}", line.repeat(40)).as_bytes())).unwrap().unwrap();
        eprintln!("  a past version: {} ms", read.elapsed().as_millis());
    }
    let cleaning = Instant::now();
    bucket.clean();
    eprintln!("deleted in {} s", cleaning.elapsed().as_secs());
}
