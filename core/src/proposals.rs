//! Logs the agent proposes (epic proposals): each night the pod
//! matches the day's threads to my notes and lists what it found here,
//! one row a thread and a note, with one line on how the log bears on the
//! note. A row waits for me: kept (the log goes into the note's New with
//! its line), dropped (a wrong match, and the matcher is told), or left,
//! and gone after `KEEP_DAYS`.
//!
//! The rows live in one file of the journal, `.todayd/proposals.json`,
//! written by the pod only and synced like any file, so every device
//! shows them offline and no note's file changes for a guess. Rejected:
//! the rows in each note's New (the router's way until TC-10: the agent
//! rewriting my notes every night, and again when a row expires), and the
//! pod's own data (a device away from the pod shows nothing).
//!
//! `recent` is the Notes pane's Recent list: the notes by what last
//! changed what they know.

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// The file, in the journal.
pub const PATH: &str = ".todayd/proposals.json";

/// How long a row waits: left that long, it goes and nothing is learned from it.
pub const KEEP_DAYS: i64 = 7;

/// How far back Recent goes: a note whose last change is older isn't
/// recent, and is found in the index under it or by search (the developer,
/// 2026-12-02, on a list that "more" unfolded back through every note ever
/// edited: "why notes that were edited months ago appear in this list?").
/// One with proposals to check is listed whatever its age.
pub const RECENT_DAYS: i64 = 7;

/// The working set (the developer, 2026-12-02): the notes the nightly
/// matching considers, those I touched in the last `WORKING_DAYS`, the
/// `WORKING_MOST` touched last when there are more. Most of a journal's
/// notes are archives: kept because deleting them is frightening and they
/// are sometimes useful, never maintained. Matched against every night,
/// they draw suggestions to drop again and again, and each costs the
/// model its words. A note comes in when I edit it, comment on it or keep
/// a log in it (→N reaches every note: there I ask), and goes out when it
/// has been idle that long, as a page leaves a process's working set.
pub const WORKING_DAYS: i64 = 30;
pub const WORKING_MOST: usize = 100;

/// The days whose matching is remembered as done.
const DAYS_KEPT: usize = 14;

/// How a time is written here and in `Recent::at`: local, to the minute.
pub const TIME: &str = "%Y-%m-%d %H:%M";

/// One proposed log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// The log, as a day link's target (`2026-12-02.md#07:56`).
    pub thread: String,
    /// The note's file name.
    pub note: String,
    /// The thread's first words.
    pub words: String,
    /// How the log bears on the note, one line.
    pub line: String,
    /// When it was proposed (`TIME`).
    pub proposed: String,
}

/// The file's contents.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposals {
    /// The days already matched (`YYYY-MM-DD`), the latest last: a day is matched once.
    #[serde(default)]
    pub days: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Proposal>,
}

impl Proposals {
    /// The file's bytes as proposals; one that can't be read is empty.
    pub fn parse(bytes: &[u8]) -> Proposals {
        serde_json::from_slice(bytes).unwrap_or_default()
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut json = serde_json::to_vec_pretty(self).expect("serializes");
        json.push(b'\n');
        json
    }

    /// Whether `day` was matched already.
    pub fn done(&self, day: &str) -> bool {
        self.days.iter().any(|d| d == day)
    }

    /// Notes `day` as matched.
    pub fn note_done(&mut self, day: &str) {
        if !self.done(day) {
            self.days.push(day.to_owned());
            self.days.sort();
            let over = self.days.len().saturating_sub(DAYS_KEPT);
            self.days.drain(..over);
        }
    }

    /// Adds a row, unless that thread is proposed to that note already.
    pub fn add(&mut self, row: Proposal) -> bool {
        if self.rows.iter().any(|r| r.thread == row.thread && r.note == row.note) {
            return false;
        }
        self.rows.push(row);
        true
    }

