//! The search-notes guide's tool: the core's search by words (the same as
//! the app's search view), over the journal's index on the pod, mixed with
//! search by meaning when the pod has its model (docs/epics/done/search-by-meaning.md).
//! Each result is given whole (an entry with its thread, a section, a day's
//! notes), so the agent can answer from it without reading the day. One
//! found only by meaning is marked related: it has none of the words.

use std::{collections::HashMap, io};

use chrono::NaiveDate;
use serde_json::{Value, json};
use todayd_core::{
    daylinks,
    daylog::{DayLog, split_heading},
    memory,
    search::{Kind, Query, When, meaning, more},
    notes,
};

use super::{Lands, Bounds, Checked, Tool, day, day_words, fields, object, text};
use crate::server::PodJournal;

/// The results given, at most.
const MAX_RESULTS: usize = 12;
/// The results found by meaning alone given, at most: the agent reads them
/// and judges, so it gets more than the search view shows.
const MAX_RELATED: usize = 5;
/// The notes' sections given, at most, before the days' results (TOP-7).
const MAX_NOTES: usize = 3;
/// The reminders and the images found, at most (the developer,
/// 2026-11-08: the agent's search finds what the app's does).
const MAX_REMINDERS: usize = 5;
const MAX_IMAGES: usize = 5;
/// The facts given, at most, before everything else: what I asked to be
/// memorized is the answer when it matches (memory.rs, `FACTS`).
const MAX_FACTS: usize = 6;
/// The most of one result's text given; a longer one loses its end.
const MAX_RESULT: usize = 2_000;

/// How many of the logs proposed in a note's New a result lists, the latest ones.
const MAX_PROPOSED: usize = 8;

pub struct SearchJournal;

#[derive(Debug)]
pub struct SearchCall {
    words: String,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    today: NaiveDate,
}

impl Tool for SearchJournal {
    fn name(&self) -> &'static str {
        "search_journal"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Searches everything in my journal by words and by meaning, best matches first, recent ones favoured: every day's entries with their threads (your answers and research in them too), sections and day notes; my notes' documents by section, and the logs proposed to a note (<proposed>: not yet in its document, so not what the note says); my reminders; the images I added, by what they show; and the facts I asked you to memorize. Finds what I wrote in other words or in the other language too, marked related. Optionally only between two dates (then no notes). Read only."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "words": { "type": "string", "description": "A few words or a short phrase for what to find: words likely to be in the text, or what it was about." },
                "from": { "type": "string", "description": "Only from this day, as YYYY-MM-DD." },
                "to": { "type": "string", "description": "Only up to this day, as YYYY-MM-DD." },
            }),
            &["words"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["words", "from", "to"], self.name())?;
        let words = text(fields, "words").ok_or("search_journal takes words")?.trim().to_owned();
        let from = day(fields, "from", bounds.today)?;
        let to = day(fields, "to", NaiveDate::MAX)?.map(|to| to.min(bounds.today));
        if Query::parse(&words).is_empty() && from.is_none() && to.is_none() {
            return Err("Give words to search for".into());
        }
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err("from comes after to".into());
        }
        Ok(Box::new(SearchCall { words, from, to, today: bounds.today }))
    }
}

impl SearchCall {
    fn query(&self) -> Query {
        let mut query = Query::parse(&format!("{} ", self.words));
        if self.from.is_some() || self.to.is_some() {
            query.when = Some(When { phrase: 0..0, from: self.from.unwrap_or(NaiveDate::MIN), to: self.to.unwrap_or(self.today) });
        }
        query
    }
}

