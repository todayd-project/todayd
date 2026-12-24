//! Search by words (docs/epics/search.md): a tantivy index of a journal's
//! entries and sections, one per journal on each device.
//!
//! The index is a cache, kept outside the journal folder and never synced:
//! it holds no text of its own (snippets come from the day files), and
//! everything in it can be rebuilt from the day files. One document per
//! entry, per section and per free preamble, with the day, its kind, its
//! place in the day and the words of its text; plus one document per day
//! file with the file's size and mtime, from which `catch_up` tells which
//! days changed while the app was closed.
//!
//! My notes and the articles kept from the web have an index of their own
//! beside it, in the same folder (`beyond`), kept in step by the same
//! `catch_up`: the days' index, and so the days' order, is as it would be
//! without them.
//!
//! A missing or damaged index, or one written by another version of this
//! module (`VERSION`, in each commit's payload), is deleted and made anew
//! by `open`; `catch_up` then builds it from the day files.

mod beyond;
pub mod embed;
mod found;
mod hints;
pub mod links;
pub mod meaning;
pub mod more;
pub mod quality;
mod query;
pub mod recent;
mod when;
mod words;

pub use found::{Found, Located, Only, Piece, Span, holding, latest, locate, show, spans};
pub use query::Query;
pub use when::{When, find_whole};

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs, io,
    ops::Bound,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

use chrono::NaiveDate;
use levenshtein_automata::{DFA, Distance, LevenshteinAutomatonBuilder};
use serde::{Deserialize, Serialize};
use tantivy::{
    DocAddress, IndexReader, IndexWriter, ReloadPolicy, Score, SegmentReader, TantivyDocument, TantivyError, Term,
    collector::{DocSetCollector, TopDocs},
    query::{BooleanQuery, BoostQuery, Occur, QueryClone, RangeQuery, TermQuery},
    schema::{FAST, Field, INDEXED, IndexRecordOption, STORED, Schema, TextFieldIndexing, TextOptions, Value},
};

use tantivy_fst::Automaton;

use crate::{
    daylog::{DayLog, Entry},
    journal::{Error, Result, parse_date},
};

/// Changes when what is indexed, or how, changes: an index from another
/// version is rebuilt.
const VERSION: &str = "todayd-search 4";
const TOKENIZER: &str = "words";
/// How fast a match's weight falls with its day's age: halved every this
/// many days, down to `OLDEST_WEIGHT` (docs/epics/search.md, Design).
const HALF_LIFE_DAYS: f64 = 120.0;
const OLDEST_WEIGHT: f64 = 0.3;
/// The writer's memory before it writes a segment out; one thread.
const WRITER_MEMORY: usize = 40_000_000;
/// While catching up, how often what is done so far is committed, so a
/// first build shows results before it ends.
const BUILD_COMMIT_EVERY: Duration = Duration::from_secs(1);
/// How many indexed words a query word stands for at most, itself first,
/// then its other forms, the words it starts and its typos, the most common first (`d`
/// starts thousands).
const EXPANDED_WORDS: usize = 64;

/// What a document is. Stored as a number; `File` is the day file's own
/// document, never a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File = 0,
    Preamble = 1,
    Section = 2,
    Entry = 3,
}

impl Kind {
    fn from_u64(n: u64) -> Self {
        match n {
            1 => Kind::Preamble,
            2 => Kind::Section,
            3 => Kind::Entry,
            _ => Kind::File,
        }
    }
}

/// A search result: an entry, a section or a day's free preamble.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub date: String,
    pub kind: Kind,
    /// An entry's creation time as its marker writes it, a section's id;
    /// empty for a preamble.
    pub label: String,
    /// The entry's place among the day's entries, or the section's among
    /// its sections, from 0.
    pub ordinal: u64,
    pub score: Score,
    /// It has only some of the query's words.
    pub partial: bool,
}

