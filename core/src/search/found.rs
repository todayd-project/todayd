//! Search results as the app shows them: each hit with its title, the words
//! around its first match, and where its matches are in the day file, all
//! read from the day files (the index holds no text). Only the results asked
//! for are read, each day file once.

use std::{borrow::Cow, collections::HashMap, fs, ops::Range, path::Path};

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::{Hit, Kind, query::Query};
use crate::{
    daylog::{DayLog, split_heading},
    journal::parse_date,
};

/// About how many characters of text a snippet shows.
const SNIPPET_CHARS: usize = 160;
/// How many characters come before the first match when the snippet can't
/// start at the beginning of the text.
const BEFORE_MATCH: usize = 40;
/// The lines a snippet is made from: this many before the first match and
/// after it (the match's own line included).
const SNIPPET_LINES_BEFORE: usize = 2;
const SNIPPET_LINES_AFTER: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub date: String,
    /// The day in words: `Today`, `Yesterday`, `Mon, Oct 26` (this year) or
    /// `Mon, Oct 26, 2025`.
    pub day: String,
    pub kind: Kind,
    /// An entry's time as its marker writes it, a section's title (its
    /// heading, else its id); empty for a day's free text.
    pub title: String,
    /// The words around the first match, in pieces, the matches marked.
    pub snippet: Vec<Piece>,
    /// The line (from 1) where the entry or section starts in the file: its
    /// marker line, or the first line for a day's free text.
    pub line: usize,
    /// Which of the day's entries or sections it is, for `matches`.
    pub ordinal: u64,
    /// It has only some of the words searched for.
    pub partial: bool,
    /// Found by meaning only: it has none of the words, nothing to highlight.
    pub related: bool,
    /// The first image of mine in it, its path in the journal: shown with
    /// the result when searching images (`Only::Images`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// How many later results were the same section saying the same but
    /// for its numbers, on other days, and are left out for this one
    /// (`one_of_each`); left out of the JSON when none.
    #[serde(skip_serializing_if = "is_zero")]
    pub alike: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub text: String,
    pub hit: bool,
}

/// A match on one line of the file. Columns count UTF-16 code units, as
/// the editor does, from the start of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Span {
    pub line: usize,
    pub from: usize,
    pub to: usize,
}

/// The hits as results, in their order. A hit whose entry or section is no
/// longer in its file (changed since it was indexed) is left out.
pub fn show(root: &Path, hits: &[Hit], query: &Query, today: &str) -> Vec<Found> {
    let mut days: HashMap<&str, Option<DayLog>> = HashMap::new();
    hits.iter()
        .filter_map(|hit| {
            let log = days
                .entry(hit.date.as_str())
                .or_insert_with(|| fs::read(root.join(format!("{}.md", hit.date))).ok().map(|b| DayLog::parse(&String::from_utf8_lossy(&b))))
                .as_ref()?;
            let part = Part::find(log, hit.kind, hit.ordinal)?;
            Some(Found {
                date: hit.date.clone(),
                day: day_in_words(&hit.date, today),
                kind: hit.kind,
                snippet: part.snippet(query),
                ordinal: hit.ordinal,
                partial: hit.partial,
                related: false,
                image: None,
                alike: 0,
                line: part.line,
                title: part.title,
            })
        })
        .collect()
}

/// A result in its day as the editor has it now: where it starts and
/// where `query` matches in it, to scroll to and highlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Located {
    /// The line (from 1) it starts on, as `Found::line`.
    pub line: usize,
    pub matches: Vec<Span>,
}

/// Finds a result (a day's entry, section or free text, as `Found` gives
/// them) in the day's `text`; `None` if it isn't there any more.
pub fn locate(text: &str, kind: Kind, ordinal: u64, query: &Query) -> Option<Located> {
    let log = DayLog::parse(text);
    Part::find(&log, kind, ordinal).map(|part| Located { line: part.line, matches: part.matches(query) })
}

