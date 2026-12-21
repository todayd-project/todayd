//! Images nothing links any more are deleted, 30 days after their last link
//! went (`docs/areas/attachments.md`, "Images nothing links"; the developer,
//! 2026-12-06: removing a link never deletes its file, so they pile up in
//! the journal, on every device and in an export).
//!
//! Linked is taken widely: an image stays while its file's name is written
//! anywhere in any text file of the journal, in whatever form of link. The
//! 30 days count from when the pod first saw the image with no link, which
//! it records (`FILE` in the journal's pod data): a file's own age says
//! nothing of when its link went.
//!
//! A look reads every text of the journal, so it is made once a day at the
//! most (`sweep_if_due`), by a record of the last one (`SWEPT`) that a pod
//! started many times a day reads again.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use todayd_core::attachments::{self, about_path};
use todayd_core::journal::atomic_write;
use todayd_core::sync::paths::PROMPTS;

use crate::agent::records::USAGE;
use crate::store::{Put, Store};

/// How long an image with no link is kept.
pub const KEPT_DAYS: u64 = 30;

/// Since when each image has had no link: journal path to Unix seconds.
pub const FILE: &str = "unlinked.json";

/// When the journal's images were last looked at, Unix seconds, beside `FILE`.
pub const SWEPT: &str = "unlinked-swept";

/// How long after a look the next one is due, in seconds.
pub const EVERY: u64 = 24 * 60 * 60;

/// Who deletes them, in the history.
const WRITER: &str = "sweep";

/// What a sweep did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Swept {
    /// Images first seen with no link at this sweep.
    pub found: Vec<String>,
    /// Images with no link, still within their days.
    pub waiting: usize,
    /// Images deleted.
    pub gone: Vec<String>,
}

/// Looks at the journal's images now: records those with no link, deletes
/// those without one for `KEPT_DAYS`, each with its reading beside it.
pub fn sweep(store: &Store, data: &Path) -> io::Result<Swept> {
    sweep_at(store, data, store.clock())
}

/// `sweep`, unless the last one was within `EVERY`: what it did, or `None`
/// when none was due.
pub fn sweep_if_due(store: &Store, data: &Path) -> io::Result<Option<Swept>> {
    sweep_if_due_at(store, data, store.clock())
}

fn sweep_if_due_at(store: &Store, data: &Path, now: u64) -> io::Result<Option<Swept>> {
    let last: Option<u64> = std::fs::read_to_string(data.join(SWEPT)).ok().and_then(|text| text.trim().parse().ok());
    // A record from after now is a clock set back: looked at again.
    if last.is_some_and(|last| last <= now && now < last + EVERY) {
        return Ok(None);
    }
    let swept = sweep_at(store, data, now)?;
    std::fs::create_dir_all(data)?;
    atomic_write(&data.join(SWEPT), now.to_string().as_bytes())?;
    Ok(Some(swept))
}

