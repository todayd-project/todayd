//! One link index (epic `docs/epics/links.md`): the links between my days
//! and notes, as their text writes them, and nothing else.
//!
//! A link is a markdown link (`[words](target)`) written in the file that
//! makes it, a day or a note, outside code: to a log (`2026-12-03.md#01:01`),
//! a day, a note (`notes/B.md`, a heading's anchor kept) or a web page.
//! `parse` is the one reader of what a link is; the app, the pod and the MCP
//! server all go through it.
//!
//! The index (`Links`) keeps each file's forward links. Backlinks are never
//! stored apart: `back` reads the same table from the target's side, so the
//! two can't disagree. It is kept in memory beside the journal, on each
//! device and on the pod from its own copy (as search's index is: never
//! synced, never written into a file), and caught up from the files' stamps
//! before each question (`catch_up`): a file whose stamp changed is read
//! again and its links replaced, a file gone is dropped. Stat-ing My
//! Journal's 300 files took half a millisecond (2026-12-03).
//!
//! What isn't a link: a log waiting in a note's New, which is a proposal
//! (mine by →N or the agent's) until a merge or an edit writes its link into
//! the document; an image (`![…](…)`); a link in a fenced code block or a
//! code span, which is an example.

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

/// What a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An entry or a section of a day: `2026-12-03.md#01:01`.
    Log,
    /// A whole day: `2026-12-03.md`.
    Day,
    /// A note (or an index), maybe at a heading: `notes/B.md#Plan`.
    Note,
    /// A page on the web (`https://…`, `http://…`).
    Web,
}

/// One link, as the file that makes it writes it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    pub kind: Kind,
    /// Where it points, from the journal's root, `%20` decoded, its anchor
    /// kept: `2026-12-03.md#01:01`, `2026-12-03.md`, `notes/Kotor trip.md`,
    /// `notes/B.md#Plan`; a web page's address as written.
    pub target: String,
    /// Its words, on one line.
    pub words: String,
}

impl Link {
    /// The file it points at, without its anchor (`notes/B.md`); a web
    /// page's whole address.
    pub fn file(&self) -> &str {
        match self.kind {
            Kind::Web => &self.target,
            _ => self.target.split('#').next().unwrap_or(&self.target),
        }
    }

    /// The note it points at, by its file's name (`B`), for a link to a note.
    pub fn note(&self) -> Option<&str> {
        (self.kind == Kind::Note).then(|| self.file().strip_prefix("notes/")?.strip_suffix(".md")).flatten()
    }

    /// The log's target as a note's row writes it from the root
    /// (`2026-12-03.md#01:01`), for a link to a log.
    pub fn log(&self) -> Option<&str> {
        (self.kind == Kind::Log).then_some(self.target.as_str())
    }
}

/// The links file `path` (from the journal's root: `notes/A.md`,
/// `2026-12-03.md`) makes, given its `text`, in order, each target once (its
/// first words kept). A note's front matter and New aren't its text: New
/// holds proposals, not links. An index's rows are links like any other.
pub fn parse(path: &str, text: &str) -> Vec<Link> {
    let text = match path.strip_prefix("notes/") {
        Some(_) => crate::notes::linked_text(text),
        None => text.to_owned(),
    };
    let dir = match path.rfind('/') {
        Some(at) => &path[..at],
        None => "",
    };
    in_text(dir, &text)
}

/// The links `text`, written in folder `dir` (`notes`, or `` for the root),
/// makes, as `parse` reads a file's: for a piece of a document (a merge's
/// answer, a drafted change) that is no file yet.
pub fn in_text(dir: &str, text: &str) -> Vec<Link> {
    let mut found: Vec<Link> = Vec::new();
    let text = crate::notes::unfenced(text);
    for line in text.lines() {
        let line = without_code_spans(line);
        for (words, target) in links_on(&line) {
            let Some((kind, target)) = resolve(dir, target) else { continue };
            if !found.iter().any(|l| l.target == target) {
                found.push(Link { kind, target, words: crate::notes::one_line(words) });
            }
        }
    }
    found
}

