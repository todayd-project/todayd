//! My notes and the articles kept from the web, in an index
//! (docs/epics/done/search.md, Decisions, 2026-12-22): until then every
//! search read all of them and matched them word by word, which took as
//! long as the journal was large.
//!
//! The index is one of their own, in a folder inside the days' (`FOLDER`):
//! the days' index counts its documents and their lengths to weigh a
//! match, so theirs in it would move the days' order. Like the days', it
//! is a cache: deleted and made anew when missing, damaged or another
//! version, with nothing in it that the files don't say.
//!
//! A note is a document for itself (its title and summary, at line 0) and
//! one for each section of its document, as `more::sections` cuts it; an
//! article is one document. Each holds its own words (`body`), the words of
//! its heading or title (`head`) and, for a note's, the words of the titles
//! over it (`above`: its note's title and the titles of the indexes the
//! note is filed under). A file's documents are replaced together, by its
//! name, when its stamp changes, as a day's are; a note's also when the
//! titles of the indexes over it change, though its own file didn't.
//!
//! A search reads the lists of the indexed words the query's words stand
//! for (`expand`, as the days' search has them) and nothing else of the
//! journal: which documents have which of the words, how many times, and
//! where. The order is then the notes' own, as it was when they were read
//! whole (`SearchIndex::notes`), not the days' BM25. The files of the few
//! results shown are read for their snippets.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use chrono::NaiveDate;
use tantivy::{
    DocAddress, DocId, DocSet, IndexReader, IndexWriter, ReloadPolicy, TERMINATED, TantivyDocument, TantivyError, Term,
    collector::DocSetCollector,
    postings::Postings,
    query::TermQuery,
    schema::{FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions, Value},
};

use super::{
    BUILD_COMMIT_EVERY, Query, SearchIndex, Stamp, TOKENIZER, WRITER_MEMORY, expand,
    more::{self, ArticleFound, NoteFound},
    recency, search_error, stamp, words,
};
use crate::{
    articles, indexes,
    journal::{Error, Result, parse_date},
    notes,
};

/// Where the index is, in the days' index's folder.
pub(super) const FOLDER: &str = "beyond";
/// Changes when what is indexed, or how, changes: an index from another
/// version is made anew.
const VERSION: &str = "todayd-search-beyond 1";

/// What a document is: a note's section or the note itself, an article,
/// and each one's file with its stamp.
const NOTE: u64 = 1;
const ARTICLE: u64 = 2;
const NOTE_FILE: u64 = 3;
const ARTICLE_FILE: u64 = 4;

struct Fields {
    kind: Field,
    /// The file its documents are replaced by: `n/<name>`, `a/<name>`.
    name: Field,
    /// The line a note's section starts on, as its page has the document; 0 for the note itself.
    line: Field,
    /// Its own words, with where each stands; the words of the titles
    /// over it; and those of its heading, or of its title.
    body: Field,
    above: Field,
    head: Field,
    /// The day the note last changed or the article was kept, in days
    /// since 1970-01-01; none when its file doesn't say.
    changed: Field,
    archived: Field,
    /// The start of its name as a number: what results of one score are ordered by.
    sort: Field,
    /// On a file's document: the stamp it was indexed at, and for a
    /// note's what the titles over it said (`said`).
    size: Field,
    mtime: Field,
    said: Field,
}

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let kind = b.add_u64_field("kind", INDEXED | FAST);
    let name = b.add_text_field("name", STRING | STORED);
    let line = b.add_u64_field("line", FAST);
    let words = |option| TextOptions::default().set_indexing_options(TextFieldIndexing::default().set_tokenizer(TOKENIZER).set_index_option(option));
    // Positions: whether a section says the words next to each other.
    let body = b.add_text_field("body", words(IndexRecordOption::WithFreqsAndPositions));
    let above = b.add_text_field("above", words(IndexRecordOption::Basic));
    let head = b.add_text_field("head", words(IndexRecordOption::Basic));
    let changed = b.add_i64_field("changed", FAST);
    let archived = b.add_u64_field("archived", FAST);
    let sort = b.add_u64_field("sort", FAST);
    let size = b.add_u64_field("size", FAST);
    let mtime = b.add_u64_field("mtime", FAST);
    let said = b.add_u64_field("said", FAST);
    (b.build(), Fields { kind, name, line, body, above, head, changed, archived, sort, size, mtime, said })
}

