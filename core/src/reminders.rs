//! Reminder lists (docs/epics/reminders.md): markdown files in the
//! journal's `reminders/` folder, one per list, each reminder one bullet:
//!
//! ```text
//! - [ ] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))
//! - [x] 2026-11-05 18:00 Pick up the dry cleaning
//! ```
//!
//! The time is local, `YYYY-MM-DD HH:MM`. The link, when the agent wrote
//! the reminder from an entry, is a day link (daylinks.rs) with `../`
//! before it, as the list is one folder down.
//!
//! A list keeps its order: open reminders by time, then the completed ones
//! by time. Whoever writes a reminder puts it in its place (`place`);
//! ticking moves it among the completed. Lines before the first reminder
//! (a heading, a note) stay where they are; lines after a reminder that
//! aren't one (an indented note, a blank line) go with it.
//!
//! A reminder can repeat (agent jobs epic, JOB-2): the repeat's words
//! follow its time, `- [ ] 2026-11-09 09:00 every weekday Stand-up`
//! (`Repeat`). Done, or posted when due, a repeating reminder isn't ticked:
//! it moves to its next time still to come (`next_after`).
//!
//! A list merges reminder by reminder (`merge`), never as a conflict: what
//! one side added is placed, what one side deleted goes, a reminder ticked
//! on one side is ticked, and a reminder both sides changed differently
//! is kept in both versions. Pure text, no I/O.

use chrono::NaiveDateTime;

use crate::daylinks::{self, DayLink};

/// The folder of the lists, in the journal's root.
pub const FOLDER: &str = "reminders";

/// The list every journal starts with.
pub const DEFAULT: &str = "Default Reminders";

/// The text of a new list: none. The file's name is the list's name, as
/// the app and other apps (Obsidian, GitHub) show it; a heading would say
/// it twice (the app's look, 2026-11-06).
pub const NEW_LIST: &str = "";

/// The agent's jobs (agent jobs epic, JOB-1): one list in the reminders'
/// format, kept apart from my reminder lists in its own folder. The app and
/// the core know it by this name, which no file in `reminders/` can have.
pub const JOBS: &str = "@jobs";

/// The folder of the jobs list.
pub const JOBS_FOLDER: &str = "jobs";

/// The jobs list's path, relative to the journal.
pub const JOBS_PATH: &str = "jobs/Jobs.md";

/// The path, relative to the journal, of the list called `name`.
pub fn path(name: &str) -> String {
    if name == JOBS { JOBS_PATH.to_owned() } else { format!("{FOLDER}/{name}.md") }
}

/// The list name a journal-relative `path` is, if it is one: a visible
/// `.md` file right in `reminders/`, or the jobs list (`JOBS`).
pub fn list_name(path: &str) -> Option<&str> {
    if path == JOBS_PATH {
        return Some(JOBS);
    }
    let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(".md")?;
    (is_name(name)).then_some(name)
}

/// Whether `name` is a list the journal can have: a reminder list's name,
/// or the jobs list.
pub fn is_list(name: &str) -> bool {
    name == JOBS || is_name(name)
}

/// Whether `name` can be a reminder list's name: not empty or hidden, no
/// folders, no control characters, and not starting with `@` (the jobs
/// list's name).
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '@'])
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && name.len() <= 200
}

/// The time format of a reminder.
pub const TIME: &str = "%Y-%m-%d %H:%M";

/// How a reminder repeats: the words after its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// `every day`
    Day,
    /// `every weekday`: Monday to Friday.
    Weekday,
    /// `every week`: on its time's day of the week.
    Week,
    /// `every month`: on its time's day of the month, or the month's last
    /// day when it has fewer; from there on that day (Jan 31, Feb 28,
    /// Mar 28): the list keeps no other.
    Month,
    /// `every monday` and the like.
    On(chrono::Weekday),
}

const WEEKDAYS: [(&str, chrono::Weekday); 7] = [
    ("monday", chrono::Weekday::Mon),
    ("tuesday", chrono::Weekday::Tue),
    ("wednesday", chrono::Weekday::Wed),
    ("thursday", chrono::Weekday::Thu),
    ("friday", chrono::Weekday::Fri),
    ("saturday", chrono::Weekday::Sat),
    ("sunday", chrono::Weekday::Sun),
];

impl Repeat {
    /// Its words, as written in a list: `every weekday`.
    pub fn words(self) -> String {
        let what = match self {
            Repeat::Day => "day",
            Repeat::Weekday => "weekday",
            Repeat::Week => "week",
            Repeat::Month => "month",
            Repeat::On(d) => WEEKDAYS.iter().find(|(_, w)| *w == d).map(|(n, _)| *n).expect("a weekday"),
        };
        format!("every {what}")
    }

    /// The repeat `words` say (`every weekday`, any case), if they say one.
    pub fn parse(words: &str) -> Option<Repeat> {
        let mut it = words.split_whitespace();
        let (Some(every), Some(what), None) = (it.next(), it.next(), it.next()) else { return None };
        if !every.eq_ignore_ascii_case("every") {
            return None;
        }
        let what = what.to_lowercase();
        match what.as_str() {
            "day" => Some(Repeat::Day),
            "weekday" => Some(Repeat::Weekday),
            "week" => Some(Repeat::Week),
            "month" => Some(Repeat::Month),
            _ => WEEKDAYS.iter().find(|(n, _)| *n == what).map(|(_, d)| Repeat::On(*d)),
        }
    }

    /// A repeat at the start of `text` and the text after it.
    fn split(text: &str) -> Option<(Repeat, &str)> {
        let first = text.find(char::is_whitespace)?;
        let rest = text[first..].trim_start();
        let second = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let end = text.len() - rest.len() + second;
        Repeat::parse(&text[..end]).map(|r| (r, text[end..].trim_start()))
    }

    /// The time after `t` this repeat comes again.
    pub fn next(self, t: NaiveDateTime) -> NaiveDateTime {
        use chrono::{Datelike, Duration, Weekday};
        match self {
            Repeat::Day => t + Duration::days(1),
            Repeat::Week => t + Duration::days(7),
            Repeat::Weekday => {
                let mut n = t + Duration::days(1);
                while matches!(n.weekday(), Weekday::Sat | Weekday::Sun) {
                    n += Duration::days(1);
                }
                n
            }
            Repeat::On(day) => {
                let mut n = t + Duration::days(1);
                while n.weekday() != day {
                    n += Duration::days(1);
                }
                n
            }
            Repeat::Month => t.checked_add_months(chrono::Months::new(1)).unwrap_or(t + Duration::days(30)),
        }
    }

