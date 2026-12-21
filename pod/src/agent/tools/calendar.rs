//! The calendar guide's tool: the events in my calendars on a stretch of
//! days, past or to come (the developer, 2026-11-06: plan from inside my
//! log). It reads through the calendar tool's own access: the secret
//! addresses saved in settings, which the agent never sees or picks, and
//! the tool's parsing, so a day reads as its calendar section does. Read
//! only.
//!
//! And an event to add (the developer, 2026-12-09): the calendars are read
//! by a secret address, which can't write, and writing to Google's takes a
//! consent screen and their review of the app. So `draft_event` writes
//! nothing: it gives a link to Google Calendar's own new-event page with
//! the event filled in, which I open and save there, on any device. Google
//! only, as the calendars read are.

use std::io;

use chrono::{NaiveDate, NaiveTime};
use serde_json::{Map, Value, json};
use todayd_core::tools::{Context, calendar};

use super::{Lands, Bounds, Checked, Tool, fields, object, text};
use crate::server::PodJournal;

/// The most days one call lists.
const MAX_DAYS: i64 = 31;
/// How far from today a call may reach, either way.
const REACH_DAYS: i64 = 366;

pub struct ReadCalendar;

#[derive(Debug, PartialEq, Eq)]
pub struct CalendarCall {
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
}

impl Tool for ReadCalendar {
    fn name(&self) -> &'static str {
        "read_calendar"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Lists the events in my calendars on each day from one date to another (at most 31 days), past or to come, with their times in my time zone, as my day's calendar section lists them. Read only."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "from": { "type": "string", "description": "The first day, as YYYY-MM-DD." },
                "to": { "type": "string", "description": "The last day, as YYYY-MM-DD; the first day if left out." },
            }),
            &["from"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        Ok(Box::new(checked(input, bounds.today)?))
    }
}

/// `ReadCalendar`'s check, as its typed call.
fn checked(input: &Value, today: NaiveDate) -> Result<CalendarCall, String> {
    let fields = fields(input, &["from", "to"], "read_calendar")?;
    let from = date(fields, "from")?.ok_or("read_calendar takes from, the first day")?;
    let to = date(fields, "to")?.unwrap_or(from);
    if from > to {
        return Err("from comes after to".into());
    }
    if (to - from).num_days() >= MAX_DAYS {
        return Err(format!("At most {MAX_DAYS} days at a time: ask for a shorter stretch"));
    }
    if (today - from).num_days() > REACH_DAYS || (to - today).num_days() > REACH_DAYS {
        return Err("Only days within a year of today".into());
    }
    Ok(CalendarCall { from, to, today })
}

/// A date given as YYYY-MM-DD, past or to come.
fn date(fields: &Map<String, Value>, name: &str) -> Result<Option<NaiveDate>, String> {
    let Some(value) = fields.get(name) else { return Ok(None) };
    let text = value.as_str().ok_or_else(|| format!("{name} is a date, as YYYY-MM-DD"))?;
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == text)
        .map(Some)
        .ok_or_else(|| format!("{text} isn't a date as YYYY-MM-DD"))
}

/// A day in words for a label, from `today`: `today`, `tomorrow`, `Thu, Nov 12`.
fn words(day: NaiveDate, today: NaiveDate) -> String {
    use chrono::Datelike;
    match (day - today).num_days() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        _ if day.year() == today.year() => day.format("%a, %b %-d").to_string(),
        _ => day.format("%a, %b %-d, %Y").to_string(),
    }
}

