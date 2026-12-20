//! What changed a note's document, and from where (docs/epics/note-threads.md,
//! NT-4 and NT-5): a thread under the note, a thread on a day, or a merge of
//! logs. Kept by the pod, a note's last `MOST` in its folder of the pod's
//! data (`changes.json`), because the file's versions can't say: a change the
//! agent drafts is approved on a device, so the version that holds it is
//! written by me, not by the agent.
//!
//! A drafted change waits here with the document as it was; once none of
//! the agent's suggestions on the note is left (`settle`), a document that
//! differs landed, and is kept with the version before it and the version
//! it made; one rejected whole is dropped. A merge lands as written, and is
//! kept at once. A change from a thread under the note is said in that
//! thread, with the way to the note as it was.

use std::io;

use serde::{Deserialize, Serialize};
use todayd_core::sync::api::{NoteChange, NoteFrom};
use todayd_core::{daylinks, daylog, requests, notes};

use crate::server::PodJournal;
use crate::store::{Expect, Put};

/// The most changes kept for a note: the newest.
const MOST: usize = 60;

/// Where a change was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A thread under the note itself.
    Thread,
    /// A thread on a day.
    Day,
    /// A merge of logs from its New.
    Merge,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Thread => "thread",
            Kind::Day => "day",
            Kind::Merge => "merge",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Change {
    kind: Kind,
    /// The file of the thread asked in (a day's date, or the note's threads
    /// key) and its entry's creation time; a merge's first log's.
    key: String,
    entry: String,
    /// The thread's first words, or what a merge took in.
    label: String,
    /// The note's file's rev when the change was drafted: History's version
    /// from before it is the newest up to this.
    before: u64,
    /// The rev that holds the change, and when it landed (Unix seconds);
    /// 0 while it waits for my approval.
    #[serde(default)]
    after: u64,
    #[serde(default)]
    at: u64,
    /// While it waits: the document as it was, to tell an approval from a
    /// rejection. Gone once settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    was: Option<String>,
}

fn file(journal: &PodJournal, name: &str) -> std::path::PathBuf {
    journal.data_dir().join("notes").join(name).join("changes.json")
}

