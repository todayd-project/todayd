//! Notes (docs/epics/done/topics.md): a subject I care about now, kept as one
//! markdown document in the journal's `notes/` folder, `notes/<name>.md`.
//! It starts with front matter, which Obsidian shows as properties:
//!
//! ```markdown
//! ---
//! title: Kotor trip
//! status: active
//! color: teal
//! ---
//!
//! ## New
//!
//! - [Resort near Perast](../2026-11-08.md#12:40)
//!
//! > Our Kotor stay May 12-14 with my cousins: the resort, two dinners booked, a day plan for each day.
//!
//! ## Stay
//! ```
//!
//! The summary says what the note holds: the `>` paragraph at the top of
//! its document (`split_lead`; topics-by-content, TC-8), written by the
//! agent as its document changes and editable by me, in sight where I
//! read. The router and the agent's index read it with the document's
//! table of contents (`toc`). A file from before has it in the front
//! matter, `summary:`, or an older `description:`, read as its summary
//! until it moves into the document (`with_summary`; `LEGACY` fields then
//! leave the file). The status is `active` or `archived`; the colour is one of
//! the section colours (`template::COLORS`), its dot on the logs routed to
//! it. The rest is the document, which the editor shows without the front
//! matter: the app reads and writes the body (`body`, `with_body`), and the
//! front matter stays as it is on disk. Other lines of the front matter
//! are kept as written.
//!
//! Every file here is a note of one kind but an index (`kind: index`,
//! indexes.rs). A `kind: note` from before one-note (epics/one-note.md) is
//! read as no kind at all.
//!
//! Under `## New` wait the logs proposed for the note, by me (→N) or the
//! agent, and not yet merged, one day link a line (`- [its words](../2026-11-08.md#12:40)`);
//! the page shows them as rows, and the editor has the document without
//! them (`document`, `with_document`). A proposal is no link (epic links):
//! a log is in a note when its document links it (`cited`, read by the one
//! parser of links, `links.rs`). Nothing else about links is written in a
//! note: its Sources and Linked from are drawn by the app from the link
//! index. Until 2026-12-03 the code kept a `## Sources` list at the file's
//! end, written again at each merge; LINK-5 took it out of the files.

use crate::template::COLORS;

pub const FOLDER: &str = "notes";

/// The heading of the logs routed in and not yet merged.
const NEW: &str = "## New";

/// The longest summary, by `summary_len`: about 240 characters, about 120
/// in Korean (one or two short sentences). Every summary written passes
/// `check_summary`, whoever writes it: a merge, the summary routine, the
/// agent's `set_note`, me in the app (the developer, 2026-11-09: several
/// ways to change it, and the length held only by prompts).
pub const SUMMARY_MOST: usize = 240;

/// A summary's length as read: a Korean, Chinese or Japanese character
/// counts two, any other one.
pub fn summary_len(summary: &str) -> usize {
    summary.chars().map(|c| if matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3040}'..='\u{30FF}' | '\u{3130}'..='\u{318F}' | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7A3}') { 2 } else { 1 }).sum()
}

/// `summary` on one line, or why it can't be a note's summary: longer
/// than `SUMMARY_MOST`. Empty is a summary taken away.
pub fn check_summary(summary: &str) -> Result<String, String> {
    let summary = one_line(summary);
    let n = summary_len(&summary);
    if n > SUMMARY_MOST {
        return Err(format!("A summary is at most {SUMMARY_MOST} characters, a Korean, Chinese or Japanese one counting two; this one is {n}: one or two short sentences, the kind of things the note holds and the main ones"));
    }
    Ok(summary)
}

/// `summary`'s whole sentences that fit `SUMMARY_MOST`, or its words up to
/// it with "…" when its first sentence doesn't: a summary that passes
/// `check_summary` when a model won't write a short one.
pub fn fit_summary(summary: &str) -> String {
    let summary = one_line(summary);
    if summary_len(&summary) <= SUMMARY_MOST {
        return summary;
    }
    let mut out = String::new();
    for sentence in summary.split_inclusive(['.', '!', '?', '。']) {
        if summary_len(&out) + summary_len(sentence) > SUMMARY_MOST {
            break;
        }
        out.push_str(sentence);
    }
    if !out.trim().is_empty() {
        return out.trim().to_owned();
    }
    let mut out = String::new();
    for word in summary.split(' ') {
        if summary_len(&out) + summary_len(word) + 2 > SUMMARY_MOST {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    format!("{}…", out.trim_end_matches([',', ';', ':']))
}

/// Fields of notes from before topics-by-content: `description` (read as
/// the summary until one is written), `format` and `nightly` (unused). The
/// agent takes them out when it writes a note's first summary.
pub const LEGACY: [&str; 3] = ["description", "format", "nightly"];

/// Document `doc` (as `document` gives it) split into its summary, the `>`
/// paragraph at its top with the blank lines after it (TC-8), and the
/// rest; the first is empty when it has none. The paragraph ends at its
/// first line not starting with `>`: a `>` further down is a quote.
pub fn split_lead(doc: &str) -> (&str, &str) {
    let (mut at, mut quoted, mut ended) = (0, false, false);
    for line in doc.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        if line.trim_start().starts_with('>') && !ended {
            quoted = true;
        } else if blank {
            ended = quoted;
        } else {
            break;
        }
        at += line.len();
    }
    if quoted { (&doc[..at], &doc[at..]) } else { ("", doc) }
}

/// Document `doc`'s summary (`split_lead`) on one line, without its `>`s;
/// empty when it has none.
pub fn lead(doc: &str) -> String {
    let lines: Vec<&str> = split_lead(doc).0.lines().map(|l| l.trim().trim_start_matches('>').trim()).collect();
    one_line(&lines.join(" "))
}

/// Document `doc` with its summary made `summary` (one line), in place of
/// the one it has or above the rest; empty takes it away.
pub fn with_lead(doc: &str, summary: &str) -> String {
    let rest = split_lead(doc).1.trim_start_matches(['\n', '\r']);
    let summary = one_line(summary);
    match (summary.is_empty(), rest.trim().is_empty()) {
        (true, _) => rest.to_owned(),
        (false, true) => format!("> {summary}\n"),
        (false, false) => format!("> {summary}\n\n{rest}"),
    }
}

/// The front matter's `summary:`, from before the summary moved into the
/// document (TC-8); `None` when there is none.
pub fn front_summary(text: &str) -> Option<String> {
    split(text).0.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == "summary").map(|(_, v)| unquote(v.trim()).to_owned()))
}

/// The longest title, in characters.
pub const MAX_TITLE: usize = 60;

/// Whether `name` can be a note's (its file's) name: as a reminder
/// list's, no `/`, nothing hidden, not empty.
pub fn is_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.trim() == name
        && !name.starts_with(['.', '@'])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && name.chars().count() <= MAX_TITLE
}

/// The journal-relative path of note `name`.
pub fn path(name: &str) -> String {
    format!("{FOLDER}/{name}.md")
}

/// A note's threads (docs/epics/note-threads.md): `notes/<name>/threads.md`,
/// in the day log's format, every marker with its date; an entry is a
/// thread on the note, its replies the thread's posts. Its key, the path
/// without `.md`, stands for a day's date where the answers and the editor
/// take one. Until 2026-11-30 the note's chat, `chat.md`.
pub fn threads_key(name: &str) -> String {
    format!("{FOLDER}/{name}/threads")
}

pub fn threads_path(name: &str) -> String {
    format!("{}.md", threads_key(name))
}

/// The note whose threads a journal-relative `path` (or a key, without
/// `.md`) is, if it is one.
pub fn threads_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(FOLDER)?.strip_prefix('/')?;
    let name = rest.strip_suffix("/threads.md").or_else(|| rest.strip_suffix("/threads"))?;
    is_name(name).then_some(name)
}

/// Whether `path` is a file a note keeps in its folder: its threads. Its
/// chat and its memory from before the threads (until 2026-11-30) keep
/// their names here: a pod that had them holds their deletions in its
/// index, and a device that still has the files takes those by sync.
pub fn is_note_file(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(FOLDER).and_then(|r| r.strip_prefix('/')) else { return false };
    let Some((name, file)) = rest.split_once('/') else { return false };
    is_name(name) && matches!(file, "threads.md" | "chat.md" | "memory.md")
}

/// The note a journal-relative `path` is, if it is one: a visible `.md`
/// file right in `notes/`.
pub fn name_of(path: &str) -> Option<&str> {
    let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(".md")?;
    is_name(name).then_some(name)
}

/// Whether a note is still collecting logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Active,
    Archived,
}

/// What the front matter says.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Meta {
    /// Its title, shown in its file's name's place (`title:`; the
    /// agent-workflows epic, WF-2): a note is renamed by it, its file
    /// keeping the name it was made with. Empty when it has none.
    pub title: String,
    /// What it holds: the `>` paragraph at its document's top (TC-1,
    /// TC-8), or a file's old `summary:` or `description:` until it moves
    /// there; empty for a new note.
    pub summary: String,
    pub status: Status,
    /// A section colour's name; `None` if it has none or another.
    pub color: Option<String>,
    /// Its place in the Notes tab as it was kept until note indexes
    /// (`order: 3`): read only to write the top index from it, once
    /// (`Journal::convert_order`), and taken out then.
    pub order: Option<u32>,
    /// An index (`kind: index`, indexes.rs): its body is links to notes
    /// and other indexes; never routed to, merged, summed up or chatted
    /// with. Any other `kind` is a note as the rest are.
    pub index: bool,
    /// The day it was made (`created: 2026-11-03`), and the day its
    /// document last changed (`updated:`), as `stamped` writes them;
    /// `None` when the line is missing or isn't a date.
    pub created: Option<String>,
    pub updated: Option<String>,
    /// The file it is a copy of (`source: docs/progress.md`): a note
    /// written again whole whenever that file changes
    /// (by a script of the person's own), so one for reading. No log is
    /// proposed to it (a log merged into it is lost at the next copy), and
    /// a copy made isn't my edit: it isn't in the pane's Recent.
    pub source: Option<String>,
}

/// `text` split into its front matter (with its `---` lines and the line
/// break after, empty if there is none) and the rest.
pub fn split(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return ("", text);
    };
    let mut at = text.len() - rest.len();
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return (&text[..at], &text[at..]);
        }
    }
    ("", text)
}

/// The document without its front matter, and the one blank line after it.
pub fn body(text: &str) -> &str {
    let (front, rest) = split(text);
    if front.is_empty() { rest } else { rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest) }
}

/// `text` with its body replaced by `body`, its front matter kept.
pub fn with_body(text: &str, body: &str) -> String {
    let (front, _) = split(text);
    if front.is_empty() { body.to_owned() } else { format!("{front}\n{body}") }
}

/// The title note `name` shows: its `title:`, or its name.
pub fn title_of<'a>(name: &'a str, meta: &'a Meta) -> &'a str {
    if meta.title.is_empty() { name } else { &meta.title }
}

/// The front matter's fields. A file without front matter is an active
/// note with no summary.
pub fn meta(text: &str) -> Meta {
    let mut meta = Meta { title: String::new(), summary: String::new(), status: Status::Active, color: None, order: None, index: false, created: None, updated: None, source: None };
    let mut description = String::new();
    for line in split(text).0.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = unquote(value.trim());
        match key.trim() {
            "title" => meta.title = value.to_owned(),
            "summary" => meta.summary = value.to_owned(),
            "description" => description = value.to_owned(),
            "status" if value == "archived" => meta.status = Status::Archived,
            "color" if COLORS.contains(&value) => meta.color = Some(value.to_owned()),
            "order" => meta.order = value.parse().ok(),
            CREATED if is_day(value) => meta.created = Some(value.to_owned()),
            UPDATED_ON if is_day(value) => meta.updated = Some(value.to_owned()),
            "kind" => meta.index = value == "index",
            "source" if !value.is_empty() => meta.source = Some(value.to_owned()),
            _ => {}
        }
    }
    // An index has none: a quote at its top is its own.
    let lead = if meta.index { String::new() } else { lead(&document(text)) };
    if !lead.is_empty() {
        meta.summary = lead;
    } else if meta.summary.is_empty() {
        meta.summary = description;
    }
    meta
}

/// Whether `text` still has a field from before topics-by-content (`LEGACY`).
pub fn has_legacy(text: &str) -> bool {
    split(text).0.lines().any(|l| l.split_once(':').is_some_and(|(k, _)| LEGACY.contains(&k.trim())))
}

