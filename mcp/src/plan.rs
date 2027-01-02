//! My week's plan, for a local journal's agent (docs/areas/plan.md): the
//! pod's agent's three tools, by the same names and with the same inputs.
//! `read_week_plan` reads a week's plan; `add_to_week_plan` adds a line to
//! one of its lists; `change_week_plan` ticks or unticks a line, gives it
//! new words, moves it to another list or deletes it, found by its text,
//! copied exactly.
//!
//! They write at once, as I would by typing on the plan's page: a plan is
//! a list of what is to come, not my writing being changed. They reach
//! only `plans/<a week's first day>.md`, a path made from a date; and a
//! day of that week, whose section that shows its list is given the
//! changed list by the journal (`Journal::write_plan`), as when I change
//! the plan in the app.

use std::cell::RefCell;

use chrono::NaiveDate;
use serde_json::Value;
use todayd_core::{
    journal::Journal,
    plans::{self, ItemChange},
};

/// The most a line of the plan may have.
const MAX_TEXT: usize = 300;

/// One list of a plan: a day's, or the own list of the week a day is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Day(NaiveDate),
    Week(NaiveDate),
}

fn ymd(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// A date argument, written `YYYY-MM-DD`; `None` when not given.
fn date(args: &Value, key: &str) -> Result<Option<NaiveDate>, String> {
    let Some(value) = args.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let d = value.as_str().map(str::trim).ok_or_else(|| format!("{key} is a date, as YYYY-MM-DD"))?;
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().filter(|parsed| ymd(*parsed) == d).map(Some).ok_or_else(|| format!("{d} isn't a date as YYYY-MM-DD"))
}

/// The list the arguments `day` and `week` name: a day's list, the own
/// list of the week a date is in, or with neither this week's own list
/// (where a line moves to: none).
fn list(args: &Value, day: &str, week: &str, today: NaiveDate) -> Result<Option<List>, String> {
    match (date(args, day)?, date(args, week)?) {
        (Some(_), Some(_)) => Err(format!("Give {day} for a day's list or {week} for a week's own list, not both")),
        (Some(d), None) => Ok(Some(List::Day(d))),
        (None, Some(w)) => Ok(Some(List::Week(w))),
        (None, None) => Ok((day == "day").then_some(List::Week(today))),
    }
}

/// The `text` argument: a line of the plan, on one line.
fn words(args: &Value) -> Result<Option<String>, String> {
    let Some(value) = args.get("text").filter(|v| !v.is_null()) else { return Ok(None) };
    let t = value.as_str().ok_or("text is what to plan")?.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Give what to plan, as text".into());
    }
    if t.len() > MAX_TEXT {
        return Err(format!("At most {MAX_TEXT} bytes, please: a line, not a note"));
    }
    Ok(Some(t))
}

/// The first day of the week `date` is in, by the journal's week start: its plan's name.
fn week_of(journal: &Journal, date: NaiveDate) -> Result<String, String> {
    journal.plan_week(&ymd(date)).map_err(|e| e.message)
}

impl List {
    /// Its week's plan and its section's id there.
    fn place(self, journal: &Journal) -> Result<(String, String), String> {
        Ok(match self {
            List::Day(day) => (week_of(journal, day)?, ymd(day)),
            List::Week(day) => (week_of(journal, day)?, plans::WEEK.to_owned()),
        })
    }

    /// In words for the answer: `Mon, Dec 28`, `the week of Dec 27 – Jan 2`.
    fn in_words(self, journal: &Journal) -> Result<String, String> {
        Ok(match self {
            List::Day(day) => day.format("%a, %b %-d").to_string(),
            List::Week(day) => format!("the week of {}", plans::title(first(&week_of(journal, day)?)?)),
        })
    }
}

fn first(week: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(week, "%Y-%m-%d").map_err(|e| e.to_string())
}