struct Fields {
    /// Days since 1970-01-01.
    day: Field,
    /// On a day's file document: what my notes said of its logs when it
    /// was indexed (`links::Links::stamp`).
    links: Field,
    kind: Field,
    ordinal: Field,
    label: Field,
    text: Field,
    /// The words I wrote in it, whole, without the agent's, addresses and
    /// code: what the search box suggests (`hints`). Never searched.
    mine: Field,
    size: Field,
    mtime: Field,
}

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let day = b.add_i64_field("day", INDEXED | FAST);
    let kind = b.add_u64_field("kind", INDEXED | FAST);
    let ordinal = b.add_u64_field("ordinal", FAST);
    let label = b.add_text_field("label", STORED);
    // Frequencies for ranking; no positions, as no query needs them.
    let text = b.add_text_field(
        "text",
        TextOptions::default().set_indexing_options(
            TextFieldIndexing::default().set_tokenizer(TOKENIZER).set_index_option(IndexRecordOption::WithFreqs),
        ),
    );
    let mine = b.add_text_field(
        "mine",
        TextOptions::default().set_indexing_options(TextFieldIndexing::default().set_tokenizer(hints::TOKENIZER).set_index_option(IndexRecordOption::Basic)),
    );
    let size = b.add_u64_field("size", FAST);
    let mtime = b.add_u64_field("mtime", FAST);
    let links = b.add_u64_field("links", FAST);
    (b.build(), Fields { day, links, kind, ordinal, label, text, mine, size, mtime })
}

fn search_error(e: TantivyError) -> Error {
    Error::new("search", e.to_string())
}

fn day_number(date: &str) -> Result<i64> {
    Ok(parse_date(date)?.signed_duration_since(NaiveDate::default()).num_days())
}

fn date_of(day: i64) -> String {
    (NaiveDate::default() + chrono::Days::new(day as u64)).format("%Y-%m-%d").to_string()
}

/// A day file's size and mtime (ms), the index's sign that it changed.
type Stamp = (u64, u64);

fn stamp(meta: &fs::Metadata) -> Stamp {
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    (meta.len(), mtime)
}

/// The journal's day files and their stamps, as `Journal::days` counts
/// them (regular files named `YYYY-MM-DD.md` in the root), newest first.
fn day_files(root: &Path) -> io::Result<Vec<(String, Stamp)>> {
    let mut days = Vec::new();
    for item in fs::read_dir(root)? {
        let item = item?;
        let Ok(name) = item.file_name().into_string() else { continue };
        let Some(date) = name.strip_suffix(".md").filter(|stem| parse_date(stem).is_ok()) else { continue };
        let Ok(meta) = fs::symlink_metadata(item.path()) else { continue };
        if meta.is_file() {
            days.push((date.to_owned(), stamp(&meta)));
        }
    }
    days.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(days)
}

/// Why an index couldn't be opened as it is.
enum Unopened {
    /// Another writer has it (another copy of the app): left alone.
    Busy(Error),
    /// Missing, damaged or another version: made anew.
    Unusable(String),
}

/// A journal's search index, open for reading and writing.
pub struct SearchIndex {
    root: PathBuf,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    f: Fields,
    /// Changes written but not committed.
    dirty: AtomicBool,
    /// `catch_up` has run to the end once since opening.
    ready: AtomicBool,
    /// The indexed days and the stamps their files had, read from the
    /// index by the first `catch_up`, so the next ones only stat the files.
    stamps: Mutex<Option<HashMap<String, Indexed>>>,
    /// The journal's link index (`crate::links`), caught up at each
    /// `catch_up`: the journal's own when shared (`with_link_index`).
    link_index: crate::links::Shared,
    /// What my notes say of the logs they link (`links`), as of the last `catch_up`.
    links: Mutex<links::Links>,
    /// Indexed without them (`without_links`): the logs by their own words alone.
    plain: bool,
    /// The index of my notes and of the articles, beside this one.
    beyond: beyond::Beyond,
}

/// What a day was indexed at: its file's stamp, and what the notes said of its logs.
type Indexed = (Stamp, u64);