fn read(journal: &PodJournal, name: &str) -> Vec<Change> {
    std::fs::read(file(journal, name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(journal: &PodJournal, name: &str, mut changes: Vec<Change>) -> io::Result<()> {
    let path = file(journal, name);
    if changes.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if changes.len() > MOST {
        changes.drain(..changes.len() - MOST);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    todayd_core::journal::atomic_write(&path, &serde_json::to_vec(&changes).map_err(io::Error::other)?)
}

/// The note's file's rev now; 0 without one.
fn rev(journal: &PodJournal, name: &str) -> io::Result<u64> {
    Ok(journal.store.read(&notes::path(name))?.map_or(0, |(_, rev)| rev))
}

/// A change drafted to note `name` from the thread of `key` at `entry`
/// (`label`: its first words), waiting as suggestions; `was` is the
/// document before it and `before` the file's rev then. A draft from the
/// same thread still waiting is replaced: it is one change to approve.
pub fn drafted(journal: &PodJournal, name: &str, key: &str, entry: &str, label: &str, before: u64, was: &str) -> io::Result<()> {
    let kind = if notes::threads_of(key).is_some() { Kind::Thread } else { Kind::Day };
    let mut changes = read(journal, name);
    changes.retain(|c| !(c.was.is_some() && c.key == key && c.entry == entry));
    changes.push(Change { kind, key: key.to_owned(), entry: entry.to_owned(), label: label.to_owned(), before, after: 0, at: 0, was: Some(was.to_owned()) });
    write(journal, name, changes)
}

/// A change that landed at once, with nothing to approve: a merge of the
/// logs `logs` (`2026-11-08.md#12:40`, with their words), or an edit written
/// into an empty document, or a note made with its text, from the thread of
/// `asked` (its key, entry and first words).
pub fn landed(journal: &PodJournal, name: &str, before: u64, logs: &[(String, String)], asked: Option<(&str, &str, &str)>) -> io::Result<()> {
    let change = match (asked, logs.first()) {
        (Some((key, entry, label)), _) => Change { kind: if notes::threads_of(key).is_some() { Kind::Thread } else { Kind::Day }, key: key.to_owned(), entry: entry.to_owned(), label: label.to_owned(), before, after: 0, at: 0, was: None },
        (None, Some((target, label))) => {
            let Some(link) = daylinks::parse(target) else { return Ok(()) };
            let more = if logs.len() > 1 { format!(" and {} more", logs.len() - 1) } else { String::new() };
            Change { kind: Kind::Merge, key: link.date, entry: link.anchor.unwrap_or_default().replace('T', " "), label: format!("{label}{more}"), before, after: 0, at: 0, was: None }
        }
        (None, None) => return Ok(()),
    };
    let mut changes = read(journal, name);
    changes.push(Change { after: rev(journal, name)?, at: journal.store.clock(), ..change });
    write(journal, name, changes)
}

/// Settles the drafted changes none of whose suggestions wait any more, in
/// every note: one that changed the document is kept with the rev it made,
/// and said in its thread when that is the note's own; one rejected whole
/// is dropped. `id` and `agent_name`: who says so.
pub fn settle(journal: &PodJournal, id: &str, agent_name: &str) -> io::Result<()> {
    let dir = journal.data_dir().join("notes");
    let Ok(items) = std::fs::read_dir(&dir) else { return Ok(()) };
    for item in items.flatten() {
        let Ok(name) = item.file_name().into_string() else { continue };
        let changes = read(journal, &name);
        if !changes.iter().any(|c| c.was.is_some()) {
            continue;
        }
        let path = notes::path(&name);
        if todayd_core::merge::pending(journal.journal.root(), &path)?.iter().any(|(_, c)| c.by.is_some()) {
            continue;
        }
        let now = journal.store.read(&path)?;
        let (document, after) = now.map(|(bytes, rev)| (notes::content_of(&String::from_utf8_lossy(&bytes)), rev)).unwrap_or_default();
        let at = journal.store.clock();
        let mut kept = Vec::new();
        for change in changes {
            match &change.was {
                None => kept.push(change),
                Some(was) if was.trim() == document.trim() => {}
                Some(_) => {
                    if change.kind == Kind::Thread
                        && let Err(e) = say(journal, &name, &change, id, agent_name)
                    {
                        eprintln!("todayd: could not say in {name}'s thread that the note changed: {e}");
                    }
                    kept.push(Change { after, at, was: None, ..change });
                }
            }
        }
        write(journal, &name, kept)?;
    }
    Ok(())
}

/// The link the app opens as the note's History at the version from before
/// rev `before` (`src/memory.ts`).
pub fn history_link(name: &str, before: u64) -> String {
    format!("todayd:history/{}/{before}", name.replace(' ', "%20"))
}

/// Says in the note's own thread that its change is in the document now,
/// with the way to the note as it was: a reply of the agent's at the
/// thread's end. Nothing if the thread is gone.
fn say(journal: &PodJournal, name: &str, change: &Change, id: &str, agent_name: &str) -> io::Result<()> {
    let path = notes::threads_path(name);
    let said = format!("Changed the note. [The note before]({})", history_link(name, change.before));
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(()) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some(i) = daylog::DayLog::parse(&text).entries.iter().rposition(|e| e.created == change.entry) else { return Ok(()) };
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        // Not `new`: I approved it a moment ago, so there is nothing unseen in it.
        let Some(after) = daylog::append_reply_to(&text, i, &now, &requests::by(id, agent_name), &said) else { return Ok(()) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, agent_name)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// Where a change was asked, as a link the app opens: a day's thread
/// (`2026-11-30.md#12:31`), or the note's own (`notes/<name>/threads.md#…`).
fn target(name: &str, change: &Change) -> String {
    match change.kind {
        Kind::Thread => format!("notes/{}/threads.md#{}", name.replace(' ', "%20"), change.entry.replace(' ', "T")),
        Kind::Day | Kind::Merge => daylinks::entry_target(&change.key, &change.entry),
    }
}

/// The day threads note `name`'s document was changed from, as targets
/// (`2026-12-05.md#09:03`): a change that landed, and one drafted that
/// still waits for me. What the night's matching passes: the thread went
/// into the note already, by the agent's edit, which leaves no link to it in
/// the document (the developer, 2026-12-06: a job's thread whose "update the
/// note" was approved came back the next morning as a log proposed to that
/// note). And the thread a note was made in with its text (`create_note`).
/// Not one I rejected whole, which `settle` drops.
pub fn day_threads(journal: &PodJournal, name: &str) -> Vec<String> {
    read(journal, name).iter().filter(|c| c.kind == Kind::Day).map(|c| target(name, c)).collect()
}

/// The changes that landed in note `name`'s document, the newest first.
pub fn list(journal: &PodJournal, name: &str) -> Vec<NoteChange> {
    let mut landed: Vec<NoteChange> = read(journal, name)
        .iter()
        .filter(|c| c.was.is_none() && c.at > 0)
        .map(|c| NoteChange { at: c.at, kind: c.kind.word().to_owned(), label: c.label.clone(), target: target(name, c), entry: c.entry.clone(), before: c.before })
        .collect();
    landed.reverse();
    landed
}

/// Where the version of note `name` written at rev `rev` came from, if a
/// change that landed made it: History names it.
pub fn from(journal: &PodJournal, name: &str) -> impl Fn(u64) -> Option<NoteFrom> {
    let changes = read(journal, name);
    let name = name.to_owned();
    move |rev| {
        changes.iter().rev().find(|c| c.was.is_none() && c.before < rev && rev <= c.after).map(|c| NoteFrom {
            kind: c.kind.word().to_owned(),
            label: c.label.clone(),
            target: target(&name, c),
        })
    }
}
