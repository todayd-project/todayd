//! `calendar` (docs/areas/templates.md, "Today's calendar"): the day's events
//! from the calendars at the secret iCal addresses saved in settings
//! (`calendar.ics_urls` in secrets.json, one address per line), merged, one
//! list item each, in this computer's time zone. "The day" is the day file's
//! calendar date, midnight to midnight.
//!
//! A feed is the whole calendar as one iCalendar (RFC 5545) file. It is
//! parsed here; repeating events are expanded with the `rrule` crate. Events
//! I declined and cancelled ones are left out.

use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rrule::{RRule, RRuleSet, Unvalidated};
use tokio::task::JoinSet;

use serde_json::Value;

use super::{
    Context, Fill, FillError, FillInput, Kind, Setting, Sink,
    inputs::{Input, InputKind},
};

/// The secret holding the addresses, one per line.
const SECRET: &str = "ics_urls";

pub struct Calendar;

#[async_trait]
impl Fill for Calendar {
    fn name(&self) -> &'static str {
        "calendar"
    }

    fn title(&self) -> &'static str {
        "Calendar"
    }

    fn settings(&self) -> Vec<Setting> {
        vec![Setting {
            key: SECRET,
            label: "Calendar addresses",
            help: "In Google Calendar: Settings, your calendar, Integrate calendar, \"Secret address in iCal format\"; \
                   several calendars go one per line. Anyone with an address can read that calendar; you can reset it there at any time.",
            kind: Kind::Lines,
            secret: true,
            default: Value::Null,
        }]
    }

    fn check(&self, _key: &str, value: Value) -> Result<Value, String> {
        let lines: Vec<&str> = value.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        Ok(addresses(&lines.join("\n"))?.into_iter().map(Value::String).collect())
    }

    /// How many days the section lists, from the day it is on.
    fn inputs(&self) -> Vec<Input> {
        vec![Input { key: "days", help: "How many days to list, from the day itself, 1 to 14; 1 (the day alone) without it.", kind: InputKind::Number { min: 1, max: MAX_DAYS } }]
    }

    async fn fill(&self, input: FillInput, ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        let urls = ctx.secret(SECRET).and_then(|s| addresses(&s).ok()).unwrap_or_default();
        if urls.is_empty() {
            return Err(FillError::Config("Add your calendar's secret iCal address in settings".to_owned()));
        }
        let date = NaiveDate::parse_from_str(&input.date, "%Y-%m-%d")
            .map_err(|_| FillError::Failed(format!("Not a date: {}", input.date)))?;
        let days = input.config.get("days").and_then(Value::as_u64).map_or(1, |n| n.clamp(1, u64::from(MAX_DAYS)));
        let last = date + Duration::days(days as i64 - 1);
        let feeds = fetch_all(ctx.http(), urls).await?;
        let listed = bodies(&feeds, date, last, local_zone());
        out.push(&super::shortened(&stretch(&listed), input.max_lines, if days == 1 { "events" } else { "lines" }));
        Ok(())
    }
}

/// The most days a section lists (`days`).
const MAX_DAYS: u32 = 14;

/// A section's body for the days `listed`: one day's events as they are;
/// several days each under its date, `**Thu, Nov 12**`.
fn stretch(listed: &[(NaiveDate, String)]) -> String {
    match listed {
        [(_, body)] => body.clone(),
        days => days.iter().map(|(date, body)| format!("**{}**\n{body}", date.format("%a, %b %-d"))).collect(),
    }
}

/// The events of each day from `from` to `to`, listed as the section lists
/// a day's, from the calendars at the addresses in `urls` (the secret as
/// saved: one per line). For the agent's calendar tool on the pod: read
/// only, the addresses never leaving this crate.
pub async fn days(http: &reqwest::Client, urls: &str, from: NaiveDate, to: NaiveDate) -> Result<Vec<(NaiveDate, String)>, FillError> {
    let urls = addresses(urls).map_err(FillError::Config)?;
    if urls.is_empty() {
        return Err(FillError::Config("Add your calendar's secret iCal address in settings".to_owned()));
    }
    Ok(bodies(&fetch_all(http, urls).await?, from, to, local_zone()))
}

/// The most days one call of the agent's calendar tool lists.
const ASKED_MOST: i64 = 31;
/// How far from today a call may reach, either way.
const ASKED_REACH: i64 = 366;

/// The days a `read_calendar` call asks for, from its `fields` (`from`,
/// and `to`, the same day when left out), or why it is refused, in words
/// for the model: at most 31 days, within a year of `today`. The agent's
/// tool on the pod and a local journal's take the same call.
pub fn asked(fields: &serde_json::Map<String, Value>, today: NaiveDate) -> Result<(NaiveDate, NaiveDate), String> {
    let from = asked_date(fields, "from")?.ok_or("read_calendar takes from, the first day")?;
    let to = asked_date(fields, "to")?.unwrap_or(from);
    if from > to {
        return Err("from comes after to".into());
    }
    if (to - from).num_days() >= ASKED_MOST {
        return Err(format!("At most {ASKED_MOST} days at a time: ask for a shorter stretch"));
    }
    if (today - from).num_days() > ASKED_REACH || (to - today).num_days() > ASKED_REACH {
        return Err("Only days within a year of today".into());
    }
    Ok((from, to))
}