/// An entry, a section or a day's free text, as found in its day file.
struct Part<'a> {
    title: String,
    /// The line its marker is on (the first line, for free text).
    line: usize,
    /// The line `text` starts on.
    text_line: usize,
    /// An entry's text runs on through its replies, with their marker lines
    /// left blank, so their words are found and lines keep their numbers.
    text: Cow<'a, str>,
    /// A section's heading line, kept out of the snippet unless the match is
    /// only there.
    heading: &'a str,
}

impl<'a> Part<'a> {
    fn find(log: &'a DayLog, kind: Kind, ordinal: u64) -> Option<Self> {
        let lines = |s: &str| s.matches('\n').count();
        let ordinal = ordinal as usize;
        let mut line = 1 + lines(&log.preamble);
        match kind {
            Kind::Preamble => Some(Part { title: String::new(), line: 1, text_line: 1, text: Cow::Borrowed(&log.preamble), heading: "" }),
            Kind::Section => {
                line += log.sections[..ordinal.min(log.sections.len())].iter().map(|s| 1 + lines(&s.body)).sum::<usize>();
                let section = log.sections.get(ordinal)?;
                let (heading, _) = split_heading(&section.body);
                let title = heading.trim().trim_start_matches('#').trim();
                Some(Part {
                    title: if title.is_empty() { section.fields.id.clone() } else { title.to_owned() },
                    line,
                    text_line: line + 1,
                    text: Cow::Borrowed(&section.body),
                    heading: if heading.is_empty() { "" } else { heading.trim_end() },
                })
            }
            Kind::Entry => {
                line += log.sections.iter().map(|s| 1 + lines(&s.body)).sum::<usize>();
                line += log.entries[..ordinal.min(log.entries.len())].iter().map(|e| 1 + lines(&e.text())).sum::<usize>();
                let entry = log.entries.get(ordinal)?;
                let mut text = entry.body.clone();
                for reply in &entry.replies {
                    // The marker's line break stays: a blank line in its place.
                    text.push_str(&reply.marker[reply.marker.trim_end_matches(['\r', '\n']).len()..]);
                    text.push_str(&reply.body);
                }
                Some(Part { title: entry.created.clone(), line, text_line: line + 1, text: Cow::Owned(text), heading: "" })
            }
            Kind::File => None,
        }
    }

    fn matches(&self, query: &Query) -> Vec<Span> {
        let mut spans = Vec::new();
        for (i, line) in self.text.split('\n').enumerate() {
            let line_text = line.strip_suffix('\r').unwrap_or(line);
            for m in query.find(line_text) {
                spans.push(Span { line: self.text_line + i, from: utf16_len(&line_text[..m.start]), to: utf16_len(&line_text[..m.end]) });
            }
        }
        spans
    }

    /// The snippet, from the few lines around where the query's words
    /// come closest together (`Query::nearest`: the first match, for one
    /// word) below a section's heading (the heading itself if the match is
    /// only there), and in those lines from there: "basalt granite" shows
    /// the line that says so, not an earlier one with "basalt" alone.
    fn snippet(&self, query: &Query) -> Vec<Piece> {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let below = if self.heading.is_empty() { 0 } else { 1 };
        let body = lines[..below.min(lines.len())].iter().map(|line| line.len() + 1).sum::<usize>().min(self.text.len());
        let first = query.nearest(&self.text[body..]).map(|near| below + self.text[body..body + near.at].matches('\n').count());
        let (from, to) = match first {
            Some(i) => (i.saturating_sub(SNIPPET_LINES_BEFORE).max(below), i + SNIPPET_LINES_AFTER),
            // In the heading only, or nowhere (the file changed).
            None => (0, SNIPPET_LINES_AFTER),
        };
        let to = to.min(lines.len());
        let text = plain(&lines[from.min(to)..to].join("\n"));
        let rest = |range: &[&str]| range.iter().any(|line| !line.trim().is_empty());
        let found = query.find(&text);
        // The whole written word the run starts in.
        let near = query.nearest(&text).map_or(0, |near| found.iter().find(|m| m.end > near.at).map_or(near.at, |m| m.start.min(near.at)));
        pieces(&text, &found, near, from > below && rest(&lines[below..from]), rest(&lines[to..]))
    }
}

