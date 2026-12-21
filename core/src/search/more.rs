//! Search beyond the days (docs/epics/done/topics.md, TOP-7): my notes'
//! documents, a heading's section as one result, and my reminders, one
//! line each. Shown over the days' results, notes first.
//!
//! They aren't in the index: a journal has a handful of notes and lists,
//! each a small file, so they are read and matched at each search, as the
//! snippets of the days' results are (a few ms at most). The index stays
//! one of days, kept up by their stamps. A result has every word of the
//! query, matched as the index matches (`Term::matches`).

use std::{fs, path::Path};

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

/// `score`, for a text filed under others (a note's section under its
/// title, a note under its indexes): a word `text` lacks may be in `above`,
/// the titles over it, as long as one of the query's words is in `text`
/// itself, so "Lisbon budget" finds the Budget section of a note filed
/// under Lisbon and "Lisbon" alone doesn't list every section there. With
/// the number of matches in `text`, whether a word was taken from `above`.
fn score_under(query: &Query, text: &str, above: &str) -> Option<(usize, bool)> {
    if let Some(n) = score(query, text) {
        return Some((n, false));
    }
    let own: Vec<String> = words::split(text).into_iter().map(|t| t.text).collect();
    let over: Vec<String> = words::split(above).into_iter().map(|t| t.text).collect();
    let has = |words: &[String], term: &super::query::Term| words.iter().any(|w| term.matches(w));
    if !query.terms.iter().any(|term| has(&own, term)) || !query.terms.iter().all(|term| has(&own, term) || has(&over, term)) {
        return None;
    }
    Some((own.iter().filter(|w| query.terms.iter().any(|t| t.matches(w))).count(), true))
}