/// The field `name` of a call as a date given as YYYY-MM-DD, past or to
/// come, if it is there.
pub fn asked_date(fields: &serde_json::Map<String, Value>, name: &str) -> Result<Option<NaiveDate>, String> {
    let Some(value) = fields.get(name) else { return Ok(None) };
    let text = value.as_str().ok_or_else(|| format!("{name} is a date, as YYYY-MM-DD"))?;
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().filter(|d| d.format("%Y-%m-%d").to_string() == text).map(Some).ok_or_else(|| format!("{text} isn't a date as YYYY-MM-DD"))
}

/// The days `days` listed, as the agent's calendar tool answers: each
/// under its date.
pub fn for_agent(days: &[(NaiveDate, String)]) -> String {
    days.iter().map(|(date, events)| format!("<day date=\"{}\">\n{events}</day>\n", date.format("%Y-%m-%d %a"))).collect()
}

/// The secret holding the calendar's addresses, as kept in secrets.json.
pub fn addresses_secret() -> String {
    super::secret_key("calendar", SECRET)
}

/// Each calendar's feed, with its address, in the order given.
async fn fetch_all(http: &reqwest::Client, urls: Vec<String>) -> Result<Vec<(String, String)>, FillError> {
    let count = urls.len();
    // Fetched side by side; dropping the set (the run stopped) aborts them.
    let mut fetches = JoinSet::new();
    for (i, url) in urls.into_iter().enumerate() {
        let http = http.clone();
        fetches.spawn(async move { (i, fetch(&http, &url, &which(i, count)).await.map(|text| (text, url))) });
    }
    let mut feeds = Vec::new();
    while let Some(joined) = fetches.join_next().await {
        let (i, feed) = joined.map_err(|_| FillError::Failed("A calendar fetch stopped unexpectedly".to_owned()))?;
        feeds.push((i, feed?));
    }
    feeds.sort_by_key(|(i, _)| *i);
    Ok(feeds.into_iter().map(|(_, feed)| feed).collect())
}

/// Each day's list of events from `from` to `to`, in the time zone `zone`.
fn bodies(feeds: &[(String, String)], from: NaiveDate, to: NaiveDate, zone: Tz) -> Vec<(NaiveDate, String)> {
    let events: Vec<Vec<Event>> = feeds.iter().map(|(text, url)| parse(text, owner(url).as_deref(), zone)).collect();
    from.iter_days()
        .take_while(|d| *d <= to)
        .map(|date| {
            let day = Day::new(date, zone);
            let mut seen = HashSet::new();
            let mut found: Vec<Occurrence> = events
                .iter()
                .flat_map(|events| day.occurrences(events))
                // An invitation shows in each calendar it is on.
                .filter(|o| seen.insert((o.uid.clone(), o.when.clone())))
                .collect();
            found.sort_by(|a, b| a.when.cmp(&b.when).then_with(|| a.title.cmp(&b.title)));
            (date, day.body(&found))
        })
        .collect()
}


/// The addresses in `text`, one per line (blank lines skipped). `webcal://`
/// addresses, as Apple's calendars give them, are fetched over HTTPS.
fn addresses(text: &str) -> Result<Vec<String>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let line = match line.strip_prefix("webcal://") {
                Some(rest) => format!("https://{rest}"),
                None => line.to_owned(),
            };
            match reqwest::Url::parse(&line) {
                Ok(url) if matches!(url.scheme(), "https" | "http") && url.has_host() => Ok(line),
                _ => Err(format!("Not a web address: {line}")),
            }
        })
        .collect()
}

/// How errors name the calendar: by its place in the list when there are
/// several, never by its address, which is a secret.
fn which(i: usize, count: usize) -> String {
    if count == 1 { "Your calendar's address".to_owned() } else { format!("Calendar address {} of {count}", i + 1) }
}

async fn fetch(http: &reqwest::Client, url: &str, which: &str) -> Result<String, FillError> {
    let network = |e: reqwest::Error| {
        FillError::Network(
            if e.is_timeout() {
                "the calendar didn't answer in time"
            } else if e.is_connect() {
                "can't reach the calendar"
            } else {
                "the calendar's answer broke off"
            }
            .to_owned(),
        )
    };
    let response = http.get(url).send().await.map_err(network)?;
    let status = response.status();
    // Google answers 404 for an address that was reset.
    if status.is_client_error() {
        return Err(FillError::Config(format!(
            "{which} no longer works (it may have been reset); set it again in settings"
        )));
    }
    if !status.is_success() {
        return Err(FillError::Network(format!("the calendar answered {status}")));
    }
    let text = response.text().await.map_err(network)?;
    if !text.trim_start_matches('\u{feff}').trim_start().starts_with("BEGIN:VCALENDAR") {
        return Err(FillError::Config(format!(
            "{which} doesn't give a calendar; use the secret address in iCal format"
        )));
    }
    Ok(text)
}

