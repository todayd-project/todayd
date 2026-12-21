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

use serde::{Deserialize, Serialize};
use todayd_core::notes;

use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes an undo: the agent, as it wrote the change.
const WRITER: &str = "agent";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Undo {
    /// Note `note`'s front matter fields as they were: `None` for a field
    /// it didn't have.
    Fields { note: String, was: Vec<(String, Option<String>)> },
    /// A log the step put in New: taken out again, not dismissed.
    OutOfNew { note: String, log: String },
    /// A log the step took out of New: put back.
    IntoNew { note: String, label: String, log: String },
    /// A note the step made: deleted while it is as the step wrote it
    /// (`text`), its versions kept in the pod's history.
    Made { note: String, text: String },
    /// A note's whole file as it was (`before`), put back while it is as the
    /// step left it (`after`): for a topic made a plain note and back, while there were two kinds.
    File { note: String, before: String, after: String },
    /// A merge or take-out: the merge's Undo (`agent::notes::undo`).
    Merge { note: String },
    /// A change to a note's document drafted for me (suggestions):
    /// those still waiting are withdrawn, and what I approved is offered back
    /// as suggestions of the reverse change, from the document as it was.
    Draft { note: String, before: String },
    /// A reminder the step added (WF-6): taken out of its list while it is
    /// there as added, word for word.
    Reminder { list: String, line: String },
    /// A row the step put in an index (`create_note`): taken out again,
    /// whatever else the index holds by then.
    OutOfIndex { index: String, name: String },
    /// Several, undone last first.
    Many { all: Vec<Undo> },
}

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
            crate::agent::notes::undo(journal, note).map(|()| format!("undid the change to {named}'s document"))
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

/// The files `undo` deletes when applied: what the step made, by name.
pub fn made_by(undo: &Undo) -> Vec<String> {
    match undo {
        Undo::Made { note, .. } => vec![note.clone()],
        Undo::Many { all } => all.iter().flat_map(made_by).collect(),
        _ => Vec::new(),
    }
}

/// What an undo would do, told before Cancel (WF-8): found by reading what
/// `apply` would read, writing nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// A note the workflow made, deleted.
    Deletes { note: String },
    /// Something the undo leaves as it is, and why.
    Stays { what: String, why: String },
    Fields { note: String, fields: Vec<String> },
    OutOfNew { note: String },
    IntoNew { note: String },
    FileBack { note: String },
    MergeBack { note: String },
    /// Suggestions of the agent's still waiting, withdrawn.
    Withdraws { note: String, n: usize },
    /// Changes I approved, offered back as suggestions.
    OffersBack { note: String, n: usize },
    RemovesReminder { list: String },
    /// A row taken out of an index.
    Unfiles { index: String },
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

/// `effects` in words, one line each, alike ones counted together ("removes
/// 2 reminders from Default Reminders"), in the order they come.
pub fn words(effects: &[Effect]) -> Vec<String> {
    // Each line's key, and what it counts.
    let mut lines: Vec<(Effect, usize)> = Vec::new();
    for effect in effects {
        let same = |e: &Effect| match (e, effect) {
            (Effect::OutOfNew { note: a }, Effect::OutOfNew { note: b }) | (Effect::IntoNew { note: a }, Effect::IntoNew { note: b }) => a == b,
            (Effect::Withdraws { note: a, .. }, Effect::Withdraws { note: b, .. }) | (Effect::OffersBack { note: a, .. }, Effect::OffersBack { note: b, .. }) => a == b,
            (Effect::Fields { note: a, .. }, Effect::Fields { note: b, .. }) => a == b,
            (Effect::RemovesReminder { list: a }, Effect::RemovesReminder { list: b }) => a == b,
            (Effect::Unfiles { index: a }, Effect::Unfiles { index: b }) => a == b,
            (Effect::Deletes { note: a }, Effect::Deletes { note: b }) => a == b,
            _ => false,
        };
        let n = match effect {
            Effect::Withdraws { n, .. } | Effect::OffersBack { n, .. } => *n,
            _ => 1,
        };
        match lines.iter_mut().find(|(e, _)| same(e)) {
            Some((Effect::Fields { fields, .. }, _)) => {
                if let Effect::Fields { fields: more, .. } = effect {
                    fields.extend(more.iter().filter(|f| !fields.contains(f)).cloned().collect::<Vec<_>>());
                }
            }
            Some((_, count)) => *count += n,
            None => lines.push((effect.clone(), n)),
        }
    }
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    lines
        .into_iter()
        .map(|(effect, n)| match effect {
            Effect::Deletes { note } => format!("deletes the note {note}"),
            Effect::Stays { what, why } => format!("leaves {what} as it is: {why}"),
            Effect::Fields { note, fields } => format!("puts back {note}'s {}", and(&fields)),
            Effect::OutOfNew { note } => format!("takes {} out of {note}'s New", plural(n, "log", "logs")),
            Effect::IntoNew { note } => format!("puts {} back in {note}'s New", plural(n, "log", "logs")),
            Effect::FileBack { note } => format!("puts {note} back as it was"),
            Effect::MergeBack { note } => format!("undoes the change to {note}'s document"),
            Effect::Withdraws { note, .. } => format!("withdraws {} waiting on {note}", plural(n, "suggestion", "suggestions")),
            Effect::OffersBack { note, .. } => format!("offers {} back on {note}, for you to approve", plural(n, "change", "changes")),
            Effect::RemovesReminder { list } => format!("removes {} from {list}", plural(n, "reminder", "reminders")),
            Effect::Unfiles { index } => format!("takes {} out of the index {index}", plural(n, "row", "rows")),
        })
        .collect()
}

/// `a`, `a and b`, `a, b and c`.
fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> String {
        t.to_owned()
    }

    #[test]
    fn cancel_says_what_it_will_undo_alike_changes_counted_together() {
        let effects = [
            Effect::OffersBack { note: s("Kotor"), n: 2 },
            Effect::RemovesReminder { list: s("Default Reminders") },
            Effect::Deletes { note: s("Ostia") },
            Effect::RemovesReminder { list: s("Default Reminders") },
            Effect::OffersBack { note: s("Kotor"), n: 1 },
            Effect::Fields { note: s("Kotor"), fields: vec![s("title")] },
            Effect::Fields { note: s("Kotor"), fields: vec![s("description"), s("title")] },
            Effect::OutOfNew { note: s("Kotor") },
            Effect::OutOfNew { note: s("Kotor") },
            Effect::Withdraws { note: s("Kotor"), n: 1 },
        ];
        assert_eq!(words(&effects), [
            "offers 3 changes back on Kotor, for you to approve",
            "removes 2 reminders from Default Reminders",
            "deletes the note Ostia",
            "puts back Kotor's title and description",
            "takes 2 logs out of Kotor's New",
            "withdraws 1 suggestion waiting on Kotor",
        ]);
    }

    #[test]
    fn what_an_undo_leaves_is_said_with_why() {
        let effects = [Effect::Stays { what: s("the note Ostia"), why: s("changed since it was made") }, Effect::Fields { note: s("Kotor"), fields: vec![s("title"), s("description"), s("format")] }, Effect::IntoNew { note: s("Kotor") }];
        assert_eq!(words(&effects), ["leaves the note Ostia as it is: changed since it was made", "puts back Kotor's title, description and format", "puts 1 log back in Kotor's New"]);
        assert!(words(&[]).is_empty());
    }
}
