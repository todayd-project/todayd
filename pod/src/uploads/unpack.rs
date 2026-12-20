//! An upload laid out for reading (docs/epics/done/uploads.md, UP-2): `input/`
//! beside its file, made the first time something looks at it. A file
//! alone is there under its name; a zip's entries are there under their
//! paths, but only the ones of a kind taken (`Kind::of`, by their bytes).
//! A PDF is there as its text, `report.pdf.txt`: nothing downstream gets
//! a PDF's bytes. Everything else in a zip (photos, recordings, programs,
//! a zip inside it) is never written out, only counted.
//!
//! What was laid out is kept in `unpacked.json`; `input/` is read-only by
//! its permissions once written.
//!
//! On a pod with no disk of its own the folder is memory, and what is
//! laid out has a room (`Place::room`), for all of a journal's uploads
//! together: laying one out takes the ones looked at least lately out of
//! the folder (`Space`), to be laid out again from their bytes when next
//! needed, and an upload that doesn't fit alone is refused. One a program
//! is running over stays (`hold`).

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use todayd_core::uploads::{self as core, Kind};

use super::{MAX_UNPACKED, Place, folder, get, list};

pub(super) const INPUT: &str = "input";
pub(super) const UNPACKED: &str = "unpacked.json";
/// The largest single entry laid out.
const MAX_ENTRY: u64 = core::MAX_SIZE as u64;

/// Reads a PDF's text, page by page (the pod's `pdf-text`, a process of
/// its own: `agent::web`).
pub type PdfText<'a> = &'a (dyn Fn(Vec<u8>) -> Result<Vec<String>, String> + Sync);

/// One file laid out in `input/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its path in `input/`, with `/` between parts; a PDF's ends `.txt`.
    pub path: String,
    pub kind: Kind,
    /// The size of what is laid out: a PDF's text, not its file.
    pub size: u64,
    /// A PDF's pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
}

/// What an upload holds, as laid out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unpacked {
    pub files: Vec<Item>,
    /// What a zip held that wasn't laid out, counted by its name's ending
    /// (`.jpg`; `(none)` without one): not a kind taken.
    pub left_out: BTreeMap<String, usize>,
    /// Entries skipped for where they point: a path out of the zip, a link.
    pub unsafe_paths: usize,
    /// Entries skipped for their size.
    pub too_large: usize,
    /// PDFs whose text couldn't be read, by name.
    pub unread_pdfs: Vec<String>,
    /// Laying out stopped at the limit on a zip's content.
    pub cut: bool,
}

/// One at a time: two looks at the same upload don't lay it out twice.
static LAYING_OUT: Mutex<()> = Mutex::new(());

/// Where upload `id`'s files are laid out.
pub fn input(dir: &Path, id: &str) -> PathBuf {
    folder(dir).join(id).join(INPUT)
}

/// The uploads something is reading now, by their folders: they aren't
/// taken out of the folder to make room.
static HELD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Keeps what upload `id` has laid out in the folder until dropped.
pub struct Held(PathBuf);

/// Take it before laying the upload out, and keep it while reading.
pub fn hold(dir: &Path, id: &str) -> Held {
    let home = folder(dir).join(id);
    HELD.lock().unwrap_or_else(|e| e.into_inner()).push(home.clone());
    Held(home)
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = held.iter().position(|home| home == &self.0) {
            held.swap_remove(at);
        }
    }
}

/// The room an upload is laid out in.
struct Space {
    room: Option<u64>,
    /// Laid out so far of this upload.
    written: u64,
    /// What other uploads have laid out, all together.
    others: u64,
    /// The others that can go, the one looked at least lately last.
    can_go: Vec<(PathBuf, u64)>,
}

