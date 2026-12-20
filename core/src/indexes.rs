//! Note indexes (docs/areas/indexes.md): how many notes are
//! organized. An index is a file in `notes/` with `kind: index` whose body
//! is links to its neighbours, each to a note or another index:
//!
//! ```markdown
//! ---
//! kind: index
//! ---
//!
//! ## This winter
//!
//! - [Kyoto trip](Kyoto%20trip.md) book by December
//! - [Trips](Trips.md)
//! ```
//!
//! A row is a line with a link to a file in `notes/`: the line's first
//! such link, whatever else the line holds. Every other line is mine and
//! kept. The order of the rows is the order of their lines. The top index,
//! `notes/index.md`, is what the Notes pane draws first.
//!
//! Only these links are stored. Where a file is filed, what nothing leads
//! to (Unsorted) and what waits below an index are worked out from them
//! (`pane`), each time.
//!
//! Pure text here; the files are read and written in journal.rs.

use std::collections::{BTreeMap, BTreeSet};

/// The top index's name: `notes/index.md`. No note can take it.
pub const TOP: &str = "index";

/// A new index's file: its front matter and no rows.
pub fn new_file() -> String {
    crate::notes::with_field("---\n---\n", "kind", "index")
}

/// The file in `notes/` that link `target`, written in an index, names:
/// `Kyoto%20trip.md` (the file beside it, what the app writes), or
/// `../notes/Kyoto%20trip.md` and `notes/Kyoto%20trip.md`; an anchor is
/// passed over. `None` for anything else (a day, the web, a folder down).
pub fn name_of(target: &str) -> Option<String> {
    let target = target.trim();
    let target = target.strip_prefix('<').and_then(|t| t.strip_suffix('>')).unwrap_or(target);
    let path = target.split('#').next().unwrap_or(target);
    if path.contains("://") || path.starts_with("mailto:") {
        return None;
    }
    let path = decoded(path)?;
    let path = path.strip_prefix("./").unwrap_or(&path);
    let file = path.strip_prefix("../notes/").or_else(|| path.strip_prefix("notes/")).unwrap_or(path);
    let name = file.strip_suffix(".md")?;
    crate::notes::is_name(name).then(|| name.to_owned())
}

/// `text` with its `%XX` read as the bytes they stand for; `None` when
/// that isn't text.
fn decoded(text: &str) -> Option<String> {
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

/// File `name` as a link's target from inside `notes/`: `Kyoto%20trip.md`.
pub fn href(name: &str) -> String {
    let mut href = String::new();
    for c in name.chars() {
        match c {
            ' ' => href.push_str("%20"),
            '(' => href.push_str("%28"),
            ')' => href.push_str("%29"),
            '%' => href.push_str("%25"),
            '#' => href.push_str("%23"),
            c => href.push(c),
        }
    }
    href + ".md"
}

/// The targets of the markdown links on `line`, in order.
fn targets(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let end = if after.starts_with('<') { after.find('>').and_then(|gt| after[gt..].find(')').map(|p| gt + p)) } else { after.find(')') };
        let Some(end) = end else { break };
        found.push(&after[..end]);
        rest = &after[end + 1..];
    }
    found
}

/// The file `line` is a row for: its first link to a file in `notes/`.
pub fn linked(line: &str) -> Option<String> {
    targets(line).into_iter().find_map(name_of)
}

/// Whether `line` holds a link at all.
fn has_link(line: &str) -> bool {
    !targets(line).is_empty()
}

/// The body's lines, each with the file it is a row for; the same file
/// linked again is no row (one row, at the first).
fn lines(text: &str) -> Vec<(&str, Option<String>)> {
    let mut seen = BTreeSet::new();
    crate::notes::body(text).split_inclusive('\n').map(|line| (line, linked(line).filter(|name| seen.insert(name.clone())))).collect()
}

/// The files index `text` links, in order, each once.
pub fn rows(text: &str) -> Vec<String> {
    lines(text).into_iter().filter_map(|(_, name)| name).collect()
}

/// How many of `text`'s lines hold a link and give no row among `drawn`
/// (the rows whose files are there): a link to something else, to a file
/// that is gone, or to one linked above already.
pub fn unread(text: &str, drawn: &[String]) -> usize {
    lines(text).into_iter().filter(|(line, name)| has_link(line) && !name.as_ref().is_some_and(|n| drawn.contains(n))).count()
}

/// A row's line for file `name`, shown as `title`.
fn row_line(name: &str, title: &str) -> String {
    format!("- [{}]({})\n", title.replace(['[', ']'], ""), href(name))
}

