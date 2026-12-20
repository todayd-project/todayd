//! The reminders guide's tools (docs/epics/reminders.md, REM-4): the agent
//! keeps my reminder lists, the markdown files in `reminders/`
//! (core `reminders.rs`). `list_reminders` reads them; `add_reminder` adds
//! one to a list, linked to the thread asked in; `change_reminder` gives
//! one a new time (a snooze) or words, ticks or unticks it, or deletes it
//! (a cancel), found by its line, copied exactly.
//!
//! Like `set_subtitle`, these write at once, through the store with the
//! list's rev, as I would by typing in the list: a reminder is a note for
//! later, not my text being changed. They reach only the lists, `.md` files
//! right in `reminders/`, by a name checked as a list's name; nothing else
//! of the journal. Each keeps the list's order (`reminders::place`), and a
//! run that wrote one checks the request, as a post does (answers.rs).
//!
//! Times are the pod's local time (`TZ`, set where the pod is deployed): my usual
//! zone, as for the agent's other times (the developer, Q1).

use std::{fs, io, sync::Arc};

use chrono::{Local, NaiveDateTime};
use serde_json::{Map, Value, json};
use todayd_core::{
    daylinks::DayLink,
    reminders::{self, Reminder, Repeat},
};

use super::{Lands, Bounds, Checked, ThreadScope, Tool, fields, object, text};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes it, for the store's log.
const WRITER: &str = "agent";
/// The most a reminder's words may have.
const MAX_TEXT: usize = 300;
/// The most reminders `list_reminders` shows of one list.
const MAX_SHOWN: usize = 200;

pub struct ListReminders;
pub struct AddReminder;
pub struct ChangeReminder;

#[derive(Debug)]
pub struct ListCall {
    list: Option<String>,
}

#[derive(Debug)]
pub struct AddCall {
    thread: Arc<ThreadScope>,
    list: String,
    when: NaiveDateTime,
    repeat: Option<Repeat>,
    text: String,
    link: Option<DayLink>,
    /// What puts it back once added: the reminder taken out of its list.
    kept: std::sync::Mutex<Option<super::undo::Undo>>,
}

/// What `change_reminder` does to the reminder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A new time, new words, a new repeat (`Some(None)`: no more), or some of these.
    Set { when: Option<NaiveDateTime>, text: Option<String>, repeat: Option<Option<Repeat>> },
    Done(bool),
    Delete,
}

#[derive(Debug)]
pub struct ChangeCall {
    thread: Arc<ThreadScope>,
    list: String,
    line: String,
    change: Change,
}

/// The `list` field, checked as a list's name; the default list if not given.
fn list_name(fields: &Map<String, Value>) -> Result<String, String> {
    match fields.get("list") {
        None | Some(Value::Null) => Ok(reminders::DEFAULT.to_owned()),
        Some(value) => {
            let name = value.as_str().map(str::trim).ok_or("list is a list's name")?;
            if name.is_empty() {
                return Ok(reminders::DEFAULT.to_owned());
            }
            if !reminders::is_name(name) {
                return Err(format!("{name} isn't a list's name"));
            }
            Ok(name.to_owned())
        }
    }
}

/// The `when` field, a local time written out.
pub(super) fn when(fields: &Map<String, Value>) -> Result<Option<NaiveDateTime>, String> {
    let Some(value) = fields.get("when").filter(|v| !v.is_null()) else { return Ok(None) };
    let t = value.as_str().map(str::trim).ok_or("when is a time, as YYYY-MM-DD HH:MM")?;
    NaiveDateTime::parse_from_str(t, reminders::TIME)
        .ok()
        .filter(|w| w.format(reminders::TIME).to_string() == t)
        .map(Some)
        .ok_or_else(|| format!("{t} isn't a time as YYYY-MM-DD HH:MM"))
}