impl SearchIndex {
    /// Opens the index in `dir` for the journal at `root`, or makes a new,
    /// empty one there if it is missing, damaged or from another version.
    /// Only `dir` is ever written or deleted, and it must not be inside the
    /// journal. Fails without touching it if another writer holds it.
    pub fn open(dir: &Path, root: &Path) -> Result<Self> {
        if dir.starts_with(root) {
            return Err(Error::new("invalid", "The search index can't be kept inside the journal"));
        }
        match Self::open_existing(dir, root) {
            Ok(index) => Ok(index),
            Err(Unopened::Busy(e)) => Err(e),
            Err(Unopened::Unusable(why)) => {
                if dir.exists() {
                    eprintln!("todayd: making the search index anew ({why})");
                    fs::remove_dir_all(dir)?;
                }
                fs::create_dir_all(dir)?;
                let (schema, _) = schema();
                let index = tantivy::Index::create_in_dir(dir, schema).map_err(search_error)?;
                let this = Self::with(index, dir, root).map_err(|e| match e {
                    Unopened::Busy(e) => e,
                    Unopened::Unusable(why) => Error::new("search", why),
                })?;
                // An empty index is still this version's.
                this.dirty.store(true, Ordering::SeqCst);
                this.commit()?;
                Ok(this)
            }
        }
    }

    fn open_existing(dir: &Path, root: &Path) -> std::result::Result<Self, Unopened> {
        let unusable = |e: TantivyError| Unopened::Unusable(e.to_string());
        if !dir.join("meta.json").is_file() {
            return Err(Unopened::Unusable("none yet".into()));
        }
        let index = tantivy::Index::open_in_dir(dir).map_err(unusable)?;
        let payload = index.load_metas().map_err(unusable)?.payload;
        if payload.as_deref() != Some(VERSION) {
            return Err(Unopened::Unusable(format!("version {payload:?}")));
        }
        if index.schema() != schema().0 {
            return Err(Unopened::Unusable("another schema".into()));
        }
        Self::with(index, dir, root)
    }

    fn with(index: tantivy::Index, dir: &Path, root: &Path) -> std::result::Result<Self, Unopened> {
        index.tokenizers().register(TOKENIZER, words::Words);
        index.tokenizers().register(hints::TOKENIZER, hints::Mine);
        let writer = index.writer_with_num_threads(1, WRITER_MEMORY).map_err(|e| match e {
            TantivyError::LockFailure(..) => Unopened::Busy(Error::new("busy", "The search index is in use by another copy of Todayd")),
            e => Unopened::Unusable(e.to_string()),
        })?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(|e: TantivyError| Unopened::Unusable(e.to_string()))?;
        // Made anew on its own when it is the one missing or unusable; what stops it stops the search.
        let beyond = beyond::Beyond::open(&dir.join(beyond::FOLDER)).map_err(Unopened::Busy)?;
        Ok(Self {
            root: root.to_owned(),
            reader,
            writer: Mutex::new(writer),
            f: schema().1,
            dirty: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            stamps: Mutex::new(None),
            link_index: crate::links::Shared::default(),
            links: Mutex::new(links::Links::default()),
            plain: false,
            beyond,
        })
    }

    /// The index without what my notes say of their logs: each log by its
    /// own words alone. For measuring what those words add (`quality`); an
    /// index is one or the other for its whole life.
    pub fn without_links(mut self) -> Self {
        self.plain = true;
        self
    }

    /// The index reads the links of `journal`'s own index, not one of its
    /// own: one copy caught up, not two.
    pub fn with_link_index(mut self, journal: &crate::journal::Journal) -> Self {
        self.link_index = journal.link_index();
        self
    }

    /// What my notes say of the logs they link, as of the last `catch_up`.
    pub fn links(&self) -> links::Links {
        self.links.lock().unwrap().clone()
    }