impl Checked for CalendarCall {
    fn label(&self) -> String {
        if self.from == self.to {
            format!("looked at the calendar for {}", words(self.from, self.today))
        } else {
            format!("looked at the calendar from {} to {}", words(self.from, self.today), words(self.to, self.today))
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let Some(urls) = journal.tool_secret(&calendar::addresses_secret()) else {
            return Ok("No calendar is set up: its address is added in settings, under the calendar's settings.".into());
        };
        // Run on the blocking pool, inside the pod's runtime.
        let found = tokio::runtime::Handle::current().block_on(calendar::days(Context::new(None).http(), &urls, self.from, self.to));
        Ok(match found {
            Ok(days) => days.iter().map(|(date, events)| format!("<day date=\"{}\">\n{events}</day>\n", date.format("%Y-%m-%d %a"))).collect(),
            Err(e) => format!("The calendar couldn't be read: {e}"),
        })
    }
}

/// Google Calendar's page for a new event, filled in from the address.
const NEW_EVENT: &str = "https://calendar.google.com/calendar/render";
/// The most of a title, a place and the notes an event's link carries, in
/// characters: an address has room for no more.
const MAX_TITLE: usize = 200;
const MAX_PLACE: usize = 200;
const MAX_NOTES: usize = 1000;
/// How long an event with a start and no end lasts.
const USUAL_LENGTH: chrono::TimeDelta = chrono::TimeDelta::hours(1);

pub struct DraftEvent;

/// An event to add: on whole days (`start` to `end`, both in it), or from a
/// time to a time.
#[derive(Debug, PartialEq, Eq)]
pub struct EventDraft {
    title: String,
    when: When,
    place: String,
    notes: String,
    today: NaiveDate,
}

#[derive(Debug, PartialEq, Eq)]
enum When {
    Days(NaiveDate, NaiveDate),
    Times(chrono::NaiveDateTime, chrono::NaiveDateTime),
}

impl Tool for DraftEvent {
    fn name(&self) -> &'static str {
        "draft_event"
    }
    // Nothing is written, here or in the calendar: the link is mine to open and save.
    fn lands(&self) -> Lands {
        Lands::Read
    }
    fn in_talk_only(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Drafts an event for my Google Calendar: gives a link that opens Google Calendar's new-event page with the title, the time, the place and the notes filled in. Nothing is added until I open the link and save there. Times are as my calendar's clock reads them."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "title": { "type": "string", "description": "The event's title, as it should read in the calendar." },
                "date": { "type": "string", "description": "The day it starts, as YYYY-MM-DD." },
                "start": { "type": "string", "description": "When it starts, as HH:MM on a 24-hour clock. Leave out for an event that takes the whole day." },
                "end": { "type": "string", "description": "When it ends, as HH:MM; an hour after the start if left out. Only with start." },
                "end_date": { "type": "string", "description": "The day it ends, as YYYY-MM-DD, when that is another day: the last day of an all-day event, or the day of end." },
                "location": { "type": "string", "description": "Where it is, if I said." },
                "notes": { "type": "string", "description": "A line or two for the event's description, if any. Nothing private that I didn't ask to put there." },
            }),
            &["title", "date"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        Ok(Box::new(drafted(input, bounds.today)?))
    }
}

/// A time given as HH:MM.
fn time(fields: &Map<String, Value>, name: &str) -> Result<Option<NaiveTime>, String> {
    let Some(value) = fields.get(name) else { return Ok(None) };
    let given = value.as_str().ok_or_else(|| format!("{name} is a time, as HH:MM"))?;
    NaiveTime::parse_from_str(given, "%H:%M").ok().filter(|_| given.len() == 5).map(Some).ok_or_else(|| format!("{given} isn't a time as HH:MM, on a 24-hour clock"))
}

/// `DraftEvent`'s check, as its typed call.
fn drafted(input: &Value, today: NaiveDate) -> Result<EventDraft, String> {
    let fields = fields(input, &["title", "date", "start", "end", "end_date", "location", "notes"], "draft_event")?;
    let one_line = |name: &str, most: usize| -> Result<String, String> {
        let value = text(fields, name).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        if value.chars().count() > most { Err(format!("{name} is too long for an event's link: at most {most} characters")) } else { Ok(value) }
    };
    let title = one_line("title", MAX_TITLE)?;
    if title.is_empty() {
        return Err("draft_event takes a title".into());
    }
    let notes = text(fields, "notes").unwrap_or_default().trim().to_owned();
    if notes.chars().count() > MAX_NOTES {
        return Err(format!("notes is too long for an event's link: at most {MAX_NOTES} characters"));
    }
    let day = date(fields, "date")?.ok_or("draft_event takes date, the day it starts")?;
    let (start, end, last) = (time(fields, "start")?, time(fields, "end")?, date(fields, "end_date")?);
    if last.is_some_and(|last| last < day) {
        return Err("end_date comes before date".into());
    }
    let when = match (start, end) {
        (None, Some(_)) => return Err("end needs start: leave both out for an event that takes the whole day".into()),
        (None, None) => When::Days(day, last.unwrap_or(day)),
        (Some(start), end) => {
            let from = day.and_time(start);
            let to = match (end, last) {
                (None, None) => from + USUAL_LENGTH,
                (None, Some(_)) => return Err("end_date needs end, the time it ends that day".into()),
                (Some(end), Some(last)) => last.and_time(end),
                // An end at or before the start is the next day's: a dinner from 22:00 to 01:00.
                (Some(end), None) if end <= start => (day + chrono::Days::new(1)).and_time(end),
                (Some(end), None) => day.and_time(end),
            };
            if to <= from {
                return Err("The event ends before it starts".into());
            }
            When::Times(from, to)
        }
    };
    Ok(EventDraft { title, when, place: one_line("location", MAX_PLACE)?, notes, today })
}