/// `line` with each code span (`` `…` ``, any run of backticks closed by
/// the same) blanked out.
fn without_code_spans(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('`') {
        return std::borrow::Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        out.push_str(&rest[..open]);
        let run = rest[open..].chars().take_while(|c| *c == '`').count();
        let after = &rest[open + run..];
        let fence = "`".repeat(run);
        // Closed by a run of exactly as many backticks.
        let mut close = None;
        let mut from = 0;
        while let Some(at) = after[from..].find(&fence) {
            let at = from + at;
            let more = after[at + run..].starts_with('`');
            let less = at > 0 && after[..at].ends_with('`');
            if !more && !less {
                close = Some(at);
                break;
            }
            from = at + after[at..].chars().take_while(|c| *c == '`').count();
        }
        match close {
            Some(at) => {
                out.extend(std::iter::repeat_n(' ', run + at + run));
                rest = &after[at + run..];
            }
            None => {
                out.push_str(&rest[open..open + run]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// The links on `line`, as (words, target as written), not images.
fn links_on(line: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let bytes = line.as_bytes();
    let mut from = 0;
    while let Some(at) = line[from..].find("](") {
        let close = from + at;
        from = close + 2;
        // Its words: back to the `[` that opens them, brackets balanced.
        let mut depth = 0usize;
        let mut open = None;
        for i in (0..close).rev() {
            match bytes[i] {
                b']' => depth += 1,
                b'[' if depth == 0 => {
                    open = Some(i);
                    break;
                }
                b'[' => depth -= 1,
                _ => {}
            }
        }
        let Some(open) = open else { continue };
        if open > 0 && bytes[open - 1] == b'!' {
            continue;
        }
        // Its target: to the `)` that closes it, parentheses balanced (a
        // page's address may hold some), or inside `<…>`.
        let rest = &line[close + 2..];
        let end = if rest.starts_with('<') {
            rest.find('>').and_then(|gt| rest[gt..].find(')').map(|p| gt + p))
        } else {
            let mut depth = 0usize;
            let mut end = None;
            for (i, c) in rest.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        end = Some(i);
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
            }
            end
        };
        let Some(end) = end else { continue };
        found.push((&line[open + 1..close], &rest[..end]));
        from = close + 2 + end + 1;
    }
    found
}

/// What `target`, written in a file in folder `dir` (`notes`, or `` for the
/// root), points at, and its target from the root; `None` for anything but
/// a log, a day, a note or a web page (an attachment, a reminder list, a
/// folder outside the journal).
fn resolve(dir: &str, target: &str) -> Option<(Kind, String)> {
    let target = target.trim();
    let target = target.strip_prefix('<').and_then(|t| t.strip_suffix('>')).unwrap_or(target);
    // A title after the address (`(https://… "Title")`).
    let target = target.split_once(" \"").map_or(target, |(t, _)| t).trim();
    if target.is_empty() {
        return None;
    }
    if target.starts_with("https://") || target.starts_with("http://") {
        return Some((Kind::Web, target.to_owned()));
    }
    if target.contains("://") || target.starts_with("mailto:") || target.starts_with('#') {
        return None;
    }
    let (path, anchor) = match target.split_once('#') {
        Some((path, anchor)) => (path, Some(anchor)),
        None => (target, None),
    };
    let path = decoded(path)?;
    // From the file's folder; a day linked from a note without `../`, as
    // merges wrote them until 2026-11-19, from the root.
    let from = normalized(dir, &path).and_then(|p| classify(&p, anchor));
    from.or_else(|| normalized("", &path).and_then(|p| classify(&p, anchor)).filter(|(kind, _)| matches!(kind, Kind::Log | Kind::Day)))
}

/// What a link's `target`, written in a file in folder `dir`, points at:
/// `resolve`'s kind alone, for a reader of one link that needs no index.
pub fn kind_of(dir: &str, target: &str) -> Option<Kind> {
    resolve(dir, target).map(|(kind, _)| kind)
}

/// `path` written in folder `dir`, from the root, with `.` and `..` gone;
/// `None` when it leaves the journal or is absolute.
fn normalized(dir: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The kind of file `path` (from the root) is, and the target with
/// `anchor`; `None` for any other file.
fn classify(path: &str, anchor: Option<&str>) -> Option<(Kind, String)> {
    if let Some(date) = path.strip_suffix(".md").filter(|d| crate::daylog::is_date(d)) {
        let day = crate::daylinks::parse(&format!("{date}.md{}", anchor.map(|a| format!("#{a}")).unwrap_or_default()))?;
        return Some(match day.anchor {
            Some(anchor) => (Kind::Log, format!("{date}.md#{anchor}")),
            None => (Kind::Day, format!("{date}.md")),
        });
    }
    let name = path.strip_prefix("notes/")?.strip_suffix(".md")?;
    if !crate::notes::is_name(name) || crate::daylog::is_date(name) {
        return None;
    }
    let anchor = anchor.filter(|a| !a.is_empty()).map(|a| format!("#{a}")).unwrap_or_default();
    Some((Kind::Note, format!("notes/{name}.md{anchor}")))
}

/// `text` with its `%XX` read as the bytes they stand for; `None` when
/// that isn't text.
fn decoded(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_owned());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// A file of `notes/`, a note or an index, as `with_notes_found` knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Its file's name, without `.md`.
    pub name: String,
    /// Its title: the name, where the file gives none.
    pub title: String,
}

/// A text with its links to notes put right (`with_notes_found`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    pub text: String,
    /// Each link put right: its target as written, and as it is now.
    pub fixed: Vec<(String, String)>,
    /// The targets, as written, that name a note no file or title is: left
    /// as they were.
    pub unknown: Vec<String>,
}

/// A note's file name as a link's path writes it: its spaces, brackets and
/// `%` escaped, so the link's own `)` and `%20` can't be misread.
pub fn escaped(name: &str) -> String {
    let mut href = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            ' ' => href.push_str("%20"),
            '(' => href.push_str("%28"),
            ')' => href.push_str("%29"),
            '%' => href.push_str("%25"),
            c => href.push(c),
        }
    }
    href
}

/// A link's target as written, taken apart: the path, and what follows it
/// (`#anchor`, a title in quotes), kept as written.
struct Written<'a> {
    angled: bool,
    path: &'a str,
    anchor: &'a str,
    after: &'a str,
}

fn written(target: &str) -> Option<Written<'_>> {
    let target = target.trim();
    let (angled, address, after) = match target.strip_prefix('<') {
        Some(rest) => {
            let (address, after) = rest.split_once('>')?;
            (true, address, after)
        }
        None => match target.find(" \"") {
            Some(at) => (false, target[..at].trim_end(), &target[at..]),
            None => (false, target, ""),
        },
    };
    let (path, anchor) = match address.find('#') {
        Some(at) => (&address[..at], &address[at..]),
        None => (address, ""),
    };
    (path.ends_with(".md") && !path.contains("://")).then_some(Written { angled, path, anchor, after })
}

