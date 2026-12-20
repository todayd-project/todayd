//! Files for the agent, as the pod keeps them (docs/epics/done/uploads.md,
//! UP-1): `uploads/<id>/` in a journal's pod data, holding `file`, the
//! bytes as they came, and `meta.json` (`todayd_core::uploads::Upload`).
//! Nothing of an upload is ever in the journal's folder, so sync, search
//! and the storage never meet it.
//!
//! On a pod with no disk of its own (`Place::kept`) the bytes aren't in
//! the folder either, which is memory there: they go to the journal's
//! lasting copy before the device is answered, with their hash in `sha256`
//! beside the meta, and are read from the copy when the upload is laid out
//! (`unpack`), up to `LAID_OUT_ROOM` for all uploads together.
//!
//! A file is taken only if its bytes are a kind the core names
//! (`Kind::of`), and a zip only if its directory stays within the limits
//! here: checked before anything is kept, and nothing is unpacked.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use todayd_core::{
    sync::sha256_hex,
    uploads::{self, Kind, Upload},
};

use crate::durable::Kept;

pub mod look;
pub mod unpack;

/// The most entries a zip may list.
pub const MAX_ENTRIES: usize = 20_000;
/// The most a zip may hold unpacked, all entries together.
pub const MAX_UNPACKED: u64 = 512 << 20;
/// The most times larger than the zip its content may be: a zip of text
/// packs to a tenth or so, a zip bomb to a thousandth.
pub const MAX_RATIO: u64 = 200;

/// What all uploads of a journal may have laid out at a time, in bytes,
/// on a pod with no disk of its own: the least lately looked at is laid
/// out again when it is next needed (`unpack`).
pub const LAID_OUT_ROOM: u64 = 64 << 20;

pub(crate) const FILE: &str = "file";
const META: &str = "meta.json";
/// The hash of an upload's bytes, where they are in the lasting copy.
const SHA256: &str = "sha256";

/// Where a journal's uploads are.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    /// The journal's folder in the pod's data.
    pub dir: &'a Path,
    /// The journal's lasting copy, on a pod with no disk of its own: an
    /// upload's bytes are there, and not in the folder.
    pub kept: Option<&'a Kept>,
    /// The bytes all uploads together may have laid out; `None` for no
    /// limit (a pod with disks).
    pub room: Option<u64>,
}

impl<'a> Place<'a> {
    /// On a pod with no disk of its own.
    pub fn kept(dir: &'a Path, kept: &'a Kept) -> Self {
        Self { dir, kept: Some(kept), room: Some(LAID_OUT_ROOM) }
    }
}

impl<'a> From<&'a Path> for Place<'a> {
    fn from(dir: &'a Path) -> Self {
        Self { dir, kept: None, room: None }
    }
}

impl<'a> From<&'a PathBuf> for Place<'a> {
    fn from(dir: &'a PathBuf) -> Self {
        Self::from(dir.as_path())
    }
}

/// Whether a file or folder of an upload is no part of what the pod must
/// not lose, by its name: the bytes themselves, which the lasting copy has
/// under the upload's id, and what was laid out of them.
pub fn made_again(name: &str) -> bool {
    name == FILE || name == unpack::INPUT || name == unpack::UNPACKED
}

/// Why a file isn't kept, in a sentence for me.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A journal's uploads: `dir` is its folder in the pod's data.
pub fn folder(dir: &Path) -> PathBuf {
    dir.join("uploads")
}

/// Checks `bytes` and keeps them as an upload named `name`. With a
/// lasting copy the bytes are in it before this returns; the meta is among
/// the pod's other files, for the caller to keep before it answers.
pub fn add<'a>(at: impl Into<Place<'a>>, name: &str, bytes: &[u8]) -> io::Result<Result<Upload, Refused>> {
    add_from(at, name, bytes, None)
}

/// An attachment of the mail at Gmail link `link`, added as `add` does,
/// marked as mail (`Upload::from_mail`).
pub fn add_from_mail<'a>(at: impl Into<Place<'a>>, name: &str, bytes: &[u8], link: &str) -> io::Result<Result<Upload, Refused>> {
    add_from(at, name, bytes, Some(link.to_owned()))
}

