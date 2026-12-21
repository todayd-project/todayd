//! Search beyond the days (docs/epics/done/topics.md, TOP-7): my notes'
//! documents, a heading's section as one result, and my reminders, one
//! line each. Shown over the days' results, notes first.
//!
//! They aren't in the index, which stays one of days, kept up by their
//! stamps. The reminders, the facts and the articles are read and matched
//! at each search (small files, a few ms). The notes' words are kept in
//! memory from one search to the next (`Shelf`), a note read again when
//! its file changed: read and matched whole at each search they took
//! seconds once there were a few hundred. A result has every word of the
//! query, matched as the index matches (`Term::matches`).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::SystemTime,
};

use chrono::NaiveDateTime;
use serde::Serialize;

use std::collections::{HashMap, HashSet};

use super::{Piece, found::snippet_of, meaning::NoteHit, query::Query, words};
use crate::{articles, indexes, memory, reminders, notes};

/// A section of a note's document, or the note itself (its title and summary), found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteFound {
    pub note: String,
    /// What it shows: its title, or its name (WF-2).
    pub title: String,
    pub color: Option<String>,
    pub archived: bool,
    /// The section's heading, without its `#`s; empty for the text above
    /// the first heading, or the note itself (its title and summary).
    pub heading: String,
    /// The line (from 1) the section starts on in the document as the
    /// note's page has it (`notes::document`); 0 for the note itself.
    pub line: usize,
    pub snippet: Vec<Piece>,
    /// Found by meaning only (the pod's search, TOP-7): no words to mark.
    pub related: bool,
    /// What the whole note holds (TC-7), shown beside a section of it.
    pub summary: String,
}

/// An article found (epic `reader.md`): one row an article, however many
/// of its passages have the words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ArticleFound {
    /// Its file's name: what the reader opens.
    pub article: String,
    pub title: String,
    pub site: String,
    pub minutes: usize,
    /// Whether I have read it.
    pub read: bool,
    /// The words around the match, in the passage with the most of them;
    /// its opening words when it is listed with nothing asked.
    pub snippet: Vec<Piece>,
}

/// A reminder found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReminderFound {
    pub list: String,
    /// Its bullet line as written, to find it in the list.
    pub line: String,
    pub done: bool,
    /// Its time in words (`Tomorrow 9:00`); empty without one.
    pub label: String,
    pub snippet: Vec<Piece>,
}

/// How many of `query`'s words `text` has every one of: `None` if it lacks
/// one, else the number of words of `text` that match.
fn score(query: &Query, text: &str) -> Option<usize> {
    let words: Vec<String> = words::split(text).into_iter().map(|t| t.text).collect();
    if !query.terms.iter().all(|term| words.iter().any(|w| term.matches(w))) {
        return None;
    }
    Some(words.iter().filter(|w| query.terms.iter().any(|t| t.matches(w))).count())
}

/// `score` over all of a search's texts, each different word matched
/// once: they say the same words over and over, and a match is a stem and
/// a typo's distance worked out for each of the query's words.
struct Matcher<'q> {
    query: &'q Query,
    /// For each word met, which of the query's words it matches: a bit each.
    seen: HashMap<String, u64>,
}

impl<'q> Matcher<'q> {
    fn new(query: &'q Query) -> Self {
        Self { query, seen: HashMap::new() }
    }

    /// Whether the query's words fit a bit each: a longer query (none is
    /// typed) is matched word by word, as `score` does.
    fn fits(&self) -> bool {
        self.query.terms.len() <= 64
    }

    /// Which of the query's words `text` has, and how many of its own match one.
    fn tally(&mut self, text: &str) -> (u64, usize) {
        let (mut had, mut count) = (0, 0);
        for token in words::split(text) {
            let bits = match self.seen.get(&token.text) {
                Some(&bits) => bits,
                None => {
                    let bits = self.query.terms.iter().enumerate().filter(|(_, term)| term.matches(&token.text)).fold(0, |bits, (i, _)| bits | 1u64 << i);
                    self.seen.insert(token.text, bits);
                    bits
                }
            };
            had |= bits;
            count += usize::from(bits != 0);
        }
        (had, count)
    }

    /// Every one of the query's words, a bit each.
    fn every(&self) -> u64 {
        u64::MAX >> (64 - self.query.terms.len())
    }

    /// How many of the query's words `text` has.
    fn terms_in(&mut self, text: &str) -> usize {
        if !self.fits() {
            return self.query.terms.iter().filter(|term| words::split(text).iter().any(|w| term.matches(&w.text))).count();
        }
        self.tally(text).0.count_ones() as usize
    }

    /// `score`.
    fn score(&mut self, text: &str) -> Option<usize> {
        if !self.fits() {
            return score(self.query, text);
        }
        let (had, count) = self.tally(text);
        (had == self.every()).then_some(count)
    }
}

/// A note as a search reads it, kept from one search to the next.
struct Kept {
    /// Its file's time and size when it was read: read again when either differs.
    stamp: (Option<SystemTime>, u64),
    meta: notes::Meta,
    /// An index's rows: the files it links.
    rows: Vec<String>,
    /// Its title's words, and those of its title and summary: what the
    /// note itself is found by.
    title: Vec<u32>,
    top: Vec<u32>,
    sections: Vec<Section>,
}

/// A section of a note's document, links as their words (`sections`,
/// `without_links`): where it starts, its heading, and its words in order,
/// the first `first` of them its first line's.
struct Section {
    line: usize,
    heading: String,
    first: usize,
    words: Vec<u32>,
}

/// A journal's notes as searches read them: each note's words, a number
/// for each different word (a word said a thousand times is matched once a
/// search, and takes four bytes each time). Kept for as long as the
/// program runs; the files stay what is true, looked at before every
/// search (`refresh`). Four bytes a word: about the size of the notes'
/// own text.
#[derive(Default)]
struct Shelf {
    ids: HashMap<String, u32>,
    words: Vec<String>,
    /// Each word's English stem, if it has one (`query::stem`).
    stems: Vec<Option<String>>,
    notes: HashMap<String, Kept>,
}

/// Each journal's shelf, by its folder.
static SHELVES: LazyLock<Mutex<HashMap<PathBuf, Shelf>>> = LazyLock::new(Mutex::default);

impl Shelf {
    /// The words of `text`, in order, as their numbers.
    fn ids_of(&mut self, text: &str) -> Vec<u32> {
        let mut out = Vec::new();
        for token in words::split(text) {
            let id = match self.ids.get(&token.text) {
                Some(&id) => id,
                None => {
                    let id = self.words.len() as u32;
                    self.stems.push(super::query::stem(&token.text));
                    self.words.push(token.text.clone());
                    self.ids.insert(token.text, id);
                    id
                }
            };
            out.push(id);
        }
        out
    }