/// The `repeat` field: `every day`, `every weekday`, `every week`,
/// `every month` or `every monday` and the like; `never` (or empty) for
/// none. `None` when not given.
pub(super) fn repeat(fields: &Map<String, Value>) -> Result<Option<Option<Repeat>>, String> {
    let Some(value) = fields.get("repeat").filter(|v| !v.is_null()) else { return Ok(None) };
    let words = value.as_str().map(str::trim).ok_or("repeat is words, as `every weekday`")?;
    if words.is_empty() || words.eq_ignore_ascii_case("never") {
        return Ok(Some(None));
    }
    Repeat::parse(words)
        .map(|r| Some(Some(r)))
        .ok_or_else(|| format!("{words} isn't a repeat: every day, every weekday, every week, every month, every monday (any day), or never"))
}

/// The `text` field: what to remember, on one line.
fn words(fields: &Map<String, Value>, required: bool) -> Result<Option<String>, String> {
    words_up_to(fields, required, MAX_TEXT)
}

/// The `text` field, on one line, of at most `max` bytes.
pub(super) fn words_up_to(fields: &Map<String, Value>, required: bool, max: usize) -> Result<Option<String>, String> {
    let Some(value) = fields.get("text").filter(|v| !v.is_null()) else {
        return if required { Err("Give what to remember, as text".into()) } else { Ok(None) };
    };
    let t = value.as_str().ok_or("text is what to remember")?.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Give what to remember, as text".into());
    }
    if t.len() > max {
        return Err(format!("At most {max} bytes, please: a line, not a note"));
    }
    Ok(Some(t))
}

/// A time in words for my reply: `Sat 7 Nov, 09:00`.
pub(super) fn in_words(t: NaiveDateTime) -> String {
    t.format("%a %-d %b, %H:%M").to_string()
}

/// The pod's local time now, to the minute.
pub(super) fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// What to add when `when` has passed: tell me, so I can give a new time
/// (the developer, Q2).
pub(super) fn passed(when: NaiveDateTime) -> &'static str {
    if when <= now() { " That time has already passed: say so in your reply, so I can give a new one." } else { "" }
}

impl Tool for ListReminders {
    fn name(&self) -> &'static str {
        "list_reminders"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads my reminder lists: each list's name and its reminders, each a line as `- [ ] YYYY-MM-DD HH:MM what` (`[x]` when done; `every weekday` and the like after the time when it repeats). Give a list's name for that list only. Read before changing a reminder, to copy its line exactly."
    }

    fn input(&self) -> Value {
        object(json!({ "list": { "type": "string", "description": "One list's name; leave it out for every list." } }), &[])
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["list"], self.name())?;
        let list = match fields.get("list") {
            Some(_) => Some(list_name(fields)?),
            None => None,
        };
        Ok(Box::new(ListCall { list }))
    }
}

impl Tool for AddReminder {
    fn name(&self) -> &'static str {
        "add_reminder"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    /// A workflow may plan it: Cancel takes the reminder out again.
    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Adds a reminder to a list, linked to the thread I asked in: at `when` (my local time, YYYY-MM-DD HH:MM) it shows on that day's log. `text` is what to remember, a short line in my words. `repeat` makes it come again (`every day`, `every weekday`, `every week`, `every month`, `every monday`): `when` is then its first time. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "when": { "type": "string", "description": "When to remind me, my local time: YYYY-MM-DD HH:MM." },
                "text": { "type": "string", "description": "What to remember, a short line." },
                "repeat": { "type": "string", "description": "Only if I asked for it to repeat: every day, every weekday, every week, every month, or every monday (any day of the week)." },
                "list": { "type": "string", "description": "The list's name; leave it out for my default list." },
            }),
            &["when", "text"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("add_reminder works only in a thread I asked in")?;
        let fields = fields(input, &["when", "text", "repeat", "list"], self.name())?;
        let when = when(fields)?.ok_or("add_reminder takes when, as YYYY-MM-DD HH:MM")?;
        let repeat = repeat(fields)?.flatten();
        let text = words(fields, true)?.expect("required");
        let list = list_name(fields)?;
        // The thread asked in, on today; none from a note's thread.
        let link = bounds.thread_link();
        Ok(Box::new(AddCall { thread, list, when, repeat, text, link, kept: Default::default() }))
    }
}

