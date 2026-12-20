//! Images added to a day: copied into `attachments/<day>/` in the journal,
//! and linked from the entry with an ordinary markdown image link.
//!
//! Like day files, attachments follow the file-safety rules: the original is
//! only read, an existing file is never overwritten, and nothing is written
//! outside the journal (a symlinked `attachments` folder is refused).

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use chrono::{NaiveTime, Timelike};
use serde::Serialize;

use crate::journal::{self, Error, Journal, Result};

/// The folder in the journal root that holds every day's attachments.
pub const FOLDER: &str = "attachments";

/// File extensions of the images that can be added, for the file dialog's filter.
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg"];

/// How many `-2`, `-3`, ... names are tried before giving up.
const MAX_SUFFIX: u32 = 1000;

/// An image kept in the journal.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Attachment {
    /// Path relative to the journal root, with `/` separators, e.g.
    /// `attachments/2026-10-18/whiteboard.jpg`.
    pub path: String,
    /// The markdown image link for the entry, e.g.
    /// `![whiteboard](attachments/2026-10-18/whiteboard.jpg)`.
    pub markdown: String,
}

/// The result of adding several image files (a drop, the file dialog).
#[derive(Debug, Serialize, Default)]
pub struct Added {
    /// The images kept, in the order given.
    pub added: Vec<Attachment>,
    /// The files that were not, by name, with the reason unless it is simply
    /// "not an image", e.g. `notes.txt` or `photo.png (Permission denied)`.
    pub refused: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    Svg,
}

impl Format {
    fn from_extension(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "gif" => Self::Gif,
            "webp" => Self::Webp,
            "svg" => Self::Svg,
            _ => return None,
        })
    }

    /// Recognises the format from the file's first bytes. Raster formats
    /// have fixed signatures; SVG is text, so it is accepted when an `<svg`
    /// tag opens within the first few kB.
    fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else if is_svg(bytes) {
            Some(Self::Svg)
        } else {
            None
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Svg => "image/svg+xml",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Svg => "svg",
        }
    }
}

/// The extension of the image these bytes are, by their content (`png`,
/// `svg`…), or `None` when they aren't one of the kinds kept.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    Format::sniff(bytes).map(Format::extension)
}

fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    let Ok(text) = std::str::from_utf8(head).or_else(|e| {
        // The 4 kB cut may split a character; the valid part is enough.
        std::str::from_utf8(&head[..e.valid_up_to()])
    }) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<') && text.contains("<svg")
}

fn not_an_image() -> Error {
    Error::new("not_image", "Only PNG, JPEG, GIF, WebP and SVG images can be added")
}

impl Journal {
    /// Copies the image file at `source` into the attachments of `date`,
    /// keeping its name, and returns the link to put in the entry. The file
    /// must be an image both by its extension and by its content.
    pub fn add_image_file(&self, date: &str, source: &Path) -> Result<Attachment> {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (stem, ext) = split_name(&name);
        let format = Format::from_extension(ext).ok_or_else(not_an_image)?;
        let meta = fs::metadata(source)?;
        if !meta.is_file() {
            return Err(not_an_image());
        }
        let bytes = fs::read(source)?;
        if Format::sniff(&bytes) != Some(format) {
            return Err(not_an_image());
        }
        self.add_image(date, stem, ext, &bytes)
    }

    /// Adds several image files with `add_image_file`. A file that can't be
    /// added doesn't stop the others.
    pub fn add_image_files(&self, date: &str, sources: &[PathBuf]) -> Result<Added> {
        journal::parse_date(date)?;
        let mut result = Added::default();
        for source in sources {
            match self.add_image_file(date, source) {
                Ok(attachment) => result.added.push(attachment),
                Err(e) => {
                    let name = source.file_name().unwrap_or(source.as_os_str()).to_string_lossy();
                    result.refused.push(match e.kind {
                        "not_image" => name.into_owned(),
                        _ => format!("{name} ({})", e.message),
                    });
                }
            }
        }
        Ok(result)
    }

