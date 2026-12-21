//! A search's answer measured (docs/epics/search-answers.md, ASK-6):
//! questions with the answers they should get, asked as the app's search
//! asks them, against a journal's folder on this computer.
//!
//!     cargo run --release -p todayd-pod --example search_answers -- \
//!         <journal folder> <keys.json> <questions.tsv> [model]
//!
//! Each line of the questions file is a question, a tab, and what its
//! answer must say: words, several ways of saying it apart by `|` (any one
//! counts, letters' case aside), or `NONE` for a question the journal
//! doesn't answer. `#` starts a comment. The file is kept outside the
//! repository: it holds what my journal says.
//! A third column, when there is one, says where the answer is, so a miss
//! can be told apart: `2026-12-11#22:31` (a day's entry by its first
//! post's time), `2026-12-11#Markets` (a day's section by its title),
//! `note:Ostia` (a note); several apart by `|` when any one holds it,
//! joined by `+` when all are needed.
//!
//! For each question: the search a device runs (an index built in a folder
//! of its own; by words alone, or mixed with the search by meaning as the
//! app mixes it when `EMBED_URL` names an embedding model, as
//! `docker run --rm -p 127.0.0.1:8089:8080 todayd-embed:cloud` gives one
//! at `http://127.0.0.1:8089`: the journal's vectors are then made in the
//! folder `VECTORS` names, kept from run to run, or in one thrown away),
//! the first notes' sections and days as the search page sends them, the
//! pod's own search beside them (`lookup::gathered`; with `NARROW` set in
//! the environment the page's results alone, as until 2026-12-18), then
//! the pod's reading of them and its one call (`agent/lookup.rs`), to
//! `model` (Haiku 5.5 when left out). Printed: each question as right,
//! wrong (answered without the words, or answered at all where `NONE` was
//! due), silent where an answer was due, or rightly silent; with a third
//! column, also where a miss happened: the search didn't find the place
//! (`not found`), found it and the words of the answer weren't in what
//! was read of it (`cut`), or they were and the model didn't say them
//! (`read`); then the counts, the tokens, the cost and the time. With
//! `DRY` set in the environment no model is called: the search and the
//! reading alone. With `SHOW`, also what each call read (each result's
//! link words and length) and what the model said as it said it.
//!
//! The keys file has `anthropic.key` and `google.key`. The calls send the
//! journal's text to the model's provider, as the pod's own do. Nothing is
//! written to the journal or to its usage.

use std::{fs, path::PathBuf};

use todayd_core::{
    journal, memory,
    search::{self, Query, SearchIndex, meaning, more},
    settings,
    sync::api::{SearchAsk, Shown},
};
use todayd_pod::{
    agent::{
        lookup,
        model::{self, Ask, At, Turn},
    },
    meaning::{Embedder, Server},
};

/// As the search page sends them (`ANSWER_FROM` in `src/Search.tsx`).
const NOTES: usize = 6;
const DAYS: usize = 16;
/// As the app searches (`LIMIT` in `src/Search.tsx`; `MAX_RELATED`,
/// `MAX_MORE` in `src-tauri/src/search.rs`; `QUERY_NOTES` in the pod).
const LIMIT: usize = 50;
const MAX_RELATED: usize = 3;
const MAX_MORE: usize = 20;
const QUERY_NOTES: usize = 20;

/// Whether `passage` is the place `source` names (the questions' third column).
fn is_source(passage: &lookup::Passage, source: &str) -> bool {
    let said = passage.said.to_lowercase();
    if let Some(note) = source.strip_prefix("note:") {
        return said.starts_with(&format!("note=\"{}\"", note.trim().to_lowercase())) || passage.target == todayd_core::notes::path(note.trim()).replace(' ', "%20");
    }
    let Some((date, at)) = source.split_once('#') else { return false };
    let (date, at) = (date.trim(), at.trim().to_lowercase());
    said.starts_with(&format!("day=\"{date} ")) && (said.contains(&format!("what=\"entry at {at}\"")) || said.contains(&format!("what=\"section {at}\"")))
}

/// The best place (from 1) among `passages` at which the answer's places
/// are all read, for the first of `sources`' ways that is; `None` if none is.
fn found_at(passages: &[lookup::Passage], sources: &str) -> Option<usize> {
    sources
        .split('|')
        .filter_map(|way| way.split('+').map(|source| passages.iter().position(|p| is_source(p, source.trim())).map(|i| i + 1)).collect::<Option<Vec<_>>>())
        .filter_map(|places| places.into_iter().max())
        .min()
}

