//! The days beyond one day's file: which days were written between two
//! dates, and a past day's addendum, the one thread at its end that stays
//! open (epic `done/past-days.md`, PD-5), written, changed or deleted.
//!
//! As the pod's agent's tools do (`pod/src/agent/tools/days.rs`,
//! `addendum.rs`): the list reads, and an addendum is written at once, not
//! as a suggestion, when I ask for one. A day's file is named from a
//! parsed date alone, so no input reaches a path.

use chrono::{NaiveDate, NaiveDateTime};
use todayd_core::{
    daylog,
    journal::{self, Journal},
};

/// The most days `list` lists, the latest of them.
const MAX_DAYS: usize = 120;

/// Tries at a write, as `post::TRIES`.
const TRIES: usize = 5;

/// The date an argument gives, `name` in what is said.
fn date(name: &str, given: &str) -> Result<NaiveDate, String> {
    journal::parse_date(given.trim()).map_err(|_| format!("`{name}` is a date, as YYYY-MM-DD; {} isn't one.", given.trim()))
}

/// The days written from `from` to `to`, latest first, a line each: its
/// date and weekday, its subtitle when it has one, and its summary or the
/// start of its first entry. A stretch reaching past `today` is cut there.
pub fn list(journal: &Journal, today: &str, from: &str, to: &str) -> Result<String, String> {
    let to = date("to", to)?.min(date("today", today)?);
    let from = date("from", from)?;
    if from > to {
        return Err("`from` comes after `to`, or after today.".into());
    }
    let days = journal.days_between(from, to).map_err(|e| e.message)?;
    if days.is_empty() {
        return Ok("No days were written then.".into());
    }
    let more = days.len().saturating_sub(MAX_DAYS);
    let mut list = String::new();
    for day in days.iter().take(MAX_DAYS) {
        // A day that can't be read is listed by its date alone.
        let text = journal.read_day(day).map(|file| file.content).unwrap_or_default();
        list.push_str(&journal::day_line(date("day", day)?, &text));
        list.push('\n');
    }
    if more > 0 {
        list.push_str(&format!("({more} earlier days left out: ask for a shorter stretch)\n"));
    }
    Ok(list)
}

/// The day before `today` that `day` names: an addendum is for a past day.
fn past(today: &str, day: &str) -> Result<String, String> {
    let day = date("day", day)?.format("%Y-%m-%d").to_string();
    if day.as_str() >= today {
        return Err("An addendum is for a day before today; today's log is still open.".into());
    }
    Ok(day)
}

/// Writes the addendum of the past day `day`: started at `now` with `by`
/// in its marker if the day has none, else its text replaced, its replies
/// staying; and says so. A day nothing was written on gets none.
pub fn set_addendum(journal: &Journal, today: &str, now: NaiveDateTime, day: &str, text: &str, by: &str) -> Result<String, String> {
    let day = past(today, day)?;
    let body = text.trim();
    if body.is_empty() {
        return Err("`text` is the addendum's text.".into());
    }
    if body.lines().any(daylog::is_marker) || body.contains("<!-- reply") {
        return Err("The text can't hold an entry's or reply's marker line.".into());
    }
    let (body, links) = crate::post::links_right(journal, "", body, None);
    // Always dated in the day's file: it is written on a later day.
    let now = now.format("%Y-%m-%d %H:%M").to_string();
    Ok(match change(journal, &day, |text| daylog::with_addendum(text, &body, &now, Some(by)))? {
        None => format!("Nothing was written on {day}, so it has no log to add an addendum to."),
        Some(false) => format!("{day}'s addendum already says that."),
        Some(true) => format!("{day}'s addendum is written ([{day}]({day}.md)).{links}"),
    })
}

/// Deletes the addendum of the past day `day`, its whole thread, and says so.
pub fn delete_addendum(journal: &Journal, today: &str, day: &str) -> Result<String, String> {
    let day = past(today, day)?;
    Ok(match change(journal, &day, daylog::without_addendum)? {
        None | Some(false) => format!("{day} has no addendum."),
        Some(true) => format!("{day}'s addendum is deleted."),
    })
}