/// Where `query` matches in `text` (a note's document as its page has
/// it, TOP-7), its lines from 1.
pub fn spans(text: &str, query: &Query) -> Vec<Span> {
    Part { title: String::new(), line: 1, text_line: 1, text: Cow::Borrowed(text), heading: "" }.matches(query)
}

/// The snippet of `text` as a day's section's is made: from the lines
/// around the first match, below its first line when that is a heading
/// (`heading`), unless the match is only there.
pub(super) fn snippet_of(text: &str, heading: bool, query: &Query) -> Vec<Piece> {
    Part { title: String::new(), line: 1, text_line: 1, text: Cow::Borrowed(text), heading: if heading { "#" } else { "" } }.snippet(query)
}

/// Markdown as one line of plain words: line breaks and runs of spaces as
/// one space, and the marks that start a line (headings, quotes, list
/// items, checkboxes) and the doubled ones for bold, strikethrough and code
/// left out.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let text = text.replace("**", "").replace("__", "").replace("~~", "").replace('`', "");
    for line in text.lines() {
        let mut line = line.trim();
        loop {
            let before = line;
            for mark in ["#", ">", "- [ ]", "- [x]", "- [X]", "* ", "- ", "+ "] {
                line = line.strip_prefix(mark).unwrap_or(line).trim_start();
            }
            if line == before {
                break;
            }
        }
        for word in line.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
    }
    out
}

/// About `SNIPPET_CHARS` of `text`, from its start if the match to show
/// (at byte `first`) is near enough, else from shortly before it; cut at
/// spaces, with `…` where it was cut.
fn pieces(text: &str, found: &[Range<usize>], first: usize, cut_before: bool, cut_after: bool) -> Vec<Piece> {
    let char_at = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let mut start = 0;
    if text[..first].chars().count() + BEFORE_MATCH > SNIPPET_CHARS {
        start = char_at(text[..first].chars().count() - BEFORE_MATCH);
        // To the next word, if one starts before the match.
        if let Some(space) = text[start..first].find(' ') {
            start += space + 1;
        }
    }
    let mut end = char_at(text[..start].chars().count() + SNIPPET_CHARS);
    if end < text.len()
        && let Some(space) = text[start..end].rfind(' ').filter(|&i| start + i > first)
    {
        end = start + space;
    }
    let mut pieces = Vec::new();
    let mut push = |text: &str, hit: bool| match pieces.last_mut() {
        Some(Piece { text: last, hit: was }) if *was == hit => last.push_str(text),
        _ if !text.is_empty() => pieces.push(Piece { text: text.to_owned(), hit }),
        _ => {}
    };
    if start > 0 || cut_before {
        push("…", false);
    }
    let mut at = start;
    for m in found.iter().filter(|m| m.end > start && m.start < end) {
        let (from, to) = (m.start.max(start), m.end.min(end));
        push(&text[at..from], false);
        push(&text[from..to], true);
        at = to;
    }
    push(&text[at..end], false);
    if end < text.len() || cut_after {
        push("…", false);
    }
    pieces
}

/// One kind of thing a search is limited to, picked over the results (the
/// developer, 2026-11-08: one at a time, as Keep's types; none is all).
/// Links and images are entries holding one in my own posts: the entry or
/// my replies, not the agent's (its answers cite the web).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Only {
    Days,
    Notes,
    Reminders,
    /// The rows of the weeks' plans (docs/areas/plan.md).
    Plan,
    Links,
    Images,
    /// The articles kept from the web (epic `reader.md`): a kind of their
    /// own, a stranger's writing apart from mine.
    Articles,
}

impl Only {
    /// Whether day results are shown.
    pub fn days(only: Option<Only>) -> bool {
        !matches!(only, Some(Only::Notes | Only::Reminders | Only::Plan | Only::Articles))
    }