    /// Brings the shelf in step with `notes/` in `root`: a file that is
    /// new or changed (its time or its size) is read, one that is gone is
    /// forgotten, the rest are left as they were read.
    fn refresh(&mut self, root: &Path) {
        let mut there: HashSet<String> = HashSet::new();
        for item in fs::read_dir(root.join(notes::FOLDER)).into_iter().flatten().flatten() {
            let (Ok(file), Ok(about)) = (item.file_name().into_string(), item.metadata()) else { continue };
            let Some(name) = file.strip_suffix(".md").filter(|n| about.is_file() && notes::is_name(n)) else { continue };
            let stamp = (about.modified().ok(), about.len());
            if self.notes.get(name).is_none_or(|kept| kept.stamp != stamp || stamp.0.is_none()) {
                let Ok(text) = fs::read_to_string(item.path()) else { continue };
                let kept = self.keep(name, &text, stamp);
                self.notes.insert(name.to_owned(), kept);
            }
            there.insert(name.to_owned());
        }
        self.notes.retain(|name, _| there.contains(name));
    }

    fn keep(&mut self, name: &str, text: &str, stamp: (Option<SystemTime>, u64)) -> Kept {
        let meta = notes::meta(text);
        let title = notes::title_of(name, &meta).to_owned();
        // An index is found by the pane's filter, not here: it has no document.
        if meta.index {
            return Kept { stamp, rows: indexes::rows(text), title: self.ids_of(&title), top: Vec::new(), sections: Vec::new(), meta };
        }
        let mut kept = Vec::new();
        for (line, section) in sections(&notes::document(text)) {
            let section = without_links(section);
            let first = words::split(section.lines().next().unwrap_or_default()).len();
            kept.push(Section { line, heading: heading_of(&section), first, words: self.ids_of(&section) });
        }
        Kept { stamp, rows: Vec::new(), title: self.ids_of(&title), top: self.ids_of(&top_of(&title, &meta.summary)), sections: kept, meta }
    }

    /// For each note (by name), the indexes it is filed under, and the
    /// indexes those are filed under: what else a note is found by, their
    /// titles. Not the top index, whose name says nothing. Each index
    /// once, so indexes that link each other end.
    fn filed_under(&self) -> HashMap<&str, Vec<&str>> {
        let mut over: HashMap<&str, Vec<&str>> = HashMap::new();
        for (name, kept) in &self.notes {
            if !kept.meta.index || name == indexes::TOP {
                continue;
            }
            for row in &kept.rows {
                if let Some((filed, _)) = self.notes.get_key_value(row) {
                    over.entry(filed).or_default().push(name);
                }
            }
        }
        let mut out = HashMap::new();
        for name in self.notes.keys() {
            let (mut seen, mut next, mut all) = (HashSet::new(), vec![name.as_str()], Vec::new());
            while let Some(at) = next.pop() {
                for &index in over.get(at).into_iter().flatten() {
                    if index != name && seen.insert(index) {
                        all.push(index);
                        next.push(index);
                    }
                }
            }
            if !all.is_empty() {
                out.insert(name.as_str(), all);
            }
        }
        out
    }
}

/// What a note itself is found by: its title as a heading, over its summary.
fn top_of(title: &str, summary: &str) -> String {
    format!("# {title}\n{summary}")
}

/// Which of a query's words a text has, a bit each, and how many of the
/// text's words match one.
struct Had {
    bits: Vec<u64>,
    count: usize,
}

impl Had {
    fn any(&self) -> bool {
        self.count > 0
    }
}

/// A query matched against a shelf's words: each different word once.
struct Shelved<'a> {
    query: &'a Query,
    words: &'a [String],
    stems: &'a [Option<String>],
    /// How many `u64`s hold a bit for each of the query's words.
    blocks: usize,
    /// For each of the shelf's words once met, its bits.
    bits: Vec<u64>,
    met: Vec<bool>,
}

impl<'a> Shelved<'a> {
    fn new(query: &'a Query, shelf: &'a Shelf) -> Self {
        let (words, stems) = (&shelf.words[..], &shelf.stems[..]);
        let blocks = query.terms.len().div_ceil(64).max(1);
        Self { query, words, stems, blocks, bits: vec![0; words.len() * blocks], met: vec![false; words.len()] }
    }

    fn bits_of(&mut self, id: u32) -> &[u64] {
        let (id, at) = (id as usize, id as usize * self.blocks);
        if !self.met[id] {
            self.met[id] = true;
            for (i, _) in self.query.terms.iter().enumerate().filter(|(_, term)| term.matches_stemmed(&self.words[id], self.stems[id].as_deref())) {
                self.bits[at + i / 64] |= 1 << (i % 64);
            }
        }
        &self.bits[at..at + self.blocks]
    }

    fn had(&mut self, ids: &[u32]) -> Had {
        let mut had = Had { bits: vec![0; self.blocks], count: 0 };
        for &id in ids {
            let mut any = false;
            for (all, &bits) in had.bits.iter_mut().zip(self.bits_of(id)) {
                *all |= bits;
                any |= bits != 0;
            }
            had.count += usize::from(any);
        }
        had
    }

    /// Whether `bits` are every one of the query's words.
    fn every(&self, bits: &[u64]) -> bool {
        self.query.terms.iter().enumerate().all(|(i, _)| bits[i / 64] & 1 << (i % 64) != 0)
    }

    /// `score`: how many of the words match, if every word of the query is among them.
    fn score(&mut self, ids: &[u32]) -> Option<usize> {
        let had = self.had(ids);
        self.every(&had.bits).then_some(had.count)
    }

    /// `score`, for a text filed under others (a note's section under its
    /// title, a note under its indexes): a word the text lacks may be in
    /// the titles over it (`above`: the words of the query they have), as
    /// long as one of the query's words is in the text itself, so "Lisbon
    /// budget" finds the Budget section of a note filed under Lisbon and
    /// "Lisbon" alone doesn't list every section there. With the number of
    /// matches in the text, whether a word was taken from above.
    fn score_under(&mut self, ids: &[u32], above: &[u64]) -> Option<(usize, bool)> {
        let had = self.had(ids);
        if self.every(&had.bits) {
            return Some((had.count, false));
        }
        let with: Vec<u64> = had.bits.iter().zip(above).map(|(a, b)| a | b).collect();
        (had.any() && self.every(&with)).then_some((had.count, true))
    }

    /// `Query::together`: the query's words next to each other in the text.
    fn together(&mut self, ids: &[u32]) -> bool {
        if self.query.terms.len() < 2 {
            return false;
        }
        let mut matched = Vec::new();
        for (place, &id) in ids.iter().enumerate() {
            let which = self.bits_of(id)[0];
            if which != 0 {
                matched.push((place, 0, which));
            }
        }
        self.query.nearest_of(&matched).is_some_and(|near| near.held == self.query.terms.len() && near.span <= self.query.terms.len())
    }
}