fn add_from<'a>(at: impl Into<Place<'a>>, name: &str, bytes: &[u8], from_mail: Option<String>) -> io::Result<Result<Upload, Refused>> {
    let at = at.into();
    let name = uploads::safe_name(name);
    let kind = match check(&name, bytes) {
        Ok(kind) => kind,
        Err(refused) => return Ok(Err(refused)),
    };
    let folder = folder(at.dir);
    fs::create_dir_all(&folder)?;
    let id = loop {
        let mut random = [0u8; 4];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        if !folder.join(&id).exists() {
            break id;
        }
    };
    let upload = Upload { id: id.clone(), name, size: bytes.len() as u64, kind, added: now(), from_mail };
    if let Some(kept) = at.kept {
        kept.put_upload(&id, bytes)?;
    }
    // Written whole beside its place, then renamed: an upload is there
    // with its file and its meta, or not at all.
    let new = folder.join(format!(".{id}.new"));
    fs::create_dir(&new)?;
    let content = match at.kept {
        Some(_) => fs::write(new.join(SHA256), sha256_hex(bytes)),
        None => fs::write(new.join(FILE), bytes),
    };
    let written = content
        .and_then(|()| fs::write(new.join(META), serde_json::to_vec_pretty(&upload).expect("serializes")))
        .and_then(|()| fs::rename(&new, folder.join(&id)));
    if let Err(e) = written {
        let _ = fs::remove_dir_all(&new);
        forget(at, &id);
        return Err(e);
    }
    Ok(Ok(upload))
}

/// Takes an upload's bytes out of the lasting copy, once nothing names
/// them. One left behind costs its bytes and nothing else.
fn forget(at: Place, id: &str) {
    if let Some(kept) = at.kept
        && let Err(e) = kept.forget_upload(id)
    {
        eprintln!("Could not delete the uploaded file {id} from the lasting copy of journal {}: {e}", kept.id());
    }
}

/// An upload's bytes, as they were added: from the folder, or from the
/// lasting copy, checked against their hash.
pub fn bytes<'a>(at: impl Into<Place<'a>>, id: &str) -> io::Result<Vec<u8>> {
    let at = at.into();
    let home = folder(at.dir).join(id);
    match (fs::read(home.join(FILE)), at.kept) {
        (Err(e), Some(kept)) if e.kind() == io::ErrorKind::NotFound => {
            let sha256 = fs::read_to_string(home.join(SHA256))?;
            kept.upload(id, sha256.trim())?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "The file is gone from the object store"))
        }
        (read, _) => read,
    }
}

/// Moves into the lasting copy the bytes of the uploads the folder still
/// holds whole: a journal brought to a pod that keeps one. How many.
pub fn keep_local(at: Place) -> io::Result<usize> {
    let Some(kept) = at.kept else { return Ok(0) };
    let mut moved = 0;
    for upload in list(at.dir)? {
        let home = folder(at.dir).join(&upload.id);
        let Ok(bytes) = fs::read(home.join(FILE)) else { continue };
        kept.put_upload(&upload.id, &bytes)?;
        fs::write(home.join(SHA256), sha256_hex(&bytes))?;
        fs::remove_file(home.join(FILE))?;
        moved += 1;
    }
    Ok(moved)
}

/// The kind of a file to keep, or why it isn't taken.
pub fn check(name: &str, bytes: &[u8]) -> Result<Kind, Refused> {
    if bytes.len() > uploads::MAX_SIZE {
        return Err(Refused(format!("{name} is larger than {}, the most a file can be", uploads::size_label(uploads::MAX_SIZE as u64))));
    }
    let kind = Kind::of(name, bytes).ok_or_else(|| Refused(format!("{name} isn't a kind of file the agent takes: only {}, told by what the file holds", uploads::KINDS)))?;
    if kind == Kind::Zip {
        check_zip(name, bytes)?;
    }
    Ok(kind)
}

/// A zip's directory against the limits, before anything is unpacked.
/// The sizes are the directory's own claims; unpacking counts again.
fn check_zip(name: &str, bytes: &[u8]) -> Result<(), Refused> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).map_err(|e| Refused(format!("{name} can't be read as a zip ({e})")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(Refused(format!("{name} lists {} files, more than the {MAX_ENTRIES} a zip may hold", archive.len())));
    }
    let mut unpacked: u64 = 0;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(|e| Refused(format!("{name} can't be read as a zip ({e})")))?;
        unpacked = unpacked.saturating_add(entry.size());
    }
    if unpacked > MAX_UNPACKED {
        return Err(Refused(format!("{name} would unpack to {}, more than the {} a zip may hold", uploads::size_label(unpacked), uploads::size_label(MAX_UNPACKED))));
    }
    if unpacked / MAX_RATIO > bytes.len() as u64 {
        return Err(Refused(format!("{name} would unpack to more than {MAX_RATIO} times its size, which no zip of notes does")));
    }
    Ok(())
}

/// The uploads kept, the newest first.
pub fn list(dir: &Path) -> io::Result<Vec<Upload>> {
    let mut found = Vec::new();
    let entries = match fs::read_dir(folder(dir)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let name = entry?.file_name();
        if let Some(upload) = name.to_str().and_then(|id| get(dir, id)) {
            found.push(upload);
        }
    }
    found.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.id.cmp(&b.id)));
    Ok(found)
}