/// Whose calendar a Google address is: the calendar id in
/// `.../calendar/ical/<id>/private-.../basic.ics`, when it is an email
/// address. Used to leave out events that person declined.
fn owner(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("/ical/")?;
    let id = percent_decoded(rest.split('/').next()?)?;
    id.contains('@').then(|| id.to_lowercase())
}

fn percent_decoded(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut iter = s.bytes();
    while let Some(b) = iter.next() {
        if b == b'%' {
            let hex = [iter.next()?, iter.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

/// This computer's time zone; UTC if it can't be told. `TZ` comes first, as
/// it does for chrono's `Local`: a pod is told its zone there (at the
/// unlock, or by its container), and its `/etc/localtime` says UTC.
fn local_zone() -> Tz {
    zone_from(std::env::var("TZ").ok().as_deref(), || iana_time_zone::get_timezone().ok())
}

/// The zone `tz` (the environment's `TZ`) names, else the system's.
fn zone_from(tz: Option<&str>, system: impl FnOnce() -> Option<String>) -> Tz {
    tz.and_then(|name| name.trim_start_matches(':').parse().ok())
        .or_else(|| system()?.parse().ok())
        .unwrap_or(Tz::UTC)
}

/// A start, end or excluded date as the feed gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stamp {
    /// An all-day event's day.
    Date(NaiveDate),
    Time(DateTime<rrule::Tz>),
}

impl Stamp {
    /// The point in time the expansion uses. All-day dates are expanded as
    /// midnight UTC, so they come back as the same dates in any zone.
    fn instant(self) -> DateTime<rrule::Tz> {
        match self {
            Self::Date(d) => rrule::Tz::UTC.from_utc_datetime(&d.and_time(Default::default())),
            Self::Time(t) => t,
        }
    }
}

/// One `VEVENT`: a single event, a repeating one, or one changed occurrence
/// of a repeating one (`recurrence_id`).
#[derive(Debug, Default)]
struct Event {
    uid: String,
    title: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    duration: Option<Duration>,
    rrules: Vec<String>,
    rdates: Vec<Stamp>,
    exdates: Vec<Stamp>,
    recurrence_id: Option<Stamp>,
    /// Cancelled, or declined by the calendar's owner.
    skipped: bool,
}

impl Event {
    fn length(&self, start: Stamp) -> Duration {
        let length = match (start, self.end) {
            (Stamp::Date(s), Some(Stamp::Date(e))) => e - s,
            (Stamp::Time(s), Some(Stamp::Time(e))) => e - s,
            _ => self.duration.unwrap_or(match start {
                Stamp::Date(_) => Duration::days(1),
                Stamp::Time(_) => Duration::zero(),
            }),
        };
        length.max(Duration::zero())
    }
}

/// The events in a feed. Floating times (no zone) are read in `zone`;
/// `owner` is whose declined invitations to leave out.
fn parse(text: &str, owner: Option<&str>, zone: Tz) -> Vec<Event> {
    let mut events = Vec::new();
    let mut event: Option<Event> = None;
    // Components nested in an event (its alarms) don't describe it.
    let mut nested = 0;
    for line in unfolded(text) {
        let Some((name, params, value)) = content_line(&line) else { continue };
        let param = |key: &str| params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        match (name.as_str(), event.as_mut()) {
            ("BEGIN", None) if value.eq_ignore_ascii_case("VEVENT") => event = Some(Event::default()),
            ("BEGIN", Some(_)) => nested += 1,
            ("END", Some(_)) if nested > 0 => nested -= 1,
            ("END", Some(_)) => events.extend(event.take()),
            (_, Some(_)) if nested > 0 => {}
            (_, None) => {}
            (name, Some(e)) => {
                let stamp = |v: &str| stamp(v, param("TZID"), param("VALUE"), zone);
                match name {
                    "UID" => e.uid = value.to_owned(),
                    "SUMMARY" => e.title = unescaped(value),
                    "DTSTART" => e.start = stamp(value),
                    "DTEND" => e.end = stamp(value),
                    "DURATION" => e.duration = duration(value),
                    "RRULE" => e.rrules.push(value.to_owned()),
                    "RDATE" => e.rdates.extend(value.split(',').filter_map(stamp)),
                    "EXDATE" => e.exdates.extend(value.split(',').filter_map(stamp)),
                    "RECURRENCE-ID" => e.recurrence_id = stamp(value),
                    "STATUS" if value.eq_ignore_ascii_case("CANCELLED") => e.skipped = true,
                    "ATTENDEE"
                        if owner.is_some_and(|o| {
                            value.get(..7).is_some_and(|m| m.eq_ignore_ascii_case("mailto:"))
                                && value[7..].eq_ignore_ascii_case(o)
                        }) && param("PARTSTAT").is_some_and(|p| p.eq_ignore_ascii_case("DECLINED")) =>
                    {
                        e.skipped = true
                    }
                    _ => {}
                }
            }
        }
    }
    events
}

/// The feed's lines with folded lines (continued on lines starting with a
/// space or tab) joined.
fn unfolded(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

/// A content line's parameters, `(KEY, value)`.
type Params = Vec<(String, String)>;

/// `NAME;KEY=VALUE;KEY="VA:LUE":value` as the name (upper case), its
/// parameters (keys upper case, quotes removed) and the value.
fn content_line(line: &str) -> Option<(String, Params, &str)> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some(i),
            _ => {}
        }
        None
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.to_ascii_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_owned()))
        .collect();
    Some((name, params, value))
}

