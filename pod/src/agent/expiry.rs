//! Facts past their last day (the developer, 2026-12-06: a hotel's or a
//! flight's confirmation number stays in Facts long after the trip). A fact
//! that matters only up to a day ends with it, `(until 2026-12-20)`
//! (`memory::until`, written by `remember`'s `until` or by hand). The day
//! after, from `ASK_FROM`, the pod asks once whether to forget it, and
//! nothing goes without my yes:
//!
//! - a suggestion by the agent on `memory/Facts.md` (`.todayd/conflicts/`),
//!   one per fact, taking its line out: Forget or Keep on the Facts page
//!   (`isDeletion` in src/conflicts.ts);
//! - an entry of the agent's on today naming them, with the link to Facts,
//!   so it reaches me where I already look.
//!
//! Each fact is asked about once (`Record::expired_asked`, by its words, in
//! the journal's memory record), so Keep is for good; changing its day makes
//! it a fact of its own. A suggestion whose line is no longer in Facts (I
//! changed or deleted it by hand) is let go of at the next look.
//!
//! Run at the memory routine's look (reflect.rs), with memory on; it needs
//! no model. The overnight routine itself never writes Facts.
//!
//! Rejected: forgetting by itself once the day passed (a number may still be
//! needed after, for an expense claim or a refund), and the overnight model
//! judging which facts are stale from their words (a guess, where the day
//! is set when the fact is kept).

use std::{collections::BTreeSet, io};

use chrono::{Local, NaiveDate};
use todayd_core::{
    daylog,
    memory::{self, FACTS},
    merge::{self, Conflict, Conflicts},
    requests,
};

use super::memory::{change_record, read, record};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// The hour from which the pod asks: a post at 00:10 would greet the day.
pub const ASK_FROM: u32 = 8;
/// Who writes, for the store's log.
const WRITER: &str = "agent";

/// Asks about the facts of `journal` past their last day, `today` at
/// `hour`, as the agent `id` named `name`; lets go of its suggestions
/// whose line is gone.
pub fn ask(journal: &PodJournal, today: NaiveDate, hour: u32, id: &str, name: &str) -> io::Result<()> {
    let path = memory::path(FACTS);
    let text = read(journal, FACTS)?.map(|(t, _)| t).unwrap_or_default();
    drop_stale(journal, &path, &text)?;
    let asked = record(journal)?.expired_asked;
    let due: Vec<(String, String)> = if hour < ASK_FROM {
        Vec::new()
    } else {
        memory::expired(&text, today).into_iter().filter(|(m, _)| !asked.contains(&m.text)).map(|(m, line)| (m.text, line)).collect()
    };
    let now: BTreeSet<String> = memory::parse(&text).into_iter().map(|m| m.text).collect();
    if !due.is_empty() {
        suggest(journal, &path, &suggestions(&text, &due), id, name)?;
    }
    change_record(journal, |r| {
        r.expired_asked.retain(|w| now.contains(w));
        r.expired_asked.extend(due.iter().map(|(words, _)| words.clone()));
    })?;
    if !due.is_empty() {
        let date = today.format("%Y-%m-%d").to_string();
        // Asked already: a post that fails is said, not tried again.
        if let Err(e) = post(journal, &date, id, name, &due) {
            eprintln!("Could not post the facts past their day on {date} in {}: {e}", journal.entry.folder);
        }
        println!("Asked about {} fact(s) past their day in {}", due.len(), journal.entry.folder);
    }
    Ok(())
}

/// One suggestion a fact, taking its line out of Facts' `text`.
fn suggestions(text: &str, due: &[(String, String)]) -> Vec<Conflict> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    due.iter()
        .map(|(_, line)| {
            let kept = format!("{line}{eol}");
            Conflict { block: String::new(), base: kept.clone(), kept, other: String::new() }
        })
        .collect()
}