impl Tool for ChangeReminder {
    fn name(&self) -> &'static str {
        "change_reminder"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Changes one reminder, found by its line copied exactly from list_reminders: a new `when` (to snooze it), new `text` and/or a new `repeat` (`never` to stop it repeating); or `done` true to tick it (a repeating one moves to its next time), false to untick it; or `delete` true to cancel it. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "reminder": { "type": "string", "description": "The reminder's line, exactly as list_reminders gave it." },
                "list": { "type": "string", "description": "Its list's name; leave it out for my default list." },
                "when": { "type": "string", "description": "A new time: YYYY-MM-DD HH:MM." },
                "text": { "type": "string", "description": "New words for it." },
                "repeat": { "type": "string", "description": "every day, every weekday, every week, every month, every monday (any day), or never." },
                "done": { "type": "boolean", "description": "true ticks it, false unticks it." },
                "delete": { "type": "boolean", "description": "true deletes it from the list." },
            }),
            &["reminder"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("change_reminder works only in a thread I asked in")?;
        let fields = fields(input, &["reminder", "list", "when", "text", "repeat", "done", "delete"], self.name())?;
        let line = text(fields, "reminder").map(str::trim).filter(|l| !l.is_empty()).ok_or("change_reminder takes the reminder's line")?;
        if reminders::parse_line(line, 1).is_none() {
            return Err("reminder is a reminder's line, as `- [ ] 2026-11-07 09:00 Call mom`, copied from list_reminders".into());
        }
        let list = list_name(fields)?;
        let (when, words, repeat) = (when(fields)?, words(fields, false)?, repeat(fields)?);
        let done = fields.get("done").and_then(Value::as_bool);
        let delete = fields.get("delete").and_then(Value::as_bool).unwrap_or(false);
        let change = match (delete, done, when.is_some() || words.is_some() || repeat.is_some()) {
            (true, None, false) => Change::Delete,
            (false, Some(done), false) => Change::Done(done),
            (false, None, true) => Change::Set { when, text: words, repeat },
            (false, None, false) => return Err("Say what to change: when, text, repeat, done or delete".into()),
            _ => return Err("One change a call: a new when, text and/or repeat, or done, or delete".into()),
        };
        Ok(Box::new(ChangeCall { thread, list, line: line.to_owned(), change }))
    }
}

/// The names of the lists in the journal, the default first.
fn lists(journal: &PodJournal) -> Vec<String> {
    let dir = journal.journal.root().join(reminders::FOLDER);
    let mut names: Vec<String> = match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|item| item.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|item| item.file_name().into_string().ok())
            .filter_map(|file| file.strip_suffix(".md").filter(|n| reminders::is_name(n)).map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    names.sort_by_key(|n| (n != reminders::DEFAULT, n.to_lowercase()));
    names
}

/// The list `name`'s text and rev; `None` if it has no file.
pub(super) fn read(journal: &PodJournal, name: &str) -> io::Result<Option<(String, u64)>> {
    Ok(journal.store.read(&reminders::path(name))?.map(|(bytes, rev)| (String::from_utf8_lossy(&bytes).into_owned(), rev)))
}