    /// Whether `catch_up` has finished since the index was opened: until
    /// then a search may miss days (all of them on a first build).
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// Brings the index in step with the day files: reindexes every day
    /// whose file's size or mtime differs from when it was indexed (all of
    /// them in a new index), newest first, and drops the days whose file is
    /// gone; then the notes and the articles likewise (`beyond`). Commits
    /// as it goes and at the end. Returns how many files changed.
    ///
    /// The first one reads the indexed days from the index; after that it
    /// stats the day files and compares (a few ms for ten years of days),
    /// so it can run before every search: what was saved, synced or edited
    /// in another editor is found without watching the folder.
    pub fn catch_up(&self) -> Result<usize> {
        let mut stamps = self.stamps.lock().unwrap();
        if stamps.is_none() {
            *stamps = Some(self.indexed_days()?);
        }
        let stamps = stamps.as_mut().expect("read above");
        // The notes first: a log one links since, or no longer, is a day to read again.
        // It has just looked at every day's and every note's file: their stamps are read from it, not from the disk again.
        let (linked, indexes, mut files, notes) = self.link_index.with(&self.root, |index| {
            let (mut days, mut notes) = (Vec::new(), Vec::new());
            for (path, size, mtime) in index.stamps() {
                match path.strip_prefix("notes/") {
                    Some(note) => notes.extend(note.strip_suffix(".md").map(|name| (name.to_owned(), (size, mtime)))),
                    None => days.extend(path.strip_suffix(".md").filter(|date| parse_date(date).is_ok()).map(|date| (date.to_owned(), (size, mtime)))),
                }
            }
            (links::Links::from_index(index), beyond::indexes(index), days, notes)
        });
        let links = if self.plain { links::Links::default() } else { linked };
        *self.links.lock().unwrap() = links.clone();
        // Newest first.
        files.sort_by(|a, b| b.0.cmp(&a.0));
        let present: HashSet<&str> = files.iter().map(|(date, _)| date.as_str()).collect();
        let gone = stamps.keys().filter(|&date| !present.contains(date.as_str())).cloned();
        let changed_days: Vec<String> =
            files.iter().filter(|(date, stamp)| stamps.get(date) != Some(&(*stamp, links.stamp(date)))).map(|(date, _)| date.clone()).chain(gone).collect();
        let mut changed = 0;
        let mut committed = Instant::now();
        for date in changed_days {
            set_stamp(stamps, &date, self.reindex(&date, &links)?);
            changed += 1;
            if committed.elapsed() >= BUILD_COMMIT_EVERY {
                self.commit()?;
                committed = Instant::now();
            }
        }
        changed += self.catch_up_beyond(notes, &indexes, &mut committed)?;
        self.commit()?;
        self.ready.store(true, Ordering::SeqCst);
        Ok(changed)
    }

    /// The days in the index, with the stamps their files had.
    fn indexed_days(&self) -> Result<HashMap<String, Indexed>> {
        let searcher = self.reader.searcher();
        let files = TermQuery::new(Term::from_field_u64(self.f.kind, Kind::File as u64), IndexRecordOption::Basic);
        let mut days = HashMap::new();
        for address in searcher.search(&files, &DocSetCollector).map_err(search_error)? {
            let fast = searcher.segment_reader(address.segment_ord).fast_fields();
            let value = |name: &str| fast.u64(name).ok().and_then(|c| c.first(address.doc_id));
            let day = fast.i64("day").ok().and_then(|c| c.first(address.doc_id));
            if let (Some(day), Some(size), Some(mtime)) = (day, value("size"), value("mtime")) {
                days.insert(date_of(day), ((size, mtime), value("links").unwrap_or(0)));
            }
        }
        Ok(days)
    }

    /// Reindexes one day from its file, or drops it from the index if the
    /// file is gone. Takes effect at the next commit (`commit`, or the next
    /// search).
    pub fn update_day(&self, date: &str) -> Result<()> {
        let mut stamps = self.stamps.lock().unwrap();
        let links = self.links.lock().unwrap().clone();
        let stamp = self.reindex(date, &links)?;
        if let Some(stamps) = stamps.as_mut() {
            set_stamp(stamps, date, stamp);
        }
        Ok(())
    }

