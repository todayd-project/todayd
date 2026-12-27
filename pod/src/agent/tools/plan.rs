//! The plan guide's tools (docs/areas/plan.md): the agent reads and keeps
//! the week's plan, the markdown files in `plans/` (core `plans.rs`), one
//! per calendar week: the week's own list and a list for each of its days.
//! `read_week_plan` reads a week's plan; `add_to_week_plan` adds a line to one of its
//! lists; `change_week_plan` ticks or unticks a line, gives it new words, moves
//! it to another list or deletes it, found by its text, copied exactly.
//!
//! Like the reminders' tools, these write at once, through the store with
//! the plan's rev, as I would by typing on the plan's page: a plan is a
//! list of what is to come, not my writing being changed. They reach only
//! `plans/<a week's first day>.md`, a path made from a date; nothing else
//! of the journal but today, whose sections that show this week's plan
//! are given the changed list (`plans::into_day`), as the app does when I
//! change the plan there.

use std::{io, sync::Arc};

use chrono::{Local, NaiveDate};
use serde_json::{Map, Value, json};
use todayd_core::plans::{self, ItemChange};

use super::{Bounds, Checked, Lands, ThreadScope, Tool, fields, object, text};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes it, for the store's log.
const WRITER: &str = "agent";
/// The most a line of the plan may have.
const MAX_TEXT: usize = 300;

pub struct ReadPlan;
pub struct AddToPlan;
pub struct ChangePlan;

/// One list of a plan: a day's, or the own list of the week a day is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Day(NaiveDate),
    Week(NaiveDate),
}

#[derive(Debug)]
pub struct ReadCall {
    date: NaiveDate,
    today: NaiveDate,
}

#[derive(Debug)]
pub struct AddCall {
    thread: Option<Arc<ThreadScope>>,
    list: List,
    text: String,
    today: NaiveDate,
}

/// What `change_week_plan` does to the line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    Item(ItemChange),
    Move(List),
}

#[derive(Debug)]
pub struct ChangeCall {
    thread: Option<Arc<ThreadScope>>,
    list: List,
    line: String,
    change: Change,
    today: NaiveDate,
}

fn ymd(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// A date field, written `YYYY-MM-DD`; `None` when not given.
fn date(fields: &Map<String, Value>, key: &str) -> Result<Option<NaiveDate>, String> {
    let Some(value) = fields.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let d = value.as_str().map(str::trim).ok_or_else(|| format!("{key} is a date, as YYYY-MM-DD"))?;
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().filter(|parsed| ymd(*parsed) == d).map(Some).ok_or_else(|| format!("{d} isn't a date as YYYY-MM-DD"))
}

/// The list the fields `day` and `week` name: a day's list, the own list
/// of the week a date is in, or with neither this week's own list.
fn list(fields: &Map<String, Value>, day: &str, week: &str, today: NaiveDate) -> Result<Option<List>, String> {
    match (date(fields, day)?, date(fields, week)?) {
        (Some(_), Some(_)) => Err(format!("Give {day} for a day's list or {week} for a week's own list, not both")),
        (Some(d), None) => Ok(Some(List::Day(d))),
        (None, Some(w)) => Ok(Some(List::Week(w))),
        // The list a line is in is this week's own unless named; where it moves to is none unless named.
        (None, None) => Ok((day == "day").then_some(List::Week(today))),
    }
}

/// The `text` field: a line of the plan, on one line.
fn words(fields: &Map<String, Value>, required: bool) -> Result<Option<String>, String> {
    let Some(value) = fields.get("text").filter(|v| !v.is_null()) else {
        return if required { Err("Give what to plan, as text".into()) } else { Ok(None) };
    };
    let t = value.as_str().ok_or("text is what to plan")?.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Give what to plan, as text".into());
    }
    if t.len() > MAX_TEXT {
        return Err(format!("At most {MAX_TEXT} bytes, please: a line, not a note"));
    }
    Ok(Some(t))
}

impl List {
    /// Its week's first day and its section's id in that week's plan.
    fn place(self, journal: &PodJournal) -> io::Result<(NaiveDate, String)> {
        let (date, id) = match self {
            List::Day(day) => (day, ymd(day)),
            List::Week(day) => (day, plans::WEEK.to_owned()),
        };
        Ok((first_day(journal, date)?, id))
    }

    /// In words for my reply: `Mon, Dec 28`, `the week of Dec 27 – Jan 2`.
    fn in_words(self, journal: &PodJournal) -> io::Result<String> {
        Ok(match self {
            List::Day(day) => day.format("%a, %b %-d").to_string(),
            List::Week(day) => format!("the week of {}", plans::title(first_day(journal, day)?)),
        })
    }
}