    /// Whether the articles' results are shown: all, or them alone.
    pub fn articles(only: Option<Only>) -> bool {
        matches!(only, None | Some(Only::Articles))
    }

    /// Whether notes' or reminders' results are shown: all, or that one.
    pub fn notes(only: Option<Only>) -> bool {
        matches!(only, None | Some(Only::Notes))
    }

    pub fn reminders(only: Option<Only>) -> bool {
        matches!(only, None | Some(Only::Reminders))
    }

    pub fn plan(only: Option<Only>) -> bool {
        matches!(only, None | Some(Only::Plan))
    }

    /// Whether the day results are entries holding something (`Links`,
    /// `Images`), filtered from more hits than are shown.
    pub fn holds(only: Option<Only>) -> bool {
        matches!(only, Some(Only::Links | Only::Images))
    }
}

/// My own text in an entry: its body and my replies.
fn mine(entry: &crate::daylog::Entry) -> String {
    let mut text = entry.body.clone();
    for reply in entry.replies.iter().filter(|r| crate::requests::author(&r.rest).is_none()) {
        text.push('\n');
        text.push_str(&reply.body);
    }
    text
}

/// Whether `text` holds a web link.
fn has_link(text: &str) -> bool {
    text.contains("https://") || text.contains("http://")
}

/// The path of the first image link in `text` (`![alt](attachments/…)`) to
/// a file in the journal.
fn first_image(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(at) = rest.find("![") {
        rest = &rest[at + 2..];
        let Some(close) = rest.find("](") else { break };
        let after = &rest[close + 2..];
        let Some(end) = after.find(')') else { break };
        let path = after[..end].trim().trim_start_matches('<').trim_end_matches('>');
        if !path.is_empty() && !path.contains("://") {
            return Some(path.replace("%20", " "));
        }
        rest = after;
    }
    None
}

/// What of `only` (`Links`, `Images`) `entry` holds: `Some` with the image's
/// path for an image, or empty for a link; `None` if it holds none.
fn held(entry: &crate::daylog::Entry, only: Only) -> Option<Option<String>> {
    let text = mine(entry);
    match only {
        Only::Links => has_link(&text).then_some(None),
        Only::Images => first_image(&text).map(Some),
        _ => Some(None),
    }
}

/// `found` with a section that says the same on many days shown once: the
/// first of them as ranked, counting the rest (`Found::alike`). The same
/// is the same title and the same words shown, their digits apart, so a
/// day's date or a price in them doesn't tell two apart (the developer's
/// search of 2026-12-11: a section a template wrote every day, "Written at
/// 22:00 for 2026-11-01. A good day starts with a plan…", was most of the
/// list; docs/epics/search-answers.md, ASK-3). Entries are never folded:
/// each is something written once.
pub fn one_of_each(found: Vec<Found>) -> Vec<Found> {
    let key = |f: &Found| {
        let words: String = f.snippet.iter().flat_map(|p| p.text.chars()).filter(|c| !c.is_ascii_digit()).collect();
        (f.title.clone(), f.partial, f.related, words)
    };
    let mut first: HashMap<(String, bool, bool, String), usize> = HashMap::new();
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        if f.kind != Kind::Section {
            kept.push(f);
            continue;
        }
        match first.get(&key(&f)) {
            Some(&at) => kept[at].alike += 1,
            None => {
                first.insert(key(&f), kept.len());
                kept.push(f);
            }
        }
    }
    kept
}

/// `found` limited to entries holding `only` (`Links`, `Images`), an image
/// result given its image; up to `limit`. Other kinds keep `found` as it is.
pub fn holding(root: &Path, found: Vec<Found>, only: Option<Only>, limit: usize) -> Vec<Found> {
    let Some(only) = only.filter(|_| Only::holds(only)) else { return one_of_each(found) };
    let mut days: HashMap<String, Option<DayLog>> = HashMap::new();
    found
        .into_iter()
        .filter_map(|mut f| {
            if f.kind != Kind::Entry {
                return None;
            }
            let log = days
                .entry(f.date.clone())
                .or_insert_with(|| fs::read(root.join(format!("{}.md", f.date))).ok().map(|b| DayLog::parse(&String::from_utf8_lossy(&b))))
                .as_ref()?;
            f.image = held(log.entries.get(f.ordinal as usize)?, only)?;
            Some(f)
        })
        .take(limit)
        .collect()
}