    /// Keeps image bytes that have no file name (a paste), naming them from
    /// `time`: `pasted-0912.png`. The format comes from the bytes.
    pub fn add_pasted_image(&self, date: &str, bytes: &[u8], time: NaiveTime) -> Result<Attachment> {
        let format = Format::sniff(bytes).ok_or_else(not_an_image)?;
        let stem = format!("pasted-{:02}{:02}", time.hour(), time.minute());
        self.add_image(date, &stem, format.extension(), bytes)
    }

    /// Keeps image bytes that came with a name but no file to read (Android's
    /// picker and camera). The format comes from the bytes; the name's
    /// extension is kept only if it agrees with them.
    pub fn add_named_image(&self, date: &str, name: &str, bytes: &[u8]) -> Result<Attachment> {
        let format = Format::sniff(bytes).ok_or_else(not_an_image)?;
        let (stem, ext) = split_name(name);
        let ext = if Format::from_extension(ext) == Some(format) { ext } else { format.extension() };
        self.add_image(date, stem, ext, bytes)
    }

    /// Reads an image for display, given the path in its link relative to
    /// the journal root (already percent-decoded). Returns the bytes and
    /// their content type. Any image in the journal can be shown, not only
    /// those under `attachments`; anything outside it is refused, including
    /// through `..` or a symlink, as are absolute paths and non-image files.
    pub fn image(&self, link_path: &str) -> Result<(Vec<u8>, &'static str)> {
        let (path, format) = self.image_path(link_path)?;
        Ok((fs::read(path)?, format.content_type()))
    }

    /// Whether `image` would find a picture at this link path.
    pub fn image_exists(&self, link_path: &str) -> bool {
        self.image_path(link_path).is_ok()
    }

    fn image_path(&self, link_path: &str) -> Result<(PathBuf, Format)> {
        let relative = Path::new(link_path);
        if link_path.is_empty() || relative.has_root() || relative.is_absolute() {
            return Err(Error::new("invalid", "Not a path inside the journal"));
        }
        let ext = relative.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let format = Format::from_extension(ext).ok_or_else(not_an_image)?;
        let path = fs::canonicalize(self.root().join(relative))?;
        if !path.starts_with(self.root()) {
            return Err(Error::new("invalid", "Not a path inside the journal"));
        }
        if !fs::metadata(&path)?.is_file() {
            return Err(Error::new("invalid", "Not a regular file"));
        }
        Ok((path, format))
    }

    fn add_image(&self, date: &str, stem: &str, ext: &str, bytes: &[u8]) -> Result<Attachment> {
        journal::parse_date(date)?;
        let dir = self.root().join(FOLDER);
        ensure_dir(&dir)?;
        let dir = dir.join(date);
        ensure_dir(&dir)?;

        let stem = clean_stem(stem);
        let ext = ext.to_ascii_lowercase();
        for n in 1..=MAX_SUFFIX {
            let name = match n {
                1 => format!("{stem}.{ext}"),
                _ => format!("{stem}-{n}.{ext}"),
            };
            let path = dir.join(&name);
            let placed = match fs::symlink_metadata(&path) {
                Ok(meta) => meta.is_file() && meta.len() == bytes.len() as u64
                    && fs::read(&path)? == bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => write_new(&path, bytes)?,
                Err(e) => return Err(e.into()),
            };
            if placed {
                return Ok(attachment(date, &name));
            }
        }
        Err(Error::new("io", "Too many images with the same name"))
    }
}

/// Splits `photo.final.JPG` into `("photo.final", "JPG")`. A name without a
/// dot, or one that is only a dot and an extension, has an empty stem or
/// extension.
fn split_name(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) => (stem, ext),
        None => (name, ""),
    }
}