fn sweep_at(store: &Store, data: &Path, now: u64) -> io::Result<Swept> {
    let listing = store.list()?;
    let live: BTreeMap<&str, u64> = listing.files.iter().filter(|f| !f.deleted).map(|f| (f.path.as_str(), f.rev)).collect();
    let prefix = format!("{}/", attachments::FOLDER);
    // An image's reading (`<image>.json`) goes with its image, and is no image itself.
    let images: Vec<&str> = live.keys().copied().filter(|p| p.starts_with(&prefix) && !reading(p, &live)).collect();
    if images.is_empty() {
        return Ok(Swept::default());
    }

    // Every text of the journal, as written and with `%20` and its like
    // undone. The logs of what was sent to a model are left out: they name
    // an image long after its link went. A file that can't be read ends the
    // sweep: it may hold a link.
    let mut texts: Vec<String> = Vec::new();
    for path in live.keys().filter(|p| !p.starts_with(&prefix) && !p.starts_with(PROMPTS) && !p.starts_with(USAGE)) {
        let Some((bytes, _)) = store.read(path)? else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.contains('%') {
            texts.push(decoded(&text));
        }
        texts.push(text);
    }
    // No text at all is a journal not read, not one without links.
    if texts.is_empty() {
        return Ok(Swept::default());
    }

    let mut since = read(data)?;
    let before = since.clone();
    let mut swept = Swept::default();
    let kept = KEPT_DAYS * 24 * 60 * 60;
    for image in &images {
        let name = image.rsplit('/').next().unwrap_or(image);
        if texts.iter().any(|t| t.contains(name)) {
            since.remove(*image);
            continue;
        }
        match since.get(*image) {
            None => {
                since.insert((*image).to_owned(), now);
                swept.found.push((*image).to_owned());
                swept.waiting += 1;
            }
            Some(at) if at + kept > now => swept.waiting += 1,
            Some(_) => {
                // Changed since it was listed: looked at again next time.
                if matches!(store.delete(image, live[image], WRITER)?, Put::Stored(_)) {
                    let about = about_path(image);
                    if let Some(rev) = live.get(about.as_str()) {
                        store.delete(&about, *rev, WRITER)?;
                    }
                    since.remove(*image);
                    swept.gone.push((*image).to_owned());
                }
            }
        }
    }
    // An image gone by another hand is no longer waited on.
    since.retain(|path, _| live.contains_key(path.as_str()));
    if since != before {
        std::fs::create_dir_all(data)?;
        atomic_write(&data.join(FILE), serde_json::to_string_pretty(&since).map_err(io::Error::other)?.as_bytes())?;
    }
    Ok(swept)
}

/// Whether `path` is the reading of an image the journal has.
fn reading(path: &str, live: &BTreeMap<&str, u64>) -> bool {
    path.strip_suffix(".json").is_some_and(|image| live.contains_key(image))
}

fn read(data: &Path) -> io::Result<BTreeMap<String, u64>> {
    match std::fs::read(data.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{FILE}: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e),
    }
}