/// The first day of the week `date` is in, by the journal's week start.
fn first_day(journal: &PodJournal, date: NaiveDate) -> io::Result<NaiveDate> {
    let week = journal.journal.plan_week(&ymd(date)).map_err(|e| io::Error::other(e.message))?;
    NaiveDate::parse_from_str(&week, "%Y-%m-%d").map_err(io::Error::other)
}

fn read_text(journal: &PodJournal, path: &str) -> io::Result<Option<(String, u64)>> {
    Ok(journal.store.read(path)?.map(|(bytes, rev)| (String::from_utf8_lossy(&bytes).replace("\r\n", "\n"), rev)))
}

/// The plan of the week that starts on `first` and what a write of it
/// expects. A week with no file reads as a new plan; this week's starts
/// from the lists today's sections show (`plans::seeded`), as in the app.
fn read(journal: &PodJournal, first: NaiveDate, today: NaiveDate) -> io::Result<(String, Expect)> {
    if let Some((text, rev)) = read_text(journal, &plans::path(&ymd(first)))? {
        return Ok((plans::complete(&text, first), Expect::Rev(rev)));
    }
    let new = if first_day(journal, today)? == first {
        let day = read_text(journal, &format!("{}.md", ymd(today)))?.map(|(text, _)| text).unwrap_or_default();
        plans::seeded(first, &ymd(today), &day)
    } else {
        plans::skeleton(first)
    };
    Ok((new, Expect::New))
}

/// Changes the plan of the week that starts on `first` by `change` (its
/// text in, the new text out, or why not), read and written again if it
/// moved meanwhile; then, for this week's plan, the changed lists go into
/// today's sections that show them.
fn update(journal: &PodJournal, first: NaiveDate, today: NaiveDate, change: impl Fn(&str) -> Result<String, String>) -> io::Result<Result<(), String>> {
    let path = plans::path(&ymd(first));
    for _ in 0..5 {
        let (before, expect) = read(journal, first, today)?;
        let after = match change(&before) {
            Ok(after) => after,
            Err(why) => return Ok(Err(why)),
        };
        if after == before {
            return Ok(Ok(()));
        }
        match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => {
                if first_day(journal, today)? == first {
                    into_today(journal, today, &plans::changed_in_plan(&before, &after))?;
                }
                return Ok(Ok(()));
            }
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// Writes the plan's changed lists into the sections of today that show
/// them. The plan is saved by now: a today that keeps changing is caught
/// up by the plan's next change.
fn into_today(journal: &PodJournal, today: NaiveDate, changed: &[(String, String)]) -> io::Result<()> {
    let (date, path) = (ymd(today), format!("{}.md", ymd(today)));
    let now = Local::now().naive_local();
    let filled = if now.date() == today { now.format("%H:%M") } else { now.format("%Y-%m-%d %H:%M") }.to_string();
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(()) };
        let Some(after) = plans::into_day(&date, &String::from_utf8_lossy(&bytes), changed, &filled) else { return Ok(()) };
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Ok(())
}

const DAY: &str = "A day, as YYYY-MM-DD: that day's list.";
const WEEK: &str = "Any day of a week, as YYYY-MM-DD: that week's own list, for what has no day yet. With neither day nor week: this week's own list.";

impl Tool for ReadPlan {
    fn name(&self) -> &'static str {
        "read_week_plan"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads my plan for a week: the week's own list, then each day's list, each line as `- [ ] what` (`[x]` when done). `date` is any day of the week wanted; leave it out for this week. Read before changing a line, to copy it exactly."
    }

    fn input(&self) -> Value {
        object(json!({ "date": { "type": "string", "description": "Any day of the week to read, as YYYY-MM-DD; leave it out for this week." } }), &[])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["date"], self.name())?;
        Ok(Box::new(ReadCall { date: date(fields, "date")?.unwrap_or(bounds.today), today: bounds.today }))
    }
}

impl Tool for AddToPlan {
    fn name(&self) -> &'static str {
        "add_to_week_plan"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Adds a line to my plan: to a day's list (`day`), or to a week's own list (`week`, or neither for this week). `text` is what to do, a short line in my words; it gets a box to tick. Any week, this one or one to come. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "text": { "type": "string", "description": "What to do, a short line." },
                "day": { "type": "string", "description": DAY },
                "week": { "type": "string", "description": WEEK },
            }),
            &["text"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["text", "day", "week"], self.name())?;
        let list = list(fields, "day", "week", bounds.today)?.expect("this week's, with neither");
        let text = words(fields, true)?.expect("required");
        Ok(Box::new(AddCall { thread: bounds.thread.clone(), list, text, today: bounds.today }))
    }
}