/// Makes a file stem safe for the attachments folder and for a markdown
/// link: characters that would break the link or the path become `-`, and
/// leading dots are dropped so the file isn't hidden. Spaces and non-ASCII
/// letters are kept.
fn clean_stem(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .map(|c| match c {
            '/' | '\\' | '[' | ']' | '(' | ')' | '<' | '>' | '#' | '%' | '?' | '*' | ':'
            | '"' | '|' | '`' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    match cleaned {
        "" => "image".to_owned(),
        s => s.to_owned(),
    }
}

/// Creates `dir` if it doesn't exist. An existing entry must be a real
/// folder: following a symlink here could write outside the journal.
fn ensure_dir(dir: &Path) -> Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(Error::new(
            "invalid",
            format!("{} is not a folder", dir.display()),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(dir) {
            Ok(()) => Ok(()),
            // Created by someone else in between: check what it is.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => ensure_dir(dir),
            Err(e) => Err(e.into()),
        },
        Err(e) => Err(e.into()),
    }
}

/// Writes `bytes` to `path` only if nothing is there yet. Returns `false` if
/// a file appeared at `path` in the meantime, so the caller tries another
/// name.
///
/// The bytes go to a hidden temp file first, which is then hard-linked to
/// `path`: unlike a rename, a hard link fails when the target exists, so it
/// can never replace a file. Filesystems without hard links (FAT, some
/// network mounts) fall back to a rename after checking the name is free.
fn write_new(path: &Path, bytes: &[u8]) -> Result<bool> {
    let tmp = temp_path(path);
    let written = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    let result = match fs::hard_link(&tmp, path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(_) => match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::rename(&tmp, path).map(|()| true).map_err(Error::from)
            }
            Ok(_) => Ok(false),
            Err(e) => Err(e.into()),
        },
    };
    let _ = fs::remove_file(&tmp);
    result
}

fn temp_path(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.todayd-new"))
}

/// Encodes 8-bit RGBA pixels (as a clipboard gives them) as a PNG file.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgba))
        .map_err(|e| Error::new("io", format!("Could not encode the image: {e}")))?;
    Ok(out)
}

/// Decodes `%XX` escapes in a URL path. `None` if an escape is malformed or
/// the result isn't UTF-8.
pub fn percent_decode(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(b);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

fn attachment(date: &str, name: &str) -> Attachment {
    let path = format!("{FOLDER}/{date}/{name}");
    let alt = split_name(name).0;
    // `clean_stem` already removed everything that breaks a link except
    // spaces, which CommonMark doesn't allow in a bare link destination.
    // Unicode's other spaces are encoded too (a Mac's screenshot has a
    // narrow no-break space before its AM or PM): CommonMark allows them,
    // but a reader that ends a destination at any space would not.
    let mut target = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_whitespace() {
            let mut utf8 = [0; 4];
            for byte in c.encode_utf8(&mut utf8).bytes() {
                target.push_str(&format!("%{byte:02X}"));
            }
        } else {
            target.push(c);
        }
    }
    let markdown = format!("![{alt}]({target})");
    Attachment { path, markdown }
}

/// What an image shows, read by a model once and kept beside it in the
/// journal (`<image>.json`, `about_path`), for every use that needs it: a
/// note's merge first; later routing, search by labels, a descriptive name
/// in place of the file's (the developer, 2026-11-08: an image read is
/// costly, so it is done once and serves every later use). `sha256` is the
/// image's as read: a changed image is read again. Fields added later are
/// optional, so an older file still reads.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct About {
    pub version: u32,
    /// The image's SHA-256, hex, when it was read.
    pub sha256: String,
    /// When it was read (`2026-11-08 22:40`, local).
    pub read_at: String,
    /// The model that read it.
    pub model: String,
    /// `photo`, `screenshot`, `document`, `diagram` or `other`.
    #[serde(default)]
    pub kind: String,
    /// A short descriptive name, a few words.
    #[serde(default)]
    pub name: String,
    /// What it shows, in one to three sentences.
    #[serde(default)]
    pub summary: String,
    /// The words visible in it, as written; empty when none.
    #[serde(default)]
    pub text: String,
    /// A few labels, lowercase.
    #[serde(default)]
    pub labels: Vec<String>,
}

/// The version of `About` written now.
pub const ABOUT_VERSION: u32 = 1;

/// Where the reading of the image at `path` (`attachments/<day>/<name>`) is
/// kept: beside it, `<name>.json`, so it syncs with the image.
pub fn about_path(path: &str) -> String {
    format!("{path}.json")
}