/// Index `text` with a row for `name` (shown as `title`) at its end;
/// `None` if it has one already.
pub fn with_row(text: &str, name: &str, title: &str) -> Option<String> {
    if rows(text).iter().any(|n| n == name) {
        return None;
    }
    let mut out = text.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    // A blank line after the front matter, as a note's file has.
    if crate::notes::body(&out).is_empty() && !crate::notes::split(&out).0.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(&row_line(name, title));
    Some(out)
}

/// Index `text` without its lines linking `name`, the ones after its row
/// that link it again too; `None` if it has none. Every other line stays.
pub fn without_row(text: &str, name: &str) -> Option<String> {
    let (front, _) = crate::notes::split(text);
    let body = &text[front.len()..];
    let kept: String = body.split_inclusive('\n').filter(|line| linked(line).as_deref() != Some(name)).collect();
    (kept.len() != body.len()).then(|| format!("{front}{kept}"))
}

/// Index `text` with its rows in `order` (the same files, each once): the
/// rows' lines change places among the lines rows are on, so a heading or
/// a line of mine between them stays where it is. `None` when `order`
/// isn't the rows it has, or is how they stand.
pub fn reordered(text: &str, order: &[String]) -> Option<String> {
    let now = rows(text);
    let (mut a, mut b) = (now.clone(), order.to_vec());
    a.sort();
    b.sort();
    if a != b || now == order {
        return None;
    }
    let (front, _) = crate::notes::split(text);
    let lead = &text[..text.len() - crate::notes::body(text).len()];
    debug_assert!(lead.starts_with(front));
    let all = lines(text);
    let line_of: BTreeMap<&str, &str> = all.iter().filter_map(|(line, name)| name.as_deref().map(|n| (n, *line))).collect();
    let mut next = order.iter();
    let mut out = lead.to_owned();
    for (line, name) in &all {
        let line = match name {
            Some(_) => line_of[next.next().expect("as many rows").as_str()],
            None => line,
        };
        out.push_str(line);
        // The file's last line, moved up, needs its line break.
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}

/// A file of `notes/` as the pane's reckoning takes it.
#[derive(Debug, Clone)]
pub struct File {
    pub name: String,
    pub title: String,
    /// An index's rows whose files are there, in order; `None` for a note.
    pub rows: Option<Vec<String>>,
    /// An archived note: no row anywhere but the Archived fold.
    pub archived: bool,
    /// The day of the oldest log waiting in its New, for a note that has some.
    pub waiting: Option<String>,
}

/// An index as the pane draws it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Index {
    pub name: String,
    pub title: String,
    /// The files it links that are there, in order (the archived among them, which the pane doesn't draw).
    pub rows: Vec<String>,
    /// How many notes below it, at any depth, have logs waiting in New; each counted once.
    pub waiting: usize,
    /// The day of the oldest log waiting below it.
    pub oldest: Option<String>,
    /// Lines that hold a link and give no row (`unread`).
    pub unread: usize,
    /// A sync left changes to its file to accept or reject.
    pub review: bool,
}

/// What the Notes pane draws beyond the notes themselves.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Pane {
    /// Every index, the top one (`TOP`) among them when its file is there.
    pub indexes: Vec<Index>,
    /// What a walk from the top index doesn't reach, by title: an unreached
    /// index is here and what it links is under it, not beside it.
    pub unsorted: Vec<String>,
    /// A note's links to other notes (epic links, LINK-8), each once, from
    /// the link index: the graph draws them beside the indexes' rows. Not
    /// an index's (those are its `rows`), nor to or from an archived note.
    pub links: Vec<NoteEdge>,
}

/// One note linking another (`Pane::links`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct NoteEdge {
    pub from: String,
    pub to: String,
}

/// Everything reached from `from` by following rows, `from` included, each
/// file once: a loop is walked once.
fn reach(from: &[&str], rows_of: &BTreeMap<&str, &Vec<String>>, reached: &mut BTreeSet<String>) {
    let mut todo: Vec<&str> = from.to_vec();
    while let Some(name) = todo.pop() {
        if !reached.insert(name.to_owned()) {
            continue;
        }
        if let Some(rows) = rows_of.get(name) {
            todo.extend(rows.iter().map(String::as_str));
        }
    }
}