/// A text value with its escapes undone; line breaks become spaces, since a
/// title is shown on one line.
fn unescaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            },
            (c, false) => out.push(c),
        }
    }
    out.trim().to_owned()
}

/// A date (`20261022`) or time (`20261022T090000`, `...Z` for UTC) in the
/// zone `tzid`, else in `zone`. A time that a clock change skips is moved
/// an hour later.
fn stamp(value: &str, tzid: Option<&str>, kind: Option<&str>, zone: Tz) -> Option<Stamp> {
    let value = value.trim();
    if kind.is_some_and(|k| k.eq_ignore_ascii_case("DATE")) || value.len() == 8 {
        return NaiveDate::parse_from_str(value, "%Y%m%d").ok().map(Stamp::Date);
    }
    let (local, utc) = match value.strip_suffix('Z') {
        Some(v) => (v, true),
        None => (value, false),
    };
    let naive = NaiveDateTime::parse_from_str(local, "%Y%m%dT%H%M%S").ok()?;
    let tz = if utc {
        rrule::Tz::UTC
    } else {
        // Outlook names zones its own way ("Pacific Standard Time"); those
        // are read as this computer's zone.
        rrule::Tz::Tz(tzid.and_then(|t| t.trim_start_matches('/').parse().ok()).unwrap_or(zone))
    };
    let time = tz.from_local_datetime(&naive).earliest().or_else(|| tz.from_local_datetime(&(naive + Duration::hours(1))).earliest())?;
    Some(Stamp::Time(time))
}

/// `P1D`, `PT1H30M`, `P2W` and the like; negative durations are ignored.
fn duration(value: &str) -> Option<Duration> {
    let rest = value.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut seconds, mut number, mut in_time) = (0i64, 0i64, false);
    for c in rest.chars() {
        match c {
            '0'..='9' => number = number * 10 + i64::from(c.to_digit(10)?),
            'T' => in_time = true,
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let unit = match (c, in_time) {
                    ('W', false) => 7 * 86400,
                    ('D', false) => 86400,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
                seconds += number * unit;
                number = 0;
            }
            _ => return None,
        }
    }
    Some(Duration::seconds(seconds))
}

/// When an occurrence happens on the day. All-day events sort first.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum When {
    AllDay,
    Timed { start: DateTime<Utc>, end: DateTime<Utc> },
}

#[derive(Debug, Clone, PartialEq)]
struct Occurrence {
    uid: String,
    title: String,
    when: When,
}

/// The day being filled: its date and its bounds in the time zone shown.
struct Day {
    date: NaiveDate,
    zone: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

impl Day {
    fn new(date: NaiveDate, zone: Tz) -> Self {
        let midnight = |d: NaiveDate| {
            // A zone whose clocks skip midnight starts that day at 01:00.
            (0..3)
                .find_map(|h| zone.from_local_datetime(&d.and_hms_opt(h, 0, 0)?).earliest())
                .expect("a day has one of its first hours")
                .with_timezone(&Utc)
        };
        let next = date.succ_opt().expect("a date before the end of time");
        Self { date, zone, start: midnight(date), end: midnight(next) }
    }

