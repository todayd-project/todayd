//! The prompts log: every call to a model as it was sent and answered,
//! kept for a journal that is set to keep it (`keep_prompts` in its
//! `.todayd.json`, off by default; `epics/beta-credits.md`, CRED-8), for
//! looking afterwards at where a prompt's tokens go and what the model did
//! with them (the developer, 2026-11-14: three exports by hand from
//! Google's console showed a note read that was already in the prompt, a
//! whole day read for one thread, and a call made only to say "Planned.";
//! nothing on the pod could show the next one).
//!
//! Today's is written here, in the pod's data, one file per journal
//! (`agent/today/<journal>/prompts.jsonl`); a finished day, and the day so
//! far at a session's end, is cut into a part (`prompts-<day>-<time>.jsonl`
//! beside it), which records.rs puts into the journal as
//! `.todayd/prompts/<day>/<time>.jsonl`, written once: it goes wherever the
//! journal goes, synced to computers only, for 7 days. A call for no
//! journal (a key's check, a replay) isn't kept.
//!
//! A part is lines of JSON, of four kinds:
//!
//! - `{"blob": "<hash>", "value": …}`: a part of a request, written once
//!   a part however often it is sent: the system prompt, a context block,
//!   the tools' definitions, one message, a decision's questions. A run
//!   sends its whole conversation again each round, and every reply the
//!   same character and tools: kept whole, a day would be tens of megabytes.
//! - `{"ask": {…}}`: a call as it was sent. `run` and `round` are those
//!   of its line in the usage; `system`, `tools`, each of `context`
//!   and each of `messages` is a blob's hash.
//! - `{"answer": {…}}`: how the call of that `run` and `round` ended:
//!   the answer's blocks (thinking as summarized, text, tool calls), why
//!   it stopped, its tokens and times; or its `error`; or `stopped`, for
//!   one dropped midway. A tool's result is in the next round's messages.
//! - `{"decide": {…}}`: a decision model's call, whole: its input, its
//!   questions (a blob) and the probability it gave each.
//!
//! Written by a thread of its own: a call hands its parts over and goes
//! on, and the hashing, the JSON and the disk are the thread's.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock, RwLock};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// How many days of prompts a journal keeps, today included, unless
/// `TODAYD_PROMPT_DAYS` says otherwise (0: none are kept). Seven: the
/// developer, 2026-11-27, thirty would take too much disk.
pub const DAYS: u32 = 7;

/// Today's file of a journal, in its folder of `agent/today/`.
pub const TODAY: &str = "prompts.jsonl";
/// The start of a part's name cut from it, waiting to go into the journal.
pub const CUT: &str = "prompts-";

/// A part of a line kept as a blob, the line holding its hash.
pub enum Big {
    One(Value),
    /// Each its own blob, the line holding their hashes in order.
    Each(Vec<Value>),
}

/// One line to keep: the journal it is for (its id), its kind (`ask`,
/// `answer`, `decide`), its fields, and those of its fields that are kept
/// as blobs.
pub struct Line {
    pub journal: String,
    pub kind: &'static str,
    pub fields: Map<String, Value>,
    pub big: Vec<(&'static str, Big)>,
}

impl Line {
    /// A line of `kind` for `journal` with `fields` (a JSON object).
    pub fn new(journal: &str, kind: &'static str, fields: Value) -> Self {
        Self { journal: journal.to_owned(), kind, fields: fields.as_object().cloned().unwrap_or_default(), big: Vec::new() }
    }

    #[must_use]
    pub fn with(mut self, name: &'static str, big: Big) -> Self {
        self.big.push((name, big));
        self
    }
}

enum Sent {
    Line(Box<Line>),
    /// Today's file of the journal cut into a part (a session's end), or
    /// of every journal when `None`; answered once done.
    Cut(Option<String>, mpsc::SyncSender<()>),
    /// The journal's file and parts deleted: it no longer keeps them.
    Drop(String, mpsc::SyncSender<()>),
    /// Answered once everything sent before it is on disk.
    Settled(mpsc::SyncSender<()>),
}

pub struct Prompts {
    /// `agent/today`: a folder per journal.
    dir: PathBuf,
    days: u32,
    /// The journals that keep their prompts, by id (records.rs looks).
    keeping: RwLock<HashSet<String>>,
    /// The way to the writing thread, started with the first line.
    to: OnceLock<Mutex<mpsc::Sender<Sent>>>,
}

impl Prompts {
    /// The log in `dir` (`agent/today`), each journal keeping `days` days.
    pub fn new(dir: PathBuf, days: u32) -> Self {
        Self { dir, days, keeping: RwLock::default(), to: OnceLock::new() }
    }

