//! Search by meaning (docs/epics/done/search-by-meaning.md): what of a day is
//! embedded, the models it can be embedded with, and the vectors of a
//! journal, kept per model.
//!
//! Only my own writing is embedded: each entry I wrote with my replies in
//! its thread, each section I write in, and the day's free preamble.
//! Tool sections and the agent's posts and replies are left out, so a
//! long answer or a list of events can't make an entry look related to
//! anything; word search still finds them.
//!
//! The vectors are a cache like the word index: kept outside the journal,
//! one folder per model and one file per day, each with the day file's
//! size and mtime when it was read, so catching up stats the day files
//! and redoes only the days that changed. A chunk's vector is keyed by a
//! hash of its text: an unchanged entry is never embedded twice, even when
//! its day changes around it. The embedding itself is the caller's (the
//! pod's model), between `prepare_day` and `finish`.
//!
//! My notes' documents are embedded too, a section at a time, with the
//! note's title and summary as one more (TOP-7, TC-7), one file per note in
//! the model's `notes/` folder. Devices don't copy those: a search by
//! meaning needs the pod to embed the query anyway, so the pod answers the
//! query's nearest note sections with its vector (`search_notes`).

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use sha2::{Digest, Sha256};

use super::{Kind, Stamp, day_files, stamp};
use crate::{
    daylog::{DayLog, Entry},
    journal::{Error, Result, parse_date},
    requests,
};

/// An embedding model: what differs between models, so another is a
/// change of profile, not of code (the epic, "Swapping the model").
#[derive(Debug, PartialEq)]
pub struct Profile {
    /// Its name, which names its folder of vectors; with a version after
    /// `@`, raised when the same model is run differently.
    pub id: &'static str,
    /// Put before a query's text.
    pub query_prefix: &'static str,
    /// Put before each chunk of a document.
    pub document_prefix: &'static str,
    /// The longest chunk, in characters, kept within the model's context
    /// even for Korean (about a token a syllable).
    pub chunk_chars: usize,
    /// Its vectors' length.
    pub dims: usize,
    /// The similarity from which a result counts as related; `None` until
    /// it has been checked on a journal, and the model can't be used.
    pub related: Option<f32>,
}

/// The model the pod uses unless told otherwise.
pub const DEFAULT_MODEL: &str = "embeddinggemma-300m@1";

/// The models known to fit. Only EmbeddingGemma has been checked (build
/// step 1, 2026-11-06); the other two are the next to try.
pub const PROFILES: &[Profile] = &[
    Profile {
        id: "embeddinggemma-300m@1",
        query_prefix: "task: search result | query: ",
        document_prefix: "title: none | text: ",
        chunk_chars: 1500,
        dims: 768,
        // 0.28 from build step 1; 0.30 since short queries on the phone
        // brought loose results (2026-11-07): it kept every right answer of
        // the check and showed a third fewer others; 0.32 lost a Korean one.
        related: Some(0.30),
    },
    Profile { id: "bge-m3@1", query_prefix: "", document_prefix: "", chunk_chars: 6000, dims: 1024, related: None },
    Profile {
        id: "harrier-oss-v1-0.6b@1",
        query_prefix: "Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery: ",
        document_prefix: "",
        chunk_chars: 6000,
        dims: 1024,
        related: None,
    },
];

/// The profile named `id`, if it is known and checked.
pub fn profile(id: &str) -> Result<&'static Profile> {
    let profile = PROFILES.iter().find(|p| p.id == id).ok_or_else(|| Error::new("invalid", format!("No embedding model named {id}")))?;
    if profile.related.is_none() {
        return Err(Error::new("invalid", format!("{id} has no cutoff for related results yet: check it on a journal first")));
    }
    Ok(profile)
}

/// A part of a day that is embedded.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub kind: Kind,
    /// Its place among the day's entries or sections, as in word search.
    pub ordinal: u64,
    /// An entry's creation time, a section's id; empty for the preamble.
    pub label: String,
    pub text: String,
}

/// What of `log` is mine to embed (see the module's comment).
pub fn units(log: &DayLog) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut push = |kind, ordinal: usize, label: &str, text: String| {
        let text = without_images(&text);
        if !text.trim().is_empty() {
            units.push(Unit { kind, ordinal: ordinal as u64, label: label.to_owned(), text: text.trim().to_owned() });
        }
    };
    push(Kind::Preamble, 0, "", super::without_subtitle(&log.preamble).to_owned());
    for (i, section) in log.sections.iter().enumerate() {
        if section.fields.runs.is_none() {
            push(Kind::Section, i, &section.fields.id, section.body.clone());
        }
    }
    for (i, entry) in log.entries.iter().enumerate() {
        if requests::author(&entry.rest).is_none() {
            push(Kind::Entry, i, entry.label(), my_words(entry));
        }
    }
    units
}

/// An entry of mine and my replies in its thread, without the agent's.
fn my_words(entry: &Entry) -> String {
    let mut words = entry.body.clone();
    for reply in entry.replies.iter().filter(|r| requests::author(&r.rest).is_none()) {
        words.push_str(&reply.body);
    }
    words
}

