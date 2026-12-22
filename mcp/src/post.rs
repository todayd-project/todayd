//! The two writes: a new entry at the end of a day, and a reply under one
//! of its entries. Both go through the core's writers for posts that bypass
//! the editor (`daylog::append_entry_by`, `append_reply_to`), so only text
//! is added and the rest of the file stays as it is. The app takes the
//! change in as any change on disk (docs/architecture.md, "Save logic").

use chrono::NaiveDateTime;
use todayd_core::{
    daylog::{self, DayLog},
    journal::Journal,
    requests,
};

/// The words in a post's marker: the header shows them, so I can tell a
/// post Claude wrote from one I typed. No `by`: it is my log, written
/// through Claude, not an agent's post.
pub const VIA: &str = "via claude";

/// Tries at a write: the app may save the same day between our read and
/// our write, which the file's mtime shows (`journal::write_text`).
const TRIES: usize = 5;

/// `text`, which a tool's caller wrote for a file in folder `dir` (`notes`,
/// or `` for a day), with its links to notes put right
/// (`links::with_notes_found`: `list_notes` gives a note's title, and a
/// link needs its file's name, which a rename leaves behind), and what to
/// tell the caller of it, to add to the result: each link as it is now, and
/// each that names no note, left as written. `before` is the text it
/// replaces, whose links stay.
pub fn links_right(journal: &Journal, dir: &str, text: &str, before: Option<&str>) -> (String, String) {
    let found = journal.note_links_found(dir, text, before);
    let mut said = String::new();
    for (was, now) in &found.fixed {
        said.push_str(&format!(" The link `{was}` was written as `{now}`: a link names a note's file, not its title."));
    }
    for target in &found.unknown {
        said.push_str(&format!(" The link `{target}` names no note, and was left as written."));
    }
    (found.text, said)
}

/// Which entry a reply goes under.
pub enum Target<'a> {
    /// The entry created at this time, as its header shows it (`14:30`).
    At(&'a str),
    /// The one entry whose thread has these words, in any case.
    Containing(&'a str),
}

/// Adds `body` to the day `date` as a new entry stamped `now`, and says
/// where it went.
pub fn add_entry(journal: &Journal, date: &str, now: NaiveDateTime, body: &str) -> Result<String, String> {
    let (body, links) = links_right(journal, "", &requests::reply_text(body), None);
    let created = stamp(date, now);
    change(journal, date, |text| {
        // The minute it gets: the next free one (`daylog::free_stamp`).
        let at = daylog::free_stamp(text, &created);
        let added = daylog::append_entry_by(text, &created, VIA, &body).ok_or("There is no text to add")?;
        Ok((format!("{text}{added}"), format!("Added to {date} at {at}.{links}")))
    })
}

/// Adds `body` as a reply stamped `now` under an entry of the day `date`,
/// after the thread's last post, and says where it went.
pub fn reply(journal: &Journal, date: &str, now: NaiveDateTime, target: &Target, body: &str) -> Result<String, String> {
    let (body, links) = links_right(journal, "", &requests::reply_text(body), None);
    let created = stamp(date, now);
    change(journal, date, |text| {
        let log = DayLog::parse(text);
        let i = find(&log, date, target)?;
        let next = daylog::append_reply_to(text, i, &created, VIA, &body).ok_or("There is no text to add")?;
        Ok((next, format!("Replied under the {} entry of {date}.{links}", log.entries[i].created)))
    })
}

/// The entry of `log` that `target` names, or why there isn't one. The
/// reasons name entries by their times only: none of the journal's text
/// goes back to the caller.
fn find(log: &DayLog, date: &str, target: &Target) -> Result<usize, String> {
    let times = |of: &[usize]| of.iter().map(|&i| log.entries[i].created.as_str()).collect::<Vec<_>>().join(", ");
    let all: Vec<usize> = (0..log.entries.len()).collect();
    if all.is_empty() {
        return Err(format!("{date} has no entries."));
    }
    let found: Vec<usize> = match target {
        // A time on another calendar date is written with its date
        // (`2026-10-18 01:30`); the time alone names it too.
        Target::At(time) => {
            let time = time.trim();
            let named = |created: &str| created == time || created.rsplit_once(' ').is_some_and(|(_, t)| t == time);
            // The last of that minute, as `daylog::append_reply` takes it.
            all.iter().copied().rfind(|&i| named(&log.entries[i].created)).into_iter().collect()
        }
        Target::Containing(words) => {
            let words = words.trim().to_lowercase();
            if words.is_empty() {
                return Err("`containing` is empty.".into());
            }
            all.iter().copied().filter(|&i| log.entries[i].text().to_lowercase().contains(&words)).collect()
        }
    };
    match (found.as_slice(), target) {
        ([i], _) => Ok(*i),
        ([], Target::At(time)) => Err(format!("{date} has no entry at {}. Its entries: {}.", time.trim(), times(&all))),
        ([], Target::Containing(_)) => Err(format!("No entry of {date} has that text. Its entries: {}.", times(&all))),
        (several, _) => Err(format!("{} entries of {date} have that text: {}. Name one by its time (`entry`).", several.len(), times(several))),
    }
}

/// Reads the day, applies `next` (the new text and what to report) and
/// writes it, again if the file changed in between.
fn change(journal: &Journal, date: &str, next: impl Fn(&str) -> Result<(String, String), String>) -> Result<String, String> {
    for _ in 0..TRIES {
        let note = journal.read_day(date).map_err(|e| e.message)?;
        let (text, done) = next(&note.content)?;
        match journal.write_day(date, &text, note.mtime, false) {
            Ok(_) => return Ok(done),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e.message),
        }
    }
    Err(format!("{date} kept changing on disk; nothing was added."))
}