/// The latest entries holding `only` (`Links`, `Images`), newest first, up
/// to `limit`: what the search shows with nothing typed and that type
/// picked, so Images is a way to browse my photos. Days are read newest
/// first until `limit` are found.
pub fn latest(root: &Path, only: Only, today: &str, limit: usize) -> Vec<Found> {
    let Ok(days) = crate::journal::Journal::open(root).and_then(|j| j.days()) else { return Vec::new() };
    let query = Query::parse("");
    let mut out = Vec::new();
    for day in days {
        let Ok(bytes) = fs::read(root.join(format!("{}.md", day.date))) else { continue };
        let log = DayLog::parse(&String::from_utf8_lossy(&bytes));
        for (i, entry) in log.entries.iter().enumerate().rev() {
            let Some(image) = held(entry, only) else { continue };
            let Some(part) = Part::find(&log, Kind::Entry, i as u64) else { continue };
            out.push(Found {
                date: day.date.clone(),
                day: day_in_words(&day.date, today),
                kind: Kind::Entry,
                snippet: part.snippet(&query),
                ordinal: i as u64,
                partial: false,
                related: false,
                image,
                alike: 0,
                line: part.line,
                title: part.title,
            });
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn day_in_words(date: &str, today: &str) -> String {
    let (Ok(day), Ok(now)) = (parse_date(date), parse_date(today)) else { return date.to_owned() };
    match (now - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if day.year() == now.year() => day.format("%a, %b %-d").to_string(),
        _ => day.format("%a, %b %-d, %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(pieces: &[Piece]) -> String {
        pieces.iter().map(|p| if p.hit { format!("[{}]", p.text) } else { p.text.clone() }).collect()
    }

    const DAY: &str = "\
Free text before the sections.
<!-- section markets plugin=stocks -->
## Markets
S&P 500 up.
<!-- section notes -->
## Notes
- [ ] Call the **plumber**
<!-- entry 09:12 -->
Dentist moved to Friday.

<!-- entry 14:30 -->
회의에서 이야기를 했다.
dentist again
";

    fn hit(kind: Kind, ordinal: u64) -> Hit {
        Hit { date: "2026-10-26".into(), kind, label: String::new(), ordinal, score: 1.0, partial: false }
    }

    struct Shown {
        found: Found,
        matches: Vec<Span>,
    }

    fn show_one(kind: Kind, ordinal: u64, query: &str) -> Shown {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("2026-10-26.md"), DAY).unwrap();
        let query = Query::parse(query);
        let found = show(dir.path(), &[hit(kind, ordinal)], &query, "2026-10-27").remove(0);
        let located = locate(DAY, found.kind, found.ordinal, &query).unwrap();
        assert_eq!(located.line, found.line);
        Shown { matches: located.matches, found }
    }

    #[test]
    fn entries_and_sections_are_found_in_their_file() {
        let Shown { found, matches } = show_one(Kind::Entry, 1, "dentist");
        assert_eq!((found.title.as_str(), found.line, found.day.as_str()), ("14:30", 11, "Yesterday"));
        assert_eq!(matches, [Span { line: 13, from: 0, to: 7 }]);
        assert_eq!(text_of(&found.snippet), "회의에서 이야기를 했다. [dentist] again");

        let Shown { matches, .. } = show_one(Kind::Entry, 1, "회의");
        assert_eq!(matches, [Span { line: 12, from: 0, to: 4 }]);

        let Shown { found, matches } = show_one(Kind::Section, 1, "plum");
        assert_eq!((found.title.as_str(), found.line), ("Notes", 5));
        assert_eq!(matches, [Span { line: 7, from: 17, to: 24 }]);
        assert_eq!(text_of(&found.snippet), "Call the [plumber]");

        // A match only in the heading shows the heading.
        let Shown { found, matches } = show_one(Kind::Section, 0, "markets");
        assert_eq!(text_of(&found.snippet), "[Markets] S&P 500 up.");
        assert_eq!(matches, [Span { line: 3, from: 3, to: 10 }]);

        let Shown { found, .. } = show_one(Kind::Preamble, 0, "free");
        assert_eq!((found.title.as_str(), found.line), ("", 1));
    }

    #[test]
    fn a_hit_no_longer_in_its_file_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("2026-10-26.md"), DAY).unwrap();
        let hits = [hit(Kind::Entry, 5), hit(Kind::Section, 9), Hit { date: "2026-10-01".into(), ..hit(Kind::Entry, 0) }];
        assert!(show(dir.path(), &hits, &Query::parse("x"), "2026-10-27").is_empty());
    }

    #[test]
    fn a_long_text_shows_the_part_with_the_match() {
        let text = format!("{} needle {}", "word ".repeat(100), "after ".repeat(100));
        let found = Query::parse("needle").find(&text);
        let snippet = text_of(&pieces(&text, &found, found[0].start, false, false));
        assert!(snippet.starts_with("…word"), "{snippet}");
        assert!(snippet.contains("[needle] after"), "{snippet}");
        assert!(snippet.ends_with("after…"), "{snippet}");
        assert!(snippet.chars().count() <= SNIPPET_CHARS + 4, "{snippet}");
        // Near the start: from the start.
        let text = "needle in a short text";
        assert_eq!(text_of(&pieces(text, &Query::parse("needle").find(text), 0, false, false)), "[needle] in a short text");
    }

    #[test]
    fn a_snippet_shows_where_the_words_stand_together() {
        // An earlier line has one of the words, and so does the start of the long line that has both.
        let long = format!("Basalt {}and then Basalt Granite came out.", "filler ".repeat(60));
        let text = format!("## Rocks\n\nBasalt was the fast one.\n\nMore on that.\n\nAnd more.\n\n{long}\n");
        let snippet = text_of(&snippet_of(&text, true, &Query::parse("basalt granite")));
        assert!(snippet.contains("and then [Basalt] [Granite] came out."), "{snippet}");
        assert!(snippet.starts_with('…') && !snippet.contains("fast one"), "{snippet}");
        // One word: the first match, as before.
        assert_eq!(text_of(&snippet_of(&text, true, &Query::parse("fast"))), "Basalt was the [fast] one. More on that.…");
    }

    #[test]
    fn a_snippet_comes_from_the_lines_around_the_match() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        let body = lines.join("\n").replace("line 10", "line 10 needle");
        fs::write(dir.path().join("2026-10-26.md"), format!("<!-- entry 09:00 -->\n{body}\n")).unwrap();
        let found = show(dir.path(), &[hit(Kind::Entry, 0)], &Query::parse("needle"), "2026-10-27").remove(0);
        assert_eq!(text_of(&found.snippet), "…line 8 line 9 line 10 [needle] line 11 line 12 line 13…");
    }

    #[test]
    fn columns_count_utf16_as_the_editor_does() {
        let text = "<!-- entry 09:00 -->\r\n😀 café dentist\r\n";
        let located = locate(text, Kind::Entry, 0, &Query::parse("dentist")).unwrap();
        assert_eq!(located, Located { line: 1, matches: vec![Span { line: 2, from: 8, to: 15 }] });
        assert_eq!(locate(text, Kind::Entry, 1, &Query::parse("dentist")), None);
    }

    #[test]
    fn days_in_words() {
        assert_eq!(day_in_words("2026-10-27", "2026-10-27"), "Today");
        assert_eq!(day_in_words("2026-03-14", "2026-10-27"), "Sat, Mar 14");
        assert_eq!(day_in_words("2025-03-14", "2026-10-27"), "Fri, Mar 14, 2025");
    }

    #[test]
    fn links_and_images_are_entries_holding_one_of_mine() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("2026-11-07.md"), "<!-- entry 09:00 -->\nA photo ![cat](attachments/2026-11-07/cat%20one.jpg)\n").unwrap();
        let day = "<!-- entry 10:00 -->\nhttps://x.com/a/status/1\n<!-- entry 11:00 -->\nplain words\n<!-- reply 11:05 by a1 \"Salai\" -->\nsee https://example.com\n<!-- entry 12:00 -->\nno link\n<!-- reply 12:01 -->\nmine: http://a.org ![x](attachments/2026-11-08/x.png)\n";
        fs::write(dir.path().join("2026-11-08.md"), day).unwrap();
        let links: Vec<String> = latest(dir.path(), Only::Links, "2026-11-08", 10).into_iter().map(|f| format!("{} {}", f.date, f.title)).collect();
        // The agent's link in 11:00's thread doesn't count; mine in a reply does.
        assert_eq!(links, ["2026-11-08 12:00", "2026-11-08 10:00"]);
        let images: Vec<(String, Option<String>)> = latest(dir.path(), Only::Images, "2026-11-08", 10).into_iter().map(|f| (f.title, f.image)).collect();
        assert_eq!(images, [("12:00".to_owned(), Some("attachments/2026-11-08/x.png".to_owned())), ("09:00".to_owned(), Some("attachments/2026-11-07/cat one.jpg".to_owned()))]);
        assert_eq!(latest(dir.path(), Only::Links, "2026-11-08", 1).len(), 1);
        // A search's results, limited to them.
        let all = latest(dir.path(), Only::Links, "2026-11-08", 10);
        let only_images = holding(dir.path(), all.clone(), Some(Only::Images), 10);
        assert_eq!(only_images.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["12:00"]);
        assert_eq!(holding(dir.path(), all.clone(), None, 10), all);
    }

    #[test]
    fn a_section_saying_the_same_day_after_day_is_one_result_with_a_count() {
        let found = |date: &str, kind: Kind, title: &str, text: &str, partial: bool| Found {
            date: date.into(),
            day: date.into(),
            kind,
            title: title.into(),
            snippet: vec![Piece { text: text.into(), hit: false }],
            line: 1,
            ordinal: 0,
            partial,
            related: false,
            image: None,
            alike: 0,
        };
        let demo = |date: &str| found(date, Kind::Section, "Streaming demo", &format!("Written at 22:00 for {date}. A good day starts with a plan."), true);
        let all = vec![
            found("2026-12-11", Kind::Entry, "22:31", "what time does Josephine come?", false),
            demo("2026-11-01"),
            found("2026-11-12", Kind::Entry, "07:59", "remind me in 2 weeks", true),
            demo("2026-10-29"),
            // The same title saying something else, and the same words in an entry: each its own.
            found("2026-10-28", Kind::Section, "Streaming demo", "Nothing was written.", true),
            found("2026-10-27", Kind::Entry, "08:50", "Written at 08:50 for 2026-10-27. A good day starts with a plan.", true),
            found("2026-10-26", Kind::Entry, "08:50", "Written at 08:50 for 2026-10-27. A good day starts with a plan.", true),
            demo("2026-10-25"),
        ];
        let shown = holding(Path::new("/nowhere"), all, None, 10);
        assert_eq!(
            shown.iter().map(|f| (f.date.as_str(), f.alike)).collect::<Vec<_>>(),
            [("2026-12-11", 0), ("2026-11-01", 2), ("2026-11-12", 0), ("2026-10-28", 0), ("2026-10-27", 0), ("2026-10-26", 0)]
        );
        // The count is left out of what the app is given when there is none.
        let json = serde_json::to_value(&shown).unwrap();
        assert_eq!(json[1]["alike"], 2);
        assert!(json[0].get("alike").is_none());
    }
}
