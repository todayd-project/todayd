//! Reminders coming due (docs/epics/reminders.md, REM-5): at a reminder's
//! time the agent posts a short entry on today, what to remember and the
//! link to where it came from, so it reaches me where I already look, with
//! every device closed. The reminder stays open in its list, counted on
//! the app's tab, until I tick, snooze or cancel it.
//!
//! Each reminder is posted once per time: the pod keeps a note of those it
//! posted (`POSTED`, in the journal, so it goes with the journal to
//! another pod), by list, time and words, so a restart or a new pod posts
//! only what was missed, and a snoozed reminder, with a new time, is posted
//! again at it; one whose words were edited isn't (`to_post`). The note keeps only reminders still
//! open in a list. Ticked before its time, a reminder is never due.
//!
//! Its entry is written as every writer writes it (`todayd_core::remind`,
//! app-driven jobs WAKE-7): no author, the reminder's time in its marker;
//! one a device that rang already wrote, today or yesterday, isn't written
//! again, and of two copies merged here the later goes.
//!
//! It posts whether or not the reminders guide is on, and needs no model:
//! the lists are mine, the skill is the agent's tools for keeping them.
//!
//! A repeating reminder (agent jobs epic, JOB-2) moves to its next time
//! still to come once posted (`reminders::complete`), so it is due again
//! then; the note lets go of it, as of a snoozed one.

use std::{collections::BTreeSet, fs, io, path::Path, sync::Arc, time::Duration};

use chrono::{Local, NaiveDateTime, Timelike};
use todayd_core::{
    journal, remind,
    reminders::{self, Reminder},
    settings,
};

use super::Agent;
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// The note of the reminders posted, in the journal: a journal moved to
/// another pod keeps it, where the pod's own data stay behind (a new pod
/// posted every open reminder of the past again, the developer,
/// 2026-11-21). Only the pod writes it.
pub const POSTED: &str = ".todayd/reminders-posted.json";
/// The pod's file of before, read once when a journal has no note yet.
/// Delete once every pod has run it.
const OLD_POSTED: &str = "reminders-posted.json";
/// The most reminders posted in one look; the rest come a minute later.
const MAX_AT_ONCE: usize = 10;
/// The word in the marker of a reminder's post (`isReminder` in src/entries.ts).
pub use todayd_core::remind::REMINDER;
/// Who writes it, for the store's log.
const WRITER: &str = "agent";

/// Posts the journal's reminders as they come due. Runs until the pod
/// stops or the journal is removed.
pub async fn post_due(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    loop {
        if let Err(e) = look(&agent, &journal).await {
            eprintln!("Could not post the reminders due in {}: {e}", journal.entry.folder);
        }
        // At the start of the next minute, when the next ones come due; a
        // change (a reminder added for a time already past) sooner.
        let next = Duration::from_secs(60 - u64::from(Local::now().second())) + Duration::from_millis(200);
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            () = tokio::time::sleep(next) => {}
        }
    }
}

/// A reminder's key in the note: its list, time and words.
fn key(list: &str, r: &Reminder) -> String {
    let when = r.when.map(|t| t.format(reminders::TIME).to_string()).unwrap_or_default();
    format!("{list}\n{when}\n{}", r.text)
}

/// The reminder lists' open reminders, by list.
fn open_reminders(journal: &PodJournal) -> io::Result<Vec<(String, Reminder)>> {
    let dir = journal.journal.root().join(reminders::FOLDER);
    let mut found = Vec::new();
    let Ok(items) = fs::read_dir(&dir) else { return Ok(found) };
    let mut names: Vec<String> = items
        .flatten()
        .filter(|i| i.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|i| i.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".md").filter(|n| reminders::is_name(n)).map(str::to_owned))
        .collect();
    names.sort();
    for name in names {
        let Some((bytes, _)) = journal.store.read(&reminders::path(&name))? else { continue };
        for r in reminders::parse(&String::from_utf8_lossy(&bytes)).into_iter().filter(|r| !r.done) {
            found.push((name.clone(), r));
        }
    }
    Ok(found)
}

