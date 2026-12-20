//! The earlier-days guide's tools: one day's file, and which days were
//! written between two dates. Read only, through the journal's store; a
//! day's file is named from a parsed date alone, so no input reaches a path.

use std::{fs, io};

use chrono::NaiveDate;
use serde_json::{Value, json};
use todayd_core::{daylog::DayLog, journal};

use super::{Lands, Bounds, Checked, Tool, day, day_words, fields, last_of, object};
use crate::server::PodJournal;

/// The most of one day `read_day` returns; a longer day loses its start.
const MAX_DAY: usize = 200_000;
/// The most days `list_days` lists, the latest of them.
const MAX_DAYS: usize = 120;

fn read(journal: &PodJournal, date: NaiveDate) -> io::Result<Option<String>> {
    let name = format!("{}.md", date.format("%Y-%m-%d"));
    Ok(journal.store.read(&name)?.map(|(bytes, _)| String::from_utf8_lossy(&bytes).into_owned()))
}

pub struct ReadDay;

#[derive(Debug, PartialEq, Eq)]
pub struct DayCall {
    pub date: NaiveDate,
    today: NaiveDate,
}

impl Tool for ReadDay {
    fn name(&self) -> &'static str {
        "read_day"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads one day of my journal, today or an earlier one, as its markdown file: its sections, entries and threads. Read only."
    }

    fn input(&self) -> Value {
        object(json!({ "date": { "type": "string", "description": "The day, as YYYY-MM-DD; today or earlier." } }), &["date"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let date = day(fields(input, &["date"], self.name())?, "date", bounds.today)?.ok_or("read_day takes a date, as YYYY-MM-DD")?;
        Ok(Box::new(DayCall { date, today: bounds.today }))
    }
}

impl Checked for DayCall {
    fn label(&self) -> String {
        format!("read {}", day_words(self.date, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        Ok(match read(journal, self.date)? {
            Some(text) => last_of(&text, MAX_DAY),
            None => format!("Nothing was written on {}.", self.date.format("%Y-%m-%d")),
        })
    }
}

pub struct ListDays;

#[derive(Debug, PartialEq, Eq)]
pub struct ListCall {
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
}

impl Tool for ListDays {
    fn name(&self) -> &'static str {
        "list_days"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Lists the days I wrote between two dates, latest first, each with its subtitle (when it has one) and the start of its first entry. Read only."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "from": { "type": "string", "description": "The first day, as YYYY-MM-DD." },
                "to": { "type": "string", "description": "The last day, as YYYY-MM-DD; today or earlier." },
            }),
            &["from", "to"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["from", "to"], self.name())?;
        // A stretch reaching past today is cut at today, not refused.
        let to = day(fields, "to", NaiveDate::MAX)?.ok_or("list_days takes from and to, as YYYY-MM-DD")?.min(bounds.today);
        let from = day(fields, "from", NaiveDate::MAX)?.ok_or("list_days takes from and to, as YYYY-MM-DD")?;
        if from > to {
            return Err("from comes after to, or after today".into());
        }
        Ok(Box::new(ListCall { from, to, today: bounds.today }))
    }
}

impl Checked for ListCall {
    fn label(&self) -> String {
        format!("looked at {} to {}", day_words(self.from, self.today), day_words(self.to, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let mut dates: Vec<NaiveDate> = fs::read_dir(journal.journal.root())?
            .filter_map(|item| {
                let item = item.ok()?;
                let date = journal::parse_date(item.file_name().to_str()?.strip_suffix(".md")?).ok()?;
                item.file_type().ok()?.is_file().then_some(date)
            })
            .filter(|d| (self.from..=self.to).contains(d))
            .collect();
        if dates.is_empty() {
            return Ok("No days were written then.".into());
        }
        dates.sort_unstable_by(|a, b| b.cmp(a));
        let more = dates.len().saturating_sub(MAX_DAYS);
        let mut list = String::new();
        for date in dates.into_iter().take(MAX_DAYS) {
            let log = DayLog::parse(&read(journal, date)?.unwrap_or_default());
            // The summary says the day best; the first line where it has none.
            let (subtitle, summary) = (journal::subtitle(&log), journal::summary(&log));
            let about = if summary.is_empty() { journal::preview(&log) } else { summary };
            list.push_str(&date.format("%Y-%m-%d %a").to_string());
            for part in [subtitle, about].iter().filter(|p| !p.is_empty()) {
                list.push_str(" | ");
                list.push_str(part);
            }
            list.push('\n');
        }
        if more > 0 {
            list.push_str(&format!("({more} earlier days left out: ask for a shorter stretch)\n"));
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{check, tests::bounds};
    use super::*;

    #[test]
    fn only_days_up_to_today() {
        let b = bounds(&["earlier-days"]);
        let day = |date: &str| check("read_day", &json!({ "date": date }), &b).map(|c| c.label());
        assert_eq!(day("2026-11-04"), Ok("read yesterday".into()));
        assert_eq!(day("2026-11-05"), Ok("read today".into()));
        for refused in ["2026-11-06", "../agent/secrets", "2026-11-04.md", "2026-11-4", "2026-11-04/../../x", ""] {
            assert!(day(refused).is_err(), "{refused}");
        }
        assert!(check("read_day", &json!({ "date": "2026-11-04", "path": "/etc/passwd" }), &b).is_err());
        assert!(check("read_day", &json!("2026-11-04"), &b).is_err());
    }

    #[test]
    fn a_stretch_of_days_ends_today_at_the_latest() {
        let b = bounds(&["earlier-days"]);
        let list = |from: &str, to: &str| check("list_days", &json!({ "from": from, "to": to }), &b).map(|c| c.label());
        assert_eq!(list("2026-10-01", "2026-12-31"), Ok("looked at Thu, Oct 1 to today".into()));
        assert!(list("2026-11-06", "2026-11-30").is_err());
        assert!(list("2026-10-05", "2026-10-01").is_err());
        assert!(list("2026-10-01", "../x").is_err());
        assert!(check("list_days", &json!({ "from": "2026-10-01" }), &b).is_err());
    }
}