/// The note a path names, written in folder `dir`: its file's name as the
/// path has it, and whether the path is one of the other folder's (a note
/// linked from a day as `B.md`, or from a note as `notes/B.md`, which point
/// nowhere). `None` for a path that names no note either way.
fn note_asked(dir: &str, path: &str) -> Option<(String, bool)> {
    let path = decoded(path)?;
    let name = |dir: &str| {
        let from_root = normalized(dir, &path)?;
        let name = from_root.strip_prefix("notes/")?.strip_suffix(".md")?;
        (crate::notes::is_name(name) && !crate::daylog::is_date(name)).then(|| name.to_owned())
    };
    let other = if dir.is_empty() { crate::notes::FOLDER } else { "" };
    name(dir).map(|n| (n, false)).or_else(|| name(other).map(|n| (n, true)))
}

/// Whether `text`, written in folder `dir`, has a link that may be to a
/// note: only then are the notes' files worth reading for
/// `with_notes_found`.
pub fn names_a_note(dir: &str, text: &str) -> bool {
    if !text.contains(".md") || !text.contains("](") {
        return false;
    }
    let masked = crate::notes::unfenced(text);
    masked.lines().any(|line| links_on(&without_code_spans(line)).iter().any(|(_, target)| written(target).is_some_and(|w| note_asked(dir, w.path).is_some())))
}

/// `text`, written in folder `dir` (`notes`, or `` for a day), with each
/// link to a note that names no file put right, where it can be (found
/// 2026-12-22: an answer linked a note as `notes/<its title>.md` where
/// its file has another name, a link that opens nothing, and not for
/// the first time: agents had written such links before). A
/// rename changes a note's title only, so a model that knows both writes
/// the path from the title. For what an agent writes, as it lands: never
/// for my own words.
///
/// A link is put right when its path names no file of `files` and one
/// file alone is meant: by its title, then by its name or its title in
/// another case. So is a path written for the other folder (`B.md` in a
/// day, `notes/B.md` in a note). Its anchor and its words stay. A path
/// that names nothing known is left and listed (`unknown`); so is every
/// link in a code block or span, and any whose target as written is
/// already a link's in `before`, the text this one replaces: what was
/// there isn't the agent's to change in passing.
pub fn with_notes_found(dir: &str, text: &str, files: &[Named], before: Option<&str>) -> Found {
    let mut found = Found { text: String::with_capacity(text.len()), ..Found::default() };
    let masked = crate::notes::unfenced(text);
    if masked.len() != text.len() || (!dir.is_empty() && dir != crate::notes::FOLDER) {
        found.text = text.to_owned();
        return found;
    }
    for (line, masked) in text.split_inclusive('\n').zip(masked.split_inclusive('\n')) {
        let masked = without_code_spans(masked);
        let mut done = 0;
        for (_, target) in links_on(&masked) {
            let start = target.as_ptr() as usize - masked.as_ptr() as usize;
            // As the text has it: not a target with a code span in it.
            let Some(as_written) = line.get(start..start + target.len()).filter(|w| *w == target) else { continue };
            let Some(w) = written(as_written) else { continue };
            let Some((asked, misplaced)) = note_asked(dir, w.path) else { continue };
            let exact = files.iter().any(|f| f.name == asked);
            if (exact && !misplaced) || before.is_some_and(|b| b.contains(&format!("]({as_written})"))) {
                continue;
            }
            let tests: [fn(&Named, &str) -> bool; 4] = [|f, a| f.name == a, |f, a| f.title == a, |f, a| f.name.to_lowercase() == a.to_lowercase(), |f, a| f.title.to_lowercase() == a.to_lowercase()];
            // The first way any file answers to it, and only if one does.
            let meant = tests.iter().map(|is| files.iter().filter(|f| is(f, &asked)).collect::<Vec<_>>()).find(|m| !m.is_empty()).filter(|m| m.len() == 1).map(|m| m[0]);
            let Some(meant) = meant else {
                // A path of the other folder that names nothing is some
                // other file's, not a note missed.
                if !misplaced && !found.unknown.iter().any(|u| u == as_written) {
                    found.unknown.push(as_written.to_owned());
                }
                continue;
            };
            let path = format!("{}{}.md", if dir.is_empty() { "notes/" } else { "" }, escaped(&meant.name));
            let right = if w.angled { format!("<{path}{}>{}", w.anchor, w.after) } else { format!("{path}{}{}", w.anchor, w.after) };
            found.text.push_str(&line[done..start]);
            found.text.push_str(&right);
            done = start + target.len();
            if !found.fixed.iter().any(|(was, _)| was == as_written) {
                found.fixed.push((as_written.to_owned(), right));
            }
        }
        found.text.push_str(&line[done..]);
    }
    found
}

/// What a file is, for the side of a link that makes it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct From {
    /// From the root: `notes/A.md`, `2026-12-03.md`.
    pub path: String,
    /// A note's title (its file's name without one), a day's date.
    pub title: String,
    /// An index: a note of links (`areas/indexes.md`).
    pub index: bool,
    pub archived: bool,
    /// A note's section colour (`template::COLORS`), for its N mark.
    pub color: Option<String>,
}

