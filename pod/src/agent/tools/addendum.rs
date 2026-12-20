//! The addendum guide's tools (epic `done/past-days.md`, PD-5): a past day's
//! addendum, one more thread at its end marked `addendum`, started,
//! changed or deleted when I ask in a thread on today or under a note.
//!
//! Like `set_subtitle`, they write the day at once, not as suggestions, an
//! addendum of mine included (the developer, 2026-11-10). The agent doesn't
//! answer in an addendum's thread: its trigger words ask nothing there
//! (`requests::unanswered` skips it). No undo: a workflow doesn't plan them.

use std::io;

use chrono::{Local, NaiveDate};
use serde_json::{Value, json};
use todayd_core::daylog::{self, ADDENDUM, DayLog};

use super::{Bounds, Checked, Lands, Tool, day, day_words, fields, object, text};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes it, for the store's log.
const WRITER: &str = "agent";

pub struct SetAddendum;
pub struct DeleteAddendum;

#[derive(Debug, PartialEq, Eq)]
pub struct SetCall {
    date: NaiveDate,
    today: NaiveDate,
    text: String,
    /// `by a1 "Iris"`, for an addendum it starts.
    by: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DeleteCall {
    date: NaiveDate,
    today: NaiveDate,
}

/// The day before today the call names: an addendum is for a past day.
fn past_day(input: &Value, allowed: &[&str], tool: &str, bounds: &Bounds) -> Result<NaiveDate, String> {
    let fields = fields(input, allowed, tool)?;
    let date = day(fields, "date", bounds.today)?.ok_or_else(|| format!("{tool} takes a date, as YYYY-MM-DD"))?;
    if date >= bounds.today {
        return Err("An addendum is for a day before today; today's log is still open".into());
    }
    Ok(date)
}

impl Tool for SetAddendum {
    fn name(&self) -> &'static str {
        "set_addendum"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Writes a past day's addendum: a note looking back on the whole day, the one thread at its end that stays open. Starts it in your name if the day has none, or replaces its text (its replies stay). A day before today."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "date": { "type": "string", "description": "The day, as YYYY-MM-DD; before today." },
                "text": { "type": "string", "description": "The addendum's text, in markdown: its whole text, in place of what it had." },
            }),
            &["date", "text"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let date = past_day(input, &["date", "text"], self.name(), bounds)?;
        let body = text(fields(input, &["date", "text"], self.name())?, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("text is the addendum's text")?;
        if body.lines().any(daylog::is_marker) || body.contains("<!-- reply") {
            return Err("The text can't hold an entry's or reply's marker line".into());
        }
        Ok(Box::new(SetCall { date, today: bounds.today, text: body.to_owned(), by: bounds.author.clone() }))
    }
}