/// `text` with its links as their words: `[the plan](../2026-11-02.md#21:10)`
/// reads `the plan`, an image its alt text; so a snippet shows no address.
pub fn without_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let words = &after[..close];
            let target = &after[close + 2..];
            (!words.contains(['[', '\n'])).then_some(())?;
            let end = target.find(')').filter(|&e| !target[..e].contains(['\n', ' ']))?;
            Some((words, close + 2 + end + 1))
        });
        match link {
            Some((words, len)) => {
                out.push_str(rest[..open].strip_suffix('!').unwrap_or(&rest[..open]));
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

/// A note's document in sections: each heading's line to the next
/// heading, and the text above the first; with the line each starts on.
/// Its summary at its top is left out, found as the note itself (TC-8).
fn sections(doc: &str) -> Vec<(usize, &str)> {
    let lead = notes::split_lead(doc).0;
    let mut out = Vec::new();
    let (mut start, mut start_line, mut at) = (lead.len(), lead.lines().count() + 1, 0);
    for (i, line) in doc.split_inclusive('\n').enumerate() {
        if at < lead.len() {
            at += line.len();
            continue;
        }
        if line.starts_with('#') && at > start {
            out.push((start_line, &doc[start..at]));
            (start, start_line) = (at, i + 1);
        }
        at += line.len();
    }
    if at > start {
        out.push((start_line, &doc[start..at]));
    }
    out.retain(|(_, text)| !text.trim().is_empty());
    out
}

/// The section of note file `text` a result's `line` names, as its
/// document has it, links and all (the agent's search reads it whole).
pub fn section_text(text: &str, line: usize) -> String {
    if line == 0 {
        return notes::meta(text).summary;
    }
    let doc = notes::document(text);
    sections(&doc).into_iter().find(|(l, _)| *l == line).map(|(_, s)| s.trim().to_owned()).unwrap_or_default()
}

/// What of note `name` (its file's `text`) is embedded for search by
/// meaning: its title and summary at line 0 (TC-7), then each section of its
/// document as `notes` searches it, under the note's name, which says
/// what a section like "## Budget" is about. As (line, heading, text).
pub fn note_units(name: &str, text: &str) -> Vec<(usize, String, String)> {
    let meta = notes::meta(text);
    // An index has no document of its own to find.
    if meta.index {
        return Vec::new();
    }
    let name = notes::title_of(name, &meta);
    let mut units = vec![(0, String::new(), format!("# {name}\n{}", meta.summary).trim().to_owned())];
    for (line, section) in sections(&notes::document(text)) {
        let section = without_links(section);
        units.push((line, heading_of(&section), format!("# {name}\n{}", section.trim())));
    }
    units
}

/// A section's heading, without its `#`s; empty for the text above the
/// first heading.
fn heading_of(section: &str) -> String {
    let first = section.lines().next().unwrap_or_default();
    if first.starts_with('#') { first.trim_start_matches('#').trim().to_owned() } else { String::new() }
}

/// RRF's constant, as `meaning::mix` has it.
const RRF_K: f64 = 60.0;

/// `words` (from `notes`) and the pod's note sections found by meaning
/// in one list, by Reciprocal Rank Fusion as the days' results are
/// (`meaning::mix`); active notes before archived. A section found by
/// meaning alone is looked up in this journal's own copy of the note, by
/// its heading near its line (the pod's copy may differ by a sync), and is
/// `related`, its snippet the section's start with nothing marked; at most
/// `related` of those. Those not found here are left out.
pub fn with_meaning(root: &Path, words: Vec<NoteFound>, meant: &[NoteHit], query: &Query, limit: usize, related: usize) -> Vec<NoteFound> {
    let mut all: Vec<(f64, NoteFound)> = words.into_iter().enumerate().map(|(rank, f)| (1.0 / (RRF_K + rank as f64 + 1.0), f)).collect();
    let mut texts: HashMap<String, Option<String>> = HashMap::new();
    let mut alone = 0;
    for (rank, hit) in meant.iter().enumerate() {
        let score = 1.0 / (RRF_K + rank as f64 + 1.0);
        let text = texts.entry(hit.note.clone()).or_insert_with(|| if notes::is_name(&hit.note) { fs::read_to_string(root.join(notes::path(&hit.note))).ok() } else { None });
        let Some(text) = text else { continue };
        let (line, section) = if hit.line == 0 {
            // The summary alone: the row already names the note.
            (0, notes::meta(text).summary)
        } else {
            let doc = notes::document(text);
            let found = sections(&doc)
                .into_iter()
                .map(|(line, s)| (line, without_links(s)))
                .filter(|(_, s)| heading_of(s) == hit.heading)
                .min_by_key(|(line, _)| line.abs_diff(hit.line));
            let Some(found) = found else { continue };
            found
        };
        if let Some(slot) = all.iter_mut().find(|(_, f)| f.note == hit.note && f.line == line) {
            slot.0 += score;
            continue;
        }
        if alone == related {
            continue;
        }
        alone += 1;
        let meta = notes::meta(text);
        let mut snippet = snippet_of(&section, line != 0 && !hit.heading.is_empty(), query);
        snippet.iter_mut().for_each(|p| p.hit = false);
        let title = notes::title_of(&hit.note, &meta).to_owned();
        let found = NoteFound { note: hit.note.clone(), title, color: meta.color, archived: meta.status == notes::Status::Archived, heading: hit.heading.clone(), line, snippet, summary: meta.summary.clone(), related: true };
        all.push((score, found));
    }
    // A note named by the query stays first, as `notes` has it: a section
    // found both ways would pass it by its two ranks.
    let named = |f: &NoteFound| f.line == 0 && !f.related && score(query, &f.title).is_some();
    all.sort_by(|(a, x), (b, y)| x.archived.cmp(&y.archived).then(named(y).cmp(&named(x))).then(b.total_cmp(a)));
    all.into_iter().take(limit).map(|(_, f)| f).collect()
}

/// The notes' sections and summaries with every word of `query`: a note
/// the query names first, then one whose summary has the words, then the
/// sections, those with the words next to each other first
/// (`Query::together`), then the most matches first, each weighed by how lately its
/// note's document changed (`updated:`, on the days' curve, `recency`;
/// the developer, 2026-11-19); active notes before archived; at most
/// `limit`.
/// A section is found by the titles over it too: a word it lacks may be
/// in its note's title or in the title of an index the note is filed
/// under, any level up, when a word of the query is in the section itself
/// (`score_under`; the developer, 2026-12-21: a note filed under an index
/// wasn't found by the index's name and a word of the note). The note
/// itself likewise, by its indexes. Those come after the results with
/// every word their own.
/// None when the query says a time: a note has no day.
pub fn notes(root: &Path, query: &Query, limit: usize) -> Vec<NoteFound> {
    if query.terms.is_empty() || query.when.is_some() {
        return Vec::new();
    }
    let today = chrono::NaiveDate::parse_from_str(&notes::today(), "%Y-%m-%d").ok();
    let mut shelves = SHELVES.lock().unwrap_or_else(|e| e.into_inner());
    let shelf = shelves.entry(root.to_owned()).or_default();
    shelf.refresh(root);
    let shelf = &*shelf;
    let filed = shelf.filed_under();
    let mut matcher = Shelved::new(query, shelf);
    /// A result before its snippet is read: the note, the section's line
    /// and heading, whether it took a word from a title over it (those
    /// after the rest), and its score.
    struct Scored<'a> {
        name: &'a str,
        kept: &'a Kept,
        line: usize,
        heading: &'a str,
        taken: bool,
        score: f64,
    }
    let mut found: Vec<Scored> = Vec::new();
    for (name, kept) in &shelf.notes {
        let meta = &kept.meta;
        if meta.index {
            continue;
        }
        // A note with no `updated:` (none since it was made, or not yet
        // given one) weighs as one changed today: unknown isn't old.
        let changed = meta.updated.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let weight = match (today, changed) {
            (Some(today), Some(changed)) => super::recency((today - changed).num_days()),
            _ => 1.0,
        };
        // The words of the query its indexes' titles have.
        let mut above = vec![0u64; matcher.blocks];
        for index in filed.get(name.as_str()).into_iter().flatten() {
            let had = matcher.had(&shelf.notes[*index].title);
            above.iter_mut().zip(had.bits).for_each(|(all, bits)| *all |= bits);
        }
        if let Some((n, taken)) = matcher.score_under(&kept.top, &above) {
            // Its title or summary: the note itself, before its sections;
            // one the query names (every word in its title) before one whose
            // summary has the words.
            let named = if matcher.score(&kept.title).is_some() { 1000 } else { 0 };
            found.push(Scored { name, kept, line: 0, heading: "", taken, score: n as f64 * weight + 1000.0 + named as f64 });
        }
        // A section is under its note's title and the indexes' over that.
        let title = matcher.had(&kept.title);
        above.iter_mut().zip(title.bits).for_each(|(all, bits)| *all |= bits);
        for section in &kept.sections {
            let Some((n, taken)) = matcher.score_under(&section.words, &above) else { continue };
            // A match in the heading counts for more.
            let n = n + if section.heading.is_empty() || !matcher.had(&section.words[..section.first]).any() { 0 } else { 10 };
            // The words next to each other, as typed, come before any section that has them apart.
            let together = if matcher.together(&section.words) { 500.0 } else { 0.0 };
            found.push(Scored { name, kept, line: section.line, heading: &section.heading, taken, score: n as f64 * weight + together });
        }
    }
    let archived = |s: &Scored| s.kept.meta.status == notes::Status::Archived;
    found.sort_by(|x, y| archived(x).cmp(&archived(y)).then(x.taken.cmp(&y.taken)).then(y.score.total_cmp(&x.score)).then(x.name.to_lowercase().cmp(&y.name.to_lowercase())).then(x.name.cmp(y.name)).then(x.line.cmp(&y.line)));
    // The snippets of those shown alone, from their files as they are now.
    let mut texts: HashMap<&str, String> = HashMap::new();
    found
        .into_iter()
        .take(limit)
        .map(|s| {
            let meta = &s.kept.meta;
            let title = notes::title_of(s.name, meta).to_owned();
            let snippet = if s.line == 0 {
                snippet_of(&top_of(&title, &meta.summary), true, query)
            } else {
                let text = texts.entry(s.name).or_insert_with(|| fs::read_to_string(root.join(notes::path(s.name))).unwrap_or_default());
                let doc = notes::document(text);
                // Gone since the shelf read it (a save between the two): the result without its words.
                sections(&doc).into_iter().find(|(line, _)| *line == s.line).map(|(_, section)| snippet_of(&without_links(section), !s.heading.is_empty(), query)).unwrap_or_default()
            };
            NoteFound { note: s.name.to_owned(), title, color: meta.color.clone(), archived: archived(&s), heading: s.heading.to_owned(), line: s.line, snippet, summary: meta.summary.clone(), related: false }
        })
        .collect()
}

/// Every article's name, text and front matter, read from `articles/`.
fn article_files(root: &Path) -> Vec<(String, String, articles::Meta)> {
    let Ok(items) = fs::read_dir(root.join(articles::FOLDER)) else { return Vec::new() };
    let mut files = Vec::new();
    for item in items.flatten() {
        let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else { continue };
        let Some(name) = file.strip_suffix(".md").filter(|n| kind.is_file() && notes::is_name(n)) else { continue };
        let Ok(text) = fs::read_to_string(item.path()) else { continue };
        let meta = articles::meta(&text);
        if articles::key(&meta.url).is_some() {
            files.push((name.to_owned(), text, meta));
        }
    }
    files
}

/// The articles with every word of `query` in their title and text, one
/// row each: one the query names first (every word in its title), then the
/// most matches, each weighed by how lately it was kept, as a note is by
/// its last change. Its snippet is from the passage with the most of the
/// words. None when the query says a time: an article has no day. At most
/// `limit`.
///
/// Apart from my own writing, and after it wherever both are shown
/// (`Search.tsx`'s groups; the developer, 2026-12-05: an article ranks
/// below my notes and days). An essay says its subject thirty times, so in
/// one list by words it would stand over my two lines on it. Read at each
/// search, as the notes are: to go into the index if the folder grows past
/// what that takes.
pub fn articles(root: &Path, query: &Query, limit: usize) -> Vec<ArticleFound> {
    if query.terms.is_empty() || query.when.is_some() {
        return Vec::new();
    }
    let today = chrono::NaiveDate::parse_from_str(&notes::today(), "%Y-%m-%d").ok();
    let mut found: Vec<(f64, ArticleFound)> = Vec::new();
    let mut matcher = Matcher::new(query);
    for (name, text, meta) in article_files(root) {
        let body = without_links(articles::body(&text));
        let Some(n) = matcher.score(&format!("{}\n{body}", meta.title)) else { continue };
        let kept = meta.kept.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let weight = match (today, kept) {
            (Some(today), Some(kept)) => super::recency((today - kept).num_days()),
            _ => 1.0,
        };
        let named = if matcher.score(&meta.title).is_some() { 1000.0 } else { 0.0 };
        // The passage that says most of what was asked: the most of the
        // query's words, then the most matches.
        let passage = body
            .split("\n\n")
            .filter(|p| !p.trim_start().starts_with("!["))
            .map(|p| (matcher.terms_in(p), p))
            .filter(|(terms, _)| *terms > 0)
            .map(|(terms, p)| (terms, query.find(p).len(), p))
            .max_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(std::cmp::Ordering::Greater))
            .map(|(_, _, p)| p);
        let snippet = match passage {
            Some(passage) => snippet_of(passage.trim(), false, query),
            None => snippet_of(&meta.title, false, query),
        };
        found.push((n as f64 * weight + named, ArticleFound { article: name, title: meta.title.clone(), site: meta.site.clone(), minutes: meta.minutes(), read: meta.read.is_some(), snippet }));
    }
    found.sort_by(|(a, x), (b, y)| b.total_cmp(a).then(x.title.to_lowercase().cmp(&y.title.to_lowercase())));
    found.into_iter().take(limit).map(|(_, f)| f).collect()
}