    /// `update_day` without the stamps: the stamp the file had, or `None`
    /// if it is gone.
    fn reindex(&self, date: &str, links: &links::Links) -> Result<Option<Indexed>> {
        let day = day_number(date)?;
        let path = self.root.join(format!("{date}.md"));
        // The stamp is taken before the bytes: if the file changes in
        // between, the next catch-up sees it changed.
        let read = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => match fs::read(&path) {
                Ok(bytes) => Some((stamp(&meta), bytes)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            },
            Ok(_) => None,
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let f = &self.f;
        let writer = self.writer.lock().unwrap();
        writer.delete_term(Term::from_field_i64(f.day, day));
        let said = links.stamp(date);
        let stamp = read.as_ref().map(|(stamp, _)| (*stamp, said));
        if let Some(((size, mtime), bytes)) = read {
            let log = DayLog::parse(&String::from_utf8_lossy(&bytes));
            // Each part with its words, and those of them I wrote (`hints`).
            let preamble = without_subtitle(&log.preamble);
            let parts = std::iter::once((Kind::Preamble, 0, "", Cow::Borrowed(preamble), hints::said(preamble)))
                .chain(log.sections.iter().enumerate().map(|(i, s)| (Kind::Section, i, s.fields.id.as_str(), Cow::Borrowed(s.body.as_str()), hints::section_said(s))))
                .chain(log.entries.iter().enumerate().map(|(i, e)| (Kind::Entry, i, e.label(), entry_words(e).into(), hints::entry_said(e))));
            for (kind, ordinal, label, text, mine) in parts {
                let text: &str = &text;
                if text.trim().is_empty() {
                    continue;
                }
                // What my notes say of an entry they link: their titles, words to find it by.
                let noted = match (kind, log.entries.get(ordinal)) {
                    (Kind::Entry, Some(entry)) => links.words(&crate::daylinks::entry_target(date, &entry.created)),
                    _ => String::new(),
                };
                let mut doc = TantivyDocument::new();
                doc.add_i64(f.day, day);
                doc.add_u64(f.kind, kind as u64);
                doc.add_u64(f.ordinal, ordinal as u64);
                doc.add_text(f.label, label);
                doc.add_text(f.text, text);
                if !noted.is_empty() {
                    doc.add_text(f.text, &noted);
                }
                if !mine.trim().is_empty() {
                    doc.add_text(f.mine, &mine);
                }
                writer.add_document(doc).map_err(search_error)?;
            }
            let mut file = TantivyDocument::new();
            file.add_i64(f.day, day);
            file.add_u64(f.kind, Kind::File as u64);
            file.add_u64(f.size, size);
            file.add_u64(f.mtime, mtime);
            file.add_u64(f.links, said);
            writer.add_document(file).map_err(search_error)?;
        }
        self.dirty.store(true, Ordering::SeqCst);
        Ok(stamp)
    }

    /// Commits the changes written since the last commit, if any, and makes
    /// them visible to searches.
    pub fn commit(&self) -> Result<()> {
        self.beyond.commit()?;
        let mut writer = self.writer.lock().unwrap();
        if !self.dirty.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        let committed = (|| {
            let mut prepared = writer.prepare_commit()?;
            prepared.set_payload(VERSION);
            prepared.commit()?;
            self.reader.reload()
        })();
        if committed.is_err() {
            self.dirty.store(true, Ordering::SeqCst);
        }
        committed.map(|_| ()).map_err(search_error)
    }

    /// The best `limit` entries and sections that have every word of
    /// `query`, by match (BM25) weighted by the day's age relative to
    /// `today`; ties go to the later day, then the later place in the day,
    /// so every device orders them the same way. If fewer have every word,
    /// those with at least half of them follow, as `partial`, so a query
    /// written as a sentence ("meeting with the dentist") still finds the
    /// entries without "with" and "the". With a time said, only its days;
    /// with a time and no words, its entries and sections newest first.
    /// Commits first, so a search never misses what was indexed; not
    /// during a first build, which commits every second on its own (a
    /// commit per keystroke would slow it and keep the search waiting for
    /// the writer).
    pub fn search(&self, query: &Query, today: &str, limit: usize) -> Result<Vec<Hit>> {
        if self.ready() {
            self.commit()?;
        }
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let searcher = self.reader.searcher();
        let words = query.terms.iter().map(|term| self.clause(&searcher, term)).collect::<Result<Vec<_>>>()?;
        let days = query.when.as_ref().map(|when| -> Box<dyn tantivy::query::Query> {
            let day = |date: NaiveDate| Term::from_field_i64(self.f.day, date.signed_duration_since(NaiveDate::default()).num_days());
            Box::new(RangeQuery::new(Bound::Included(day(when.from)), Bound::Included(day(when.to))))
        });
        let in_days = |mut clauses: Vec<(Occur, Box<dyn tantivy::query::Query>)>| {
            clauses.extend(days.as_ref().map(|days| (Occur::Must, days.box_clone())));
            BooleanQuery::new(clauses)
        };
        if words.is_empty() {
            let not_files = TermQuery::new(Term::from_field_u64(self.f.kind, Kind::File as u64), IndexRecordOption::Basic);
            return self.newest(&searcher, &in_days(vec![(Occur::MustNot, Box::new(not_files))]), limit);
        }
        let every = in_days(words.iter().map(|word| (Occur::Must, word.box_clone())).collect());
        let mut hits = self.ranked(&searcher, &every, today, limit, false)?;
        if words.len() >= 2 && hits.len() < limit {
            let half = words.len().div_ceil(2);
            let some = BooleanQuery::with_minimum_required_clauses(words.into_iter().map(|word| (Occur::Should, word)).collect(), half);
            // Those with every word are among these: left out.
            let seen: HashSet<(String, u8, u64)> = hits.iter().map(|h| (h.date.clone(), h.kind as u8, h.ordinal)).collect();
            let more = self.ranked(&searcher, &in_days(vec![(Occur::Must, Box::new(some))]), today, limit, true)?;
            let more = more.into_iter().filter(|h| !seen.contains(&(h.date.clone(), h.kind as u8, h.ordinal)));
            hits.extend(more.take(limit - hits.len()));
        }
        Ok(hits)
    }

    /// The best `limit` documents for `query`, by match and recency.
    fn ranked(&self, searcher: &tantivy::Searcher, query: &BooleanQuery, today: &str, limit: usize, partial: bool) -> Result<Vec<Hit>> {
        let today = day_number(today)?;
        let top = TopDocs::with_limit(limit).tweak_score(move |segment: &SegmentReader| {
            let days = segment.fast_fields().i64("day").expect("the day field is fast").first_or_default_col(today);
            move |doc, score: Score| score * recency(today - days.get_val(doc)) as Score
        });
        let found = searcher.search(query, &top).map_err(search_error)?;
        let mut hits = found.into_iter().map(|(score, address)| self.hit(searcher, score, address, partial)).collect::<Result<Vec<_>>>()?;
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.date.cmp(&a.date))
                .then_with(|| (b.kind as u8).cmp(&(a.kind as u8)))
                .then_with(|| b.ordinal.cmp(&a.ordinal))
        });
        Ok(hits)
    }

    /// The newest `limit` documents for `query`: by day, then place in the day.
    fn newest(&self, searcher: &tantivy::Searcher, query: &BooleanQuery, limit: usize) -> Result<Vec<Hit>> {
        let top = TopDocs::with_limit(limit).tweak_score(|segment: &SegmentReader| {
            let fast = segment.fast_fields();
            let days = fast.i64("day").expect("the day field is fast").first_or_default_col(0);
            let kinds = fast.u64("kind").expect("the kind field is fast").first_or_default_col(0);
            let ordinals = fast.u64("ordinal").expect("the ordinal field is fast").first_or_default_col(0);
            move |doc, _score: Score| (days.get_val(doc), kinds.get_val(doc), ordinals.get_val(doc))
        });
        let found = searcher.search(query, &top).map_err(search_error)?;
        found.into_iter().map(|(_, address)| self.hit(searcher, 0.0, address, false)).collect()
    }

    fn term(&self, word: &str) -> Box<dyn tantivy::query::Query> {
        Box::new(TermQuery::new(Term::from_field_text(self.f.text, word), IndexRecordOption::WithFreqs))
    }

    /// A query word as the indexed words it matches (`Term::matches`): the
    /// word itself, its other forms (the same stem), the words it starts
    /// and the words a typo away, the most common `EXPANDED_WORDS` of them,
    /// any one of which matches. Another form weighs ¾ of the word itself,
    /// a word it starts half and a typo a third, whatever their own
    /// frequency (each boost cancels the word's own weight, its idf, for
    /// the word itself's), so the word as typed ranks first.
    fn clause(&self, searcher: &tantivy::Searcher, term: &query::Term) -> Result<Box<dyn tantivy::query::Query>> {
        if !term.prefix && term.typos == 0 && term.stem.is_none() {
            return Ok(self.term(&term.text));
        }
        let words = expand(searcher, self.f.text, term)?;
        let all = searcher.num_docs() as f64;
        let idf = |docs: u32| (1.0 + (all - docs as f64 + 0.5) / (docs as f64 + 0.5)).ln();
        let itself = words.iter().find(|w| w.1.1 == Matched::Itself).map_or(1, |w| w.1.0);
        let clauses = words
            .into_iter()
            .map(|(word, (docs, matched))| {
                let query = self.term(&word);
                let weight = match matched {
                    Matched::Itself => return (Occur::Should, query),
                    Matched::Stem => 0.75,
                    Matched::Prefix => 0.5,
                    Matched::Typo => 1.0 / 3.0,
                };
                let boost = weight * idf(itself) / idf(docs);
                (Occur::Should, Box::new(BoostQuery::new(query, boost as Score)) as Box<dyn tantivy::query::Query>)
            })
            .collect::<Vec<_>>();
        // Nothing in the index matches: a clause that matches nothing.
        Ok(if clauses.is_empty() { self.term(&term.text) } else { Box::new(BooleanQuery::new(clauses)) })
    }

    fn hit(&self, searcher: &tantivy::Searcher, score: Score, address: DocAddress, partial: bool) -> Result<Hit> {
        let fast = searcher.segment_reader(address.segment_ord).fast_fields();
        let u64_of = |name: &str| fast.u64(name).ok().and_then(|c| c.first(address.doc_id)).unwrap_or(0);
        let day = fast.i64("day").ok().and_then(|c| c.first(address.doc_id)).unwrap_or(0);
        let doc: TantivyDocument = searcher.doc(address).map_err(search_error)?;
        Ok(Hit {
            date: date_of(day),
            kind: Kind::from_u64(u64_of("kind")),
            label: doc.get_first(self.f.label).and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
            ordinal: u64_of("ordinal"),
            score,
            partial,
        })
    }

    /// The journal this index is of.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// The words indexed in `field` a query word stands for, as `SearchIndex::clause`
