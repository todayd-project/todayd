//! Search beyond the days (docs/epics/done/topics.md, TOP-7): my notes'
//! documents, a heading's section as one result, and my reminders, one
//! line each. Shown over the days' results, notes first.
//!
//! The notes and the articles are found through the index (`beyond`),
//! which holds their words; what is here shows a result from its file
//! (its snippet, its title) and mixes in what the pod found by meaning.
//! The reminders and the facts are a few small files, read and matched at
//! each search. A result has every word of the query, matched as the
//! index matches (`Term::matches`).

use std::{fs, path::Path};

use chrono::NaiveDateTime;
use serde::Serialize;

use std::collections::HashMap;

use super::{Piece, found::snippet_of, meaning::NoteHit, query::Query, words};
use crate::{articles, memory, reminders, notes, plans};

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

/// What a note itself is found by: its title as a heading, over its summary.
pub(super) fn top_of(title: &str, summary: &str) -> String {
    format!("# {title}\n{summary}")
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
pub(super) fn sections(doc: &str) -> Vec<(usize, &str)> {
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
pub(super) fn heading_of(section: &str) -> String {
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

/// A note's file as the results found in it are shown from: read into
/// its sections once, however many of them were found.
pub(super) struct Opened {
    meta: notes::Meta,
    /// Its document as its page has it, and each section's line and place in it.
    doc: String,
    sections: Vec<(usize, std::ops::Range<usize>)>,
}

impl Opened {
    pub(super) fn of(text: &str) -> Self {
        let doc = notes::document(text);
        let start = doc.as_ptr() as usize;
        let sections = sections(&doc).into_iter().map(|(line, section)| (line, section.as_ptr() as usize - start..section.as_ptr() as usize - start + section.len())).collect();
        Opened { meta: notes::meta(text), doc, sections }
    }

    /// The section of note `name` the index found at `line` (`SearchIndex::notes`),
    /// as the file has it now: `line` 0 the note itself, by its title and
    /// summary. `None` when the file has no such section any more (changed
    /// since it was indexed: the next search reads it again).
    pub(super) fn found(&self, name: &str, line: usize, query: &Query) -> Option<NoteFound> {
        let meta = &self.meta;
        let title = notes::title_of(name, meta).to_owned();
        let (heading, snippet) = if line == 0 {
            (String::new(), snippet_of(&top_of(&title, &meta.summary), true, query))
        } else {
            let section = without_links(&self.doc[self.sections.iter().find(|(at, _)| *at == line)?.1.clone()]);
            let heading = heading_of(&section);
            let snippet = snippet_of(&section, !heading.is_empty(), query);
            (heading, snippet)
        };
        Some(NoteFound { note: name.to_owned(), title, color: meta.color.clone(), archived: meta.status == notes::Status::Archived, heading, line, snippet, summary: meta.summary.clone(), related: false })
    }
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

/// An article the index found (`SearchIndex::articles`), as its file has
/// it now: its snippet from the passage that says most of what was asked,
/// the most of the query's words, then the most matches.
pub(super) fn article_found(name: &str, text: &str, query: &Query) -> ArticleFound {
    let meta = articles::meta(text);
    let body = without_links(articles::body(text));
    let passages: Vec<(usize, &str)> = body.split("\n\n").filter(|p| !p.trim_start().starts_with("![")).map(|p| (query.held(p), p)).filter(|(terms, _)| *terms > 0).collect();
    // The matches are counted in those alone that have the most of the words; of equals, the first.
    let most = passages.iter().map(|(terms, _)| *terms).max().unwrap_or(0);
    let passage = passages.into_iter().filter(|(terms, _)| *terms == most).map(|(_, p)| (query.find(p).len(), p)).max_by(|a, b| a.0.cmp(&b.0).then(std::cmp::Ordering::Greater)).map(|(_, p)| p);
    let snippet = match passage {
        Some(passage) => snippet_of(passage.trim(), false, query),
        None => snippet_of(&meta.title, false, query),
    };
    ArticleFound { article: name.to_owned(), title: meta.title.clone(), site: meta.site.clone(), minutes: meta.minutes(), read: meta.read.is_some(), snippet }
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

/// A row of a week's plan found (docs/areas/plan.md).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanFound {
    /// The week's first day: its plan's file.
    pub week: String,
    /// The day whose list has the row; `None` in the week's own list.
    pub day: Option<String>,
    /// Where it is, in words: `Mon, Dec 28`, or the week (`Dec 27 – Jan 2`).
    pub label: String,
    /// Its line as written, to find it on the plan's page.
    pub line: String,
    pub done: bool,
    pub snippet: Vec<Piece>,
}

/// The words of a row of a plan, and whether it is ticked; `None` for a line with no words.
fn plan_row(line: &str) -> Option<(&str, bool)> {
    let item = line.trim_start().strip_prefix("- ")?;
    let (words, done) = match item.get(..4) {
        Some("[ ] ") => (&item[4..], false),
        Some("[x] " | "[X] ") => (&item[4..], true),
        _ => (item, false),
    };
    let words = words.trim();
    (!words.is_empty() && words != "[ ]").then_some((words, done))
}

/// The rows of the weeks' plans with every word of `query` (or, when it
/// says a time, those of its days), open before done, the latest day
/// first; at most `limit`. The plans are a few small files (one a week),
/// read and matched at each search, as the reminders are. A row of a day
/// that has come is left out where the day's own file has it (its "Today"
/// section shows the plan): the days' results find it there.
pub fn plans(root: &Path, query: &Query, today: &str, limit: usize) -> Vec<PlanFound> {
    if query.is_empty() {
        return Vec::new();
    }
    let Ok(items) = fs::read_dir(root.join(plans::FOLDER)) else { return Vec::new() };
    let mut found: Vec<(String, PlanFound)> = Vec::new();
    for item in items.flatten() {
        let Ok(file) = item.file_name().into_string() else { continue };
        let Some(first) = file.strip_suffix(".md").and_then(|week| crate::journal::parse_date(week).ok()) else { continue };
        let Ok(text) = fs::read_to_string(item.path()) else { continue };
        let week = first.to_string();
        let cards = std::iter::once((None, first, plans::title(first))).chain(plans::days(first).map(|day| (Some(day.to_string()), day, day.format("%a, %b %-d").to_string())));
        for (day, date, label) in cards {
            // A time said: the days in it; the week's own list when its week reaches into it.
            if let Some(when) = &query.when {
                let last = if day.is_some() { date } else { plans::days(first).last().unwrap_or(date) };
                if date > when.to || last < when.from {
                    continue;
                }
            }
            let Some(list) = plans::block(&text, day.as_deref().unwrap_or(plans::WEEK)) else { continue };
            let mut in_day: Option<String> = None;
            for line in list.lines() {
                let Some((words, done)) = plan_row(line) else { continue };
                if score(query, words).is_none() {
                    continue;
                }
                if let Some(day) = day.as_deref().filter(|day| *day <= today) {
                    let written = in_day.get_or_insert_with(|| fs::read_to_string(root.join(format!("{day}.md"))).unwrap_or_default());
                    if written.lines().any(|l| plan_row(l).is_some_and(|(w, _)| w == words)) {
                        continue;
                    }
                }
                found.push((date.to_string(), PlanFound { week: week.clone(), day: day.clone(), label: label.clone(), line: line.trim_end().to_owned(), done, snippet: snippet_of(&without_links(words), false, query) }));
            }
        }
    }
    found.sort_by(|(a, x), (b, y)| x.done.cmp(&y.done).then(b.cmp(a)).then(x.day.is_some().cmp(&y.day.is_some())));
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

    /// The notes found in the journal at `root`, through an index made for the asking.
    fn notes(root: &Path, query: &Query, limit: usize) -> Vec<NoteFound> {
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), root).unwrap();
        index.catch_up().unwrap();
        index.notes(query, limit).unwrap()
    }

    /// The articles likewise.
    fn articles(root: &Path, query: &Query, limit: usize) -> Vec<ArticleFound> {
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), root).unwrap();
        index.catch_up().unwrap();
        index.articles(query, limit).unwrap()
    }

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
    fn the_index_follows_the_notes_as_their_files_change() {
        let file = |text: &str| format!("---\nstatus: active\n---\n\n## Plants\n\n{text}\n");
        let dir = journal(&[("notes/Garden.md", &file("Tomatoes by the wall.")), ("notes/Shed.md", &file("A spade and tomatoes' stakes."))]);
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        assert_eq!(index.catch_up().unwrap(), 2);
        let found = |index: &crate::search::SearchIndex, query: &str| index.notes(&Query::parse(&format!("{query} ")), 10).unwrap().into_iter().map(|f| (f.note, text(&f.snippet))).collect::<Vec<_>>();
        assert_eq!(found(&index, "tomatoes").len(), 2);
        // Nothing changed: nothing read again.
        assert_eq!(index.catch_up().unwrap(), 0);
        // Written again, removed and made between two searches: the next catch-up reads those three.
        fs::write(dir.path().join("notes/Garden.md"), file("Courgettes by the wall, no nightshades this year.")).unwrap();
        fs::remove_file(dir.path().join("notes/Shed.md")).unwrap();
        fs::write(dir.path().join("notes/Pond.md"), file("Courgettes won't grow here.")).unwrap();
        assert_eq!(index.catch_up().unwrap(), 3);
        assert_eq!(found(&index, "tomatoes"), []);
        let courgettes = [("Garden".to_owned(), "[Courgettes] by the wall, no nightshades this year.".to_owned()), ("Pond".to_owned(), "[Courgettes] won't grow here.".to_owned())];
        assert_eq!(found(&index, "courgettes"), courgettes);
        // Opened again: what it had is still there, and no file is read.
        drop(index);
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        assert_eq!(index.catch_up().unwrap(), 0);
        assert_eq!(found(&index, "courgettes"), courgettes);
    }

    #[test]
    fn the_notes_index_is_made_anew_alone_when_it_is_damaged() {
        let dir = journal(&[("2026-03-02.md", "## 09:00

Tomatoes sown.
"), ("notes/Garden.md", "---\nstatus: active\n---\n\n## Plants\n\nTomatoes by the wall.\n")]);
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        assert_eq!(index.catch_up().unwrap(), 2);
        drop(index);
        // Its folder with nothing readable in it: the notes are read again, the days are not.
        let folder = walk(cache.path()).into_iter().find(|path| path.ends_with("beyond")).expect("the notes' index has a folder of its own");
        fs::write(folder.join("meta.json"), "not an index").unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        assert_eq!(index.catch_up().unwrap(), 1);
        assert_eq!(index.notes(&Query::parse("tomatoes "), 10).unwrap().len(), 1);
        assert_eq!(index.search(&Query::parse("tomatoes "), "2026-03-03", 10).unwrap().len(), 1);
    }

    /// Every folder under `dir`.
    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_dir()) {
            out.push(entry.path());
            out.extend(walk(&entry.path()));
        }
        out
    }

    #[test]
    fn a_note_is_read_again_when_a_title_over_it_changes() {
        let file = |text: &str| format!("---\nstatus: active\n---\n\n{text}");
        let index_file = |title: &str, rows: &str| format!("---\nkind: index\ntitle: {title}\n---\n\n{rows}");
        let dir = journal(&[
            ("notes/index.md", "---\nkind: index\n---\n\n- [Trips](Trips.md)\n"),
            ("notes/Trips.md", &index_file("Porto", "- [Trams](Trams.md)\n")),
            ("notes/Trams.md", &file("## Fares\n\nA day pass.\n")),
            ("notes/Boots.md", &file("## Fares\n\nNone.\n")),
        ]);
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        index.catch_up().unwrap();
        let found = |query: &str| index.notes(&Query::parse(&format!("{query} ")), 10).unwrap().into_iter().map(|f| (f.note, f.heading)).collect::<Vec<_>>();
        assert_eq!(found("porto fares"), [("Trams".to_owned(), "Fares".to_owned())]);
        // The index over it renamed: the note under it is read again, its own file as it was; no other note is.
        fs::write(dir.path().join("notes/Trips.md"), index_file("Lisbon", "- [Trams](Trams.md)\n")).unwrap();
        assert_eq!(index.catch_up().unwrap(), 2);
        assert_eq!(found("porto fares"), []);
        assert_eq!(found("lisbon fares"), [("Trams".to_owned(), "Fares".to_owned())]);
        // Filed under it too: found by it from then on.
        fs::write(dir.path().join("notes/Trips.md"), index_file("Lisbon", "- [Trams](Trams.md)\n- [Boots](Boots.md)\n")).unwrap();
        assert_eq!(index.catch_up().unwrap(), 2);
        assert_eq!(found("lisbon fares"), [("Boots".to_owned(), "Fares".to_owned()), ("Trams".to_owned(), "Fares".to_owned())]);
    }

    #[test]
    fn the_index_follows_the_articles_and_many_results_of_one_score_are_in_their_names_order() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("articles")).unwrap();
        let put = |name: &str, body: &str| {
            let meta = articles::Meta { url: format!("https://a.example/{}", name.replace(' ', "-")), title: name.to_owned(), site: "Example".into(), kept: Some(notes::today()), ..Default::default() };
            fs::write(dir.path().join(articles::path(name)), articles::file(&meta, body)).unwrap()
        };
        put("Kites", "A primer on kites.");
        let cache = tempfile::tempdir().unwrap();
        let index = crate::search::SearchIndex::open(cache.path(), dir.path()).unwrap();
        index.catch_up().unwrap();
        let found = |query: &str| index.articles(&Query::parse(&format!("{query} ")), 10).unwrap().into_iter().map(|f| f.article).collect::<Vec<_>>();
        assert_eq!(found("primer"), ["Kites"]);
        put("Kites", "A history of kites.");
        put("Sails", "A primer on sails.");
        assert_eq!(index.catch_up().unwrap(), 2);
        assert_eq!((found("primer"), found("history")), (vec!["Sails".to_owned()], vec!["Kites".to_owned()]));
        fs::remove_file(dir.path().join(articles::path("Sails"))).unwrap();
        index.catch_up().unwrap();
        assert_eq!(found("primer"), Vec::<String>::new());

        // Thirty notes with the word once each, all of one score: the first five by name, though
        // their names start alike for longer than the index keeps as a number.
        let notes_dir = tempfile::tempdir().unwrap();
        fs::create_dir(notes_dir.path().join("notes")).unwrap();
        for n in (0..30).rev() {
            fs::write(notes_dir.path().join(format!("notes/Meeting notes {n:02}.md")), "---\nstatus: active\n---\n\n## Agenda\n\nThe harbour.\n").unwrap();
        }
        let found: Vec<String> = notes(notes_dir.path(), &Query::parse("harbour "), 5).into_iter().map(|f| f.note).collect();
        assert_eq!(found, ["Meeting notes 00", "Meeting notes 01", "Meeting notes 02", "Meeting notes 03", "Meeting notes 04"]);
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
    fn rows_of_the_weeks_plans_are_found_where_no_day_has_them() {
        let plan = "<!-- section week color=blue -->\n## This week\n- [ ] Renew the passport\n- [x] Passport photos\n\
                    <!-- section 2026-10-19 color=green -->\n## Monday, Oct 19\n- [ ] Passport office hours\n\
                    <!-- section 2026-10-22 color=green -->\n## Thursday, Oct 22\n- [ ] Post the passport form\n- [ ] \n";
        let day = "<!-- section today plugin=plan -->\n## Today\n- [x] Passport office hours\n<!-- entry 09:00 -->\nWent early.\n";
        let dir = journal(&[("plans/2026-10-18.md", plan), ("2026-10-19.md", day), ("plans/notes.md", "- [ ] passport\n")]);
        let found = plans(dir.path(), &Query::parse("passport"), "2026-10-20", 10);
        let shown: Vec<(&str, Option<&str>, &str, bool)> = found.iter().map(|f| (f.label.as_str(), f.day.as_deref(), f.line.as_str(), f.done)).collect();
        // Monday's row is in Monday's file: the days find it. Open before done, the latest day first.
        assert_eq!(shown, [
            ("Thu, Oct 22", Some("2026-10-22"), "- [ ] Post the passport form", false),
            ("Oct 18 – 24", None, "- [ ] Renew the passport", false),
            ("Oct 18 – 24", None, "- [x] Passport photos", true),
        ]);
        assert_eq!((found[0].week.as_str(), text(&found[0].snippet).as_str()), ("2026-10-18", "Post the [passport] form"));
        // A time said: the rows of its days, and the list of a week that reaches into it.
        let said = Query::with_dates("october 22", NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(), chrono::Weekday::Sun);
        let labels = |q: &Query| plans(dir.path(), q, "2026-10-20", 10).iter().map(|f| f.label.clone()).collect::<Vec<_>>();
        assert!(labels(&said).contains(&"Thu, Oct 22".to_owned()) && !labels(&said).contains(&"Mon, Oct 19".to_owned()), "{:?}", labels(&said));
        assert!(plans(dir.path(), &Query::parse(""), "2026-10-20", 10).is_empty());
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