/// The images `text` (markdown) links to in the journal, in order, each
/// once, as journal paths (`attachments/2026-11-08/shot 1.png`): `![alt](…)`
/// links to a day's attachments folder, percent-encoding undone.
pub fn image_links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("![") {
        rest = &rest[at + 2..];
        let Some(close) = rest.find("](") else { break };
        let after = &rest[close + 2..];
        let Some(end) = after.find(')') else { break };
        let raw = after[..end].trim().trim_start_matches('<').trim_end_matches('>');
        let path = percent_decode(raw).unwrap_or_else(|| raw.to_owned());
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() == 3 && parts[0] == FOLDER && crate::journal::parse_date(parts[1]).is_ok() && !parts[2].is_empty() && !parts[2].starts_with('.') && !out.contains(&path) {
            out.push(path);
        }
        rest = after;
    }
    out
}

/// A day or note as an export to a repo writes it, its images folded
/// (`docs/areas/storage.md`, export only): GitHub draws an image link at
/// full size, so a line of images becomes a closed `<details>` named after
/// them, and a line of text and images keeps its text, the images as plain
/// links, with the fold under it. Fenced code is left as it is, and so is
/// every line without an image. The journal's own files are never changed.
pub fn fold_images(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<&str> = None;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let body = line.trim_end_matches(['\n', '\r']);
        let start = body.trim_start();
        if let Some(open) = fence {
            if start.starts_with(open) {
                fence = None;
            }
            out.push_str(line);
            continue;
        }
        if let Some(open) = ["```", "~~~"].into_iter().find(|f| start.starts_with(f)) {
            fence = Some(open);
            out.push_str(line);
            continue;
        }
        let spans = image_spans(body);
        if spans.is_empty() {
            out.push_str(line);
            continue;
        }
        let eol = match &line[body.len()..] {
            "" => "\n",
            eol => eol,
        };
        // The line with its images as plain links, and whether it holds
        // anything else.
        let mut plain = String::new();
        let mut other = String::new();
        let mut at = 0;
        for span in &spans {
            plain.push_str(&body[at..span.start]);
            other.push_str(&body[at..span.start]);
            plain.push_str(&body[span.start + 1..span.link_end]);
            at = span.end;
        }
        plain.push_str(&body[at..]);
        other.push_str(&body[at..]);
        if !other.trim().is_empty() {
            out.push_str(&plain);
            out.push_str(eol);
        }
        let names: Vec<String> = spans.iter().map(|s| html_escape(&s.name)).collect();
        let links: Vec<&str> = spans.iter().map(|s| &body[s.start..s.link_end]).collect();
        // The blank lines let GitHub read the link inside as markdown, and
        // end the HTML block before the next line.
        out.push_str(&format!("<details>{eol}<summary>{}</summary>{eol}{eol}{}{eol}{eol}</details>{eol}", names.join(", "), links.join(" ")));
        if lines.peek().is_some_and(|next| !next.trim().is_empty()) {
            out.push_str(eol);
        }
    }
    out
}

/// An image link in a line: `![alt](target)`, from `start` to `link_end`,
/// and to `end` with a ` <!-- shown -->` after it.
struct ImageSpan {
    start: usize,
    link_end: usize,
    end: usize,
    /// The alt text, else the file's name.
    name: String,
}