/// `text` with summary `summary` written at its document's top (TC-8),
/// and the front matter's `summary:` and fields from before
/// topics-by-content taken out (`LEGACY`); refused, with why, when it
/// doesn't pass `check_summary`. The one way the agent writes a summary
/// (TC-1).
pub fn with_summary(text: &str, summary: &str) -> Result<String, String> {
    let summary = check_summary(summary)?;
    let text = ["summary"].iter().chain(&LEGACY).fold(text.to_owned(), |t, key| without_field(&t, key));
    let doc = with_lead(&document(&text), &summary);
    Ok(with_document(&text, &doc))
}

/// The lines of document `old` that `new` changed or removed without
/// citing one of the logs `merging`: what a merge may not touch (TOP-10,
/// the developer's review, 2026-11-08). A merge adds lines, and changes
/// only the points of the logs it merges (an update rewording its point);
/// every other line stays as it was, word for word. A heading may go when
/// all that was under it cited those logs (taken out, its heading empty).
/// Lines compared trimmed, blank ones ignored, each line of `new` matching
/// one of `old`.
///
/// A point a merged log revises is not touched either (the developer,
/// 2026-11-12: a new log that settles or supersedes an older point was
/// appended beside it, the document never brought up to date): a line of
/// `old` linking logs counts as revised in place when a new line of `new`
/// keeps every one of its links and cites a log being merged. A line of
/// mine with no link is never revised so: its change waits for me.
pub fn touched_lines(old: &str, new: &str, merging: &[String]) -> Vec<String> {
    let cites = |line: &str| linked_entries(line).iter().any(|l| merging.contains(l));
    let lines: Vec<&str> = old.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut kept: Vec<&str> = new.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // The lines of `old` not in `new` as they were, by index.
    let mut changed = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        match kept.iter().position(|k| k == line) {
            Some(at) => {
                kept.swap_remove(at);
            }
            None => changed.push(i),
        }
    }
    // What is left of `new`: its new lines, those that cite a merged log.
    let fresh: Vec<Vec<String>> = kept.iter().filter(|k| cites(k)).map(|k| linked_entries(k)).collect();
    let mut out = Vec::new();
    for i in changed {
        let line = lines[i];
        let under: Vec<&&str> = lines[i + 1..].iter().take_while(|l| !l.starts_with('#')).collect();
        let emptied = line.starts_with('#') && !under.is_empty() && under.iter().all(|l| cites(l));
        let links = linked_entries(line);
        let revised = !links.is_empty() && fresh.iter().any(|f| links.iter().all(|l| f.contains(l)));
        if !cites(line) && !emptied && !revised {
            out.push(line.to_owned());
        }
    }
    out
}

/// How alike a line a merge changed and its line in the document must be
/// to count as a slip in copying (`with_slips_put_back`), by `similar`'s
/// ratio over characters: a character or two in a long line, not a
/// rewording.
const SLIP: f32 = 0.9;

/// Document `new`, a merge's answer, with each line of `old` it wasn't
/// given and copied wrong put back as it was (the developer, 2026-11-13: a
/// plain merge asked for approval; the model had changed one character of a
/// link in a line the log didn't bear on, `muse-spark-1.3` to `-1-3`, and
/// the whole merge was held for it). For each of `touched_lines`, the line
/// of `new` most like it, among those `old` hasn't that cite no merged log,
/// is that line again when it is nearly the same (`SLIP`). A rewording, a
/// line taken out or a heading renamed is not a slip: it stays, and the
/// merge waits for me as before.
pub fn with_slips_put_back(old: &str, new: &str, merging: &[String]) -> String {
    let touched = touched_lines(old, new, merging);
    if touched.is_empty() {
        return new.to_owned();
    }
    let cites = |line: &str| linked_entries(line).iter().any(|l| merging.contains(l));
    // The lines of `new` that `old` hasn't, by index: each of `old`'s taken once.
    let mut had: Vec<&str> = old.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut lines: Vec<String> = new.lines().map(str::to_owned).collect();
    let mut fresh: Vec<usize> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match had.iter().position(|h| *h == line) {
            Some(at) => {
                had.swap_remove(at);
            }
            None if !cites(line) => fresh.push(i),
            None => {}
        }
    }
    for was in touched {
        let alike = |i: &usize| similar::TextDiff::from_chars(was.as_str(), lines[*i].trim()).ratio();
        let Some((at, i)) = fresh.iter().copied().enumerate().max_by(|a, b| alike(&a.1).total_cmp(&alike(&b.1))) else { break };
        if alike(&i) >= SLIP {
            // Its indent as the merge has it: a nested item stays nested.
            let indent = lines[i].len() - lines[i].trim_start().len();
            lines[i] = format!("{}{was}", &lines[i][..indent]);
            fresh.swap_remove(at);
        }
    }
    let mut out = lines.join("\n");
    if new.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// The paragraphs of `new` that `old` hasn't, as 1-based inclusive line
/// ranges: what changed in a note's document since I last read it
/// (TOP-10), marked on its page. Paragraphs are runs of lines between
/// blank ones, compared whole; one that is in both as often is unchanged.
pub fn changed_lines(old: &str, new: &str) -> Vec<(usize, usize)> {
    fn paragraphs(text: &str) -> Vec<(usize, usize, String)> {
        let mut out = Vec::new();
        let mut start: Option<usize> = None;
        let mut lines: Vec<&str> = Vec::new();
        for (i, line) in text.lines().chain(std::iter::once("")).enumerate() {
            if line.trim().is_empty() {
                if let Some(s) = start.take() {
                    out.push((s + 1, i, lines.join("\n").trim().to_owned()));
                    lines.clear();
                }
            } else {
                start.get_or_insert(i);
                lines.push(line);
            }
        }
        out
    }
    let mut seen: Vec<String> = paragraphs(old).into_iter().map(|(_, _, p)| p).collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (from, to, p) in paragraphs(new) {
        match seen.iter().position(|s| *s == p) {
            Some(at) => {
                seen.swap_remove(at);
            }
            None => out.push((from, to)),
        }
    }
    out
}

/// One item of a document, what `move_content` picks from and moves word
/// for word (the agent-workflows epic, WF-2): a top-level list item with
/// what is indented under it, or a paragraph, with the heading line it is
/// under (`## Crashes`; empty above the first). Picked by items, not by
/// sections: a document that is one list, or a section holding bugs and
/// ideas both, moves only what belongs (the developer's split, 2026-11-09:
/// a checklist with no heading moved whole, as one section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The heading lines it is under, outermost first (`## Ideas`, then
    /// `### Weather`): kept with it when it moves.
    pub path: Vec<String>,
    pub text: String,
    /// Its lines in the document, from 0, the last one excluded.
    lines: (usize, usize),
}

impl Piece {
    /// The heading it is right under, empty above the first.
    pub fn heading(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }
}

fn is_heading(line: &str) -> bool {
    line.starts_with('#') && line.trim_start_matches('#').starts_with(' ')
}

fn level(line: &str) -> usize {
    line.chars().take_while(|c| *c == '#').count()
}

/// A line that starts a top-level list item: `- `, `* `, `+ ` or `1. `.
fn starts_item(line: &str) -> bool {
    line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ") || line.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Document `doc` in its items, in order.
pub fn pieces(doc: &str) -> Vec<Piece> {
    let lines: Vec<&str> = doc.lines().collect();
    let mut out = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        if is_heading(line) {
            path.retain(|h| level(h) < level(line));
            path.push(line.trim_end().to_owned());
            i += 1;
            continue;
        }
        let start = i;
        let item = starts_item(line);
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            if is_heading(next) || (item && starts_item(next)) {
                break;
            }
            if next.trim().is_empty() {
                // A blank line ends it, unless what follows is indented under a list item.
                let more = lines[i + 1..].iter().find(|l| !l.trim().is_empty());
                if item && more.is_some_and(|l| l.starts_with([' ', '\t'])) {
                    i += 1;
                    continue;
                }
                break;
            }
            if !item && starts_item(next) {
                break;
            }
            i += 1;
        }
        let mut end = i;
        while end > start && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        out.push(Piece { path: path.clone(), text: lines[start..end].join("\n"), lines: (start, end) });
    }
    out
}

/// Document `doc` without the items whose text is in `gone`, the rest as
/// it was; a heading left with nothing under it goes, and runs of blank
/// lines become one.
pub fn without_pieces(doc: &str, gone: &[String]) -> String {
    let all = pieces(doc);
    let drop: Vec<&Piece> = all.iter().filter(|p| gone.contains(&p.text)).collect();
    without(doc, &drop)
}

/// Document `doc` without `n` of the items whose text is each `(text, n)`
/// of `gone`, the last ones (what a move put in comes after what was
/// there), tidied as `without_pieces` does. A line written the same in
/// several places (a label each section has) loses only the copies named.
pub fn without_last_pieces(doc: &str, gone: &[(String, usize)]) -> String {
    let all = pieces(doc);
    let mut drop = Vec::new();
    for (text, n) in gone {
        drop.extend(all.iter().rev().filter(|p| &p.text == text).take(*n));
    }
    without(doc, &drop)
}

/// Document `doc` without the items `gone`, which are `pieces` of this
/// same `doc`: each taken out where it stands, so of two items written the
/// same only the one named goes; tidied as `without_pieces` does.
pub fn without_items(doc: &str, gone: &[Piece]) -> String {
    without(doc, &gone.iter().collect::<Vec<_>>())
}

/// How many of `doc`'s items are written `text`.
pub fn copies(doc: &str, text: &str) -> usize {
    pieces(doc).iter().filter(|p| p.text == text).count()
}