/// For each file in `notes/` (by name, with its text), the titles of the
/// indexes it is filed under, and of the indexes those are filed under,
/// as one line of words: what else a note is found by. Not the top
/// index, whose name says nothing. Each index once, so indexes that link
/// each other end.
fn filed_under(files: &[(String, String)]) -> HashMap<&str, String> {
    let mut over: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut titles: HashMap<&str, String> = HashMap::new();
    for (name, text) in files {
        let meta = notes::meta(text);
        if !meta.index || name == indexes::TOP {
            continue;
        }
        titles.insert(name, notes::title_of(name, &meta).to_owned());
        for row in indexes::rows(text) {
            if let Some((filed, _)) = files.iter().find(|(n, _)| *n == row) {
                over.entry(filed).or_default().push(name);
            }
        }
    }
    let mut out = HashMap::new();
    for (name, _) in files {
        let (mut seen, mut next, mut words) = (HashSet::new(), vec![name.as_str()], String::new());
        while let Some(at) = next.pop() {
            for &index in over.get(at).into_iter().flatten() {
                if index != name && seen.insert(index) {
                    words.push_str(&titles[index]);
                    words.push(' ');
                    next.push(index);
                }
            }
        }
        if !words.is_empty() {
            out.insert(name.as_str(), words);
        }
    }
    out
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
    let Ok(items) = fs::read_dir(root.join(notes::FOLDER)) else { return Vec::new() };
    let today = chrono::NaiveDate::parse_from_str(&notes::today(), "%Y-%m-%d").ok();
    let mut files: Vec<(String, String)> = Vec::new();
    for item in items.flatten() {
        let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else { continue };
        let Some(name) = file.strip_suffix(".md").filter(|n| kind.is_file() && notes::is_name(n)) else { continue };
        let Ok(text) = fs::read_to_string(item.path()) else { continue };
        files.push((name.to_owned(), text));
    }
    let filed = filed_under(&files);
    // Each with whether it took a word from a title over it (those after the rest), and its score.
    let mut found: Vec<(bool, f64, NoteFound)> = Vec::new();
    for (name, text) in &files {
        let meta = notes::meta(text);
        // An index is found by the pane's filter, not here: it has no document.
        if meta.index {
            continue;
        }
        let archived = meta.status == notes::Status::Archived;
        // A note with no `updated:` (none since it was made, or not yet
        // given one) weighs as one changed today: unknown isn't old.
        let changed = meta.updated.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let weight = match (today, changed) {
            (Some(today), Some(changed)) => super::recency((today - changed).num_days()),
            _ => 1.0,
        };
        let title = notes::title_of(name, &meta).to_owned();
        let indexes = filed.get(name.as_str()).map_or("", String::as_str);
        let result = |heading: String, line: usize, snippet: Vec<Piece>| NoteFound { note: name.to_owned(), title: title.clone(), color: meta.color.clone(), archived, heading, line, snippet, summary: meta.summary.clone(), related: false };
        let top = format!("# {title}\n{}", meta.summary);
        if let Some((n, taken)) = score_under(query, &top, indexes) {
            // Its title or summary: the note itself, before its sections;
            // one the query names (every word in its title) before one whose
            // summary has the words.
            let named = if score(query, &title).is_some() { 1000 } else { 0 };
            found.push((taken, n as f64 * weight + 1000.0 + named as f64, result(String::new(), 0, snippet_of(&top, true, query))));
        }
        // A section is under its note's title and the indexes' over that.
        let above = format!("{title} {indexes}");
        for (line, section) in sections(&notes::document(text)) {
            let section = without_links(section);
            let Some((n, taken)) = score_under(query, &section, &above) else { continue };
            let first = section.lines().next().unwrap_or_default();
            let heading = heading_of(&section);
            // A match in the heading counts for more.
            let n = n + if heading.is_empty() || query.find(first).is_empty() { 0 } else { 10 };
            // The words next to each other, as typed, come before any section that has them apart.
            let together = if query.together(&section) { 500.0 } else { 0.0 };
            found.push((taken, n as f64 * weight + together, result(heading.clone(), line, snippet_of(&section, !heading.is_empty(), query))));
        }
    }
    found.sort_by(|(p, a, x), (q, b, y)| x.archived.cmp(&y.archived).then(p.cmp(q)).then(b.total_cmp(a)).then(x.note.to_lowercase().cmp(&y.note.to_lowercase())).then(x.line.cmp(&y.line)));
    found.into_iter().take(limit).map(|(_, _, f)| f).collect()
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
    for (name, text, meta) in article_files(root) {
        let body = without_links(articles::body(&text));
        let Some(n) = score(query, &format!("{}\n{body}", meta.title)) else { continue };
        let kept = meta.kept.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let weight = match (today, kept) {
            (Some(today), Some(kept)) => super::recency((today - kept).num_days()),
            _ => 1.0,
        };
        let named = if score(query, &meta.title).is_some() { 1000.0 } else { 0.0 };
        // The passage that says most of what was asked: the most of the
        // query's words, then the most matches.
        let passage = body
            .split("\n\n")
            .filter(|p| !p.trim_start().starts_with("!["))
            .map(|p| (query.terms.iter().filter(|term| words::split(p).iter().any(|w| term.matches(&w.text))).count(), query.find(p).len(), p))
            .filter(|(terms, _, _)| *terms > 0)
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

    const KYOTO: &str = "---\ndescription: Our family trip to Kyoto and Nikko, February 16 to 21\nstatus: active\ncolor: teal\n---\n\n## New\n\n- [A ryokan near Arashiyama](../2026-11-08.md#12:40)\n\n## Where we stay\n\nA ryokan in Kyoto, Sakura Inn Kyoto ([booking](../2026-11-07.md#13:54)), then the Harbor in Osaka.\n\n## Ryokans to try\n\n- Tsukikage, on the river\n";

    #[test]
    fn a_notes_sections_are_found_the_heading_first_and_without_links() {
        let dir = journal(&[("notes/Kyoto trip.md", KYOTO), ("notes/Origami.md", "---\ndescription: Origami 4.5\nstatus: archived\n---\n\n## Ryokan\n\nA ryokan theme.\n")]);
        let found = notes(dir.path(), &Query::parse("ryokan"), 10);
        let shown: Vec<(&str, &str, usize, bool)> = found.iter().map(|f| (f.note.as_str(), f.heading.as_str(), f.line, f.archived)).collect();
        // Lines as the page's editor has the document.
        let doc = notes::document(KYOTO);
        assert_eq!(doc.lines().nth(found[0].line - 1), Some("## Ryokans to try"), "{doc}");
        assert_eq!(doc.lines().nth(found[1].line - 1), Some("## Where we stay"), "{doc}");
        // The heading's match first; New isn't searched; archived last.
        assert_eq!(shown, [("Kyoto trip", "Ryokans to try", 5, false), ("Kyoto trip", "Where we stay", 1, false), ("Origami", "Ryokan", 1, true)]);
        assert_eq!(text(&found[1].snippet), "A [ryokan] in Kyoto, Sakura Inn Kyoto (booking), then the Harbor in Osaka.");
        // The title and summary (an old description until one is written) find the note itself, first.
        let osaka = notes(dir.path(), &Query::parse("nikko"), 10);
        assert_eq!((osaka[0].heading.as_str(), osaka[0].line), ("", 0));
        assert_eq!(text(&osaka[0].snippet), "Our family trip to Kyoto and [Nikko], February 16 to 21");
        // A note the query names comes before one whose summary has more of the word.
        let named = journal(&[("notes/Kyoto trip.md", KYOTO), ("notes/Japan.md", "---\ndescription: Kyoto in winter, Kyoto in spring, Kyoto again\nstatus: active\n---\n\n## Kyoto\n\nKyoto, Kyoto.\n")]);
        let kyoto = notes(named.path(), &Query::parse("kyoto"), 10);
        assert_eq!(kyoto.iter().map(|f| (f.note.as_str(), f.line)).collect::<Vec<_>>()[..2], [("Kyoto trip", 0), ("Japan", 0)]);
        // And stays first when a section is found by meaning too.
        let meant = [NoteHit { note: "Japan".into(), line: 1, heading: "Kyoto".into(), score: 0.9 }, NoteHit { note: "Japan".into(), line: 0, heading: String::new(), score: 0.8 }];
        let mixed = with_meaning(named.path(), kyoto, &meant, &Query::parse("kyoto"), 10, 3);
        assert_eq!((mixed[0].note.as_str(), mixed[0].line), ("Kyoto trip", 0));
        // Every word, as the index: a typo, a word's start.
        assert_eq!(notes(dir.path(), &Query::parse("tsukikage rive"), 10).len(), 1);
        assert!(notes(dir.path(), &Query::parse("ryokan paris"), 10).is_empty());
        // Read whole for the agent.
        assert_eq!(section_text(KYOTO, 5), "## Ryokans to try\n\n- Tsukikage, on the river");
        assert_eq!(section_text(KYOTO, 0), "Our family trip to Kyoto and Nikko, February 16 to 21");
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
            ("notes/Gases.md", &file("## Prices\n\nArgon is cheap. Argon is fast. Argon again, and Argon.\n\nThe lab's [Argon Krypton](../2026-12-01.md#09:00) costs more.\n\n## History\n\nArgon, Argon, Argon, Argon, Argon. Much later, Krypton.\n")),
            ("notes/Lab.md", &file("## Orders\n\nWe ordered Argon Krypton today.\n")),
        ]);
        let found = notes(dir.path(), &Query::parse("argon krypton"), 10);
        // History says the words most often, but nowhere together: last.
        assert_eq!(found.iter().map(|f| (f.note.as_str(), f.heading.as_str())).collect::<Vec<_>>(), [("Gases", "Prices"), ("Lab", "Orders"), ("Gases", "History")]);
        // And the section is shown by the line that has them together, a link's words too.
        let shown = text(&found[0].snippet);
        assert!(shown.contains("The lab's [Argon] [Krypton] costs more."), "{shown}");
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
        let moved = KYOTO.replace("## Ryokans to try", "## Budget\n\nNone yet.\n\n## Ryokans to try");
        let dir = journal(&[("notes/Kyoto trip.md", &moved), ("notes/Origami.md", "---\ndescription: Origami 4.5\nstatus: archived\n---\n\n## Themes\n\nA ryokan theme.\n")]);
        let hit = |note: &str, line, heading: &str| NoteHit { note: note.into(), line, heading: heading.into(), score: 0.5 };
        let query = Query::parse("ryokan");
        let words = notes(dir.path(), &query, 10);
        // The pod's lines are a little off: found by heading near the line.
        let meant = [hit("Kyoto trip", 1, "Where we stay"), hit("Kyoto trip", 5, "Ryokans to try"), hit("Kyoto trip", 0, ""), hit("Gone", 1, "Plans"), hit("Kyoto trip", 9, "No such heading")];
        let mixed = with_meaning(dir.path(), words, &meant, &query, 10, 3);
        let shown: Vec<(&str, usize, bool, bool)> = mixed.iter().map(|f| (f.note.as_str(), f.line, f.related, f.archived)).collect();
        // Found both ways first; by meaning alone after, its words not marked;
        // the archived last; one gone or not found here left out.
        assert_eq!(shown, [("Kyoto trip", 9, false, false), ("Kyoto trip", 1, false, false), ("Kyoto trip", 0, true, false), ("Origami", 1, false, true)]);
        assert!(mixed[2].snippet.iter().all(|p| !p.hit));
        assert_eq!(text(&mixed[2].snippet), "Our family trip to Kyoto and Nikko, February 16 to 21");
        // At most `related` by meaning alone.
        let only = with_meaning(dir.path(), Vec::new(), &meant, &Query::parse("stay"), 10, 1);
        assert_eq!(only.iter().map(|f| (f.line, f.heading.as_str(), f.related)).collect::<Vec<_>>(), [(1, "Where we stay", true)]);
    }

    #[test]
    fn reminders_are_found_by_words_or_by_the_time_said() {
        let list = "- [ ] 2026-11-09 09:00 Book the ryokan in Kyoto\n- [x] 2026-11-01 09:00 Ask Jane about the ryokan\n- [ ] 2026-11-08 18:00 Call mom\n";
        let dir = journal(&[("reminders/Default Reminders.md", list)]);
        let now = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap().and_hms_opt(12, 0, 0).unwrap();
        let found = reminders(dir.path(), &Query::parse("ryokan"), now, false, 10);
        let shown: Vec<(&str, bool, &str)> = found.iter().map(|f| (f.line.as_str(), f.done, f.label.as_str())).collect();
        assert_eq!(shown, [("- [ ] 2026-11-09 09:00 Book the ryokan in Kyoto", false, "Tomorrow 9:00"), ("- [x] 2026-11-01 09:00 Ask Jane about the ryokan", true, "Sun 1 Nov 9:00")]);
        assert_eq!(text(&found[0].snippet), "Book the [ryokan] in Kyoto");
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