/// `text` without its images (`![name](path)`), whose names say nothing.
fn without_images(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        // The name holds no `[`: in `![a ![b](c)`, the image is `![b](c)`.
        let end = after.find("](").filter(|&close| !after[..close].contains('[')).and_then(|close| after[close + 2..].find(')').map(|paren| start + 2 + close + 2 + paren + 1));
        match end {
            Some(end) if !rest[start..end].contains('\n') => {
                out.push_str(&rest[..start]);
                rest = &rest[end..];
            }
            _ => {
                out.push_str(&rest[..start + 2]);
                rest = &rest[start + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` in pieces of at most `max` characters, each a little over the
/// last (an eighth) so a thought cut in two is whole in one of them, cut
/// at a line break or a space where there is one in the last quarter.
pub fn chunks(text: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return vec![text.to_owned()];
    }
    let overlap = max / 8;
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut end = (start + max).min(chars.len());
        if end < chars.len() {
            let floor = start + max * 3 / 4;
            if let Some(cut) = (floor..end).rev().find(|&i| chars[i] == '\n').or_else(|| (floor..end).rev().find(|&i| chars[i].is_whitespace())) {
                end = cut + 1;
            }
        }
        out.push(chars[start..end].iter().collect());
        if end == chars.len() {
            return out;
        }
        start = end - overlap;
    }
}

/// A chunk's key: the first half of its text's SHA-256.
pub type Hash = [u8; 16];

pub fn hash(text: &str) -> Hash {
    let digest = Sha256::digest(text.as_bytes());
    digest[..16].try_into().expect("16 of 32 bytes")
}

/// A chunk's vector, in 8 bits: `values[i] * scale` is the unit vector's
/// part. A tenth of the space of 32-bit floats, and it scored the same in
/// build step 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector {
    pub scale: f32,
    pub values: Vec<i8>,
}

impl Vector {
    /// `v` made a unit vector and quantized.
    pub fn quantize(v: &[f32]) -> Self {
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(f32::MIN_POSITIVE);
        let largest = v.iter().fold(0f32, |m, x| m.max(x.abs())) / norm;
        let scale = largest.max(f32::MIN_POSITIVE) / 127.0;
        Self { scale, values: v.iter().map(|x| (x / norm / scale).round().clamp(-127.0, 127.0) as i8).collect() }
    }

    /// Its similarity to `query`, a unit vector of the same length.
    pub fn dot(&self, query: &[f32]) -> f32 {
        self.scale * self.values.iter().zip(query).map(|(&v, q)| v as f32 * q).sum::<f32>()
    }
}

/// One chunk of a unit and its vector, as a day's file keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub kind: Kind,
    pub ordinal: u64,
    pub label: String,
    pub hash: Hash,
    pub vector: Vector,
}

/// A day's vectors and the stamp its file had when they were made.
#[derive(Debug, Clone, PartialEq)]
struct Day {
    stamp: Stamp,
    records: Vec<Record>,
    /// Its file's tag (`tag`), which devices compare with theirs.
    tag: String,
}

/// A vectors file's tag: the start of its SHA-256, hex.
fn tag(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// A day or a note to embed: its chunks, the texts to give the model
/// (with the profile's prefix) for those without a vector yet, and the
/// vectors already known for the others.
#[derive(Debug)]
pub struct Work {
    /// The day's date, or the note's name.
    pub key: String,
    note: bool,
    /// `None`: the file is gone, and so are its vectors.
    stamp: Option<Stamp>,
    chunks: Vec<Chunk>,
}

#[derive(Debug)]
struct Chunk {
    kind: Kind,
    ordinal: u64,
    label: String,
    text: String,
    hash: Hash,
    known: Option<Vector>,
}

impl Work {
    /// The texts the model has to embed, in order.
    pub fn missing(&self, profile: &Profile) -> Vec<String> {
        self.chunks.iter().filter(|c| c.known.is_none()).map(|c| format!("{}{}", profile.document_prefix, c.text)).collect()
    }
}

/// A result by meaning: a unit and its best chunk's similarity.
#[derive(Debug, Clone, PartialEq)]
pub struct MeaningHit {
    pub date: String,
    pub kind: Kind,
    pub label: String,
    pub ordinal: u64,
    pub score: f32,
}

/// A section of a note's document (or, at line 0, its name and
/// description) found by meaning, as the pod answers a query with it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NoteHit {
    pub note: String,
    /// The line it starts on in the document, as `more::notes` has it.
    pub line: usize,
    /// Its heading, without `#`s: how a device finds it in its own copy,
    /// which may have moved by a line or two.
    pub heading: String,
    pub score: f32,
}

const MAGIC: &[u8; 4] = b"TDV1";
/// The folder in a model's that holds the notes' vectors.
const NOTES: &str = "notes";
/// The file in a model's folder that says every day has its vectors.
const COMPLETE: &str = "complete";

/// A journal's vectors for one model, in `<dir>/<model>/`, all in memory
/// (768 bytes a chunk: about 60 MB for ten years of large days).
pub struct Vectors {
    dir: PathBuf,
    root: PathBuf,
    pub profile: &'static Profile,
    days: Mutex<HashMap<String, Day>>,
    /// By note name; the records' ordinals are lines, their labels headings.
    notes: Mutex<HashMap<String, Day>>,
}

impl Vectors {
    /// Opens the vectors of `profile` for the journal at `root`, kept in
    /// `dir` (outside the journal). A day file that can't be read is
    /// dropped, to be made again.
    pub fn open(dir: &Path, root: &Path, profile: &'static Profile) -> Result<Self> {
        if dir.starts_with(root) {
            return Err(Error::new("invalid", "The vectors can't be kept inside the journal"));
        }
        let own = dir.join(folder_name(profile.id));
        fs::create_dir_all(&own)?;
        // Once: the notes' vectors were kept under "topics" until 2026-11-30.
        // To delete once the pod and every device have opened theirs.
        let (old, new) = (own.join("topics"), own.join(NOTES));
        if old.is_dir() && !new.exists() {
            let _ = fs::rename(&old, &new);
        }
        let mut days = HashMap::new();
        for item in fs::read_dir(&own)? {
            let path = item?.path();
            let Some(date) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".vec")).filter(|d| parse_date(d).is_ok()) else { continue };
            match fs::read(&path).ok().and_then(|bytes| decode(&bytes, profile.dims).map(|day| Day { tag: tag(&bytes), ..day })) {
                Some(day) => {
                    days.insert(date.to_owned(), day);
                }
                None => {
                    eprintln!("todayd: dropping unreadable vectors {}", path.display());
                    let _ = fs::remove_file(&path);
                }
            }
        }
        let mut notes = HashMap::new();
        if let Ok(items) = fs::read_dir(own.join(NOTES)) {
            for item in items.flatten() {
                let path = item.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".vec")).filter(|n| crate::notes::is_name(n)) else { continue };
                match fs::read(&path).ok().and_then(|bytes| decode(&bytes, profile.dims)) {
                    Some(day) => {
                        notes.insert(name.to_owned(), day);
                    }
                    None => {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
        Ok(Self { dir: dir.to_owned(), root: root.to_owned(), profile, days: Mutex::new(days), notes: Mutex::new(notes) })
    }

    fn own(&self) -> PathBuf {
        self.dir.join(folder_name(self.profile.id))
    }

    /// The days whose file changed or went since their vectors were made,
    /// newest first, then the days gone. Clears `complete` if any.
    pub fn changed_days(&self) -> Result<Vec<String>> {
        let files = day_files(&self.root)?;
        let days = self.days.lock().unwrap();
        let present: std::collections::HashSet<&str> = files.iter().map(|(d, _)| d.as_str()).collect();
        let mut changed: Vec<String> = files.iter().filter(|(date, stamp)| days.get(date).map(|d| d.stamp) != Some(*stamp)).map(|(d, _)| d.clone()).collect();
        changed.extend(days.keys().filter(|d| !present.contains(d.as_str())).cloned());
        if !changed.is_empty() {
            let _ = fs::remove_file(self.own().join(COMPLETE));
        }
        Ok(changed)
    }

    /// What it takes to bring `date` up to date: its chunks, with the
    /// vectors already known for them, from this day or any other.
    pub fn prepare_day(&self, date: &str) -> Result<Work> {
        parse_date(date)?;
        let read = read_file(&self.root.join(format!("{date}.md")))?;
        let units = read.as_ref().map(|(_, bytes)| units(&DayLog::parse(&String::from_utf8_lossy(bytes))).into_iter().map(|u| (u.kind, u.ordinal, u.label, u.text)).collect());
        Ok(self.work(date, false, read.map(|(stamp, _)| stamp), units))
    }

    /// The notes whose file changed or went since their vectors were made.
    pub fn changed_notes(&self) -> Result<Vec<String>> {
        let mut files = Vec::new();
        match fs::read_dir(self.root.join(crate::notes::FOLDER)) {
            Ok(items) => {
                for item in items.flatten() {
                    let Ok(file) = item.file_name().into_string() else { continue };
                    let Some(name) = file.strip_suffix(".md").filter(|n| crate::notes::is_name(n)) else { continue };
                    let Ok(meta) = fs::symlink_metadata(item.path()) else { continue };
                    if meta.is_file() {
                        files.push((name.to_owned(), stamp(&meta)));
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let notes = self.notes.lock().unwrap();
        let present: std::collections::HashSet<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        let mut changed: Vec<String> = files.iter().filter(|(name, stamp)| notes.get(name).map(|t| t.stamp) != Some(*stamp)).map(|(n, _)| n.clone()).collect();
        changed.extend(notes.keys().filter(|n| !present.contains(n.as_str())).cloned());
        Ok(changed)
    }

    /// What it takes to bring note `name` up to date (`more::note_units`).
    pub fn prepare_note(&self, name: &str) -> Result<Work> {
        if !crate::notes::is_name(name) {
            return Err(Error::new("invalid", format!("{name} can't be a note's name")));
        }
        let read = read_file(&self.root.join(crate::notes::path(name)))?;
        let units = read.as_ref().map(|(_, bytes)| {
            super::more::note_units(name, &String::from_utf8_lossy(bytes))
                .into_iter()
                .map(|(line, heading, text)| (if line == 0 { Kind::Preamble } else { Kind::Section }, line as u64, heading, text))
                .collect()
        });
        Ok(self.work(name, true, read.map(|(stamp, _)| stamp), units))
    }

    fn work(&self, key: &str, note: bool, stamp: Option<Stamp>, units: Option<Vec<(Kind, u64, String, String)>>) -> Work {
        let Some(units) = units else { return Work { key: key.to_owned(), note, stamp: None, chunks: Vec::new() } };
        let known: HashMap<Hash, Vector> = {
            let days = self.days.lock().unwrap();
            let notes = self.notes.lock().unwrap();
            days.values().chain(notes.values()).flat_map(|d| &d.records).map(|r| (r.hash, r.vector.clone())).collect()
        };
        let mut chunks = Vec::new();
        for (kind, ordinal, label, text) in units {
            for text in self::chunks(&text, self.profile.chunk_chars) {
                let hash = hash(&text);
                chunks.push(Chunk { kind, ordinal, label: label.clone(), known: known.get(&hash).cloned(), text, hash });
            }
        }
        Work { key: key.to_owned(), note, stamp, chunks }
    }

    /// Keeps `work`'s day or note with the model's vectors for its missing
    /// texts, in their order, or drops it if its file is gone.
    pub fn finish(&self, work: Work, embedded: Vec<Vec<f32>>) -> Result<()> {
        let (path, store) = if work.note {
            fs::create_dir_all(self.own().join(NOTES))?;
            (self.own().join(NOTES).join(format!("{}.vec", work.key)), &self.notes)
        } else {
            (self.own().join(format!("{}.vec", work.key)), &self.days)
        };
        let Some(stamp) = work.stamp else {
            store.lock().unwrap().remove(&work.key);
            match fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => return Ok(()),
            }
        };
        let mut embedded = embedded.into_iter();
        let mut records = Vec::with_capacity(work.chunks.len());
        for Chunk { kind, ordinal, label, hash, known, .. } in work.chunks {
            let vector = match known {
                Some(v) => v,
                None => {
                    let v = embedded.next().ok_or_else(|| Error::new("embed", "The model gave fewer vectors than texts"))?;
                    if v.len() != self.profile.dims {
                        return Err(Error::new("embed", format!("The model gave a vector of {} values, not {}", v.len(), self.profile.dims)));
                    }
                    Vector::quantize(&v)
                }
            };
            records.push(Record { kind, ordinal, label, hash, vector });
        }
        let mut day = Day { stamp, records, tag: String::new() };
        let bytes = encode(&day);
        day.tag = tag(&bytes);
        write_atomic(&path, &bytes)?;
        store.lock().unwrap().insert(work.key, day);
        Ok(())
    }

    /// Says every day has its vectors, and deletes other models' vectors,
    /// which can't be used with this model's queries.
    pub fn mark_complete(&self) -> Result<()> {
        fs::write(self.own().join(COMPLETE), self.profile.id)?;
        let own = folder_name(self.profile.id);
        for item in fs::read_dir(&self.dir)? {
            let item = item?;
            if item.file_type()?.is_dir() && item.file_name().to_str() != Some(own.as_str()) {
                fs::remove_dir_all(item.path())?;
            }
        }
        Ok(())
    }

    /// Whether every day had its vectors at the last catch-up.
    pub fn complete(&self) -> bool {
        self.own().join(COMPLETE).is_file()
    }

    /// The units most like `query` (a unit vector from this model), at
    /// least as similar as the profile's cutoff, a unit once, by its best
    /// chunk. Ranked by similarity weighted by the day's age relative to
    /// `today`, as word search weighs its matches; only the days of `when`,
    /// if given. Ties go to the later day and place.
    pub fn search(&self, query: &[f32], today: &str, when: Option<&super::When>, limit: usize) -> Result<Vec<MeaningHit>> {
        let today = super::day_number(today)?;
        let cutoff = self.profile.related.unwrap_or(1.0);
        let days = self.days.lock().unwrap();
        let mut best: HashMap<(&str, Kind, u64), (f32, &str)> = HashMap::new();
        for (date, day) in days.iter() {
            if let Some(when) = when {
                let Ok(d) = parse_date(date) else { continue };
                if d < when.from || d > when.to {
                    continue;
                }
            }
            for r in &day.records {
                let score = r.vector.dot(query);
                if score < cutoff {
                    continue;
                }
                let slot = best.entry((date.as_str(), r.kind, r.ordinal)).or_insert((score, &r.label));
                if score > slot.0 {
                    slot.0 = score;
                }
            }
        }
        let mut hits: Vec<(f64, MeaningHit)> = best
            .into_iter()
            .map(|((date, kind, ordinal), (score, label))| {
                let age = super::day_number(date).map_or(0, |d| today - d);
                (score as f64 * super::recency(age), MeaningHit { date: date.to_owned(), kind, label: label.to_owned(), ordinal, score })
            })
            .collect();
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.date.cmp(&a.1.date)).then_with(|| b.1.ordinal.cmp(&a.1.ordinal)));
        hits.truncate(limit);
        Ok(hits.into_iter().map(|(_, hit)| hit).collect())
    }

    /// The notes' sections most like `query`, at least as similar as the
    /// profile's cutoff, a section once, by its best chunk; at most `limit`.
    pub fn search_notes(&self, query: &[f32], limit: usize) -> Vec<NoteHit> {
        let cutoff = self.profile.related.unwrap_or(1.0);
        let notes = self.notes.lock().unwrap();
        let mut best: HashMap<(&str, u64), (f32, &str)> = HashMap::new();
        for (name, note) in notes.iter() {
            for r in &note.records {
                let score = r.vector.dot(query);
                if score < cutoff {
                    continue;
                }
                let slot = best.entry((name.as_str(), r.ordinal)).or_insert((score, &r.label));
                slot.0 = slot.0.max(score);
            }
        }
        let mut hits: Vec<NoteHit> = best.into_iter().map(|((note, line), (score, heading))| NoteHit { note: note.to_owned(), line: line as usize, heading: heading.to_owned(), score }).collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.note.cmp(&b.note)).then(a.line.cmp(&b.line)));
        hits.truncate(limit);
        hits
    }

    /// The days with vectors and their files' tags.
    pub fn tags(&self) -> std::collections::BTreeMap<String, String> {
        self.days.lock().unwrap().iter().map(|(date, day)| (date.clone(), day.tag.clone())).collect()
    }

    /// A day's vectors file, as `put_day` takes it on a device.
    pub fn day_file(&self, date: &str) -> Result<Option<Vec<u8>>> {
        parse_date(date)?;
        match fs::read(self.own().join(format!("{date}.vec"))) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Keeps a day's vectors file from the pod (a device's copy).
    pub fn put_day(&self, date: &str, bytes: &[u8]) -> Result<()> {
        parse_date(date)?;
        let day = decode(bytes, self.profile.dims).ok_or_else(|| Error::new("pod", format!("The pod's vectors for {date} can't be read")))?;
        write_atomic(&self.own().join(format!("{date}.vec")), bytes)?;
        self.days.lock().unwrap().insert(date.to_owned(), Day { tag: tag(bytes), ..day });
        Ok(())
    }

    /// Drops a day's vectors (a device's copy, the day gone from the pod's).
    pub fn remove_day(&self, date: &str) -> Result<()> {
        parse_date(date)?;
        self.days.lock().unwrap().remove(date);
        match fs::remove_file(self.own().join(format!("{date}.vec"))) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// How many days and chunks have vectors.
    pub fn counts(&self) -> (usize, usize) {
        let days = self.days.lock().unwrap();
        (days.len(), days.values().map(|d| d.records.len()).sum())
    }
}

/// A result of search by words and meaning together.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mixed {
    pub date: String,
    pub kind: Kind,
    pub label: String,
    pub ordinal: u64,
    /// Found by its words (then it has words to highlight).
    pub words: bool,
    /// Found by its meaning.
    pub meaning: bool,
    /// Found by words, with only some of them.
    pub partial: bool,
}

/// Reciprocal Rank Fusion's constant: how much the first places weigh
/// over the next.
const RRF_K: f64 = 60.0;

/// The two result lists in one, by Reciprocal Rank Fusion: each result
/// scores 1 / (60 + its place) in each list it is in, words and meaning
/// weighing the same (the epic, Decisions). At most `related` of them are
/// found by meaning alone (the rest are dropped), so a short query can't
/// fill the list with loosely related ones. A word result with only some
/// of the words counts as placed after every result by meaning, so a match
/// on "the" and "of" alone doesn't come first (seen on the phone,
/// 2026-11-07); found by meaning too, it rises. Ties keep word search's order.
pub fn mix(words: &[super::Hit], meaning: &[MeaningHit], limit: usize, related: usize) -> Vec<Mixed> {
    let mut all: Vec<(f64, usize, Mixed)> = Vec::new();
    let mut place: HashMap<(String, Kind, u64), usize> = HashMap::new();
    for (rank, hit) in words.iter().enumerate() {
        let rank = if hit.partial { rank + meaning.len() } else { rank };
        place.insert((hit.date.clone(), hit.kind, hit.ordinal), all.len());
        let m = Mixed { date: hit.date.clone(), kind: hit.kind, label: hit.label.clone(), ordinal: hit.ordinal, words: true, meaning: false, partial: hit.partial };
        all.push((1.0 / (RRF_K + rank as f64 + 1.0), all.len(), m));
    }
    for (rank, hit) in meaning.iter().enumerate() {
        let score = 1.0 / (RRF_K + rank as f64 + 1.0);
        match place.get(&(hit.date.clone(), hit.kind, hit.ordinal)) {
            Some(&i) => {
                all[i].0 += score;
                all[i].2.meaning = true;
            }
            None => {
                let m = Mixed { date: hit.date.clone(), kind: hit.kind, label: hit.label.clone(), ordinal: hit.ordinal, words: false, meaning: true, partial: false };
                all.push((score, all.len(), m));
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut alone = 0;
    all.into_iter()
        .map(|(_, _, m)| m)
        .filter(|m| m.words || {
            alone += 1;
            alone <= related
        })
        .take(limit)
        .collect()
}

/// Brings a device's copy of the pod's vectors up to date, in `dir` (the
/// device's cache folder for the journal at `root`): the days whose tag
/// differs are fetched, those the pod no longer has dropped. `None` if the
/// pod has no model, or one this app doesn't know: then search is by
/// words only. Once the pod's are complete and all fetched, other models'
/// copies are deleted.
pub async fn mirror(client: &crate::sync::client::Client, dir: &Path, root: &Path) -> Result<Option<std::sync::Arc<Vectors>>> {
    let info = client.vectors().await?;
    let Some(model) = info.model else { return Ok(None) };
    let Some(profile) = PROFILES.iter().find(|p| p.id == model && p.related.is_some()) else { return Ok(None) };
    let vectors = std::sync::Arc::new(Vectors::open(dir, root, profile)?);
    let mine = vectors.tags();
    for (date, tag) in &info.days {
        if mine.get(date) != Some(tag) {
            vectors.put_day(date, &client.vectors_day(date).await?)?;
        }
    }
    for date in mine.keys().filter(|d| !info.days.contains_key(*d)) {
        vectors.remove_day(date)?;
    }
    if info.complete {
        vectors.mark_complete()?;
    }
    Ok(Some(vectors))
}

/// The mixed results with snippets, as `show` gives word results; one
/// found by meaning only shows its start, marked `related`, with nothing
/// highlighted: a common word of the query in it ("the") isn't why it was
/// found.
pub fn show_mixed(root: &Path, mixed: &[Mixed], query: &super::Query, today: &str) -> Vec<super::Found> {
    let hits: Vec<super::Hit> = mixed
        .iter()
        .map(|m| super::Hit { date: m.date.clone(), kind: m.kind, label: m.label.clone(), ordinal: m.ordinal, score: 0.0, partial: m.partial })
        .collect();
    let related: std::collections::HashSet<(&str, Kind, u64)> = mixed.iter().filter(|m| !m.words).map(|m| (m.date.as_str(), m.kind, m.ordinal)).collect();
    let mut found = super::show(root, &hits, query, today);
    for f in &mut found {
        f.related = related.contains(&(f.date.as_str(), f.kind, f.ordinal));
        if f.related {
            f.snippet.iter_mut().for_each(|piece| piece.hit = false);
        }
    }
    found
}

/// A file's stamp and bytes; `None` if it isn't there or isn't a file.
fn read_file(path: &Path) -> Result<Option<(Stamp, Vec<u8>)>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => match fs::read(path) {
            Ok(bytes) => Ok(Some((stamp(&meta), bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        },
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn folder_name(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("vec.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn encode(day: &Day) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&day.stamp.0.to_le_bytes());
    out.extend_from_slice(&day.stamp.1.to_le_bytes());
    out.extend_from_slice(&(day.records.len() as u32).to_le_bytes());
    for r in &day.records {
        out.push(r.kind as u8);
        out.extend_from_slice(&(r.ordinal as u32).to_le_bytes());
        out.extend_from_slice(&(r.label.len() as u16).to_le_bytes());
        out.extend_from_slice(r.label.as_bytes());
        out.extend_from_slice(&r.hash);
        out.extend_from_slice(&r.vector.scale.to_le_bytes());
        out.extend(r.vector.values.iter().map(|&v| v as u8));
    }
    out
}

fn decode(bytes: &[u8], dims: usize) -> Option<Day> {
    let mut at = 0;
    let mut take = |n: usize| -> Option<&[u8]> {
        let piece = bytes.get(at..at + n)?;
        at += n;
        Some(piece)
    };
    if take(4)? != MAGIC {
        return None;
    }
    let u64_ = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
    let size = u64_(take(8)?);
    let mtime = u64_(take(8)?);
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let mut records = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let kind = Kind::from_u64(take(1)?[0] as u64);
        let ordinal = u32::from_le_bytes(take(4)?.try_into().ok()?) as u64;
        let len = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
        let label = String::from_utf8(take(len)?.to_vec()).ok()?;
        let hash: Hash = take(16)?.try_into().ok()?;
        let scale = f32::from_le_bytes(take(4)?.try_into().ok()?);
        let values = take(dims)?.iter().map(|&b| b as i8).collect();
        records.push(Record { kind, ordinal, label, hash, vector: Vector { scale, values } });
    }
    (at == bytes.len()).then_some(Day { stamp: (size, mtime), records, tag: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake model: a vector from the text's words, so texts sharing words
    /// are alike, and the same text always gives the same vector.
    pub(crate) fn fake_embed(text: &str, dims: usize) -> Vec<f32> {
        let mut v = vec![0f32; dims];
        for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let h = hash(&word.to_lowercase());
            v[u16::from_le_bytes([h[0], h[1]]) as usize % dims] += 1.0;
        }
        v
    }

    fn embed_all(vectors: &Vectors) -> usize {
        let mut embedded = 0;
        for date in vectors.changed_days().unwrap() {
            let work = vectors.prepare_day(&date).unwrap();
            let texts = work.missing(vectors.profile);
            embedded += texts.len();
            let got = texts.iter().map(|t| fake_embed(t.strip_prefix(vectors.profile.document_prefix).unwrap(), vectors.profile.dims)).collect();
            vectors.finish(work, got).unwrap();
        }
        embedded
    }

    fn gemma() -> &'static Profile {
        profile(DEFAULT_MODEL).unwrap()
    }

    fn query(vectors: &Vectors, text: &str) -> Vec<MeaningHit> {
        let mut q = fake_embed(text, vectors.profile.dims);
        let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        q.iter_mut().for_each(|x| *x /= n);
        vectors.search(&q, "2026-11-06", None, 10).unwrap()
    }

    const DAY: &str = "\
<!-- section plan color=blue -->
## Plan
- walk the dog after dinner
<!-- section calendar plugin=calendar color=green -->
## Calendar
- 09:00 dentist appointment downtown
<!-- entry 08:00 -->
otis stayed at the vet again
<!-- reply 08:01 -->
hope he comes home soon
<!-- reply 08:02 by a1 \"Iris\" -->
I hope Otis feels better, the vet will look after him
<!-- entry 09:00 by a1 \"Iris\" reminder -->
Reminder: dentist appointment
";

    #[test]
    fn only_my_own_writing_is_embedded() {
        let units = units(&DayLog::parse(DAY));
        let texts: Vec<&str> = units.iter().map(|u| u.text.as_str()).collect();
        assert_eq!(texts, ["## Plan\n- walk the dog after dinner", "otis stayed at the vet again\nhope he comes home soon"]);
        assert_eq!((units[1].kind, units[1].ordinal, units[1].label.as_str()), (Kind::Entry, 0, "08:00"));
        assert_eq!(without_images("a ![x](attachments/x.jpg) b"), "a  b");
        assert_eq!(without_images("![broken and ![x](y.png)"), "![broken and ");
    }

    #[test]
    fn long_text_is_cut_into_overlapping_chunks_within_the_limit() {
        let text = "word ".repeat(1000);
        let pieces = chunks(&text, 1500);
        assert!(pieces.len() >= 4, "{}", pieces.len());
        assert!(pieces.iter().all(|c| c.chars().count() <= 1500));
        assert_eq!(chunks(&"한국어".repeat(10), 1500).len(), 1);
        let korean = "가".repeat(4000);
        assert!(chunks(&korean, 1500).iter().all(|c| c.chars().count() <= 1500));
    }

    #[test]
    fn vectors_are_made_once_kept_on_disk_and_found_by_meaning() {
        let journal = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        fs::write(journal.path().join("2026-11-03.md"), DAY).unwrap();
        fs::write(journal.path().join("notes.md"), "not a day").unwrap();
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        assert_eq!(embed_all(&vectors), 2);
        assert_eq!(vectors.counts(), (1, 2));
        let hits = query(&vectors, "otis vet");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].date.as_str(), hits[0].label.as_str()), ("2026-11-03", "08:00"));
        assert!(query(&vectors, "kimchi stew").is_empty(), "nothing alike is below the cutoff");

        // Opened again: nothing to do.
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        assert!(vectors.changed_days().unwrap().is_empty());
        assert_eq!(query(&vectors, "otis vet").len(), 1);

        // A new entry on the same day: only it is embedded.
        let mut more = DAY.to_owned();
        more.push_str("<!-- entry 10:00 -->\ncoffee with jane\n");
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(journal.path().join("2026-11-03.md"), &more).unwrap();
        assert_eq!(embed_all(&vectors), 1);
        assert_eq!(vectors.counts(), (1, 3));

        // A day gone takes its vectors with it.
        fs::remove_file(journal.path().join("2026-11-03.md")).unwrap();
        embed_all(&vectors);
        assert_eq!(vectors.counts(), (0, 0));
        assert!(!cache.path().join("embeddinggemma-300m_1/2026-11-03.vec").exists());
    }

    fn embed_notes(vectors: &Vectors) -> usize {
        let mut embedded = 0;
        for name in vectors.changed_notes().unwrap() {
            let work = vectors.prepare_note(&name).unwrap();
            let texts = work.missing(vectors.profile);
            embedded += texts.len();
            let got = texts.iter().map(|t| fake_embed(t.strip_prefix(vectors.profile.document_prefix).unwrap(), vectors.profile.dims)).collect();
            vectors.finish(work, got).unwrap();
        }
        embedded
    }

    fn query_notes(vectors: &Vectors, text: &str) -> Vec<(String, usize, String)> {
        let mut q = fake_embed(text, vectors.profile.dims);
        let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        q.iter_mut().for_each(|x| *x /= n);
        vectors.search_notes(&q, 10).into_iter().map(|h| (h.note, h.line, h.heading)).collect()
    }

    const KYOTO: &str = "---\ndescription: Our family trip in December\nstatus: active\n---\n\n## New\n\n- [tsukikage river walk](../2026-11-08.md#12:40)\n\n## Where we stay\n\nSakura Inn Kyoto, then the Harbor.\n\n## Ryokans to try\n\n- Tsukikage, on the river\n";

    #[test]
    fn notes_are_embedded_a_section_at_a_time_and_found_by_meaning() {
        let journal = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        fs::create_dir(journal.path().join("notes")).unwrap();
        fs::write(journal.path().join("notes/Kyoto trip.md"), KYOTO).unwrap();
        fs::write(journal.path().join("notes/notes.txt"), "not a note").unwrap();
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        // The name and description, and two sections; not New.
        assert_eq!(embed_notes(&vectors), 3);
        assert_eq!(query_notes(&vectors, "tsukikage river"), [("Kyoto trip".to_owned(), 5, "Ryokans to try".to_owned())]);
        assert_eq!(query_notes(&vectors, "family december")[0].1, 0, "the description");
        assert!(query_notes(&vectors, "kimchi stew").is_empty());
        // Notes don't count as days, nor hold back the days' `complete`.
        assert_eq!(vectors.counts(), (0, 0));

        // Opened again: kept; a changed section alone is embedded again.
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        assert!(vectors.changed_notes().unwrap().is_empty());
        assert_eq!(query_notes(&vectors, "tsukikage river").len(), 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(journal.path().join("notes/Kyoto trip.md"), KYOTO.replace("the Harbor", "the Harbor in Osaka")).unwrap();
        assert_eq!(embed_notes(&vectors), 1);

        // A note gone takes its vectors with it.
        fs::remove_file(journal.path().join("notes/Kyoto trip.md")).unwrap();
        embed_notes(&vectors);
        assert!(query_notes(&vectors, "tsukikage river").is_empty());
        assert!(!cache.path().join("embeddinggemma-300m_1/notes/Kyoto trip.vec").exists());
    }

    #[test]
    fn a_new_model_starts_its_own_vectors_and_the_old_go_once_it_is_complete() {
        static OTHER: Profile = Profile { id: "other@1", query_prefix: "q: ", document_prefix: "d: ", chunk_chars: 1500, dims: 64, related: Some(0.28) };
        let journal = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        fs::write(journal.path().join("2026-11-03.md"), DAY).unwrap();
        let old = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        embed_all(&old);
        old.mark_complete().unwrap();
        let new = Vectors::open(cache.path(), journal.path(), &OTHER).unwrap();
        assert!(!new.complete());
        assert_eq!(new.changed_days().unwrap(), ["2026-11-03"]);
        assert!(cache.path().join("embeddinggemma-300m_1").exists(), "kept until the new one is complete");
        embed_all(&new);
        new.mark_complete().unwrap();
        assert!(new.complete());
        assert!(!cache.path().join("embeddinggemma-300m_1").exists());
        assert_eq!(query(&new, "otis vet").len(), 1);
    }

    #[test]
    fn a_damaged_day_file_is_made_again() {
        let journal = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        fs::write(journal.path().join("2026-11-03.md"), DAY).unwrap();
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        embed_all(&vectors);
        let file = cache.path().join("embeddinggemma-300m_1/2026-11-03.vec");
        let bytes = fs::read(&file).unwrap();
        fs::write(&file, &bytes[..bytes.len() - 3]).unwrap();
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        assert_eq!(vectors.changed_days().unwrap(), ["2026-11-03"]);
        assert!(!file.exists());
    }

    #[test]
    fn quantized_vectors_keep_their_similarity() {
        let a: Vec<f32> = (0..768).map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0).collect();
        let norm = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let unit: Vec<f32> = a.iter().map(|x| x / norm).collect();
        let q = Vector::quantize(&a);
        assert!((q.dot(&unit) - 1.0).abs() < 0.01, "{}", q.dot(&unit));
    }

    #[test]
    fn words_and_meaning_mix_by_rank() {
        let word = |date: &str, ordinal| super::super::Hit { date: date.into(), kind: Kind::Entry, label: format!("0{ordinal}:00"), ordinal, score: 1.0, partial: false };
        let meant = |date: &str, ordinal| MeaningHit { date: date.into(), kind: Kind::Entry, label: format!("0{ordinal}:00"), ordinal, score: 0.4 };
        let words = [word("2026-11-03", 1), word("2026-11-02", 2)];
        let meaning = [meant("2026-11-01", 3), meant("2026-11-02", 2)];
        let mixed = mix(&words, &meaning, 10, 10);
        let got: Vec<(&str, bool, bool)> = mixed.iter().map(|m| (m.date.as_str(), m.words, m.meaning)).collect();
        // Found both ways first; then the first of each list, words first on a tie.
        assert_eq!(got, [("2026-11-02", true, true), ("2026-11-03", true, false), ("2026-11-01", false, true)]);
        assert_eq!(mix(&words, &meaning, 1, 10).len(), 1);
        // At most this many found by meaning alone.
        assert_eq!(mix(&words, &meaning, 10, 0).iter().filter(|m| !m.words).count(), 0);

        // A word result with some of the words only comes after the
        // results by meaning, unless meaning found it too.
        let some = |date: &str, ordinal| super::super::Hit { partial: true, ..word(date, ordinal) };
        let words = [some("2026-11-05", 5), some("2026-11-04", 4)];
        let meaning = [meant("2026-11-01", 1), meant("2026-11-04", 4), meant("2026-10-30", 3)];
        let got: Vec<String> = mix(&words, &meaning, 10, 10).into_iter().map(|m| m.date).collect();
        assert_eq!(got, ["2026-11-04", "2026-11-01", "2026-10-30", "2026-11-05"]);
    }

    #[test]
    fn meaning_keeps_to_the_days_said() {
        let journal = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        fs::write(journal.path().join("2026-11-03.md"), DAY).unwrap();
        let vectors = Vectors::open(cache.path(), journal.path(), gemma()).unwrap();
        embed_all(&vectors);
        let mut q = fake_embed("otis vet", 768);
        let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        q.iter_mut().for_each(|x| *x /= n);
        let day = |d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        let october = super::super::When { phrase: 0..0, from: day("2026-10-01"), to: day("2026-10-31") };
        let november = super::super::When { phrase: 0..0, from: day("2026-11-01"), to: day("2026-11-30") };
        assert!(vectors.search(&q, "2026-11-06", Some(&october), 10).unwrap().is_empty());
        assert_eq!(vectors.search(&q, "2026-11-06", Some(&november), 10).unwrap().len(), 1);
    }

    #[test]
    fn only_checked_models_can_be_used() {
        assert!(profile(DEFAULT_MODEL).is_ok());
        assert!(profile("bge-m3@1").is_err());
        assert!(profile("nope").is_err());
    }
}