/// says, each with how many documents have it and how it matched: the
/// first `EXPANDED_WORDS`, the word itself first.
fn expand(searcher: &tantivy::Searcher, field: Field, term: &query::Term) -> Result<Vec<(String, (u32, Matched))>> {
    // Each word with its document count and how it matched.
    let mut words: HashMap<String, (u32, Matched)> = HashMap::new();
    let mut add = |word: &[u8], docs: u32, matched: Matched| {
        let Ok(word) = std::str::from_utf8(word) else { return };
        let matched = if word == term.text { Matched::Itself } else { matched };
        let entry = words.entry(word.to_owned()).or_insert((0, matched));
        entry.0 += docs;
        entry.1 = entry.1.min(matched);
    };
    let typos = (term.typos > 0).then(|| typo_automaton(term));
    // The words with the same stem start with all of it but its last
    // letter (study, studies: studi), or with all of a short stem.
    let stem_start = term.stem.as_deref().map(|stem| {
        let shorter = stem.char_indices().last().map_or(stem, |(i, _)| &stem[..i]);
        if shorter.chars().count() >= 3 { shorter } else { stem }
    });
    for segment in searcher.segment_readers() {
        let index = segment.inverted_index(field).map_err(search_error)?;
        let dict = index.terms();
        if term.prefix {
            let mut stream = dict.range().ge(term.text.as_bytes()).into_stream()?;
            while stream.advance() && stream.key().starts_with(term.text.as_bytes()) {
                add(stream.key(), stream.value().doc_freq, Matched::Prefix);
            }
        } else if let Some(info) = dict.get(term.text.as_bytes())? {
            add(term.text.as_bytes(), info.doc_freq, Matched::Itself);
        }
        if let (Some(stem), Some(start)) = (&term.stem, stem_start) {
            let mut stream = dict.range().ge(start.as_bytes()).into_stream()?;
            while stream.advance() && stream.key().starts_with(start.as_bytes()) {
                let Ok(word) = std::str::from_utf8(stream.key()) else { continue };
                if query::stem(word).as_ref() == Some(stem) {
                    add(stream.key(), stream.value().doc_freq, Matched::Stem);
                }
            }
        }
        if let Some(typos) = &typos {
            // Not among the Korean words: a word with a typo is five letters
            // or more (`typos_for`) and a Korean one a pair of syllables, so
            // none is a typo away; and the automaton, which reads bytes,
            // walks every pair of them before it knows (2026-12-22: 3 ms a
            // segment where half the words are Korean).
            for among in [dict.search(Typos(typos)).lt(HANGUL_FIRST), dict.search(Typos(typos)).gt(HANGUL_LAST)] {
                let mut stream = among.into_stream()?;
                while stream.advance() {
                    add(stream.key(), stream.value().doc_freq, Matched::Typo);
                }
            }
        }
    }
    let mut words: Vec<(String, (u32, Matched))> = words.into_iter().collect();
    words.sort_by(|a, b| a.1.1.cmp(&b.1.1).then_with(|| b.1.0.cmp(&a.1.0)).then_with(|| a.0.cmp(&b.0)));
    words.truncate(EXPANDED_WORDS);
    Ok(words)
}