impl EventDraft {
    /// When it is, in words: `Fri, Dec 11, 19:00 to 20:00`, `tomorrow, all day`.
    fn when_words(&self) -> String {
        match self.when {
            When::Days(from, to) if from == to => format!("{}, all day", words(from, self.today)),
            When::Days(from, to) => format!("{} to {}, all day", words(from, self.today), words(to, self.today)),
            When::Times(from, to) if from.date() == to.date() => format!("{}, {} to {}", words(from.date(), self.today), from.format("%H:%M"), to.format("%H:%M")),
            When::Times(from, to) => format!("{}, {} to {}, {}", words(from.date(), self.today), from.format("%H:%M"), words(to.date(), self.today), to.format("%H:%M")),
        }
    }

    /// The link to Google Calendar's new-event page with this event filled
    /// in. Its times carry no zone: Google reads them on my calendar's own
    /// clock, which is the one I meant, wherever the pod runs.
    fn link(&self) -> String {
        let dates = match self.when {
            // An all-day event ends on the day after its last, as Google counts it.
            When::Days(from, to) => format!("{}/{}", from.format("%Y%m%d"), (to + chrono::Days::new(1)).format("%Y%m%d")),
            When::Times(from, to) => format!("{}/{}", from.format("%Y%m%dT%H%M%S"), to.format("%Y%m%dT%H%M%S")),
        };
        let mut url = url::Url::parse(NEW_EVENT).expect("a fixed address");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("action", "TEMPLATE").append_pair("text", &self.title).append_pair("dates", &dates);
            if !self.place.is_empty() {
                query.append_pair("location", &self.place);
            }
            if !self.notes.is_empty() {
                query.append_pair("details", &self.notes);
            }
        }
        url.into()
    }
}

impl Checked for EventDraft {
    fn label(&self) -> String {
        format!("drafted an event: {}", self.title)
    }

    fn run(&self, _journal: &PodJournal) -> io::Result<String> {
        Ok(self.told())
    }

    fn own_link(&self) -> Option<String> {
        Some(self.link())
    }
}

impl EventDraft {
    /// What the model is told: the event in words, and its link to give me.
    fn told(&self) -> String {
        format!(
            "The event is drafted, not added: {}, {}.\nPut this link in your answer, as it is: [Add to Google Calendar: {}]({})\nIt opens Google Calendar with the event filled in; nothing is in my calendar until I save it there. Say so in a few words, with the day and the time, so I can check them before I press.",
            self.title,
            self.when_words(),
            self.title.replace(['[', ']'], ""),
            self.link()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 6).unwrap()
    }

    fn call(input: Value) -> Result<CalendarCall, String> {
        checked(&input, today())
    }

    #[test]
    fn days_to_come_and_past_ones_within_reach() {
        let today = today();
        let d = |n: i64| (today + chrono::Duration::days(n)).format("%Y-%m-%d").to_string();
        let one = call(json!({ "from": d(3) })).unwrap();
        assert_eq!((one.from, one.to), (today + chrono::Duration::days(3), today + chrono::Duration::days(3)));
        assert!(call(json!({ "from": d(-7), "to": d(0) })).is_ok());
        assert_eq!(call(json!({ "from": d(1) })).unwrap().label(), "looked at the calendar for tomorrow");
        let refused = |input: Value| call(input).err().unwrap_or_default();
        assert!(refused(json!({ "from": d(2), "to": d(1) })).contains("after"));
        assert!(refused(json!({ "from": d(0), "to": d(31) })).contains("At most"));
        assert!(refused(json!({ "from": d(400) })).contains("within a year"));
        assert!(refused(json!({ "from": "next friday" })).contains("isn't a date"));
        assert!(!refused(json!({ "to": d(1) })).is_empty());
        assert!(!refused(json!({ "from": d(1), "url": "https://example.com" })).is_empty());
    }