    /// Its first time after `t` that is later than `now`: missed times are
    /// skipped, never caught up one by one.
    pub fn next_after(self, t: NaiveDateTime, now: NaiveDateTime) -> NaiveDateTime {
        let mut n = self.next(t);
        // Days to catch up after a long time away come in one step.
        if n <= now && matches!(self, Repeat::Day | Repeat::Week) {
            let step = if self == Repeat::Day { 1 } else { 7 };
            let behind = (now - n).num_days() / step * step;
            n += chrono::Duration::days(behind);
        }
        while n <= now {
            n = self.next(n);
        }
        n
    }
}

/// One reminder, read from its bullet.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Reminder {
    /// Its line in the list, 1-based.
    pub line: usize,
    pub done: bool,
    /// Its time, `None` if the bullet has none the app can read.
    #[serde(serialize_with = "ser_time")]
    pub when: Option<NaiveDateTime>,
    /// How it repeats; only with a time.
    #[serde(serialize_with = "ser_repeat")]
    pub repeat: Option<Repeat>,
    /// What to remember: the bullet's text after the time, without the
    /// context link.
    pub text: String,
    /// The entry it came from.
    pub link: Option<DayLink>,
}

fn ser_time<S: serde::Serializer>(when: &Option<NaiveDateTime>, s: S) -> Result<S::Ok, S::Error> {
    match when {
        Some(t) => s.serialize_some(&t.format(TIME).to_string()),
        None => s.serialize_none(),
    }
}

fn ser_repeat<S: serde::Serializer>(repeat: &Option<Repeat>, s: S) -> Result<S::Ok, S::Error> {
    match repeat {
        Some(r) => s.serialize_some(&r.words()),
        None => s.serialize_none(),
    }
}

/// The bullet line (without a line break) of a reminder.
pub fn bullet(done: bool, when: NaiveDateTime, text: &str, link: Option<&DayLink>) -> String {
    bullet_repeating(done, when, None, text, link)
}

/// The bullet line of a reminder that may repeat.
pub fn bullet_repeating(done: bool, when: NaiveDateTime, repeat: Option<Repeat>, text: &str, link: Option<&DayLink>) -> String {
    let mark = if done { 'x' } else { ' ' };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let repeat = repeat.map(|r| format!("{} ", r.words())).unwrap_or_default();
    let mut line = format!("- [{mark}] {} {repeat}{text}", when.format(TIME));
    if let Some(link) = link {
        let target = match &link.anchor {
            Some(anchor) => format!("{}.md#{anchor}", link.date),
            None => daylinks::day_target(&link.date),
        };
        line.push_str(&format!(" ([context](../{target}))"));
    }
    line
}

/// The reminder in `line` (without its line break), if it is a bullet with
/// a checkbox. `n` is its line number.
pub fn parse_line(line: &str, n: usize) -> Option<Reminder> {
    let (done, rest) = checkbox(line)?;
    let rest = rest.trim_start();
    let when = rest.get(..16).and_then(|t| NaiveDateTime::parse_from_str(t, TIME).ok());
    let text = if when.is_some() { rest[16..].trim() } else { rest.trim() };
    let (repeat, text) = match Repeat::split(text) {
        Some((r, after)) if when.is_some() => (Some(r), after),
        _ => (None, text),
    };
    let (text, link) = match text.strip_suffix("))").and_then(|t| t.rsplit_once("([context](")) {
        Some((before, target)) => match daylinks::parse(target.strip_prefix("../").unwrap_or(target)) {
            Some(link) => (before.trim_end(), Some(link)),
            None => (text, None),
        },
        None => (text, None),
    };
    Some(Reminder { line: n, done, when, repeat, text: text.to_owned(), link })
}

/// Whether a line is a reminder's bullet, its tick, and the text after the
/// checkbox.
fn checkbox(line: &str) -> Option<(bool, &str)> {
    let rest = line.strip_prefix("- [").or_else(|| line.strip_prefix("* ["))?;
    let mut chars = rest.chars();
    let done = match chars.next()? {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let rest = chars.as_str().strip_prefix(']')?;
    (rest.is_empty() || rest.starts_with(' ')).then_some((done, rest))
}

/// Every reminder in a list's `text`, in the file's order.
pub fn parse(text: &str) -> Vec<Reminder> {
    text.lines().enumerate().filter_map(|(i, line)| parse_line(line, i + 1)).collect()
}

/// The open reminders of `text` whose time is `now` or earlier.
pub fn due(text: &str, now: NaiveDateTime) -> Vec<Reminder> {
    parse(text).into_iter().filter(|r| !r.done && r.when.is_some_and(|t| t <= now)).collect()
}

/// The open reminders of `text` that came due within `window` before
/// `now`, `now` included: the desktop's pop-up (notifications epic, NOT-4).
pub fn just_due(text: &str, now: NaiveDateTime, window: chrono::Duration) -> Vec<Reminder> {
    due(text, now).into_iter().filter(|r| r.when.is_some_and(|t| t > now - window) && !r.text.trim().is_empty()).collect()
}

/// A list split into the lines before its first reminder and the
/// reminders, each with the lines that follow it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct List<'a> {
    head: String,
    units: Vec<&'a str>,
}

fn split(text: &str) -> List<'_> {
    let mut head = String::new();
    let mut units: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if checkbox(bare).is_some() {
            if let Some(s) = start {
                units.push(&text[s..at]);
            }
            start = Some(at);
        } else if start.is_none() {
            head.push_str(line);
        }
        at += line.len();
    }
    if let Some(s) = start {
        units.push(&text[s..]);
    }
    List { head, units }
}

/// Where a unit sorts: open before completed, then by time; a reminder
/// with no time the app can read has no place of its own.
fn order(unit: &str) -> Option<(bool, NaiveDateTime)> {
    let r = parse_line(unit.lines().next().unwrap_or(""), 0)?;
    Some((r.done, r.when?))
}