/// Writes `day`'s file as `change` makes it from what it is now, again if
/// it changed meanwhile; `None` if the day has no file, `Some(false)` if
/// `change` had nothing to do.
fn change(journal: &Journal, day: &str, change: impl Fn(&str) -> Option<String>) -> Result<Option<bool>, String> {
    for _ in 0..TRIES {
        let file = journal.read_day(day).map_err(|e| e.message)?;
        if file.mtime.is_none() {
            return Ok(None);
        }
        let Some(after) = change(&file.content) else { return Ok(Some(false)) };
        match journal.write_day(day, &after, file.mtime, false) {
            Ok(_) => return Ok(Some(true)),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e.message),
        }
    }
    Err(format!("{day} kept changing on disk; nothing was written."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TODAY: &str = "2026-11-18";

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("2026-11-15.md"), "<!-- subtitle A slow Sunday -->\n\n<!-- entry 09:10 -->\nStandup notes.\n").unwrap();
        fs::write(dir.path().join("2026-11-16.md"), "<!-- entry 08:00 -->\nPlanted the tomatoes.\nWatered them.\n").unwrap();
        fs::write(dir.path().join("2026-11-18.md"), "<!-- entry 07:30 -->\nToday so far.\n").unwrap();
        fs::write(dir.path().join("notes.md"), "Not a day.\n").unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn at(time: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M").unwrap()
    }

    fn read(dir: &tempfile::TempDir, day: &str) -> String {
        fs::read_to_string(dir.path().join(format!("{day}.md"))).unwrap()
    }

    #[test]
    fn the_days_written_in_a_stretch_are_listed_latest_first() {
        let (_dir, journal) = journal();
        let subtitled = journal::day_line(NaiveDate::from_ymd_opt(2026, 11, 15).unwrap(), &journal.read_day("2026-11-15").unwrap().content);
        assert_eq!(subtitled, "2026-11-15 Sun | A slow Sunday | Standup notes.");
        assert_eq!(list(&journal, TODAY, "2026-11-01", "2026-11-17").unwrap(), format!("2026-11-16 Mon | Planted the tomatoes.\n{subtitled}\n"));
        // A stretch past today ends today.
        assert!(list(&journal, TODAY, "2026-11-16", "2026-12-31").unwrap().starts_with("2026-11-18 Wed | Today so far.\n2026-11-16 Mon"));
        assert_eq!(list(&journal, TODAY, "2026-10-01", "2026-10-31").unwrap(), "No days were written then.");
    }

    #[test]
    fn a_stretch_that_isnt_one_lists_nothing() {
        let (_dir, journal) = journal();
        assert!(list(&journal, TODAY, "2026-11-19", "2026-11-30").unwrap_err().contains("after today"));
        assert!(list(&journal, TODAY, "2026-11-10", "2026-11-01").unwrap_err().contains("comes after"));
        for refused in ["../x", "2026-11-4", "last week", ""] {
            assert!(list(&journal, TODAY, "2026-11-01", refused).unwrap_err().starts_with("`to` is a date"), "{refused}");
            assert!(list(&journal, TODAY, refused, "2026-11-17").unwrap_err().starts_with("`from` is a date"), "{refused}");
        }
    }

    #[test]
    fn a_long_stretch_lists_its_latest_days_and_says_how_many_it_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        for n in 0..(MAX_DAYS as u64 + 3) {
            fs::write(dir.path().join(format!("{}.md", (first + chrono::Days::new(n)).format("%Y-%m-%d"))), "<!-- entry 08:00 -->\nA day.\n").unwrap();
        }
        let listed = list(&Journal::open(dir.path()).unwrap(), TODAY, "2026-01-01", "2026-11-18").unwrap();
        assert_eq!(listed.lines().count(), MAX_DAYS + 1);
        assert!(listed.starts_with("2026-05-03 Sun | A day.\n") && listed.ends_with("(3 earlier days left out: ask for a shorter stretch)\n"), "{listed}");
    }

    #[test]
    fn an_addendum_is_started_then_its_text_replaced_and_the_rest_of_the_day_stays() {
        let (dir, journal) = journal();
        let before = read(&dir, "2026-11-16");
        let said = set_addendum(&journal, TODAY, at("2026-11-18 10:00"), "2026-11-16", " The frost took two of them. \n", "by a1 \"Otis\"").unwrap();
        assert_eq!(said, "2026-11-16's addendum is written ([2026-11-16](2026-11-16.md)).");
        assert_eq!(read(&dir, "2026-11-16"), format!("{before}<!-- entry 2026-11-18 10:00 addendum by a1 \"Otis\" -->\nThe frost took two of them.\n"));
        // A reply of mine under it stays when its text is replaced, and whose it is stays too.
        fs::write(dir.path().join("2026-11-16.md"), format!("{}<!-- reply 2026-11-18 10:05 -->\nAnd one more since.\n", read(&dir, "2026-11-16"))).unwrap();
        set_addendum(&journal, TODAY, at("2026-11-18 11:00"), "2026-11-16", "The frost took three of them.", "via claude").unwrap();
        assert_eq!(read(&dir, "2026-11-16"), format!("{before}<!-- entry 2026-11-18 10:00 edited 2026-11-18 11:00 addendum by a1 \"Otis\" -->\nThe frost took three of them.\n<!-- reply 2026-11-18 10:05 -->\nAnd one more since.\n"));
        assert_eq!(set_addendum(&journal, TODAY, at("2026-11-18 11:30"), "2026-11-16", "The frost took three of them.", "via claude").unwrap(), "2026-11-16's addendum already says that.");

        assert_eq!(delete_addendum(&journal, TODAY, "2026-11-16").unwrap(), "2026-11-16's addendum is deleted.");
        assert_eq!(read(&dir, "2026-11-16"), before);
        assert_eq!(delete_addendum(&journal, TODAY, "2026-11-16").unwrap(), "2026-11-16 has no addendum.");
    }

    #[test]
    fn an_addendum_is_for_a_past_day_with_a_log() {
        let (dir, journal) = journal();
        let now = at("2026-11-18 10:00");
        let set = |day: &str, text: &str| set_addendum(&journal, TODAY, now, day, text, "via claude");
        assert!(set(TODAY, "Today's still open").unwrap_err().contains("before today"));
        assert!(set("2026-11-19", "Not yet").unwrap_err().contains("before today"));
        assert!(set("2026-11-16", "  ").unwrap_err().contains("`text`"));
        assert!(set("2026-11-16", "x\n<!-- entry 10:00 -->\ny").unwrap_err().contains("marker"));
        assert!(set("2026-11-16", "x <!-- reply 10:00 --> y").unwrap_err().contains("marker"));
        assert!(set("../secrets", "x").unwrap_err().starts_with("`day` is a date"));
        assert_eq!(set("2026-11-14", "Looking back").unwrap(), "Nothing was written on 2026-11-14, so it has no log to add an addendum to.");
        assert!(delete_addendum(&journal, TODAY, TODAY).unwrap_err().contains("before today"));
        assert_eq!(delete_addendum(&journal, TODAY, "2026-11-14").unwrap(), "2026-11-14 has no addendum.");
        assert_eq!(delete_addendum(&journal, TODAY, "2026-11-15").unwrap(), "2026-11-15 has no addendum.");
        assert!(!dir.path().join("2026-11-14.md").exists());
        assert_eq!(read(&dir, "2026-11-16"), "<!-- entry 08:00 -->\nPlanted the tomatoes.\nWatered them.\n");
    }

    #[test]
    fn a_files_line_endings_are_kept_by_an_addendum() {
        let (dir, journal) = journal();
        fs::write(dir.path().join("2026-11-16.md"), "<!-- entry 08:00 -->\r\nPlanted.\r\n").unwrap();
        set_addendum(&journal, TODAY, at("2026-11-18 10:00"), "2026-11-16", "One.\nTwo.", "via claude").unwrap();
        assert_eq!(read(&dir, "2026-11-16"), "<!-- entry 08:00 -->\r\nPlanted.\r\n<!-- entry 2026-11-18 10:00 addendum via claude -->\r\nOne.\r\nTwo.\r\n");
    }
}