    /// The days kept, as the pod's environment sets them.
    pub fn days_from_env() -> u32 {
        std::env::var("TODAYD_PROMPT_DAYS").ok().and_then(|d| d.trim().parse().ok()).unwrap_or(DAYS)
    }

    /// How many days a journal keeps.
    pub fn days(&self) -> u32 {
        self.days
    }

    /// Whether anything is kept: a caller builds no line when not.
    pub fn on(&self) -> bool {
        self.days > 0 && !self.keeping.read().unwrap().is_empty()
    }

    /// Whether the journal `journal` keeps its prompts.
    pub fn keeps(&self, journal: &str) -> bool {
        self.days > 0 && self.keeping.read().unwrap().contains(journal)
    }

    /// The journal `journal` keeps its prompts from now on, or not; one
    /// that stops has today's deleted (records.rs deletes its parts).
    pub fn set_keeping(&self, journal: &str, keeps: bool) {
        let changed = if keeps { self.keeping.write().unwrap().insert(journal.to_owned()) } else { self.keeping.write().unwrap().remove(journal) };
        if changed && !keeps {
            self.wait(|done| Sent::Drop(journal.to_owned(), done));
        }
    }

    /// Hands `line` to the writing thread and returns: nothing waits on it.
    /// A line for a journal that doesn't keep them is dropped.
    pub fn keep(&self, line: Line) {
        if self.keeps(&line.journal) {
            self.send(Sent::Line(Box::new(line)));
        }
    }

    /// Cuts today's file of `journal` (of every one, `None`) into a part,
    /// once every line handed over before is in it. Blocks.
    pub fn cut(&self, journal: Option<&str>) {
        self.wait(|done| Sent::Cut(journal.map(str::to_owned), done));
    }

    /// Waits until every line handed over so far is written (tests).
    pub fn settled(&self) {
        self.wait(Sent::Settled);
    }

    fn wait(&self, sent: impl FnOnce(mpsc::SyncSender<()>) -> Sent) {
        if self.days == 0 {
            return;
        }
        let (done, wait) = mpsc::sync_channel(1);
        self.send(sent(done));
        let _ = wait.recv_timeout(std::time::Duration::from_secs(10));
    }

    fn send(&self, sent: Sent) {
        if self.days == 0 {
            return;
        }
        let to = self.to.get_or_init(|| {
            let (to, from) = mpsc::channel();
            let dir = self.dir.clone();
            // Ends when the agent is dropped, and its sender with it.
            let started = std::thread::Builder::new().name("prompts".into()).spawn(move || write(&dir, &from));
            if let Err(e) = started {
                eprintln!("Could not start the prompts log: {e}");
            }
            Mutex::new(to)
        });
        let _ = to.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(sent);
    }
}

/// The first 16 hex digits of a value's SHA-256, as it is written.
fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// A journal's today's file as the writing thread holds it: the day its
/// lines are of, and the blobs it holds.
#[derive(Default)]
struct Open {
    day: String,
    held: HashSet<String>,
}

/// Today's file of `journal` in `dir`, its folder made.
fn today_of(dir: &Path, journal: &str) -> PathBuf {
    dir.join(journal).join(TODAY)
}

/// The day of the first line of the file at `path`, and its time as a
/// part's name has it (`09-30-05`): from its first `ask` or `decide`.
fn first_time(path: &Path) -> Option<(String, String)> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().filter(|l| !l.starts_with("{\"blob\"")).find_map(|l| {
        let line: Value = serde_json::from_str(l).ok()?;
        let time = line.as_object()?.values().next()?.get("time")?.as_str()?.to_owned();
        (time.len() >= 19).then(|| (time[..10].to_owned(), time[11..19].replace(':', "-")))
    })
}

