//! The agent's memory on the pod (docs/epics/done/memories.md): the memory
//! files of a journal (core memory.rs) as every answer's prompt gives
//! them (MEM-2), and the routine's record (`Record`): the days already
//! learned from, and what was forgotten (MEM-1, MEM-4), so neither way in
//! brings it back. The record is a file of the journal, so it goes where
//! the journal goes.
//!
//! The memory guide on (its tool `remember`), the files go into the
//! system prompt of the agent's answers and sections, each cut at its
//! limit; off, the agent has no memory: nothing read, nothing written.
//! Facts (`memory::FACTS`) is given whole while it is small (`FACTS_GIVEN`),
//! so a lookup is answered with no search; grown past that it is not
//! given: the prompt says it is there, and the agent's search finds its
//! lines (tools/search.rs).

use std::{collections::BTreeSet, fs, io};

use serde::Deserialize;
use todayd_core::memory::{self, File};
// The files' texts as a prompt gives them, and the record's shape, are the
// core's: a local journal's agent is given the same memory and keeps the
// same record (`todayd-mcp`'s `remember`).
pub use todayd_core::memory::{FACTS_GIVEN, Forgotten, RECORD, Record, link};

use super::Ready;
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

const WRITER: &str = "agent";
/// The pod's files of before, read once when a journal has no record yet
/// and then done with (`converted`). Delete once every pod has run it.
const OLD_STATE: &str = "memory-state.json";
const FORGOTTEN: &str = "memory-forgotten.json";

impl Ready {
    /// Whether the memory guide is on: the agent remembers.
    pub fn remembers(&self) -> bool {
        self.skills.iter().any(|s| s.tools.iter().any(|t| t == "remember"))
    }
}

/// The text and rev of the memory file `file`; `None` if it has none.
pub fn read(journal: &PodJournal, file: &File) -> io::Result<Option<(String, u64)>> {
    Ok(journal.store.read(&memory::path(file))?.map(|(bytes, rev)| (String::from_utf8_lossy(&bytes).into_owned(), rev)))
}

/// How the pod's agent is told to change a memory: by its memory skill.
const HOW: &str = "use your skill for it";

/// What the agent remembers, as a block of its own after its system
/// prompt (`Ask::context`: a memory written leaves the prompt before it
/// cached): the files, and how to use them. Empty when the memory guide
/// is off.
pub fn recalled(journal: &PodJournal, ready: &Ready) -> io::Result<String> {
    if !ready.remembers() {
        return Ok(String::new());
    }
    // Read first, so a store that can't be read fails the call and isn't taken for an empty memory.
    let mut texts = Vec::new();
    for file in memory::all() {
        texts.push((file.name, read(journal, file)?.map(|(t, _)| t).unwrap_or_default()));
    }
    Ok(memory::recalled(|file| texts.iter().find(|(name, _)| *name == file.name).map(|(_, text)| text.clone()).unwrap_or_default(), HOW))
}

/// About me alone, cut at its limit, for a call that needs only how I
/// want to be treated (a link's summary: which languages I use); empty
/// when the memory guide is off or the file is empty.
pub fn about_me(journal: &PodJournal, ready: &Ready) -> io::Result<String> {
    if !ready.remembers() {
        return Ok(String::new());
    }
    let text = read(journal, memory::ABOUT_ME)?.map(|(t, _)| t).unwrap_or_default();
    Ok(memory::cut(text.trim(), memory::ABOUT_ME.limit))
}

/// The journal's record and the rev it was read at; a journal with none
/// yet takes what this pod kept for it before (`converted`).
fn read_record(journal: &PodJournal) -> io::Result<(Record, Option<u64>)> {
    match journal.store.read(RECORD)? {
        Some((bytes, rev)) => Ok((serde_json::from_slice(&bytes).unwrap_or_default(), Some(rev))),
        None => Ok((converted(journal)?, None)),
    }
}

/// What the pod's files of before say, as a record: the days of
/// `memory-state.json` and the list of `memory-forgotten.json`. Empty for
/// a journal new to memory.
fn converted(journal: &PodJournal) -> io::Result<Record> {
    let old = |name: &str| match fs::read(journal.data_dir().join(name)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    #[derive(Default, Deserialize)]
    struct OldState {
        #[serde(default)]
        reflected: BTreeSet<String>,
    }
    let learned = old(OLD_STATE)?.map(|bytes| serde_json::from_slice::<OldState>(&bytes).unwrap_or_default().reflected).unwrap_or_default();
    let forgotten = old(FORGOTTEN)?.map(|bytes| serde_json::from_slice(&bytes).unwrap_or_default()).unwrap_or_default();
    Ok(Record { learned, forgotten, ..Record::default() })
}

/// The journal's record.
pub fn record(journal: &PodJournal) -> io::Result<Record> {
    Ok(read_record(journal)?.0)
}

/// Changes the journal's record: read, changed by `change`, and written at
/// the rev it was read at, again if another write came between. Nothing is
/// written when `change` leaves it as it was (and a record of before is
/// then not yet the journal's: the next change writes it).
pub fn change_record(journal: &PodJournal, change: impl Fn(&mut Record)) -> io::Result<()> {
    for _ in 0..4 {
        let (before, rev) = read_record(journal)?;
        let mut after = before.clone();
        change(&mut after);
        let over = after.forgotten.len().saturating_sub(memory::MAX_FORGOTTEN);
        after.forgotten.drain(..over);
        if after == before && rev.is_some() {
            return Ok(());
        }
        if after == Record::default() && rev.is_none() {
            return Ok(());
        }
        let mut json = serde_json::to_vec_pretty(&after).map_err(io::Error::other)?;
        json.push(b'\n');
        match journal.store.put(RECORD, &json, rev.map_or(Expect::New, Expect::Rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => {
                // The record is the journal's now: the list of before is done with.
                let _ = fs::remove_file(journal.data_dir().join(FORGOTTEN));
                return Ok(());
            }
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other("The memory record kept changing under the write"))
}

/// The forgotten memories on record.
pub fn forgotten(journal: &PodJournal) -> io::Result<Vec<Forgotten>> {
    Ok(record(journal)?.forgotten)
}

/// Records `gone` as forgotten, once each.
pub fn forget(journal: &PodJournal, gone: &[Forgotten]) -> io::Result<()> {
    if gone.is_empty() {
        return Ok(());
    }
    change_record(journal, |record| {
        for f in gone {
            if !record.forgotten.contains(f) {
                record.forgotten.push(f.clone());
            }
        }
    })
}