/// Keeps `conflicts` as the agent's suggestions on the file `path`.
fn suggest(journal: &PodJournal, path: &str, conflicts: &[Conflict], id: &str, name: &str) -> io::Result<()> {
    let file = Conflicts {
        file: path.to_owned(),
        device: name.to_owned(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        by: Some(id.to_owned()),
        asked_in: None,
        conflicts: conflicts.to_vec(),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
    for n in 0..100 {
        let at = file.path(n);
        if journal.store.read(&at)?.is_some() {
            continue;
        }
        if let Put::Stored(_) = journal.store.put(&at, &json, Expect::New, None, WRITER)? {
            return Ok(());
        }
    }
    Err(io::Error::other("no free name for the suggestions' file"))
}

/// Lets go of the agent's suggestions on Facts (`path`) whose line isn't in
/// its `text` any more.
fn drop_stale(journal: &PodJournal, path: &str, text: &str) -> io::Result<()> {
    for (at, mut file) in merge::pending(journal.journal.root(), path)? {
        if file.by.is_none() {
            continue;
        }
        let before = file.conflicts.len();
        file.conflicts.retain(|c| merge::locate(text, &c.block, &c.kept).is_some());
        if file.conflicts.len() == before {
            continue;
        }
        let Some((_, rev)) = journal.store.read(&at)? else { continue };
        if file.conflicts.is_empty() {
            journal.store.delete(&at, rev, WRITER)?;
        } else {
            let json = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
            journal.store.put(&at, &json, Expect::Rev(rev), None, WRITER)?;
        }
    }
    Ok(())
}

/// What the entry on today says: the facts, without their source links.
fn body(due: &[(String, String)]) -> String {
    let list: String = due.iter().map(|(words, _)| format!("- {words}\n")).collect();
    let link = super::memory::link(FACTS);
    let these = if due.len() == 1 { "This fact is" } else { "These facts are" };
    format!("{these} past {}: forget or keep {} in {link}.\n\n{}", if due.len() == 1 { "its day" } else { "their days" }, if due.len() == 1 { "it" } else { "each" }, list.trim_end())
}

/// Posts the entry naming the facts `due` on the day `date`.
fn post(journal: &PodJournal, date: &str, id: &str, name: &str, due: &[(String, String)]) -> io::Result<()> {
    let path = format!("{date}.md");
    let rest = requests::by_new(id, name);
    let stamp = Local::now().format("%H:%M").to_string();
    let body = requests::reply_text(&body(due));
    for _ in 0..5 {
        let (text, expect) = match journal.store.read(&path)? {
            Some((bytes, rev)) => (String::from_utf8_lossy(&bytes).into_owned(), Expect::Rev(rev)),
            None => (String::new(), Expect::New),
        };
        let Some(added) = daylog::append_entry_by(&text, &stamp, &rest, &body) else { return Ok(()) };
        match journal.store.put(&path, format!("{text}{added}").as_bytes(), expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_fact_is_a_suggestion_taking_its_line_out() {
        let text = "- Hotel 4411 (until 2026-12-20) ([from](../2026-11-13.md#12:04))\r\n- Wifi hunter2\r\n";
        let due = vec![("Hotel 4411 (until 2026-12-20)".to_owned(), "- Hotel 4411 (until 2026-12-20) ([from](../2026-11-13.md#12:04))".to_owned())];
        let s = suggestions(text, &due);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].kept, "- Hotel 4411 (until 2026-12-20) ([from](../2026-11-13.md#12:04))\r\n");
        assert_eq!(s[0].other, "");
        // Found in the file as it is, as the app places it.
        assert_eq!(merge::locate(text, &s[0].block, &s[0].kept), Some(0));
        assert_eq!(merge::locate("- Wifi hunter2\n", &s[0].block, &s[0].kept), None);
    }

    #[test]
    fn the_entry_names_the_facts_with_the_link() {
        let one = body(&[("Hotel 4411 (until 2026-12-20)".into(), String::new())]);
        assert_eq!(one, "This fact is past its day: forget or keep it in [Facts](memory/Facts.md).\n\n- Hotel 4411 (until 2026-12-20)");
        let two = body(&[("a (until 2026-12-20)".into(), String::new()), ("b (until 2026-12-21)".into(), String::new())]);
        assert!(two.starts_with("These facts are past their days: forget or keep each in [Facts](memory/Facts.md)."), "{two}");
        // As an entry of the agent's on a day.
        let added = daylog::append_entry_by("", "08:00", &requests::by_new("a1", "Ada"), &requests::reply_text(&one)).unwrap();
        let day = daylog::DayLog::parse(&added);
        assert_eq!(day.entries.len(), 1);
        assert!(day.entries[0].body.contains("- Hotel 4411"), "{added}");
    }
}