fn without(doc: &str, gone: &[&Piece]) -> String {
    let lines: Vec<&str> = doc.lines().collect();
    let mut drop = vec![false; lines.len()];
    for piece in gone {
        drop[piece.lines.0..piece.lines.1].iter_mut().for_each(|d| *d = true);
    }
    let kept: Vec<&str> = lines.iter().zip(&drop).filter(|(_, d)| !**d).map(|(l, _)| *l).collect();
    // Headings left empty: nothing but blank lines before the next of their level or above.
    let mut out: Vec<&str> = Vec::new();
    for (n, line) in kept.iter().enumerate() {
        if is_heading(line) {
            let under = kept[n + 1..].iter().take_while(|l| !(is_heading(l) && level(l) <= level(line))).any(|l| !l.trim().is_empty() && !is_heading(l));
            if !under {
                continue;
            }
        }
        if line.trim().is_empty() && out.last().is_none_or(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if out.is_empty() { String::new() } else { format!("{}\n", out.join("\n")) }
}

/// `pieces` written as a document of their own, each under its headings.
pub fn grouped(pieces: &[Piece]) -> String {
    with_pieces("", pieces)
}

/// Document `doc` with `add` put in, each under its headings: under the
/// same heading where `doc` has it (its text, at the same level, under the
/// same parents), at the end of what is there; its headings made where
/// they are missing. List items join a list a line apart, the rest a blank
/// line apart. What `move_content` writes into the note the items go to
/// (the developer's Kotor split, 2026-11-09: a second move made a second
/// `## Bookings`, and the weather, a `###` under another section, landed
/// under Bookings).
pub fn with_pieces(doc: &str, add: &[Piece]) -> String {
    let mut lines: Vec<String> = doc.lines().map(str::to_owned).collect();
    let mut paths: Vec<&Vec<String>> = Vec::new();
    for p in add {
        if !paths.contains(&&p.path) {
            paths.push(&p.path);
        }
    }
    for path in paths {
        // The end of the section that starts at heading line `i`.
        let end_of = |lines: &[String], i: usize| (i + 1..lines.len()).find(|&n| is_heading(&lines[n]) && level(&lines[n]) <= level(&lines[i])).unwrap_or(lines.len());
        // The deepest of its headings `doc` has: where its items go.
        let first_heading = lines.iter().position(|l| is_heading(l)).unwrap_or(lines.len());
        let (mut from, mut to, mut have) = (0, if path.is_empty() { first_heading } else { lines.len() }, 0);
        for heading in path {
            match (from..to).find(|&n| lines[n].trim_end() == heading.trim_end() && level(&lines[n]) == level(heading)) {
                Some(n) => {
                    (from, to, have) = (n + 1, end_of(&lines, n), have + 1);
                }
                None => break,
            }
        }
        if have < path.len() && have == 0 {
            (from, to) = (lines.len(), lines.len());
        } else if have < path.len() {
            // Under its deepest heading there, before that one's own sub-headings.
            to = (from..to).find(|&n| is_heading(&lines[n])).unwrap_or(to);
        }
        let mut at = to;
        while at > from && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        let mut block: Vec<String> = Vec::new();
        for heading in &path[have..] {
            block.extend([String::new(), heading.clone(), String::new()]);
        }
        let mut last_item = at > from && starts_item(lines[at - 1].trim_start()) && have == path.len();
        for p in add.iter().filter(|p| &p.path == path) {
            let item = starts_item(&p.text);
            if !(block.is_empty() && at == 0) && !(item && last_item) {
                block.push(String::new());
            }
            block.extend(p.text.lines().map(str::to_owned));
            last_item = item;
        }
        if at < lines.len() {
            block.push(String::new());
        }
        lines.splice(at..at, block);
    }
    // Blank lines run together, none at the ends.
    let mut out: Vec<&str> = Vec::new();
    for line in &lines {
        if line.trim().is_empty() && out.last().is_none_or(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if out.is_empty() { String::new() } else { format!("{}\n", out.join("\n")) }
}

/// The most headings in a table of contents (`toc`).
pub const TOC_MOST: usize = 30;

/// The document's table of contents: its `##` and `###` headings, without "Merged (unverified)", a `###` indented under its
/// `##`; past `TOC_MOST`, the `###` ones dropped first, then the last `##`
/// ones. What the note has come to cover, for the router and the agent's
/// index (topics-by-content, TC-2, TC-6); read from the document, never
/// kept, so it is always current.
pub fn toc(text: &str) -> Vec<String> {
    let doc = document(text);
    let all: Vec<(usize, &str)> = doc
        .lines()
        .filter_map(|l| l.strip_prefix("## ").map(|h| (2, h)).or_else(|| l.strip_prefix("### ").map(|h| (3, h))))
        .map(|(level, h)| (level, h.trim()))
        .filter(|(level, h)| !h.is_empty() && !(*level == 2 && matches!(*h, "Merged (unverified)" | "New")))
        .collect();
    let keep_sub = all.len() <= TOC_MOST;
    all.into_iter()
        .filter(|(level, _)| keep_sub || *level == 2)
        .take(TOC_MOST)
        .map(|(level, h)| if level == 3 { format!("  {h}") } else { h.to_owned() })
        .collect()
}

fn unquote(value: &str) -> &str {
    value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value)
}

/// `text` with front matter field `key` set to `value` (one line, as
/// cleaned by `one_line`), in place if it is there, else added at the
/// front matter's end; front matter is made if there is none.
pub fn with_field(text: &str, key: &str, value: &str) -> String {
    let value = one_line(value);
    let line = format!("{key}: {}", if needs_quotes(&value) { format!("\"{}\"", value.replace('"', "'")) } else { value });
    let (front, rest) = split(text);
    if front.is_empty() {
        return format!("---\n{line}\n---\n\n{text}");
    }
    let mut lines: Vec<&str> = front.lines().collect();
    match lines.iter().position(|l| l.split_once(':').is_some_and(|(k, _)| k.trim() == key)) {
        Some(i) => lines[i] = &line,
        None => lines.insert(lines.len() - 1, &line),
    }
    format!("{}\n{rest}", lines.join("\n"))
}

/// `text` without front matter field `key`.
pub fn without_field(text: &str, key: &str) -> String {
    let (front, rest) = split(text);
    if front.is_empty() {
        return text.to_owned();
    }
    let lines: Vec<&str> = front.lines().filter(|l| !l.split_once(':').is_some_and(|(k, _)| k.trim() == key)).collect();
    format!("{}\n{rest}", lines.join("\n"))
}

/// The front matter's lines for a note's times: the day it was made and
/// the day its document last changed, each `YYYY-MM-DD`.
pub const CREATED: &str = "created";
pub const UPDATED_ON: &str = "updated";

fn is_day(value: &str) -> bool {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok() && value.len() == 10
}

/// Today as a note's times have it: the local calendar date.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Note file `after`, about to be written in place of `before` (`None`:
/// it is new), with its times brought up to `today` (the developer,
/// 2026-11-19: a note said nothing of when it was made or last changed).
/// A new file gets `created` and `updated`, unless it brings its own (an
/// import's dates). One whose document changed gets `updated`: what
/// counts is `content_of`, the text I or a merge write, so the agent's
/// summary line, the title, colour and status and a log put in New don't. A day, not a minute: the line is written again at
/// most once a day, and two devices that both wrote it rarely differ
/// (`merge_times` settles it when they do). An index has neither: it
/// changes by filing, which says nothing of the notes. Every writer of
/// a note's file calls this last, on the text it then holds as written.
pub fn stamped(before: Option<&str>, after: &str, today: &str) -> String {
    let meta = meta(after);
    if meta.index {
        return after.to_owned();
    }
    let Some(before) = before else {
        let text = if meta.created.is_some() { after.to_owned() } else { with_field(after, CREATED, today) };
        return if meta.updated.is_some() { text } else { with_field(&text, UPDATED_ON, today) };
    };
    if meta.updated.as_deref() == Some(today) || content_of(before).trim() == content_of(after).trim() {
        return after.to_owned();
    }
    with_field(after, UPDATED_ON, today)
}

/// Note file `text` with the times it lacks taken from its history (once,
/// for the notes made before the times; to delete with its caller):
/// `versions` are its earlier versions, oldest first, each with its day.
/// It was made the day of the first, and its document last changed the
/// day of the last version whose `content_of` differs from the one before
/// it (the first's, if none does). `None` when it has both, is an index, or
/// has no history.
pub fn with_times_from(text: &str, versions: &[(String, String)]) -> Option<String> {
    let m = meta(text);
    if m.index || (m.created.is_some() && m.updated.is_some()) {
        return None;
    }
    let (first_day, _) = versions.first()?;
    let mut updated = first_day;
    for pair in versions.windows(2) {
        if content_of(&pair[0].1).trim() != content_of(&pair[1].1).trim() {
            updated = &pair[1].0;
        }
    }
    let text = if m.created.is_some() { text.to_owned() } else { with_field(text, CREATED, first_day) };
    Some(if m.updated.is_some() { text } else { with_field(&text, UPDATED_ON, updated) })
}

/// `doc`, a note's document a model wrote, with its links to a day or an
/// attachment made relative to `notes/`, where the file is: the model copies
/// them from the day as written there (`2026-11-18.md#18:27`,
/// `attachments/2026-11-18/a.jpg`), which from `notes/` point nowhere
/// outside the app (the developer's finding, 2026-11-19: a screenshot's link
/// merged into Issues and bugs). Links already relative, to the web, or to
/// anything else are left as they are.
pub fn links_from_notes(doc: &str) -> String {
    static JOURNAL_ROOT: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\]\((?:\./)?((?:\d{4}-\d{2}-\d{2}\.md|attachments/)[^)\s]*)").unwrap());
    JOURNAL_ROOT.replace_all(doc, "](../$1").into_owned()
}

/// `kept` and `other`, two versions of a note's file about to be merged
/// line by line, made to agree on their times: the later `updated` and
/// the earlier `created`, so the lines aren't a conflict, or doubled when
/// both added them.
pub fn merge_times(kept: &str, other: &str) -> (String, String) {
    let (k, o) = (meta(kept), meta(other));
    let mut both = (kept.to_owned(), other.to_owned());
    let mut agree = |key: &str, a: &Option<String>, b: &Option<String>, later: bool| {
        if let (Some(a), Some(b)) = (a, b)
            && a != b
        {
            let pick = if (a > b) == later { a } else { b };
            both = (with_field(&both.0, key, pick), with_field(&both.1, key, pick));
        }
    };
    agree(UPDATED_ON, &k.updated, &o.updated, true);
    agree(CREATED, &k.created, &o.created, false);
    both
}

/// A value YAML would read otherwise unquoted: one starting with a sign
/// that means something there, or holding `: ` or ` #`.
fn needs_quotes(value: &str) -> bool {
    value.starts_with(['-', '[', '{', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', '#', '?', ':', ','])
        || value.contains(": ")
        || value.contains(" #")
        || value.ends_with(':')
}

/// `text` on one line, spaces squeezed: what a front matter field holds.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A new note's file: its front matter and an empty document. No
/// summary yet: the agent writes one once the document holds something
/// (TC-1, TC-4: a note starts with its name).
pub fn new_file(color: &str) -> String {
    let text = with_field("---\n---\n", "status", "active");
    with_field(&text, "color", color)
}

/// A log listed in a note: its link's words and its target as the app
/// opens it, `2026-11-08.md#12:40`.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Logged {
    pub label: String,
    pub target: String,
    /// In New as an update: merged before, its thread has grown since
    /// (`- [words](../2026-11-08.md#12:40) (updated)`).
    pub updated: bool,
    /// Left out by the last merge: the document doesn't link it, so the
    /// model found nothing in it for the note (`(left out)`). It waits for
    /// me: taken out, or merged anyway.
    pub left_out: bool,
    /// Mine to merge ("Merge anyway"): the next merge folds it in, however
    /// loose a fit (`(yours)`).
    pub forced: bool,
    /// How the log bears on the note, one line by the agent, after the
    /// link and a colon (`- [words](../2026-11-08.md#12:40): adds the
    /// resort's price`): written when the agent matched it (a proposal I
    /// kept, Route now); in New alone, a merge leaving the link's words (epic
    /// links). Empty for a
    /// log I picked the note for myself.
    pub line: String,
}

/// The most of a log's line kept, in characters.
pub const LINE_MOST: usize = 160;

/// A log's line as its row holds it: one line, no brackets (a row with
/// one in its words is a checklist's item), no closing full stop, at most
/// `LINE_MOST` characters.
pub fn fit_line(line: &str) -> String {
    let line = one_line(line).replace(['[', ']'], "");
    line.trim().trim_end_matches('.').chars().take(LINE_MOST).collect::<String>().trim().to_owned()
}

/// What follows a New row's link for an update, a log left out, one to merge anyway.
const UPDATED: &str = "(updated)";
const LEFT_OUT: &str = "(left out)";
const FORCED: &str = "(yours)";

/// A log's list item, as New has it.
fn item(l: &Logged) -> String {
    let mark = if l.left_out {
        LEFT_OUT
    } else if l.forced {
        FORCED
    } else if l.updated {
        UPDATED
    } else {
        ""
    };
    let line = if l.line.is_empty() { String::new() } else { format!(": {}", l.line) };
    format!("- [{}](../{}){}{mark}{line}\n", l.label, l.target, if mark.is_empty() { "" } else { " " })
}

/// `text` with what is inside a fenced code block (``` or ~~~, its fences
/// too) blanked out, byte for byte, its line breaks kept: so a heading or
/// a link written as an example is neither a heading nor a log, and a
/// range found in it is a range of `text`. A note that shows a note's
/// file in a code block (the mirror of the topics epic, 2026-11-28) had
/// its example's New read as its own, a log waiting that came back each
/// time the mirror was written.
pub(crate) fn unfenced(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("```") && !text.contains("~~~") {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut open: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        let fence = trimmed.chars().next().filter(|c| (*c == '`' || *c == '~') && indent <= 3).map(|c| (c, trimmed.chars().take_while(|x| *x == c).count())).filter(|(_, n)| *n >= 3);
        let blank = match (open, fence) {
            (None, Some(f)) => {
                open = Some(f);
                true
            }
            (Some((c, n)), Some((d, m))) if c == d && m >= n && trimmed[m..].trim().is_empty() => {
                open = None;
                true
            }
            (Some(_), _) => true,
            (None, None) => false,
        };
        if blank {
            // A space for every byte, so a character of more than one byte is as many.
            let text = line.strip_suffix('\n');
            out.extend(std::iter::repeat_n(' ', text.unwrap_or(line).len()));
            if text.is_some() {
                out.push('\n');
            }
        } else {
            out.push_str(line);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// The byte range of the section under `heading` in `body`: the heading's
/// line to the next heading of any level, or the end. Not one in a code
/// block (`unfenced`).
fn section(body: &str, heading: &str) -> Option<std::ops::Range<usize>> {
    let body = unfenced(body);
    let mut at = 0;
    let mut start = None;
    for line in body.split_inclusive('\n') {
        if line.starts_with('#') {
            if start.is_some() {
                return start.map(|s| s..at);
            }
            if line.trim_end() == heading {
                start = Some(at);
            }
        }
        at += line.len();
    }
    start.map(|s| s..body.len())
}

/// The byte range of New in `body`: its heading, then its rows, the blank
/// lines after them, and nothing more. The code writes New first and the
/// document under it, and a document needn't start with a heading (a
/// checklist format): read to the next heading, its first lines were taken
/// as logs waiting, shown in New and merged again (the developer's finding,
/// 2026-11-08), and the editor lost them.
fn new_range(body: &str) -> Option<std::ops::Range<usize>> {
    let start = section(body, NEW)?.start;
    let mut at = start;
    let (mut rows, mut closed) = (false, false);
    for (i, line) in body[start..].split_inclusive('\n').enumerate() {
        if i > 0 {
            if line.trim().is_empty() {
                closed = rows;
            } else if closed || logged(line).is_none() {
                // A row after the blank that closed the rows is the document's.
                break;
            } else {
                rows = true;
            }
        }
        at += line.len();
    }
    Some(start..at)
}

/// The logs listed under `heading`: its list items that are day links.
fn listed(text: &str, heading: &str) -> Vec<Logged> {
    let body = body(text);
    let range = if heading == NEW { new_range(body) } else { section(body, heading) };
    let Some(range) = range else { return Vec::new() };
    body[range].lines().filter_map(logged).collect()
}

/// A list item `- [words](../2026-11-08.md#12:40)` as a log.
fn logged(line: &str) -> Option<Logged> {
    let rest = line.strip_prefix("- [")?;
    let (label, rest) = rest.split_once("](")?;
    // Labels are written without brackets: `- [ ] a task [link](…)` is a
    // checklist's item, not a log.
    if label.contains(['[', ']']) {
        return None;
    }
    let (target, after) = rest.trim_end().split_once(')')?;
    // Its mark, then its line after a colon.
    let after = after.trim();
    let (mark, rest) = [UPDATED, LEFT_OUT, FORCED].iter().find_map(|m| after.strip_prefix(m).map(|rest| (*m, rest.trim_start()))).unwrap_or(("", after));
    let line = match rest.strip_prefix(':') {
        Some(line) => line.trim(),
        None if rest.is_empty() => "",
        None => return None,
    };
    let target = target.strip_prefix("../").unwrap_or(target);
    crate::daylinks::parse(target)?;
    Some(Logged { label: label.to_owned(), target: target.to_owned(), updated: mark == UPDATED, left_out: mark == LEFT_OUT, forced: mark == FORCED, line: line.to_owned() })
}

/// The text of note file `text` whose links are the note's (`links::parse`):
/// its document, without the front matter and New, whose rows are
/// proposals, not links.
pub fn linked_text(text: &str) -> String {
    document(text)
}

/// `doc` (as `document` gives it) without its summary (TC-8): what a
/// merge, a take-out, an edit, a write-up or a move rewrites. The summary
/// is the agent's own to write, or mine (`split_lead`).
pub fn content(doc: &str) -> &str {
    split_lead(doc).1
}

/// `content` of note file `text`; an index's whole document, a quote at
/// its top its own.
pub fn content_of(text: &str) -> String {
    let doc = document(text);
    if meta(text).index { doc } else { content(&doc).to_owned() }
}

/// The summary at the top of note file `text`'s document with the blank
/// lines after it, as written (`split_lead`); empty for an index.
pub fn lead_block(text: &str) -> String {
    if meta(text).index { String::new() } else { split_lead(&document(text)).0.to_owned() }
}

/// The logs a piece of a note's document links (`text`, written in
/// `notes/`), as targets (`2026-11-08.md#12:40`), each once, in order: read
/// by the one parser of links (`links::in_text`), so not one in code.
pub fn linked_entries(text: &str) -> Vec<String> {
    crate::links::in_text(FOLDER, text).into_iter().filter_map(|l| l.log().map(str::to_owned)).collect()
}

/// The logs note file `text`'s document links, with their words: the
/// note's links to logs, as the link index reads them (`links::parse`).
/// New's rows are proposals, not links.
pub fn cited_logs(text: &str) -> Vec<Logged> {
    crate::links::parse(&path("x"), text).into_iter().filter_map(|l| Some(Logged { target: l.log()?.to_owned(), label: l.words, ..Logged::default() })).collect()
}

/// The logs note file `text`'s document links, as targets: what was
/// merged or written in, and is still there.
pub fn cited(text: &str) -> Vec<String> {
    cited_logs(text).into_iter().map(|l| l.target).collect()
}

/// The logs note file `text` links or proposes, as targets: those waiting
/// in New, then those its document links (`cited`). What the router, the
/// nightly proposals and `with_new` pass: a log the note links is in it, and
/// one proposed there is left the one row it is (epic links, LINK-4). Not
/// what the note says: a proposal is no link.
pub fn linked_or_proposed(text: &str) -> Vec<String> {
    let mut all: Vec<String> = new_items(text).into_iter().map(|l| l.target).collect();
    for target in cited(text) {
        if !all.contains(&target) {
            all.push(target);
        }
    }
    all
}

/// The logs waiting in New.
pub fn new_items(text: &str) -> Vec<Logged> {
    listed(text, NEW)
}

/// The logs proposed in note file `text`'s New for the agent (`read_note`
/// on the pod and through the MCP server): each row with its mark and the
/// agent's line, the targets from the journal's root; empty with none. A
/// proposal is no link (epic links): not what the note says.
pub fn proposed_tagged(text: &str) -> String {
    let new = new_items(text);
    if new.is_empty() {
        return String::new();
    }
    let mut out = String::from("<proposed>\n");
    for log in new {
        let mark = if log.updated { " (an update)" } else if log.left_out { " (left out by the last merge)" } else { "" };
        let line = if log.line.is_empty() { String::new() } else { format!(": {}", log.line) };
        out.push_str(&format!("- [{}]({}){mark}{line}\n", log.label, log.target));
    }
    out.push_str("</proposed>\n");
    out
}

/// How many logs wait in New.
pub fn new_count(text: &str) -> usize {
    new_items(text).len()
}

/// The document as the editor has it: the body without the New section.
pub fn document(text: &str) -> String {
    let body = body(text);
    match new_range(body) {
        Some(range) => format!("{}{}", &body[..range.start], body[range.end..].trim_start_matches('\n')),
        None => body.to_owned(),
    }
}

/// `text` with its document replaced by `doc` (as `document` gives it):
/// the front matter and the New section kept as they are in `text`.
pub fn with_document(text: &str, doc: &str) -> String {
    let body = body(text);
    let new = new_range(body).map(|r| new_section(&body[r])).unwrap_or_default();
    with_body(text, &format!("{new}{doc}"))
}

/// A New section's text ending in one blank line, ready to go before the
/// document; empty when it lists nothing.
fn new_section(section: &str) -> String {
    let section = section.trim_end_matches('\n');
    if section.lines().skip(1).all(|l| l.trim().is_empty()) { String::new() } else { format!("{section}\n\n") }
}

/// `text` with the log at `target` (`2026-11-08.md#12:40`) added to New
/// as `label`; `None` if it is in the note already.
pub fn with_new(text: &str, label: &str, target: &str) -> Option<String> {
    with_new_line(text, label, target, "")
}

/// `with_new`, the row with the agent's `line` on how the log bears on the note.
pub fn with_new_line(text: &str, label: &str, target: &str, line: &str) -> Option<String> {
    if linked_or_proposed(text).iter().any(|t| t == target) {
        return None;
    }
    Some(add_to_new(text, label, target, false, line))
}

/// `text` with the log at `target`, merged before, back in New as an
/// update: its thread grew since; `None` unless the document links it
/// (`cited`) and it isn't in New.
pub fn with_update(text: &str, label: &str, target: &str) -> Option<String> {
    if !cited(text).iter().any(|t| t == target) || new_items(text).iter().any(|l| l.target == target) {
        return None;
    }
    let label = cited_logs(text).into_iter().find(|l| l.target == target).map_or_else(|| label.to_owned(), |l| l.label);
    Some(add_to_new(text, &label, target, true, ""))
}

fn add_to_new(text: &str, label: &str, target: &str, updated: bool, line: &str) -> String {
    let label: String = one_line(label).replace(['[', ']'], "").chars().take(80).collect();
    let line = item(&Logged { label: if label.is_empty() { target.to_owned() } else { label }, target: target.to_owned(), updated, line: fit_line(line), ..Logged::default() });
    let body = body(text);
    let new = match new_range(body) {
        Some(range) => {
            let mut section = body[range.clone()].trim_end_matches('\n').to_owned();
            section.push('\n');
            if section.lines().count() == 1 {
                section.push('\n');
            }
            format!("{}{section}{line}\n{}", &body[..range.start], body[range.end..].trim_start_matches('\n'))
        }
        None => format!("{NEW}\n\n{line}\n{body}"),
    };
    with_body(text, &new)
}

/// `text` with the log at `target`, left out by the last merge, marked to
/// merge anyway ("Merge anyway"); `None` unless it waits in New left out.
pub fn with_forced(text: &str, target: &str) -> Option<String> {
    let body = body(text);
    let range = new_range(body)?;
    let mut changed = false;
    let lines: String = body[range.clone()]
        .split_inclusive('\n')
        .map(|line| match logged(line) {
            Some(l) if l.target == target && l.left_out => {
                changed = true;
                item(&Logged { left_out: false, forced: true, ..l })
            }
            _ => line.to_owned(),
        })
        .collect();
    changed.then(|| with_body(text, &format!("{}{lines}{}", &body[..range.start], &body[range.end..])))
}

/// `text` without the log at `target` in New; `None` if it isn't there.
pub fn without_new(text: &str, target: &str) -> Option<String> {
    let body = body(text);
    let range = new_range(body)?;
    let lines: Vec<&str> = body[range.clone()].split_inclusive('\n').collect();
    let kept: String = lines.iter().filter(|l| logged(l).is_none_or(|g| g.target != target)).copied().collect();
    if kept.len() == range.len() {
        return None;
    }
    let rest = body[range.end..].trim_start_matches('\n');
    Some(with_body(text, &format!("{}{}{rest}", &body[..range.start], new_section(&kept))))
}

/// `text` with the log at `target` taken out of the note (TOP-3): out of
/// New, and the document's links to it made plain words, so no link to it
/// is left and its "N" goes; `None` if the file has none.
pub fn without_log(text: &str, target: &str) -> Option<String> {
    let after = without_new(text, target);
    let text = after.as_deref().unwrap_or(text);
    let body = body(text);
    let out: String = body.split_inclusive('\n').map(|line| unlinked(line, target)).collect();
    (out != body || after.is_some()).then(|| with_body(text, &out))
}

/// `new` with its links to logs that `old` doesn't link made plain words:
/// a change drafted to a document can't add a source (the developer's
/// finding, 2026-11-07: a write-up of a note's chat, as it was then, linked
/// a turn of the chat as `2026-11-07.md#20:15`, a log that isn't there, and
/// a log the note didn't link). `asked`: the log the change was asked in,
/// a link to which is its citation (`cite_change`), so stays.
pub fn without_new_links(old: &str, new: &str, asked: Option<&str>) -> String {
    let had = linked_entries(old);
    let mut out = new.to_owned();
    for target in linked_entries(new) {
        if !had.contains(&target) && asked != Some(target.as_str()) {
            out = out.split_inclusive('\n').map(|line| unlinked(line, &target)).collect();
        }
    }
    out
}

/// `new`, a change drafted to document `old` from the thread of the log at
/// `target` (`2026-12-03.md#01:01`, its first words `label`), citing that
/// log as a merge cites the logs it folds in: a link at the end of a
/// changed point, so the document links it once the
/// change is in. The model is asked to cite it; when
/// it didn't, the last changed line of prose gets the link (a table's row,
/// a heading or a fence's line can't take one), and with none the change
/// stays uncited (the developer's finding, 2026-12-03: a change drafted
/// from a day's thread left no trace of that log in the note).
pub fn cite_change(old: &str, new: &str, target: &str, label: &str) -> String {
    if linked_entries(new).iter().any(|t| t == target) || old.trim() == new.trim() {
        return new.to_owned();
    }
    let had: std::collections::HashSet<&str> = old.lines().map(str::trim_end).collect();
    let mut fenced = false;
    let mut at = None;
    for (i, line) in new.lines().enumerate() {
        let bare = line.trim_start();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        let prose = !fenced && !bare.is_empty() && !bare.starts_with('|') && !bare.starts_with('#') && !bare.starts_with("<!--");
        if prose && !had.contains(line.trim_end()) {
            at = Some(i);
        }
    }
    let Some(at) = at else { return new.to_owned() };
    let words = cite_words(label);
    let mut out: Vec<String> = new.lines().map(str::to_owned).collect();
    let line = &mut out[at];
    *line = format!("{} ([{words}](../{target}))", line.trim_end());
    let mut out = out.join("\n");
    if new.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// A log's first words as a citation's: a link in them as its words alone
/// (a `(target)` with no space in it goes), no brackets, up to 40
/// characters at a word's end; "log" for none.
fn cite_words(label: &str) -> String {
    let mut plain = String::new();
    let mut rest = label;
    while let Some(open) = rest.find('(') {
        let tail = &rest[open + 1..];
        match tail.find(')') {
            Some(close) if !tail[..close].contains(char::is_whitespace) && close > 0 => {
                plain.push_str(&rest[..open]);
                rest = &tail[close + 1..];
            }
            _ => {
                plain.push_str(&rest[..=open]);
                rest = tail;
            }
        }
    }
    plain.push_str(rest);
    let mut words = String::new();
    for word in plain.split_whitespace().map(|w| w.trim_matches(['[', ']'])).filter(|w| !w.is_empty()) {
        if !words.is_empty() && words.chars().count() + word.chars().count() + 1 > 40 {
            break;
        }
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(word);
    }
    let words = words.trim_end_matches(['.', ',', ';', ':']);
    if words.is_empty() { "log".to_owned() } else { words.to_owned() }
}

/// `line` with its links to `target` (`[words](../target)`) as their words.
fn unlinked(line: &str, target: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let words = &after[..close];
            let tail = &after[close + 2..];
            let end = tail.find(')')?;
            let to = tail[..end].trim();
            (!words.contains('[') && to.strip_prefix("../").unwrap_or(to) == target).then_some((words, close + 2 + end + 1))
        });
        match link {
            Some((words, len)) => {
                out.push_str(&rest[..open]);
                out.push_str(words);
                rest = &after[len..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// An entry's first words, for its line in a note's New: its first line
/// with text, without markdown's marks and a request's `//`; `None` for an
/// entry without words (only an image is still a log: its name then).
pub fn log_words(body: &str) -> Option<String> {
    let line = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line.trim_start_matches(['#', '>', '-', '*', ' ']).trim_start_matches("//").trim();
    let line = line.strip_prefix("![").map_or(line, |rest| rest.split(']').next().unwrap_or(rest));
    let words: String = line.chars().filter(|c| !matches!(c, '[' | ']' | '`' | '*')).take(60).collect();
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_owned())
}

/// A title from some words (a log's, when a note starts from it with no
/// title given): its first words, up to `MAX_TITLE` characters, with what
/// can't be in a file's name left out.
pub fn title_from(description: &str) -> String {
    let clean: String = description.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let mut title = String::new();
    for word in clean.split_whitespace() {
        if title.chars().count() + word.chars().count() + 1 > 40 && !title.is_empty() {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    let title: String = title.trim_matches(['.', ',', ';', '-', '@', ' ']).chars().take(MAX_TITLE).collect();
    if is_name(&title) { title } else { "Note".to_owned() }
}

/// The first colour of `COLORS` no note in `taken` has, or the next in
/// turn when every one is taken.
pub fn next_color(taken: &[Option<String>]) -> &'static str {
    COLORS.iter().find(|c| !taken.iter().any(|t| t.as_deref() == Some(**c))).copied().unwrap_or(COLORS[taken.len() % COLORS.len()])
}

/// `text` once `merged` (logs that were in New) are folded into the
/// document, which is now `doc` (as written by the merge): those logs leave
/// New, the document linking them now; others that came into New meanwhile
/// stay there, those the merge `left_out` marked so. A New section in `doc`
/// is dropped: the code keeps New, not the model. Nothing else about links
/// is written (epic links, LINK-5: until then a `## Sources` list of the
/// logs the document links was written again here).
pub fn with_merged(text: &str, doc: &str, merged: &[Logged], left_out: &[String]) -> String {
    let mut doc = doc.trim().to_owned();
    if let Some(range) = section(&doc, NEW) {
        doc.replace_range(range, "");
    }
    let gone: Vec<&str> = merged.iter().map(|l| l.target.as_str()).collect();
    // Those the merge left out wait in New, marked, for me.
    let waiting: Vec<Logged> = new_items(text)
        .into_iter()
        .filter(|l| !gone.contains(&l.target.as_str()))
        .map(|l| if left_out.contains(&l.target) { Logged { left_out: true, forced: false, updated: false, ..l } } else { l })
        .collect();
    let mut body = String::new();
    if !waiting.is_empty() {
        body.push_str(&format!("{NEW}\n\n{}\n", waiting.iter().map(item).collect::<String>()));
    }
    body.push_str(doc.trim());
    with_body(text, body.trim_end_matches('\n')) + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_file_shown_in_a_code_block_is_an_example_not_the_notes_own() {
        // The mirror of the topics epic, 2026-11-28: its example's New read as a log waiting.
        let note = "---\nstatus: active\n---\n\nThe document:\n\n```markdown\n## New\n\n- [Resort near Perast from Jane](../2026-11-08.md#12:40)\n\n## Where we stay\n\nTwo nights ([the plan](../2026-11-02.md#21:10))\n\n## Sources\n\n- [Kotor in winter](../2026-11-05.md#08:15)\n```\n\n~~~\n## New\n~~~\n\nAfter, 한글 too.\n";
        assert!(new_items(note).is_empty() && cited(note).is_empty());
        assert!(linked_entries(note).is_empty());
        assert_eq!(document(note), body(note));
        // Logged to it for real: New goes on top and the example stays as it was.
        let added = with_new(note, "Dinner", "2026-11-28.md#19:00").unwrap();
        assert_eq!(new_items(&added).iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), ["2026-11-28.md#19:00"]);
        assert!(added.contains("```markdown\n## New\n\n- [Resort near Perast from Jane](../2026-11-08.md#12:40)\n"), "{added}");
        assert_eq!(document(&added), body(note));
        assert_eq!(without_log(&added, "2026-11-28.md#19:00").as_deref(), Some(note));
        // A fence that isn't closed runs to the end; one indented four spaces is no fence.
        assert!(new_items("```\n## New\n\n- [a](../2026-11-08.md#12:40)\n").is_empty());
        assert_eq!(new_items("    ```\n## New\n\n- [a](../2026-11-08.md#12:40)\n").len(), 1);
        assert_eq!(unfenced("a\n```\n한\n```\nb").len(), "a\n```\n한\n```\nb".len());
    }

    #[test]
    fn a_point_a_merged_log_revises_in_place_is_not_touched() {
        let new_log = vec!["2026-11-12.md#10:00".to_owned()];
        let old = "## Flights\n\n- TPA to TIV, not booked ([f](../2026-11-07.md#13:52)).\n- My own note.\n";
        // Brought up to date: its link kept, the new log's added.
        let revised = "## Flights\n\n- TPA to TIV, booked for the 12th ([f](../2026-11-07.md#13:52), [booked](../2026-11-12.md#10:00)).\n- My own note.\n";
        assert!(touched_lines(old, revised, &new_log).is_empty());
        // Its old link lost, or no merged log cited: still touched.
        let lost = "## Flights\n\n- TPA to TIV, booked for the 12th ([booked](../2026-11-12.md#10:00)).\n- My own note.\n";
        assert_eq!(touched_lines(old, lost, &new_log), ["- TPA to TIV, not booked ([f](../2026-11-07.md#13:52))."]);
        let reworded = "## Flights\n\n- Tampa to Tivat, not booked ([f](../2026-11-07.md#13:52)).\n- My own note.\n- New ([booked](../2026-11-12.md#10:00)).\n";
        assert_eq!(touched_lines(old, reworded, &new_log), ["- TPA to TIV, not booked ([f](../2026-11-07.md#13:52))."]);
        // A line of mine, linking no log, is never revised by a merge.
        let mine = "## Flights\n\n- TPA to TIV, not booked ([f](../2026-11-07.md#13:52)).\n- My own note, now changed ([booked](../2026-11-12.md#10:00)).\n";
        assert_eq!(touched_lines(old, mine, &new_log), ["- My own note."]);
    }

    #[test]
    fn a_line_a_merge_copied_wrong_is_put_back_and_a_rewording_is_not() {
        let new_log = vec!["2026-11-13.md#16:31".to_owned()];
        let old = "## Mid tier\n\n- Muse Spark 1.3: mid-priced, very fast. Sources: [OpenRouter](https://openrouter.ai/compare/anthropic/claude-sonnet-5.5/meta/muse-spark-1.3).\n  - A note of mine under it.\n\n## Notes\n\nCousins come to Kotor only.\n";
        // One character of a link changed in a line the log doesn't bear on.
        let slipped = old.replace("muse-spark-1.3", "muse-spark-1-3").replace("  - A note of mine under it.", "  - A note of mine under it\n- Hydrogen: faster ([bench](../2026-11-13.md#16:31))");
        assert_eq!(touched_lines(old, &slipped, &new_log).len(), 2);
        let back = with_slips_put_back(old, &slipped, &new_log);
        assert!(touched_lines(old, &back, &new_log).is_empty());
        assert_eq!(back, old.replace("  - A note of mine under it.", "  - A note of mine under it.\n- Hydrogen: faster ([bench](../2026-11-13.md#16:31))"));
        // A rewording, and a line taken out, stay for me to see.
        let reworded = old.replace("Cousins come to Kotor only.", "Only the cousins come to Kotor.");
        assert_eq!(with_slips_put_back(old, &reworded, &new_log), reworded);
        let gone = old.replace("  - A note of mine under it.\n", "");
        assert_eq!(with_slips_put_back(old, &gone, &new_log), gone);
        // Nothing touched: the answer as it is.
        assert_eq!(with_slips_put_back(old, old, &new_log), old);
    }

    #[test]
    fn a_log_is_in_a_note_by_the_documents_links() {
        // The developer, 2026-11-13: in a checklist note most rows under
        // Sources were of items finished and deleted by hand.
        let (kept, done, waits) = ("2026-11-07.md#09:00", "2026-11-08.md#10:00", "2026-11-09.md#11:00");
        let text = format!("---\nstatus: active\n---\n\n## New\n\n- [Soba](../{waits})\n\n- [ ] Ramen ([r](../{kept}))\n");
        assert_eq!(cited(&text), [kept]);
        assert_eq!(linked_or_proposed(&text), [waits, kept]);
        // The deleted item's log goes in again as a new one; the others are there already.
        assert!(with_new(&text, "Udon again", done).unwrap().contains(&format!("- [Udon again](../{done})\n")));
        assert!(with_new(&text, "Ramen", kept).is_none() && with_new(&text, "Soba", waits).is_none());
        // Only a log the document still links comes back as an update.
        assert!(with_update(&text, "x", done).is_none());
        assert!(with_update(&text, "x", kept).unwrap().contains(&format!("- [r](../{kept}) (updated)")));
        // Merged: out of New, linked by the document.
        let merged = [Logged { label: "Soba".into(), target: waits.into(), ..Logged::default() }];
        let after = with_merged(&text, &format!("- [ ] Ramen ([r](../{kept}))\n- [ ] Soba ([s](../{waits}))\n"), &merged, &[]);
        assert_eq!((cited(&after), new_count(&after)), (vec![kept.to_owned(), waits.to_owned()], 0));
    }

    #[test]
    fn a_merge_may_add_lines_and_change_only_those_of_the_logs_it_merges() {
        let old = "## Hotels\n\n- Harbor Ostia ([c](../2026-11-07.md#13:45))\n- Resort ([r](../2026-11-07.md#09:00))\n\n## Food\n\nRamen near the station.\n";
        let merging = ["2026-11-07.md#13:45".to_owned(), "2026-11-08.md#10:00".to_owned()];
        // Added lines, and the merged log's line reworded: fine.
        let new = "## Hotels\n\n- Harbor Ostia, check-in 3pm ([c](../2026-11-07.md#13:45))\n- Resort ([r](../2026-11-07.md#09:00))\n\n## Food\n\nRamen near the station.\n- Burek ([o](../2026-11-08.md#10:00))\n";
        assert!(touched_lines(old, new, &merging).is_empty());
        // Another point reworded, a heading renamed: touched.
        let new = "## Where we stay\n\n- Harbor Ostia ([c](../2026-11-07.md#13:45))\n- A resort ([r](../2026-11-07.md#09:00))\n\nRamen near the station.\n";
        assert_eq!(touched_lines(old, new, &merging), ["## Hotels", "- Resort ([r](../2026-11-07.md#09:00))", "## Food"]);
        // A heading whose every point is taken out may go with them.
        let old = "## Flights\n\nTPA to TIV ([f](../2026-11-07.md#13:52)).\n\n## Merged (unverified)\n\n- Papertree fell ([c](../2026-11-07.md#00:02)).\n";
        let out = ["2026-11-07.md#00:02".to_owned()];
        assert!(touched_lines(old, "## Flights\n\nTPA to TIV ([f](../2026-11-07.md#13:52)).\n", &out).is_empty());
        assert_eq!(touched_lines(old, "- Papertree fell ([c](../2026-11-07.md#00:02)).\n", &out), ["## Flights", "TPA to TIV ([f](../2026-11-07.md#13:52))."]);
    }

    #[test]
    fn what_changed_since_i_read_it_is_the_new_or_changed_paragraphs() {
        let old = "## Hotels\n\nHarbor Ostia, two nights.\n\n## Flights\n\nTPA to TIV.\n";
        let new = "## Hotels\n\nHarbor Ostia, two nights.\nCheck-in at 3pm.\n\n## Flights\n\nTPA to TIV.\n\n## Food\n\n- Ramen\n- Burek\n";
        assert_eq!(changed_lines(old, new), [(3, 4), (10, 10), (12, 13)]);
        assert!(changed_lines(new, new).is_empty());
        assert_eq!(changed_lines("", "One.\n"), [(1, 1)]);
    }

    #[test]
    fn the_table_of_contents_is_the_documents_own() {
        let text = "---\nsummary: d\n---\n\n## New\n\n- [a](../2026-11-07.md#10:00)\n\n## Flights\n\nTPA.\n\n### Return\n\n## Hotels\n\n## Merged (unverified)\n\n- x\n";
        assert_eq!(toc(text), ["Flights", "  Return", "Hotels"]);
        // Past `TOC_MOST`, the `###` ones go first.
        let many: String = (1..=20).map(|n| format!("## Day {n}\n\n### Morning\n\n")).collect();
        let long = toc(&many);
        assert_eq!(long.len(), 20);
        assert!(long.iter().all(|h| h.starts_with("Day ")));
        let most: String = (1..=40).map(|n| format!("## Item {n}\n\n")).collect();
        assert_eq!(toc(&most).len(), TOC_MOST);
    }

    const KOTOR: &str = "---\nsummary: Our trip to Kotor, February 16 to 21\nstatus: active\ncolor: teal\nicon: plane\n---\n\n## New\n\n- [Resort](../2026-11-08.md#12:40)\n- [Bus pass](../2026-11-09.md#08:00)\n\n## Where we stay\n\n- Two nights\n";

    #[test]
    fn reads_the_front_matter_and_the_body() {
        assert_eq!(meta(KOTOR), Meta { title: String::new(), summary: "Our trip to Kotor, February 16 to 21".into(), status: Status::Active, color: Some("teal".into()), order: None, index: false, created: None, updated: None, source: None });
        assert!(body(KOTOR).starts_with("## New\n"));
        assert_eq!(new_count(KOTOR), 2);
        assert_eq!(meta("Just text\n"), Meta { title: String::new(), summary: String::new(), status: Status::Active, color: None, order: None, index: false, created: None, updated: None, source: None });
        assert_eq!(body("Just text\n"), "Just text\n");
        assert_eq!(meta("---\nstatus: archived\ncolor: mauve\n---\n").status, Status::Archived);
        assert_eq!(meta("---\ncolor: mauve\n---\n").color, None);
        // A file from before: its description read as its summary, until it has one.
        let old = "---\ndescription: Old words\nformat: a list\nnightly: off\n---\n";
        assert_eq!(meta(old).summary, "Old words");
        assert!(has_legacy(old) && !has_legacy(KOTOR));
        assert_eq!(meta(&format!("---\nsummary: New words\n{}", &old[4..])).summary, "New words");
        let written = with_summary(old, "Seven places").unwrap();
        assert_eq!(written, "---\n---\n\n> Seven places\n");
        // An opening line with no closing one is no front matter.
        assert_eq!(split("---\ndescription: x\n"), ("", "---\ndescription: x\n"));
    }

    #[test]
    fn a_document_with_no_heading_on_top_stays_out_of_new() {
        // The developer's issues note, 2026-11-08: a checklist, its items
        // linked, right under New; and a list of plain links.
        let doc = "- [ ] **Ignore note**: kept anyway. [link](../2026-11-08.md#20:19)\n- [Search](../2026-11-08.md#20:39)\n\n## Sources\n\n- [another issue](../2026-11-08.md#20:19)\n";
        let text = with_new(&with_body("---\ndescription: d\n---\n", doc), "Note button", "2026-11-08.md#20:24").unwrap();
        assert!(text.contains("---\n\n## New\n\n- [Note button](../2026-11-08.md#20:24)\n\n- [ ] **Ignore"), "{text}");
        let targets: Vec<String> = new_items(&text).into_iter().map(|l| l.target).collect();
        assert_eq!(targets, ["2026-11-08.md#20:24"]);
        assert_eq!(document(&text), doc);
        let two = with_new(&text, "Language", "2026-11-08.md#19:49").unwrap();
        assert_eq!(new_count(&two), 2);
        assert_eq!(document(&two), doc);
        assert_eq!(document(&without_new(&two, "2026-11-08.md#20:24").unwrap()), doc);
        assert_eq!(document(&without_new(&without_new(&two, "2026-11-08.md#20:24").unwrap(), "2026-11-08.md#19:49").unwrap()), doc);
        assert_eq!(with_document(&two, doc), two);
    }

    #[test]
    fn a_row_carries_its_line_through_new_and_a_merge() {
        let fresh = new_file("blue");
        let text = with_new_line(&fresh, "Resort", "2026-11-08.md#12:40", "Adds the resort's [price].\nAnd more").unwrap();
        assert!(text.contains("- [Resort](../2026-11-08.md#12:40): Adds the resort's price. And more\n"), "{text}");
        let row = new_items(&text).remove(0);
        assert_eq!((row.label.as_str(), row.line.as_str(), row.updated), ("Resort", "Adds the resort's price. And more", false));
        // A mark, then the line; words after the link that aren't a line make it no log.
        assert_eq!(logged("- [a](../2026-11-08.md#12:40) (updated): grew by a reply").map(|l| (l.updated, l.line)), Some((true, "grew by a reply".to_owned())));
        assert_eq!(logged("- [a](../2026-11-08.md#12:40) and a thought of mine"), None);
        assert_eq!(fit_line(&"x".repeat(400)).chars().count(), LINE_MOST);
        // Merged: the line lived in New alone (epic links, LINK-5); the document has the link's words.
        let merged = with_merged(&text, "- A resort ([log](../2026-11-08.md#12:40))", &new_items(&text), &[]);
        assert_eq!(new_count(&merged), 0);
        assert_eq!(cited_logs(&merged).remove(0).label, "log");
        assert!(!merged.contains("price"), "{merged}");
        // New holds as many as I keep: a waiting log is no debt.
        let mut many = fresh;
        for d in 1..=12 {
            many = with_new(&many, "A log", &format!("2026-10-{d:02}.md#09:00")).unwrap();
        }
        assert_eq!(new_count(&many), 12);
    }

    #[test]
    fn a_summary_is_held_to_its_length_whoever_writes_it() {
        assert_eq!(summary_len("Seven places"), 12);
        assert_eq!(summary_len("서울 맛집"), 9);
        let english = "Seven Seoul restaurants to try, with maps; a dinner booked for Nov 14.";
        assert_eq!(check_summary(&format!(" {english}\n")).unwrap(), english);
        let long = english.repeat(4);
        assert!(check_summary(&long).unwrap_err().contains(&format!("this one is {}", summary_len(&long))));
        assert!(with_summary("---\n---\n", &long).is_err());
        // 120 Korean characters fit, 121 don't.
        assert!(check_summary(&"가".repeat(120)).is_ok() && check_summary(&"가".repeat(121)).is_err());
        // Fitted: whole sentences, or words with "…".
        let fitted = fit_summary(&long);
        assert!(summary_len(&fitted) <= SUMMARY_MOST && fitted.ends_with("Nov 14.") && fitted.starts_with("Seven"), "{fitted}");
        let one = fit_summary(&"word ".repeat(100));
        assert!(summary_len(&one) <= SUMMARY_MOST && one.ends_with("word…"), "{one}");
        // Empty takes it away.
        assert_eq!(meta(&with_summary("---\nsummary: x\n---\n\n> y\n\n## A\n", " ").unwrap()).summary, "");
    }

    #[test]
    fn the_summary_is_the_quote_at_the_documents_top() {
        // TC-8: a research note, its `>` line right above a heading.
        let text = "---\nstatus: active\nsummary: \"Samarkand: the ruins. Only Samarkand so far.\"\n---\n\n> Research on the historical cities, person, stories related to the ancient Silk Road\n## Samarkand\n\n- The old city.\n";
        assert_eq!(meta(text).summary, "Research on the historical cities, person, stories related to the ancient Silk Road");
        assert_eq!(front_summary(text).as_deref(), Some("Samarkand: the ruins. Only Samarkand so far."));
        let doc = document(text);
        assert_eq!(split_lead(&doc), ("> Research on the historical cities, person, stories related to the ancient Silk Road\n", "## Samarkand\n\n- The old city.\n"));
        // Written: in place of the one there, the field gone, New kept above it.
        let with_log = with_new(text, "Bukhara", "2026-11-10.md#09:00").unwrap();
        let written = with_summary(&with_log, "Silk Road places and people; so far Samarkand.").unwrap();
        assert_eq!(written, "---\nstatus: active\n---\n\n## New\n\n- [Bukhara](../2026-11-10.md#09:00)\n\n> Silk Road places and people; so far Samarkand.\n\n## Samarkand\n\n- The old city.\n");
        assert_eq!(new_count(&written), 1);
        assert!(toc(&written) == ["Samarkand"]);
        // Two lines, one paragraph; a quote further down, or after a blank line, is a quote.
        assert_eq!(lead("> One\n> two.\n\n> A quote.\n\nText\n"), "One two.");
        assert_eq!(split_lead("\n> One\n\n\nText\n"), ("\n> One\n\n\n", "Text\n"));
        assert_eq!(split_lead("Text\n\n> A quote.\n"), ("", "Text\n\n> A quote.\n"));
        assert_eq!(lead(""), "");
        // On an empty document, and taken away.
        assert_eq!(with_lead("", "What it holds"), "> What it holds\n");
        assert_eq!(with_lead("> Old\n\n## A\n", ""), "## A\n");
        // An index's quote is its own, no summary; a `kind: note` from before is a note.
        assert_eq!(meta("---\nkind: index\n---\n\n> A quote.\n").summary, "");
        assert_eq!(meta("---\nkind: note\n---\n\n> A quote.\n").summary, "A quote.");
    }

    #[test]
    fn a_new_body_keeps_the_front_matter_whole() {
        let text = with_body(KOTOR, "## Plan\n");
        assert!(text.starts_with("---\nsummary: Our trip to Kotor, February 16 to 21\nstatus: active\ncolor: teal\nicon: plane\n---\n\n## Plan\n"));
        assert_eq!(body(&text), "## Plan\n");
        assert_eq!(with_body("No front\n", "New\n"), "New\n");
    }

    #[test]
    fn sets_a_field_in_place_or_adds_it() {
        let text = with_field(KOTOR, "status", "archived");
        assert_eq!(meta(&text).status, Status::Archived);
        assert!(text.contains("icon: plane\n---\n\n## New"));
        let text = with_field(KOTOR, "summary", "Kotor: the plan\n for us");
        assert_eq!(meta(&text).summary, "Kotor: the plan for us");
        assert!(text.contains("summary: \"Kotor: the plan for us\"\n"));
        let made = with_field("Body\n", "color", "red");
        assert_eq!((meta(&made).color.as_deref(), body(&made)), (Some("red"), "Body\n"));
    }

    #[test]
    fn a_new_file_reads_back() {
        let text = new_file("blue");
        assert_eq!(meta(&text), Meta { title: String::new(), summary: String::new(), status: Status::Active, color: Some("blue".into()), order: None, index: false, created: None, updated: None, source: None });
        assert_eq!(body(&text), "");
        assert_eq!(new_count(&text), 0);
    }

    #[test]
    fn new_waits_out_of_the_document_and_comes_back_on_a_save() {
        assert_eq!(new_items(KOTOR), [Logged { label: "Resort".into(), target: "2026-11-08.md#12:40".into(), ..Logged::default() }, Logged { label: "Bus pass".into(), target: "2026-11-09.md#08:00".into(), ..Logged::default() }]);
        assert_eq!(document(KOTOR), "## Where we stay\n\n- Two nights\n");
        let saved = with_document(KOTOR, "## Where we stay\n\n- Two nights in Kotor\n");
        assert_eq!(new_count(&saved), 2);
        assert!(saved.contains("- [Bus pass](../2026-11-09.md#08:00)\n\n## Where we stay\n\n- Two nights in Kotor\n"), "{saved}");
        // With nothing waiting, the document is the whole body.
        assert_eq!(document("---\n---\n\nIntro\n"), "Intro\n");
    }

    #[test]
    fn a_log_is_added_to_new_once_and_dismissed() {
        let fresh = new_file("teal");
        let one = with_new(&fresh, "Resort [near] Perast", "2026-11-08.md#12:40").unwrap();
        assert!(one.ends_with("---\n\n## New\n\n- [Resort near Perast](../2026-11-08.md#12:40)\n\n"), "{one}");
        assert_eq!(with_new(&one, "again", "2026-11-08.md#12:40"), None);
        let two = with_new(&one, "Bus pass", "2026-11-09.md#08:00").unwrap();
        assert_eq!(new_count(&two), 2);
        let doc = with_document(&two, "## Plan\n");
        let three = with_new(&doc, "Ferry", "2026-11-10.md#09:00").unwrap();
        assert_eq!(document(&three), "## Plan\n");
        assert_eq!(new_count(&three), 3);
        let fewer = without_new(&three, "2026-11-09.md#08:00").unwrap();
        assert_eq!(new_items(&fewer).iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Resort near Perast", "Ferry"]);
        assert_eq!(without_new(&fewer, "2026-11-09.md#08:00"), None);
        // The last one gone takes the heading with it.
        let none = without_new(&without_new(&fewer, "2026-11-08.md#12:40").unwrap(), "2026-11-10.md#09:00").unwrap();
        assert_eq!(body(&none), "## Plan\n");
        // Merged, the document linking it: not added again. Its point deleted: added.
        let merged = with_document(&fresh, "A resort ([Resort](../2026-11-08.md#12:40)).\n");
        assert_eq!(with_new(&merged, "Resort", "2026-11-08.md#12:40"), None);
        let deleted = with_document(&fresh, "Nothing left.\n");
        assert_eq!(new_count(&with_new(&deleted, "Resort", "2026-11-08.md#12:40").unwrap()), 1);
    }

    #[test]
    fn a_merged_log_comes_back_to_new_as_an_update_and_merges_into_its_place() {
        let fresh = new_file("teal");
        let merged = with_document(&fresh, "## Plan\n\nResort ([Resort booking](../2026-11-07.md#13:45)).\n");
        // Not merged yet, or in New already: no update.
        assert_eq!(with_update(&fresh, "x", "2026-11-07.md#13:45"), None);
        let updated = with_update(&merged, "ignored", "2026-11-07.md#13:45").unwrap();
        assert!(updated.contains("## New\n\n- [Resort booking](../2026-11-07.md#13:45) (updated)\n"), "{updated}");
        assert_eq!(new_items(&updated), [Logged { label: "Resort booking".into(), target: "2026-11-07.md#13:45".into(), updated: true, ..Logged::default() }]);
        assert_eq!(with_update(&updated, "x", "2026-11-07.md#13:45"), None);
        // Skipped: out of New, still linked.
        let skipped = without_new(&updated, "2026-11-07.md#13:45").unwrap();
        assert_eq!(skipped, merged);
        // Merged again: the document as the merge wrote it, nothing listed after it.
        let again = with_merged(&updated, "## Plan\n\nResort, two rooms ([booked](../2026-11-07.md#13:45)).\n", &new_items(&updated), &[]);
        assert_eq!(document(&again), "## Plan\n\nResort, two rooms ([booked](../2026-11-07.md#13:45)).\n");
    }

    #[test]
    fn a_merge_writes_no_list_of_its_logs() {
        let fresh = new_file("teal");
        let text = with_new(&fresh, "Resort", "2026-11-08.md#12:40").unwrap();
        let doc = "## Flights\n\nTPA to TIV ([Flights](../2026-11-07.md#13:52)), the Harbor ([Ostia hotel](../2026-11-07.md#13:45)).\n\nA resort ([Resort](../2026-11-08.md#12:40)).\n";
        let merged = with_merged(&text, doc, &new_items(&text), &[]);
        assert_eq!(body(&merged), doc);
        assert_eq!(cited(&merged), ["2026-11-07.md#13:52", "2026-11-07.md#13:45", "2026-11-08.md#12:40"]);
    }

    #[test]
    fn a_log_the_merge_left_out_waits_in_new_and_can_be_merged_anyway() {
        let fresh = new_file("teal");
        let text = with_new(&with_new(&fresh, "Resort", "2026-11-08.md#12:40").unwrap(), "Lunch", "2026-11-08.md#13:00").unwrap();
        let used = vec![new_items(&text)[0].clone()];
        let merged = with_merged(&text, "## Where we stay\n\nA resort ([Resort](../2026-11-08.md#12:40)).\n", &used, &["2026-11-08.md#13:00".to_owned()]);
        assert!(merged.contains("## New\n\n- [Lunch](../2026-11-08.md#13:00) (left out)\n"), "{merged}");
        assert_eq!(cited(&merged).len(), 1);
        assert!(new_items(&merged)[0].left_out);
        let forced = with_forced(&merged, "2026-11-08.md#13:00").unwrap();
        assert!(forced.contains("- [Lunch](../2026-11-08.md#13:00) (yours)\n"), "{forced}");
        assert!(new_items(&forced)[0].forced && !new_items(&forced)[0].left_out);
        assert_eq!(with_forced(&forced, "2026-11-08.md#13:00"), None);
        // Taken out instead: gone, its heading too.
        assert!(!without_log(&merged, "2026-11-08.md#13:00").unwrap().contains("## New"));
    }

    #[test]
    fn a_log_taken_out_leaves_new_and_the_documents_links() {
        let fresh = new_file("teal");
        let doc = "## Where we stay\n\nA resort ([booking](../2026-11-07.md#13:45)), then the Harbor ([flights](../2026-11-07.md#13:52)).\n";
        let text = with_new(&with_document(&fresh, doc), "Ferry", "2026-11-10.md#09:00").unwrap();
        let out = without_log(&text, "2026-11-07.md#13:45").unwrap();
        assert_eq!(document(&out), "## Where we stay\n\nA resort (booking), then the Harbor ([flights](../2026-11-07.md#13:52)).\n");
        assert_eq!(new_count(&out), 1);
        assert!(!linked_entries(&out).contains(&"2026-11-07.md#13:45".to_owned()));
        let out = without_log(&out, "2026-11-07.md#13:52").unwrap();
        assert_eq!(document(&out), "## Where we stay\n\nA resort (booking), then the Harbor (flights).\n");
        // Out of New, its heading too.
        let out = without_log(&out, "2026-11-10.md#09:00").unwrap();
        assert_eq!(body(&out), "## Where we stay\n\nA resort (booking), then the Harbor (flights).\n");
        assert_eq!(without_log(&out, "2026-11-10.md#09:00"), None);
    }

    #[test]
    fn a_merge_takes_its_logs_out_of_new_and_keeps_what_came_meanwhile() {
        let merged = new_items(KOTOR)[..1].to_vec();
        let text = with_merged(KOTOR, "## Where we stay\n\nA resort near Perast ([Resort](../2026-11-08.md#12:40)).\n\n## New\n\n- junk\n", &merged, &[]);
        assert_eq!(new_items(&text).iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Bus pass"]);
        assert!(text.contains("color: teal\nicon: plane\n---\n\n## New\n\n- [Bus pass](../2026-11-09.md#08:00)\n\n## Where we stay\n\nA resort"), "{text}");
        assert_eq!(document(&text), "## Where we stay\n\nA resort near Perast ([Resort](../2026-11-08.md#12:40)).\n");
        // Again with the other: New goes.
        let again = with_merged(&text, "## Where we stay\n\nA resort ([Resort](../2026-11-08.md#12:40)), by bus ([pass](../2026-11-09.md#08:00)).", &new_items(&text), &[]);
        assert_eq!(new_count(&again), 0);
        assert_eq!(cited(&again).len(), 2);
    }

    #[test]
    fn a_notes_threads() {
        assert_eq!(threads_path("Kotor trip"), "notes/Kotor trip/threads.md");
        assert_eq!(threads_of("notes/Kotor trip/threads.md"), Some("Kotor trip"));
        assert_eq!(threads_of("notes/Kotor trip/threads"), Some("Kotor trip"));
        assert_eq!(threads_of("notes/Kotor trip.md"), None);
        assert_eq!(threads_of("notes/Kotor trip/chat.md"), None);
        assert!(is_note_file("notes/Kotor trip/threads.md"));
        // From before the threads: still a note's file, so it syncs and its deletion does.
        assert!(is_note_file("notes/Kotor trip/chat.md") && is_note_file("notes/Kotor trip/memory.md"));
        assert!(!is_note_file("notes/Kotor trip/other.md") && !is_note_file("notes/.x/threads.md") && !is_note_file("notes/a/b/threads.md"));
    }

    #[test]
    fn every_linked_entry() {
        let doc = "## Stay\n\nA resort ([the plan](../2026-11-02.md#21:10)).\n";
        assert_eq!(linked_entries(KOTOR), ["2026-11-08.md#12:40", "2026-11-09.md#08:00"]);
        assert_eq!(linked_entries(&format!("{doc}Again [x](../2026-11-08.md#12:40), a day [d](../2026-11-03.md), the web [w](https://x.org), code `[c](../2026-11-04.md#09:00)`")), ["2026-11-02.md#21:10", "2026-11-08.md#12:40"]);
    }

    #[test]
    fn an_item_goes_where_it_stands_and_its_copy_stays() {
        // A line two sections have: the one named goes, by its place, not its words.
        let doc = "## Hall\n\n- Paint it\n- A lamp\n\n## Stairs\n\n- Paint it\n";
        let all = pieces(doc);
        assert_eq!(without_items(doc, &all[2..]), "## Hall\n\n- Paint it\n- A lamp\n");
        assert_eq!(without_items(doc, &all[..1]), "## Hall\n\n- A lamp\n\n## Stairs\n\n- Paint it\n");
        assert_eq!(without_items(doc, &[]), doc);
        assert_eq!(without_items(doc, &all), "");
    }

    #[test]
    fn a_logs_first_words_name_it() {
        assert_eq!(log_words("\n## Paint for the hall\nTwo tins.\n").as_deref(), Some("Paint for the hall"));
        assert_eq!(log_words("// what does `a tin` *cover*?").as_deref(), Some("what does a tin cover?"));
        assert_eq!(log_words("![the hall](attachments/2026-11-07/hall.jpg)\n").as_deref(), Some("the hall"));
        assert_eq!(log_words(&"word ".repeat(30)).map(|w| w.chars().count()), Some(59));
        assert_eq!(log_words(" \n\n"), None);
    }

    #[test]
    fn a_document_in_its_items_and_without_some() {
        let doc = "Intro line.\n\n## Notes\n\n- Split a note ([x](../2026-11-08.md#09:00))\n  with more under it\n- Reorder notes\n\n### Later\n\nmore\n\n## Phone\n\n- Quieter bar\n";
        let all = pieces(doc);
        let texts: Vec<(&str, &str)> = all.iter().map(|p| (p.heading(), p.text.as_str())).collect();
        assert_eq!(texts, [("", "Intro line."), ("## Notes", "- Split a note ([x](../2026-11-08.md#09:00))\n  with more under it"), ("## Notes", "- Reorder notes"), ("### Later", "more"), ("## Phone", "- Quieter bar")]);
        // One item out of a section; the section's last, and its heading goes.
        assert_eq!(without_pieces(doc, &[all[2].text.clone()]), "Intro line.\n\n## Notes\n\n- Split a note ([x](../2026-11-08.md#09:00))\n  with more under it\n\n### Later\n\nmore\n\n## Phone\n\n- Quieter bar\n");
        assert_eq!(without_pieces(doc, &[all[4].text.clone()]), "Intro line.\n\n## Notes\n\n- Split a note ([x](../2026-11-08.md#09:00))\n  with more under it\n- Reorder notes\n\n### Later\n\nmore\n");
        let every: Vec<String> = all.iter().map(|p| p.text.clone()).collect();
        assert_eq!(without_pieces(doc, &every), "");
        // A line each section has: only the copies named go, the last ones.
        let labels = "## Priya\n\n- Fast.\n\n**Next**\n\n## Diego\n\n- Kind.\n\n**Next**\n";
        assert_eq!(copies(labels, "**Next**"), 2);
        assert_eq!(without_last_pieces(labels, &[("**Next**".into(), 1)]), "## Priya\n\n- Fast.\n\n**Next**\n\n## Diego\n\n- Kind.\n");
        assert_eq!(without_last_pieces(labels, &[("**Next**".into(), 0)]), labels);
        assert_eq!(grouped(&[all[1].clone(), all[4].clone(), all[2].clone()]), "## Notes\n\n- Split a note ([x](../2026-11-08.md#09:00))\n  with more under it\n- Reorder notes\n\n## Phone\n\n- Quieter bar\n");
        // A document that is one checklist, no heading: an item each.
        let list = "- [x] **A bug**: it crashes\n- [ ] **An idea**: a watch app\n- [ ] **Another bug**\n";
        assert_eq!(pieces(list).len(), 3);
        assert_eq!(without_pieces(list, &["- [ ] **An idea**: a watch app".into()]), "- [x] **A bug**: it crashes\n- [ ] **Another bug**\n");
        assert!(pieces("").is_empty());
    }

    #[test]
    fn items_join_their_headings_where_the_other_document_has_them() {
        let kotor = "## Bookings\n\n- Kotor hotel\n- Ostia hotel\n\n## Ideas not placed yet\n\n### Weather and packing\n\n- Ostia is mild\n\n## May 29\n\n- Nothing yet\n";
        let all = pieces(kotor);
        assert_eq!(all[2].path, ["## Ideas not placed yet", "### Weather and packing"]);
        // Into an empty document: the full path of headings.
        let first = with_pieces("", &[all[1].clone(), all[2].clone()]);
        assert_eq!(first, "## Bookings\n\n- Ostia hotel\n\n## Ideas not placed yet\n\n### Weather and packing\n\n- Ostia is mild\n");
        // A second move: under the headings there already, one Bookings.
        let flight = Piece { path: vec!["## Bookings".into()], text: "- Flight, May 30".into(), lines: (0, 0) };
        let day = all[3].clone();
        let second = with_pieces(&first, &[flight, day]);
        assert_eq!(second, "## Bookings\n\n- Ostia hotel\n- Flight, May 30\n\n## Ideas not placed yet\n\n### Weather and packing\n\n- Ostia is mild\n\n## May 29\n\n- Nothing yet\n");
        // A paragraph above the first heading goes there.
        let intro = Piece { path: vec![], text: "Ostia, May 28 to 30.".into(), lines: (0, 0) };
        assert!(with_pieces(&second, &[intro]).starts_with("Ostia, May 28 to 30.\n\n## Bookings\n"));
    }

    #[test]
    fn names_and_paths() {
        assert_eq!(name_of("notes/Kotor trip.md"), Some("Kotor trip"));
        assert_eq!(name_of("notes/.hidden.md"), None);
        assert_eq!(name_of("notes/Kotor trip/chat.md"), None);
        assert_eq!(name_of("reminders/Kotor.md"), None);
        assert!(!is_name(" padded") && !is_name("a/b") && !is_name("what?") && is_name("Origami 4.5"));
    }

    #[test]
    fn a_title_from_the_first_words() {
        assert_eq!(title_from("Our family trip to Kotor and Nikko, February 16 to 21"), "Our family trip to Kotor and Nikko");
        assert_eq!(title_from("What's in Origami 4.5?"), "What's in Origami 4.5");
        assert_eq!(title_from("///"), "Note");
    }

    #[test]
    fn colours_in_turn() {
        assert_eq!(next_color(&[]), "blue");
        assert_eq!(next_color(&[Some("blue".into()), None]), "green");
    }

    #[test]
    fn a_drafted_change_adds_no_links_to_logs() {
        let old = "## Stay\n\n- A resort. [Booking](../2026-11-07.md#13:52)\n";
        let new = "## Stay\n\n- A resort. [Booking](../2026-11-07.md#13:52)\n- Dinner at the hotel. [Dinner](../2026-11-07.md#20:15) [Menu](https://example.com)\n";
        assert_eq!(without_new_links(old, new, None), "## Stay\n\n- A resort. [Booking](../2026-11-07.md#13:52)\n- Dinner at the hotel. Dinner [Menu](https://example.com)\n");
        // The log it was asked in is its citation, and stays.
        assert_eq!(without_new_links(old, new, Some("2026-11-07.md#20:15")), new);
    }

    #[test]
    fn a_change_drafted_from_a_log_cites_it_on_its_last_changed_line_of_prose() {
        let target = "2026-12-03.md#01:01";
        let old = "Counts as of 2026-11-29.\n\n| Shelf   | Count |\n|---|---:|\n| ABC | $10,000.00 |\n\nThe ABC shelf has no label.\n";
        let new = "Counts as of 2026-11-29.\n\n| Shelf   | Count |\n|---|---:|\n| ABC | $10,000.00 |\n| Fundwise | $250,000.00 |\n\nThe ABC shelf has no label.\n\nThe Fundwise shelf is in the [Old] 500 Books Room.\n";
        let cited = cite_change(old, new, target, "[My Reading shelves](notes/Reading%20shelves.md) One more to add, the Fundwise");
        // Not on the table's row: on the paragraph, its words without brackets.
        assert!(cited.contains("| Fundwise | $250,000.00 |\n"));
        assert!(cited.ends_with("500 Books Room. ([My Reading shelves One more to add, the](../2026-12-03.md#01:01))\n"), "{cited}");
        // Cited by the model already, or nothing changed: as it is.
        let by_model = format!("{}See [the log](../{target}).\n", new);
        assert_eq!(cite_change(old, &by_model, target, "x"), by_model);
        assert_eq!(cite_change(old, old, target, "x"), old);
        // Only a table's rows changed: nowhere to cite it.
        let rows = "Counts as of 2026-11-29.\n\n| Shelf   | Count |\n|---|---:|\n| ABC | $50,000.00 |\n\nThe ABC shelf has no label.\n";
        assert_eq!(cite_change(old, rows, target, "x"), rows);
    }

    #[test]
    fn a_notes_times_are_stamped_when_made_and_when_its_document_changes() {
        // Made: both days.
        let made = stamped(None, &new_file("teal"), "2026-11-03");
        assert_eq!(made, "---\nstatus: active\ncolor: teal\ncreated: 2026-11-03\nupdated: 2026-11-03\n---\n");
        let m = meta(&made);
        assert_eq!((m.created.as_deref(), m.updated.as_deref()), (Some("2026-11-03"), Some("2026-11-03")));
        // An import keeps the dates it brings.
        let old = with_field(&with_field(&new_file("teal"), CREATED, "2019-04-01"), UPDATED_ON, "2020-01-02");
        assert_eq!(stamped(None, &old, "2026-11-03"), old);
        // The document changed, on a later day: `updated` alone moves.
        let written = with_document(&made, "## Stay\n\n- The resort.\n");
        let after = stamped(Some(&made), &written, "2026-11-05");
        let m = meta(&after);
        assert_eq!((m.created.as_deref(), m.updated.as_deref()), (Some("2026-11-03"), Some("2026-11-05")));
        assert_eq!(document(&after), "## Stay\n\n- The resort.\n");
        // The same day again: nothing is written anew.
        let more = with_document(&after, "## Stay\n\n- The resort, booked.\n");
        assert_eq!(stamped(Some(&after), &more, "2026-11-05"), more);
        // What isn't the document doesn't count: a log in New, the summary,
        // the title, the colour.
        let new = with_new(&after, "Resort", "2026-11-08.md#12:40").unwrap();
        assert_eq!(stamped(Some(&after), &new, "2026-11-09"), new);
        let summed = with_summary(&after, "Our Kotor stay: the resort and the dinners booked.").unwrap();
        assert_eq!(stamped(Some(&after), &summed, "2026-11-09"), summed);
        let titled = with_field(&after, "title", "Kotor");
        assert_eq!(stamped(Some(&after), &titled, "2026-11-09"), titled);
        // A file from before the times gets `updated` at its next change, and no `created`.
        let plain = "---\nstatus: active\n---\n\nOld.\n";
        let m = meta(&stamped(Some(plain), "---\nstatus: active\n---\n\nOld, and new.\n", "2026-11-09"));
        assert_eq!((m.created, m.updated.as_deref()), (None, Some("2026-11-09")));
        // An index has neither; a line that isn't a date is read as none.
        let index = "---\nkind: index\n---\n\n- [Kotor](Kotor.md)\n";
        assert_eq!(stamped(None, index, "2026-11-09"), index);
        assert_eq!(meta("---\nupdated: soon\ncreated: 2026-13-40\n---\n").updated, None);
        assert_eq!(meta("---\nupdated: soon\ncreated: 2026-13-40\n---\n").created, None);
    }

    #[test]
    fn a_note_from_before_the_times_takes_them_from_its_history() {
        let v = |day: &str, doc: &str| (day.to_owned(), format!("---\nstatus: active\n---\n\n{doc}"));
        let now = "---\nstatus: active\n---\n\nB.\n";
        // Made on the 1st, its document last changed on the 5th: a summary or
        // New changed on the 9th doesn't count.
        let history = [v("2026-11-01", ""), v("2026-11-03", "A.\n"), v("2026-11-05", "B.\n"), v("2026-11-09", "> What it holds.\n\nB.\n")];
        let filled = with_times_from(now, &history).unwrap();
        assert_eq!(filled, "---\nstatus: active\ncreated: 2026-11-01\nupdated: 2026-11-05\n---\n\nB.\n");
        // Never changed: both the first day.
        assert_eq!(meta(&with_times_from(now, &[v("2026-11-01", "B.\n")]).unwrap()).updated.as_deref(), Some("2026-11-01"));
        // Nothing to do: both there, an index, no history.
        assert_eq!(with_times_from(&filled, &history), None);
        assert_eq!(with_times_from("---\nkind: index\n---\n", &history), None);
        assert_eq!(with_times_from(now, &[]), None);
        // One there already stays.
        let half = "---\nupdated: 2026-11-18\n---\n\nB.\n";
        assert_eq!(with_times_from(half, &history).unwrap(), "---\nupdated: 2026-11-18\ncreated: 2026-11-01\n---\n\nB.\n");
    }

    #[test]
    fn links_a_model_copied_from_a_day_point_from_notes() {
        let doc = "- Gap. [the bug](2026-11-18.md#18:27)\n  ![shot](attachments/2026-11-18/a%20b.jpg)\n- [Kept](../2026-11-17.md#09:00), [web](https://x.com/2026-11-18.md), [note](Kotor.md), ![old](./attachments/x.png)\n";
        assert_eq!(
            links_from_notes(doc),
            "- Gap. [the bug](../2026-11-18.md#18:27)\n  ![shot](../attachments/2026-11-18/a%20b.jpg)\n- [Kept](../2026-11-17.md#09:00), [web](https://x.com/2026-11-18.md), [note](Kotor.md), ![old](../attachments/x.png)\n"
        );
    }

    #[test]
    fn two_versions_agree_on_the_later_update_and_the_earlier_making() {
        let a = "---\ncreated: 2026-11-03\nupdated: 2026-11-05\n---\n\nA.\n";
        let b = "---\ncreated: 2026-11-02\nupdated: 2026-11-07\n---\n\nB.\n";
        let (k, o) = merge_times(a, b);
        assert_eq!(k, "---\ncreated: 2026-11-02\nupdated: 2026-11-07\n---\n\nA.\n");
        assert_eq!(o, b);
        // One side without the line is left to the line merge.
        let bare = "---\nstatus: active\n---\n\nA.\n";
        assert_eq!(merge_times(bare, b), (bare.to_owned(), b.to_owned()));
    }
}