/// `text` with each `%XX` as the byte it stands for; a `%` that isn't one
/// stays as it is.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() && let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::store::Expect;

    const DAY: u64 = 24 * 60 * 60;
    const SHOT: &str = "attachments/2026-11-04/shot 1.png";
    const PHOTO: &str = "attachments/2026-11-04/photo.jpg";

    struct Fixture {
        _journal: TempDir,
        data: TempDir,
        store: Store,
    }

    fn fixture() -> Fixture {
        let (journal, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let store = Store::new(journal.path(), data.path());
        Fixture { _journal: journal, data, store }
    }

    fn put(f: &Fixture, path: &str, text: &str) {
        let expect = match f.store.list().unwrap().files.iter().find(|i| i.path == path) {
            Some(i) if !i.deleted => Expect::Rev(i.rev),
            _ => Expect::New,
        };
        assert!(matches!(f.store.put(path, text.as_bytes(), expect, None, "laptop").unwrap(), Put::Stored(_)), "{path}");
    }

    fn has(f: &Fixture, path: &str) -> bool {
        f.store.list().unwrap().files.iter().any(|i| i.path == path && !i.deleted)
    }

    fn at(f: &Fixture, day: u64) -> Swept {
        sweep_at(&f.store, f.data.path(), 1_000_000 + day * DAY).unwrap()
    }

    #[test]
    fn a_look_is_made_once_a_day_however_often_the_pod_starts() {
        let f = fixture();
        put(&f, SHOT, "png");
        put(&f, "2026-11-04.md", "nothing shown\n");
        let due = |seconds: u64| sweep_if_due_at(&f.store, f.data.path(), 1_000_000 + seconds).unwrap();
        // The first look, then none for a day, as a pod started again reads the record.
        assert_eq!(due(0).unwrap().found, [SHOT]);
        assert_eq!(due(600), None);
        assert_eq!(due(DAY - 1), None);
        assert_eq!(due(DAY).unwrap().waiting, 1);
        // Thirty days of such looks from the first, and the image goes.
        assert_eq!(due(31 * DAY).unwrap().gone, [SHOT]);
        assert!(!has(&f, SHOT));
    }

    #[test]
    fn an_image_goes_thirty_days_after_its_link_went_with_its_reading() {
        let f = fixture();
        put(&f, SHOT, "png");
        put(&f, &about_path(SHOT), "{}");
        put(&f, PHOTO, "jpg");
        put(&f, "2026-11-04.md", "![shot](attachments/2026-11-04/shot%201.png)\n![photo](<attachments/2026-11-04/photo.jpg>)\n");
        // Linked, however old: never counted.
        assert_eq!(at(&f, 0), Swept::default());
        assert_eq!(at(&f, 400), Swept::default());
        // Its link taken out on day 400: the days count from then.
        put(&f, "2026-11-04.md", "![photo](<attachments/2026-11-04/photo.jpg>)\n");
        assert_eq!(at(&f, 400), Swept { found: vec![SHOT.to_owned()], waiting: 1, gone: vec![] });
        assert_eq!(at(&f, 429), Swept { found: vec![], waiting: 1, gone: vec![] });
        assert!(has(&f, SHOT));
        assert_eq!(at(&f, 430), Swept { found: vec![], waiting: 0, gone: vec![SHOT.to_owned()] });
        assert!(!has(&f, SHOT) && !has(&f, &about_path(SHOT)) && has(&f, PHOTO));
        // Nothing is left to wait on.
        assert_eq!(read(f.data.path()).unwrap(), BTreeMap::new());
        assert_eq!(at(&f, 431), Swept::default());
    }

    #[test]
    fn an_image_linked_again_is_kept_and_counted_anew() {
        let f = fixture();
        put(&f, SHOT, "png");
        put(&f, "2026-11-04.md", "no image\n");
        assert_eq!(at(&f, 0).found, vec![SHOT.to_owned()]);
        // Linked from a note on day 20.
        put(&f, "notes/Kotor.md", "![](attachments/2026-11-04/shot%201.png)\n");
        assert_eq!(at(&f, 20), Swept::default());
        // And not again from day 25: 30 days from there, not from day 0.
        put(&f, "notes/Kotor.md", "words\n");
        assert_eq!(at(&f, 25).found, vec![SHOT.to_owned()]);
        assert_eq!(at(&f, 54).waiting, 1);
        assert_eq!(at(&f, 55).gone, vec![SHOT.to_owned()]);
    }

    #[test]
    fn a_name_written_anywhere_keeps_its_image_but_in_the_logs_of_prompts() {
        let f = fixture();
        put(&f, SHOT, "png");
        put(&f, PHOTO, "jpg");
        put(&f, "attachments/2026-11-04/held.png", "png");
        // A plain path with no `![`, a held conflict, and a log of a prompt.
        put(&f, "2026-11-04.md", "see attachments/2026-11-04/shot 1.png\n");
        put(&f, ".todayd/conflicts/2026-11-04.md.json", r#"{"theirs":"![](attachments/2026-11-04/held.png)"}"#);
        put(&f, &format!("{PROMPTS}2026-11-04.jsonl"), "photo.jpg\n");
        assert_eq!(at(&f, 0).found, vec![PHOTO.to_owned()]);
        assert_eq!(at(&f, 30).gone, vec![PHOTO.to_owned()]);
        assert!(has(&f, SHOT) && has(&f, "attachments/2026-11-04/held.png"));
    }

    #[test]
    fn a_journal_with_no_text_loses_nothing() {
        let f = fixture();
        put(&f, SHOT, "png");
        assert_eq!(at(&f, 0), Swept::default());
        assert_eq!(at(&f, 100), Swept::default());
        assert!(has(&f, SHOT));
    }

    #[test]
    fn percent_codes_are_undone_and_a_bare_percent_stays() {
        assert_eq!(decoded("shot%201.png 50% a%2"), "shot 1.png 50% a%2");
        assert_eq!(decoded("%EA%B5%90.png"), "교.png");
    }
}