impl Checked for SearchCall {
    fn label(&self) -> String {
        let between = match (self.from, self.to) {
            (None, None) => String::new(),
            (Some(from), None) => format!(" since {}", day_words(from, self.today)),
            (None, Some(to)) => format!(" until {}", day_words(to, self.today)),
            (Some(from), Some(to)) => format!(" from {} to {}", day_words(from, self.today), day_words(to, self.today)),
        };
        format!("searched “{}”{between}", self.words)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let today = self.today.format("%Y-%m-%d").to_string();
        let index = journal.search_index()?;
        let query = self.query();
        let words = index.search(&query, &today, MAX_RESULTS).map_err(|e| io::Error::other(e.message))?;
        let (meant, meant_notes) = by_meaning(journal, &self.words, &today, query.when.as_ref());
        let hits = meaning::mix(&words, &meant, MAX_RESULTS, MAX_RELATED);
        let mut days: HashMap<String, DayLog> = HashMap::new();
        let mut found = String::new();
        let root = journal.journal.root();
        // Facts I had memorized, first, with any of the words: the file
        // isn't in the prompt, so this is how one is looked up.
        for fact in more::facts(root, &query, true, MAX_FACTS) {
            found.push_str(&fact_result(&fact.bullet));
        }
        // The notes' sections with every word first: a note is the
        // distilled answer, the days its raw material (TOP-7).
        // The notes already followed by their proposals: once a note, whatever its sections found.
        let mut proposed_said: Vec<String> = Vec::new();
        let notes_found = if query.when.is_some() { Vec::new() } else { more::with_meaning(root, index.notes(&query, MAX_RESULTS).map_err(|e| io::Error::other(e.message))?, &meant_notes, &query, MAX_NOTES, MAX_NOTES) };
        for t in notes_found {
            let Some((bytes, _)) = journal.store.read(&notes::path(&t.note))? else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let section = more::section_text(&text, t.line).replace("](../", "](");
            let what = if t.line == 0 { "its summary".to_owned() } else if t.heading.is_empty() { "its document's start".to_owned() } else { format!("section {}", t.heading) };
            let archived = if t.archived { ", archived" } else { "" };
            let archived = if t.related { format!("{archived}, related: found by meaning, with none of the words") } else { archived.to_owned() };
            // What the rest of the note holds, beside a section of it (TC-7).
            let summary = notes::meta(&text).summary;
            let summary = if t.line == 0 || summary.is_empty() { String::new() } else { format!("<summary>{summary}</summary>\n") };
            // What links to the note: the notes and days that use it (the link index, epic links).
            let linked: Vec<String> = journal.journal.links(|l| l.of_note(&t.note)).linked_from.iter().map(|f| f.title.replace('"', "'")).collect();
            let linked = if linked.is_empty() { String::new() } else { format!(" linked_from=\"{}\"", linked.join(", ")) };
            found.push_str(&format!("<note name=\"{}\" what=\"{what}{archived}\"{linked}>\n{summary}{}\n</note>\n", t.title.replace('"', "'"), cut(section.trim(), MAX_RESULT)));
            // The logs proposed in its New, by me or the agent, not yet in its document (epic links:
            // a proposal is no link, so not what the note says): each log's line, the latest last.
            if !proposed_said.contains(&t.note) {
                proposed_said.push(t.note.clone());
                let proposed: Vec<notes::Logged> = notes::new_items(&text).into_iter().filter(|l| !l.left_out).collect();
                if !proposed.is_empty() {
                    let from = proposed.len().saturating_sub(MAX_PROPOSED);
                    let rows: String = proposed[from..].iter().map(|l| format!("- [{}]({}){}\n", l.label, l.target, if l.line.is_empty() { String::new() } else { format!(": {}", l.line) })).collect();
                    let more = if from > 0 { format!("({from} earlier ones are left out)\n") } else { String::new() };
                    found.push_str(&format!("<proposed note=\"{}\">\n{more}{rows}</proposed>\n", t.title.replace('"', "'")));
                }
            }
        }
        // Reminders by words, the open and soonest first.
        let now = chrono::Local::now().naive_local();
        for r in more::reminders(root, &query, now, false, MAX_REMINDERS) {
            let when = if r.label.is_empty() { "no time".to_owned() } else { r.label.clone() };
            let done = if r.done { ", done" } else { "" };
            found.push_str(&format!("<reminder list=\"{}\" when=\"{when}{done}\">\n{}\n</reminder>\n", r.list.replace('"', "'"), cut(r.line.trim(), MAX_RESULT)));
        }
        // Images by what they show, as read once (`images::about`): the entry linking one is in its day.
        for image in more::images(root, &query, MAX_IMAGES) {
            let words = if image.about.text.is_empty() { String::new() } else { format!("\nIts words: {}", image.about.text) };
            found.push_str(&format!("<image path=\"{}\" day=\"{}\" kind=\"{}\">\n{}{}\n</image>\n", image.path, image.date, image.about.kind, image.about.summary, cut(&words, MAX_RESULT)));
        }
        for hit in hits {
            if !days.contains_key(&hit.date) {
                let Some((bytes, _)) = journal.store.read(&format!("{}.md", hit.date))? else { continue };
                days.insert(hit.date.clone(), DayLog::parse(&String::from_utf8_lossy(&bytes)));
            }
            let log = &days[&hit.date];
            let i = hit.ordinal as usize;
            // Changed since it was indexed: left out, as the app does.
            let (what, link, body) = match hit.kind {
                Kind::Entry => match log.entries.get(i) {
                    Some(entry) => (format!("entry at {}", entry.created), daylinks::entry_target(&hit.date, &entry.created), entry.text()),
                    None => continue,
                },
                Kind::Section => match log.sections.get(i) {
                    Some(section) => {
                        let title = split_heading(&section.body).0.trim().trim_start_matches('#').trim();
                        let what = format!("section {}", if title.is_empty() { &section.fields.id } else { title });
                        (what, daylinks::section_target(&hit.date, &section.fields.id), section.body.clone())
                    }
                    None => continue,
                },
                Kind::Preamble => ("the day's notes".into(), daylinks::day_target(&hit.date), log.preamble.clone()),
                Kind::File => continue,
            };
            let date = NaiveDate::parse_from_str(&hit.date, "%Y-%m-%d").map_or(hit.date.clone(), |d| d.format("%Y-%m-%d %a").to_string());
            let partial = if !hit.words {
                ", related: found by meaning, with none of the words"
            } else if hit.partial {
                ", with only some of the words"
            } else {
                ""
            };
            // The notes whose document links it (the link index, epic links): where what it says was
            // gathered. Not a note it is only proposed to.
            let held: Vec<String> = journal.journal.links(|l| l.back(&link).into_iter().filter(|b| b.link.target == link && b.from.note().is_some() && !b.from.index).map(|b| b.from.title.replace('"', "'")).collect());
            let held: Vec<String> = held.into_iter().fold(Vec::new(), |mut all, t| {
                if !all.contains(&t) {
                    all.push(t);
                }
                all
            });
            let in_notes = if held.is_empty() { String::new() } else { format!(" in_notes=\"{}\"", held.join(", ")) };
            found.push_str(&format!("<result day=\"{date}\" what=\"{what}{partial}\" link=\"{link}\"{in_notes}>\n{}\n</result>\n", cut(body.trim(), MAX_RESULT)));
        }
        Ok(if found.is_empty() { "Nothing found.".into() } else { found })
    }
}