/// One upload, if it is kept.
pub fn get(dir: &Path, id: &str) -> Option<Upload> {
    if !uploads::is_id(id) {
        return None;
    }
    let upload: Upload = serde_json::from_slice(&fs::read(folder(dir).join(id).join(META)).ok()?).ok()?;
    (upload.id == id).then_some(upload)
}

/// Deletes an upload; false if there was none.
pub fn remove<'a>(at: impl Into<Place<'a>>, id: &str) -> io::Result<bool> {
    let at = at.into();
    if get(at.dir, id).is_none() {
        return Ok(false);
    }
    unpack::make_writable(&folder(at.dir).join(id));
    fs::remove_dir_all(folder(at.dir).join(id))?;
    forget(at, id);
    Ok(true)
}

/// Deletes the uploads added more than `KEPT_DAYS` ago, and what a write
/// that was cut short left; how many uploads went.
pub fn sweep<'a>(at: impl Into<Place<'a>>) -> io::Result<usize> {
    sweep_at(at.into(), now())
}

fn sweep_at(at: Place, now: u64) -> io::Result<usize> {
    let dir = at.dir;
    let kept = uploads::KEPT_DAYS * 24 * 60 * 60;
    let mut gone = 0;
    for upload in list(dir)? {
        if upload.added + kept < now {
            unpack::make_writable(&folder(dir).join(&upload.id));
            fs::remove_dir_all(folder(dir).join(&upload.id))?;
            forget(at, &upload.id);
            gone += 1;
        }
    }
    if let Ok(entries) = fs::read_dir(folder(dir)) {
        for entry in entries.flatten() {
            let stale = entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at + Duration::from_secs(60 * 60) < SystemTime::now());
            if entry.file_name().to_string_lossy().ends_with(".new") && stale {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(gone)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;

    use super::*;

    /// A zip of these files.
    pub(crate) fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for (name, bytes) in files {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_file_is_kept_listed_and_removed() {
        let dir = TempDir::new().unwrap();
        let first = add(dir.path(), "/tmp/notes (1).txt", b"hello\n").unwrap().unwrap();
        assert_eq!((first.name.as_str(), first.size, first.kind), ("notes _1_.txt", 6, Kind::Text));
        assert_eq!(bytes(dir.path(), &first.id).unwrap(), b"hello\n");
        // The same name again is another upload.
        let second = add(dir.path(), "notes (1).txt", b"hello\n").unwrap().unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(list(dir.path()).unwrap().len(), 2);
        assert!(remove(dir.path(), &first.id).unwrap());
        assert!(!remove(dir.path(), &first.id).unwrap());
        assert!(!remove(dir.path(), "../uploads").unwrap());
        assert_eq!(list(dir.path()).unwrap(), [second]);
    }

    #[test]
    fn what_isnt_a_kind_taken_leaves_nothing() {
        let dir = TempDir::new().unwrap();
        let refused = add(dir.path(), "notes.txt", b"\x7fELF\x02\x01\x01\x00").unwrap().unwrap_err();
        assert!(refused.0.contains("notes.txt isn't a kind of file the agent takes"), "{refused}");
        assert!(add(dir.path(), "tool.exe", b"only words").unwrap().is_ok());
        assert!(add(dir.path(), "paper.pdf", b"%PDF-1.4\n...").unwrap().is_ok());
        let refused = add(dir.path(), "not.zip", b"PK\x03\x04 and then nothing a zip has").unwrap().unwrap_err();
        assert!(refused.0.contains("can't be read as a zip"), "{refused}");
        assert_eq!(list(dir.path()).unwrap().len(), 2);
    }

    #[test]
    fn a_zip_is_held_to_its_limits_before_it_is_kept() {
        let dir = TempDir::new().unwrap();
        let fine = zip_of(&[("Keep/a.json", b"{\"title\": \"a\"}"), ("Keep/photo.jpg", b"\xff\xd8\xff\xe0")]);
        assert_eq!(add(dir.path(), "keep.zip", &fine).unwrap().unwrap().kind, Kind::Zip);
        // 60 MB of zeros packs to a few KB: far over the ratio.
        let zeros = vec![0u8; 60 << 20];
        let bomb = zip_of(&[("zeros.txt", &zeros)]);
        assert!(bomb.len() < 1 << 20);
        let refused = add(dir.path(), "bomb.zip", &bomb).unwrap().unwrap_err();
        assert!(refused.0.contains("more than 200 times its size"), "{refused}");
        assert_eq!(list(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn an_upload_goes_after_thirty_days() {
        let dir = TempDir::new().unwrap();
        let upload = add(dir.path(), "a.txt", b"a").unwrap().unwrap();
        let day = 24 * 60 * 60;
        assert_eq!(sweep_at(dir.path().into(), upload.added + 29 * day).unwrap(), 0);
        assert_eq!(sweep_at(dir.path().into(), upload.added + 31 * day).unwrap(), 1);
        assert!(get(dir.path(), &upload.id).is_none());
    }
}