/// The index in `units` before which `unit` goes: after every unit that
/// sorts before or with it (so one added at the same time goes after).
fn slot(units: &[String], unit: &str) -> usize {
    let Some(key) = order(unit) else {
        // No time: at the end of its group.
        let done = parse_line(unit.lines().next().unwrap_or(""), 0).is_some_and(|r| r.done);
        return units.iter().rposition(|u| parse_line(u.lines().next().unwrap_or(""), 0).is_some_and(|r| r.done == done)).map_or_else(
            || if done { units.len() } else { units.iter().position(|u| order(u).is_some_and(|(d, _)| d)).unwrap_or(units.len()) },
            |i| i + 1,
        );
    };
    // Before the first that sorts after it; a reminder with no time sorts
    // after every timed one of its group.
    units
        .iter()
        .position(|u| match parse_line(u.lines().next().unwrap_or(""), 0) {
            Some(Reminder { done, when: Some(t), .. }) => (done, t) > key,
            Some(Reminder { done, when: None, .. }) => done >= key.0,
            None => false,
        })
        .unwrap_or(units.len())
}

fn join(head: &str, units: &[String]) -> String {
    let mut text = head.to_owned();
    for unit in units {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(unit);
    }
    text
}

/// The line break `text` uses.
fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// `unit` with a line break at its end.
fn closed(unit: &str, eol: &str) -> String {
    if unit.ends_with('\n') { unit.to_owned() } else { format!("{unit}{eol}") }
}

/// `text` with the reminder `line` (a bullet without a line break) put in
/// its place.
pub fn place(text: &str, line: &str) -> String {
    let list = split(text);
    let eol = eol(text);
    let mut units: Vec<String> = list.units.iter().map(|u| closed(u, eol)).collect();
    let mut head = list.head;
    if units.is_empty() && !head.is_empty() && !head.ends_with('\n') {
        head.push_str(eol);
    }
    let unit = format!("{line}{eol}");
    let at = slot(&units, &unit);
    units.insert(at, unit);
    join(&head, &units)
}

/// `text` with the reminder at `line` (1-based) ticked or unticked and
/// moved to its place, or `None` if no reminder is at that line.
pub fn set_done(text: &str, line: usize, done: bool) -> Option<String> {
    replace(text, line, |r| {
        let (_, rest) = checkbox(r).expect("a reminder");
        format!("- [{}]{rest}", if done { 'x' } else { ' ' })
    })
}

/// `text` with the reminder at `line` (1-based) changed by `change` (its
/// bullet line in, the new one out, without line breaks) and moved to its
/// place; `None` if no reminder is at that line. The lines that go with it
/// move with it.
pub fn replace(text: &str, line: usize, change: impl FnOnce(&str) -> String) -> Option<String> {
    let list = split(text);
    let eol = eol(text);
    let head_lines = list.head.split_inclusive('\n').count();
    let mut n = head_lines + 1;
    let mut found = None;
    for (i, unit) in list.units.iter().enumerate() {
        if n == line {
            found = Some(i);
            break;
        }
        n += unit.split_inclusive('\n').count();
    }
    let i = found?;
    let mut units: Vec<String> = list.units.iter().map(|u| closed(u, eol)).collect();
    let unit = units.remove(i);
    let (first, rest) = unit.split_once('\n').map_or((unit.as_str(), ""), |(f, r)| (f, r));
    let first = first.trim_end_matches('\r');
    let changed = format!("{}{eol}{rest}", change(first));
    let at = slot(&units, &changed);
    units.insert(at, changed);
    let mut out = join(&list.head, &units);
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.truncate(out.trim_end_matches(['\n', '\r']).len());
    }
    Some(out)
}

/// `text` without the reminder at `line` (1-based) and the lines that go
/// with it; `None` if no reminder is at that line.
pub fn remove(text: &str, line: usize) -> Option<String> {
    let list = split(text);
    let head_lines = list.head.split_inclusive('\n').count();
    let mut n = head_lines + 1;
    let mut units: Vec<&str> = Vec::new();
    let mut found = false;
    for unit in &list.units {
        if n == line {
            found = true;
        } else {
            units.push(unit);
        }
        n += unit.split_inclusive('\n').count();
    }
    found.then(|| format!("{}{}", list.head, units.concat()))
}

/// `text` with its reminders in order: each put in its place as `place`
/// does, so reminders already in order keep it, and so do those with no
/// time the app can read, relative to each other.
pub fn tidy(text: &str) -> String {
    let list = split(text);
    let eol = eol(text);
    let mut units: Vec<String> = Vec::new();
    for unit in &list.units {
        let unit = closed(unit, eol);
        let at = slot(&units, &unit);
        units.insert(at, unit);
    }
    let mut out = join(&list.head, &units);
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.truncate(out.trim_end_matches(['\n', '\r']).len());
    }
    out
}

/// `text` without its completed reminders.
pub fn clear_completed(text: &str) -> String {
    let list = split(text);
    let units: Vec<&str> = list.units.into_iter().filter(|u| !parse_line(u.lines().next().unwrap_or(""), 0).is_some_and(|r| r.done)).collect();
    format!("{}{}", list.head, units.concat())
}

/// One reminder as the Reminders view shows it (REM-6): its line, to find
/// it again for an edit, its time in words and the group it is in.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Row {
    /// Its bullet line as written, without the line break.
    pub line: String,
    pub done: bool,
    /// Its time as written (`YYYY-MM-DD HH:MM`), `None` if it has none the app can read.
    pub when: Option<String>,
    /// Its time in words: `Today 18:00`, `Tomorrow 9:00`, `Mon 9 Nov 9:00`; empty with no time.
    pub label: String,
    /// How it repeats, in words (`every weekday`); `None` if it doesn't.
    pub repeat: Option<String>,
    pub text: String,
    /// The day link it came from, as the journal's root sees it (no `../`).
    pub context: Option<String>,
    /// `overdue`, `today`, `tomorrow`, `later`, `no_time` or `done`.
    pub group: &'static str,
}

/// A time of day as the app shows it: `17:00`, or `5:00 pm` with the
/// 12-hour clock (`twelve`, a preference of the device's). Files keep `HH:MM`.
pub fn clock(t: NaiveDateTime, twelve: bool) -> String {
    use chrono::Timelike;
    if !twelve {
        return t.format("%-H:%M").to_string();
    }
    let hour = match t.hour() % 12 {
        0 => 12,
        h => h,
    };
    format!("{hour}:{:02} {}", t.minute(), if t.hour() < 12 { "am" } else { "pm" })
}