impl Space {
    fn of(at: Place, id: &str) -> Self {
        let mut space = Self { room: at.room, written: 0, others: 0, can_go: Vec::new() };
        if at.room.is_none() {
            return space;
        }
        let held = HELD.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut found: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
        for other in list(at.dir).unwrap_or_default().into_iter().filter(|u| u.id != id) {
            let home = folder(at.dir).join(&other.id);
            let Ok(bytes) = fs::read(home.join(UNPACKED)) else { continue };
            let Ok(unpacked) = serde_json::from_slice::<Unpacked>(&bytes) else { continue };
            let size: u64 = unpacked.files.iter().map(|f| f.size).sum();
            space.others += size;
            if !held.contains(&home) {
                let looked = fs::metadata(home.join(UNPACKED)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((looked, home, size));
            }
        }
        found.sort_by(|a, b| b.cmp(a));
        space.can_go = found.into_iter().map(|(_, home, size)| (home, size)).collect();
        space
    }

    /// Makes room for `bytes` more of this upload, or says there is none.
    fn take(&mut self, bytes: u64) -> io::Result<()> {
        self.written += bytes;
        let Some(room) = self.room else { return Ok(()) };
        while self.written + self.others > room {
            let Some((home, size)) = self.can_go.pop() else {
                return Err(io::Error::other(format!("it holds more to read than the {} this pod can lay out at a time", core::size_label(room))));
            };
            clear(&home)?;
            self.others -= size;
        }
        Ok(())
    }
}

/// Takes what an upload has laid out away; its bytes stay where they are.
fn clear(home: &Path) -> io::Result<()> {
    match fs::remove_file(home.join(UNPACKED)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let input = home.join(INPUT);
    if input.exists() {
        make_writable(&input);
        fs::remove_dir_all(&input)?;
    }
    Ok(())
}

/// What upload `id` holds, laying it out first if it wasn't yet.
pub fn unpacked<'a>(at: impl Into<Place<'a>>, id: &str, pdf: PdfText) -> io::Result<Unpacked> {
    let at = at.into();
    let upload = get(at.dir, id).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "That file is no longer kept"))?;
    let home = folder(at.dir).join(id);
    let _one = LAYING_OUT.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(bytes) = fs::read(home.join(UNPACKED))
        && let Ok(unpacked) = serde_json::from_slice(&bytes)
    {
        // Looked at now: among the last to make room for another.
        if at.room.is_some() {
            let _ = fs::File::options().append(true).open(home.join(UNPACKED)).and_then(|file| file.set_modified(SystemTime::now()));
        }
        return Ok(unpacked);
    }
    // A laying out cut short: start over.
    clear(&home)?;
    let into = home.join(INPUT);
    let bytes = super::bytes(at, id)?;
    fs::create_dir(&into)?;
    let mut out = Unpacked::default();
    let mut space = Space::of(at, id);
    let laid = if upload.kind == Kind::Zip { lay_out_zip(&bytes, &into, &mut out, pdf, &mut space) } else { lay_out(&upload.name, bytes, &into, &mut out, pdf, &mut space) };
    if let Err(e) = laid {
        let _ = clear(&home);
        return Err(e);
    }
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    make_read_only(&into);
    fs::write(home.join(UNPACKED), serde_json::to_vec(&out).expect("serializes"))?;
    Ok(out)
}

fn lay_out_zip(bytes: &[u8], into: &Path, out: &mut Unpacked, pdf: PdfText, space: &mut Space) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).map_err(io::Error::other)?;
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            out.unsafe_paths += 1;
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        // A path that stays inside, with no link on the way.
        let Some(path) = entry.enclosed_name().filter(|_| !entry.is_symlink()).and_then(|p| p.to_str().map(|s| s.replace('\\', "/"))) else {
            out.unsafe_paths += 1;
            continue;
        };
        if entry.size() > MAX_ENTRY {
            out.too_large += 1;
            continue;
        }
        // Counted as it is read, whatever the directory claimed.
        let mut content = Vec::new();
        (&mut entry).take(MAX_ENTRY + 1).read_to_end(&mut content).map_err(io::Error::other)?;
        if content.len() as u64 > MAX_ENTRY {
            out.too_large += 1;
            continue;
        }
        total += content.len() as u64;
        if total > MAX_UNPACKED {
            out.cut = true;
            break;
        }
        lay_out(&path, content, into, out, pdf, space)?;
    }
    Ok(())
}

/// Writes one file under `into` if its bytes are a kind taken.
fn lay_out(path: &str, content: Vec<u8>, into: &Path, out: &mut Unpacked, pdf: PdfText, space: &mut Space) -> io::Result<()> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (path, kind, content, pages) = match Kind::of(name, &content) {
        Some(Kind::Pdf) => match pdf(content) {
            Ok(pages) if pages.iter().any(|p| !p.trim().is_empty()) => (format!("{path}.txt"), Kind::Pdf, pages.join("\n\n").into_bytes(), Some(pages.len())),
            _ => {
                out.unread_pdfs.push(path.to_owned());
                return Ok(());
            }
        },
        Some(kind @ (Kind::Text | Kind::Json | Kind::Csv)) => (path.to_owned(), kind, content, None),
        // A zip inside a zip stays a file, and isn't one taken.
        Some(Kind::Zip) | None => {
            let ending = name.rfind('.').filter(|at| *at > 0).map_or("(none)".to_owned(), |at| name[at..].to_lowercase());
            *out.left_out.entry(ending).or_default() += 1;
            return Ok(());
        }
    };
    let file = into.join(&path);
    if !file.starts_with(into) || path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        out.unsafe_paths += 1;
        return Ok(());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    // Two entries of one path: the first stays.
    if file.exists() {
        return Ok(());
    }
    space.take(content.len() as u64)?;
    fs::write(&file, &content)?;
    out.files.push(Item { path, kind, size: content.len() as u64, pages });
    Ok(())
}