    #[test]
    fn an_event_is_drafted_as_a_link_to_google_calendars_new_event_page() {
        let draft = |input: Value| drafted(&input, today()).unwrap();
        // A dinner next week: its times as my calendar's clock reads them, no zone.
        let dinner = draft(json!({ "title": "Dinner with  Mina & Jo", "date": "2026-11-13", "start": "19:00", "end": "20:30", "location": "Hanok, Seoul", "notes": "Bring the book.\nTable for 3" }));
        assert_eq!(dinner.link(), "https://calendar.google.com/calendar/render?action=TEMPLATE&text=Dinner+with+Mina+%26+Jo&dates=20261113T190000%2F20261113T203000&location=Hanok%2C+Seoul&details=Bring+the+book.%0ATable+for+3");
        assert_eq!(dinner.when_words(), "Fri, Nov 13, 19:00 to 20:30");
        assert_eq!(dinner.label(), "drafted an event: Dinner with Mina & Jo");
        let told = dinner.told();
        assert!(told.contains("drafted, not added") && told.contains(&format!("[Add to Google Calendar: Dinner with Mina & Jo]({})", dinner.link())), "{told}");
        // No end: an hour. An end before the start: the next day's.
        assert_eq!(draft(json!({ "title": "Call", "date": "2026-11-07", "start": "09:30" })).when, When::Times(at(7, 9, 30), at(7, 10, 30)));
        let late = draft(json!({ "title": "Party", "date": "2026-11-07", "start": "22:00", "end": "01:00" }));
        assert_eq!(late.when, When::Times(at(7, 22, 0), at(8, 1, 0)));
        assert_eq!(late.when_words(), "tomorrow, 22:00 to Sun, Nov 8, 01:00");
        // No time: the whole day, which Google ends on the day after; a trip of three days.
        let off = draft(json!({ "title": "Day off", "date": "2026-11-06" }));
        assert!(off.link().ends_with("&dates=20261106%2F20261107"), "{}", off.link());
        assert_eq!(off.when_words(), "today, all day");
        let trip = draft(json!({ "title": "Kotor [trip]", "date": "2026-12-26", "end_date": "2026-12-28" }));
        assert!(trip.link().ends_with("&dates=20261226%2F20261229"), "{}", trip.link());
        assert!(trip.told().contains("[Add to Google Calendar: Kotor trip]("), "{}", trip.told());
        // Over two days by the clock.
        assert_eq!(draft(json!({ "title": "Flight", "date": "2026-11-07", "start": "23:10", "end": "06:40", "end_date": "2026-11-09" })).when, When::Times(at(7, 23, 10), at(9, 6, 40)));
    }

    #[test]
    fn an_event_that_cant_be_one_is_refused_with_why() {
        let refused = |input: Value| drafted(&input, today()).err().unwrap_or_default();
        assert!(refused(json!({ "date": "2026-11-07" })).contains("title"));
        assert!(refused(json!({ "title": "  ", "date": "2026-11-07" })).contains("title"));
        assert!(refused(json!({ "title": "Call" })).contains("date"));
        assert!(refused(json!({ "title": "Call", "date": "Friday" })).contains("isn't a date"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "start": "7pm" })).contains("isn't a time"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "start": "9:30" })).contains("isn't a time"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "end": "10:00" })).contains("needs start"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "end_date": "2026-11-06" })).contains("before"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "start": "09:00", "end_date": "2026-11-08" })).contains("needs end"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "start": "09:00", "end": "08:00", "end_date": "2026-11-07" })).contains("ends before"));
        assert!(refused(json!({ "title": "x".repeat(201), "date": "2026-11-07" })).contains("too long"));
        assert!(refused(json!({ "title": "Call", "date": "2026-11-07", "notes": "x".repeat(1001) })).contains("too long"));
        assert!(!refused(json!({ "title": "Call", "date": "2026-11-07", "calendar": "work" })).is_empty());
    }

    fn at(day: u32, hour: u32, minute: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap().and_hms_opt(hour, minute, 0).unwrap()
    }
}
