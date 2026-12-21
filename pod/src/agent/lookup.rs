//! A search's answer (docs/epics/search-answers.md, ASK-4): what I typed
//! in the app's search, answered in a sentence from the results it shows.
//!
//! One call to the conversation model, with no tools and none of a
//! thread's conversation (`Agent::read_for`), its cost kept as `search`:
//!
//! 1. the device says which results it shows (`SearchAsk::shown`: a day's
//!    entry or section, a note's section; no text), and the pod adds what
//!    its own search finds that a page of results leaves out (`gathered`,
//!    2026-12-18): the two as one list, a result found both ways first;
//! 2. each is read from the pod's copy of the journal, an entry with its
//!    whole thread (an answer is often in a reply of the agent's, which a
//!    search by meaning doesn't embed), cut around the query's words when
//!    long; the first `MAX_PASSAGES`, numbered, then Facts as one more,
//!    and About me, which is never a source;
//! 3. the model answers naming passages by number, `[2]`, or says `NONE`;
//! 4. code writes the links in the numbers' place. An answer naming no
//!    passage it was given isn't shown, nor one with a web address that is
//!    in none of them: no address is the model's own.
//!
//! No gate by the decision model in front (the epic, Shape): it reads at
//! this model's price, and rates what is on the subject, not what answers.

use std::{collections::HashMap, path::Path, sync::Arc, sync::LazyLock};

use chrono::NaiveDate;
use regex::Regex;
use todayd_core::{
    daylinks,
    daylog::{DayLog, split_heading},
    memory, notes,
    search::{Kind, Query, SearchIndex, meaning::Vectors, more},
    sync::api::{SearchAnswer, SearchAsk, Shown},
};

use super::{Agent, memory as remembered};
use crate::server::PodJournal;

/// The most results read for an answer.
const MAX_PASSAGES: usize = 20;
/// The most characters of one result: the first `DEEP` as ranked are read
/// deep, a thread's later replies with them, the rest for what is around
/// the words searched; about 13,000 tokens a call at the most. Until the
/// first measure (2026-12-12, `examples/search_answers.rs`) every result
/// was cut at 2,000: asked which tools I compared, the answer named the
/// four of a thread's start and missed the fifth, added six replies down.
const MAX_DEEP: usize = 6_000;
const MAX_PASSAGE: usize = 1_500;
const DEEP: usize = 5;
/// The longest query answered: a question, not a pasted text.
pub const MAX_QUERY: usize = 500;
/// A few sentences, and the thinking before them, which counts in the
/// same limit: at 400 the first measure got an empty answer one time in
/// four, the limit reached before a word was written (2026-12-12).
pub const ANSWER_TOKENS: u32 = 1_500;

pub const SYSTEM: &str = "I typed a few words or a question into the search of my own journal: my daily log and my notes. You are given what the search found, as numbered passages, and you say the answer if they hold it.

- Answer from the passages only: never from what you know yourself. About me says who the people and things I name are; it is not a source.
- Say the fact first, in one to three sentences, in the language of what I typed. No greeting, no \"based on the passages\", no question back.
- Put what I asked for in bold, once: the few words that are the answer (**Friday, March 6 at 10:15 AM**, a name, a number), never a whole sentence and nothing else.
- After each thing you say, name the passage it is from by its number in square brackets: [2]. Every answer names at least one.
- In a passage, a reply marked `by a1` or another `a` and a number was written by my assistant in my journal: what it found then counts as much as what I wrote.
- Each passage has its day; `now` is the present. \"Latest\", \"last\" and \"next\" are counted from them: of two passages that both fit, the later day is the latest.
- Write no web address unless it is in a passage, copied exactly.
- A question about the world is answered the same way: from a passage, when my journal has the answer (I asked it before, or wrote it down), and not otherwise.
- If the passages don't hold the answer, or what I typed asks nothing (a word or two I am only looking up), answer with the one word NONE. A guess is worse than NONE: the results are shown under your answer either way.";