impl Tool for DeleteAddendum {
    fn name(&self) -> &'static str {
        "delete_addendum"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Deletes a past day's addendum, its whole thread with my replies in it. Only when I ask for it to go."
    }

    fn input(&self) -> Value {
        object(json!({ "date": { "type": "string", "description": "The day, as YYYY-MM-DD; before today." } }), &["date"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let date = past_day(input, &["date"], self.name(), bounds)?;
        Ok(Box::new(DeleteCall { date, today: bounds.today }))
    }
}

/// Now as a marker stamp in `date`'s file: always dated, as it is a later day.
fn stamp_now() -> String {
    Local::now().naive_local().format("%Y-%m-%d %H:%M").to_string()
}

/// `text` with its addendum's own text set to `body`, stamped `edited` at
/// `now`, or a new addendum at its end by `by` created at `now`; `None` if
/// it says so already.
pub fn with_addendum(text: &str, body: &str, now: &str, by: Option<&str>) -> Option<String> {
    let log = DayLog::parse(text);
    let Some(i) = log.entries.iter().rposition(|e| e.is_addendum()) else {
        let rest = match by {
            Some(by) => format!("{ADDENDUM} {by}"),
            None => ADDENDUM.to_owned(),
        };
        return daylog::append_entry_by(text, now, &rest, body).map(|added| format!("{text}{added}"));
    };
    let changed = daylog::with_post_body(text, i, 0, body)?;
    let mut log = DayLog::parse(&changed);
    let entry = &mut log.entries[i];
    let eol = if entry.marker.ends_with("\r\n") { "\r\n" } else { "\n" };
    entry.marker = format!("{}{eol}", daylog::marker_line(&entry.created, Some(now), &entry.rest));
    Some(log.to_text())
}

/// `text` without its addendum's thread; `None` if it has none.
pub fn without_addendum(text: &str) -> Option<String> {
    let mut log = DayLog::parse(text);
    let i = log.entries.iter().rposition(|e| e.is_addendum())?;
    log.entries.remove(i);
    Some(log.to_text())
}

/// Writes `date`'s file as `change` makes it from what it is now, retrying
/// when it changed meanwhile; `Ok(None)` if there is no day, `Ok(Some(false))`
/// if `change` had nothing to do.
fn change_day(journal: &PodJournal, date: NaiveDate, change: impl Fn(&str) -> Option<String>) -> io::Result<Option<bool>> {
    let path = format!("{}.md", date.format("%Y-%m-%d"));
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(None) };
        let text = String::from_utf8_lossy(&bytes);
        let Some(after) = change(&text) else { return Ok(Some(false)) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(Some(true)),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

impl Checked for SetCall {
    fn label(&self) -> String {
        format!("wrote the addendum of {}", day_words(self.date, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let now = stamp_now();
        let day = self.date.format("%Y-%m-%d");
        Ok(match change_day(journal, self.date, |text| with_addendum(text, &self.text, &now, self.by.as_deref()))? {
            None => format!("Nothing was written on {day}, so it has no log to add an addendum to."),
            Some(false) => format!("{day}'s addendum already says that."),
            Some(true) => format!("{day}'s addendum is written ([{day}]({day}.md))."),
        })
    }
}

impl Checked for DeleteCall {
    fn label(&self) -> String {
        format!("deleted the addendum of {}", day_words(self.date, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let day = self.date.format("%Y-%m-%d");
        Ok(match change_day(journal, self.date, without_addendum)? {
            None | Some(false) => format!("{day} has no addendum."),
            Some(true) => format!("{day}'s addendum is deleted."),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    const DAY: &str = "<!-- entry 09:00 -->\nthat day\n";

    #[test]
    fn only_a_day_before_today() {
        let b = bounds(&["addendum"]);
        let set = |date: &str, text: &str| SetAddendum.check(&json!({ "date": date, "text": text }), &b).map(|c| c.label());
        assert_eq!(set("2026-11-04", "Looking back").unwrap(), "wrote the addendum of yesterday");
        assert!(set("2026-11-05", "Today's still open").is_err());
        assert!(set("2026-11-06", "Not yet").is_err());
        assert!(set("2026-11-04", "  ").is_err());
        assert!(set("2026-11-04", "x\n<!-- entry 10:00 -->\ny").is_err());
        assert!(set("../secrets", "x").is_err());
        let delete = |date: &str| DeleteAddendum.check(&json!({ "date": date }), &b).map(|c| c.label());
        assert_eq!(delete("2026-11-04").unwrap(), "deleted the addendum of yesterday");
        assert!(delete("2026-11-05").is_err());
    }

    #[test]
    fn starts_one_in_its_name_then_changes_its_text_keeping_the_replies() {
        let started = with_addendum(DAY, "Looking back", "2026-11-05 08:00", Some("by a1 \"Iris\"")).unwrap();
        assert_eq!(started, "<!-- entry 09:00 -->\nthat day\n<!-- entry 2026-11-05 08:00 addendum by a1 \"Iris\" -->\nLooking back\n");
        let replied = format!("{started}<!-- reply 2026-11-05 08:10 -->\nmine\n");
        let changed = with_addendum(&replied, "Looking back, again", "2026-11-05 09:00", Some("by a1 \"Iris\"")).unwrap();
        assert_eq!(changed, "<!-- entry 09:00 -->\nthat day\n<!-- entry 2026-11-05 08:00 edited 2026-11-05 09:00 addendum by a1 \"Iris\" -->\nLooking back, again\n<!-- reply 2026-11-05 08:10 -->\nmine\n");
        assert!(with_addendum(&changed, "Looking back, again", "2026-11-05 10:00", None).is_none());
        assert!(DayLog::parse(&changed).addendum().is_some());
    }

    #[test]
    fn deleting_takes_the_whole_thread() {
        let text = format!("{DAY}<!-- entry 2026-11-05 08:00 addendum -->\nLooking back\n<!-- reply 2026-11-05 08:10 -->\nmine\n");
        assert_eq!(without_addendum(&text).unwrap(), DAY);
        assert!(without_addendum(DAY).is_none());
    }
}