    /// Takes the row of `thread` for `note` out.
    pub fn take(&mut self, note: &str, thread: &str) -> Option<Proposal> {
        let at = self.rows.iter().position(|r| r.note == note && r.thread == thread)?;
        Some(self.rows.remove(at))
    }

    /// Drops the rows proposed `KEEP_DAYS` or more before `today`, and
    /// those `gone` says have nothing left to wait for (their note gone or
    /// archived, the log in it already).
    pub fn settle(&mut self, today: NaiveDate, gone: impl Fn(&Proposal) -> bool) {
        self.rows.retain(|r| !expired(&r.proposed, today) && !gone(r));
    }

    /// The rows for `note`, the latest thread first.
    pub fn of(&self, note: &str) -> Vec<Proposal> {
        let mut rows: Vec<Proposal> = self.rows.iter().filter(|r| r.note == note).cloned().collect();
        rows.sort_by(|a, b| b.thread.cmp(&a.thread));
        rows
    }
}

/// Whether a row proposed at `proposed` has waited `KEEP_DAYS` by `today`.
/// A time that can't be read has.
fn expired(proposed: &str, today: NaiveDate) -> bool {
    match NaiveDateTime::parse_from_str(proposed, TIME) {
        Ok(at) => (today - at.date()).num_days() >= KEEP_DAYS,
        Err(_) => true,
    }
}

/// What last changed what a note knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Logs proposed, waiting for me.
    Check,
    /// Its document changed: my edit, a merge.
    Changed,
    /// A comment in its thread.
    Comment,
    /// A log put in its New.
    Log,
}

/// A note in the Notes pane's Recent list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recent {
    pub name: String,
    pub title: String,
    pub color: Option<String>,
    /// When (`TIME`).
    pub at: String,
    pub why: Why,
    /// The logs in its New, not merged (those a merge left out too):
    /// with `proposals`, the rows of New on its page.
    pub new: usize,
    /// The logs proposed for it, waiting.
    pub proposals: Vec<Proposal>,
}

/// What `recent` reads of one active note.
#[derive(Debug, Default, Clone)]
pub struct Seen {
    pub name: String,
    pub title: String,
    pub color: Option<String>,
    /// The day its document last changed (`updated:`).
    pub updated: Option<String>,
    /// When its file was last written on this device: the time of day of a
    /// change made on `updated`, and nothing else (every device rewrites
    /// the file as it syncs, so by itself it says little).
    pub written: Option<NaiveDateTime>,
    /// The day of the latest log waiting in its New. When it was put there
    /// isn't kept: a log is nearly always kept within days of its own.
    pub log: Option<String>,
    /// Its thread's last comment (`TIME`).
    pub comment: Option<String>,
    /// How many logs are in its New.
    pub new: usize,
}

/// The notes by what last changed what they know, the latest first: a
/// log proposed, the document changed, a comment, a log put in New. Not a
/// note opened, the agent's line on it, its title or colour. One with
/// nothing to go by is left out, and one last changed before `since`
/// (`YYYY-MM-DD`: `RECENT_DAYS` before today) unless it has proposals to check.
pub fn recent(notes: Vec<Seen>, proposals: &Proposals, since: &str) -> Vec<Recent> {
    let mut all: Vec<Recent> = notes
        .into_iter()
        .filter_map(|n| {
            let waiting = proposals.of(&n.name);
            let day = |d: &str| format!("{d} 00:00");
            let changed = n.updated.as_deref().map(|d| match n.written {
                Some(at) if at.format("%Y-%m-%d").to_string() == d => at.format(TIME).to_string(),
                _ => day(d),
            });
            let mut best: Option<(String, Why)> = None;
            let mut take = |at: Option<String>, why: Why| {
                if let Some(at) = at
                    && best.as_ref().is_none_or(|(b, _)| at > *b)
                {
                    best = Some((at, why));
                }
            };
            take(n.log.as_deref().map(day), Why::Log);
            take(n.comment.clone(), Why::Comment);
            take(changed, Why::Changed);
            take(waiting.iter().map(|p| p.proposed.clone()).max(), Why::Check);
            let (at, why) = best?;
            if waiting.is_empty() && at.as_str() < since {
                return None;
            }
            Some(Recent { name: n.name, title: n.title, color: n.color, at, why, new: n.new, proposals: waiting })
        })
        .collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    all
}