impl From {
    /// The note it is, by its file's name; `None` for a day.
    pub fn note(&self) -> Option<&str> {
        self.path.strip_prefix("notes/")?.strip_suffix(".md")
    }
}

/// A file as last read: what it is, its stamp and its links.
#[derive(Debug, Clone)]
struct Read {
    from: From,
    stamp: Stamp,
    links: Vec<Link>,
}

/// What says a file changed: its time, size and inode (every write here
/// is a new file renamed into place).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<std::time::SystemTime>,
    len: u64,
    ino: u64,
}

fn stamp(meta: &fs::Metadata) -> Stamp {
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(meta);
    #[cfg(not(unix))]
    let ino = 0;
    Stamp { modified: meta.modified().ok(), len: meta.len(), ino }
}

/// The index of one journal's links.
#[derive(Debug, Default)]
pub struct Links {
    files: BTreeMap<String, Read>,
}

/// A link seen from its target: the file that makes it, and the link.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Back {
    pub from: From,
    pub link: Link,
}

impl Links {
    /// Every file of the journal at `root` read.
    pub fn build(root: &Path) -> Self {
        let mut links = Self::default();
        links.catch_up(root);
        links
    }

    /// Brought up to the files at `root`: a file whose stamp changed is
    /// read again, a new one read, a deleted one dropped. Whether anything
    /// changed.
    pub fn catch_up(&mut self, root: &Path) -> bool {
        let mut seen: Vec<(String, Stamp)> = Vec::new();
        for (dir, prefix) in [(root.to_path_buf(), ""), (root.join(crate::notes::FOLDER), "notes/")] {
            let Ok(items) = fs::read_dir(&dir) else { continue };
            for item in items.flatten() {
                let Ok(name) = item.file_name().into_string() else { continue };
                let Some(stem) = name.strip_suffix(".md") else { continue };
                let wanted = if prefix.is_empty() { crate::daylog::is_date(stem) } else { crate::notes::is_name(stem) };
                // Not a symlink, as the journal reads none.
                let Ok(meta) = item.metadata() else { continue };
                if wanted && meta.is_file() && !item.file_type().is_ok_and(|t| t.is_symlink()) {
                    seen.push((format!("{prefix}{name}"), stamp(&meta)));
                }
            }
        }
        let mut changed = false;
        let before = self.files.len();
        // By a set: looked up one by one in the list, ten thousand files took longer than reading the folders did.
        let there: std::collections::HashSet<&str> = seen.iter().map(|(path, _)| path.as_str()).collect();
        self.files.retain(|path, _| there.contains(path.as_str()));
        drop(there);
        changed |= self.files.len() != before;
        for (path, stamp) in seen {
            if self.files.get(&path).is_some_and(|r| r.stamp == stamp) {
                continue;
            }
            let text = fs::read_to_string(root.join(&path)).unwrap_or_default();
            self.put(&path, &text, stamp);
            changed = true;
        }
        changed
    }

    /// File `path` (from the root) read as `text` now, whatever its stamp.
    fn put(&mut self, path: &str, text: &str, stamp: Stamp) {
        let from = match path.strip_prefix("notes/").and_then(|p| p.strip_suffix(".md")) {
            Some(name) => {
                let meta = crate::notes::meta(text);
                From { path: path.to_owned(), title: crate::notes::title_of(name, &meta).to_owned(), index: meta.index, archived: meta.status == crate::notes::Status::Archived, color: meta.color }
            }
            None => From { path: path.to_owned(), title: path.trim_end_matches(".md").to_owned(), index: false, archived: false, color: None },
        };
        self.files.insert(path.to_owned(), Read { from, stamp, links: parse(path, text) });
    }

    /// The links file `path` makes (`notes/A.md`, `2026-12-03.md`); none
    /// for a file it doesn't have.
    pub fn forward(&self, path: &str) -> &[Link] {
        self.files.get(path).map(|r| r.links.as_slice()).unwrap_or(&[])
    }

    /// What file `path` is, if the index has it.
    pub fn file(&self, path: &str) -> Option<&From> {
        self.files.get(path).map(|r| &r.from)
    }

    /// Every file the index has, by path, as the last `catch_up` found it
    /// on disk: its size, and when it was written, in ms since 1970. For
    /// the search index, which then needn't look at each file itself.
    pub fn stamps(&self) -> impl Iterator<Item = (&str, u64, u64)> {
        let ms = |at: Option<std::time::SystemTime>| at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
        self.files.iter().map(move |(path, read)| (path.as_str(), read.stamp.len, ms(read.stamp.modified)))
    }

    /// Every file the index has, by path.
    pub fn files(&self) -> impl Iterator<Item = &From> {
        self.files.values().map(|r| &r.from)
    }

    /// The links to `target`, from every file, by the file's path. A target
    /// with an anchor (`2026-12-03.md#01:01`) is that log or heading alone;
    /// without one, the file at any anchor: `notes/B.md` takes a link to
    /// `notes/B.md#Plan`, `2026-12-03.md` every log of the day. A file's
    /// link to itself isn't one.
    pub fn back(&self, target: &str) -> Vec<Back> {
        let whole = !target.contains('#') || target.contains("://");
        let mut found = Vec::new();
        for read in self.files.values() {
            for link in &read.links {
                let hit = if whole { link.file() == target } else { link.target == target };
                if hit && link.file() != read.from.path {
                    found.push(Back { from: read.from.clone(), link: link.clone() });
                }
            }
        }
        found
    }
}