/// A time in words, from `now`: `Today 18:00`, `Tomorrow 9:00`,
/// `Yesterday 9:00`, `Mon 9 Nov 9:00`, with the year where the date alone could be another year's (`journal::says_year`);
/// the time on the 12-hour clock with `twelve` (`clock`).
pub fn label(t: NaiveDateTime, now: NaiveDateTime, twelve: bool) -> String {
    use chrono::Datelike;
    let time = clock(t, twelve);
    match (t.date() - now.date()).num_days() {
        0 => format!("Today {time}"),
        1 => format!("Tomorrow {time}"),
        -1 => format!("Yesterday {time}"),
        _ if crate::journal::says_year(t.date(), now.date()) => format!("{} {time}", t.format("%a %-d %b %Y")),
        _ => format!("{} {time}", t.format("%a %-d %b")),
    }
}

/// The reminders of a list's `text`, as rows in the file's order (which is
/// by time, open first); their labels on the 12-hour clock with `twelve`.
pub fn rows(text: &str, now: NaiveDateTime, twelve: bool) -> Vec<Row> {
    let lines: Vec<&str> = text.lines().collect();
    parse(text)
        .into_iter()
        .map(|r| {
            let group = match r.when {
                _ if r.done => "done",
                None => "no_time",
                Some(t) if t <= now => "overdue",
                Some(t) if t.date() == now.date() => "today",
                Some(t) if (t.date() - now.date()).num_days() == 1 => "tomorrow",
                Some(_) => "later",
            };
            let context = r.link.as_ref().map(|l| match &l.anchor {
                Some(anchor) => format!("{}.md#{anchor}", l.date),
                None => daylinks::day_target(&l.date),
            });
            Row {
                line: lines[r.line - 1].trim_end().to_owned(),
                done: r.done,
                when: r.when.map(|t| t.format(TIME).to_string()),
                label: r.when.map(|t| label(t, now, twelve)).unwrap_or_default(),
                repeat: r.repeat.map(Repeat::words),
                text: r.text,
                context,
                group,
            }
        })
        .collect()
}

/// A time offered on the time chip: its words and the time.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct QuickTime {
    pub label: String,
    pub when: String,
}

/// The chip's quick choices at `now`: later today (in three hours, on the
/// hour, while that is still today), this evening at 18:00 (before 17:00),
/// tomorrow at 9:00, and next Monday at 9:00.
pub fn quick_times(now: NaiveDateTime, twelve: bool) -> Vec<QuickTime> {
    use chrono::{Datelike, Duration, NaiveTime, Timelike};
    let at = |d: chrono::NaiveDate, h: u32| d.and_time(NaiveTime::from_hms_opt(h, 0, 0).expect("an hour"));
    let mut times = Vec::new();
    let later = now + Duration::hours(3);
    let later = at(later.date(), later.hour());
    if later.date() == now.date() {
        times.push(("Later today", later));
    }
    if now.hour() < 17 {
        times.push(("This evening", at(now.date(), 18)));
    }
    times.push(("Tomorrow", at(now.date() + Duration::days(1), 9)));
    let to_monday = 7 - i64::from(now.weekday().num_days_from_monday());
    times.push(("Next week", at(now.date() + Duration::days(to_monday), 9)));
    times.into_iter().map(|(words, t)| QuickTime { label: format!("{words} · {}", label(t, now, twelve)), when: t.format(TIME).to_string() }).collect()
}

/// The time a reminder added without a pick gets: tomorrow at 9:00.
pub fn default_time(now: NaiveDateTime) -> NaiveDateTime {
    (now.date() + chrono::Duration::days(1)).and_hms_opt(9, 0, 0).expect("9:00")
}

/// An edit to one reminder from the Reminders view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Done(bool),
    Text(String),
    When(NaiveDateTime),
    /// A new repeat, or none.
    Repeat(Option<Repeat>),
    Delete,
}

/// `text` with the reminder at `line` (1-based) moved to its next time
/// after `now`, if it repeats; ticked if it doesn't (or has no time).
/// `None` if no reminder is at that line.
pub fn complete(text: &str, line: usize, now: NaiveDateTime) -> Option<String> {
    let r = parse(text).into_iter().find(|r| r.line == line)?;
    match (r.when, r.repeat) {
        (Some(t), Some(repeat)) if !r.done => {
            replace(text, line, |_| bullet_repeating(false, repeat.next_after(t, now), Some(repeat), &r.text, r.link.as_ref()))
        }
        _ => set_done(text, line, true),
    }
}

/// `text` with the reminder whose line is `line` (as `Row::line` has it)
/// edited and put in its place; `None` if no reminder, or more than one,
/// has that line now (the list changed meanwhile).
///
/// Ticking a repeating reminder moves it to its next time after `now`
/// (`complete`) rather than ticking it.
pub fn edit(text: &str, line: &str, edit: &Edit, now: NaiveDateTime) -> Option<String> {
    let found: Vec<usize> = text.lines().enumerate().filter(|(_, l)| l.trim_end() == line && checkbox(l).is_some()).map(|(i, _)| i + 1).collect();
    let [n] = found[..] else { return None };
    match edit {
        Edit::Done(true) => complete(text, n, now),
        Edit::Done(false) => set_done(text, n, false),
        Edit::Delete => remove(text, n),
        Edit::Text(words) => replace(text, n, |l| {
            let r = parse_line(l, n).expect("a reminder");
            match r.when {
                Some(t) => bullet_repeating(r.done, t, r.repeat, words, r.link.as_ref()),
                None => format!("- [{}] {}", if r.done { 'x' } else { ' ' }, words.split_whitespace().collect::<Vec<_>>().join(" ")),
            }
        }),
        Edit::When(t) => replace(text, n, |l| {
            let r = parse_line(l, n).expect("a reminder");
            bullet_repeating(r.done, *t, r.repeat, &r.text, r.link.as_ref())
        }),
        Edit::Repeat(repeat) => {
            let r = parse_line(text.lines().nth(n - 1)?, n)?;
            // A repeat needs a time: one with none gets the default's.
            let t = r.when.unwrap_or_else(|| default_time(now));
            replace(text, n, |_| bullet_repeating(r.done, t, *repeat, &r.text, r.link.as_ref()))
        }
    }
}