/// The first and the last Hangul syllable (가, 힣) as the index has them, in bytes.
const HANGUL_FIRST: &[u8] = "가".as_bytes();
const HANGUL_LAST: &[u8] = "힣".as_bytes();

/// How an indexed word matched a query word, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Matched {
    Itself,
    Stem,
    Prefix,
    Typo,
}

/// The automaton of the words a query word's typos away, built from one
/// builder per distance, made once (they take a while). The automaton of
/// a word takes a few ms to build too, and one search asks for it in each
/// field of each index (2026-12-22: 11 ms of a search of the notes), so
/// the last ones built are kept.
fn typo_automaton(term: &query::Term) -> std::sync::Arc<DFA> {
    static BUILDERS: OnceLock<[LevenshteinAutomatonBuilder; 2]> = OnceLock::new();
    static BUILT: Mutex<Vec<((String, u8), std::sync::Arc<DFA>)>> = Mutex::new(Vec::new());
    /// A search's words, the days' and the notes', as typed letter by letter for a while.
    const KEPT: usize = 64;
    let typos = term.typos.clamp(1, 2);
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, dfa)) = built.iter().find(|((text, edits), _)| *text == term.text && *edits == typos) {
        return dfa.clone();
    }
    let builders = BUILDERS.get_or_init(|| [LevenshteinAutomatonBuilder::new(1, true), LevenshteinAutomatonBuilder::new(2, true)]);
    let dfa = std::sync::Arc::new(builders[usize::from(typos) - 1].build_dfa(&term.text));
    if built.len() == KEPT {
        built.remove(0);
    }
    built.push(((term.text.clone(), typos), dfa.clone()));
    dfa
}