/// The articles with nothing asked: the ones waiting to be read first, then
/// the ones read, each the latest first, with their opening words; at most
/// `limit`.
pub fn latest_articles(root: &Path, limit: usize) -> Vec<ArticleFound> {
    let mut all = article_files(root);
    all.sort_by(|(a, _, x), (b, _, y)| x.read.is_some().cmp(&y.read.is_some()).then(y.read.cmp(&x.read)).then(y.kept.cmp(&x.kept)).then(a.cmp(b)));
    all.into_iter()
        .take(limit)
        .map(|(name, text, meta)| {
            let opening: String = without_links(articles::body(&text)).split("\n\n").map(str::trim).find(|p| !p.is_empty() && !p.starts_with("![") && !p.starts_with('#')).unwrap_or_default().chars().take(180).collect();
            ArticleFound { article: name, title: meta.title.clone(), site: meta.site.clone(), minutes: meta.minutes(), read: meta.read.is_some(), snippet: if opening.is_empty() { Vec::new() } else { vec![Piece { text: opening, hit: false }] } }
        })
        .collect()
}

/// The reminders with every word of `query` (or, when it says a time,
/// those due in its days), open before done, by time; at most `limit`.
pub fn reminders(root: &Path, query: &Query, now: NaiveDateTime, twelve: bool, limit: usize) -> Vec<ReminderFound> {
    if query.is_empty() {
        return Vec::new();
    }
    let Ok(items) = fs::read_dir(root.join(reminders::FOLDER)) else { return Vec::new() };
    let mut found: Vec<(Option<NaiveDateTime>, ReminderFound)> = Vec::new();
    for item in items.flatten() {
        let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else { continue };
        let Some(name) = file.strip_suffix(".md").filter(|n| kind.is_file() && reminders::is_name(n)) else { continue };
        let Ok(text) = fs::read_to_string(item.path()) else { continue };
        let lines: Vec<&str> = text.lines().collect();
        for r in reminders::parse(&text) {
            if let Some(when) = &query.when
                && !r.when.is_some_and(|t| (when.from..=when.to).contains(&t.date()))
            {
                continue;
            }
            if score(query, &r.text).is_none() {
                continue;
            }
            let line = lines.get(r.line - 1).map(|l| l.trim_end().to_owned()).unwrap_or_default();
            let label = r.when.map(|t| reminders::label(t, now, twelve)).unwrap_or_default();
            found.push((r.when, ReminderFound { list: name.to_owned(), line, done: r.done, label, snippet: snippet_of(&without_links(&r.text), false, query) }));
        }
    }
    // Open first, the soonest first; those with no time after.
    found.sort_by(|(a, x), (b, y)| x.done.cmp(&y.done).then(a.is_none().cmp(&b.is_none())).then(a.cmp(b)));
    found.into_iter().take(limit).map(|(_, f)| f).collect()
}

