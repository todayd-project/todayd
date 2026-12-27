//! What puts back a tool's change (the tool contract, epics/done/agent-workflows.md,
//! WF-2). A write tool builds its undo from what it read before writing, and
//! a workflow keeps it with the step (`workflows/<id>.json`), so Cancel can
//! put the step back, last first.
//!
//! An undo holds only its own part of the item: a note's old title,
//! a log it put in New. What changed in the item since (a log routed in, a
//! paragraph I typed) stays. A change to a document is undone as
//! suggestions of the reverse change, which I approve as I approved the
//! change; one waiting still is withdrawn.

use todayd_core::notes;
pub use todayd_core::workflows::undo::{Effect, Undo, made_by, words};

use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes an undo: the agent, as it wrote the change.
const WRITER: &str = "agent";

/// Note `name`'s title now, as I know it: what Cancel's words name (the
/// developer's second pass, 2026-11-09: "on Balcony garden", its file, for
/// Balcony garden 2026).
fn title_now(journal: &PodJournal, name: &str) -> String {
    let text = journal.store.read(&notes::path(name)).ok().flatten().map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    notes::title_of(name, &notes::meta(&text)).to_owned()
}

/// Puts back what `undo` holds, in `journal`; `who` is the agent (its id
/// and name), for suggestions. What was put back, or why it couldn't be:
/// an item that changed in a way the undo can't hold is left as it is.
pub fn apply(journal: &PodJournal, undo: &Undo, who: (&str, &str)) -> Result<String, String> {
    match undo {
        Undo::Fields { note, was } => {
            change(journal, note, |text| {
                let mut text = text.to_owned();
                for (key, value) in was {
                    text = match value {
                        Some(value) => notes::with_field(&text, key, value),
                        None => notes::without_field(&text, key),
                    };
                }
                Some(text)
            })?;
            let note = title_now(journal, note);
            Ok(format!("{note}'s fields put back"))
        }
        Undo::OutOfNew { note, log } => {
            let named = title_now(journal, note);
            change(journal, note, |text| notes::without_new(text, log))?;
            Ok(format!("took {log} out of {named}'s New again"))
        }
        Undo::IntoNew { note, label, log } => {
            let named = title_now(journal, note);
            change(journal, note, |text| notes::with_new(text, label, log))?;
            Ok(format!("put {log} back in {named}'s New"))
        }
        Undo::Made { note, text } => {
            let path = notes::path(note);
            let named = title_now(journal, note);
            let Some((bytes, rev)) = journal.store.read(&path).map_err(|e| e.to_string())? else { return Ok(format!("{named} is gone already")) };
            // An index emptied again of the rows a plan gave it differs by a
            // blank line at its end at most.
            if String::from_utf8_lossy(&bytes).trim_end() != text.trim_end() {
                return Err(format!("{named} changed since it was made, so it stays"));
            }
            match journal.store.delete(&path, rev, WRITER).map_err(|e| e.to_string())? {
                Put::Stored(_) | Put::Merged(_) => Ok(format!("deleted {named}, which the workflow made")),
                Put::Moved(_) | Put::BaseMissing(_) => Err(format!("{named} changed meanwhile, so it stays")),
            }
        }
        Undo::File { note, before, after } => {
            let path = notes::path(note);
            let named = title_now(journal, note);
            let (bytes, rev) = journal.store.read(&path).map_err(|e| e.to_string())?.ok_or_else(|| format!("{named} is gone"))?;
            if String::from_utf8_lossy(&bytes) != *after {
                return Err(format!("{named} changed since, so it stays as it is"));
            }
            match journal.store.put(&path, before.as_bytes(), Expect::Rev(rev), None, WRITER).map_err(|e| e.to_string())? {
                Put::Stored(_) | Put::Merged(_) => Ok(format!("{named} put back as it was")),
                Put::Moved(_) | Put::BaseMissing(_) => Err(format!("{named} changed meanwhile, so it stays")),
            }
        }
        Undo::Merge { note } => {
            let named = title_now(journal, note);
            crate::agent::notes::undo(journal, note, false).map(|()| format!("undid the change to {named}'s document"))
        }
        Undo::Draft { note, before } => {
            let named = title_now(journal, note);
            let withdrawn = withdraw(journal, note)?;
            let now = journal.store.read(&notes::path(note)).map_err(|e| e.to_string())?.map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let doc = notes::content_of(&now);
            let back = if doc.trim() == before.trim() { 0 } else { crate::agent::notes::suggest(journal, note, who.0, who.1, &doc, before)? };
            Ok(match (withdrawn, back) {
                (0, 0) => format!("{named}'s document is as it was"),
                (w, 0) => format!("withdrew {w} waiting {} on {named}", if w == 1 { "suggestion" } else { "suggestions" }),
                (_, b) => format!("offered {b} {} on {named} to put its document back", if b == 1 { "change" } else { "changes" }),
            })
        }
        Undo::Reminder { list, line } => {
            let path = todayd_core::reminders::path(list);
            for _ in 0..5 {
                let Some((bytes, rev)) = journal.store.read(&path).map_err(|e| e.to_string())? else { return Ok(format!("{list} is gone")) };
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let Some(n) = text.lines().position(|l| l.trim_end() == line) else { return Err(format!("the reminder in {list} changed since (ticked or moved), so it stays")) };
                let Some(after) = todayd_core::reminders::remove(&text, n + 1) else { return Ok(format!("{list} is as it was")) };
                match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER).map_err(|e| e.to_string())? {
                    Put::Stored(_) | Put::Merged(_) => return Ok(format!("took the reminder out of {list}")),
                    Put::Moved(_) | Put::BaseMissing(_) => continue,
                }
            }
            Err(format!("{path} kept changing"))
        }
        Undo::OutOfIndex { index, name } => {
            let changed = change(journal, index, |text| todayd_core::indexes::without_row(text, name)).unwrap_or(false);
            Ok(if changed { format!("took {name} out of the index {index}") } else { format!("{name} isn't in the index {index}") })
        }
        Undo::Many { all } => {
            let mut said = Vec::new();
            for undo in all.iter().rev() {
                said.push(apply(journal, undo, who).unwrap_or_else(|why| why));
            }
            Ok(said.join("; "))
        }
    }
}