/// Changes the list `name` by `change` (its text in, the new text out, or
/// why not), read and written again if it moved meanwhile. The default
/// list and the jobs list are made if they have no file; another list must
/// exist.
pub(super) fn update(journal: &PodJournal, name: &str, change: impl Fn(&str) -> Result<String, String>) -> io::Result<Result<(), String>> {
    let path = reminders::path(name);
    for _ in 0..5 {
        let (text, expect) = match read(journal, name)? {
            Some((text, rev)) => (text, Expect::Rev(rev)),
            None if name == reminders::DEFAULT || name == reminders::JOBS => (reminders::NEW_LIST.to_owned(), Expect::New),
            None => return Ok(Err(format!("There is no list called {name}: the lists are {}", lists(journal).join(", ")))),
        };
        let after = match change(&text) {
            Ok(after) => after,
            Err(why) => return Ok(Err(why)),
        };
        if after == text {
            return Ok(Ok(()));
        }
        match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(Ok(())),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// The line (1-based) of the reminder `line` in `text`, or why not.
pub(super) fn find(text: &str, line: &str) -> Result<usize, String> {
    let found: Vec<usize> = text.lines().enumerate().filter(|(_, l)| l.trim_end() == line).map(|(i, _)| i + 1).collect();
    match found[..] {
        [n] => Ok(n),
        [] => Err("No reminder in that list has that line: read the list again and copy it exactly".into()),
        _ => Err("Two reminders have that line: change it in the list by hand".into()),
    }
}

impl Checked for ListCall {
    fn label(&self) -> String {
        "read my reminders".into()
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let names = match &self.list {
            Some(name) => vec![name.clone()],
            None => lists(journal),
        };
        if names.is_empty() {
            return Ok(format!("There are no reminder lists yet; add_reminder makes my default list, {}.", reminders::DEFAULT));
        }
        let mut out = format!("Now: {}.\n", now().format(reminders::TIME));
        for name in names {
            let Some((text, _)) = read(journal, &name)? else {
                out.push_str(&format!("\n## {name}\nThere is no list called {name}.\n"));
                continue;
            };
            let all: Vec<Reminder> = reminders::parse(&text);
            out.push_str(&format!("\n## {name}\n"));
            if all.is_empty() {
                out.push_str("(no reminders)\n");
            }
            let lines: Vec<&str> = text.lines().collect();
            for r in all.iter().take(MAX_SHOWN) {
                out.push_str(lines[r.line - 1].trim_end());
                if r.when.is_none() {
                    out.push_str("   (no time I can read)");
                }
                out.push('\n');
            }
            if all.len() > MAX_SHOWN {
                out.push_str(&format!("(and {} more)\n", all.len() - MAX_SHOWN));
            }
        }
        Ok(out)
    }
}

impl Checked for AddCall {
    fn label(&self) -> String {
        format!("added a reminder for {}", in_words(self.when))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let bullet = reminders::bullet_repeating(false, self.when, self.repeat, &self.text, self.link.as_ref());
        let added = update(journal, &self.list, |text| {
            if text.lines().any(|l| l.trim_end() == bullet) {
                return Err("That reminder is in the list already".into());
            }
            Ok(reminders::place(text, &bullet))
        })?;
        Ok(match added {
            Ok(()) => {
                self.thread.mark_acted();
                *self.kept.lock().unwrap() = Some(super::undo::Undo::Reminder { list: self.list.clone(), line: bullet.clone() });
                let repeats = self.repeat.map(|r| format!(", repeating {}", r.words())).unwrap_or_default();
                format!("Added to {}: {}{repeats}: {}.{}", self.list, in_words(self.when), self.text, passed(self.when))
            }
            Err(why) => why,
        })
    }

    fn undo(&self) -> Option<super::undo::Undo> {
        self.kept()
    }
}

impl AddCall {
    fn kept(&self) -> Option<super::undo::Undo> {
        self.kept.lock().unwrap().clone()
    }
}

impl Checked for ChangeCall {
    fn label(&self) -> String {
        match &self.change {
            Change::Set { when: Some(when), .. } => format!("moved a reminder to {}", in_words(*when)),
            Change::Set { repeat: Some(_), .. } => "changed how a reminder repeats".into(),
            Change::Set { .. } => "changed a reminder".into(),
            Change::Done(true) => "ticked a reminder".into(),
            Change::Done(false) => "unticked a reminder".into(),
            Change::Delete => "deleted a reminder".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let changed = update(journal, &self.list, |text| {
            let n = find(text, &self.line)?;
            let edit = match &self.change {
                Change::Delete => reminders::remove(text, n),
                Change::Done(true) => reminders::complete(text, n, now()),
                Change::Done(false) => reminders::set_done(text, n, false),
                Change::Set { when, text: words, repeat } => reminders::replace(text, n, |line| {
                    let r = reminders::parse_line(line, n).expect("found as a reminder");
                    let repeat = repeat.unwrap_or(r.repeat);
                    // A repeat needs a time: one with none gets tomorrow 09:00.
                    let when = when.or(r.when).or_else(|| repeat.map(|_| reminders::default_time(now())));
                    match (when, words.as_deref().unwrap_or(&r.text)) {
                        (Some(t), w) => reminders::bullet_repeating(r.done, t, repeat, w, r.link.as_ref()),
                        // No time it can read, and none given: the words only.
                        (None, w) => format!("- [{}] {w}", if r.done { 'x' } else { ' ' }),
                    }
                }),
            };
            edit.ok_or_else(|| "That line isn't a reminder".into())
        })?;
        Ok(match changed {
            Ok(()) => {
                self.thread.mark_acted();
                match &self.change {
                    Change::Set { when: Some(when), .. } => format!("Done: now {}.{}", in_words(*when), passed(*when)),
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

    fn in_thread(skills: &[&str]) -> Bounds {
        let mut b = bounds(skills);
        let day = todayd_core::daylog::DayLog::parse("<!-- entry 09:12 -->\n// remind me to call mom tomorrow\n");
        b.thread = Some(Arc::new(ThreadScope::new(&day.entries[0])));
        b
    }

    #[test]
    fn adding_takes_a_time_and_words_and_links_the_thread() {
        let b = in_thread(&["reminders"]);
        let call = AddReminder.check(&json!({ "when": "2026-11-07 09:00", "text": "Call  mom\nabout the trip" }), &b).unwrap();
        assert_eq!(call.label(), "added a reminder for Sat 7 Nov, 09:00");
        let weekly = AddReminder.check(&json!({ "when": "2026-11-09 09:00", "text": "Stand-up", "repeat": "Every Weekday" }), &b).unwrap();
        assert!(format!("{weekly:?}").contains("Some(Weekday)"));
        assert!(AddReminder.check(&json!({ "when": "2026-11-09 09:00", "text": "x", "repeat": "fortnightly" }), &b).is_err());
        let dbg = format!("{call:?}");
        assert!(dbg.contains("Call mom about the trip") && dbg.contains("\"Default Reminders\"") && dbg.contains("2026-11-05") && dbg.contains("09:12"), "{dbg}");
        for bad in [
            json!({ "when": "tomorrow", "text": "x" }),
            json!({ "when": "2026-11-07 9:00", "text": "x" }),
            json!({ "when": "2026-11-07 09:00", "text": "  " }),
            json!({ "when": "2026-11-07 09:00", "text": "x", "list": "../2026-11-05" }),
            json!({ "when": "2026-11-07 09:00", "text": "x", "list": ".hidden" }),
            json!({ "when": "2026-11-07 09:00", "text": "x", "path": "a" }),
        ] {
            assert!(AddReminder.check(&bad, &b).is_err(), "{bad}");
        }
        // Not outside a thread (an agent's section).
        assert!(AddReminder.check(&json!({ "when": "2026-11-07 09:00", "text": "x" }), &bounds(&["reminders"])).is_err());
    }

    #[test]
    fn a_change_is_one_kind() {
        let b = in_thread(&["reminders"]);
        let line = "- [ ] 2026-11-07 09:00 Call mom";
        let label = |input: Value| ChangeReminder.check(&input, &b).map(|c| c.label());
        assert_eq!(label(json!({ "reminder": line, "when": "2026-11-09 09:00" })).unwrap(), "moved a reminder to Mon 9 Nov, 09:00");
        assert_eq!(label(json!({ "reminder": line, "done": true })).unwrap(), "ticked a reminder");
        assert_eq!(label(json!({ "reminder": line, "delete": true })).unwrap(), "deleted a reminder");
        assert_eq!(label(json!({ "reminder": line, "text": "Call dad" })).unwrap(), "changed a reminder");
        assert_eq!(label(json!({ "reminder": line, "repeat": "every weekday" })).unwrap(), "changed how a reminder repeats");
        assert_eq!(label(json!({ "reminder": line, "repeat": "never" })).unwrap(), "changed how a reminder repeats");
        assert!(label(json!({ "reminder": line, "repeat": "every other day" })).is_err());
        assert!(label(json!({ "reminder": line })).is_err());
        assert!(label(json!({ "reminder": line, "done": true, "delete": true })).is_err());
        assert!(label(json!({ "reminder": "Call mom", "done": true })).is_err());
    }
}