/// A typo automaton for tantivy's term dictionary (as tantivy's own
/// `FuzzyTermQuery` wraps it).
struct Typos<'a>(&'a DFA);

impl Automaton for Typos<'_> {
    type State = u32;

    fn start(&self) -> u32 {
        self.0.initial_state()
    }

    fn is_match(&self, state: &u32) -> bool {
        matches!(self.0.distance(*state), Distance::Exact(_))
    }

    fn can_match(&self, state: &u32) -> bool {
        *state != levenshtein_automata::SINK_STATE
    }

    fn accept(&self, state: &u32, byte: u8) -> u32 {
        self.0.transition(*state, byte)
    }
}

fn set_stamp(stamps: &mut HashMap<String, Indexed>, date: &str, stamp: Option<Indexed>) {
    match stamp {
        Some(stamp) => stamps.insert(date.to_owned(), stamp),
        None => stamps.remove(date),
    };
}

/// A match's weight for a day `age` days old: 1 today, halving every
/// `HALF_LIFE_DAYS` toward `OLDEST_WEIGHT`, so a much better old match
/// still wins.
fn recency(age: i64) -> f64 {
    OLDEST_WEIGHT + (1.0 - OLDEST_WEIGHT) * 0.5f64.powf(age.max(0) as f64 / HALF_LIFE_DAYS)
}

#[cfg(test)]
mod tests;

/// What an entry says: its text and its replies' texts, without their
/// marker lines (a reply's time isn't what it says).
fn entry_words(entry: &Entry) -> String {
    let mut words = entry.body.clone();
    for reply in &entry.replies {
        words.push_str(&reply.body);
    }
    words
}

/// A preamble without the day's subtitle and summary lines, which aren't
/// what the day says but the agent's words about it.
fn without_subtitle(preamble: &str) -> &str {
    let mut rest = preamble;
    for _ in 0..2 {
        match rest.split_once('\n') {
            Some((first, after)) if crate::daylog::about_day(first.trim_end_matches('\r')) => rest = after,
            _ => break,
        }
    }
    rest
}