/// The index of my notes and of the articles, open for reading and writing.
pub(super) struct Beyond {
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    f: Fields,
    /// Changes written but not committed.
    dirty: AtomicBool,
    /// The notes and the articles in it, with the stamps their files had,
    /// read from it by the first `catch_up`.
    kept: Mutex<Option<Kept>>,
}

impl Beyond {
    /// Opens the index in `dir`, or makes a new, empty one there if it is
    /// missing, damaged or from another version.
    pub(super) fn open(dir: &Path) -> Result<Self> {
        let existing = || -> std::result::Result<tantivy::Index, String> {
            if !dir.join("meta.json").is_file() {
                return Err("none yet".into());
            }
            let index = tantivy::Index::open_in_dir(dir).map_err(|e| e.to_string())?;
            let payload = index.load_metas().map_err(|e| e.to_string())?.payload;
            if payload.as_deref() != Some(VERSION) {
                return Err(format!("version {payload:?}"));
            }
            if index.schema() != schema().0 {
                return Err("another schema".into());
            }
            Ok(index)
        };
        let (index, new) = match existing() {
            Ok(index) => (index, false),
            Err(why) => {
                if dir.exists() {
                    eprintln!("todayd: making the notes' search index anew ({why})");
                    fs::remove_dir_all(dir)?;
                }
                fs::create_dir_all(dir)?;
                (tantivy::Index::create_in_dir(dir, schema().0).map_err(search_error)?, true)
            }
        };
        index.tokenizers().register(TOKENIZER, words::Words);
        let writer = index.writer_with_num_threads(1, WRITER_MEMORY).map_err(|e| match e {
            TantivyError::LockFailure(..) => Error::new("busy", "The search index is in use by another copy of Todayd"),
            e => search_error(e),
        })?;
        let reader = index.reader_builder().reload_policy(ReloadPolicy::Manual).try_into().map_err(search_error)?;
        let this = Self { reader, writer: Mutex::new(writer), f: schema().1, dirty: AtomicBool::new(new), kept: Mutex::new(None) };
        // An empty index is still this version's.
        this.commit()?;
        Ok(this)
    }