/// `text` with a new reminder of `words` at `when`, in its place.
pub fn add(text: &str, words: &str, when: NaiveDateTime) -> String {
    place(text, &bullet(false, when, words, None))
}

fn same(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n").trim_end_matches('\n') == b.replace("\r\n", "\n").trim_end_matches('\n')
}

/// Merges two versions of a list, both changed from `base`, reminder by
/// reminder, with no conflicts: `kept`'s order and lines, then every
/// change `other` made to `base`. The lines before the first reminder
/// merge as text (`merge_head`, which may leave conflicts).
pub fn merge(base: &str, kept: &str, other: &str, merge_head: impl FnOnce(&str, &str, &str) -> String) -> String {
    if kept == other || other == base {
        return kept.to_owned();
    }
    if kept == base {
        return other.to_owned();
    }
    let (b, k, o) = (split(base), split(kept), split(other));
    let eol = eol(kept);
    let mut units: Vec<String> = k.units.iter().map(|u| closed(u, eol)).collect();
    let taken = |units: &mut Vec<String>, unit: &str| units.iter().position(|u| same(u, unit)).map(|i| units.remove(i));
    // What `other` deleted or changed from `base` goes.
    let mut gone: Vec<&str> = b.units.clone();
    gone.retain(|u| !o.units.iter().any(|x| same(x, u)));
    for unit in &gone {
        taken(&mut units, unit);
    }
    // What `other` added or changed is placed, unless `kept` has it.
    let added = o.units.iter().filter(|u| !b.units.iter().any(|x| same(x, u)));
    for unit in added {
        if units.iter().any(|u| same(u, unit)) {
            continue;
        }
        let unit = closed(unit, eol);
        let at = slot(&units, &unit);
        units.insert(at, unit);
    }
    let head = if b.head == o.head || k.head == o.head {
        k.head
    } else if b.head == k.head {
        o.head
    } else {
        merge_head(&b.head, &k.head, &o.head)
    };
    let mut text = join(&head, &units);
    let open = |t: &str| !t.is_empty() && !t.ends_with('\n');
    if open(kept) && open(other) && text.ends_with('\n') {
        text.truncate(text.trim_end_matches(['\n', '\r']).len());
    }
    text
}

#[cfg(test)]
mod tests {