    /// The day's occurrences of `events`, unsorted.
    fn occurrences(&self, events: &[Event]) -> Vec<Occurrence> {
        // Occurrences of repeating events that were changed or cancelled;
        // their changed versions are events of their own.
        let changed: HashSet<(&str, DateTime<rrule::Tz>)> = events
            .iter()
            .filter_map(|e| Some((e.uid.as_str(), e.recurrence_id?.instant())))
            .collect();
        let mut found = Vec::new();
        for event in events.iter().filter(|e| !e.skipped) {
            let Some(start) = event.start else { continue };
            let length = event.length(start);
            let starts = if event.recurrence_id.is_some() || (event.rrules.is_empty() && event.rdates.is_empty()) {
                vec![start]
            } else {
                self.expand(event, start, length)
                    .into_iter()
                    .filter(|s| !changed.contains(&(event.uid.as_str(), s.instant())))
                    .collect()
            };
            for s in starts {
                if let Some(when) = self.when(s, length) {
                    let title = if event.title.is_empty() { "(No title)".to_owned() } else { event.title.clone() };
                    found.push(Occurrence { uid: event.uid.clone(), title, when });
                }
            }
        }
        found
    }

    /// When an occurrence starting at `start` falls on the day, if it does.
    fn when(&self, start: Stamp, length: Duration) -> Option<When> {
        match start {
            Stamp::Date(d) => {
                let days = length.num_days().max(1);
                (d <= self.date && self.date < d + Duration::days(days)).then_some(When::AllDay)
            }
            Stamp::Time(t) => {
                let (start, end) = (t.with_timezone(&Utc), t.with_timezone(&Utc) + length);
                let overlaps = start < self.end && (end > self.start || (start == end && start >= self.start));
                overlaps.then_some(When::Timed { start, end })
            }
        }
    }

    /// The starts of a repeating event's occurrences that may fall on the
    /// day. A rule the `rrule` crate can't read gives no occurrences.
    fn expand(&self, event: &Event, start: Stamp, length: Duration) -> Vec<Stamp> {
        let dt_start = start.instant();
        let rules: Option<Vec<_>> = event.rrules.iter().map(|r| rule(r, start, self.zone)).collect();
        let Some(rules) = rules else { return Vec::new() };
        let mut set = RRuleSet::new(dt_start);
        if rules.is_empty() {
            // Only RDATEs: the start is an occurrence too.
            set = set.rdate(dt_start);
        }
        for rule in rules {
            // A rule ending before it starts has no occurrences.
            if let Ok(rule) = rule.validate(dt_start) {
                set = set.rrule(rule);
            }
        }
        for rdate in &event.rdates {
            set = set.rdate(rdate.instant());
        }
        for exdate in &event.exdates {
            set = set.exdate(exdate.instant());
        }
        let (from, to) = match start {
            Stamp::Date(_) => {
                let midnight = Stamp::Date(self.date).instant();
                (midnight - length.max(Duration::days(1)), midnight + Duration::days(1))
            }
            Stamp::Time(_) => (self.start.with_timezone(&rrule::Tz::UTC) - length, self.end.with_timezone(&rrule::Tz::UTC)),
        };
        let from = from - Duration::seconds(1);
        set.after(from)
            .before(to)
            .all(1000)
            .dates
            .into_iter()
            .map(|t| match start {
                Stamp::Date(_) => Stamp::Date(t.with_timezone(&Utc).date_naive()),
                Stamp::Time(_) => Stamp::Time(t),
            })
            .collect()
    }