/// What `apply` would do with `undo`, last first as it runs; `title` names a
/// note by its file's name.
pub fn preview(journal: &PodJournal, undo: &Undo, title: &dyn Fn(&str) -> String) -> Vec<Effect> {
    let read = |path: &str| journal.store.read(path).ok().flatten().map(|(b, _)| String::from_utf8_lossy(&b).into_owned());
    match undo {
        Undo::Fields { note, was } => vec![Effect::Fields { note: title(note), fields: was.iter().map(|(k, _)| k.clone()).collect() }],
        Undo::OutOfNew { note, .. } => vec![Effect::OutOfNew { note: title(note) }],
        Undo::IntoNew { note, .. } => vec![Effect::IntoNew { note: title(note) }],
        Undo::Made { note, text } => match read(&notes::path(note)) {
            None => Vec::new(),
            Some(now) if now.trim_end() == text.trim_end() => vec![Effect::Deletes { note: title(note) }],
            Some(_) => vec![Effect::Stays { what: format!("the note {}", title(note)), why: "changed since it was made".into() }],
        },
        Undo::File { note, after, .. } => match read(&notes::path(note)) {
            Some(now) if now == *after => vec![Effect::FileBack { note: title(note) }],
            _ => vec![Effect::Stays { what: title(note), why: "changed since".into() }],
        },
        Undo::Merge { note } => vec![Effect::MergeBack { note: title(note) }],
        Undo::Draft { note, before } => {
            let waiting: usize = todayd_core::merge::pending(journal.journal.root(), &notes::path(note)).map(|p| p.iter().filter(|(_, c)| c.by.is_some()).map(|(_, c)| c.conflicts.len()).sum()).unwrap_or(0);
            let doc = notes::content_of(&read(&notes::path(note)).unwrap_or_default());
            let back = if doc.trim() == before.trim() { 0 } else { crate::agent::notes::changes_between(&doc, before) };
            let mut out = Vec::new();
            if waiting > 0 {
                out.push(Effect::Withdraws { note: title(note), n: waiting });
            }
            if back > 0 {
                out.push(Effect::OffersBack { note: title(note), n: back });
            }
            out
        }
        Undo::Reminder { list, line } => match read(&todayd_core::reminders::path(list)) {
            Some(text) if text.lines().any(|l| l.trim_end() == line) => vec![Effect::RemovesReminder { list: list.clone() }],
            Some(_) => vec![Effect::Stays { what: format!("a reminder in {list}"), why: "ticked or changed since".into() }],
            None => Vec::new(),
        },
        Undo::OutOfIndex { index, name } => match read(&notes::path(index)) {
            Some(text) if todayd_core::indexes::rows(&text).contains(name) => vec![Effect::Unfiles { index: title(index) }],
            _ => Vec::new(),
        },
        Undo::Many { all } => all.iter().rev().flat_map(|u| preview(journal, u, title)).collect(),
    }
}

/// Changes note `name`'s file through the store, retried when it moved;
/// `change` answers `None` for nothing to do.
pub(crate) fn change(journal: &PodJournal, name: &str, change: impl FnMut(&str) -> Option<String>) -> Result<bool, String> {
    changed(journal, name, change).map(|c| c.is_some())
}

/// As `change`, saying what the note was and what it is now, when it changed.
pub(crate) fn changed(journal: &PodJournal, name: &str, mut change: impl FnMut(&str) -> Option<String>) -> Result<Option<(String, String)>, String> {
    let path = notes::path(name);
    for _ in 0..5 {
        let (bytes, rev) = journal.store.read(&path).map_err(|e| e.to_string())?.ok_or_else(|| format!("There is no note called {name}"))?;
        let before = String::from_utf8_lossy(&bytes).into_owned();
        let Some(after) = change(&before) else { return Ok(None) };
        let after = crate::agent::notes::stamped(&before, after);
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER).map_err(|e| e.to_string())? {
            Put::Stored(_) | Put::Merged(_) => return Ok(Some((before, after))),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(format!("{path} kept changing"))
}

/// Withdraws the agent's suggestions still waiting on note `name`: how many.
pub(crate) fn withdraw(journal: &PodJournal, name: &str) -> Result<usize, String> {
    let mut n = 0;
    for (path, conflicts) in todayd_core::merge::pending(journal.journal.root(), &notes::path(name)).map_err(|e| e.to_string())? {
        if conflicts.by.is_none() {
            continue;
        }
        if let Some((_, rev)) = journal.store.read(&path).map_err(|e| e.to_string())?
            && let Put::Stored(_) | Put::Merged(_) = journal.store.delete(&path, rev, WRITER).map_err(|e| e.to_string())?
        {
            n += conflicts.conflicts.len();
        }
    }
    Ok(n)
}