    #[test]
    fn just_due_within_the_window() {
        let text = "- [ ] 2026-11-06 08:00 Long ago\n- [ ] 2026-11-06 09:40 Just now\n- [x] 2026-11-06 09:50 Ticked\n- [ ] 2026-11-06 10:00 This minute\n- [ ] 2026-11-06 10:01 Coming\n- [ ] No time\n";
        let now = NaiveDateTime::parse_from_str("2026-11-06 10:00", TIME).unwrap();
        let found: Vec<String> = just_due(text, now, chrono::Duration::hours(1)).into_iter().map(|r| r.text).collect();
        assert_eq!(found, ["Just now", "This minute"]);
    }

    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, TIME).unwrap()
    }

    fn text_merge(_b: &str, k: &str, _o: &str) -> String {
        k.to_owned()
    }

    const LIST: &str = "# Reminders\n\n\
        - [ ] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))\n\
        - [ ] 2026-11-08 18:00 Water the plants\n\
        - [x] 2026-11-05 18:00 Pick up the dry cleaning\n";

    #[test]
    fn reads_a_reminder() {
        let r = parse(LIST);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].line, 3);
        assert!(!r[0].done);
        assert_eq!(r[0].when, Some(at("2026-11-07 09:00")));
        assert_eq!(r[0].text, "Call mom about the trip");
        assert_eq!(r[0].link, Some(DayLink { date: "2026-11-06".into(), anchor: Some("09:12".into()) }));
        assert!(r[2].done);
        assert_eq!(r[2].link, None);
    }

    #[test]
    fn a_time_it_cant_read_is_none() {
        let r = parse_line("- [ ] tomorrow Call mom", 1).unwrap();
        assert_eq!(r.when, None);
        assert_eq!(r.text, "tomorrow Call mom");
        assert_eq!(parse_line("- [ ] 2026-13-07 09:00 x", 1).unwrap().when, None);
        assert!(parse_line("- not a reminder", 1).is_none());
        assert!(parse_line("- [y] x", 1).is_none());
        assert!(parse_line("-[ ] x", 1).is_none());
        assert!(parse_line("- [X] 2026-11-07 09:00 x", 1).unwrap().done);
    }

    #[test]
    fn a_bullet_reads_back() {
        let link = DayLink { date: "2026-11-06".into(), anchor: Some("09:12".into()) };
        let line = bullet(false, at("2026-11-07 09:00"), "Call  mom\nabout the trip", Some(&link));
        assert_eq!(line, "- [ ] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))");
        let r = parse_line(&line, 1).unwrap();
        assert_eq!((r.text.as_str(), r.link), ("Call mom about the trip", Some(link)));
    }

    #[test]
    fn due_ones_are_open_and_past_their_time() {
        let due: Vec<String> = due(LIST, at("2026-11-07 09:00")).into_iter().map(|r| r.text).collect();
        assert_eq!(due, ["Call mom about the trip"]);
        assert!(super::due(LIST, at("2026-11-07 08:59")).is_empty());
    }

    #[test]
    fn a_new_reminder_goes_in_its_place() {
        let t = place(LIST, "- [ ] 2026-11-07 12:00 Lunch");
        assert_eq!(parse(&t).iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Call mom about the trip", "Lunch", "Water the plants", "Pick up the dry cleaning"]);
        let t = place(LIST, "- [ ] 2026-11-01 12:00 Early");
        assert!(t.starts_with("# Reminders\n\n- [ ] 2026-11-01 12:00 Early\n"));
        let t = place(LIST, "- [ ] 2026-12-01 12:00 Late");
        assert!(t.contains("Water the plants\n- [ ] 2026-12-01 12:00 Late\n- [x]"));
    }

    #[test]
    fn a_new_list_takes_its_first() {
        assert_eq!(place(NEW_LIST, "- [ ] 2026-11-07 09:00 x"), "- [ ] 2026-11-07 09:00 x\n");
        assert_eq!(place("# Reminders\n\n", "- [ ] 2026-11-07 09:00 x"), "# Reminders\n\n- [ ] 2026-11-07 09:00 x\n");
        assert_eq!(place("# R", "- [ ] 2026-11-07 09:00 x"), "# R\n- [ ] 2026-11-07 09:00 x\n");
    }

    #[test]
    fn crlf_stays() {
        let t = place("# R\r\n- [ ] 2026-11-08 09:00 b\r\n", "- [ ] 2026-11-07 09:00 a");
        assert_eq!(t, "# R\r\n- [ ] 2026-11-07 09:00 a\r\n- [ ] 2026-11-08 09:00 b\r\n");
    }

    #[test]
    fn ticking_moves_it_among_the_completed() {
        let t = set_done(LIST, 3, true).unwrap();
        assert_eq!(
            t,
            "# Reminders\n\n- [ ] 2026-11-08 18:00 Water the plants\n- [x] 2026-11-05 18:00 Pick up the dry cleaning\n\
             - [x] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))\n"
        );
        let back = set_done(&t, 5, false).unwrap();
        assert_eq!(back, LIST);
        assert_eq!(set_done(LIST, 1, true), None);
    }

    #[test]
    fn lines_under_a_reminder_move_with_it() {
        let t = "- [ ] 2026-11-07 09:00 a\n  the note\n- [ ] 2026-11-08 09:00 b\n";
        assert_eq!(set_done(t, 1, true).unwrap(), "- [ ] 2026-11-08 09:00 b\n- [x] 2026-11-07 09:00 a\n  the note\n");
        assert_eq!(remove(t, 1).unwrap(), "- [ ] 2026-11-08 09:00 b\n");
        assert_eq!(remove(t, 2), None);
    }

    #[test]
    fn a_changed_time_moves_it() {
        let t = replace(LIST, 3, |_| "- [ ] 2026-11-09 09:00 Call mom".into()).unwrap();
        assert!(t.contains("Water the plants\n- [ ] 2026-11-09 09:00 Call mom\n- [x]"));
    }

    #[test]
    fn one_without_a_time_stays_at_the_end_of_its_group() {
        let t = "- [ ] someday a\n- [x] 2026-11-01 09:00 b\n";
        assert_eq!(place(t, "- [ ] 2026-11-07 09:00 c"), "- [ ] 2026-11-07 09:00 c\n- [ ] someday a\n- [x] 2026-11-01 09:00 b\n");
        assert_eq!(place("- [ ] 2026-11-07 09:00 c\n- [x] 2026-11-01 09:00 b\n", "- [ ] someday a"), "- [ ] 2026-11-07 09:00 c\n- [ ] someday a\n- [x] 2026-11-01 09:00 b\n");
    }

    #[test]
    fn clearing_completed_keeps_the_rest() {
        assert_eq!(
            clear_completed(LIST),
            "# Reminders\n\n- [ ] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))\n- [ ] 2026-11-08 18:00 Water the plants\n"
        );
    }

    #[test]
    fn list_names() {
        assert_eq!(list_name("reminders/Reminders.md"), Some("Reminders"));
        assert_eq!(list_name("reminders/가족.md"), Some("가족"));
        assert_eq!(list_name("reminders/.x.md"), None);
        assert_eq!(list_name("reminders/a/b.md"), None);
        assert_eq!(list_name("reminders/a.txt"), None);
        assert_eq!(path(DEFAULT), "reminders/Default Reminders.md");
        assert_eq!(list_name("jobs/Jobs.md"), Some(JOBS));
        assert_eq!(path(JOBS), "jobs/Jobs.md");
        assert_eq!(list_name("reminders/@jobs.md"), None);
        assert_eq!(list_name("jobs/Other.md"), None);
        assert!(is_list(JOBS) && !is_name(JOBS));
    }

    #[test]
    fn merge_adds_from_both_sides() {
        let kept = place(LIST, "- [ ] 2026-11-07 12:00 From the pod");
        let other = place(LIST, "- [ ] 2026-11-07 10:00 From the phone");
        let m = merge(LIST, &kept, &other, text_merge);
        assert_eq!(
            parse(&m).iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["Call mom about the trip", "From the phone", "From the pod", "Water the plants", "Pick up the dry cleaning"]
        );
    }

    #[test]
    fn merge_a_tick_and_an_add() {
        let kept = place(LIST, "- [ ] 2026-11-07 12:00 New");
        let other = set_done(LIST, 3, true).unwrap();
        let m = merge(LIST, &kept, &other, text_merge);
        assert_eq!(
            m,
            "# Reminders\n\n- [ ] 2026-11-07 12:00 New\n- [ ] 2026-11-08 18:00 Water the plants\n- [x] 2026-11-05 18:00 Pick up the dry cleaning\n\
             - [x] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))\n"
        );
        // The other way round gives the same list.
        assert_eq!(merge(LIST, &other, &kept, text_merge), m);
    }

    #[test]
    fn merge_deletions_and_changes() {
        let kept = remove(LIST, 4).unwrap();
        let other = replace(LIST, 3, |_| "- [ ] 2026-11-09 09:00 Call mom".into()).unwrap();
        let m = merge(LIST, &kept, &other, text_merge);
        assert_eq!(m, "# Reminders\n\n- [ ] 2026-11-09 09:00 Call mom\n- [x] 2026-11-05 18:00 Pick up the dry cleaning\n");
    }

    #[test]
    fn merge_a_change_beats_a_deletion_and_both_changes_are_kept() {
        let kept = replace(LIST, 4, |_| "- [ ] 2026-11-08 19:00 Water the plants".into()).unwrap();
        let other = remove(LIST, 4).unwrap();
        assert!(merge(LIST, &kept, &other, text_merge).contains("19:00 Water"));
        assert!(merge(LIST, &other, &kept, text_merge).contains("19:00 Water"));
        let other = replace(LIST, 4, |_| "- [ ] 2026-11-08 20:00 Water the plants".into()).unwrap();
        let m = merge(LIST, &kept, &other, text_merge);
        assert!(m.contains("19:00 Water") && m.contains("20:00 Water"));
    }

    #[test]
    fn merge_the_same_change_once() {
        let kept = place(LIST, "- [ ] 2026-11-07 12:00 Same");
        let m = merge(LIST, &kept, &format!("{kept}"), text_merge);
        assert_eq!(m, kept);
        let other = format!("{}- [ ] 2026-12-01 00:00 Other\n", kept.replace("- [x] 2026-11-05 18:00 Pick up the dry cleaning\n", ""));
        let m = merge(LIST, &kept, &other, text_merge);
        assert_eq!(m.matches("Same").count(), 1);
        assert!(!m.contains("dry cleaning"));
    }

    #[test]
    fn merge_two_new_lists() {
        // Both devices made the default list before either synced.
        let kept = place(NEW_LIST, "- [ ] 2026-11-07 09:00 a");
        let other = place(NEW_LIST, "- [ ] 2026-11-06 09:00 b");
        let m = merge("", &kept, &other, |_, k, _| k.to_owned());
        assert_eq!(m, "- [ ] 2026-11-06 09:00 b\n- [ ] 2026-11-07 09:00 a\n");
    }

    #[test]
    fn sync_merges_a_list_by_reminders() {
        let kept = place(NEW_LIST, "- [ ] 2026-11-07 09:00 a");
        let other = place(NEW_LIST, "- [ ] 2026-11-06 09:00 b");
        assert!(crate::merge::merges_without_base("reminders/Reminders.md"));
        let m = crate::merge::merge("reminders/Reminders.md", "", &kept, &other);
        assert_eq!(m.text, "- [ ] 2026-11-06 09:00 b\n- [ ] 2026-11-07 09:00 a\n");
        assert!(m.conflicts.is_empty());
    }

    #[test]
    fn tidy_puts_reminders_in_order() {
        assert_eq!(tidy(LIST), LIST);
        let t = "# R\n- [x] 2026-11-01 09:00 done\n- [ ] 2026-11-08 09:00 b\n  note\n- [ ] later a\n- [ ] 2026-11-07 09:00 a";
        assert_eq!(tidy(t), "# R\n- [ ] 2026-11-07 09:00 a\n- [ ] 2026-11-08 09:00 b\n  note\n- [ ] later a\n- [x] 2026-11-01 09:00 done");
    }

    #[test]
    fn times_on_the_twelve_hour_clock() {
        assert_eq!(clock(at("2026-11-06 17:00"), true), "5:00 pm");
        assert_eq!(clock(at("2026-11-06 00:05"), true), "12:05 am");
        assert_eq!(clock(at("2026-11-06 12:30"), true), "12:30 pm");
        assert_eq!(clock(at("2026-11-06 09:00"), true), "9:00 am");
        assert_eq!(clock(at("2026-11-06 09:00"), false), "9:00");
        assert_eq!(label(at("2026-11-07 17:00"), at("2026-11-06 12:00"), true), "Tomorrow 5:00 pm");
        // The year only where the date alone could be another year's: next year and more than half a year away.
        assert_eq!(label(at("2027-01-04 09:00"), at("2026-11-06 12:00"), false), "Mon 4 Jan 9:00");
        assert_eq!(label(at("2027-07-01 09:00"), at("2026-11-06 12:00"), false), "Thu 1 Jul 2027 9:00");
        // Only the words: the file keeps the 24-hour time.
        let row = &rows("- [ ] 2026-11-06 18:00 tonight\n", at("2026-11-06 12:00"), true)[0];
        assert_eq!((row.label.as_str(), row.when.as_deref()), ("Today 6:00 pm", Some("2026-11-06 18:00")));
    }

    #[test]
    fn rows_in_groups_with_times_in_words() {
        let now = at("2026-11-06 12:00");
        let text = "- [ ] 2026-11-06 09:00 late ([context](../2026-11-05.md#09:12))\n- [ ] 2026-11-06 18:00 tonight\n- [ ] 2026-11-07 09:00 tomorrow\n- [ ] 2027-01-04 09:00 next year\n- [ ] someday\n- [x] 2026-11-01 09:00 done\n";
        let rows = rows(text, now, false);
        let got: Vec<_> = rows.iter().map(|r| (r.group, r.label.as_str(), r.text.as_str())).collect();
        assert_eq!(
            got,
            [
                ("overdue", "Today 9:00", "late"),
                ("today", "Today 18:00", "tonight"),
                ("tomorrow", "Tomorrow 9:00", "tomorrow"),
                ("later", "Mon 4 Jan 9:00", "next year"),
                ("no_time", "", "someday"),
                ("done", "Sun 1 Nov 9:00", "done"),
            ]
        );
        assert_eq!(rows[0].context.as_deref(), Some("2026-11-05.md#09:12"));
        assert_eq!(rows[0].line, "- [ ] 2026-11-06 09:00 late ([context](../2026-11-05.md#09:12))");
    }

    #[test]
    fn quick_times_for_the_chip() {
        let words = |now: &str| quick_times(at(now), false).into_iter().map(|q| format!("{} = {}", q.label, q.when)).collect::<Vec<_>>();
        // A Friday at noon.
        assert_eq!(
            words("2026-11-06 12:00"),
            [
                "Later today · Today 15:00 = 2026-11-06 15:00",
                "This evening · Today 18:00 = 2026-11-06 18:00",
                "Tomorrow · Tomorrow 9:00 = 2026-11-07 09:00",
                "Next week · Mon 9 Nov 9:00 = 2026-11-09 09:00",
            ]
        );
        // Late on a Monday: no later today or evening, and next week is a week on.
        assert_eq!(words("2026-11-09 22:30"), ["Tomorrow · Tomorrow 9:00 = 2026-11-10 09:00", "Next week · Mon 16 Nov 9:00 = 2026-11-16 09:00"]);
    }

    #[test]
    fn edits_find_the_reminder_by_its_line() {
        let line = "- [ ] 2026-11-07 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))";
        let t = edit(LIST, line, &Edit::When(at("2026-11-09 09:00")), at("2026-11-06 12:00")).unwrap();
        assert!(t.contains("Water the plants\n- [ ] 2026-11-09 09:00 Call mom about the trip ([context](../2026-11-06.md#09:12))\n- [x]"));
        let t = edit(LIST, line, &Edit::Text("Call dad".into()), at("2026-11-06 12:00")).unwrap();
        assert!(t.contains("- [ ] 2026-11-07 09:00 Call dad ([context](../2026-11-06.md#09:12))\n"));
        assert!(edit(LIST, line, &Edit::Done(true), at("2026-11-06 12:00")).unwrap().ends_with("([context](../2026-11-06.md#09:12))\n"));
        assert!(!edit(LIST, line, &Edit::Delete, at("2026-11-06 12:00")).unwrap().contains("Call mom"));
        // Gone or changed meanwhile: nothing.
        assert_eq!(edit(LIST, "- [ ] 2026-11-07 09:00 Call mom", &Edit::Delete, at("2026-11-06 12:00")), None);
        assert_eq!(edit(LIST, "# Reminders", &Edit::Delete, at("2026-11-06 12:00")), None);
        assert_eq!(add("", "Call mom", at("2026-11-07 09:00")), "- [ ] 2026-11-07 09:00 Call mom\n");
        assert_eq!(default_time(at("2026-11-30 22:00")), at("2026-12-01 09:00"));
    }

    #[test]
    fn a_repeat_reads_and_writes_back() {
        let r = parse_line("- [ ] 2026-11-09 09:00 Every Weekday Stand-up ([context](../2026-11-06.md#09:12))", 1).unwrap();
        assert_eq!((r.repeat, r.text.as_str()), (Some(Repeat::Weekday), "Stand-up"));
        assert_eq!(bullet_repeating(false, r.when.unwrap(), r.repeat, &r.text, r.link.as_ref()), "- [ ] 2026-11-09 09:00 every weekday Stand-up ([context](../2026-11-06.md#09:12))");
        for (words, repeat) in [("every day", Repeat::Day), ("every week", Repeat::Week), ("every month", Repeat::Month), ("every monday", Repeat::On(chrono::Weekday::Mon))] {
            let line = format!("- [ ] 2026-11-09 09:00 {words} x");
            assert_eq!(parse_line(&line, 1).unwrap().repeat, Some(repeat), "{words}");
            assert_eq!(repeat.words(), words);
        }
        // Not a repeat: other words, no time, or the words alone.
        assert_eq!(parse_line("- [ ] 2026-11-09 09:00 every other day x", 1).unwrap().repeat, None);
        assert_eq!(parse_line("- [ ] 2026-11-09 09:00 everyday x", 1).unwrap().repeat, None);
        assert_eq!(parse_line("- [ ] every day x", 1).unwrap().repeat, None);
        let alone = parse_line("- [ ] 2026-11-09 09:00 every day", 1).unwrap();
        assert_eq!((alone.repeat, alone.text.as_str()), (Some(Repeat::Day), ""));
    }

    #[test]
    fn next_times() {
        // 2026-11-06 is a Friday.
        let fri = at("2026-11-06 09:00");
        assert_eq!(Repeat::Day.next(fri), at("2026-11-07 09:00"));
        assert_eq!(Repeat::Weekday.next(fri), at("2026-11-09 09:00"));
        assert_eq!(Repeat::Week.next(fri), at("2026-11-13 09:00"));
        assert_eq!(Repeat::On(chrono::Weekday::Mon).next(fri), at("2026-11-09 09:00"));
        assert_eq!(Repeat::On(chrono::Weekday::Fri).next(fri), at("2026-11-13 09:00"));
        assert_eq!(Repeat::Month.next(at("2026-01-31 09:00")), at("2026-02-28 09:00"));
        assert_eq!(Repeat::Month.next(at("2026-12-15 09:00")), at("2027-01-15 09:00"));
        // Missed times are skipped: the first still to come.
        assert_eq!(Repeat::Day.next_after(at("2026-01-01 09:00"), at("2026-11-06 10:00")), at("2026-11-07 09:00"));
        assert_eq!(Repeat::Day.next_after(at("2026-11-06 09:00"), at("2026-11-06 08:00")), at("2026-11-07 09:00"));
        assert_eq!(Repeat::Weekday.next_after(at("2026-11-02 09:00"), at("2026-11-06 12:00")), at("2026-11-09 09:00"));
        assert_eq!(Repeat::Week.next_after(at("2026-10-02 09:00"), at("2026-11-06 09:00")), at("2026-11-13 09:00"));
        assert_eq!(Repeat::Month.next_after(at("2026-08-31 09:00"), at("2026-11-06 09:00")), at("2026-11-30 09:00"));
    }

    #[test]
    fn done_moves_a_repeating_one_on() {
        let now = at("2026-11-09 09:30");
        let text = "- [ ] 2026-11-09 09:00 every weekday Stand-up\n- [ ] 2026-11-09 18:00 Dinner\n";
        let t = edit(text, "- [ ] 2026-11-09 09:00 every weekday Stand-up", &Edit::Done(true), now).unwrap();
        assert_eq!(t, "- [ ] 2026-11-09 18:00 Dinner\n- [ ] 2026-11-10 09:00 every weekday Stand-up\n");
        // One that doesn't repeat is ticked.
        let t = edit(&t, "- [ ] 2026-11-09 18:00 Dinner", &Edit::Done(true), now).unwrap();
        assert_eq!(t, "- [ ] 2026-11-10 09:00 every weekday Stand-up\n- [x] 2026-11-09 18:00 Dinner\n");
        // Setting and clearing a repeat.
        let t = edit(&t, "- [x] 2026-11-09 18:00 Dinner", &Edit::Repeat(Some(Repeat::Day)), now).unwrap();
        assert!(t.contains("- [x] 2026-11-09 18:00 every day Dinner"));
        let t = edit(&t, "- [ ] 2026-11-10 09:00 every weekday Stand-up", &Edit::Repeat(None), now).unwrap();
        assert!(t.starts_with("- [ ] 2026-11-10 09:00 Stand-up\n"));
        // A repeat given to one with no time takes the default time.
        assert_eq!(edit("- [ ] someday\n", "- [ ] someday", &Edit::Repeat(Some(Repeat::Week)), now).unwrap(), "- [ ] 2026-11-10 09:00 every week someday\n");
        let rows = rows("- [ ] 2026-11-10 09:00 every weekday Stand-up\n", now, false);
        assert_eq!((rows[0].repeat.as_deref(), rows[0].text.as_str()), (Some("every weekday"), "Stand-up"));
    }
}