impl Tool for ChangePlan {
    fn name(&self) -> &'static str {
        "change_week_plan"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Changes one line of my plan, found by its text copied exactly from read_week_plan, in the list `day` or `week` names: `done` true to tick it, false to untick it; or new `text`; or `to_day` or `to_week` to move it to another list (another week's too); or `delete` true to take it out. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "line": { "type": "string", "description": "The line, exactly as read_week_plan gave it." },
                "day": { "type": "string", "description": DAY },
                "week": { "type": "string", "description": WEEK },
                "done": { "type": "boolean", "description": "true ticks it, false unticks it." },
                "text": { "type": "string", "description": "New words for it." },
                "to_day": { "type": "string", "description": "Moves it to this day's list: YYYY-MM-DD." },
                "to_week": { "type": "string", "description": "Moves it to the own list of the week this day is in: YYYY-MM-DD." },
                "delete": { "type": "boolean", "description": "true takes it out of the plan." },
            }),
            &["line"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["line", "day", "week", "done", "text", "to_day", "to_week", "delete"], self.name())?;
        let line = text(fields, "line").map(str::trim).filter(|l| !l.is_empty() && !plans::is_blank(l) && !l.contains('\n')).ok_or("change_week_plan takes the line, as `- [ ] Call the plumber`, copied from read_week_plan")?;
        let from = list(fields, "day", "week", bounds.today)?.expect("this week's, with neither");
        let to = list(fields, "to_day", "to_week", bounds.today)?;
        let words = words(fields, false)?;
        let done = fields.get("done").and_then(Value::as_bool);
        let delete = fields.get("delete").and_then(Value::as_bool).unwrap_or(false);
        let change = match (delete, done, words, to) {
            (true, None, None, None) => Change::Item(ItemChange::Delete),
            (false, Some(done), None, None) => Change::Item(ItemChange::Done(done)),
            (false, None, Some(words), None) => Change::Item(ItemChange::Words(words)),
            (false, None, None, Some(to)) if to == from => return Err("It is in that list already".into()),
            (false, None, None, Some(to)) => Change::Move(to),
            (false, None, None, None) => return Err("Say what to change: done, text, to_day, to_week or delete".into()),
            _ => return Err("One change a call: done, or text, or a move, or delete".into()),
        };
        Ok(Box::new(ChangeCall { thread: bounds.thread.clone(), list: from, line: line.to_owned(), change, today: bounds.today }))
    }
}

impl Checked for ReadCall {
    fn label(&self) -> String {
        "read my plan".into()
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let first = first_day(journal, self.date)?;
        let (text, _) = read(journal, first, self.today)?;
        Ok(plans::told(&text, first, &ymd(self.today)))
    }
}