/// A fact found: a line of the Facts memory file (memory.rs, `FACTS`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FactFound {
    /// Its line in the file, from 1.
    pub line: usize,
    /// Its bullet as written, with its source link: what `remember` takes
    /// to change or forget it.
    pub bullet: String,
    pub snippet: Vec<Piece>,
}

/// The facts I had memorized that `query` finds, the best first, at most
/// `limit`; none when it says a time. With every word, as the rest of a
/// search; `loose`, with any of them, those with more of them first: the
/// agent's lookup, whose words are a guess at mine ("gemini prompt log
/// page" for a line with no "page"), over a file small enough that a
/// weak match costs a line. Read at each search, as the reminders are.
pub fn facts(root: &Path, query: &Query, loose: bool, limit: usize) -> Vec<FactFound> {
    if query.terms.is_empty() || query.when.is_some() {
        return Vec::new();
    }
    let Ok(text) = fs::read_to_string(root.join(memory::path(memory::FACTS))) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    let mut found: Vec<(usize, FactFound)> = Vec::new();
    for m in memory::parse(&text) {
        let words: Vec<String> = words::split(&m.text).into_iter().map(|t| t.text).collect();
        let has = query.terms.iter().filter(|term| words.iter().any(|w| term.matches(w))).count();
        if has == 0 || (!loose && has < query.terms.len()) {
            continue;
        }
        let bullet = lines.get(m.line - 1).map(|l| l.trim_end().to_owned()).unwrap_or_default();
        found.push((has, FactFound { line: m.line, bullet, snippet: snippet_of(&without_links(&m.text), false, query) }));
    }
    // Those with more of the words first; then as the file has them.
    found.sort_by(|(a, x), (b, y)| b.cmp(a).then(x.line.cmp(&y.line)));
    found.into_iter().take(limit).map(|(_, f)| f).collect()
}

/// An image whose reading (`attachments::About`, kept beside it) matches.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageFound {
    /// Its path in the journal (`attachments/2026-11-08/shot 1.png`).
    pub path: String,
    /// The day whose attachments hold it.
    pub date: String,
    pub about: crate::attachments::About,
}