fn image_spans(line: &str) -> Vec<ImageSpan> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find("![") {
        let start = from + at;
        let Some(close) = line[start + 2..].find("](") else { break };
        let alt = &line[start + 2..start + 2 + close];
        let target_at = start + 2 + close + 2;
        let Some(end) = line[target_at..].find(')') else { break };
        let link_end = target_at + end + 1;
        let target = line[target_at..link_end - 1].trim().trim_start_matches('<').trim_end_matches('>');
        let name = match alt.trim() {
            "" => {
                let file = target.rsplit('/').next().unwrap_or(target);
                percent_decode(file).unwrap_or_else(|| file.to_owned())
            }
            alt => alt.to_owned(),
        };
        let end = link_end + line[link_end..].strip_prefix(" <!-- shown -->").map_or(0, |_| " <!-- shown -->".len());
        spans.push(ImageSpan { start, link_end, end, name });
        from = end;
    }
    spans
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const DAY: &str = "2026-10-18";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest of a png";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0 rest of a jpeg";

    fn journal() -> (TempDir, Journal) {
        let dir = TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    /// A source file outside the journal, as the user's original.
    fn source(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn day_files(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir.path().join(FOLDER).join(DAY))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn bytes_with_a_name_keep_it_and_take_their_format_from_the_bytes() {
        let (dir, journal) = journal();
        let named = journal.add_named_image(DAY, "PXL 01.JPG", JPEG).unwrap();
        assert!(named.path.starts_with("attachments/2026-10-18/") && named.path.ends_with(".jpg"));
        assert_eq!(fs::read(dir.path().join(&named.path)).unwrap(), JPEG);
        // A name that says something else, or nothing.
        assert!(journal.add_named_image(DAY, "shot.jpg", PNG).unwrap().path.ends_with("/shot.png"));
        assert!(journal.add_named_image(DAY, "1000012345", PNG).unwrap().path.ends_with("/1000012345.png"));
        assert_eq!(journal.add_named_image(DAY, "movie.png", b"not an image").unwrap_err().kind, "not_image");
    }

    #[test]
    fn copies_the_image_and_keeps_its_name() {
        let (dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        let original = source(&outside, "whiteboard.JPG", JPEG);

        let added = journal.add_image_file(DAY, &original).unwrap();
        assert_eq!(added.path, "attachments/2026-10-18/whiteboard.jpg");
        assert_eq!(added.markdown, "![whiteboard](attachments/2026-10-18/whiteboard.jpg)");
        assert_eq!(fs::read(dir.path().join(&added.path)).unwrap(), JPEG);
        assert_eq!(fs::read(&original).unwrap(), JPEG); // the original stays
        assert_eq!(day_files(&dir), ["whiteboard.jpg"]); // no temp file left
    }

    #[test]
    fn a_taken_name_gets_a_number_and_the_same_image_is_reused() {
        let (dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        let first = source(&outside, "shot.png", PNG);
        let other = TempDir::new().unwrap();
        let second = source(&other, "shot.png", b"\x89PNG\r\n\x1a\nanother png");

        let a = journal.add_image_file(DAY, &first).unwrap();
        let b = journal.add_image_file(DAY, &second).unwrap();
        let again = journal.add_image_file(DAY, &first).unwrap();
        assert_eq!(a.path, "attachments/2026-10-18/shot.png");
        assert_eq!(b.path, "attachments/2026-10-18/shot-2.png");
        assert_eq!(again, a);
        assert_eq!(fs::read(dir.path().join(&a.path)).unwrap(), PNG);
        assert_eq!(day_files(&dir), ["shot-2.png", "shot.png"]);
    }

    #[test]
    fn only_images_are_accepted() {
        let (dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        for (name, bytes) in [
            ("notes.txt", b"just text".as_slice()),
            ("fake.png", b"just text"),
            ("mislabelled.png", JPEG),
            ("noext", PNG),
            ("photo.heic", b"\0\0\0\x18ftypheic"),
        ] {
            let path = source(&outside, name, bytes);
            let err = journal.add_image_file(DAY, &path).unwrap_err();
            assert_eq!(err.kind, "not_image", "{name}");
        }
        let folder = source(&outside, "folder.png", b"");
        fs::remove_file(&folder).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(journal.add_image_file(DAY, &folder).is_err());
        assert!(!dir.path().join(FOLDER).join(DAY).join("folder.png").exists());

        let svg = source(&outside, "icon.svg", b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<svg></svg>");
        assert!(journal.add_image_file(DAY, &svg).is_ok());
        let gif = source(&outside, "a.gif", b"GIF89a....");
        assert!(journal.add_image_file(DAY, &gif).is_ok());
        let webp = source(&outside, "a.webp", b"RIFF\x10\0\0\0WEBPVP8 ");
        assert!(journal.add_image_file(DAY, &webp).is_ok());
    }

    #[test]
    fn several_files_are_added_and_the_rest_named() {
        let (_dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        let sources = [
            source(&outside, "cat.jpg", JPEG),
            source(&outside, "notes.txt", b"text"),
            outside.path().join("gone.png"),
            source(&outside, "dog.png", PNG),
        ];
        let result = journal.add_image_files(DAY, &sources).unwrap();
        let added: Vec<_> = result.added.iter().map(|a| a.path.as_str()).collect();
        assert_eq!(added, ["attachments/2026-10-18/cat.jpg", "attachments/2026-10-18/dog.png"]);
        assert_eq!(result.refused[0], "notes.txt");
        assert!(result.refused[1].starts_with("gone.png ("), "{:?}", result.refused[1]);
        assert_eq!(journal.add_image_files("bad", &sources).unwrap_err().kind, "invalid");
    }

    #[test]
    fn names_are_made_safe_for_links_and_paths() {
        let (_dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        let cases = [
            ("my photo (1).png", "![my photo -1-](attachments/2026-10-18/my%20photo%20-1-.png)"),
            // A Mac's screenshot: a narrow no-break space (U+202F) before PM.
            ("Shot at 5.46.27\u{202f}PM.png", "![Shot at 5.46.27\u{202f}PM](attachments/2026-10-18/Shot%20at%205.46.27%E2%80%AFPM.png)"),
            ("[draft]#2.png", "![-draft--2](attachments/2026-10-18/-draft--2.png)"),
            (".hidden.png", "![hidden](attachments/2026-10-18/hidden.png)"),
            (".png", "![image](attachments/2026-10-18/image.png)"),
            ("화이트보드.png", "![화이트보드](attachments/2026-10-18/화이트보드.png)"),
        ];
        for (name, markdown) in cases {
            let path = source(&outside, name, PNG);
            assert_eq!(journal.add_image_file(DAY, &path).unwrap().markdown, markdown);
        }
    }

    #[test]
    fn a_pasted_image_is_named_from_the_time() {
        let (dir, journal) = journal();
        let at = NaiveTime::from_hms_opt(9, 5, 0).unwrap();
        let added = journal.add_pasted_image(DAY, PNG, at).unwrap();
        assert_eq!(added.markdown, "![pasted-0905](attachments/2026-10-18/pasted-0905.png)");
        let jpeg = journal.add_pasted_image(DAY, JPEG, at).unwrap();
        assert_eq!(jpeg.path, "attachments/2026-10-18/pasted-0905.jpg");
        assert_eq!(journal.add_pasted_image(DAY, b"text", at).unwrap_err().kind, "not_image");
        assert_eq!(day_files(&dir), ["pasted-0905.jpg", "pasted-0905.png"]);
    }

    #[test]
    fn nothing_is_written_for_a_bad_date() {
        let (dir, journal) = journal();
        let at = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        for bad in ["../2026-10-18", "2026-10-18/..", "notes", ""] {
            assert_eq!(journal.add_pasted_image(bad, PNG, at).unwrap_err().kind, "invalid");
        }
        assert!(!dir.path().join(FOLDER).exists());
    }

    #[test]
    fn images_are_shown_only_from_inside_the_journal() {
        let (dir, journal) = journal();
        let at = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let added = journal.add_pasted_image(DAY, PNG, at).unwrap();
        assert_eq!(journal.image(&added.path).unwrap(), (PNG.to_vec(), "image/png"));
        assert!(journal.image_exists(&added.path));
        assert!(!journal.image_exists("attachments/2026-10-18/missing.png"));

        // Hand-placed images anywhere in the journal work too.
        fs::create_dir(dir.path().join("pics")).unwrap();
        fs::write(dir.path().join("pics/my cat.jpg"), JPEG).unwrap();
        assert_eq!(journal.image("pics/my cat.jpg").unwrap().1, "image/jpeg");

        let outside = TempDir::new().unwrap();
        let secret = source(&outside, "secret.png", PNG);
        let escape = format!("../{}/secret.png", outside.path().file_name().unwrap().to_str().unwrap());
        for bad in ["", secret.to_str().unwrap(), escape.as_str()] {
            assert_eq!(journal.image(bad).unwrap_err().kind, "invalid", "{bad:?}");
        }
        assert_eq!(journal.image("attachments/2026-10-18/missing.png").unwrap_err().kind, "not_found");
        fs::write(dir.path().join("2026-10-18.md"), "text").unwrap();
        assert_eq!(journal.image("2026-10-18.md").unwrap_err().kind, "not_image");
        fs::create_dir(dir.path().join("folder.png")).unwrap();
        assert_eq!(journal.image("folder.png").unwrap_err().kind, "invalid");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, dir.path().join("link.png")).unwrap();
            assert_eq!(journal.image("link.png").unwrap_err().kind, "invalid");
        }
    }

    #[test]
    fn clipboard_pixels_become_a_png() {
        let pixels = [255, 0, 0, 255, 0, 0, 255, 128]; // 2x1: red, half-transparent blue
        let png = encode_png(2, 1, &pixels).unwrap();
        assert_eq!(Format::sniff(&png), Some(Format::Png));
        assert!(encode_png(2, 2, &pixels).is_err()); // too few pixels for the size
    }

    #[test]
    fn percent_escapes_are_decoded() {
        assert_eq!(percent_decode("my%20photo.png").unwrap(), "my photo.png");
        assert_eq!(percent_decode("attachments%2F%ED%99%94.png").unwrap(), "attachments/화.png");
        assert_eq!(percent_decode("plain").unwrap(), "plain");
        assert_eq!(percent_decode("bad%2"), None);
        assert_eq!(percent_decode("bad%zz"), None);
        assert_eq!(percent_decode("%ff"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_attachments_folder_is_not_written_through() {
        let (dir, journal) = journal();
        let elsewhere = TempDir::new().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join(FOLDER)).unwrap();
        let at = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        assert_eq!(journal.add_pasted_image(DAY, PNG, at).unwrap_err().kind, "invalid");
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);

        // A symlink where an image would go is skipped, not followed.
        fs::remove_file(dir.path().join(FOLDER)).unwrap();
        fs::create_dir_all(dir.path().join(FOLDER).join(DAY)).unwrap();
        let target = elsewhere.path().join("target.png");
        fs::write(&target, PNG).unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join(FOLDER).join(DAY).join("pasted-0900.png"))
            .unwrap();
        let added = journal.add_pasted_image(DAY, PNG, at).unwrap();
        assert_eq!(added.path, "attachments/2026-10-18/pasted-0900-2.png");
    }

    #[test]
    fn an_export_folds_images() {
        let day = "<!-- entry 09:12 -->\nThe board:\n![board](attachments/2026-10-18/board.png) <!-- shown -->\nAfter it.\n";
        assert_eq!(
            fold_images(day),
            "<!-- entry 09:12 -->\nThe board:\n<details>\n<summary>board</summary>\n\n![board](attachments/2026-10-18/board.png)\n\n</details>\n\nAfter it.\n"
        );
        // Text and images on a line: the text stays, the images as links.
        assert_eq!(
            fold_images("See ![](attachments/2026-10-18/a%20b.png) and ![<x>](c.png) here\r\n"),
            "See [](attachments/2026-10-18/a%20b.png) and [<x>](c.png) here\r\n<details>\r\n<summary>a b.png, &lt;x&gt;</summary>\r\n\r\n![](attachments/2026-10-18/a%20b.png) ![<x>](c.png)\r\n\r\n</details>\r\n"
        );
        // A last line without a line break, then a blank line: none added.
        assert_eq!(fold_images("![a](a.png)"), "<details>\n<summary>a</summary>\n\n![a](a.png)\n\n</details>\n");
        assert_eq!(fold_images("![a](a.png)\n\nnext\n"), "<details>\n<summary>a</summary>\n\n![a](a.png)\n\n</details>\n\nnext\n");
        // Code and lines without images stay as they are.
        let same = "```\n![a](a.png)\n```\nno image, [a link](a.png), ![not closed\n";
        assert_eq!(fold_images(same), same);
    }

    #[test]
    fn image_links_in_a_text_and_where_their_reading_is_kept() {
        let text = "a shot ![s](attachments/2026-11-08/shot%201.png) and ![x](https://x.org/a.png) ![s again](attachments/2026-11-08/shot 1.png) ![bad](attachments/../secrets.json) ![p](attachments/2026-11-07/IMG_2.jpg)";
        assert_eq!(image_links(text), ["attachments/2026-11-08/shot 1.png", "attachments/2026-11-07/IMG_2.jpg"]);
        assert_eq!(about_path("attachments/2026-11-08/shot 1.png"), "attachments/2026-11-08/shot 1.png.json");
        let about: About = serde_json::from_str(r#"{"version":1,"sha256":"ab","read_at":"2026-11-08 22:40","model":"m"}"#).unwrap();
        assert!(about.summary.is_empty() && about.labels.is_empty());
    }
}