/// The note, and whether the journal has it yet: one that doesn't takes
/// what this pod kept for it before.
fn read_posted(journal: &PodJournal) -> io::Result<(BTreeSet<String>, bool)> {
    let read = |bytes: Vec<u8>| serde_json::from_slice(&bytes).unwrap_or_default();
    match journal.store.read(POSTED)? {
        Some((bytes, _)) => Ok((read(bytes), true)),
        None => Ok((fs::read(old_posted(journal.data_dir())).map(read).unwrap_or_default(), false)),
    }
}

fn old_posted(dir: &Path) -> std::path::PathBuf {
    dir.join(OLD_POSTED)
}

fn write_posted(journal: &PodJournal, posted: &BTreeSet<String>) -> io::Result<()> {
    let mut json = serde_json::to_vec_pretty(posted).map_err(io::Error::other)?;
    json.push(b'\n');
    for _ in 0..5 {
        let expect = journal.store.read(POSTED)?.map_or(Expect::New, |(_, rev)| Expect::Rev(rev));
        match journal.store.put(POSTED, &json, expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => {
                // The note is the journal's now: the file of before is done with.
                let _ = fs::remove_file(old_posted(journal.data_dir()));
                return Ok(());
            }
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{POSTED} kept changing")))
}

pub use todayd_core::remind::post_text;

/// The reminders due at `now` not posted yet, at most `MAX_AT_ONCE`, and
/// the note as it should be once they are: those still open, and these.
///
/// A reminder is posted again only for a new time, never for new words
/// (the developer, 2026-11-21: "Otis vet expense" was posted again when
/// its words were edited). Within a list and a time, open reminders are
/// paired with the note's: the same words first, then one whose words
/// changed takes the place of the one it was, so two reminders set for
/// the same minute are still two; and one whose time moved to another
/// already past is the same one. The note takes them as they are.
pub fn to_post(open: &[(String, Reminder)], posted: &BTreeSet<String>, now: NaiveDateTime) -> (Vec<(String, Reminder)>, BTreeSet<String>) {
    let mut left = posted.clone();
    let mut known: Vec<bool> = open.iter().map(|(list, r)| left.remove(&key(list, r))).collect();
    for (i, (list, r)) in open.iter().enumerate() {
        if known[i] {
            continue;
        }
        let slot = key(list, &Reminder { text: String::new(), ..r.clone() });
        if let Some(edited) = left.iter().find(|k| k.starts_with(&slot)).cloned() {
            left.remove(&edited);
            known[i] = true;
        }
    }
    // Its time moved, but not to one to come: the same reminder still.
    for (i, (list, r)) in open.iter().enumerate() {
        if known[i] || r.when.is_none_or(|t| t > now) {
            continue;
        }
        let (start, end) = (format!("{list}\n"), format!("\n{}", r.text));
        if let Some(moved) = left.iter().find(|k| k.starts_with(&start) && k.ends_with(&end) && k.matches('\n').count() == 2).cloned() {
            left.remove(&moved);
            known[i] = true;
        }
    }
    let mut note: BTreeSet<String> = open.iter().zip(&known).filter(|(_, known)| **known).map(|((list, r), _)| key(list, r)).collect();
    let mut due = Vec::new();
    for ((list, r), known) in open.iter().zip(&known) {
        if due.len() == MAX_AT_ONCE {
            break;
        }
        let k = key(list, r);
        // A reminder with no words (a bullet left with only its time) says nothing.
        if r.when.is_some_and(|t| t <= now) && !r.text.is_empty() && !known && !note.contains(&k) {
            note.insert(k);
            due.push((list.clone(), r.clone()));
        }
    }
    (due, note)
}

async fn look(_agent: &Arc<Agent>, journal: &Arc<PodJournal>) -> io::Result<()> {
    let open = {
        let journal = journal.clone();
        tokio::task::spawn_blocking(move || open_reminders(&journal)).await.map_err(io::Error::other)??
    };
    let now = Local::now().naive_local();
    let (posted, kept) = read_posted(journal)?;
    let (due, note) = to_post(&open, &posted, now);
    let today = journal::today(settings::read(journal.journal.root()).day_start);
    let path = format!("{today}.md");
    if due.is_empty() {
        // Let go of reminders no longer open, so the note doesn't grow; and
        // a note still the pod's own goes into the journal.
        if note != posted || (!kept && !note.is_empty()) {
            write_posted(journal, &note)?;
        }
        // Two devices' copies of one entry, merged here: one stays.
        if let Some((bytes, rev)) = journal.store.read(&path)?
            && let Some(fewer) = remind::without_copies(&String::from_utf8_lossy(&bytes))
        {
            journal.store.put(&path, fewer.as_bytes(), Expect::Rev(rev), None, WRITER)?;
        }
        return Ok(());
    }
    // Today from its template first, if it has no file yet, as a device's
    // first look at it would make it.
    if let Err(e) = journal.runner.start_day(&journal.journal, &today).await {
        eprintln!("Could not start {today} for a reminder: {}", e.message);
    }
    // A device that rang at its time may have written it there already.
    let yesterday = (now.date() - chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    let before = journal.store.read(&format!("{yesterday}.md"))?.map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    for _ in 0..5 {
        let (text, expect) = match journal.store.read(&path)? {
            Some((bytes, rev)) => (String::from_utf8_lossy(&bytes).into_owned(), Expect::Rev(rev)),
            None => (String::new(), Expect::New),
        };
        let stamp = now.format("%H:%M").to_string();
        let mut after = text.clone();
        let mut wrote = Vec::new();
        for (_, r) in due.iter().filter(|(_, r)| !remind::posted_in(&before, r)) {
            if let Some(with) = remind::with_entry(&after, r, &stamp) {
                after = with;
                wrote.push(r);
            }
        }
        if let Some(fewer) = remind::without_copies(&after) {
            after = fewer;
        }
        if after != text {
            match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
                Put::Stored(_) | Put::Merged(_) => {}
                Put::Moved(_) | Put::BaseMissing(_) => continue,
            }
        }
        for r in wrote {
            println!("Posted the reminder “{}” on {today}", r.text);
        }
        write_posted(journal, &note)?;
        for (list, r) in due.iter().filter(|(_, r)| r.repeat.is_some()) {
            if let Err(e) = move_on(journal, list, r) {
                eprintln!("Could not move the reminder “{}” to its next time: {e}", r.text);
            }
        }
        return Ok(());
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// Moves the repeating reminder `r` of `list` to its next time still to
/// come, if the list still has it as it was posted.
fn move_on(journal: &PodJournal, list: &str, r: &Reminder) -> io::Result<()> {
    let path = reminders::path(list);
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(()) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some(at) = reminders::parse(&text).into_iter().find(|x| !x.done && x.when == r.when && x.repeat == r.repeat && x.text == r.text) else {
            return Ok(());
        };
        let Some(after) = reminders::complete(&text, at.line, Local::now().naive_local()) else { return Ok(()) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, reminders::TIME).unwrap()
    }

    fn open(lines: &[&str]) -> Vec<(String, Reminder)> {
        lines.iter().map(|l| ("Reminders".to_owned(), reminders::parse_line(l, 1).unwrap())).collect()
    }

    #[test]
    fn due_ones_post_once() {
        let open = open(&["- [ ] 2026-11-07 09:00 a ([context](../2026-11-06.md#09:12))", "- [ ] 2026-11-07 10:00 b"]);
        let (due, note) = to_post(&open, &BTreeSet::new(), at("2026-11-07 09:30"));
        assert_eq!(due.iter().map(|(_, r)| r.text.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(post_text(&due[0].1), "Reminder: a ([context](2026-11-06.md#09:12))");
        // Posted: not again, at a later look or after a restart (the note kept).
        let (again, note) = to_post(&open, &note, at("2026-11-07 09:45"));
        assert!(again.is_empty());
        let (later, note) = to_post(&open, &note, at("2026-11-07 10:00"));
        assert_eq!(later.iter().map(|(_, r)| r.text.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(note.len(), 2);
    }

    #[test]
    fn a_snooze_posts_again_and_gone_ones_leave_the_note() {
        let before = open(&["- [ ] 2026-11-07 09:00 a"]);
        let (_, note) = to_post(&before, &BTreeSet::new(), at("2026-11-07 09:00"));
        let snoozed = open(&["- [ ] 2026-11-08 09:00 a"]);
        let (due, note) = to_post(&snoozed, &note, at("2026-11-07 12:00"));
        assert!(due.is_empty() && note.is_empty());
        let (due, _) = to_post(&snoozed, &note, at("2026-11-08 09:00"));
        assert_eq!(due.len(), 1);
    }

    /// Edited words aren't a new reminder; a new time is (the developer,
    /// 2026-11-21). Two at the same minute stay two.
    #[test]
    fn an_edited_reminder_is_not_posted_again() {
        let before = open(&["- [ ] 2026-11-14 09:00 Otis vet expense ([context](../2026-11-11.md#11:58))", "- [ ] 2026-11-14 09:00 Call mom"]);
        let (due, note) = to_post(&before, &BTreeSet::new(), at("2026-11-14 09:00"));
        assert_eq!(due.len(), 2);
        let edited = open(&["- [ ] 2026-11-14 09:00 Otis vet expense - need the receipt sent to me ([context](../2026-11-11.md#11:58))", "- [ ] 2026-11-14 09:00 Call mom"]);
        let (due, note) = to_post(&edited, &note, at("2026-11-21 10:51"));
        assert!(due.is_empty(), "{due:?}");
        assert!(note.iter().any(|k| k.contains("need the receipt")) && note.len() == 2, "{note:?}");
        // A third added for the same minute is new: posted.
        let added = open(&["- [ ] 2026-11-14 09:00 Otis vet expense - need the receipt sent to me", "- [ ] 2026-11-14 09:00 Call mom", "- [ ] 2026-11-14 09:00 Pay rent"]);
        let (due, _) = to_post(&added, &note, at("2026-11-21 10:52"));
        assert_eq!(due.iter().map(|(_, r)| r.text.as_str()).collect::<Vec<_>>(), ["Pay rent"]);
        // Edited and moved to a time to come: posted again at it.
        let moved = open(&["- [ ] 2026-11-22 09:00 Otis vet expense - need the receipt sent to me", "- [ ] 2026-11-14 09:00 Call mom"]);
        let (due, note) = to_post(&moved, &note, at("2026-11-21 11:00"));
        assert!(due.is_empty());
        assert_eq!(to_post(&moved, &note, at("2026-11-22 09:00")).0.len(), 1);
        // Its time moved to another already past: not posted again.
        let (_, note) = to_post(&before, &BTreeSet::new(), at("2026-11-14 09:00"));
        let back = open(&["- [ ] 2026-11-13 18:00 Otis vet expense ([context](../2026-11-11.md#11:58))", "- [ ] 2026-11-14 09:00 Call mom"]);
        let (due, note) = to_post(&back, &note, at("2026-11-21 11:00"));
        assert!(due.is_empty() && note.iter().any(|k| k.contains("2026-11-13 18:00")), "{due:?} {note:?}");
    }

    #[test]
    fn no_time_is_never_due_and_many_come_ten_at_a_time() {
        assert!(to_post(&open(&["- [ ] someday a"]), &BTreeSet::new(), at("2999-01-01 00:00")).0.is_empty());
        assert!(to_post(&open(&["- [ ] 2026-11-07 09:00 "]), &BTreeSet::new(), at("2026-11-08 00:00")).0.is_empty());
        let lines: Vec<String> = (0..12).map(|i| format!("- [ ] 2026-11-07 09:00 r{i}")).collect();
        let many = open(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        let (first, note) = to_post(&many, &BTreeSet::new(), at("2026-11-07 09:00"));
        assert_eq!(first.len(), 10);
        assert_eq!(to_post(&many, &note, at("2026-11-07 09:01")).0.len(), 2);
    }
}