/// The answer to `ask.query` from the results `ask.shown`, or none.
pub async fn answer(agent: &Agent, journal: &Arc<PodJournal>, ask: &SearchAsk) -> Result<SearchAnswer, String> {
    let ready = agent.ready().map_err(|e| e.to_string())?.ok_or("The agent has no key yet")?;
    let read = |path: &str| Ok(journal.store.read(path)?.map(|(bytes, _)| String::from_utf8_lossy(&bytes).into_owned()));
    let ask = &SearchAsk { shown: own(journal, ask).await, ..ask.clone() };
    let passages = passages(&read, ask).map_err(|e| e.to_string())?;
    if passages.is_empty() {
        return Ok(SearchAnswer { answer: None });
    }
    let mut passages = passages;
    let about = remembered::about_me(journal, &ready).unwrap_or_default();
    if ready.remembers() {
        passages.extend(facts_for(remembered::read(journal, memory::FACTS).ok().flatten().map(|(t, _)| t).unwrap_or_default().as_str(), journal.journal.root(), &ask.query));
    }
    let text = request(ask, &about, &passages);
    let said = agent.read_for(&ready, "search", SYSTEM, text, ANSWER_TOKENS, journal.id(), "search").await.map_err(|f| f.0)?;
    Ok(SearchAnswer { answer: linked(&said, &passages) })
}

/// How long an answer waits for the pod's own search (`gathered`): the
/// question embedded (35 ms measured) and two lists read from what is in
/// memory. Past it, as when the pod's model embeds a day and the question
/// waits behind it, or the index is being made, the results the device
/// shows are read alone, as until 2026-12-18: an answer is never later
/// than this for it.
const OWN_WAIT: std::time::Duration = std::time::Duration::from_millis(400);

/// The results the device shows and the pod's own, in one list
/// (`gathered`); the device's alone when the pod's search fails or isn't
/// done within `OWN_WAIT`.
async fn own(journal: &Arc<PodJournal>, ask: &SearchAsk) -> Vec<Shown> {
    let (j, a) = (journal.clone(), ask.clone());
    let searched = async move {
        // The question as the pod's model sees it; none without a model, or when it fails.
        let typed = match j.embedder() {
            Some(embedder) => embedder.embed_query(a.query.trim()).await.ok().map(|typed| (embedder.profile(), typed)),
            None => None,
        };
        tokio::task::spawn_blocking(move || -> std::io::Result<Vec<Shown>> {
            let index = j.search_index()?;
            let vectors = typed.as_ref().and_then(|(profile, _)| j.vectors(profile).ok());
            let root = j.journal.root();
            // The device's day, as its `now` starts with it.
            let today = a.now.get(..10).filter(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok()).map_or_else(|| todayd_core::journal::today(todayd_core::settings::read(root).day_start), str::to_owned);
            let meant = vectors.as_deref().zip(typed.as_ref().map(|(_, typed)| typed.as_slice()));
            Ok(gathered(&a, &Own { index: &index, root, today: &today, week_start: todayd_core::settings::read(root).week_start, meant }))
        })
        .await
        .map_err(std::io::Error::other)?
    };
    match tokio::time::timeout(OWN_WAIT, searched).await {
        Ok(Ok(shown)) => shown,
        Ok(Err(e)) => {
            eprintln!("todayd: an answer's own search of {} failed, the results shown alone: {e}", journal.id());
            ask.shown.clone()
        }
        Err(_) => ask.shown.clone(),
    }
}

/// A result as the model reads it and as an answer links it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    /// Its attributes in the prompt: `day="2026-12-11 Fri" what="entry at 23:14"`.
    pub said: String,
    /// The words a link to it shows: `Dec 11, 23:14`, a note's title.
    pub label: String,
    /// Where the link goes, as a day or a note writes it.
    pub target: String,
    pub text: String,
}