/// `now` as a marker's time for the day `date`: `HH:MM`, with the calendar
/// date in front when it isn't `date` (after midnight and before the day
/// start, or a reply on an earlier day).
fn stamp(date: &str, now: NaiveDateTime) -> String {
    if now.date().format("%Y-%m-%d").to_string() == date {
        now.format("%H:%M").to_string()
    } else {
        now.format("%Y-%m-%d %H:%M").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const DAY: &str = "2026-11-15";

    fn at(time: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M").unwrap()
    }

    fn journal(day: Option<&str>) -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = day {
            fs::write(dir.path().join(format!("{DAY}.md")), text).unwrap();
        }
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn read(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(dir.path().join(format!("{DAY}.md"))).unwrap()
    }

    const LOG: &str = "# Sunday\n\n<!-- entry 09:10 -->\nStandup notes.\n\n<!-- entry 14:32 -->\nThe migration is running.\n<!-- reply 14:40 -->\nHalf way.\n";

    #[test]
    fn an_entry_goes_at_the_end_and_nothing_else_changes() {
        let (dir, journal) = journal(Some(LOG));
        let said = add_entry(&journal, DAY, at("2026-11-15 15:05"), "Migration done.\nThe rebuild took 40 minutes.\n").unwrap();
        assert_eq!(said, "Added to 2026-11-15 at 15:05.");
        assert_eq!(read(&dir), format!("{LOG}<!-- entry 15:05 via claude -->\nMigration done.\nThe rebuild took 40 minutes.\n"));
    }

    #[test]
    fn an_entry_starts_a_day_without_a_file() {
        let (dir, journal) = journal(None);
        add_entry(&journal, DAY, at("2026-11-15 08:00"), "First.").unwrap();
        assert_eq!(read(&dir), "<!-- entry 08:00 via claude -->\nFirst.\n");
    }

    #[test]
    fn an_entry_takes_the_next_minute_when_its_own_is_taken() {
        let (dir, journal) = journal(Some(LOG));
        let said = add_entry(&journal, DAY, at("2026-11-15 14:32"), "Second of the minute.").unwrap();
        assert_eq!(said, "Added to 2026-11-15 at 14:33.");
        assert!(read(&dir).ends_with("<!-- entry 14:33 via claude -->\nSecond of the minute.\n"));
    }

    #[test]
    fn after_midnight_before_the_day_start_the_time_carries_its_date() {
        let (dir, journal) = journal(Some(LOG));
        add_entry(&journal, DAY, at("2026-11-16 01:30"), "Late.").unwrap();
        assert!(read(&dir).ends_with("<!-- entry 2026-11-16 01:30 via claude -->\nLate.\n"));
    }

    #[test]
    fn text_that_reads_as_a_marker_cannot_split_the_day() {
        let (dir, journal) = journal(Some(LOG));
        add_entry(&journal, DAY, at("2026-11-15 15:05"), "See:\n<!-- entry 10:00 -->\nnot an entry").unwrap();
        assert_eq!(DayLog::parse(&read(&dir)).entries.len(), 3);
    }

    #[test]
    fn blank_text_adds_nothing() {
        let (dir, journal) = journal(Some(LOG));
        assert!(add_entry(&journal, DAY, at("2026-11-15 15:05"), " \n").is_err());
        assert_eq!(read(&dir), LOG);
    }

    #[test]
    fn a_reply_goes_after_its_threads_last_post() {
        let (dir, journal) = journal(Some(LOG));
        let said = reply(&journal, DAY, at("2026-11-15 15:05"), &Target::At("09:10"), "Sent to the team.").unwrap();
        assert_eq!(said, "Replied under the 09:10 entry of 2026-11-15.");
        assert_eq!(read(&dir), LOG.replace("Standup notes.\n", "Standup notes.\n<!-- reply 15:05 via claude -->\nSent to the team.\n"));

        reply(&journal, DAY, at("2026-11-15 15:06"), &Target::At("14:32"), "Done.").unwrap();
        assert!(read(&dir).ends_with("Half way.\n<!-- reply 15:06 via claude -->\nDone.\n"));
    }

    #[test]
    fn a_reply_finds_its_entry_by_words_of_the_thread() {
        let (dir, journal) = journal(Some(LOG));
        reply(&journal, DAY, at("2026-11-15 15:05"), &Target::Containing("MIGRATION"), "Done.").unwrap();
        assert!(read(&dir).ends_with("Half way.\n<!-- reply 15:05 via claude -->\nDone.\n"));
        // A reply's words name its thread too.
        reply(&journal, DAY, at("2026-11-15 15:06"), &Target::Containing("half way"), "Now whole.").unwrap();
        assert!(read(&dir).ends_with("<!-- reply 15:06 via claude -->\nNow whole.\n"));
    }

    #[test]
    fn a_reply_on_an_earlier_day_carries_its_date() {
        let (dir, journal) = journal(Some(LOG));
        reply(&journal, DAY, at("2026-11-17 10:00"), &Target::At("14:32"), "Looking back.").unwrap();
        assert!(read(&dir).ends_with("<!-- reply 2026-11-17 10:00 via claude -->\nLooking back.\n"));
    }

    #[test]
    fn an_entry_dated_on_another_day_is_named_by_its_time_alone() {
        let (dir, journal) = journal(Some("<!-- entry 2026-11-16 01:30 -->\nLate.\n"));
        reply(&journal, DAY, at("2026-11-16 09:00"), &Target::At("01:30"), "Morning.").unwrap();
        assert!(read(&dir).ends_with("Late.\n<!-- reply 2026-11-16 09:00 via claude -->\nMorning.\n"));
    }

    #[test]
    fn a_reply_without_its_entry_says_which_times_there_are_and_writes_nothing() {
        let (dir, journal) = journal(Some(LOG));
        let now = at("2026-11-15 15:05");
        assert_eq!(reply(&journal, DAY, now, &Target::At("10:00"), "x").unwrap_err(), "2026-11-15 has no entry at 10:00. Its entries: 09:10, 14:32.");
        assert_eq!(reply(&journal, DAY, now, &Target::Containing("budget"), "x").unwrap_err(), "No entry of 2026-11-15 has that text. Its entries: 09:10, 14:32.");
        assert_eq!(reply(&journal, DAY, now, &Target::Containing("n"), "x").unwrap_err(), "2 entries of 2026-11-15 have that text: 09:10, 14:32. Name one by its time (`entry`).");
        assert_eq!(reply(&journal, "2026-11-14", now, &Target::At("10:00"), "x").unwrap_err(), "2026-11-14 has no entries.");
        assert!(reply(&journal, "yesterday", now, &Target::At("10:00"), "x").is_err());
        assert_eq!(read(&dir), LOG);
        assert!(!dir.path().join("2026-11-14.md").exists());
    }

    #[test]
    fn a_files_line_endings_are_kept() {
        let (dir, journal) = journal(Some("<!-- entry 09:10 -->\r\nOne.\r\n"));
        add_entry(&journal, DAY, at("2026-11-15 15:05"), "Two.\nThree.").unwrap();
        reply(&journal, DAY, at("2026-11-15 15:06"), &Target::At("09:10"), "Under one.").unwrap();
        assert_eq!(read(&dir), "<!-- entry 09:10 -->\r\nOne.\r\n<!-- reply 15:06 via claude -->\r\nUnder one.\r\n<!-- entry 15:05 via claude -->\r\nTwo.\r\nThree.\r\n");
    }
}