    /// Commits the changes written since the last commit, if any, and
    /// makes them visible to searches.
    pub(super) fn commit(&self) -> Result<()> {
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
}

/// The notes and the articles in the index: each with the stamp its file
/// had, a note also with what the titles over it said (`said`).
#[derive(Default)]
pub(super) struct Kept {
    notes: HashMap<String, (Stamp, u64)>,
    articles: HashMap<String, Stamp>,
}

/// The journal's indexes as the link index has them, but the top one,
/// whose name says nothing: each one's file name and title.
pub(super) fn indexes(index: &crate::links::Links) -> Vec<(String, String)> {
    index.files().filter(|from| from.index).filter_map(|from| Some((from.note()?.to_owned(), from.title.clone()))).filter(|(name, _)| name != indexes::TOP).collect()
}

/// The articles' files in the journal at `root`, by their names, with
/// their stamps. None when it has none.
fn article_files(root: &Path) -> Vec<(String, Stamp)> {
    let Ok(items) = fs::read_dir(root.join(articles::FOLDER)) else { return Vec::new() };
    let mut files = Vec::new();
    for item in items.flatten() {
        let Ok(file) = item.file_name().into_string() else { continue };
        let Some(name) = file.strip_suffix(".md").filter(|name| notes::is_name(name)) else { continue };
        let Ok(meta) = fs::symlink_metadata(item.path()) else { continue };
        if meta.is_file() {
            files.push((name.to_owned(), stamp(&meta)));
        }
    }
    files
}

/// A file with the stamp it had just before it was read; `None` if it is gone.
fn read(path: &Path) -> Result<Option<(Stamp, String)>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match fs::read(path) {
        Ok(bytes) => Ok(Some((stamp(&meta), String::from_utf8_lossy(&bytes).into_owned()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// For each note of `present` filed under an index, the titles of the
/// indexes over it, and of the indexes those are filed under, as one line
/// of words: what else a note is found by. Each index once, so indexes
/// that link each other end; in the order of their names, so the same
/// indexes say the same line.
fn above(root: &Path, indexes: &[(String, String)], present: &HashSet<&str>) -> HashMap<String, String> {
    let titles: HashMap<&str, &str> = indexes.iter().map(|(name, title)| (name.as_str(), title.as_str())).collect();
    // For each file, the indexes that have a row for it.
    let mut over: HashMap<String, Vec<&str>> = HashMap::new();
    for (name, _) in indexes {
        let Ok(text) = fs::read_to_string(root.join(notes::path(name))) else { continue };
        for row in indexes::rows(&text) {
            if present.contains(row.as_str()) {
                over.entry(row).or_default().push(name.as_str());
            }
        }
    }
    let mut out = HashMap::new();
    for &name in present {
        let (mut seen, mut next) = (HashSet::new(), vec![name]);
        while let Some(at) = next.pop() {
            for &index in over.get(at).into_iter().flatten() {
                if index != name && seen.insert(index) {
                    next.push(index);
                }
            }
        }
        if seen.is_empty() {
            continue;
        }
        let mut seen: Vec<&str> = seen.into_iter().collect();
        seen.sort_unstable();
        out.insert(name.to_owned(), seen.into_iter().map(|index| format!("{} ", titles[index])).collect());
    }
    out
}

/// A number for what the titles over a note say: kept with the note, to
/// know one to read again though its own file didn't change. FNV-1a.
fn said(words: &str) -> u64 {
    words.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The start of `text`, lowercased, as a number that orders as it does.
fn order(text: &str) -> u64 {
    let mut start = [0u8; 8];
    for (to, from) in start.iter_mut().zip(text.to_lowercase().bytes()) {
        *to = from;
    }
    u64::from_be_bytes(start)
}

fn day_of(date: Option<&str>) -> Option<i64> {
    Some(parse_date(date?).ok()?.signed_duration_since(NaiveDate::default()).num_days())
}

impl SearchIndex {
    /// `catch_up`, for the notes and the articles: each file whose stamp
    /// differs from when it was indexed is read again, each one gone is
    /// dropped, and a note is read again when the titles of the indexes
    /// over it changed (`indexes`: the journal's, from the link index).
    /// When no file of `notes/` changed, nothing of it is read. `files`:
    /// the notes' files and their stamps, as the link index has just found
    /// them. How many changed.
    pub(super) fn catch_up_beyond(&self, files: Vec<(String, Stamp)>, indexes: &[(String, String)], committed: &mut Instant) -> Result<usize> {
        let mut kept = self.beyond.kept.lock().unwrap();
        if kept.is_none() {
            *kept = Some(self.indexed_beyond()?);
        }
        let kept = kept.as_mut().expect("read above");
        let mut changed = 0;
        let mut pace = |index: &Self| -> Result<()> {
            if committed.elapsed() >= BUILD_COMMIT_EVERY {
                index.commit()?;
                *committed = Instant::now();
            }
            Ok(())
        };

        let present: HashSet<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        let gone: Vec<String> = kept.notes.keys().filter(|name| !present.contains(String::as_str(name))).cloned().collect();
        // An index is a file of `notes/` too: the titles over a note change only when one of these does.
        if !gone.is_empty() || files.iter().any(|(name, stamp)| kept.notes.get(name).map(|(at, _)| at) != Some(stamp)) {
            let above = above(&self.root, indexes, &present);
            for name in gone {
                self.forget(&format!("n/{name}"));
                kept.notes.remove(&name);
                changed += 1;
            }
            for (name, stamp) in &files {
                let over = above.get(name).map_or("", String::as_str);
                if kept.notes.get(name) == Some(&(*stamp, said(over))) {
                    continue;
                }
                match self.index_note(name, over)? {
                    Some(at) => kept.notes.insert(name.clone(), at),
                    None => kept.notes.remove(name),
                };
                changed += 1;
                pace(self)?;
            }
        }

        let files = article_files(&self.root);
        let present: HashSet<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        let gone: Vec<String> = kept.articles.keys().filter(|name| !present.contains(String::as_str(name))).cloned().collect();
        for name in gone {
            self.forget(&format!("a/{name}"));
            kept.articles.remove(&name);
            changed += 1;
        }
        for (name, stamp) in &files {
            if kept.articles.get(name) == Some(stamp) {
                continue;
            }
            match self.index_article(name)? {
                Some(at) => kept.articles.insert(name.clone(), at),
                None => kept.articles.remove(name),
            };
            changed += 1;
            pace(self)?;
        }
        Ok(changed)
    }

    /// The notes and the articles in the index, with the stamps their files had.
    fn indexed_beyond(&self) -> Result<Kept> {
        let searcher = self.beyond.reader.searcher();
        let mut kept = Kept::default();
        for kind in [NOTE_FILE, ARTICLE_FILE] {
            let files = TermQuery::new(Term::from_field_u64(self.beyond.f.kind, kind), IndexRecordOption::Basic);
            for address in searcher.search(&files, &DocSetCollector).map_err(search_error)? {
                let fast = searcher.segment_reader(address.segment_ord).fast_fields();
                let value = |name: &str| fast.u64(name).ok().and_then(|c| c.first(address.doc_id));
                let (Some(size), Some(mtime)) = (value("size"), value("mtime")) else { continue };
                let key = self.name_of(&searcher, address)?;
                match key.split_at_checked(2) {
                    Some(("n/", name)) if kind == NOTE_FILE => kept.notes.insert(name.to_owned(), ((size, mtime), value("said").unwrap_or(0))).map(drop),
                    Some(("a/", name)) if kind == ARTICLE_FILE => kept.articles.insert(name.to_owned(), (size, mtime)).map(drop),
                    _ => None,
                };
            }
        }
        Ok(kept)
    }

    /// The file a document is of, as the index keeps it (`n/<name>`, `a/<name>`).
    fn name_of(&self, searcher: &tantivy::Searcher, address: DocAddress) -> Result<String> {
        let doc: TantivyDocument = searcher.doc(address).map_err(search_error)?;
        Ok(doc.get_first(self.beyond.f.name).and_then(|v| v.as_str()).unwrap_or_default().to_owned())
    }

    /// Drops every document of the file kept as `key`, at the next commit.
    fn forget(&self, key: &str) {
        self.beyond.writer.lock().unwrap().delete_term(Term::from_field_text(self.beyond.f.name, key));
        self.beyond.dirty.store(true, Ordering::SeqCst);
    }

    /// A document of file `key`, of `kind`, at `line`.
    fn document(&self, key: &str, kind: u64, line: usize) -> TantivyDocument {
        let mut doc = TantivyDocument::new();
        doc.add_text(self.beyond.f.name, key);
        doc.add_u64(self.beyond.f.kind, kind);
        doc.add_u64(self.beyond.f.line, line as u64);
        doc
    }

    /// The document that says file `key` is indexed as of `stamp`.
    fn file(&self, key: &str, kind: u64, (size, mtime): Stamp, said: u64) -> TantivyDocument {
        let mut doc = self.document(key, kind, 0);
        doc.add_u64(self.beyond.f.size, size);
        doc.add_u64(self.beyond.f.mtime, mtime);
        doc.add_u64(self.beyond.f.said, said);
        doc
    }

    /// Indexes note `name` from its file, under the titles of the indexes
    /// over it (`over`), in place of what the index had of it; an index
    /// has no document to find, only its file's stamp. What it is now
    /// kept at, or `None` if the file is gone.
    fn index_note(&self, name: &str, over: &str) -> Result<Option<(Stamp, u64)>> {
        let read = read(&self.root.join(notes::path(name)))?;
        let key = format!("n/{name}");
        let f = &self.beyond.f;
        let writer = self.beyond.writer.lock().unwrap();
        writer.delete_term(Term::from_field_text(f.name, &key));
        self.beyond.dirty.store(true, Ordering::SeqCst);
        let Some((stamp, text)) = read else { return Ok(None) };
        let meta = notes::meta(&text);
        if !meta.index {
            let title = notes::title_of(name, &meta);
            // What every document of the note says of it.
            let of_note = |line: usize, body: &str, head: &str, above: &str| {
                let mut doc = self.document(&key, NOTE, line);
                doc.add_text(f.body, body);
                doc.add_text(f.head, head);
                doc.add_text(f.above, above);
                doc.add_u64(f.archived, u64::from(meta.status == notes::Status::Archived));
                doc.add_u64(f.sort, order(name));
                if let Some(day) = day_of(meta.updated.as_deref()) {
                    doc.add_i64(f.changed, day);
                }
                doc
            };
            // The note itself, by its title and summary, under its indexes.
            writer.add_document(of_note(0, &more::top_of(title, &meta.summary), title, over)).map_err(search_error)?;
            // A section is under its note's title and the indexes' over that.
            let above = format!("{title} {over}");
            for (line, section) in more::sections(&notes::document(&text)) {
                let section = more::without_links(section);
                // Its heading's line, when it has one: a match there counts for more.
                let head = if more::heading_of(&section).is_empty() { "" } else { section.lines().next().unwrap_or_default() };
                writer.add_document(of_note(line, &section, head, &above)).map_err(search_error)?;
            }
        }
        let said = said(over);
        writer.add_document(self.file(&key, NOTE_FILE, stamp, said)).map_err(search_error)?;
        Ok(Some((stamp, said)))
    }

    /// Indexes article `name` from its file, in place of what the index
    /// had of it: one document, its title over its text. A file that isn't
    /// a page kept from the web (no address) has only its stamp. The stamp
    /// it is now kept at, or `None` if the file is gone.
    fn index_article(&self, name: &str) -> Result<Option<Stamp>> {
        let read = read(&self.root.join(articles::path(name)))?;
        let key = format!("a/{name}");
        let f = &self.beyond.f;
        let writer = self.beyond.writer.lock().unwrap();
        writer.delete_term(Term::from_field_text(f.name, &key));
        self.beyond.dirty.store(true, Ordering::SeqCst);
        let Some((stamp, text)) = read else { return Ok(None) };
        let meta = articles::meta(&text);
        if articles::key(&meta.url).is_some() {
            let mut doc = self.document(&key, ARTICLE, 0);
            doc.add_text(f.body, format!("{}\n{}", meta.title, more::without_links(articles::body(&text))));
            doc.add_text(f.head, &meta.title);
            doc.add_u64(f.sort, order(&meta.title));
            if let Some(day) = day_of(meta.kept.as_deref()) {
                doc.add_i64(f.changed, day);
            }
            writer.add_document(doc).map_err(search_error)?;
        }
        writer.add_document(self.file(&key, ARTICLE_FILE, stamp, 0)).map_err(search_error)?;
        Ok(Some(stamp))
    }

    /// The documents of `kind` that have every word of `query`, or, with
    /// `under`, at least one of them, the rest in the titles over them:
    /// each with which words it has where, and what its order is worked
    /// out from. Read from the lists of the indexed words the query's
    /// words stand for; with `near`, also where they stand, for the
    /// documents that have them all.
    fn matched(&self, searcher: &tantivy::Searcher, query: &Query, kind: u64, under: bool, near: bool) -> Result<Vec<Matched>> {
        // A bit for each of the query's words: the first 64 (nobody types more).
        let terms = &query.terms[..query.terms.len().min(64)];
        let every = u64::MAX >> (64 - terms.len());
        // In each field, the indexed words the query's words stand for, each with the query's words it is.
        let words_in = |field: Field| -> Result<HashMap<String, u64>> {
            let mut words: HashMap<String, u64> = HashMap::new();
            for (i, term) in terms.iter().enumerate() {
                for (word, _) in expand(searcher, field, term)? {
                    *words.entry(word).or_default() |= 1 << i;
                }
            }
            Ok(words)
        };
        let f = &self.beyond.f;
        let fields = [(f.body, words_in(f.body)?), (f.head, words_in(f.head)?), (f.above, if under { words_in(f.above)? } else { HashMap::new() })];
        let mut out = Vec::new();
        for (ord, segment) in searcher.segment_readers().iter().enumerate() {
            let fast = segment.fast_fields();
            // A segment none of whose documents has a field has no column for it.
            let number = |name: &str| fast.column_opt::<u64>(name).map_err(search_error);
            let Some(kinds) = number("kind")? else { continue };
            let ours = |doc: DocId| !segment.is_deleted(doc) && kinds.first(doc) == Some(kind);
            // By document: a common word is in most of them, so a place for each, not a table.
            let mut found: Vec<Option<Matched>> = vec![None; segment.max_doc() as usize];
            for (field, words) in &fields {
                let inverted = segment.inverted_index(*field).map_err(search_error)?;
                for (word, &bits) in words {
                    let Some(mut postings) = inverted.read_postings(&Term::from_field_text(*field, word), IndexRecordOption::WithFreqs)? else { continue };
                    while postings.doc() != TERMINATED {
                        let doc = postings.doc();
                        if ours(doc) {
                            let m = found[doc as usize].get_or_insert_with(|| Matched::new(ord as u32, doc));
                            if *field == f.body {
                                m.own |= bits;
                                m.count += postings.term_freq();
                            } else if *field == f.head {
                                m.head |= bits;
                            } else {
                                m.above |= bits;
                            }
                        }
                        postings.advance();
                    }
                }
            }
            let mut found: HashMap<DocId, Matched> = found.into_iter().flatten().filter(|m| m.own == every || (under && m.own != 0 && m.own | m.above == every)).map(|m| (m.doc, m)).collect();
            if found.is_empty() {
                continue;
            }
            // Where the words stand in those that have them all: next to each other, as typed, or apart.
            if near && terms.len() > 1 {
                let mut places: HashMap<DocId, Vec<(usize, usize, u64)>> = HashMap::new();
                let inverted = segment.inverted_index(f.body).map_err(search_error)?;
                let mut at = Vec::new();
                for (word, &bits) in &fields[0].1 {
                    let Some(mut postings) = inverted.read_postings(&Term::from_field_text(f.body, word), IndexRecordOption::WithFreqsAndPositions)? else { continue };
                    while postings.doc() != TERMINATED {
                        let doc = postings.doc();
                        if found.get(&doc).is_some_and(|m| m.own == every) {
                            postings.positions(&mut at);
                            places.entry(doc).or_default().extend(at.iter().map(|&place| (place as usize, 0, bits)));
                        }
                        postings.advance();
                    }
                }
                for (doc, mut places) in places {
                    places.sort_unstable();
                    let together = query.nearest_of(&places).is_some_and(|near| near.held == terms.len() && near.span <= terms.len());
                    found.get_mut(&doc).expect("found above").together = together;
                }
            }
            let (lines, archived, sorts) = (number("line")?, number("archived")?, number("sort")?);
            let changed = fast.column_opt::<i64>("changed").map_err(search_error)?;
            let of = |column: &Option<tantivy::columnar::Column<u64>>, doc: DocId| column.as_ref().and_then(|c| c.first(doc)).unwrap_or(0);
            for (doc, mut m) in found {
                m.line = of(&lines, doc) as usize;
                m.archived = of(&archived, doc) != 0;
                m.sort = of(&sorts, doc);
                m.changed = changed.as_ref().and_then(|c| c.first(doc));
                m.named = m.head == every;
                out.push(m);
            }
        }
        Ok(out)
    }

    /// The first `limit` of `scored` in `order` (which leaves alone what
    /// only a file's name tells apart), each with its file's name. The
    /// names are read for those alone that may be among them: the ones in
    /// order by the rest and by the start of the name, which the index
    /// keeps as a number (`sort`).
    fn first<T>(&self, searcher: &tantivy::Searcher, mut scored: Vec<(Matched, T)>, limit: usize, order: impl Fn(&(Matched, T), &(Matched, T)) -> std::cmp::Ordering) -> Result<Vec<(String, Matched)>> {
        let rough = |a: &(Matched, T), b: &(Matched, T)| order(a, b).then(a.0.sort.cmp(&b.0.sort));
        scored.sort_by(&rough);
        // With the last one that fits, those the rest of a name could still put before it.
        let fit = match scored.get(limit - 1) {
            Some(last) => scored.iter().take_while(|s| rough(s, last).is_le()).count(),
            None => scored.len(),
        };
        scored.truncate(fit);
        let mut named = Vec::with_capacity(scored.len());
        for found in scored {
            let key = self.name_of(searcher, DocAddress::new(found.0.segment, found.0.doc))?;
            named.push((key.get(2..).unwrap_or_default().to_owned(), found));
        }
        named.sort_by(|(x, a), (y, b)| rough(a, b).then_with(|| x.to_lowercase().cmp(&y.to_lowercase())).then_with(|| x.cmp(y)).then(a.0.line.cmp(&b.0.line)));
        named.truncate(limit);
        Ok(named.into_iter().map(|(name, (m, _))| (name, m)).collect())
    }

    /// The notes' sections and summaries with every word of `query`: a note
    /// the query names first, then one whose summary has the words, then the
    /// sections, those with the words next to each other first
    /// (`Query::together`), then the most matches first, each weighed by how
    /// lately its note's document changed (`updated:`, on the days' curve,
    /// `recency`; the developer, 2026-11-19); active notes before archived;
    /// at most `limit`.
    /// A section is found by the titles over it too: a word it lacks may be
    /// in its note's title or in the title of an index the note is filed
    /// under, any level up, when a word of the query is in the section itself
    /// (the developer, 2026-12-21: a note filed under an index wasn't found
    /// by the index's name and a word of the note), so "Lisbon budget" finds
    /// the Budget section of a note filed under Lisbon and "Lisbon" alone
    /// doesn't list every section there. The note itself likewise, by its
    /// indexes. Those come after the results with every word their own.
    /// None when the query says a time: a note has no day.
    ///
    /// Found in the index, as of the last `catch_up`; each result's words
    /// are read from its file as it is now, and one whose section is gone
    /// from the file since is left out. Commits first, as `search` does.
    pub fn notes(&self, query: &Query, limit: usize) -> Result<Vec<NoteFound>> {
        if self.ready() {
            self.commit()?;
        }
        if query.terms.is_empty() || query.when.is_some() || limit == 0 {
            return Ok(Vec::new());
        }
        let searcher = self.beyond.reader.searcher();
        let today = day_of(Some(&notes::today()));
        // Each with whether it took a word from a title over it (those after the rest), and its score.
        let scored: Vec<(Matched, (bool, f64))> = self
            .matched(&searcher, query, NOTE, true, true)?
            .into_iter()
            .map(|m| {
                let taken = !m.has_all(query);
                let n = m.count as f64;
                let score = if m.line == 0 {
                    // Its title or summary: the note itself, before its sections;
                    // one the query names (every word in its title) before one
                    // whose summary has the words.
                    n * m.weight(today) + 1000.0 + if m.named { 1000.0 } else { 0.0 }
                } else {
                    // A match in the heading counts for more; the words next to each
                    // other, as typed, come before any section that has them apart.
                    (n + if m.head != 0 { 10.0 } else { 0.0 }) * m.weight(today) + if m.together { 500.0 } else { 0.0 }
                };
                (m, (taken, score))
            })
            .collect();
        let first = self.first(&searcher, scored, limit, |(x, (p, a)), (y, (q, b))| x.archived.cmp(&y.archived).then(p.cmp(q)).then(b.total_cmp(a)))?;
        // Each file read once, however many of its sections are among them.
        let mut opened: HashMap<String, Option<more::Opened>> = HashMap::new();
        let mut found = Vec::new();
        for (name, m) in first {
            let note = opened.entry(name.clone()).or_insert_with(|| fs::read_to_string(self.root.join(notes::path(&name))).ok().map(|text| more::Opened::of(&text)));
            found.extend(note.as_ref().and_then(|note| note.found(&name, m.line, query)));
        }
        Ok(found)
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
    /// one list by words it would stand over my two lines on it. Found in the
    /// index, as the notes are (`notes`); those shown are read for their snippets.
    pub fn articles(&self, query: &Query, limit: usize) -> Result<Vec<ArticleFound>> {
        if self.ready() {
            self.commit()?;
        }
        if query.terms.is_empty() || query.when.is_some() || limit == 0 {
            return Ok(Vec::new());
        }
        let searcher = self.beyond.reader.searcher();
        let today = day_of(Some(&notes::today()));
        let scored: Vec<(Matched, f64)> = self
            .matched(&searcher, query, ARTICLE, false, false)?
            .into_iter()
            .map(|m| {
                let score = m.count as f64 * m.weight(today) + if m.named { 1000.0 } else { 0.0 };
                (m, score)
            })
            .collect();
        // An article's `sort` is its title's start, so equal scores are in their titles' order; then by file.
        let first = self.first(&searcher, scored, limit, |(_, a), (_, b)| b.total_cmp(a))?;
        Ok(first.into_iter().filter_map(|(name, _)| Some(more::article_found(&name, &fs::read_to_string(self.root.join(articles::path(&name))).ok()?, query))).collect())
    }
}

/// A document a search found: which of the query's words (a bit each) its
/// own text has, its heading or title has, and the titles over it have;
/// how many of its words match; and what the index keeps of it for its
/// place among the results.
#[derive(Debug, Clone, Copy)]
struct Matched {
    segment: u32,
    doc: DocId,
    own: u64,
    head: u64,
    above: u64,
    count: u32,
    /// Its own text has every word, next to each other as typed.
    together: bool,
    /// Its heading or title has every word.
    named: bool,
    line: usize,
    archived: bool,
    sort: u64,
    changed: Option<i64>,
}

impl Matched {
    fn new(segment: u32, doc: DocId) -> Self {
        Matched { segment, doc, own: 0, head: 0, above: 0, count: 0, together: false, named: false, line: 0, archived: false, sort: 0, changed: None }
    }

    /// Whether its own text has every word of `query`.
    fn has_all(&self, query: &Query) -> bool {
        self.own == u64::MAX >> (64 - query.terms.len().min(64))
    }

    /// Its weight by how lately it changed, as of `today`. One with no
    /// day (none since it was made, or not yet given one) weighs as one
    /// changed today: unknown isn't old.
    fn weight(&self, today: Option<i64>) -> f64 {
        match (today, self.changed) {
            (Some(today), Some(changed)) => recency(today - changed),
            _ => 1.0,
        }
    }
}