/// A note's links both ways, as its page and the agent show them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct NoteLinks {
    /// Sources: what its text links (logs, days, notes, web pages), in its
    /// order; not a link to itself.
    pub sources: Vec<Link>,
    /// Linked from: the notes, then the days, that link it, each once; not
    /// an index (the pane says where a note is filed: question 4).
    pub linked_from: Vec<From>,
    /// What links it, in words (`linked_from_words`), for the page's
    /// delete box: "Linked from 3 notes"; none when nothing does.
    pub said: Option<String>,
}

impl Links {
    /// Note `name`'s links both ways (`NoteLinks`).
    pub fn of_note(&self, name: &str) -> NoteLinks {
        let path = crate::notes::path(name);
        let sources = self.forward(&path).iter().filter(|l| l.file() != path).cloned().collect();
        let mut linked_from: Vec<From> = Vec::new();
        for back in self.back(&path) {
            if !back.from.index && !linked_from.iter().any(|f| f.path == back.from.path) {
                linked_from.push(back.from);
            }
        }
        by_title_then_day(&mut linked_from);
        let mut links = NoteLinks { sources, linked_from, said: None };
        links.said = links.linked_from_words();
        links
    }
}

/// The notes by title, then the days, the latest first.
fn by_title_then_day(from: &mut [From]) {
    from.sort_by(|a, b| match (a.note().is_some(), b.note().is_some()) {
        (true, true) => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        (false, false) => b.path.cmp(&a.path),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
    });
}

impl Links {
    /// The notes, then the days, that link the web page whose address has
    /// `key` (`articles::key`: the page, however its address is written),
    /// each once; not an index. An article's Linked from (epic `reader.md`).
    pub fn linking_page(&self, key: &str) -> Vec<From> {
        let mut found: Vec<From> = Vec::new();
        for read in self.files.values() {
            if !read.from.index && read.links.iter().any(|l| l.kind == Kind::Web && crate::articles::key(&l.target).as_deref() == Some(key)) {
                found.push(read.from.clone());
            }
        }
        by_title_then_day(&mut found);
        found
    }
}

impl NoteLinks {
    /// How many logs it links.
    pub fn logs(&self) -> usize {
        self.sources.iter().filter(|l| l.kind == Kind::Log).count()
    }

    /// What links it, in words, for what a deletion would break: "Linked
    /// from 3 notes and 1 day"; `None` when nothing does.
    pub fn linked_from_words(&self) -> Option<String> {
        let notes = self.linked_from.iter().filter(|f| f.note().is_some()).count();
        let days = self.linked_from.len() - notes;
        let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        match (notes, days) {
            (0, 0) => None,
            (n, 0) => Some(format!("Linked from {}", count(n, "note", "notes"))),
            (0, d) => Some(format!("Linked from {}", count(d, "day", "days"))),
            (n, d) => Some(format!("Linked from {} and {}", count(n, "note", "notes"), count(d, "day", "days"))),
        }
    }

    /// Its Sources and Linked from for the agent (`read_note` on the pod
    /// and through the MCP server): each link marked as a log, a day, a
    /// note or a page, with its words and its target from the journal's
    /// root; each file linking it by its title. Empty when it has neither.
    pub fn tagged(&self) -> String {
        let mut out = String::new();
        if !self.sources.is_empty() {
            out.push_str("<sources>\n");
            for l in &self.sources {
                let kind = match l.kind {
                    Kind::Log => "log",
                    Kind::Day => "day",
                    Kind::Note => "note",
                    Kind::Web => "page",
                };
                let target = if l.kind == Kind::Web { l.target.clone() } else { l.target.replace(' ', "%20") };
                out.push_str(&format!("- {kind}: [{}]({target})\n", l.words.replace(['[', ']'], "")));
            }
            out.push_str("</sources>\n");
        }
        if !self.linked_from.is_empty() {
            out.push_str("<linked_from>\n");
            for f in &self.linked_from {
                let kind = if f.note().is_some() { "note" } else { "day" };
                out.push_str(&format!("- {kind}: [{}]({})\n", f.title.replace(['[', ']'], ""), f.path.replace(' ', "%20")));
            }
            out.push_str("</linked_from>\n");
        }
        out
    }
}

/// A journal's index, shared by every copy of its `Journal` and caught up
/// before each question.
#[derive(Debug, Clone, Default)]
pub struct Shared(Arc<Mutex<Option<Links>>>);