/// The Facts file as one more passage, after the results: a fact answers
/// in a line, and an answer read from it links the file, as the agent
/// links it (`memory::link`). None when it is empty.
pub fn facts(file: &str) -> Option<Passage> {
    let text = memory::without_sources(file.trim());
    (!text.trim().is_empty()).then(|| Passage { said: "file=\"Facts\" what=\"facts I had memorized\"".into(), label: memory::FACTS.name.into(), target: memory::path(memory::FACTS).replace(' ', "%20"), text: text.trim().to_owned() })
}

/// The results shown, read from the journal (`read`: a file of it by its
/// path, `None` when it has none; the pod's store, or a folder for
/// `examples/search_answers.rs`): the first `MAX_PASSAGES` that are still
/// there (one changed since the device searched is left out).
pub fn passages(read: &dyn Fn(&str) -> std::io::Result<Option<String>>, ask: &SearchAsk) -> std::io::Result<Vec<Passage>> {
    let query = Query::parse(&ask.query);
    let mut days: HashMap<String, DayLog> = HashMap::new();
    let mut out: Vec<Passage> = Vec::new();
    for shown in &ask.shown {
        if out.len() >= MAX_PASSAGES {
            break;
        }
        let passage = match shown {
            Shown::Day { date, kind, ordinal } => {
                // A date is a file's name here: nothing else is read by it.
                let Ok(day) = NaiveDate::parse_from_str(date, "%Y-%m-%d") else { continue };
                if !days.contains_key(date) {
                    let Some(text) = read(&format!("{date}.md"))? else { continue };
                    days.insert(date.clone(), DayLog::parse(&text));
                }
                let log = &days[date];
                let i = *ordinal as usize;
                let on = day.format("%b %-d").to_string();
                let (what, label, target, body) = match kind {
                    Kind::Entry => match log.entries.get(i) {
                        Some(entry) => (format!("entry at {}", entry.created), format!("{on}, {}", entry.created), daylinks::entry_target(date, &entry.created), entry.text()),
                        None => continue,
                    },
                    Kind::Section => match log.sections.get(i) {
                        Some(section) => {
                            let title = split_heading(&section.body).0.trim().trim_start_matches('#').trim().to_owned();
                            let title = if title.is_empty() { section.fields.id.clone() } else { title };
                            (format!("section {title}"), format!("{on}, {title}"), daylinks::section_target(date, &section.fields.id), section.body.clone())
                        }
                        None => continue,
                    },
                    Kind::Preamble => ("the day's notes".to_owned(), on.clone(), daylinks::day_target(date), log.preamble.clone()),
                    Kind::File => continue,
                };
                Passage { said: format!("day=\"{}\" what=\"{}\"", day.format("%Y-%m-%d %a"), plain(&what)), label, target, text: body.trim().to_owned() }
            }
            Shown::Note { note, line } => {
                if !notes::is_name(note) {
                    continue;
                }
                let Some(text) = read(&notes::path(note))? else { continue };
                let meta = notes::meta(&text);
                let title = if meta.title.is_empty() { note.clone() } else { meta.title };
                // As a day links a note; a note's own links to days start a folder up.
                let section = more::section_text(&text, *line).replace("](../", "](");
                Passage { said: format!("note=\"{}\"", plain(&title)), label: title, target: notes::path(note).replace(' ', "%20"), text: section.trim().to_owned() }
            }
        };
        if !passage.text.is_empty() {
            out.push(passage);
        }
    }
    for (n, passage) in out.iter_mut().enumerate() {
        passage.text = around(&passage.text, &query, most(n));
    }
    Ok(out)
}

/// The most facts given from a Facts file too long to give whole.
const MAX_FACTS: usize = 10;

/// `facts` for what was `typed`: the file whole while it is as small as
/// an agent's prompt takes it (`FACTS_GIVEN`), and past that only the
/// facts the typed words find in the journal at `root` (`more::facts`,
/// loosely, as the agent's own lookup), the best `MAX_FACTS`. The file has
/// no limit, and until 2026-12-21 every answer was given all of it: the one
/// part of the call that grew with the journal.
pub fn facts_for(file: &str, root: &Path, typed: &str) -> Option<Passage> {
    if memory::without_sources(file.trim()).chars().count() <= remembered::FACTS_GIVEN {
        return facts(file);
    }
    let found = more::facts(root, &Query::parse(typed), true, MAX_FACTS);
    facts(&found.iter().map(|f| f.bullet.as_str()).collect::<Vec<_>>().join("\n"))
}