/// The pane's indexes and Unsorted, from every file of `notes/`.
pub fn pane(files: &[File]) -> Pane {
    let rows_of: BTreeMap<&str, &Vec<String>> = files.iter().filter_map(|f| f.rows.as_ref().map(|r| (f.name.as_str(), r))).collect();
    let by_name: BTreeMap<&str, &File> = files.iter().map(|f| (f.name.as_str(), f)).collect();

    let indexes = files
        .iter()
        .filter_map(|f| {
            let rows = f.rows.clone()?;
            let mut below = BTreeSet::new();
            reach(&[f.name.as_str()], &rows_of, &mut below);
            let waiting: Vec<&String> = below.iter().filter_map(|n| by_name.get(n.as_str())).filter(|t| !t.archived).filter_map(|t| t.waiting.as_ref()).collect();
            Some(Index { name: f.name.clone(), title: f.title.clone(), rows, waiting: waiting.len(), oldest: waiting.into_iter().min().cloned(), unread: 0, review: false })
        })
        .collect();

    let mut reached = BTreeSet::new();
    reach(&[TOP], &rows_of, &mut reached);
    let lost = |reached: &BTreeSet<String>| -> Vec<&File> { files.iter().filter(|f| f.name != TOP && !f.archived && !reached.contains(&f.name)).collect() };
    // First what no unreached index links: an index among them takes what
    // it links under it. What is left then only links itself in a loop.
    let unreached = lost(&reached);
    let mut unsorted: Vec<&File> = unreached.iter().copied().filter(|f| !unreached.iter().any(|i| i.name != f.name && i.rows.as_ref().is_some_and(|r| r.contains(&f.name)))).collect();
    let roots: Vec<&str> = unsorted.iter().map(|f| f.name.as_str()).collect();
    reach(&roots, &rows_of, &mut reached);
    // Indexes alone: a note left is under one of them.
    unsorted.extend(lost(&reached).into_iter().filter(|f| f.rows.is_some()));
    unsorted.sort_by_key(|f| (f.title.to_lowercase(), f.name.clone()));
    Pane { indexes, unsorted: unsorted.into_iter().map(|f| f.name.clone()).collect(), links: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRAVEL: &str = "---\nkind: index\n---\n\n## This winter\n\n- [Kyoto trip](Kyoto%20trip.md) book by December\nSee [the map](https://example.com) and [Trips](Trips.md)\n\nA line of mine.\n- [Kyoto again](../notes/Kyoto%20trip.md)\n- [A day](../2026-11-08.md#12:40)\n- [Gone](Gone.md)\n";

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_link_names_a_file_beside_the_index() {
        assert_eq!(name_of("Kyoto%20trip.md").as_deref(), Some("Kyoto trip"));
        assert_eq!(name_of("../notes/Kyoto%20trip.md").as_deref(), Some("Kyoto trip"));
        assert_eq!(name_of("notes/Kyoto%20trip.md").as_deref(), Some("Kyoto trip"));
        assert_eq!(name_of("<Kyoto trip.md>").as_deref(), Some("Kyoto trip"));
        assert_eq!(name_of("./Trips.md#top").as_deref(), Some("Trips"));
        assert_eq!(name_of("%EC%8B%9D%EB%8B%B9.md").as_deref(), Some("식당"));
        // A day, the web, a file a folder down, a file that isn't markdown.
        for other in ["../2026-11-08.md#12:40", "https://example.com/a.md", "Kyoto%20trip/chat.md", "Kyoto.txt", "", "%FF.md"] {
            assert_eq!(name_of(other), None, "{other}");
        }
        assert_eq!(href("Feature ideas (old) #2"), "Feature%20ideas%20%28old%29%20%232.md");
        assert_eq!(name_of(&href("Feature ideas (old) #2")).as_deref(), Some("Feature ideas (old) #2"));
    }

    #[test]
    fn a_row_is_a_lines_first_link_to_a_notes_file_once() {
        // Words after a link, a link after another, the same file again, a day, a file that may be gone.
        assert_eq!(rows(TRAVEL), names(&["Kyoto trip", "Trips", "Gone"]));
        assert_eq!(rows("Just text\n"), names(&[]));
        // Two lines link something else or again, and one a file that isn't there.
        assert_eq!(unread(TRAVEL, &names(&["Kyoto trip", "Trips"])), 3);
        assert_eq!(unread("---\nkind: index\n---\n\n## Mine\n\n- [Trips](Trips.md)\ntext\n", &names(&["Trips"])), 0);
    }

    #[test]
    fn a_row_is_added_at_the_end_and_taken_out_with_nothing_else_changed() {
        assert_eq!(with_row(&new_file(), "Kyoto trip", "Kyoto [trip]").unwrap(), "---\nkind: index\n---\n\n- [Kyoto trip](Kyoto%20trip.md)\n");
        assert_eq!(with_row("", "A", "A").unwrap(), "- [A](A.md)\n");
        assert_eq!(with_row("- [A](A.md)", "B", "Bee").unwrap(), "- [A](A.md)\n- [Bee](B.md)\n");
        assert_eq!(with_row(TRAVEL, "Trips", "Trips"), None);
        let added = with_row(TRAVEL, "Osaka", "Osaka").unwrap();
        assert_eq!(added, format!("{TRAVEL}- [Osaka](Osaka.md)\n"));

        // Both its lines go; the heading, my line and the others stay.
        let out = without_row(TRAVEL, "Kyoto trip").unwrap();
        assert_eq!(out, "---\nkind: index\n---\n\n## This winter\n\nSee [the map](https://example.com) and [Trips](Trips.md)\n\nA line of mine.\n- [A day](../2026-11-08.md#12:40)\n- [Gone](Gone.md)\n");
        assert_eq!(without_row(TRAVEL, "Osaka"), None);
    }

    #[test]
    fn rows_change_places_and_the_other_lines_stay() {
        let text = "---\nkind: index\n---\n\n## Now\n\n- [A](A.md) mine\n- [B](B.md)\n\n## Later\n\ntext\n- [C](C.md)";
        let out = reordered(text, &names(&["C", "A", "B"])).unwrap();
        assert_eq!(out, "---\nkind: index\n---\n\n## Now\n\n- [C](C.md)\n- [A](A.md) mine\n\n## Later\n\ntext\n- [B](B.md)");
        assert_eq!(rows(&out), names(&["C", "A", "B"]));
        // As it stands, or not its rows: nothing.
        assert_eq!(reordered(text, &names(&["A", "B", "C"])), None);
        assert_eq!(reordered(text, &names(&["A", "B"])), None);
        assert_eq!(reordered(text, &names(&["A", "B", "D"])), None);
        // A file linked twice keeps its second line where it was.
        let twice = "- [A](A.md)\n- [B](B.md)\n- [A again](A.md)\n";
        assert_eq!(reordered(twice, &names(&["B", "A"])).unwrap(), "- [B](B.md)\n- [A](A.md)\n- [A again](A.md)\n");
    }

    fn note(name: &str) -> File {
        File { name: name.into(), title: name.into(), rows: None, archived: false, waiting: None }
    }

    fn index(name: &str, rows: &[&str]) -> File {
        File { rows: Some(names(rows)), ..note(name) }
    }

    fn waiting(name: &str, day: &str) -> File {
        File { waiting: Some(day.into()), ..note(name) }
    }

    #[test]
    fn unsorted_is_what_the_top_index_does_not_reach() {
        // No top index: every note, by title; an archived one is in its fold.
        let files = [note("b"), note("A"), File { archived: true, ..note("old") }];
        assert_eq!(pane(&files).unsorted, names(&["A", "b"]));

        let files = [
            index(TOP, &["Travel", "Solo"]),
            index("Travel", &["Kyoto", "Trips"]),
            index("Trips", &["Osaka", "Travel"]),
            note("Kyoto"),
            note("Osaka"),
            note("Solo"),
            note("Loose"),
            // Linked by an index nothing leads to: under it, not beside it.
            index("Shelf", &["Shelved"]),
            note("Shelved"),
            // Two that only link each other, and one that links itself: all show.
            index("Ping", &["Pong", "Held"]),
            index("Pong", &["Ping"]),
            note("Held"),
            index("Self", &["Self"]),
        ];
        let pane = pane(&files);
        assert_eq!(pane.unsorted, names(&["Loose", "Ping", "Pong", "Self", "Shelf"]));
        assert!(!pane.indexes.iter().any(|i| i.review || i.unread > 0));
    }

    #[test]
    fn an_index_counts_the_notes_waiting_below_it_once() {
        let files = [
            index(TOP, &["Travel", "Work"]),
            // Kyoto is in both, Trips links back up.
            index("Travel", &["Kyoto", "Trips"]),
            index("Trips", &["Kyoto", "Osaka", "Travel"]),
            index("Work", &["Plain", "Shelved"]),
            waiting("Kyoto", "2026-11-12"),
            waiting("Osaka", "2026-11-03"),
            note("Plain"),
            File { archived: true, ..waiting("Shelved", "2026-10-01") },
        ];
        let pane = pane(&files);
        let of = |name: &str| pane.indexes.iter().find(|i| i.name == name).map(|i| (i.waiting, i.oldest.clone())).unwrap();
        assert_eq!(of(TOP), (2, Some("2026-11-03".into())));
        assert_eq!(of("Travel"), (2, Some("2026-11-03".into())));
        assert_eq!(of("Trips"), (2, Some("2026-11-03".into())));
        assert_eq!(of("Work"), (0, None));
        assert!(pane.unsorted.is_empty());
    }
}