/// Changes the plan of `week` by `change` (its text in, the new text out,
/// or why not), through the journal: read and written again if it moved
/// meanwhile, and the day's section given the changed list.
fn update(journal: &Journal, week: &str, change: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let why = RefCell::new(None);
    let done = journal.change_plan(week, |plan| change(plan).map_err(|e| *why.borrow_mut() = Some(e)).ok());
    match (done, why.into_inner()) {
        (_, Some(why)) => Err(why),
        (Ok(_), None) => Ok(()),
        (Err(e), None) => Err(e.message),
    }
}

/// `read_week_plan`: the plan of the week `date` is in, this week's without one.
pub fn read(journal: &Journal, args: &Value, today: NaiveDate) -> Result<String, String> {
    let week = week_of(journal, date(args, "date")?.unwrap_or(today))?;
    let plan = journal.read_plan(&week).map_err(|e| e.message)?;
    Ok(plans::told(&plan.content, first(&week)?, &ymd(today)))
}

/// `add_to_week_plan`: a line, with its box, at the end of a list.
pub fn add(journal: &Journal, args: &Value, today: NaiveDate) -> Result<String, String> {
    let list = list(args, "day", "week", today)?.expect("this week's, with neither");
    let text = words(args)?.ok_or("Give what to plan, as text")?;
    let (week, id) = list.place(journal)?;
    let line = format!("- [ ] {text}");
    update(journal, &week, |plan| {
        if plans::block(plan, &id).is_some_and(|list| list.lines().any(|l| l.trim() == line)) {
            return Err("That line is in the list already".into());
        }
        plans::with_line(plan, &id, &line).ok_or_else(|| "The plan has no such day".into())
    })?;
    Ok(format!("Added to {}: {text}.", list.in_words(journal)?))
}