/// A name inside an attribute's or a link's quotes and brackets.
fn plain(text: &str) -> String {
    text.replace(['"', '[', ']', '\n'], " ")
}

/// How much of the result at place `n` (from 0) is read. One budget spent
/// down the list (every result to `MAX_PASSAGE`, the rest of 30,000 or
/// 40,000 characters on the first ones) was measured 2026-12-18 and left:
/// an eighth to a third more to read, and no more answers right.
fn most(n: usize) -> usize {
    if n < DEEP { MAX_DEEP } else { MAX_PASSAGE }
}

/// `text` whole, or the `most` characters of it that hold the most of
/// the query's words (each word once; the earliest such part), a third of
/// them before its first match, saying where it was cut: a thread's
/// answer may be far under its first post. Its start when it has none of
/// the words. Until 2026-12-18 it was cut around the first match of any
/// word, so a thread that said one common word of a question at its top
/// was read there, whatever its replies said.
fn around(text: &str, query: &Query, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    // Each match: where it starts, in characters, and the word written there.
    let mut at_char = 0;
    let mut last = 0;
    let matches: Vec<(usize, String)> = query
        .find(text)
        .into_iter()
        .map(|r| {
            at_char += text[last..r.start].chars().count();
            last = r.start;
            (at_char, text[r].to_lowercase())
        })
        .collect();
    // The part starting a third before each match, by the words it holds.
    let mut best: (usize, usize) = (0, 0);
    for (at, _) in &matches {
        let from = at.saturating_sub(most / 3).min(count - most);
        let mut held: Vec<&str> = matches.iter().filter(|(m, _)| (from..from + most).contains(m)).map(|(_, word)| word.as_str()).collect();
        held.sort_unstable();
        held.dedup();
        if held.len() > best.0 {
            best = (held.len(), from);
        }
    }
    let from = best.1;
    let cut: String = text.chars().skip(from).take(most).collect();
    format!("{}{cut}{}", if from > 0 { "(…) " } else { "" }, if from + most < count { " (…)" } else { "" })
}

/// The pod's own search of the journal, beside a device's.
pub struct Own<'a> {
    pub index: &'a SearchIndex,
    /// The journal's folder.
    pub root: &'a Path,
    pub today: &'a str,
    pub week_start: chrono::Weekday,
    /// The journal's vectors and what was typed as one of them; `None`
    /// when the pod has no model or it didn't answer in time.
    pub meant: Option<(&'a Vectors, &'a [f32])>,
}

/// The most of the pod's own results by meaning added: days, and notes' sections.
const OWN_MEANT: usize = 10;
const OWN_NOTES: usize = 6;
/// The most by the words, a time said read as words.
const OWN_WORDS: usize = 10;
/// Reciprocal Rank Fusion's constant, as the search's own (`meaning::mix`).
const RRF_K: f64 = 60.0;