/// The journal's vectors made or brought up to date in `dir`, as the pod's
/// `meaning::catch_up` makes them.
async fn vectors(embedder: &Server, dir: &std::path::Path, root: &std::path::Path) -> meaning::Vectors {
    let vectors = meaning::Vectors::open(dir, root, embedder.profile()).expect("the vectors");
    let days = vectors.changed_days().expect("the days changed");
    let mut made = 0;
    for date in &days {
        let work = vectors.prepare_day(date).expect("a day's chunks");
        made += embed(embedder, &vectors, work).await;
    }
    vectors.mark_complete().expect("marked complete");
    let notes = vectors.changed_notes().expect("the notes changed");
    for name in &notes {
        let work = vectors.prepare_note(name).expect("a note's chunks");
        made += embed(embedder, &vectors, work).await;
    }
    eprintln!("vectors: {} days and {} notes changed, {made} chunks embedded", days.len(), notes.len());
    vectors
}

async fn embed(embedder: &Server, vectors: &meaning::Vectors, work: meaning::Work) -> usize {
    let texts = work.missing(embedder.profile());
    let mut embedded = Vec::with_capacity(texts.len());
    for batch in texts.chunks(8) {
        embedded.extend(embedder.embed(batch).await.expect("the model's vectors"));
    }
    vectors.finish(work, embedded).expect("the vectors kept");
    texts.len()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("search_answers <journal folder> <keys.json> <questions.tsv> [model]");
        std::process::exit(2);
    }
    let root = PathBuf::from(&args[0]);
    let keys: serde_json::Value = serde_json::from_str(&fs::read_to_string(&args[1]).expect("the keys file")).expect("keys as JSON");
    let to = args.get(3).map_or("claude-haiku-5-5", String::as_str);
    let provider = model::provider_of(to);
    let key = keys[format!("{provider}.key")].as_str().expect("the provider's key").trim().to_owned();
    let base = if provider == model::GOOGLE { model::GOOGLE_URL } else { model::ANTHROPIC_URL };
    let http = reqwest::Client::new();

    let cache = tempfile::tempdir().expect("a folder for the index");
    let index = SearchIndex::open(cache.path(), &root).expect("the index");
    index.catch_up().expect("the index built");
    let journal_settings = settings::read(&root);
    let today = journal::today(journal_settings.day_start);
    let dry = std::env::var("DRY").is_ok();
    let embedder = std::env::var("EMBED_URL").ok().map(|url| Server::new(&url, meaning::profile(meaning::DEFAULT_MODEL).expect("the model's profile")));
    let kept = tempfile::tempdir().expect("a folder for the vectors");
    let by_meaning = match &embedder {
        Some(embedder) => Some(vectors(embedder, &std::env::var("VECTORS").map_or(kept.path().to_owned(), PathBuf::from), &root).await),
        None => None,
    };
    let now = chrono::Local::now().format("%Y-%m-%d %a %H:%M").to_string();
    let read = |path: &str| -> std::io::Result<Option<String>> {
        match fs::read(root.join(path)) {
            Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    };
    let about = read(&memory::path(memory::ABOUT_ME)).ok().flatten().map(|t| memory::seen(t.trim(), memory::ABOUT_ME.limit).to_owned()).unwrap_or_default();
    let facts = read(&memory::path(memory::FACTS)).ok().flatten().unwrap_or_default();

    let (mut right, mut wrong, mut silent, mut rightly_silent, mut failed) = (0, 0, 0, 0, 0);
    // Of the questions that say where their answer is: the place found, its words read, and the misses by where they happened.
    let (mut placed, mut found_n, mut found_deep, mut sent_n, mut miss_search, mut miss_cut, mut miss_read) = (0, 0, 0, 0, 0, 0, 0);
    let (mut input, mut output, mut cost, mut ms) = (0u64, 0u64, 0f64, 0u64);
    let questions = fs::read_to_string(&args[2]).expect("the questions file");
    for line in questions.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut columns = line.split('\t').map(str::trim);
        let (Some(question), Some(due)) = (columns.next(), columns.next()) else {
            eprintln!("no tab in: {line}");
            continue;
        };
        let sources = columns.next().filter(|s| !s.is_empty());
        // As the app's search: a time said read as its days, the words mixed with their meaning.
        let query = Query::with_dates(question, journal::parse_date(&today).expect("today"), journal_settings.week_start);
        let words = query.when.as_ref().map_or_else(|| question.to_owned(), |when| Query::without(question, when));
        let hits = index.search(&query, &today, LIMIT).expect("searched");
        let mut notes = index.notes(&query, MAX_MORE).expect("the notes searched");
        let found = match (&embedder, &by_meaning) {
            (Some(embedder), Some(vectors)) if !words.trim().is_empty() => {
                let q = embedder.embed_query(words.trim()).await.expect("the query embedded");
                let meant = vectors.search(&q, &today, query.when.as_ref(), LIMIT).expect("searched by meaning");
                if query.when.is_none() {
                    notes = more::with_meaning(&root, notes, &vectors.search_notes(&q, QUERY_NOTES), &query, MAX_MORE, MAX_RELATED);
                }
                meaning::show_mixed(&root, &meaning::mix(&hits, &meant, LIMIT, MAX_RELATED), &query, &today)
            }
            _ => search::show(&root, &hits, &query, &today),
        };
        let found = search::holding(&root, found, None, LIMIT);
        let shown: Vec<Shown> = notes
            .iter()
            .take(NOTES)
            .map(|t| Shown::Note { note: t.note.clone(), line: t.line })
            .chain(found.iter().take(DAYS).map(|f| Shown::Day { date: f.date.clone(), kind: f.kind, ordinal: f.ordinal }))
            .collect();
        let mut ask = SearchAsk { query: question.to_owned(), now: now.clone(), shown };
        // The pod's own search beside the device's (`lookup::gathered`), unless `NARROW` is set: the results shown alone, as until 2026-12-18.
        if std::env::var("NARROW").is_err() {
            let typed = match &embedder {
                Some(embedder) => Some(embedder.embed_query(question.trim()).await.expect("the question embedded")),
                None => None,
            };
            let own = lookup::Own { index: &index, root: &root, today: &today, week_start: journal_settings.week_start, meant: by_meaning.as_ref().zip(typed.as_deref()) };
            ask.shown = lookup::gathered(&ask, &own);
        }
        let mut passages = lookup::passages(&read, &ask).expect("the results read");
        let says = |text: &str| due.split('|').any(|way| text.to_lowercase().contains(&way.trim().to_lowercase()));
        let place = sources.and_then(|s| found_at(&passages, s));
        // No results: no call, as the search page makes none.
        if !passages.is_empty() {
            passages.extend(lookup::facts_for(&facts, &root, &ask.query));
        }
        let sent = passages.iter().any(|p| says(&p.text));
        let said = if passages.is_empty() || dry {
            None
        } else {
            let text = lookup::request(&ask, &about, &passages);
            let call = Ask { system: lookup::SYSTEM, context: &[], messages: model::messages(&[Turn { agent: false, text }]), tools: &[], max_tokens: lookup::ANSWER_TOKENS, effort: "low", answer_now: false, long_cache: false, once: false };
            let started = std::time::Instant::now();
            match model::ask(&http, At { base, key: &key }, to, call).await {
                Ok(answer) => {
                    if std::env::var("SHOW").is_ok() {
                        println!("         read: {}", passages.iter().map(|p| format!("{} ({})", p.label, p.text.chars().count())).collect::<Vec<_>>().join("; "));
                        println!("         said: {} (stopped by {}, {} tokens out)", answer.text.replace('\n', " "), answer.stop.as_deref().unwrap_or("?"), answer.usage.output);
                    }
                    input += answer.usage.input + answer.usage.cache_read + answer.usage.cache_write;
                    output += answer.usage.output;
                    cost += answer.usage.cost(&answer.model);
                    ms += started.elapsed().as_millis() as u64;
                    lookup::linked(&answer.text, &passages)
                }
                Err(why) => {
                    failed += 1;
                    println!("FAILED   {question}\n         {}", why.0);
                    continue;
                }
            }
        };
        let none_due = due.eq_ignore_ascii_case("none");
        let (verdict, count) = match &said {
            None if none_due => ("silent ok", &mut rightly_silent),
            None => ("SILENT", &mut silent),
            Some(_) if none_due => ("WRONG", &mut wrong),
            Some(text) if says(text) => ("right", &mut right),
            Some(_) => ("WRONG", &mut wrong),
        };
        *count += 1;
        let ok = verdict == "right" || verdict == "silent ok";
        let mut where_ = String::new();
        if let Some(sources) = sources.filter(|_| !none_due) {
            placed += 1;
            found_n += place.is_some() as u32;
            found_deep += place.is_some_and(|n| n <= 5) as u32;
            sent_n += sent as u32;
            let miss = match (place, sent) {
                (None, false) => {
                    miss_search += !ok as u32;
                    "not found"
                }
                (Some(_), false) => {
                    miss_cut += !ok as u32;
                    "cut"
                }
                _ => {
                    miss_read += !ok as u32;
                    "read"
                }
            };
            where_ = format!("; {} at {}{}{}", sources, place.map_or("no place".to_owned(), |n| n.to_string()), if sent { ", its words read" } else { ", its words not read" }, if ok { String::new() } else { format!(": {miss}") });
        }
        println!("{verdict:<9}{question}  ({} results{where_})", passages.len());
        if let Some(text) = &said {
            println!("         {}", text.replace('\n', "\n         "));
        }
        if verdict != "right" && verdict != "silent ok" {
            println!("         due: {due}");
        }
    }
    let asked = right + wrong + silent + rightly_silent;
    println!("\n{asked} questions to {to}: {right} right, {rightly_silent} rightly silent, {silent} silent where an answer was due, {wrong} wrong{}", if failed > 0 { format!(", {failed} calls failed") } else { String::new() });
    if placed > 0 {
        println!("{placed} say where their answer is: the place among the results for {found_n} (in the first five for {found_deep}), its words in what was read for {sent_n}; of those not right, {miss_search} not found, {miss_cut} cut, {miss_read} read and not said");
    }
    let calls = (asked - 0).max(1) as u64;
    println!("{input} tokens in, {output} out, ${cost:.4} in all (${:.5} a question), {} ms a call", cost / calls as f64, ms / calls);
}