impl Shared {
    /// `ask` of the index of the journal at `root`, built at the first
    /// question and caught up with the files at each.
    pub fn with<T>(&self, root: &Path, ask: impl FnOnce(&Links) -> T) -> T {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match held.as_mut() {
            Some(links) => {
                links.catch_up(root);
            }
            None => *held = Some(Links::build(root)),
        }
        ask(held.as_ref().expect("built"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(path: &str, text: &str) -> Vec<(Kind, String)> {
        parse(path, text).into_iter().map(|l| (l.kind, l.target)).collect()
    }

    #[test]
    fn a_link_in_a_code_block_or_span_is_none() {
        let text = "---\nstatus: active\n---\nSee `[x](../2026-12-01.md#09:00)`.\n\n```\n[y](../2026-12-02.md#10:00)\n```\n\n~~~md\n[z](B.md)\n~~~\n";
        assert_eq!(kinds("notes/A.md", text), vec![]);
        assert_eq!(kinds("notes/A.md", "``[a](B.md)`` and [b](C.md)\n"), vec![(Kind::Note, "notes/C.md".into())]);
    }

    #[test]
    fn a_log_from_a_note_and_from_a_day() {
        assert_eq!(kinds("notes/A.md", "- point ([words](../2026-12-03.md#01:01))\n"), vec![(Kind::Log, "2026-12-03.md#01:01".into())]);
        assert_eq!(kinds("2026-12-04.md", "as [yesterday](2026-12-03.md#2026-12-03T23:10) said\n"), vec![(Kind::Log, "2026-12-03.md#2026-12-03T23:10".into())]);
        // From a note without `../`, as merges once wrote them.
        assert_eq!(kinds("notes/A.md", "[w](2026-12-03.md#01:01)\n"), vec![(Kind::Log, "2026-12-03.md#01:01".into())]);
        // A day's note and the day's own section.
        assert_eq!(kinds("2026-12-04.md", "[kotor](notes/Kotor.md) and [w](2026-12-04.md#weekly)\n"), vec![(Kind::Note, "notes/Kotor.md".into()), (Kind::Log, "2026-12-04.md#weekly".into())]);
    }

    #[test]
    fn a_day_without_a_time() {
        assert_eq!(kinds("notes/A.md", "[that day](../2026-12-03.md)\n"), vec![(Kind::Day, "2026-12-03.md".into())]);
        assert_eq!(kinds("notes/A.md", "[that day](../2026-12-03.md#)\n"), vec![(Kind::Day, "2026-12-03.md".into())]);
    }

    #[test]
    fn a_note_with_a_space_and_a_heading() {
        assert_eq!(kinds("notes/A.md", "[trip](Kotor%20trip.md) and [plan](B.md#The%20plan)\n"), vec![(Kind::Note, "notes/Kotor trip.md".into()), (Kind::Note, "notes/B.md#The%20plan".into())]);
        assert_eq!(kinds("2026-12-03.md", "[trip](<notes/Kotor trip.md>)\n"), vec![(Kind::Note, "notes/Kotor trip.md".into())]);
        assert_eq!(kinds("notes/A.md", "[up](../notes/B.md)\n"), vec![(Kind::Note, "notes/B.md".into())]);
        let link = &parse("notes/A.md", "[plan](B.md#The%20plan)\n")[0];
        assert_eq!((link.file(), link.note(), link.words.as_str()), ("notes/B.md", Some("B"), "plan"));
    }

    #[test]
    fn a_web_page_and_what_isnt_a_link() {
        let text = "[wiki](https://en.wikipedia.org/wiki/Foo_(bar)) [mail](mailto:a@b.c) ![shot](../attachments/2026-12-03/a.png) [list](../reminders/Home.md) [out](../../x.md) [t](https://a.b/c \"Title\")\n";
        assert_eq!(kinds("notes/A.md", text), vec![(Kind::Web, "https://en.wikipedia.org/wiki/Foo_(bar)".into()), (Kind::Web, "https://a.b/c".into())]);
        // An image inside a link's words still makes the link.
        assert_eq!(kinds("notes/A.md", "[![x](a.png)](https://a.b)\n"), vec![(Kind::Web, "https://a.b".into())]);
    }

    #[test]
    fn a_proposal_in_new_is_no_link_and_each_target_counts_once() {
        let text = "---\nstatus: active\n---\n## New\n\n- [waiting](../2026-12-02.md#08:00)\n\n> scope\n\nText [a](../2026-12-01.md#09:00), again [b](../2026-12-01.md#09:00).\n";
        let found = parse("notes/A.md", text);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].target.as_str(), found[0].words.as_str()), ("2026-12-01.md#09:00", "a"));
    }