/// The results by meaning, the days' and the notes' sections', if the pod
/// has its model and the query could be embedded; otherwise none, and the
/// search is by words alone. Blocks (a tool's run is on a blocking thread).
fn by_meaning(journal: &PodJournal, words: &str, today: &str, when: Option<&When>) -> (Vec<meaning::MeaningHit>, Vec<meaning::NoteHit>) {
    let Some(embedder) = journal.embedder() else { return Default::default() };
    let found = (|| -> io::Result<(Vec<meaning::MeaningHit>, Vec<meaning::NoteHit>)> {
        let vectors = journal.vectors(embedder.profile())?;
        let query = tokio::runtime::Handle::current().block_on(embedder.embed_query(words))?;
        let days = vectors.search(&query, today, when, MAX_RESULTS).map_err(|e| io::Error::other(e.message))?;
        Ok((days, vectors.search_notes(&query, MAX_RESULTS)))
    })();
    found.unwrap_or_else(|e| {
        eprintln!("todayd: search by meaning in {} failed, words only: {e}", journal.id());
        Default::default()
    })
}

/// The start of `text`, at most `max` bytes of it, saying so when cut.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n(the rest is left out)", &text[..end])
}

/// A fact as a search gives it: the file's link, the post it came from as
/// a day link from the journal's root (the file's own is from `memory/`, so
/// `../`, which copied into a day pointed outside the journal), and its line
/// without that link, as the prompt gives Facts: what `remember` takes to
/// change or forget it, found by its words. The file's link since
/// 2026-12-04: an agent asked for it wrote `memory/facts.md`.
fn fact_result(bullet: &str) -> String {
    let source = memory::parse_line(bullet, 1).and_then(|m| m.source).map(|s| match &s.anchor {
        Some(anchor) => format!(" from=\"{}.md#{anchor}\"", s.date),
        None => format!(" from=\"{}\"", daylinks::day_target(&s.date)),
    });
    let line = memory::without_sources(bullet);
    format!("<fact link=\"{}\"{}>\n{}\n</fact>\n", memory::path(memory::FACTS).replace(' ', "%20"), source.unwrap_or_default(), cut(line.trim_end(), MAX_RESULT))
}

#[cfg(test)]
mod tests {
    use super::super::{check, tests::bounds};
    use super::*;

    #[test]
    fn a_fact_comes_with_its_files_link_and_its_post_from_the_journals_root() {
        assert_eq!(
            fact_result("- The door code is 4411 ([from](../2026-11-13.md#12:04))"),
            "<fact link=\"memory/Facts.md\" from=\"2026-11-13.md#12:04\">\n- The door code is 4411\n</fact>\n"
        );
        // One brought in without a post, from my Keep notes.
        assert_eq!(fact_result("- **아파트 출입 코드:** `#1234`"), "<fact link=\"memory/Facts.md\">\n- **아파트 출입 코드:** `#1234`\n</fact>\n");
    }

    #[test]
    fn words_and_days_up_to_today() {
        let b = bounds(&["search-notes"]);
        let search = |input: Value| check("search_journal", &input, &b).map(|c| c.label());
        assert_eq!(search(json!({ "words": "dentist" })), Ok("searched “dentist”".into()));
        assert_eq!(search(json!({ "words": "dentist", "from": "2026-10-01", "to": "2026-12-01" })), Ok("searched “dentist” from Thu, Oct 1 to today".into()));
        assert!(search(json!({ "words": "  " })).is_err());
        assert!(search(json!({ "words": "dentist", "from": "2026-12-01" })).is_err());
        assert!(search(json!({ "words": "dentist", "from": "2026-10-05", "to": "2026-10-01" })).is_err());
        assert!(search(json!({ "words": "dentist", "path": "/" })).is_err());
        assert!(search(json!({ "words": 3 })).is_err());
    }
}