/// The results an answer is read from: those the device shows and those
/// the pod's own search finds, as one list by Reciprocal Rank Fusion, a
/// result found both ways first.
///
/// What a page of results leaves out, an answer needs (measured
/// 2026-12-18 on 45 questions of My Journal, the epic, ASK-8): the page
/// shows at most three results found by meaning alone, so that a short
/// query can't fill it with loosely related ones, and a question worded
/// otherwise than the journal has its answer in the fourth or the sixth;
/// and a word that names a time ("on Monday", "in November") narrows the
/// page to those days, where a question only mentions it. So the pod
/// adds, with no call to any model but the one that embeds: the days and
/// the notes' sections nearest in meaning to the whole of what was
/// typed, on any day; and, when a time was said, what its words find
/// with the time read as words.
pub fn gathered(ask: &SearchAsk, own: &Own) -> Vec<Shown> {
    let mut lists: Vec<Vec<Shown>> = vec![ask.shown.clone()];
    let day = |date: &str, kind: Kind, ordinal: u64| Shown::Day { date: date.to_owned(), kind, ordinal };
    let plain = Query::parse(&ask.query);
    if let Some((vectors, typed)) = own.meant {
        let days = vectors.search(typed, own.today, None, OWN_MEANT).unwrap_or_default();
        lists.push(days.iter().map(|hit| day(&hit.date, hit.kind, hit.ordinal)).collect());
        let notes = more::with_meaning(own.root, Vec::new(), &vectors.search_notes(typed, OWN_NOTES), &plain, OWN_NOTES, OWN_NOTES);
        lists.push(notes.iter().map(|found| Shown::Note { note: found.note.clone(), line: found.line }).collect());
    }
    let today = chrono::NaiveDate::parse_from_str(own.today, "%Y-%m-%d").ok();
    // Only then: with no time said these are the device's own results by
    // words, and counted twice they pushed a thread found by meaning out of
    // the first five, read whole (measured 2026-12-18).
    if today.is_some_and(|today| Query::with_dates(&ask.query, today, own.week_start).when.is_some()) {
        let days = own.index.search(&plain, own.today, OWN_WORDS).unwrap_or_default();
        lists.push(days.iter().filter(|hit| hit.kind != Kind::File).map(|hit| day(&hit.date, hit.kind, hit.ordinal)).collect());
        lists.push(own.index.notes(&plain, OWN_NOTES).unwrap_or_default().iter().map(|found| Shown::Note { note: found.note.clone(), line: found.line }).collect());
    }
    let mut all: Vec<(f64, Shown)> = Vec::new();
    for list in lists {
        for (rank, shown) in list.into_iter().enumerate() {
            let score = 1.0 / (RRF_K + rank as f64 + 1.0);
            match all.iter_mut().find(|(_, s)| *s == shown) {
                Some(slot) => slot.0 += score,
                None => all.push((score, shown)),
            }
        }
    }
    // Stable: at the same score, the device's order, then the pod's lists'.
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|(_, shown)| shown).collect()
}

/// What the model is given: the time, what it knows of me, the passages
/// by number, then what I typed, last.
pub fn request(ask: &SearchAsk, about: &str, passages: &[Passage]) -> String {
    let mut text = format!("<now>{}</now>\n", plain(&ask.now));
    if !about.trim().is_empty() {
        text.push_str(&format!("<about_me>\n{}\n</about_me>\n", about.trim()));
    }
    for (i, p) in passages.iter().enumerate() {
        text.push_str(&format!("<passage n=\"{}\" {}>\n{}\n</passage>\n", i + 1, p.said, p.text));
    }
    text.push_str(&format!("<typed>{}</typed>", ask.query.trim()));
    text
}

/// `[2]`, `[2, 5]`: the passages an answer names.
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\[(\d+(?:\s*,\s*\d+)*)\]").expect("a pattern"));
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s)>\]"']+"#).expect("a pattern"));