    /// A small random number source, the same each run.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self, below: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % below as u64) as usize
        }
    }

    #[test]
    fn after_random_edits_each_files_links_are_a_fresh_parse_and_back_is_forward_turned_round() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("notes")).unwrap();
        let notes = ["A", "B", "Kotor trip", "Index"];
        let days = ["2026-12-01", "2026-12-02", "2026-12-03"];
        let mut dice = Dice(0x5eed);
        let shared = Shared::default();
        let link = |dice: &mut Dice, from_note: bool| -> String {
            let up = if from_note { "../" } else { "" };
            let into = if from_note { "" } else { "notes/" };
            match dice.next(5) {
                0 => format!("[log]({up}{}.md#0{}:00)", days[dice.next(3)], dice.next(3)),
                1 => format!("[day]({up}{}.md)", days[dice.next(3)]),
                2 => format!("[note]({into}{}.md)", notes[dice.next(4)].replace(' ', "%20")),
                3 => format!("[web](https://example.com/{})", dice.next(4)),
                _ => format!("`[code]({up}{}.md#09:00)`", days[dice.next(3)]),
            }
        };
        for round in 0..200 {
            let (path, from_note) = match dice.next(2) {
                0 => (format!("notes/{}.md", notes[dice.next(4)]), true),
                _ => (format!("{}.md", days[dice.next(3)]), false),
            };
            let file = root.join(&path);
            if dice.next(6) == 0 {
                let _ = fs::remove_file(&file);
            } else {
                let mut text = String::from("---\nstatus: active\n---\n");
                if from_note && dice.next(2) == 0 {
                    text.push_str(&format!("## New\n\n- [w]({})\n\n", "../2026-12-02.md#07:00"));
                }
                for _ in 0..dice.next(4) {
                    text.push_str(&format!("- a point {}\n", link(&mut dice, from_note)));
                }
                // Written as the journal writes: a new file renamed into place.
                let tmp = root.join(format!(".tmp-{round}"));
                fs::write(&tmp, &text).unwrap();
                fs::rename(&tmp, &file).unwrap();
            }
            shared.with(root, |index| {
                let mut all_forward = Vec::new();
                for from in index.files() {
                    let text = fs::read_to_string(root.join(&from.path)).unwrap();
                    assert_eq!(index.forward(&from.path), parse(&from.path, &text).as_slice(), "round {round}, {}", from.path);
                    for l in index.forward(&from.path) {
                        if l.file() != from.path {
                            all_forward.push((from.path.clone(), l.target.clone()));
                        }
                    }
                }
                // Every file there is in the index, and no other.
                let on_disk = fs::read_dir(root).unwrap().chain(fs::read_dir(root.join("notes")).unwrap()).filter_map(|e| e.ok()).filter(|e| e.file_type().unwrap().is_file() && e.path().extension().is_some_and(|x| x == "md")).count();
                assert_eq!(index.files().count(), on_disk, "round {round}");
                let mut all_back = Vec::new();
                let targets: std::collections::BTreeSet<String> = all_forward.iter().map(|(_, t)| t.clone()).collect();
                for target in &targets {
                    for back in index.back(target) {
                        if back.link.target == *target {
                            all_back.push((back.from.path, back.link.target));
                        }
                    }
                }
                all_forward.sort();
                all_back.sort();
                assert_eq!(all_forward, all_back, "round {round}");
            });
        }
    }

    #[test]
    fn back_takes_a_notes_headings_and_a_days_logs_and_not_a_link_to_itself() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("notes")).unwrap();
        fs::write(root.join("notes/A.md"), "---\ntitle: Alpha\n---\n[b](B.md#Plan) [log](../2026-12-03.md#01:01) [me](A.md#x)\n").unwrap();
        fs::write(root.join("notes/B.md"), "[a](A.md)\n").unwrap();
        fs::write(root.join("2026-12-04.md"), "[b](notes/B.md) [log](2026-12-03.md#02:00)\n").unwrap();
        let index = Links::build(root);
        let from = |b: Vec<Back>| b.into_iter().map(|b| b.from.path).collect::<Vec<_>>();
        assert_eq!(from(index.back("notes/B.md")), vec!["2026-12-04.md", "notes/A.md"]);
        assert_eq!(from(index.back("notes/B.md#Plan")), vec!["notes/A.md"]);
        assert_eq!(from(index.back("2026-12-03.md")), vec!["2026-12-04.md", "notes/A.md"]);
        assert_eq!(from(index.back("2026-12-03.md#01:01")), vec!["notes/A.md"]);
        assert_eq!(from(index.back("notes/A.md")), vec!["notes/B.md"]);
        assert_eq!(index.file("notes/A.md").unwrap().title, "Alpha");
    }

    #[test]
    fn a_notes_sources_and_linked_from_leave_out_itself_and_indexes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("notes")).unwrap();
        fs::write(root.join("notes/A.md"), "---\ntitle: Alpha\n---\n## New\n\n- [waiting](../2026-12-02.md#08:00)\n\nSee [log](../2026-12-03.md#01:01), [B](B.md), [site](https://a.b) and [me](A.md#x).\n").unwrap();
        fs::write(root.join("notes/B.md"), "---\ntitle: beta\n---\n[a](A.md#Plan)\n").unwrap();
        fs::write(root.join("notes/C.md"), "---\ntitle: Charlie\n---\n[a](A.md) [a again](A.md#y)\n").unwrap();
        fs::write(root.join("notes/Top.md"), "---\nkind: index\n---\n- [Alpha](A.md)\n").unwrap();
        fs::write(root.join("2026-12-04.md"), "[a](notes/A.md)\n").unwrap();
        fs::write(root.join("2026-12-05.md"), "[a](notes/A.md)\n").unwrap();
        let index = Links::build(root);
        let a = index.of_note("A");
        assert_eq!(a.sources.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), vec!["2026-12-03.md#01:01", "notes/B.md", "https://a.b"]);
        assert_eq!(a.linked_from.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["notes/B.md", "notes/C.md", "2026-12-05.md", "2026-12-04.md"]);
        assert_eq!(a.logs(), 1);
        assert_eq!(a.linked_from_words().as_deref(), Some("Linked from 2 notes and 2 days"));
        assert_eq!(
            a.tagged(),
            "<sources>\n- log: [log](2026-12-03.md#01:01)\n- note: [B](notes/B.md)\n- page: [site](https://a.b)\n</sources>\n<linked_from>\n- note: [beta](notes/B.md)\n- note: [Charlie](notes/C.md)\n- day: [2026-12-05](2026-12-05.md)\n- day: [2026-12-04](2026-12-04.md)\n</linked_from>\n"
        );
        let top = index.of_note("Top");
        assert_eq!((top.linked_from_words(), top.tagged().is_empty()), (None, false));
        assert_eq!(index.of_note("B").linked_from_words().as_deref(), Some("Linked from 1 note"));
    }

    fn named(files: &[(&str, &str)]) -> Vec<Named> {
        files.iter().map(|(name, title)| Named { name: (*name).into(), title: (*title).into() }).collect()
    }

    #[test]
    fn a_link_by_a_notes_title_is_made_its_files() {
        let files = named(&[("LLM ranks (old)", "Model ranks"), ("Kotor trip", "Kotor trip"), ("Travel", "Travel")]);
        // In a day: the title for the file, its anchor and the rest kept.
        let found = with_notes_found("", "See [the ranks](notes/Model%20ranks.md#Prices) and [Kotor](notes/Kotor%20trip.md), [a log](2026-12-01.md#09:00), [a page](https://example.com/a.md).\n", &files, None);
        assert_eq!(found.text, "See [the ranks](notes/LLM%20ranks%20%28old%29.md#Prices) and [Kotor](notes/Kotor%20trip.md), [a log](2026-12-01.md#09:00), [a page](https://example.com/a.md).\n");
        assert_eq!(found.fixed, vec![("notes/Model%20ranks.md#Prices".to_owned(), "notes/LLM%20ranks%20%28old%29.md#Prices".to_owned())]);
        assert!(found.unknown.is_empty());
        // Another case, the path in angle brackets, a title after it.
        assert_eq!(with_notes_found("", "[a](<notes/model ranks.md>) [b](notes/kotor%20trip.md \"Kotor\")", &files, None).text, "[a](<notes/LLM%20ranks%20%28old%29.md>) [b](notes/Kotor%20trip.md \"Kotor\")");
        // In a note, from `notes/`.
        assert_eq!(with_notes_found("notes", "- [ranks](Model%20ranks.md)\n- [a log](../2026-12-01.md#09:00)\n", &files, None).text, "- [ranks](LLM%20ranks%20%28old%29.md)\n- [a log](../2026-12-01.md#09:00)\n");
    }

    #[test]
    fn a_note_linked_as_from_the_other_folder_is_linked_from_this_one() {
        let files = named(&[("LLM ranks", "Model ranks"), ("Kotor trip", "Kotor trip")]);
        assert_eq!(with_notes_found("notes", "[k](notes/Kotor%20trip.md#Plan) [r](notes/Model%20ranks.md)", &files, None).text, "[k](Kotor%20trip.md#Plan) [r](LLM%20ranks.md)");
        assert_eq!(with_notes_found("", "[k](Kotor%20trip.md) [r](Model%20ranks.md)", &files, None).text, "[k](notes/Kotor%20trip.md) [r](notes/LLM%20ranks.md)");
        // Another file of the journal's, no note: left, and not said.
        let found = with_notes_found("", "[x](README.md) [y](../notes/Kotor%20trip.md)", &files, None);
        assert_eq!((found.text.as_str(), found.fixed.len(), found.unknown.len()), ("[x](README.md) [y](notes/Kotor%20trip.md)", 1, 0));
    }

    #[test]
    fn a_link_to_no_note_or_to_one_of_two_is_left_and_listed() {
        let files = named(&[("A", "Plans"), ("B", "Plans"), ("C", "Budget")]);
        let text = "[p](notes/Plans.md) [q](notes/Nothing.md) [c](notes/budget.md)";
        let found = with_notes_found("", text, &files, None);
        assert_eq!(found.text, "[p](notes/Plans.md) [q](notes/Nothing.md) [c](notes/C.md)");
        assert_eq!(found.unknown, vec!["notes/Plans.md".to_owned(), "notes/Nothing.md".to_owned()]);
        // A file's own name wins over another's title.
        let files = named(&[("Plans", "Old plans"), ("B", "Plans")]);
        assert_eq!(with_notes_found("", "[p](notes/Plans.md)", &files, None).text, "[p](notes/Plans.md)");
    }

    #[test]
    fn code_and_what_the_text_had_before_are_left() {
        let files = named(&[("LLM ranks", "Model ranks")]);
        let text = "`[a](notes/Model%20ranks.md)`\n\n```\n[b](notes/Model%20ranks.md)\n```\n한글 [c](notes/Model%20ranks.md) `x` [d](notes/Model%20ranks.md)\n";
        assert_eq!(with_notes_found("", text, &files, None).text, "`[a](notes/Model%20ranks.md)`\n\n```\n[b](notes/Model%20ranks.md)\n```\n한글 [c](notes/LLM%20ranks.md) `x` [d](notes/LLM%20ranks.md)\n");
        let before = "Mine: [r](Model%20ranks.md)\n";
        let found = with_notes_found("notes", "Mine: [r](Model%20ranks.md)\nNew: [r](Model%20ranks.md#Prices)\n", &files, Some(before));
        assert_eq!(found.text, "Mine: [r](Model%20ranks.md)\nNew: [r](LLM%20ranks.md#Prices)\n");
        assert!(names_a_note("", "[c](notes/Model%20ranks.md)") && names_a_note("", "[c](Any.md)"));
        assert!(!names_a_note("", "[a log](2026-12-01.md#09:00) and [a page](https://example.com/a.md), `[c](notes/A.md)`"));
        assert!(!names_a_note("notes", "[a log](../2026-12-01.md#09:00) ![i](../attachments/2026-12-01/a.jpg)"));
    }
}