fn each(path: &Path, change: &dyn Fn(&Path, bool)) {
    let dir = path.is_dir();
    if dir && let Ok(entries) = fs::read_dir(path) {
        entries.flatten().for_each(|entry| each(&entry.path(), change));
    }
    change(path, dir);
}

fn make_read_only(path: &Path) {
    each(path, &|path, dir| {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(if dir { 0o555 } else { 0o444 }));
    });
}

/// Before deleting: a folder that can't be written can't lose its files.
pub fn make_writable(path: &Path) {
    if let Ok(entries) = fs::read_dir(path).or_else(|_| {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
        fs::read_dir(path)
    }) {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
        for entry in entries.flatten() {
            if entry.path().is_dir() && !entry.path().is_symlink() {
                make_writable(&entry.path());
            }
        }
    }
}

/// The bytes of the file laid out at `path`, at most `most` from `offset`,
/// and the file's whole size. `path` must be one of `unpacked`'s.
pub fn read(dir: &Path, id: &str, unpacked: &Unpacked, path: &str, offset: u64, most: usize) -> io::Result<(Vec<u8>, u64)> {
    let item = unpacked.files.iter().find(|item| item.path == path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("The file holds no {path}")))?;
    let mut file = fs::File::open(input(dir, id).join(&item.path))?;
    io::Seek::seek(&mut file, io::SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(most as u64).read_to_end(&mut bytes)?;
    Ok((bytes, item.size))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::super::{add, remove, tests::zip_of};
    use super::*;

    fn no_pdf(_: Vec<u8>) -> Result<Vec<String>, String> {
        Err("no reader".into())
    }

    #[test]
    fn a_zip_is_laid_out_with_only_the_kinds_taken() {
        let dir = TempDir::new().unwrap();
        let zip = zip_of(&[
            ("Keep/a.json", b"{\"title\": \"a\"}"),
            ("Keep/b.json", b"{\"title\": \"b\"}"),
            ("Keep/photo.jpg", b"\xff\xd8\xff\xe0\x00\x10JFIF"),
            ("Keep/voice.3gp", b"\x00\x00\x00\x18ftyp3gp4"),
            ("Keep/tool", b"\x7fELF\x02\x01\x01\x00"),
            ("Keep/inner.zip", b"PK\x05\x06\x00\x00"),
            ("notes.txt", b"hello"),
        ]);
        let upload = add(dir.path(), "keep.zip", &zip).unwrap().unwrap();
        let out = unpacked(dir.path(), &upload.id, &no_pdf).unwrap();
        assert_eq!(out.files.iter().map(|f| (f.path.as_str(), f.kind)).collect::<Vec<_>>(), [("Keep/a.json", Kind::Json), ("Keep/b.json", Kind::Json), ("notes.txt", Kind::Text)]);
        assert_eq!(out.left_out, BTreeMap::from([(".jpg".to_owned(), 1), (".3gp".to_owned(), 1), ("(none)".to_owned(), 1), (".zip".to_owned(), 1)]));
        let input = input(dir.path(), &upload.id);
        assert!(input.join("Keep/a.json").exists() && !input.join("Keep/photo.jpg").exists() && !input.join("Keep/tool").exists());
        // Read-only, and asked again it is as it was, not laid out twice.
        assert!(fs::write(input.join("Keep/a.json"), "x").is_err() && fs::write(input.join("new.txt"), "x").is_err());
        assert_eq!(unpacked(dir.path(), &upload.id, &no_pdf).unwrap(), out);
        assert_eq!(read(dir.path(), &upload.id, &out, "Keep/b.json", 2, 5).unwrap(), (b"title".to_vec(), 14));
        assert!(read(dir.path(), &upload.id, &out, "Keep/photo.jpg", 0, 5).is_err());
        assert!(read(dir.path(), &upload.id, &out, "../meta.json", 0, 5).is_err());
        // And it can still be removed.
        assert!(remove(dir.path(), &upload.id).unwrap());
        assert!(!folder(dir.path()).join(&upload.id).exists());
    }

    #[test]
    fn a_path_out_of_the_zip_is_skipped() {
        let dir = TempDir::new().unwrap();
        let zip = zip_of(&[("../../escaped.txt", b"out"), ("/abs.txt", b"abs"), ("ok.txt", b"in")]);
        let upload = add(dir.path(), "odd.zip", &zip).unwrap().unwrap();
        let out = unpacked(dir.path(), &upload.id, &no_pdf).unwrap();
        assert!(out.files.iter().any(|f| f.path == "ok.txt"));
        assert!(out.files.iter().all(|f| !f.path.contains("..")), "{:?}", out.files);
        assert!(!dir.path().join("escaped.txt").exists() && !folder(dir.path()).join("escaped.txt").exists() && !folder(dir.path()).join(&upload.id).join("escaped.txt").exists());
        assert!(out.unsafe_paths >= 1, "{out:?}");
    }

    #[test]
    fn a_file_alone_is_laid_out_under_its_name_and_a_pdf_as_its_text() {
        let dir = TempDir::new().unwrap();
        let csv = add(dir.path(), "spend.csv", b"month,total\njan,10\n").unwrap().unwrap();
        let out = unpacked(dir.path(), &csv.id, &no_pdf).unwrap();
        assert_eq!(out.files, [Item { path: "spend.csv".into(), kind: Kind::Csv, size: 19, pages: None }]);
        let pdf = add(dir.path(), "report.pdf", b"%PDF-1.4 fake").unwrap().unwrap();
        let read_pdf = |_: Vec<u8>| Ok(vec!["Page one".to_owned(), "Page two".to_owned()]);
        let out = unpacked(dir.path(), &pdf.id, &read_pdf).unwrap();
        assert_eq!(out.files, [Item { path: "report.pdf.txt".into(), kind: Kind::Pdf, size: 18, pages: Some(2) }]);
        assert_eq!(fs::read_to_string(input(dir.path(), &pdf.id).join("report.pdf.txt")).unwrap(), "Page one\n\nPage two");
        // A scanned PDF gives no text, and is said to.
        let scanned = add(dir.path(), "scan.pdf", b"%PDF-1.4 fake").unwrap().unwrap();
        let out = unpacked(dir.path(), &scanned.id, &|_| Ok(vec!["  ".to_owned()])).unwrap();
        assert_eq!((out.files.len(), out.unread_pdfs), (0, vec!["scan.pdf".to_owned()]));
    }
    #[test]
    fn what_is_laid_out_stays_within_its_room() {
        let dir = TempDir::new().unwrap();
        let at = Place { dir: dir.path(), kept: None, room: Some(100) };
        let text = |letter: &str| letter.repeat(40);
        let add_text = |name: &str, letter: &str| add(dir.path(), name, text(letter).as_bytes()).unwrap().unwrap();
        let (a, b, c) = (add_text("a.txt", "a"), add_text("b.txt", "b"), add_text("c.txt", "c"));
        let laid = |id: &str| input(dir.path(), id).exists();
        unpacked(at, &a.id, &no_pdf).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        unpacked(at, &b.id, &no_pdf).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        // Looked at again: `b` is now the one looked at least lately.
        unpacked(at, &a.id, &no_pdf).unwrap();
        unpacked(at, &c.id, &no_pdf).unwrap();
        assert_eq!((laid(&a.id), laid(&b.id), laid(&c.id)), (true, false, true));
        // Laid out again when next needed, from its bytes.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let out = unpacked(at, &b.id, &no_pdf).unwrap();
        assert_eq!(read(dir.path(), &b.id, &out, "b.txt", 0, 100).unwrap().0, text("b").as_bytes());
        assert_eq!((laid(&a.id), laid(&b.id), laid(&c.id)), (false, true, true));
        // One a program is reading stays, whatever its turn.
        {
            let _held = hold(dir.path(), &c.id);
            std::thread::sleep(std::time::Duration::from_millis(20));
            unpacked(at, &b.id, &no_pdf).unwrap();
            unpacked(at, &a.id, &no_pdf).unwrap();
            assert_eq!((laid(&a.id), laid(&b.id), laid(&c.id)), (true, false, true));
        }
        // One that doesn't fit alone is refused, and leaves nothing.
        let large = add(dir.path(), "large.txt", "L".repeat(150).as_bytes()).unwrap().unwrap();
        let error = unpacked(at, &large.id, &no_pdf).unwrap_err();
        assert!(error.to_string().contains("more to read than the 100 B this pod can lay out at a time"), "{error}");
        assert!(!laid(&large.id));
        // Without a room, as on a pod with disks, everything stays.
        for upload in [&a, &b, &c, &large] {
            unpacked(dir.path(), &upload.id, &no_pdf).unwrap();
        }
        assert!(laid(&a.id) && laid(&b.id) && laid(&c.id) && laid(&large.id));
    }

}