    /// The section body: one list item per occurrence, or a line saying
    /// there are none.
    fn body(&self, events: &[Occurrence]) -> String {
        if events.is_empty() {
            return "No events.\n".to_owned();
        }
        let time = |t: &DateTime<Utc>| t.with_timezone(&self.zone).format("%H:%M").to_string();
        events
            .iter()
            .map(|o| match &o.when {
                When::AllDay => format!("- All day: {}\n", o.title),
                When::Timed { start, end } if start == end => format!("- {} {}\n", time(start), o.title),
                When::Timed { start, end } => {
                    // Parts of the event on other days show as "…".
                    let from = if *start < self.start { "…".to_owned() } else { time(start) };
                    let to = if *end > self.end { "…".to_owned() } else { time(end) };
                    format!("- {from}–{to} {}\n", o.title)
                }
            })
            .collect()
    }
}

/// An `RRULE` value, with its `UNTIL` made UTC as the `rrule` crate wants
/// it: Google gives a date for all-day events, and some feeds give a time
/// in the event's zone.
fn rule(value: &str, start: Stamp, zone: Tz) -> Option<RRule<Unvalidated>> {
    let mut until = None;
    let rest: Vec<&str> = value
        .split(';')
        .filter(|part| match part.split_once('=') {
            Some((key, v)) if key.eq_ignore_ascii_case("UNTIL") => {
                until = Some(v);
                false
            }
            _ => true,
        })
        .collect();
    let mut rule: RRule<Unvalidated> = rest.join(";").parse().ok()?;
    if let Some(until) = until {
        let tz = match start {
            Stamp::Time(t) => t.timezone(),
            Stamp::Date(_) => rrule::Tz::UTC,
        };
        let tzid = match tz {
            rrule::Tz::Tz(tz) => Some(tz.name()),
            rrule::Tz::Local(_) => None,
        };
        let end = match stamp(until, tzid, None, zone)? {
            // The whole of the last day counts.
            Stamp::Date(d) => match start {
                Stamp::Date(_) => Stamp::Date(d).instant(),
                Stamp::Time(_) => tz.from_local_datetime(&d.and_hms_opt(23, 59, 59)?).latest()?,
            },
            Stamp::Time(t) => t,
        };
        rule = rule.until(end.with_timezone(&rrule::Tz::UTC));
    }
    Some(rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEOUL: Tz = chrono_tz::Asia::Seoul;
    const OWNER: &str = "https://calendar.google.com/calendar/ical/me%40gmail.com/private-0123abc/basic.ics";

    /// Shaped like a Google Calendar feed. 2026-10-22 is a Thursday.
    const FEED: &str = "BEGIN:VCALENDAR\r
PRODID:-//Google Inc//Google Calendar 70.9054//EN\r
VERSION:2.0\r
X-WR-CALNAME:me@gmail.com\r
X-WR-TIMEZONE:Asia/Seoul\r
BEGIN:VTIMEZONE\r
TZID:Asia/Seoul\r
BEGIN:STANDARD\r
TZOFFSETFROM:+0900\r
TZOFFSETTO:+0900\r
DTSTART:19700101T000000\r
END:STANDARD\r
END:VTIMEZONE\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T110000\r
DTEND;TZID=Asia/Seoul:20261022T113000\r
UID:dentist@google.com\r
SUMMARY:Dentist\\, check-up and a title long enough that Google folds it on\r
 to a second line\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:This is an event reminder\r
TRIGGER:-P0DT0H10M0S\r
END:VALARM\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=America/New_York:20260107T200000\r
DTEND;TZID=America/New_York:20260107T203000\r
RRULE:FREQ=WEEKLY;UNTIL=20261231T045959Z;BYDAY=MO,WE\r
UID:standup@google.com\r
SUMMARY:Standup with New York\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261001T140000\r
DTEND;TZID=Asia/Seoul:20261001T150000\r
RRULE:FREQ=WEEKLY;BYDAY=TH\r
UID:review@google.com\r
SUMMARY:Review\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T160000\r
DTEND;TZID=Asia/Seoul:20261022T170000\r
RECURRENCE-ID;TZID=Asia/Seoul:20261022T140000\r
UID:review@google.com\r
SUMMARY:Review (moved)\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART:20260901T000000Z\r
DTEND:20260901T003000Z\r
RRULE:FREQ=DAILY\r
EXDATE:20261022T000000Z\r
UID:skipped-today@google.com\r
SUMMARY:Daily, but not today\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261015T080000\r
DTEND;TZID=Asia/Seoul:20261015T083000\r
RRULE:FREQ=WEEKLY\r
UID:gym@google.com\r
SUMMARY:Gym\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T080000\r
DTEND;TZID=Asia/Seoul:20261022T083000\r
RECURRENCE-ID;TZID=Asia/Seoul:20261022T080000\r
STATUS:CANCELLED\r
UID:gym@google.com\r
SUMMARY:Gym\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T120000\r
DTEND;TZID=Asia/Seoul:20261022T130000\r
UID:lunch@google.com\r
ORGANIZER;CN=Kim:mailto:kim@example.com\r
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=DECLINED;CN=me@gm\r
 ail.com;X-NUM-GUESTS=0:mailto:me@gmail.com\r
ATTENDEE;PARTSTAT=ACCEPTED:mailto:kim@example.com\r
SUMMARY:Lunch I declined\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T150000\r
DTEND;TZID=Asia/Seoul:20261022T153000\r
UID:call@google.com\r
ATTENDEE;PARTSTAT=ACCEPTED:mailto:me@gmail.com\r
ATTENDEE;PARTSTAT=DECLINED:mailto:kim@example.com\r
SUMMARY:Call Kim declined\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:20000412\r
DTEND;VALUE=DATE:20000413\r
RRULE:FREQ=YEARLY\r
UID:birthday@google.com\r
SUMMARY:Not today's birthday\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:19801022\r
DTEND;VALUE=DATE:19801023\r
RRULE:FREQ=YEARLY\r
UID:mom@google.com\r
SUMMARY:Mom's birthday\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:20261020\r
DTEND;VALUE=DATE:20261024\r
UID:conference@google.com\r
SUMMARY:Conference\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:20261001\r
RRULE:FREQ=DAILY;UNTIL=20261021\r
UID:ended@google.com\r
SUMMARY:Ended yesterday\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261021T220000\r
DTEND;TZID=Asia/Seoul:20261022T010000\r
UID:late@google.com\r
SUMMARY:Since last night\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T230000\r
DURATION:PT2H\r
UID:night@google.com\r
SUMMARY:Into tomorrow\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261022T183000\r
DTEND;TZID=Asia/Seoul:20261022T183000\r
UID:reminder@google.com\r
SUMMARY:\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Asia/Seoul:20261023T090000\r
DTEND;TZID=Asia/Seoul:20261023T100000\r
UID:tomorrow@google.com\r
SUMMARY:Tomorrow\r
END:VEVENT\r
END:VCALENDAR\r
";

    fn body_for(feed: &str, date: &str, zone: Tz) -> String {
        let day = Day::new(NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(), zone);
        let mut events = day.occurrences(&parse(feed, owner(OWNER).as_deref(), zone));
        events.sort_by(|a, b| a.when.cmp(&b.when).then_with(|| a.title.cmp(&b.title)));
        day.body(&events)
    }

    #[test]
    fn lists_each_day_of_a_stretch_as_the_section_does() {
        let feeds = [(FEED.to_owned(), OWNER.to_owned())];
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        let listed = bodies(&feeds, day("2026-10-21"), day("2026-10-23"), SEOUL);
        let dates: Vec<NaiveDate> = listed.iter().map(|(d, _)| *d).collect();
        assert_eq!(dates, [day("2026-10-21"), day("2026-10-22"), day("2026-10-23")]);
        for (date, body) in &listed {
            assert_eq!(body, &body_for(FEED, &date.to_string(), SEOUL), "{date}");
        }
    }

    #[test]
    fn lists_the_days_events() {
        // The standup is on Wednesdays at 20:00 in New York: 10:00 the next
        // morning in Seoul in January (EST), 09:00 in October (EDT).
        assert_eq!(
            body_for(FEED, "2026-10-22", SEOUL),
            "- All day: Conference\n\
             - All day: Mom's birthday\n\
             - …–01:00 Since last night\n\
             - 09:00–09:30 Standup with New York\n\
             - 11:00–11:30 Dentist, check-up and a title long enough that Google folds it onto a second line\n\
             - 15:00–15:30 Call Kim declined\n\
             - 16:00–17:00 Review (moved)\n\
             - 18:30 (No title)\n\
             - 23:00–… Into tomorrow\n"
        );
    }

    #[test]
    fn times_follow_the_zone_shown() {
        let utc = body_for(FEED, "2026-10-22", Tz::UTC);
        // 2026-10-22 in UTC is 09:00 KST on the 22nd to 09:00 on the 23rd.
        assert!(utc.contains("- 00:00–00:30 Standup with New York\n"), "{utc}");
        assert!(utc.contains("- 02:00–02:30 Dentist"), "{utc}");
        assert!(utc.contains("- 14:00–16:00 Into tomorrow\n"), "{utc}");
        assert!(!utc.contains("- 00:00–01:00 Tomorrow"), "{utc}");
        assert!(!utc.contains("Since last night"), "{utc}");
        // The daily event at 00:00 UTC is excluded on the 22nd only.
        assert!(!utc.contains("Daily, but not today"), "{utc}");
        assert!(body_for(FEED, "2026-10-23", Tz::UTC).contains("- 00:00–00:30 Daily, but not today\n"));
    }

    #[test]
    fn repeating_events_on_other_days() {
        let body = body_for(FEED, "2026-10-29", SEOUL);
        assert!(body.contains("- 14:00–15:00 Review\n"), "{body}");
        assert!(body.contains("- 08:00–08:30 Gym\n"), "{body}");
        assert!(body_for(FEED, "2027-04-12", SEOUL).contains("- All day: Not today's birthday\n"));
        assert!(body_for(FEED, "2026-10-21", SEOUL).contains("- All day: Ended yesterday\n"));
        // The standup's rule ends with the year.
        assert!(!body_for(FEED, "2027-01-07", SEOUL).contains("Standup"));
        assert_eq!(body_for(FEED, "2026-06-01", SEOUL), "No events.\n");
    }

    #[test]
    fn declined_is_only_mine_when_the_owner_is_known() {
        let day = Day::new(NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(), SEOUL);
        let titles = |owner| -> Vec<String> {
            day.occurrences(&parse(FEED, owner, SEOUL)).into_iter().map(|o| o.title).collect()
        };
        assert!(!titles(Some("me@gmail.com")).contains(&"Lunch I declined".to_owned()));
        assert!(titles(None).contains(&"Lunch I declined".to_owned()));
    }

    #[test]
    fn the_owner_comes_from_a_google_address() {
        assert_eq!(owner(OWNER).as_deref(), Some("me@gmail.com"));
        assert_eq!(
            owner("https://calendar.google.com/calendar/ical/abc123%40group.calendar.google.com/private-x/basic.ics").as_deref(),
            Some("abc123@group.calendar.google.com")
        );
        assert_eq!(owner("https://example.com/cal.ics"), None);
    }

    #[test]
    fn addresses_are_checked_one_per_line() {
        assert_eq!(
            addresses("  https://a.example/x.ics \n\nwebcal://b.example/y.ics\n").unwrap(),
            ["https://a.example/x.ics", "https://b.example/y.ics"]
        );
        assert_eq!(addresses("\n  \n").unwrap(), Vec::<String>::new());
        assert!(addresses("https://a.example/x.ics\nnot an address").is_err());
        assert!(addresses("ftp://a.example/x.ics").is_err());
    }

    #[test]
    fn durations_and_escapes() {
        assert_eq!(duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(duration("P2W"), Some(Duration::days(14)));
        assert_eq!(duration("-PT5M"), None);
        assert_eq!(duration("P1H"), None);
        assert_eq!(unescaped(r"a\, b\; c\\d\nnext"), r"a, b; c\d next");
    }

    #[test]
    fn a_time_skipped_by_a_clock_change_moves_an_hour_later() {
        // New York skipped 02:00 to 03:00 on 2026-03-08.
        let Some(Stamp::Time(t)) = stamp("20260308T023000", Some("America/New_York"), None, SEOUL) else { panic!() };
        assert_eq!(t.with_timezone(&Utc).to_rfc3339(), "2026-03-08T07:30:00+00:00");
    }

    #[test]
    fn the_zone_is_tz_before_the_systems() {
        // A pod: `TZ` set at the unlock, the system's zone UTC.
        assert_eq!(zone_from(Some("Asia/Seoul"), || Some("UTC".to_owned())), SEOUL);
        assert_eq!(zone_from(Some(":Asia/Seoul"), || None), SEOUL);
        // No `TZ`, or one that names no zone (a file's path): the system's.
        assert_eq!(zone_from(None, || Some("Asia/Seoul".to_owned())), SEOUL);
        assert_eq!(zone_from(Some("/etc/localtime"), || Some("Asia/Seoul".to_owned())), SEOUL);
        assert_eq!(zone_from(Some(""), || None), Tz::UTC);
    }

    /// A local address answering every request with `status` and `body`.
    fn serve(status: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        format!("http://{addr}/basic.ics")
    }

    #[tokio::test]
    async fn a_reset_or_wrong_address_is_a_settings_error() {
        let http = reqwest::Client::new();
        // Google answers 404 once an address is reset.
        let reset = fetch(&http, &serve("404 Not Found", ""), "The address").await;
        assert!(matches!(reset, Err(FillError::Config(m)) if m.contains("no longer works")));
        let page = fetch(&http, &serve("200 OK", "<html>sign in</html>"), "The address").await;
        assert!(matches!(page, Err(FillError::Config(m)) if m.contains("doesn't give a calendar")));
        let down = fetch(&http, &serve("503 Service Unavailable", ""), "The address").await;
        assert!(matches!(down, Err(FillError::Network(_))));
        assert!(fetch(&http, &serve("200 OK", FEED), "The address").await.is_ok());
    }

    /// Fetches the addresses saved in this computer's settings for the
    /// journal `TODAYD_JOURNAL` (default `~/My Journal`) and checks that
    /// each parses; prints only counts, never an address. Run with
    /// `cargo test -- --ignored live --nocapture`.
    #[tokio::test]
    #[ignore = "needs the network and saved addresses"]
    async fn live_saved_calendars() {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
        let journal = std::env::var("TODAYD_JOURNAL").map_or_else(|_| home.join("My Journal"), std::path::PathBuf::from);
        let dir = crate::registry::secrets_dir(&home.join(".config/dev.todayd.app"), &journal);
        let ctx = Context::new(Some(dir)).for_tool("calendar", &journal);
        let urls = addresses(&ctx.secret(SECRET).expect("addresses saved in settings")).unwrap();
        let today = chrono::Local::now().date_naive();
        for (i, url) in urls.iter().enumerate() {
            let text = fetch(ctx.http(), url, &which(i, urls.len())).await.unwrap();
            let events = parse(&text, owner(url).as_deref(), local_zone());
            let found = Day::new(today, local_zone()).occurrences(&events).len();
            println!("calendar {}: {} events in the feed, {found} today", i + 1, events.len());
            assert!(!events.is_empty());
        }
    }

    #[test]
    fn several_days_are_listed_each_under_its_date() {
        let feeds = [(FEED.to_owned(), OWNER.to_owned())];
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        // One day reads as it always did.
        let one = bodies(&feeds, day("2026-10-21"), day("2026-10-21"), SEOUL);
        assert_eq!(stretch(&one), body_for(FEED, "2026-10-21", SEOUL));
        let two = stretch(&bodies(&feeds, day("2026-10-21"), day("2026-10-22"), SEOUL));
        assert_eq!(two, format!("**Wed, Oct 21**\n{}**Thu, Oct 22**\n{}", body_for(FEED, "2026-10-21", SEOUL), body_for(FEED, "2026-10-22", SEOUL)));
        assert_eq!(Calendar.inputs()[0].key, "days");
    }
}