/// The model's answer as the app shows it: each number it names replaced
/// by a link to that passage, written here. `None` for `NONE`, for an
/// answer that names no passage it was given, and for one with a web
/// address that is in none of them.
pub fn linked(said: &str, passages: &[Passage]) -> Option<String> {
    let said = said.trim();
    if said.is_empty() || said.trim_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case("none") || said.starts_with("NONE") {
        return None;
    }
    if ADDRESS.find_iter(said).any(|a| !passages.iter().any(|p| p.text.contains(a.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?'])))) {
        return None;
    }
    let mut named = 0;
    let mut used: Vec<usize> = Vec::new();
    let answer = NAMED.replace_all(said, |found: &regex::Captures| {
        let mut links = String::new();
        for n in found[1].split(',').filter_map(|n| n.trim().parse::<usize>().ok()) {
            let Some(p) = n.checked_sub(1).and_then(|i| passages.get(i)) else { continue };
            named += 1;
            // Named twice in a row of sentences: its link once is enough.
            if used.last() == Some(&n) {
                continue;
            }
            used.push(n);
            links.push_str(&format!(" [{}]({})", plain(&p.label), p.target));
        }
        links
    });
    (named > 0).then(|| answer.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passage(label: &str, target: &str, text: &str) -> Passage {
        Passage { said: String::new(), label: label.into(), target: target.into(), text: text.into() }
    }

    #[test]
    fn the_numbers_an_answer_names_become_links_written_here() {
        let passages = [
            passage("Dec 11, 23:14", "2026-12-11.md#23:14", "https://x.com/alexm/status/1 Saved [Notes on Slow Reading](https://writer.example/writes.html)"),
            passage("Kotor and Nikko trip", "notes/Kotor%20and%20Nikko%20trip.md", "Regional 41"),
        ];
        assert_eq!(
            linked("The latest was \"Notes on Slow Reading\" [1]. It is at https://writer.example/writes.html. [1] The train is Regional 41 [2, 1].", &passages).as_deref(),
            Some("The latest was \"Notes on Slow Reading\" [Dec 11, 23:14](2026-12-11.md#23:14). It is at https://writer.example/writes.html. The train is Regional 41 [Kotor and Nikko trip](notes/Kotor%20and%20Nikko%20trip.md) [Dec 11, 23:14](2026-12-11.md#23:14).")
        );
    }

    #[test]
    fn no_answer_is_shown_for_none_for_no_passage_named_and_for_an_address_of_the_models_own() {
        let passages = [passage("Dec 11, 23:14", "2026-12-11.md#23:14", "an essay at https://writer.example/writes.html")];
        assert_eq!(linked("NONE", &passages), None);
        assert_eq!(linked(" None. ", &passages), None);
        assert_eq!(linked("NONE: the passages don't say [1]", &passages), None);
        assert_eq!(linked("", &passages), None);
        // Nothing named, or only a passage that wasn't given.
        assert_eq!(linked("It was Notes on Slow Reading.", &passages), None);
        assert_eq!(linked("It was Notes on Slow Reading [7].", &passages), None);
        // An address in no passage.
        assert_eq!(linked("Read it at https://writer.example/other.html [1]", &passages), None);
        assert!(linked("Read it at https://writer.example/writes.html [1]", &passages).is_some());
    }

    #[test]
    fn a_long_result_is_cut_around_the_words_searched() {
        let query = Query::parse("josephine arrives ");
        let short = "Josephine arrives on Sunday.";
        assert_eq!(around(short, &query, MAX_PASSAGE), short);
        let long = format!("{}Josephine arrives on Sunday at 4:55 PM.{}", "x ".repeat(3_000), " y".repeat(3_000));
        let cut = around(&long, &query, MAX_PASSAGE);
        assert!(cut.starts_with("(…) ") && cut.ends_with(" (…)"), "{}", &cut[..40]);
        assert!(cut.contains("Josephine arrives on Sunday at 4:55 PM."));
        assert!(cut.chars().count() <= MAX_PASSAGE + 8);
        // None of the words: its start.
        let other = "z ".repeat(3_000);
        assert!(around(&other, &query, MAX_PASSAGE).starts_with("z z") && around(&other, &query, MAX_PASSAGE).ends_with(" (…)"));
        // The match near the end: the last of it, whole.
        let late = format!("{}Josephine arrives.", "x ".repeat(3_000));
        assert!(around(&late, &query, MAX_PASSAGE).ends_with("Josephine arrives."));
        // The first results as ranked are read deeper than the rest.
        assert_eq!((most(0), most(DEEP - 1), most(DEEP)), (MAX_DEEP, MAX_DEEP, MAX_PASSAGE));
        assert_eq!(around(&"x ".repeat(2_500), &query, most(0)).chars().count(), 5_000);
        // The part with the most of the words, not the first with any: a
        // thread that says one of them at its top and the answer far under it.
        let thread = format!("Josephine wrote.{}She arrives on Sunday, Josephine said.{}", " x".repeat(3_000), " y".repeat(3_000));
        assert!(around(&thread, &query, MAX_PASSAGE).contains("She arrives on Sunday"));
    }

    #[test]
    fn the_pods_own_results_join_the_devices_and_one_found_both_ways_is_first() {
        let (root, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(root.path().join("2026-12-09.md"), "<!-- entry 09:00 -->\nReed has no tour on Monday\n<!-- entry 10:00 -->\nbought milk\n").unwrap();
        let index = SearchIndex::open(cache.path(), root.path()).unwrap();
        index.catch_up().unwrap();
        let own = Own { index: &index, root: root.path(), today: "2026-12-18", week_start: chrono::Weekday::Sun, meant: None };
        let entry = |ordinal| Shown::Day { date: "2026-12-09".into(), kind: Kind::Entry, ordinal };
        let ask = |query: &str, shown: Vec<Shown>| SearchAsk { query: query.into(), now: "2026-12-18 Fri 10:00".into(), shown };
        // "Monday" narrows the device's search to a day with nothing: the pod reads it as a word.
        assert_eq!(gathered(&ask("which school had no tour on Monday", vec![]), &own), [entry(0)]);
        // Found by the device too: before what the device alone shows first.
        assert_eq!(gathered(&ask("which school had no tour on Monday", vec![entry(1), entry(0)]), &own), [entry(0), entry(1)]);
        // No time said and no model: the device's results as they are.
        assert_eq!(gathered(&ask("which school had no tour", vec![entry(1)]), &own), [entry(1)]);
    }

    #[test]
    fn facts_are_one_more_passage_linked_as_their_file() {
        assert_eq!(facts(" \n"), None);
        let passage = facts("- Harbor Ostia confirmation #1000000001 ([from](../2026-11-28.md#12:30))\n").unwrap();
        assert_eq!((passage.label.as_str(), passage.target.as_str()), ("Facts", "memory/Facts.md"));
        assert!(passage.text.contains("#1000000001") && !passage.text.contains("2026-11-28"), "{}", passage.text);
        assert_eq!(linked("The confirmation is #1000000001 [1].", &[passage]).as_deref(), Some("The confirmation is #1000000001 [Facts](memory/Facts.md)."));
    }

    #[test]
    fn a_long_facts_file_gives_only_the_facts_the_typed_words_find() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("memory")).unwrap();
        let write = |text: &str| std::fs::write(dir.path().join(memory::path(memory::FACTS)), text).unwrap();
        // Small: whole, whatever was typed.
        let small = "- Harbor Ostia confirmation #1000000001\n- The bike pump is in the green shed\n";
        write(small);
        let passage = facts_for(small, dir.path(), "bike pump").unwrap();
        assert!(passage.text.contains("#1000000001") && passage.text.contains("green shed"), "{}", passage.text);
        // Past what a prompt takes: the lines found, without their sources, and no passage when none is.
        let long = format!("{small}{}", (0..remembered::FACTS_GIVEN / 20).map(|n| format!("- The pumpkin {n} is on shelf {n} ([from](../2026-11-28.md#12:30))\n")).collect::<String>());
        write(&long);
        let passage = facts_for(&long, dir.path(), "where is the bike pump").unwrap();
        // The one with the most of the words first; weaker matches after it, to `MAX_FACTS` in all.
        assert_eq!((passage.text.lines().next(), passage.text.lines().count()), (Some("- The bike pump is in the green shed"), MAX_FACTS));
        assert!(!passage.text.contains("#1000000001"), "{}", passage.text);
        let pumpkins = facts_for(&long, dir.path(), "pumpkin").unwrap();
        assert_eq!(pumpkins.text.lines().count(), MAX_FACTS);
        assert!(!pumpkins.text.contains("2026-11-28"), "{}", pumpkins.text);
        assert_eq!(facts_for(&long, dir.path(), "resort"), None);
    }
}