/// The working set among `notes`, as file names, the one touched last
/// first: those whose document changed, whose thread was commented in or
/// that had a log put in New on the day `since` (`YYYY-MM-DD`: `WORKING_DAYS`
/// before today) or later, at most `WORKING_MOST`. What `recent` goes by,
/// without the logs proposed: a suggestion made to a note doesn't
/// keep it in the set.
pub fn working_set(notes: Vec<Seen>, since: &str) -> Vec<String> {
    recent(notes, &Proposals::default(), since).into_iter().take(WORKING_MOST).map(|r| r.name).collect()
}

/// The time of the last post in a note's thread file (`notes/<name>/threads.md`),
/// whose markers carry their date (`<!-- reply 2026-11-23 21:46 … -->`).
pub fn last_comment(threads: &str) -> Option<String> {
    threads
        .lines()
        .filter_map(|l| l.strip_prefix("<!-- entry ").or_else(|| l.strip_prefix("<!-- reply ")))
        .filter_map(|rest| rest.get(..16))
        .filter(|at| NaiveDateTime::parse_from_str(at, TIME).is_ok())
        .max()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(thread: &str, note: &str, proposed: &str) -> Proposal {
        Proposal { thread: thread.into(), note: note.into(), words: "w".into(), line: "adds x".into(), proposed: proposed.into() }
    }

    #[test]
    fn a_row_waits_a_week_and_is_proposed_once() {
        let mut p = Proposals::default();
        assert!(p.add(row("2026-12-01.md#07:56", "pantry", "2026-12-02 00:05")));
        assert!(!p.add(row("2026-12-01.md#07:56", "pantry", "2026-12-03 00:05")));
        assert!(p.add(row("2026-12-01.md#07:56", "Bike", "2026-12-02 00:05")));
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        p.settle(day("2026-12-08"), |_| false);
        assert_eq!(p.rows.len(), 2);
        // Its note gone: nothing to wait for.
        p.settle(day("2026-12-08"), |r| r.note == "Bike");
        assert_eq!(p.rows.len(), 1);
        p.settle(day("2026-12-09"), |_| false);
        assert!(p.rows.is_empty());
        // Read back as written; a file that can't be read is empty.
        p.add(row("2026-12-01.md#07:56", "pantry", "2026-12-02 00:05"));
        p.note_done("2026-12-01");
        p.note_done("2026-12-01");
        assert_eq!(Proposals::parse(&p.to_json()), p);
        assert!(p.done("2026-12-01") && !p.done("2026-12-02"));
        assert_eq!(Proposals::parse(b"not json"), Proposals::default());
        assert_eq!(p.take("pantry", "2026-12-01.md#07:56").map(|r| r.line), Some("adds x".into()));
        assert!(p.rows.is_empty());
    }

    #[test]
    fn recent_is_by_what_last_changed_what_a_note_knows() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, TIME).unwrap();
        let note = |name: &str| Seen { name: name.into(), title: name.into(), ..Seen::default() };
        let notes = vec![
            // Edited today at 09:10: its file's time is that day's.
            Seen { updated: Some("2026-12-02".into()), written: Some(at("2026-12-02 09:10")), ..note("Edited") },
            // Changed on 30 Nov; its file written again by a sync today: the day counts, not the file.
            Seen { updated: Some("2026-11-30".into()), written: Some(at("2026-12-02 11:00")), ..note("Synced") },
            Seen { updated: Some("2026-11-20".into()), comment: Some("2026-12-01 21:46".into()), ..note("Commented") },
            Seen { updated: Some("2026-11-20".into()), log: Some("2026-12-01".into()), ..note("Kept") },
            Seen { updated: Some("2026-10-01".into()), ..note("Proposed") },
            note("Nothing"),
        ];
        let mut p = Proposals::default();
        p.add(row("2026-12-01.md#07:56", "Proposed", "2026-12-02 00:05"));
        p.add(row("2026-12-01.md#10:07", "Proposed", "2026-12-02 00:05"));
        let list = recent(notes.clone(), &p, "2026-11-18");
        assert_eq!(
            list.iter().map(|r| (r.name.as_str(), r.why, r.at.as_str())).collect::<Vec<_>>(),
            [
                ("Edited", Why::Changed, "2026-12-02 09:10"),
                ("Proposed", Why::Check, "2026-12-02 00:05"),
                ("Commented", Why::Comment, "2026-12-01 21:46"),
                ("Kept", Why::Log, "2026-12-01 00:00"),
                ("Synced", Why::Changed, "2026-11-30 00:00"),
            ]
        );
        // The latest thread first.
        assert_eq!(list[1].proposals.iter().map(|r| r.thread.as_str()).collect::<Vec<_>>(), ["2026-12-01.md#10:07", "2026-12-01.md#07:56"]);
        // Only what changed lately: a note last changed before then is out, but not one with proposals to check.
        let lately: Vec<String> = recent(notes, &p, "2026-12-01").into_iter().map(|r| r.name).collect();
        assert_eq!(lately, ["Edited", "Proposed", "Commented", "Kept"]);
        let mut old = Proposals::default();
        old.add(row("2026-10-02.md#07:56", "Proposed", "2026-10-03 00:05"));
        let note = |name: &str| Seen { name: name.into(), title: name.into(), updated: Some("2026-10-01".into()), ..Seen::default() };
        assert_eq!(recent(vec![note("Proposed"), note("Stale")], &old, "2026-12-01").into_iter().map(|r| r.name).collect::<Vec<_>>(), ["Proposed"]);
    }

    #[test]
    fn the_working_set_is_the_notes_touched_lately_the_latest_hundred() {
        let note = |name: &str, updated: &str| Seen { name: name.into(), title: name.into(), updated: Some(updated.into()), ..Seen::default() };
        let notes = vec![
            note("Edited", "2026-11-20"),
            note("Archive", "2025-07-22"),
            // Old, but commented in, or a log put in its New, since.
            Seen { comment: Some("2026-11-30 21:46".into()), ..note("Commented", "2025-07-22") },
            Seen { log: Some("2026-12-01".into()), ..note("Kept", "2025-07-22") },
            Seen { name: "Undated".into(), title: "Undated".into(), ..Seen::default() },
        ];
        assert_eq!(working_set(notes, "2026-11-02"), ["Kept", "Commented", "Edited"]);
        // More than a hundred touched in the days: the hundred touched last.
        let many: Vec<Seen> = (0..130).map(|n| note(&format!("Note {n:03}"), &format!("2026-11-{:02}", 2 + n % 28))).collect();
        let set = working_set(many, "2026-11-02");
        assert_eq!(set.len(), WORKING_MOST);
        assert!(set.contains(&"Note 027".to_owned()) && !set.contains(&"Note 000".to_owned()), "{set:?}");
    }

    #[test]
    fn the_last_comment_is_read_from_the_markers() {
        let threads = "<!-- entry 2026-11-23 21:44 done -->\nq\n<!-- reply 2026-11-24 08:02 by a1 \"Ada\" -->\nanswer\n<!-- reply 2026-11-23 21:49 done -->\nmore\n<!-- reply soon -->\n";
        assert_eq!(last_comment(threads).as_deref(), Some("2026-11-24 08:02"));
        assert_eq!(last_comment("no markers"), None);
    }
}