impl Checked for AddCall {
    fn label(&self) -> String {
        match self.list {
            List::Day(day) => format!("added to my plan for {}", day.format("%a, %b %-d")),
            List::Week(_) => "added to my week's plan".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (first, id) = self.list.place(journal)?;
        let line = format!("- [ ] {}", self.text);
        let added = update(journal, first, self.today, |plan| {
            if plans::block(plan, &id).is_some_and(|list| list.lines().any(|l| l.trim() == line)) {
                return Err("That line is in the list already".into());
            }
            plans::with_line(plan, &id, &line).ok_or_else(|| "The plan has no such day".into())
        })?;
        Ok(match added {
            Ok(()) => {
                if let Some(thread) = &self.thread {
                    thread.mark_acted();
                }
                format!("Added to {}: {}.", self.list.in_words(journal)?, self.text)
            }
            Err(why) => why,
        })
    }
}

impl Checked for ChangeCall {
    fn label(&self) -> String {
        match &self.change {
            Change::Item(ItemChange::Done(true)) => "ticked a line of my plan".into(),
            Change::Item(ItemChange::Done(false)) => "unticked a line of my plan".into(),
            Change::Item(ItemChange::Words(_)) => "changed a line of my plan".into(),
            Change::Item(ItemChange::Delete) => "took a line out of my plan".into(),
            Change::Move(List::Day(day)) => format!("moved a line of my plan to {}", day.format("%a, %b %-d")),
            Change::Move(List::Week(_)) => "moved a line of my plan to the week's list".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (first, id) = self.list.place(journal)?;
        let changed = match &self.change {
            Change::Item(change) => update(journal, first, self.today, |plan| plans::with_item(plan, &id, &self.line, change))?,
            Change::Move(to) => {
                let (to_first, to_id) = to.place(journal)?;
                let moved = |plan: &str| plans::with_line(plan, &to_id, &self.line).ok_or_else(|| "The plan has no such day".to_owned());
                if to_first == first {
                    update(journal, first, self.today, |plan| moved(&plans::with_item(plan, &id, &self.line, &ItemChange::Delete)?))?
                } else {
                    // Into the other week's plan once it is known to be in this one, then out of this one: a
                    // stop between the two leaves the line in both, never in neither.
                    let (plan, _) = read(journal, first, self.today)?;
                    match plans::with_item(&plan, &id, &self.line, &ItemChange::Delete) {
                        Err(why) => Err(why),
                        Ok(_) => match update(journal, to_first, self.today, moved)? {
                            Err(why) => Err(why),
                            Ok(()) => update(journal, first, self.today, |plan| plans::with_item(plan, &id, &self.line, &ItemChange::Delete))?,
                        },
                    }
                }
            }
        };
        Ok(match changed {
            Ok(()) => {
                if let Some(thread) = &self.thread {
                    thread.mark_acted();
                }
                match &self.change {
                    Change::Move(to) => format!("Done: now in {}.", to.in_words(journal)?),
                    _ => "Done.".into(),
                }
            }
            Err(why) => why,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    #[test]
    fn a_line_goes_to_a_days_list_or_a_weeks_own() {
        let b = bounds(&["plan"]);
        let label = |input: Value| AddToPlan.check(&input, &b).map(|c| c.label());
        assert_eq!(label(json!({ "text": "Call  the\nplumber", "day": "2026-11-09" })).unwrap(), "added to my plan for Mon, Nov 9");
        assert_eq!(label(json!({ "text": "Book the dentist" })).unwrap(), "added to my week's plan");
        assert_eq!(label(json!({ "text": "Book the dentist", "week": "2026-11-20" })).unwrap(), "added to my week's plan");
        // One line, on a list named by a date: nothing else is a place in the plan.
        let call = AddToPlan.check(&json!({ "text": "Call  the\nplumber", "day": "2026-11-09" }), &b).unwrap();
        assert!(format!("{call:?}").contains("\"Call the plumber\""), "{call:?}");
        for bad in [
            json!({ "text": "  " }),
            json!({ "day": "2026-11-09" }),
            json!({ "text": "x", "day": "Monday" }),
            json!({ "text": "x", "day": "2026-11-9" }),
            json!({ "text": "x", "day": "../2026-11-09" }),
            json!({ "text": "x", "day": "2026-11-09", "week": "2026-11-09" }),
            json!({ "text": "x", "path": "plans/2026-11-08.md" }),
        ] {
            assert!(AddToPlan.check(&bad, &b).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_change_is_one_kind() {
        let b = bounds(&["plan"]);
        let line = "- [ ] Call the plumber";
        let label = |input: Value| ChangePlan.check(&input, &b).map(|c| c.label());
        assert_eq!(label(json!({ "line": line, "day": "2026-11-09", "done": true })).unwrap(), "ticked a line of my plan");
        assert_eq!(label(json!({ "line": line, "done": false })).unwrap(), "unticked a line of my plan");
        assert_eq!(label(json!({ "line": line, "text": "Call the roofer" })).unwrap(), "changed a line of my plan");
        assert_eq!(label(json!({ "line": line, "delete": true })).unwrap(), "took a line out of my plan");
        assert_eq!(label(json!({ "line": line, "day": "2026-11-09", "to_day": "2026-11-12" })).unwrap(), "moved a line of my plan to Thu, Nov 12");
        assert_eq!(label(json!({ "line": line, "day": "2026-11-09", "to_week": "2026-11-16" })).unwrap(), "moved a line of my plan to the week's list");
        assert!(label(json!({ "line": line })).is_err());
        assert!(label(json!({ "line": line, "done": true, "delete": true })).is_err());
        assert!(label(json!({ "line": line, "day": "2026-11-09", "to_day": "2026-11-09" })).is_err());
        assert!(label(json!({ "line": line, "to_day": "2026-11-12", "to_week": "2026-11-12" })).is_err());
        assert!(label(json!({ "line": "- [ ] ", "delete": true })).is_err());
        assert!(label(json!({ "done": true })).is_err());
    }
}