/// The images whose reading has every word of `query` (its name, summary,
/// words and labels), newest day first, up to `limit`: an image read once
/// is found by what it shows (the developer, 2026-11-08). Only images read
/// already: search reads none.
pub fn images(root: &Path, query: &Query, limit: usize) -> Vec<ImageFound> {
    if query.is_empty() {
        return Vec::new();
    }
    let Ok(days) = fs::read_dir(root.join(crate::attachments::FOLDER)) else { return Vec::new() };
    let mut days: Vec<String> = days.flatten().filter_map(|d| d.file_name().into_string().ok()).filter(|d| crate::journal::parse_date(d).is_ok()).collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    let mut found = Vec::new();
    for date in days {
        if let Some(when) = &query.when
            && !crate::journal::parse_date(&date).is_ok_and(|d| (when.from..=when.to).contains(&d))
        {
            continue;
        }
        let Ok(files) = fs::read_dir(root.join(crate::attachments::FOLDER).join(&date)) else { continue };
        let mut names: Vec<String> = files.flatten().filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.ends_with(".json") && !n.starts_with('.')).collect();
        names.sort();
        for name in names {
            let Ok(text) = fs::read_to_string(root.join(crate::attachments::FOLDER).join(&date).join(&name)) else { continue };
            let Ok(about) = serde_json::from_str::<crate::attachments::About>(&text) else { continue };
            let words = format!("{}\n{}\n{}\n{}", about.name, about.summary, about.text, about.labels.join(" "));
            if score(query, &words).is_none() {
                continue;
            }
            let image = name.trim_end_matches(".json");
            found.push(ImageFound { path: format!("{}/{date}/{image}", crate::attachments::FOLDER), date: date.clone(), about });
            if found.len() >= limit {
                return found;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn articles_are_found_one_row_each_by_their_words() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("articles")).unwrap();
        let put = |name: &str, meta: articles::Meta, body: &str| fs::write(dir.path().join(articles::path(name)), articles::file(&meta, body)).unwrap();
        let today = notes::today();
        let meta = |title: &str, read: bool| articles::Meta { url: format!("https://a.example/{}", title.replace(' ', "-")), title: title.to_owned(), site: "Example".into(), kept: Some(today.clone()), read: read.then(|| today.clone()), words: 480, ..articles::Meta::default() };
        put("The cost of answers", meta("The cost of answers", false), "An opening about [baseball](https://b.example/x) and nothing else.\n\n![a chart](../attachments/2026-12-05/chart.png) <!-- shown -->\n\nThe Riemann hypothesis was proved, and nobody can read the proof of the Riemann hypothesis.\n\nA closing word on proof.");
        put("Riemann for everyone", meta("Riemann for everyone", true), "A primer.\n\nIt says hypothesis once.");
        put("Gardening", meta("Gardening", false), "Tomatoes, mostly.");
        let ask = |words: &str| articles(dir.path(), &Query::parse(words), 10);
        // Each once, though one says the words four times; the most matches first.
        let found = ask("riemann hypothesis");
        assert_eq!(found.iter().map(|f| f.article.as_str()).collect::<Vec<_>>(), ["The cost of answers", "Riemann for everyone"]);
        assert_eq!((found[0].site.as_str(), found[0].minutes, found[0].read, found[1].read), ("Example", 2, false, true));
        // Its snippet is from the passage that says it, with the words marked.
        let said: String = found[0].snippet.iter().map(|p| p.text.as_str()).collect();
        assert!(said.contains("nobody can read the proof"), "{said}");
        assert!(found[0].snippet.iter().any(|p| p.hit && p.text.eq_ignore_ascii_case("riemann")), "{:?}", found[0].snippet);
        // One the query names (every word in its title) comes first, whatever the others say.
        assert_eq!(ask("riemann").iter().map(|f| f.article.as_str()).collect::<Vec<_>>(), ["Riemann for everyone", "The cost of answers"]);
        // A link's words are found, its address isn't; every word must be there.
        assert_eq!(ask("baseball").len(), 1);
        assert!(ask("b.example").is_empty());
        assert!(ask("riemann tomatoes").is_empty());
        // A time said: an article has no day.
        assert!(articles(dir.path(), &Query::with_dates("riemann last week", chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(), chrono::Weekday::Mon), 10).is_empty());
        // With nothing asked: those waiting first, with their opening words, no picture's line.
        let latest = latest_articles(dir.path(), 10);
        assert_eq!(latest.iter().map(|f| (f.article.as_str(), f.read)).collect::<Vec<_>>(), [("Gardening", false), ("The cost of answers", false), ("Riemann for everyone", true)]);
        assert_eq!(latest[1].snippet, [Piece { text: "An opening about baseball and nothing else.".into(), hit: false }]);
    }
    use chrono::NaiveDate;

    fn text(pieces: &[Piece]) -> String {
        pieces.iter().map(|p| if p.hit { format!("[{}]", p.text) } else { p.text.clone() }).collect()
    }

    fn journal(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn facts_are_found_by_every_word_or_loosely_by_any() {
        let file = "# Facts\n\n- The raw agent prompts are at https://aistudio.google.com/logs?project=p1, in the Google console ([from](../2026-11-13.md#12:04))\n- The garage door code is 4411 ([from](../2026-11-12.md#08:00))\n- Google account recovery page: https://g.co/recover\n";
        let dir = journal(&[("memory/Facts.md", file)]);
        let lines = |words: &str, loose: bool| -> Vec<usize> { facts(dir.path(), &Query::parse(words), loose, 10).iter().map(|f| f.line).collect() };
        assert_eq!(lines("garage code ", false), [4]);
        // A link's address is words too.
        assert_eq!(lines("aistudio ", false), [3]);
        // Every word, as the rest of a search; loosely, any, the most first.
        assert_eq!(lines("google prompt log page ", false), Vec::<usize>::new());
        assert_eq!(lines("google prompt log page ", true), [3, 5]);
        assert_eq!(lines("dentist ", true), Vec::<usize>::new());
        assert_eq!(lines("", true), Vec::<usize>::new());
        let found = facts(dir.path(), &Query::parse("garage "), false, 10);
        // The bullet as written, to change or forget it; the snippet without the source link.
        assert_eq!(found[0].bullet, "- The garage door code is 4411 ([from](../2026-11-12.md#08:00))");
        assert_eq!(text(&found[0].snippet), "The [garage] door code is 4411");
        // No file, no facts.
        assert!(facts(journal(&[]).path(), &Query::parse("garage "), true, 10).is_empty());
    }

    const KOTOR: &str = "---\ndescription: Our family trip to Kotor and Nikko, February 16 to 21\nstatus: active\ncolor: teal\n---\n\n## New\n\n- [A resort near Perast](../2026-11-08.md#12:40)\n\n## Where we stay\n\nA resort in Kotor, Olive Inn Kotor ([booking](../2026-11-07.md#13:45)), then the Harbor in Ostia.\n\n## Resorts to try\n\n- Lovcenac, on the river\n";

    #[test]
    fn a_notes_sections_are_found_the_heading_first_and_without_links() {
        let dir = journal(&[("notes/Kotor trip.md", KOTOR), ("notes/Origami.md", "---\ndescription: Origami 4.5\nstatus: archived\n---\n\n## Resort\n\nA resort theme.\n")]);
        let found = notes(dir.path(), &Query::parse("resort"), 10);
        let shown: Vec<(&str, &str, usize, bool)> = found.iter().map(|f| (f.note.as_str(), f.heading.as_str(), f.line, f.archived)).collect();
        // Lines as the page's editor has the document.
        let doc = notes::document(KOTOR);
        assert_eq!(doc.lines().nth(found[0].line - 1), Some("## Resorts to try"), "{doc}");
        assert_eq!(doc.lines().nth(found[1].line - 1), Some("## Where we stay"), "{doc}");
        // The heading's match first; New isn't searched; archived last.
        assert_eq!(shown, [("Kotor trip", "Resorts to try", 5, false), ("Kotor trip", "Where we stay", 1, false), ("Origami", "Resort", 1, true)]);
        assert_eq!(text(&found[1].snippet), "A [resort] in Kotor, Olive Inn Kotor (booking), then the Harbor in Ostia.");
        // The title and summary (an old description until one is written) find the note itself, first.
        let ostia = notes(dir.path(), &Query::parse("nikko"), 10);
        assert_eq!((ostia[0].heading.as_str(), ostia[0].line), ("", 0));
        assert_eq!(text(&ostia[0].snippet), "Our family trip to Kotor and [Nikko], February 16 to 21");
        // A note the query names comes before one whose summary has more of the word.
        let named = journal(&[("notes/Kotor trip.md", KOTOR), ("notes/Jadran.md", "---\ndescription: Kotor in winter, Kotor in spring, Kotor again\nstatus: active\n---\n\n## Kotor\n\nKotor, Kotor.\n")]);
        let kotor = notes(named.path(), &Query::parse("kotor"), 10);
        assert_eq!(kotor.iter().map(|f| (f.note.as_str(), f.line)).collect::<Vec<_>>()[..2], [("Kotor trip", 0), ("Jadran", 0)]);
        // And stays first when a section is found by meaning too.
        let meant = [NoteHit { note: "Jadran".into(), line: 1, heading: "Kotor".into(), score: 0.9 }, NoteHit { note: "Jadran".into(), line: 0, heading: String::new(), score: 0.8 }];
        let mixed = with_meaning(named.path(), kotor, &meant, &Query::parse("kotor"), 10, 3);
        assert_eq!((mixed[0].note.as_str(), mixed[0].line), ("Kotor trip", 0));
        // Every word, as the index: a typo, a word's start.
        assert_eq!(notes(dir.path(), &Query::parse("lovcenac rive"), 10).len(), 1);
        assert!(notes(dir.path(), &Query::parse("resort paris"), 10).is_empty());
        // Read whole for the agent.
        assert_eq!(section_text(KOTOR, 5), "## Resorts to try\n\n- Lovcenac, on the river");
        assert_eq!(section_text(KOTOR, 0), "Our family trip to Kotor and Nikko, February 16 to 21");
    }

    #[test]
    fn a_section_is_found_by_its_notes_title_and_the_indexes_over_it() {
        let file = |text: &str| format!("---\nstatus: active\n---\n\n{text}");
        let index = |rows: &str| format!("---\nkind: index\n---\n\n{rows}");
        let dir = journal(&[
            ("notes/index.md", &index("- [Travel](Travel.md)\n")),
            ("notes/Travel.md", &index("- [Lisbon](Lisbon.md)\n- [Packing](Packing.md)\n")),
            // Two indexes that link each other: read once each.
            ("notes/Lisbon.md", &index("- [Tram notes](Tram%20notes.md)\n- [Travel](Travel.md)\n")),
            ("notes/Tram notes.md", &file("## Monday\n\nThe 28 was full, a blocker for the castle.\n\n## Fares\n\nA day pass, or Lisbon by tram on a single fare.\n")),
            ("notes/Packing.md", &file("## Shoes\n\nBoots for the castle.\n")),
            ("notes/Elsewhere.md", &file("## Castles\n\nA castle in Lisbon, seen from the tram.\n")),
        ]);
        let found = |query: &str| notes(dir.path(), &Query::parse(&format!("{query} ")), 10).into_iter().map(|f| (f.note, f.heading)).collect::<Vec<_>>();
        let hit = |note: &str, heading: &str| (note.to_owned(), heading.to_owned());
        // The index's name and a word of the section; a section with both its own comes first.
        // Packing too: Travel and Lisbon link each other, so each is over what the other files.
        assert_eq!(found("lisbon castle"), [hit("Elsewhere", "Castles"), hit("Packing", "Shoes"), hit("Tram notes", "Monday")]);
        // The note's title and a word of the section.
        assert_eq!(found("tram blocker"), [hit("Tram notes", "Monday")]);
        // An index two levels up, and the title, the index and the section together.
        assert_eq!(found("travel boots"), [hit("Packing", "Shoes")]);
        assert_eq!(found("travel lisbon tram blocker"), [hit("Tram notes", "Monday")]);
        // The note itself, by its title and its index.
        assert_eq!(found("lisbon notes")[0], hit("Tram notes", ""));
        // A word must be the section's own: an index's name alone lists only what says it.
        assert_eq!(found("lisbon"), [hit("Elsewhere", "Castles"), hit("Tram notes", "Fares")]);
        assert!(found("travel").is_empty());
        // The top index's name is no word of anything, and a word found nowhere still fails.
        assert!(found("index castle").is_empty());
        assert!(found("lisbon paris").is_empty());
    }

    #[test]
    fn a_section_with_the_words_together_comes_before_one_with_more_of_them_apart() {
        let file = |text: &str| format!("---\nstatus: active\n---\n\n{text}");
        let dir = journal(&[
            ("notes/Rocks.md", &file("## Prices\n\nBasalt is cheap. Basalt is fast. Basalt again, and Basalt.\n\nThe lab's [Basalt Granite](../2026-12-01.md#09:00) costs more.\n\n## History\n\nBasalt, Basalt, Basalt, Basalt, Basalt. Much later, Granite.\n")),
            ("notes/Lab.md", &file("## Orders\n\nWe ordered Basalt Granite today.\n")),
        ]);
        let found = notes(dir.path(), &Query::parse("basalt granite"), 10);
        // History says the words most often, but nowhere together: last.
        assert_eq!(found.iter().map(|f| (f.note.as_str(), f.heading.as_str())).collect::<Vec<_>>(), [("Rocks", "Prices"), ("Lab", "Orders"), ("Rocks", "History")]);
        // And the section is shown by the line that has them together, a link's words too.
        let shown = text(&found[0].snippet);
        assert!(shown.contains("The lab's [Basalt] [Granite] costs more."), "{shown}");
    }

    #[test]
    fn a_search_finds_the_notes_as_their_files_are_now() {
        let file = |text: &str| format!("---\nstatus: active\n---\n\n## Plants\n\n{text}\n");
        let dir = journal(&[("notes/Garden.md", &file("Tomatoes by the wall.")), ("notes/Shed.md", &file("A spade and tomatoes' stakes."))]);
        let found = |query: &str| notes(dir.path(), &Query::parse(&format!("{query} ")), 10).into_iter().map(|f| (f.note, text(&f.snippet))).collect::<Vec<_>>();
        assert_eq!(found("tomatoes").len(), 2);
        // Written again, removed and made between two searches: the next one reads them as they are.
        fs::write(dir.path().join("notes/Garden.md"), file("Courgettes by the wall, no nightshades this year.")).unwrap();
        fs::remove_file(dir.path().join("notes/Shed.md")).unwrap();
        fs::write(dir.path().join("notes/Pond.md"), file("Courgettes won't grow here.")).unwrap();
        assert_eq!(found("tomatoes"), []);
        assert_eq!(found("courgettes"), [("Garden".to_owned(), "[Courgettes] by the wall, no nightshades this year.".to_owned()), ("Pond".to_owned(), "[Courgettes] won't grow here.".to_owned())]);
    }

    #[test]
    fn a_note_changed_lately_comes_before_one_left_alone() {
        let day = |ago: i64| (chrono::Local::now().date_naive() - chrono::Duration::days(ago)).format("%Y-%m-%d").to_string();
        let file = |updated: &str, text: &str| format!("---\nstatus: active\nupdated: {updated}\n---\n\n## Notes\n\n{text}\n");
        // The old one matches twice, the new one once: a year's age halves it
        // and more, so the new one comes first; a close match still wins.
        let dir = journal(&[
            ("notes/Old.md", &file(&day(400), "A ferry, and the ferry back.")),
            ("notes/New.md", &file(&day(2), "A ferry.")),
            ("notes/Undated.md", "---\nstatus: active\n---\n\n## Notes\n\nThe ferry, the ferry, the ferry.\n"),
        ]);
        let found: Vec<String> = notes(dir.path(), &Query::parse("ferry"), 10).into_iter().map(|f| f.note).collect();
        assert_eq!(found, ["Undated", "New", "Old"]);
    }

    #[test]
    fn notes_found_by_meaning_mix_with_those_by_words() {
        let moved = KOTOR.replace("## Resorts to try", "## Budget\n\nNone yet.\n\n## Resorts to try");
        let dir = journal(&[("notes/Kotor trip.md", &moved), ("notes/Origami.md", "---\ndescription: Origami 4.5\nstatus: archived\n---\n\n## Themes\n\nA resort theme.\n")]);
        let hit = |note: &str, line, heading: &str| NoteHit { note: note.into(), line, heading: heading.into(), score: 0.5 };
        let query = Query::parse("resort");
        let words = notes(dir.path(), &query, 10);
        // The pod's lines are a little off: found by heading near the line.
        let meant = [hit("Kotor trip", 1, "Where we stay"), hit("Kotor trip", 5, "Resorts to try"), hit("Kotor trip", 0, ""), hit("Gone", 1, "Plans"), hit("Kotor trip", 9, "No such heading")];
        let mixed = with_meaning(dir.path(), words, &meant, &query, 10, 3);
        let shown: Vec<(&str, usize, bool, bool)> = mixed.iter().map(|f| (f.note.as_str(), f.line, f.related, f.archived)).collect();
        // Found both ways first; by meaning alone after, its words not marked;
        // the archived last; one gone or not found here left out.
        assert_eq!(shown, [("Kotor trip", 9, false, false), ("Kotor trip", 1, false, false), ("Kotor trip", 0, true, false), ("Origami", 1, false, true)]);
        assert!(mixed[2].snippet.iter().all(|p| !p.hit));
        assert_eq!(text(&mixed[2].snippet), "Our family trip to Kotor and Nikko, February 16 to 21");
        // At most `related` by meaning alone.
        let only = with_meaning(dir.path(), Vec::new(), &meant, &Query::parse("stay"), 10, 1);
        assert_eq!(only.iter().map(|f| (f.line, f.heading.as_str(), f.related)).collect::<Vec<_>>(), [(1, "Where we stay", true)]);
    }

    #[test]
    fn reminders_are_found_by_words_or_by_the_time_said() {
        let list = "- [ ] 2026-11-09 09:00 Book the resort in Kotor\n- [x] 2026-11-01 09:00 Ask Jane about the resort\n- [ ] 2026-11-08 18:00 Call mom\n";
        let dir = journal(&[("reminders/Default Reminders.md", list)]);
        let now = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap().and_hms_opt(12, 0, 0).unwrap();
        let found = reminders(dir.path(), &Query::parse("resort"), now, false, 10);
        let shown: Vec<(&str, bool, &str)> = found.iter().map(|f| (f.line.as_str(), f.done, f.label.as_str())).collect();
        assert_eq!(shown, [("- [ ] 2026-11-09 09:00 Book the resort in Kotor", false, "Tomorrow 9:00"), ("- [x] 2026-11-01 09:00 Ask Jane about the resort", true, "Sun 1 Nov 9:00")]);
        assert_eq!(text(&found[0].snippet), "Book the [resort] in Kotor");
        let today = Query::with_dates("today", now.date(), chrono::Weekday::Mon);
        assert_eq!(reminders(dir.path(), &today, now, false, 10).iter().map(|f| f.line.as_str()).collect::<Vec<_>>(), ["- [ ] 2026-11-08 18:00 Call mom"]);
    }

    #[test]
    fn links_read_as_their_words() {
        assert_eq!(without_links("See [the plan](../2026-11-02.md#21:10) and ![a photo](attachments/a.png)."), "See the plan and a photo.");
        assert_eq!(without_links("[not a link] and a [half]( link"), "[not a link] and a [half]( link");
    }

    #[test]
    fn images_by_what_they_show_once_read() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("attachments/2026-11-08");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("shot 1.png"), b"x").unwrap();
        fs::write(folder.join("shot 1.png.json"), r#"{"version":1,"sha256":"a","read_at":"t","model":"m","kind":"screenshot","name":"Search bar","summary":"The day's header with the search field.","text":"need margin","labels":["todayd","ui"]}"#).unwrap();
        fs::write(folder.join("cat.jpg.json"), r#"{"version":1,"sha256":"b","read_at":"t","model":"m","summary":"A cat on a sofa."}"#).unwrap();
        let found = images(dir.path(), &Query::parse("search margin"), 5);
        assert_eq!(found.iter().map(|f| (f.path.as_str(), f.date.as_str())).collect::<Vec<_>>(), [("attachments/2026-11-08/shot 1.png", "2026-11-08")]);
        assert_eq!(images(dir.path(), &Query::parse("todayd"), 5).len(), 1);
        assert!(images(dir.path(), &Query::parse("dog"), 5).is_empty());
    }
}