/// Today's file of `journal` cut into a part beside it, if it has lines.
fn cut(dir: &Path, journal: &str, open: &mut HashMap<String, Open>) {
    open.remove(journal);
    let path = today_of(dir, journal);
    let Some((day, time)) = first_time(&path) else {
        let _ = fs::remove_file(&path);
        return;
    };
    let part = (0..).map(|n| if n == 0 { format!("{CUT}{day}-{time}.jsonl") } else { format!("{CUT}{day}-{time}-{n}.jsonl") }).map(|name| dir.join(journal).join(name)).find(|p| !p.exists()).expect("some name is free");
    if let Err(e) = fs::rename(&path, &part) {
        eprintln!("Could not cut the prompts log of {journal}: {e}");
    }
}

/// The journals with a folder in `dir`.
fn journals(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map(|all| all.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// The writing thread: each line into its journal's today's file, its
/// blobs before it if the file doesn't hold them yet; a file of an
/// earlier day cut first.
fn write(dir: &Path, from: &mpsc::Receiver<Sent>) {
    let mut open: HashMap<String, Open> = HashMap::new();
    let mut failed = false;
    for sent in from {
        let line = match sent {
            Sent::Line(line) => *line,
            Sent::Cut(journal, done) => {
                let all = journal.map_or_else(|| journals(dir), |j| vec![j]);
                for journal in all {
                    cut(dir, &journal, &mut open);
                }
                let _ = done.send(());
                continue;
            }
            Sent::Drop(journal, done) => {
                open.remove(&journal);
                let _ = fs::remove_file(today_of(dir, &journal));
                for entry in fs::read_dir(dir.join(&journal)).into_iter().flatten().flatten() {
                    if entry.file_name().to_string_lossy().starts_with(CUT) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
                let _ = done.send(());
                continue;
            }
            Sent::Settled(done) => {
                let _ = done.send(());
                continue;
            }
        };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let path = today_of(dir, &line.journal);
        let file = open.entry(line.journal.clone()).or_default();
        if file.day != today {
            // A new day, or the pod's start: a file of an earlier day is a
            // part now, and what today's already holds isn't written again.
            if first_time(&path).is_some_and(|(day, _)| day != today) {
                cut(dir, &line.journal, &mut open);
            }
            let file = open.entry(line.journal.clone()).or_default();
            file.held = fs::read_to_string(&path).map(|text| text.lines().filter_map(|l| l.strip_prefix("{\"blob\":\"")).filter_map(|l| l.get(..16)).map(str::to_owned).collect()).unwrap_or_default();
            file.day = today;
        }
        let held = &mut open.get_mut(&line.journal).expect("opened above").held;
        let mut out = String::new();
        let mut blob = |value: &Value| {
            let text = value.to_string();
            let id = hash(&text);
            if held.insert(id.clone()) {
                out.push_str(&format!("{{\"blob\":\"{id}\",\"value\":{text}}}\n"));
            }
            Value::String(id)
        };
        let mut fields = line.fields;
        for (name, big) in &line.big {
            let kept = match big {
                Big::One(value) => blob(value),
                Big::Each(values) => Value::Array(values.iter().map(&mut blob).collect()),
            };
            fields.insert((*name).to_owned(), kept);
        }
        out.push_str(&json!({ line.kind: fields }).to_string());
        out.push('\n');
        let wrote = fs::create_dir_all(path.parent().expect("in its journal's folder")).and_then(|()| fs::OpenOptions::new().create(true).append(true).open(&path)).and_then(|mut file| file.write_all(out.as_bytes()));
        match wrote {
            Ok(()) => failed = false,
            // Said once, not for every call of a full disk.
            Err(e) if !failed => {
                eprintln!("Could not keep a prompt: {e}");
                failed = true;
            }
            Err(_) => {}
        }
    }
}

/// The parts of `journal` cut and waiting to go into it, oldest first:
/// each its day, its time (its name in the journal) and its path here.
pub fn cut_parts(dir: &Path, journal: &str) -> Vec<(String, String, PathBuf)> {
    let mut parts: Vec<(String, String, PathBuf)> = fs::read_dir(dir.join(journal))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(CUT)?.strip_suffix(".jsonl")?;
            (rest.len() >= 19).then(|| (rest[..10].to_owned(), rest[11..].to_owned(), e.path()))
        })
        .collect();
    parts.sort();
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(path: &Path) -> Vec<Value> {
        fs::read_to_string(path).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn ask(journal: &str, round: u64, messages: Vec<Value>) -> Line {
        let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        Line::new(journal, "ask", json!({ "time": time, "run": "r", "round": round })).with("system", Big::One(json!("You are…"))).with("messages", Big::Each(messages))
    }

    #[test]
    fn a_part_sent_twice_is_written_once_and_a_cut_starts_a_part_of_its_own() {
        let data = tempfile::TempDir::new().unwrap();
        let dir = data.path().join("today");
        let prompts = Prompts::new(dir.clone(), 2);
        prompts.set_keeping("j1", true);
        prompts.keep(ask("j1", 1, vec![json!({ "role": "user", "content": "안녕" })]));
        prompts.keep(ask("j1", 2, vec![json!({ "role": "user", "content": "안녕" }), json!({ "role": "assistant", "content": "Hi" })]));
        // Another journal's, which doesn't keep them: dropped.
        prompts.keep(ask("j2", 1, vec![json!("other")]));
        prompts.settled();
        let kept = lines(&dir.join("j1").join(TODAY));
        // The system prompt and the first message once, the second message, two asks.
        assert_eq!(kept.iter().filter(|l| l.get("blob").is_some()).count(), 3, "{kept:?}");
        let asks: Vec<&Value> = kept.iter().filter_map(|l| l.get("ask")).collect();
        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0]["system"], asks[1]["system"]);
        let found = |id: &Value| kept.iter().find(|l| l.get("blob") == Some(id)).map(|l| l["value"].clone()).unwrap();
        assert_eq!(found(&asks[1]["messages"][1]), json!({ "role": "assistant", "content": "Hi" }));
        assert!(!dir.join("j2").exists());

        // A session's end cuts it: the next line starts a part holding its own blobs.
        prompts.cut(None);
        let parts = cut_parts(&dir, "j1");
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0, chrono::Local::now().format("%Y-%m-%d").to_string());
        prompts.keep(ask("j1", 3, vec![json!({ "role": "user", "content": "안녕" })]));
        prompts.settled();
        assert_eq!(lines(&dir.join("j1").join(TODAY)).iter().filter(|l| l.get("blob").is_some()).count(), 2);

        // After a restart, what today's file holds is not written again.
        let again = Prompts::new(dir.clone(), 2);
        again.set_keeping("j1", true);
        again.keep(ask("j1", 4, vec![json!({ "role": "user", "content": "안녕" })]));
        again.settled();
        assert_eq!(lines(&dir.join("j1").join(TODAY)).iter().filter(|l| l.get("blob").is_some()).count(), 2);

        // Set to keep none: today's and the parts waiting go.
        again.set_keeping("j1", false);
        assert!(!dir.join("j1").join(TODAY).exists() && cut_parts(&dir, "j1").is_empty());
    }

    #[test]
    fn a_file_of_an_earlier_day_is_cut_at_the_first_line_of_the_next() {
        let data = tempfile::TempDir::new().unwrap();
        let dir = data.path().join("today");
        fs::create_dir_all(dir.join("j1")).unwrap();
        fs::write(dir.join("j1").join(TODAY), "{\"ask\":{\"time\":\"2026-11-20 23:59:01\",\"run\":\"r\"}}\n").unwrap();
        let prompts = Prompts::new(dir.clone(), 7);
        prompts.set_keeping("j1", true);
        prompts.keep(ask("j1", 1, vec![json!("hi")]));
        prompts.settled();
        let parts = cut_parts(&dir, "j1");
        assert_eq!(parts.iter().map(|p| (p.0.as_str(), p.1.as_str())).collect::<Vec<_>>(), [("2026-11-20", "23-59-01")]);
        assert_eq!(lines(&dir.join("j1").join(TODAY)).iter().filter(|l| l.get("ask").is_some()).count(), 1);
    }

    #[test]
    fn nothing_is_kept_at_zero_days() {
        let data = tempfile::TempDir::new().unwrap();
        let prompts = Prompts::new(data.path().join("today"), 0);
        prompts.set_keeping("j1", true);
        prompts.keep(ask("j1", 1, vec![]));
        prompts.settled();
        assert!(!data.path().join("today").exists());
    }
}