/// `change_week_plan`: one change to one line, found by its text.
pub fn change(journal: &Journal, args: &Value, today: NaiveDate) -> Result<String, String> {
    let line = args.get("line").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty() && !plans::is_blank(l) && !l.contains('\n')).ok_or("change_week_plan takes the line, as `- [ ] Call the plumber`, copied from read_week_plan")?;
    let from = list(args, "day", "week", today)?.expect("this week's, with neither");
    let to = list(args, "to_day", "to_week", today)?;
    let done = args.get("done").and_then(Value::as_bool);
    let delete = args.get("delete").and_then(Value::as_bool).unwrap_or(false);
    let (week, id) = from.place(journal)?;
    let item = |change: ItemChange| update(journal, &week, |plan| plans::with_item(plan, &id, line, &change));
    match (delete, done, words(args)?, to) {
        (true, None, None, None) => item(ItemChange::Delete)?,
        (false, Some(done), None, None) => item(ItemChange::Done(done))?,
        (false, None, Some(words), None) => item(ItemChange::Words(words))?,
        (false, None, None, Some(to)) if to == from => return Err("It is in that list already".into()),
        (false, None, None, Some(to)) => {
            let (to_week, to_id) = to.place(journal)?;
            let moved = |plan: &str| plans::with_line(plan, &to_id, line).ok_or_else(|| "The plan has no such day".to_owned());
            if to_week == week {
                update(journal, &week, |plan| moved(&plans::with_item(plan, &id, line, &ItemChange::Delete)?))?;
            } else {
                // Into the other week's plan once it is known to be in this one, then out of this one: a
                // stop between the two leaves the line in both, never in neither.
                plans::with_item(&journal.read_plan(&week).map_err(|e| e.message)?.content, &id, line, &ItemChange::Delete)?;
                update(journal, &to_week, moved)?;
                item(ItemChange::Delete)?;
            }
            return Ok(format!("Done: now in {}.", to.in_words(journal)?));
        }
        (false, None, None, None) => return Err("Say what to change: done, text, to_day, to_week or delete".into()),
        _ => return Err("One change a call: done, or text, or a move, or delete".into()),
    }
    Ok("Done.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn day(d: &str) -> NaiveDate {
        NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn my_weeks_plan_is_read_added_to_and_changed() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        // A Sunday; the week starts on it, as a journal's does unless set.
        let today = day("2026-11-08");
        let week = journal.plan_week("2026-11-08").unwrap();
        let file = dir.path().join(format!("plans/{week}.md"));
        // Nothing planned: the plan reads all the same, and no file is made by reading.
        assert!(read(&journal, &json!({}), today).unwrap().starts_with("The plan of the week "));
        assert!(!file.exists());

        assert_eq!(add(&journal, &json!({ "text": "Call  the\nplumber", "day": "2026-11-09" }), today).unwrap(), "Added to Mon, Nov 9: Call the plumber.");
        assert!(add(&journal, &json!({ "text": "Book the dentist" }), today).unwrap().starts_with("Added to the week of "));
        assert_eq!(add(&journal, &json!({ "text": "Call the plumber", "day": "2026-11-09" }), today).unwrap_err(), "That line is in the list already");
        let plan = || fs::read_to_string(&file).unwrap();
        assert!(plans::block(&plan(), "2026-11-09").unwrap().contains("- [ ] Call the plumber") && plans::block(&plan(), plans::WEEK).unwrap().contains("- [ ] Book the dentist"), "{}", plan());
        assert!(read(&journal, &json!({ "date": "2026-11-10" }), today).unwrap().contains("- [ ] Call the plumber"));

        // Ticked, given new words, moved within the week, then to another week's own list, and taken out.
        let change = |args: Value| change(&journal, &args, today);
        assert_eq!(change(json!({ "line": "- [ ] Call the plumber", "day": "2026-11-09", "done": true })).unwrap(), "Done.");
        assert!(plans::block(&plan(), "2026-11-09").unwrap().contains("- [x] Call the plumber"));
        assert_eq!(change(json!({ "line": "- [ ] Book the dentist", "text": "Book the hygienist" })).unwrap(), "Done.");
        assert_eq!(change(json!({ "line": "- [ ] Book the hygienist", "to_day": "2026-11-12" })).unwrap(), "Done: now in Thu, Nov 12.");
        assert!(plans::block(&plan(), "2026-11-12").unwrap().contains("- [ ] Book the hygienist") && !plans::block(&plan(), plans::WEEK).unwrap().contains("hygienist"));
        assert!(change(json!({ "line": "- [ ] Book the hygienist", "day": "2026-11-12", "to_week": "2026-11-18" })).unwrap().starts_with("Done: now in the week of "));
        let next = fs::read_to_string(dir.path().join(format!("plans/{}.md", journal.plan_week("2026-11-18").unwrap()))).unwrap();
        assert!(plans::block(&next, plans::WEEK).unwrap().contains("- [ ] Book the hygienist") && !plan().contains("hygienist"));
        assert_eq!(change(json!({ "line": "- [x] Call the plumber", "day": "2026-11-09", "delete": true })).unwrap(), "Done.");
        assert!(!plan().contains("plumber"));

        // One change a call, to a line that is there, on a list named by a date.
        for refused in [
            json!({ "line": "- [ ] Not there", "done": true }),
            json!({ "line": "- [ ] x" }),
            json!({ "line": "- [ ] x", "done": true, "delete": true }),
            json!({ "line": "- [ ] x", "day": "2026-11-09", "to_day": "2026-11-09" }),
            json!({ "line": "- [ ] ", "delete": true }),
            json!({ "done": true }),
        ] {
            assert!(change(refused.clone()).is_err(), "{refused}");
        }
        for refused in [json!({ "text": "  " }), json!({ "day": "2026-11-09" }), json!({ "text": "x", "day": "Monday" }), json!({ "text": "x", "day": "../2026-11-09" }), json!({ "text": "x", "day": "2026-11-09", "week": "2026-11-09" })] {
            assert!(add(&journal, &refused, today).is_err(), "{refused}");
        }
    }
}
