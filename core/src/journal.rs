//! All filesystem access for a journal (a folder with one markdown file per
//! day, named `YYYY-MM-DD.md`).
//!
//! The files on disk are the source of truth, so everything here is written to
//! avoid changing them behind the user's back:
//! - file bytes are returned and written back verbatim (no newline or
//!   whitespace normalization),
//! - writes go through a temp file and an atomic rename,
//! - a write is refused if the file changed on disk since it was read,
//! - a day's file is only created once there is something to put in it.

use std::{
    fs::{self, Metadata},
    io::{self, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;

use crate::daylog::{about_day, subtitle_in, summary_in, DayLog};

const PREVIEW_CHARS: usize = 100;

/// Error sent to the UI. `kind` is a stable tag the frontend can branch on;
/// `message` is for display.
#[derive(Debug, Serialize)]
pub struct Error {
    pub kind: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        let kind = match e.kind() {
            io::ErrorKind::NotFound => "not_found",
            _ => "io",
        };
        Self::new(kind, e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A day's row: read from the file at `path`, or, with none, by its date
/// alone (`detailed` false).
fn day_row(stem: String, date: NaiveDate, path: Option<&Path>) -> Day {
    // Unreadable bytes are shown as replacement characters; the list is
    // only a guide to the day.
    let log = path.map(|p| DayLog::parse(&String::from_utf8_lossy(&fs::read(p).unwrap_or_default())));
    Day {
        date: stem,
        label: date.format("%a %-d").to_string(),
        month: date.format("%B %Y").to_string(),
        preview: log.as_ref().map(preview).unwrap_or_default(),
        subtitle: log.as_ref().map(subtitle).unwrap_or_default(),
        summary: log.as_ref().map(summary).unwrap_or_default(),
        stats: String::new(),
        posts: log.as_ref().map_or(0, |l| l.entries.len()),
        has_log: log.as_ref().is_none_or(|l| l.has_log()),
        detailed: log.is_some(),
    }
}

/// One row of the day list.
#[derive(Debug, Serialize)]
pub struct Day {
    /// `YYYY-MM-DD`; also the file name without `.md`.
    pub date: String,
    /// Short form for the list, e.g. `Mon 12`.
    pub label: String,
    /// Group heading for the list, e.g. `October 2026`.
    pub month: String,
    /// First non-blank line of the log, without heading markers: of the
    /// first entry that has one, else of the free preamble. Sections are
    /// skipped.
    pub preview: String,
    /// The day's two words, from its `<!-- subtitle ... -->` line; empty if
    /// it has none.
    pub subtitle: String,
    /// The day in a sentence or two, from its `<!-- summary ... -->` line;
    /// empty if it has none.
    pub summary: String,
    /// The row's words while the journal's day summaries are off
    /// (`Journal::without_summaries`): the day in counts, or a few light
    /// words for a day with no log. Empty otherwise.
    pub stats: String,
    /// The day's posts, which `stats` counts.
    #[serde(skip)]
    pub posts: usize,
    /// Whether the day has a log (entries or free preamble text) rather than
    /// only the template's sections. Days without one are shown muted.
    /// `true` for a day whose file wasn't read (`detailed`).
    pub has_log: bool,
    /// Whether the day's file was read for `preview`, `subtitle`, `summary`
    /// and `has_log`. `days_listed` reads only the days the list shows; the
    /// rest are known by their file's name alone.
    pub detailed: bool,
}

/// How many months before today's the day list shows in full once unfolded
/// (the developer, 2026-11-22); earlier months are folded, read when opened.
pub const RECENT_MONTHS: u32 = 3;

/// The first day of the months the day list shows in full: of the month
/// `RECENT_MONTHS` before `today`'s. `today` itself if it isn't a date.
pub fn recent_from(today: &str) -> String {
    let Ok(date) = parse_date(today) else {
        return today.to_owned();
    };
    use chrono::Datelike;
    let months = date.year() * 12 + date.month0() as i32 - RECENT_MONTHS as i32;
    format!("{:04}-{:02}-01", months.div_euclid(12), months.rem_euclid(12) + 1)
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    Lf,
    Crlf,
    /// Both styles (or bare `\r`) in one file. The editor can't round-trip
    /// this, so the UI opens such files read-only.
    Mixed,
}

#[derive(Debug, Serialize)]
pub struct FileText {
    pub content: String,
    pub line_ending: LineEnding,
    /// Modification time in ms since the epoch, or `None` if the day has no
    /// file yet. Passed back on write to detect changes made outside the app.
    pub mtime: Option<u64>,
}

/// The journal's today, as `YYYY-MM-DD`: the local calendar date, except that
/// before `day_start` (an hour, 0-23) it is still the previous day.
pub fn today(day_start: u32) -> String {
    day_of(chrono::Local::now().naive_local(), day_start)
        .format("%Y-%m-%d")
        .to_string()
}

/// Mirrored by `journalDate` in src/entries.ts. Compares wall-clock hours
/// rather than subtracting a duration, so DST changes don't move the boundary.
fn day_of(now: NaiveDateTime, day_start: u32) -> NaiveDate {
    let date = now.date();
    if now.hour() < day_start {
        date.pred_opt().unwrap_or(date)
    } else {
        date
    }
}

/// A day more than this far from today, in another year, says its year (`says_year`).
const YEAR_SAID_AFTER_DAYS: i64 = 183;

/// Whether `day` is said with its year, seen on `today`: only where the date alone could be another year's, in a year that isn't today's
/// and more than half a year away. The rule of every date the app words: a day's title, a reminder's time, and the page's own
/// (`saysYear` in `src/daytitle.ts`, the same rule).
pub fn says_year(day: NaiveDate, today: NaiveDate) -> bool {
    day.year() != today.year() && (day - today).num_days().abs() > YEAR_SAID_AFTER_DAYS
}

/// Header text for a day, e.g. `Tuesday, October 13`; with its year, and the month short to leave it room (`Monday, Oct 13, 2025`), only
/// where the date alone could be another year's (`says_year`). The days around New Year
/// go without (the developer, 2027-01-01: the year on yesterday's title, December 31, was unnecessary).
/// In Korean (`language` is "ko", as `locale::t` takes it) `10월 13일 화요일` and `2025년 10월 13일 월요일`; any other language reads as English.
pub fn day_title(date: &str, today: &str, language: &str) -> Result<String> {
    let day = parse_date(date)?;
    let says_year = says_year(day, parse_date(today)?);
    if language == "ko" {
        let weekday = ["월", "화", "수", "목", "금", "토", "일"][day.weekday().num_days_from_monday() as usize];
        let year = if says_year { format!("{}년 ", day.year()) } else { String::new() };
        return Ok(format!("{year}{}월 {}일 {weekday}요일", day.month(), day.day()));
    }
    let format = if says_year { "%A, %b %-d, %Y" } else { "%A, %B %-d" };
    Ok(day.format(format).to_string())
}

/// Accepts exactly `YYYY-MM-DD` naming a real calendar date. Dates from the
/// UI become file names, so this is also what keeps paths inside the journal.
pub fn parse_date(date: &str) -> Result<NaiveDate> {
    // chrono alone would also take unpadded fields ("2026-1-3").
    let shaped = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    shaped
        .then(|| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        .flatten()
        .ok_or_else(|| Error::new("invalid", "Not a valid date"))
}

#[derive(Debug, Clone)]
pub struct Journal {
    root: PathBuf,
    /// The links between its days and notes (`links.rs`), shared by every
    /// copy of this `Journal`: built at the first question, caught up with
    /// the files at each.
    links: crate::links::Shared,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self> {
        let root = fs::canonicalize(path)?;
        if !root.is_dir() {
            return Err(Error::new("invalid", "Not a folder"));
        }
        Ok(Self { root, links: crate::links::Shared::default() })
    }

    /// Opens the folder at `path`, creating it first if it doesn't exist. An
    /// existing folder is used as it is.
    pub fn create(path: &Path) -> Result<Self> {
        fs::create_dir_all(path)?;
        Self::open(path)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The journal's link index itself, to share (search's index reads it).
    pub fn link_index(&self) -> crate::links::Shared {
        self.links.clone()
    }

    /// `ask` of the journal's link index (`links.rs`), caught up with the
    /// files first.
    pub fn links<T>(&self, ask: impl FnOnce(&crate::links::Links) -> T) -> T {
        self.links.with(&self.root, ask)
    }

    /// Makes `dir`, a folder inside the journal, with its parents, but
    /// never the journal's own folder: a journal deleted while it was open
    /// isn't brought back by a write (a reminder list made at a glance once
    /// made a deleted folder look like a journal emptied by hand, and its
    /// sync deleted every file on the pod).
    fn make_dir(&self, dir: &Path) -> Result<()> {
        if !self.root.is_dir() {
            return Err(Error::new("not_found", "The journal's folder is gone"));
        }
        Ok(fs::create_dir_all(dir)?)
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .unwrap_or(self.root.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    fn day_path(&self, date: &str) -> Result<PathBuf> {
        parse_date(date)?;
        Ok(self.root.join(format!("{date}.md")))
    }

    /// The days that have a file, newest first. Only regular files in the
    /// journal root named `YYYY-MM-DD.md` count; anything else in the folder is
    /// ignored. Symlinks are left out because an atomic write would replace
    /// the link with a regular file.
    pub fn days(&self) -> Result<Vec<Day>> {
        Ok(self.day_files()?.into_iter().map(|(stem, date, path)| day_row(stem, date, Some(&path))).collect())
    }

    /// The days as `days` gives them, reading only the files the day list
    /// shows, so its cost doesn't grow with the journal's age (the
    /// developer, 2026-11-22: a thousand days were a thousand files read and
    /// parsed at each refresh): the `latest` newest days, those from
    /// `recent_from(today)` on, and those of `months` (`YYYY-MM`: a folded
    /// month opened, the open day's). The rest come by their file's name
    /// alone, `detailed` false.
    pub fn days_listed(&self, today: &str, latest: usize, months: &[String]) -> Result<Vec<Day>> {
        let from = recent_from(today);
        let listed = |i: usize, stem: &str| i < latest || stem >= from.as_str() || months.iter().any(|m| stem.get(..7) == Some(m.as_str()));
        Ok(self.day_files()?.into_iter().enumerate().map(|(i, (stem, date, path))| {
            let read = listed(i, &stem);
            day_row(stem, date, read.then_some(path.as_path()))
        }).collect())
    }

    /// `days` as the page shows them while the journal's day summaries are
    /// off (`Settings::day_summaries`): no day has its two words or its
    /// summary, so nothing on the page shows them, and each day read has its
    /// `stats` instead, in `language` (`daystats`): its posts and the notes
    /// made that day, or a day with no log's few words. The lines
    /// in the files are left as they are, and still written.
    pub fn without_summaries(&self, days: &mut [Day], language: &str) {
        let mut made: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (_, text) in self.note_files() {
            let meta = crate::notes::meta(&text);
            // A note I made: not an index, nor a copy of a file kept elsewhere.
            if let Some(day) = meta.created.filter(|_| !meta.index && meta.source.is_none()) {
                *made.entry(day).or_default() += 1;
            }
        }
        for day in days.iter_mut().filter(|d| d.detailed) {
            day.subtitle.clear();
            day.summary.clear();
            day.stats = match parse_date(&day.date) {
                Ok(_) if day.has_log => crate::daystats::counts(day.posts, made.get(&day.date).copied().unwrap_or(0), language),
                Ok(date) => crate::daystats::quiet(date, language).to_owned(),
                Err(_) => String::new(),
            };
        }
    }

    /// The days from `from` to `to` that have a file, newest first, by
    /// their `YYYY-MM-DD`; none is read.
    pub fn days_between(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<String>> {
        Ok(self.day_files()?.into_iter().filter(|(_, date, _)| (from..=to).contains(date)).map(|(stem, _, _)| stem).collect())
    }

    /// The day files by their names, newest first, none read: each day's
    /// `YYYY-MM-DD`, its date and its path.
    fn day_files(&self) -> Result<Vec<(String, NaiveDate, PathBuf)>> {
        let mut files = Vec::new();
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            let Ok(date) = parse_date(stem) else {
                continue;
            };
            if !item.file_type()?.is_file() {
                continue;
            }
            files.push((stem.to_owned(), date, item.path()));
        }
        // ISO dates sort chronologically as strings.
        files.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(files)
    }

    /// Reads a day's file. A day without a file reads as an empty note with
    /// no mtime; nothing is created until `write_day` has content to save.
    pub fn read_day(&self, date: &str) -> Result<FileText> {
        read_text(&self.day_path(date)?)
    }

    /// Writes a day's file and returns its new mtime (see `write_text`). An
    /// empty day is never created, in which case the result is `None`.
    pub fn write_day(
        &self,
        date: &str,
        content: &str,
        seen: Option<u64>,
        force: bool,
    ) -> Result<Option<u64>> {
        write_text(&self.day_path(date)?, content, seen, force)
    }

    /// Puts a passage quoted from an article or a note on the day `date`
    /// at `now`, without its editor (`daylog::with_quote`: joined to the
    /// day's last entry when that is a quote of the same page), as a sync
    /// would write it: the day read again and written through its mtime
    /// check. The time of the entry it is in.
    pub fn quote_on_day(&self, date: &str, now: NaiveDateTime, quote: &str) -> Result<String> {
        let created = if now.date().format("%Y-%m-%d").to_string() == date { now.format("%H:%M") } else { now.format("%Y-%m-%d %H:%M") }.to_string();
        for _ in 0..5 {
            let day = self.read_day(date)?;
            let (text, at) = crate::daylog::with_quote(&day.content, &created, quote).ok_or_else(|| Error::new("invalid", "There is nothing to post"))?;
            match self.write_day(date, &text, day.mtime, false) {
                Err(e) if e.kind == "conflict" => continue,
                Err(e) => return Err(e),
                Ok(_) => return Ok(at),
            }
        }
        Err(Error::new("conflict", "Today kept changing on disk: the quote wasn't posted"))
    }
}

/// One reminder list, for the Reminders tab.
#[derive(Debug, Serialize)]
pub struct ReminderList {
    /// The list's name, its file name without `.md`.
    pub name: String,
    /// Reminders not ticked.
    pub open: usize,
    /// Of those, the ones whose time has come.
    pub due: usize,
    /// Of those, the ones due today or before: the count on the list's
    /// row (the developer, 2026-11-06).
    pub today: usize,
    /// Of those, the ones due today within the next hour or already past
    /// (not those of earlier days): the count on the tab (the developer,
    /// 2026-11-06, 13:01).
    pub soon: usize,
    /// Of `soon`, the ones whose time has come: the tab's count shows red.
    pub late: usize,
}

impl Journal {
    /// The full path of the reminder list `name`, refused for a name that
    /// isn't one or a symlink on the way (`sync::paths::resolve`).
    fn list_path(&self, name: &str) -> Result<PathBuf> {
        if !crate::reminders::is_list(name) {
            return Err(Error::new("invalid", "Not a reminder list's name"));
        }
        crate::sync::paths::resolve(&self.root, &crate::reminders::path(name)).map_err(|e| Error::new("invalid", e.to_string()))
    }

    /// The reminder lists, by name, each with its counts at `now`. With no
    /// list at all, the default one is made first (a new journal, or one
    /// from before reminders).
    pub fn reminder_lists(&self, now: chrono::NaiveDateTime) -> Result<Vec<ReminderList>> {
        let mut names = self.list_names()?;
        if names.is_empty() {
            let name = crate::reminders::DEFAULT;
            let path = self.list_path(name)?;
            self.make_dir(path.parent().expect("in reminders/"))?;
            if !path.exists() {
                atomic_write(&path, crate::reminders::NEW_LIST.as_bytes())?;
            }
            names.push(name.to_owned());
        }
        names.sort_by_key(|n| (n != crate::reminders::DEFAULT, n.to_lowercase()));
        Ok(names
            .into_iter()
            .map(|name| {
                let text = self.list_path(&name).ok().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
                let all = crate::reminders::parse(&text);
                let open = all.iter().filter(|r| !r.done).count();
                let due = crate::reminders::due(&text, now).len();
                let today = all.iter().filter(|r| !r.done && r.when.is_some_and(|t| t.date() <= now.date())).count();
                let in_hour = now + chrono::Duration::hours(1);
                let soon_times: Vec<_> = all.iter().filter(|r| !r.done).filter_map(|r| r.when).filter(|t| t.date() == now.date() && *t <= in_hour).collect();
                let late = soon_times.iter().filter(|t| **t <= now).count();
                ReminderList { name, open, due, today, soon: soon_times.len(), late }
            })
            .collect())
    }

    /// The names of the reminder lists in `reminders/` (regular files only;
    /// not the jobs list), in no order; none when there is no such folder.
    pub(crate) fn list_names(&self) -> Result<Vec<String>> {
        let dir = self.root.join(crate::reminders::FOLDER);
        let mut names = Vec::new();
        if let Ok(meta) = fs::symlink_metadata(&dir)
            && meta.is_dir()
        {
            for item in fs::read_dir(&dir)?.flatten() {
                let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else {
                    continue;
                };
                if let Some(name) = file.strip_suffix(".md")
                    && kind.is_file()
                    && crate::reminders::is_name(name)
                {
                    names.push(name.to_owned());
                }
            }
        }
        Ok(names)
    }

    /// The agent's jobs list (agent jobs epic, JOB-1), once it holds a job:
    /// shown after the reminder lists, its counts left at none, as jobs
    /// aren't mine to do.
    pub fn job_list(&self) -> Option<ReminderList> {
        let text = fs::read_to_string(self.list_path(crate::reminders::JOBS).ok()?).ok()?;
        let all = crate::reminders::parse(&text);
        (!all.is_empty()).then(|| ReminderList {
            name: crate::reminders::JOBS.to_owned(),
            open: all.iter().filter(|r| !r.done).count(),
            due: 0,
            today: 0,
            soon: 0,
            late: 0,
        })
    }

    /// Reads the reminder list `name`; a missing one reads as empty.
    pub fn read_list(&self, name: &str) -> Result<FileText> {
        read_text(&self.list_path(name)?)
    }

    /// Changes the reminder list `name` as it is on disk now by `change`
    /// (its text in, the new text out; `None`: the reminder isn't there any
    /// more, `kind: "gone"`), written through `write_text`'s mtime check
    /// and done again if the file changed in between (a sync). Returns the
    /// list's text after.
    pub fn change_list(&self, name: &str, change: impl Fn(&str) -> Option<String>) -> Result<String> {
        for _ in 0..3 {
            let note = self.read_list(name)?;
            let Some(after) = change(&note.content) else {
                return Err(Error::new("gone", "That reminder changed or went meanwhile"));
            };
            if after == note.content {
                return Ok(after);
            }
            match self.write_list(name, &after, note.mtime, false) {
                Err(e) if e.kind == "conflict" => continue,
                Err(e) => return Err(e),
                Ok(_) => return Ok(after),
            }
        }
        Err(Error::new("conflict", "The list kept changing on disk"))
    }

    /// Writes the reminder list `name`, as `write_text` does.
    pub fn write_list(&self, name: &str, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let path = self.list_path(name)?;
        if let Some(dir) = path.parent() {
            self.make_dir(dir)?;
        }
        write_text(&path, content, seen, force)
    }

    /// The journal's today (`today`, by its day start).
    fn today(&self) -> String {
        today(crate::settings::read(&self.root).day_start)
    }

    /// The week `date` is in, by its first day (`YYYY-MM-DD`), for the
    /// journal's week start: the name of that week's plan (plans.rs).
    pub fn plan_week(&self, date: &str) -> Result<String> {
        let first = crate::plans::first_day(parse_date(date)?, crate::settings::read(&self.root).week_start);
        Ok(first.format("%Y-%m-%d").to_string())
    }

    /// The full path of the plan of the week that starts on `week`,
    /// refused for a date that isn't one or a symlink on the way.
    fn plan_path(&self, week: &str) -> Result<(PathBuf, NaiveDate)> {
        let first = parse_date(week)?;
        let path = crate::sync::paths::resolve(&self.root, &crate::plans::path(week)).map_err(|e| Error::new("invalid", e.to_string()))?;
        Ok((path, first))
    }

    /// Reads the plan of the week that starts on `week`, with every
    /// section a plan has (`plans::complete`). A week without a file reads
    /// as a new plan with no mtime, and nothing is created until
    /// `write_plan` has something written to save; this week's starts from
    /// the lists today's sections show (`plans::seeded`).
    pub fn read_plan(&self, week: &str) -> Result<FileText> {
        let (path, first) = self.plan_path(week)?;
        let file = read_text(&path)?;
        if file.mtime.is_some() {
            return Ok(FileText { content: crate::plans::complete(&file.content, first), ..file });
        }
        let today = self.today();
        let content = if self.plan_week(&today)? == week { crate::plans::seeded(first, &today, &self.read_day(&today)?.content) } else { crate::plans::skeleton(first) };
        Ok(FileText { content, line_ending: LineEnding::Lf, mtime: None })
    }

    /// Writes the plan's file, as `write_text` does; a new plan nobody
    /// wrote in makes no file.
    fn write_plan_file(&self, week: &str, before: &FileText, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let (path, _) = self.plan_path(week)?;
        if before.mtime.is_none() && seen.is_none() && content == before.content {
            return Ok(None);
        }
        if let Some(dir) = path.parent() {
            self.make_dir(dir)?;
        }
        write_text(&path, content, seen, force)
    }

    /// Writes the plan of the week that starts on `week`, as `write_text`
    /// does, and then each changed list of a day into the section of that
    /// day that shows it (`plans::into_day`), today or a day that has
    /// ended; a day with no file, or no such section, gets nothing. The
    /// day's file is read again and written through its mtime check, as a
    /// tool's result is; a day open in an editor takes the change in as
    /// one made on disk.
    pub fn write_plan(&self, week: &str, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let before = self.read_plan(week)?;
        let written = self.write_plan_file(week, &before, content, seen, force)?;
        let changed = crate::plans::changed_in_plan(&before.content, content);
        // Only the week's own days: a section written by hand under another id names no day of this plan.
        for (date, _) in changed.iter().filter(|(id, _)| self.plan_week(id).is_ok_and(|of| of == week)) {
            // The plan is saved: a day that kept changing is caught up by its next change.
            let _ = self.plan_into_day(date, &changed);
        }
        Ok(written)
    }

    fn plan_into_day(&self, date: &str, changed: &[(String, String)]) -> Result<()> {
        for _ in 0..3 {
            let day = self.read_day(date)?;
            let now = chrono::Local::now().naive_local();
            let filled = if now.date().format("%Y-%m-%d").to_string() == date { now.format("%H:%M") } else { now.format("%Y-%m-%d %H:%M") }.to_string();
            let Some(text) = crate::plans::into_day(date, &day.content, changed, &filled) else {
                return Ok(());
            };
            match self.write_day(date, &text, day.mtime, false) {
                Err(e) if e.kind == "conflict" => continue,
                Err(e) => return Err(e),
                Ok(_) => return Ok(()),
            }
        }
        Err(Error::new("conflict", "The day kept changing on disk"))
    }

    /// Changes the plan of the week that starts on `week` as it is on disk
    /// now by `change` (its text in, the new text out; `None`: it can't be
    /// done, `kind: "invalid"`), written as `write_plan` does and done
    /// again if the file changed in between (a sync). Returns the plan's
    /// text after.
    pub fn change_plan(&self, week: &str, change: impl Fn(&str) -> Option<String>) -> Result<String> {
        self.change_plan_by(week, change, true)
    }

    fn change_plan_by(&self, week: &str, change: impl Fn(&str) -> Option<String>, into_day: bool) -> Result<String> {
        for _ in 0..3 {
            let plan = self.read_plan(week)?;
            let Some(after) = change(&plan.content) else {
                return Err(Error::new("invalid", "The plan has no such day"));
            };
            if after == plan.content {
                return Ok(after);
            }
            let written = if into_day { self.write_plan(week, &after, plan.mtime, false) } else { self.write_plan_file(week, &plan, &after, plan.mtime, false) };
            match written {
                Err(e) if e.kind == "conflict" => continue,
                Err(e) => return Err(e),
                Ok(_) => return Ok(after),
            }
        }
        Err(Error::new("conflict", "The plan kept changing on disk"))
    }

    /// After the day `date` was saved as `after` over `before`: the lists
    /// I changed in the sections that show the plan are written into the
    /// week's plan (`plans::changed_in_day`), on a day that has ended as
    /// on today: the day's section and its list in the plan stay one list.
    pub fn day_into_plan(&self, date: &str, before: &str, after: &str) -> Result<()> {
        let changed = crate::plans::changed_in_day(date, before, after);
        if changed.is_empty() {
            return Ok(());
        }
        let put = |plan: &str| changed.iter().try_fold(plan.to_owned(), |plan, (id, list)| crate::plans::with_block(&plan, id, list));
        self.change_plan_by(&self.plan_week(date)?, put, false).map(|_| ())
    }

    /// The full path of the agent's memory file `name` (memory.rs), refused
    /// for a name that isn't one or a symlink on the way.
    fn memory_path(&self, name: &str) -> Result<PathBuf> {
        let file = crate::memory::all().find(|f| f.name == name).ok_or_else(|| Error::new("invalid", "Not a memory file's name"))?;
        crate::sync::paths::resolve(&self.root, &crate::memory::path(file)).map_err(|e| Error::new("invalid", e.to_string()))
    }

    /// The full path of my skill `name` (skills.rs), refused for a name
    /// that isn't one or a symlink on the way.
    fn skill_path(&self, name: &str) -> Result<PathBuf> {
        if !crate::skills::is_name(name) {
            return Err(Error::new("invalid", "Not a skill's name"));
        }
        crate::sync::paths::resolve(&self.root, &crate::skills::path(name)).map_err(|e| Error::new("invalid", e.to_string()))
    }

    /// The skill `name` as its file is written, to open where a day would
    /// be: my own file in `skills/`; without one, the built-in skill's
    /// text, with no time of a file (the first save makes mine); empty for
    /// a name that is neither.
    pub fn read_skill(&self, name: &str) -> Result<FileText> {
        let mut note = read_text(&self.skill_path(name)?)?;
        if note.mtime.is_none()
            && let Some(text) = crate::skills::built_in_text(name)
        {
            text.clone_into(&mut note.content);
        }
        Ok(note)
    }

    /// Writes my skill `name`, as `write_day` writes a day; the built-in
    /// skill's own text, unchanged, makes no file of mine.
    pub fn write_skill(&self, name: &str, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let path = self.skill_path(name)?;
        if seen.is_none() && !path.exists() && crate::skills::built_in_text(name) == Some(content) {
            return Ok(None);
        }
        if let Some(dir) = path.parent() {
            self.make_dir(dir)?;
        }
        write_text(&path, content, seen, force)
    }

    /// Puts the built-in skill `name` back in place of my copy of it (the
    /// developer, 2026-11-21: a simple way back to the one shipped with the
    /// app): my file goes to `.todayd/trash/skills/`, as a deleted note's
    /// does, to be put back by hand if wanted. Refused for a skill that isn't
    /// built in, or with no copy of mine.
    pub fn use_built_in_skill(&self, name: &str) -> Result<()> {
        let path = self.skill_path(name)?;
        if crate::skills::built_in_text(name).is_none() {
            return Err(Error::new("invalid", "Not a built-in skill"));
        }
        if !path.is_file() {
            return Err(Error::new("not_found", "No copy of the skill to take out"));
        }
        let trash = self.root.join(".todayd").join("trash").join(crate::skills::FOLDER);
        self.make_dir(&trash)?;
        let mut into = trash.join(format!("{name}.md"));
        let mut n = 2;
        while into.exists() {
            into = trash.join(format!("{name} {n}.md"));
            n += 1;
        }
        fs::rename(&path, into)?;
        Ok(())
    }

    /// The agent's memory file `name`; empty if it has none yet.
    pub fn read_memory(&self, name: &str) -> Result<FileText> {
        read_text(&self.memory_path(name)?)
    }

    /// The full path of note `name` (notes.rs), refused for a name that
    /// isn't one or a symlink on the way.
    fn note_path(&self, name: &str) -> Result<PathBuf> {
        if !crate::notes::is_name(name) {
            return Err(Error::new("invalid", "Not a note's name"));
        }
        crate::sync::paths::resolve(&self.root, &crate::notes::path(name)).map_err(|e| Error::new("invalid", e.to_string()))
    }

    /// Every file of `notes/` (a note, an index): its name and text.
    fn note_files(&self) -> Vec<(String, String)> {
        let dir = self.root.join(crate::notes::FOLDER);
        let Ok(items) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut files: Vec<(String, String)> = Vec::new();
        for item in items.flatten() {
            let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else {
                continue;
            };
            let Some(name) = file.strip_suffix(".md").filter(|n| kind.is_file() && crate::notes::is_name(n)) else {
                continue;
            };
            files.push((name.to_owned(), fs::read_to_string(item.path()).unwrap_or_default()));
        }
        // By name, whatever order the folder gives them in.
        files.sort();
        files
    }

    /// `text`, which an agent wrote for a file in folder `dir` (`notes`,
    /// or `` for a day), with its links to notes put right against this
    /// journal's files (`links::with_notes_found`); `before` is the text
    /// it replaces, whose links stay as they are. The files are read
    /// only when the text has a link that may be a note's.
    pub fn note_links_found(&self, dir: &str, text: &str, before: Option<&str>) -> crate::links::Found {
        if !crate::links::names_a_note(dir, text) {
            return crate::links::Found { text: text.to_owned(), ..Default::default() };
        }
        let files: Vec<crate::links::Named> = self.note_files().into_iter().map(|(name, text)| crate::links::Named { title: crate::notes::title_of(&name, &crate::notes::meta(&text)).to_owned(), name }).collect();
        crate::links::with_notes_found(dir, text, &files, before)
    }

    /// The logs the agent proposed, waiting (`proposals`): the pod's
    /// file as this device has it. None without a pod.
    pub fn proposals(&self) -> crate::proposals::Proposals {
        fs::read(self.root.join(crate::proposals::PATH)).map(|b| crate::proposals::Proposals::parse(&b)).unwrap_or_default()
    }

    /// The Notes pane's Recent list (`proposals::recent`): the active
    /// notes by what last changed what they know, the latest first. A row
    /// proposed for a note that is gone or archived, or for a log the note
    /// has already, isn't shown: the pod drops it at its next look.
    pub fn recent_notes(&self) -> Vec<crate::proposals::Recent> {
        let since = chrono::Local::now().date_naive() - chrono::Days::new(crate::proposals::RECENT_DAYS as u64);
        self.recent_notes_since(&since.format("%Y-%m-%d").to_string())
    }

    /// `recent_notes`, of the notes last changed on the day `since` or later.
    fn recent_notes_since(&self, since: &str) -> Vec<crate::proposals::Recent> {
        let mut seen = Vec::new();
        let mut held: Vec<(String, Vec<String>)> = Vec::new();
        for (name, text) in self.note_files() {
            let meta = crate::notes::meta(&text);
            // Not a copy of a file kept elsewhere (`Meta::source`): its changes are a script's, not mine.
            if meta.index || meta.status != crate::notes::Status::Active || meta.source.is_some() {
                continue;
            }
            let written = fs::metadata(self.root.join(crate::notes::path(&name))).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local());
            let comment = fs::read_to_string(self.root.join(crate::notes::threads_path(&name))).ok().and_then(|t| crate::proposals::last_comment(&t));
            let kept = crate::notes::new_items(&text);
            let log = kept.iter().filter_map(|l| l.target.get(..10).map(str::to_owned)).max();
            held.push((name.clone(), crate::notes::linked_or_proposed(&text)));
            seen.push(crate::proposals::Seen { title: crate::notes::title_of(&name, &meta).to_owned(), color: meta.color, updated: meta.updated, written, log, comment, new: kept.len(), name });
        }
        let mut proposals = self.proposals();
        proposals.rows.retain(|r| held.iter().any(|(name, logs)| *name == r.note && !logs.contains(&r.thread)));
        crate::proposals::recent(seen, &proposals, since)
    }

    /// The notes, by title, each with its front matter
    /// and its count of New. Indexes aren't among them (`pane`): whatever
    /// lists the notes, in the app or on the pod, never meets one.
    pub fn notes(&self) -> Result<Vec<Note>> {
        let mut notes = Vec::new();
        for (name, text) in self.note_files() {
            let meta = crate::notes::meta(&text);
            if meta.index {
                continue;
            }
            let title = crate::notes::title_of(&name, &meta).to_owned();
            let waiting = crate::notes::new_items(&text);
            let oldest = waiting.iter().filter_map(|l| l.target.get(..10).map(str::to_owned)).min();
            notes.push(Note { title, summary: meta.summary, status: meta.status, color: meta.color, new: waiting.len(), oldest, updated: meta.updated, name });
        }
        notes.sort_by_key(|t| (t.title.to_lowercase(), t.name.clone()));
        Ok(notes)
    }

    /// The Notes pane beyond the notes themselves (indexes.rs): every
    /// index with its rows and what waits below it, and Unsorted, what the
    /// top index doesn't lead to. Worked out from the files each time.
    pub fn pane(&self) -> Result<crate::indexes::Pane> {
        let files = self.note_files();
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        let mut texts = std::collections::BTreeMap::new();
        // An index's rows are its links to notes, read from the link index
        // (epic links, LINK-8), in order, each once.
        let (rows_of, mut edges) = self.links(|links| {
            let mut rows_of: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
            let mut edges = Vec::new();
            for from in links.files() {
                let Some(name) = from.note() else { continue };
                let mut rows: Vec<String> = Vec::new();
                for to in links.forward(&from.path).iter().filter_map(|l| l.note()) {
                    if to != name && !rows.iter().any(|r| r == to) {
                        rows.push(to.to_owned());
                    }
                }
                if from.index {
                    rows_of.insert(name.to_owned(), rows);
                } else if !from.archived {
                    edges.extend(rows.into_iter().map(|to| crate::indexes::NoteEdge { from: name.to_owned(), to }));
                }
            }
            (rows_of, edges)
        });
        let read: Vec<crate::indexes::File> = files
            .iter()
            .map(|(name, text)| {
                let meta = crate::notes::meta(text);
                let rows = meta.index.then(|| {
                    texts.insert(name.as_str(), text.as_str());
                    rows_of.get(name).into_iter().flatten().filter(|n| names.contains(&n.as_str())).cloned().collect()
                });
                let waiting = (!meta.index).then(|| crate::notes::new_items(text).iter().filter_map(|l| l.target.get(..10).map(str::to_owned)).min()).flatten();
                crate::indexes::File { name: name.clone(), title: crate::notes::title_of(name, &meta).to_owned(), rows, archived: meta.status == crate::notes::Status::Archived, waiting }
            })
            .collect();
        let mut pane = crate::indexes::pane(&read);
        // A note's links to other notes there, neither archived nor an index.
        let live = |name: &str| read.iter().any(|f| f.name == name && f.rows.is_none() && !f.archived);
        edges.retain(|e| live(&e.from) && live(&e.to));
        edges.sort();
        edges.dedup();
        pane.links = edges;
        for index in &mut pane.indexes {
            index.unread = crate::indexes::unread(texts[index.name.as_str()], &index.rows);
            index.review = crate::merge::pending(&self.root, &crate::notes::path(&index.name)).is_ok_and(|waiting| !waiting.is_empty());
        }
        Ok(pane)
    }

    /// The text of index `name`, checked to be one. The top index that
    /// isn't there yet reads as a new one: it is written with its first row.
    fn index_text(&self, name: &str) -> Result<String> {
        let path = self.note_path(name)?;
        match fs::read_to_string(&path) {
            Ok(text) if crate::notes::meta(&text).index => Ok(text),
            Ok(_) => Err(Error::new("invalid", format!("{name} isn't an index"))),
            Err(_) if name == crate::indexes::TOP => Ok(crate::indexes::new_file()),
            Err(_) => Err(Error::new("not_found", format!("No index {name}"))),
        }
    }

    /// Changes index `name` by `change` (given its text, `None` for no
    /// change): whether it changed. Writes the top index if it wasn't there.
    fn change_index(&self, name: &str, change: impl FnOnce(&str) -> Option<String>) -> Result<bool> {
        let text = self.index_text(name)?;
        let path = self.note_path(name)?;
        if !path.exists() {
            let Some(text) = change(&text) else { return Ok(false) };
            self.make_dir(path.parent().expect("in notes/"))?;
            atomic_write(&path, text.as_bytes())?;
            return Ok(true);
        }
        self.change_note(name, change)
    }

    /// Makes an index titled `title` (taken, `title 2` …) and links it at
    /// the end of index `within`. Its name.
    pub fn create_index(&self, title: &str, within: &str) -> Result<String> {
        let (name, text) = self.new_index(title)?;
        self.index_text(within)?;
        let path = self.note_path(&name)?;
        self.make_dir(path.parent().expect("in notes/"))?;
        atomic_write(&path, text.as_bytes())?;
        self.file_in_index(within, &name)?;
        Ok(name)
    }

    /// The name and file a new index titled `title` would have, without
    /// writing it (the pod's agent writes it through its store; TI-5).
    pub fn new_index(&self, title: &str) -> Result<(String, String)> {
        let title = crate::notes::one_line(title);
        if title.is_empty() {
            return Err(Error::new("invalid", "Give the index a name"));
        }
        let (name, _) = self.free_name(&title)?;
        Ok((name, crate::indexes::new_file()))
    }

    /// Links `name` (a note or an index) at the end of index
    /// `index`: `false` if it is there already.
    pub fn file_in_index(&self, index: &str, name: &str) -> Result<bool> {
        if name == index || name == crate::indexes::TOP {
            return Err(Error::new("invalid", "An index doesn't go in itself, and the top one in none"));
        }
        let text = fs::read_to_string(self.note_path(name)?).map_err(|_| Error::new("not_found", format!("No note or index {name}")))?;
        let title = crate::notes::title_of(name, &crate::notes::meta(&text)).to_owned();
        self.change_index(index, |text| crate::indexes::with_row(text, name, &title))
    }

    /// Takes `name`'s link out of index `index`: `false` if it had none.
    /// With its last link gone a file is in Unsorted, nothing else.
    pub fn take_out_of_index(&self, index: &str, name: &str) -> Result<bool> {
        self.change_index(index, |text| crate::indexes::without_row(text, name))
    }

    /// The rows of index `text` the pane draws: files that are there and
    /// not archived.
    fn drawn(&self, text: &str) -> Vec<String> {
        let files = self.note_files();
        crate::indexes::rows(text).into_iter().filter(|n| files.iter().any(|(name, t)| name == n && crate::notes::meta(t).status == crate::notes::Status::Active)).collect()
    }

    /// Moves `name`'s row in index `index` to place `to` (from 0) among
    /// the rows the pane draws, where it was dropped. The rows' lines change
    /// places; every other line of the file stays where it is.
    pub fn move_in_index(&self, index: &str, name: &str, to: usize) -> Result<()> {
        let text = self.index_text(index)?;
        let drawn = self.drawn(&text);
        let mut order = drawn.clone();
        let Some(at) = order.iter().position(|n| n == name) else {
            return Err(Error::new("not_found", format!("{name} has no row in {index}")));
        };
        let moved = order.remove(at);
        order.insert(to.min(order.len()), moved);
        // The rows not drawn (archived) keep their places among the others.
        let mut next = order.into_iter();
        let all: Vec<String> = crate::indexes::rows(&text).into_iter().map(|n| if drawn.contains(&n) { next.next().expect("as many drawn") } else { n }).collect();
        self.change_index(index, |text| crate::indexes::reordered(text, &all))?;
        Ok(())
    }

    /// Deletes index `name`, into the trash as a note goes: its link is
    /// taken out of the indexes holding it, and what was only in it shows
    /// in Unsorted. Not the top index.
    pub fn delete_index(&self, name: &str) -> Result<()> {
        if name == crate::indexes::TOP {
            return Err(Error::new("invalid", "The top index stays"));
        }
        self.index_text(name)?;
        self.trash_note_file(name)?;
        self.unlink(name)
    }

    /// Takes `name`'s link out of every index.
    fn unlink(&self, name: &str) -> Result<()> {
        for (index, text) in self.note_files() {
            if crate::notes::meta(&text).index {
                self.change_note(&index, |text| crate::indexes::without_row(text, name))?;
            }
        }
        Ok(())
    }

    /// A journal from before note indexes, converted once: with no top
    /// index and a note that has `order:`, the top index is written from
    /// the order the tab showed (those with a place first, then by title,
    /// the active ones) and `order:` taken out of every file. Nothing
    /// otherwise, so it runs once a journal. Whether it converted.
    pub fn convert_order(&self) -> Result<bool> {
        let files = self.note_files();
        if files.iter().any(|(name, _)| name == crate::indexes::TOP) {
            return Ok(false);
        }
        let mut placed: Vec<(u32, String, String)> = Vec::new();
        let mut ordered = false;
        for (name, text) in &files {
            let meta = crate::notes::meta(text);
            ordered |= meta.order.is_some();
            if !meta.index && meta.status == crate::notes::Status::Active {
                placed.push((meta.order.unwrap_or(u32::MAX), crate::notes::title_of(name, &meta).to_lowercase(), name.clone()));
            }
        }
        if !ordered {
            return Ok(false);
        }
        placed.sort();
        for (_, _, name) in &placed {
            self.file_in_index(crate::indexes::TOP, name)?;
        }
        for (name, text) in &files {
            if crate::notes::meta(text).order.is_some() {
                self.change_note(name, |text| Some(crate::notes::without_field(text, "order")))?;
            }
        }
        Ok(true)
    }

    /// Makes a note titled `title` (or, taken, `title 2`, `title 3` …), in
    /// the first colour no note has, with no summary yet (TC-4: a note
    /// starts with its name). Its name.
    pub fn create_note(&self, title: &str) -> Result<String> {
        let (name, text) = self.new_note(title)?;
        let path = self.note_path(&name)?;
        self.make_dir(path.parent().expect("in notes/"))?;
        if path.exists() {
            return Err(Error::new("conflict", "A note by that name is there already"));
        }
        atomic_write(&path, text.as_bytes())?;
        Ok(name)
    }

    /// A free name from `title` (`title`, `title 2` …) and the first colour
    /// no note has.
    fn free_name(&self, title: &str) -> Result<(String, &'static str)> {
        if !crate::notes::is_name(title) {
            return Err(Error::new("invalid", "A note's title can't have / \\ : * ? \" < > | and has at most 60 characters"));
        }
        let notes = self.notes()?;
        // An index's name is taken too, and the top index's by no note.
        let files: Vec<String> = self.note_files().into_iter().map(|(name, _)| name.to_lowercase()).collect();
        let taken = |name: &str| name.eq_ignore_ascii_case(crate::indexes::TOP) || files.contains(&name.to_lowercase());
        // A long title is cut to leave room for its number: `title 2` past
        // `MAX_TITLE` is no name, and looking on for one never ended.
        let numbered = |n: usize| {
            let room = crate::notes::MAX_TITLE - format!(" {n}").len();
            format!("{} {n}", title.chars().take(room).collect::<String>().trim_end())
        };
        let name = (1..).map(|n| if n == 1 { title.to_owned() } else { numbered(n) }).find(|n| !taken(n) && crate::notes::is_name(n)).expect("a free name");
        let colors: Vec<Option<String>> = notes.into_iter().map(|t| t.color).collect();
        Ok((name, crate::notes::next_color(&colors)))
    }

    /// The name and file a new note titled `title` would have, as
    /// `create_note` makes it, without writing it: the pod writes it
    /// through its store (the agent's `create_note`, TOP-8).
    pub fn new_note(&self, title: &str) -> Result<(String, String)> {
        let title = crate::notes::one_line(title);
        if title.is_empty() {
            return Err(Error::new("invalid", "Give the note a name"));
        }
        let (name, color) = self.free_name(&title)?;
        Ok((name, new_stamped(&crate::notes::new_file(color))))
    }

    /// Note `name`: its document without the front matter and New
    /// (`content`), and the file's mtime, as a note; with its front
    /// matter's fields and the logs waiting in New.
    pub fn read_note(&self, name: &str) -> Result<NotePage> {
        let path = self.note_path(name)?;
        if !path.is_file() {
            return Err(Error::new("not_found", "No such note"));
        }
        let note = read_text(&path)?;
        let meta = crate::notes::meta(&note.content);
        let new = crate::notes::new_items(&note.content);
        let content = crate::notes::document(&note.content);
        Ok(NotePage { file: FileText { content, ..note }, meta, new })
    }

    /// Writes note `name`'s document `doc` (as `read_note` gives it), its
    /// front matter and New kept as on disk; `seen` and `force` as
    /// `write_note` takes them.
    pub fn write_note(&self, name: &str, doc: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let path = self.note_path(name)?;
        let text = fs::read_to_string(&path).unwrap_or_default();
        write_text(&path, &crate::notes::stamped(Some(&text), &crate::notes::with_document(&text, doc), &crate::notes::today()), seen, force)
    }

    /// Changes note `name`'s file by `change` (given its text, `None` for
    /// no change), checked against the file's mtime: whether it changed.
    fn change_note(&self, name: &str, change: impl FnOnce(&str) -> Option<String>) -> Result<bool> {
        let path = self.note_path(name)?;
        let note = read_text(&path)?;
        if note.mtime.is_none() {
            return Err(Error::new("not_found", "No such note"));
        }
        let Some(text) = change(&note.content) else { return Ok(false) };
        let text = crate::notes::stamped(Some(&note.content), &text, &crate::notes::today());
        write_text(&path, &text, note.mtime, false)?;
        Ok(true)
    }

    /// Note `name`'s threads (docs/epics/note-threads.md),
    /// `notes/<name>/threads.md`; empty if it has none yet.
    pub fn read_threads(&self, name: &str) -> Result<FileText> {
        self.note_path(name)?;
        read_text(&crate::sync::paths::resolve(&self.root, &crate::notes::threads_path(name)).map_err(|e| Error::new("invalid", e.to_string()))?)
    }

    /// Writes note `name`'s threads, as `write_text` does.
    pub fn write_threads(&self, name: &str, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        self.note_path(name)?;
        let path = crate::sync::paths::resolve(&self.root, &crate::notes::threads_path(name)).map_err(|e| Error::new("invalid", e.to_string()))?;
        if let Some(dir) = path.parent() {
            self.make_dir(dir)?;
        }
        write_text(&path, content, seen, force)
    }

    /// The entries of `date` that a note links (its N marks: epic links,
    /// LINK-7), each with the note's name and colour, from the link index:
    /// links alone, so not a log only proposed in a note's New. Not an
    /// index's link, which files notes, not logs.
    pub fn note_dots(&self, date: &str) -> Result<Vec<NoteDot>> {
        parse_date(date)?;
        let prefix = format!("{date}.md#");
        let mut dots: Vec<NoteDot> = self.links(|links| {
            links
                .back(&format!("{date}.md"))
                .into_iter()
                .filter(|b| b.link.kind == crate::links::Kind::Log && !b.from.index)
                .filter_map(|b| {
                    let note = b.from.note()?.to_owned();
                    let anchor = b.link.target.strip_prefix(&prefix)?;
                    Some(NoteDot { created: anchor.replace('T', " "), note, title: b.from.title.clone(), color: b.from.color.clone() })
                })
                .collect()
        });
        // By the notes' titles, as the notes are listed.
        dots.sort_by(|a, b| (a.title.to_lowercase(), &a.note).cmp(&(b.title.to_lowercase(), &b.note)));
        Ok(dots)
    }

    /// Puts the log at `target` (`2026-11-08.md#12:40`) in note `name`'s
    /// New, as `label`; `false` if it is in the note already (TOP-3).
    pub fn add_to_note(&self, name: &str, label: &str, target: &str) -> Result<bool> {
        self.add_to_note_line(name, label, target, "")
    }

    /// `add_to_note`, the row with a `line` on how the log bears on the
    /// note (`notes::with_new_line`), as the pod's router writes one.
    pub fn add_to_note_line(&self, name: &str, label: &str, target: &str, line: &str) -> Result<bool> {
        if crate::daylinks::parse(target).is_none() {
            return Err(Error::new("invalid", "Not a link to a day"));
        }
        self.change_note(name, |text| crate::notes::with_new_line(text, label, target, line))
    }

    /// Takes the log at `target` out of note `name`'s New, and nothing
    /// else: the document and its links stay (`dismiss_from_note` takes
    /// those too). `false` if it doesn't wait there.
    pub fn take_out_of_new(&self, name: &str, target: &str) -> Result<bool> {
        self.change_note(name, |text| crate::notes::without_new(text, target))
    }

    /// Settles note `name`'s New after a merge written by another hand (a
    /// local journal's agent, through `todayd-mcp`), as the pod's merge
    /// leaves it (`notes::with_merged`): `sort` is given the file and says
    /// which of the waiting logs went into the document, which leave New,
    /// and which were left out, which stay there marked so. The document
    /// stays as it is. `false` when `sort` names none.
    pub fn settle_merge(&self, name: &str, sort: impl FnOnce(&str) -> (Vec<crate::notes::Logged>, Vec<String>)) -> Result<bool> {
        self.change_note(name, |text| {
            let (merged, left_out) = sort(text);
            (!merged.is_empty() || !left_out.is_empty()).then(|| crate::notes::with_merged(text, &crate::notes::document(text), &merged, &left_out))
        })
    }

    /// Takes the log at `target` out of note `name` (TOP-3): out of New
    /// and its links in the document made plain words.
    pub fn dismiss_from_note(&self, name: &str, target: &str) -> Result<bool> {
        self.change_note(name, |text| crate::notes::without_log(text, target))
    }

    /// Takes an update to a merged log out of note `name`'s New: skipped,
    /// it stays a source as merged before.
    pub fn skip_note_update(&self, name: &str, target: &str) -> Result<bool> {
        self.change_note(name, |text| crate::notes::new_items(text).iter().any(|l| l.target == target && l.updated).then(|| crate::notes::without_new(text, target)).flatten())
    }

    /// Marks a log the last merge left out of note `name` to merge anyway:
    /// the next merge folds it in, however loose a fit.
    pub fn force_note_log(&self, name: &str, target: &str) -> Result<bool> {
        self.change_note(name, |text| crate::notes::with_forced(text, target))
    }

    /// Sets one of note `name`'s fields: `summary` (what it holds, the `>`
    /// paragraph at its document's top, TC-8),
    /// `status` (`active`, `archived`), `color` (a section colour), or
    /// `title` (what it shows, up to `MAX_TITLE` characters; empty shows its
    /// file's name again).
    pub fn set_note_field(&self, name: &str, key: &str, value: &str) -> Result<()> {
        let ok = match key {
            "title" => crate::notes::one_line(value).chars().count() <= crate::notes::MAX_TITLE,
            "summary" => true,
            "status" => matches!(value, "active" | "archived"),
            "color" => crate::template::COLORS.contains(&value),
            _ => false,
        };
        if !ok {
            return Err(Error::new("invalid", format!("Not a note's {key}")));
        }
        if key == "summary" {
            crate::notes::check_summary(value).map_err(|why| Error::new("invalid", why))?;
        }
        let empty = crate::notes::one_line(value).is_empty();
        self.change_note(name, |text| {
            Some(match key {
                // Mine now: an old description goes with it.
                // Checked above: it fits.
                "summary" => crate::notes::with_summary(text, value).ok()?,
                "title" if empty => crate::notes::without_field(text, key),
                _ => crate::notes::with_field(text, key, value),
            })
        })?;
        Ok(())
    }

    /// Deletes archived note `name` (WF-2: mine alone, from its page): its
    /// file and its folder (its threads) go to `.todayd/trash/notes/`,
    /// which syncs, so it can be put back by hand on any device. Refused
    /// for an active note: archive it first.
    pub fn delete_note(&self, name: &str) -> Result<()> {
        let path = self.note_path(name)?;
        let text = fs::read_to_string(&path).map_err(|_| Error::new("not_found", "No such note"))?;
        if crate::notes::meta(&text).status != crate::notes::Status::Archived {
            return Err(Error::new("invalid", "Archive the note before deleting it"));
        }
        self.trash_note_file(name)?;
        // Out of every index too, so a later note of its name doesn't turn up where it was.
        self.unlink(name)
    }

    /// Moves `notes/<name>.md` and its folder to `.todayd/trash/notes/`.
    fn trash_note_file(&self, name: &str) -> Result<()> {
        let path = self.note_path(name)?;
        let trash = self.root.join(".todayd").join("trash").join(crate::notes::FOLDER);
        let mut into = trash.join(name);
        let mut n = 2;
        while into.exists() {
            into = trash.join(format!("{name} {n}"));
            n += 1;
        }
        self.make_dir(&into)?;
        let folder = path.with_extension("");
        if folder.is_dir() {
            fs::rename(&folder, into.join(name))?;
        }
        fs::rename(&path, into.join(format!("{name}.md")))?;
        Ok(())
    }

    /// Writes the agent's memory file `name`, as `write_text` does.
    pub fn write_memory(&self, name: &str, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
        let path = self.memory_path(name)?;
        if let Some(dir) = path.parent() {
            self.make_dir(dir)?;
        }
        write_text(&path, content, seen, force)
    }

    /// Records `gone` as forgotten in the journal's memory record
    /// (`memory::RECORD`), once each, as the pod does: for a local
    /// journal's agent, so that a memory I had it forget isn't learned
    /// again from its day once the journal is on a pod. Read and written
    /// again if the file changed in between; a record that doesn't read
    /// starts over, as on the pod.
    pub fn forget_memories(&self, gone: &[crate::memory::Forgotten]) -> Result<()> {
        if gone.is_empty() {
            return Ok(());
        }
        let path = crate::sync::paths::resolve(&self.root, crate::memory::RECORD).map_err(|e| Error::new("invalid", e.to_string()))?;
        for _ in 0..5 {
            let before = read_text(&path)?;
            let mut record: crate::memory::Record = serde_json::from_str(&before.content).unwrap_or_default();
            let was = record.clone();
            record.forget(gone);
            if record == was && before.mtime.is_some() {
                return Ok(());
            }
            if let Some(dir) = path.parent() {
                self.make_dir(dir)?;
            }
            let json = serde_json::to_string_pretty(&record).map_err(|e| Error::new("io", e.to_string()))?;
            match write_text(&path, &format!("{json}\n"), before.mtime, false) {
                Ok(_) => return Ok(()),
                Err(e) if e.kind == "conflict" => continue,
                Err(e) => return Err(e),
            }
        }
        Err(Error::new("conflict", "The memory record kept changing on disk"))
    }
}

/// A note in the Notes tab (notes.rs).
#[derive(Debug, Clone, Serialize)]
pub struct Note {
    /// Its file's name: what the app and the pod know it by.
    pub name: String,
    /// What it shows: its `title:`, or its name (WF-2).
    pub title: String,
    /// What it holds (TC-1); empty for a new note.
    pub summary: String,
    pub status: crate::notes::Status,
    pub color: Option<String>,
    /// Logs waiting in its New.
    pub new: usize,
    /// The day of the oldest log waiting in its New (`YYYY-MM-DD`).
    pub oldest: Option<String>,
    /// The day its document last changed (`updated:`), if the file says:
    /// the log's menu lists the notes changed last first.
    pub updated: Option<String>,
}

/// An entry in a note: its dot in the entry's header (TOP-2).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteDot {
    /// The entry's creation time, as its marker has it.
    pub created: String,
    pub note: String,
    /// The note's title, for its tooltip.
    pub title: String,
    pub color: Option<String>,
}

/// A note opened on its page: its document as a note, and its fields.
#[derive(Debug, Serialize)]
pub struct NotePage {
    pub file: FileText,
    pub meta: crate::notes::Meta,
    /// The logs waiting in its New.
    pub new: Vec<crate::notes::Logged>,
}

/// Reads a note file (a day, a template). A missing file reads as an empty
/// note with no mtime.
pub fn read_text(path: &Path) -> Result<FileText> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(FileText {
                content: String::new(),
                line_ending: LineEnding::Lf,
                mtime: None,
            });
        }
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() {
        return Err(Error::new("invalid", "Not a regular file"));
    }
    // The mtime is taken before the bytes: if the file changes in
    // between, the next save sees a mismatch instead of overwriting.
    let mtime = mtime_ms(&meta)?;
    let content = String::from_utf8(fs::read(path)?)
        .map_err(|_| Error::new("invalid", "File is not valid UTF-8 text"))?;
    Ok(FileText {
        line_ending: detect_line_ending(&content),
        content,
        mtime: Some(mtime),
    })
}

/// A new note's or note's file with the day it is made (`notes::stamped`).
fn new_stamped(file: &str) -> String {
    crate::notes::stamped(None, file, &crate::notes::today())
}

/// Writes a note file and returns its new mtime. `seen` is the mtime the
/// caller last read (`None`: the file did not exist); unless `force` is set,
/// the write is refused (`kind: "conflict"`) if the file was changed,
/// created or removed since. A missing file is not created for empty
/// content, in which case the result is `None`.
pub fn write_text(path: &Path, content: &str, seen: Option<u64>, force: bool) -> Result<Option<u64>> {
    let on_disk = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Some(mtime_ms(&meta)?),
        Ok(_) => return Err(Error::new("invalid", "Not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if !force && on_disk != seen {
        let message = match on_disk {
            Some(_) => "The file was changed on disk",
            None => "The file was deleted or moved on disk",
        };
        return Err(Error::new("conflict", message));
    }
    if on_disk.is_none() && content.is_empty() {
        return Ok(None);
    }
    atomic_write(path, content.as_bytes())?;
    mtime_ms(&fs::metadata(path)?).map(Some)
}

/// The day's preview line (see `Day::preview`). Empty if it has none.
pub fn preview(log: &DayLog) -> String {
    log.entries
        .iter()
        .map(|entry| entry.body.as_str())
        .chain([log.preamble.as_str()])
        .flat_map(str::lines)
        .filter(|line| !about_day(line))
        .map(|line| line.trim_start_matches('\u{feff}').trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(PREVIEW_CHARS).collect())
        .unwrap_or_default()
}

/// The day's subtitle: the words of a subtitle line opening the file.
pub fn subtitle(log: &DayLog) -> String {
    log.preamble.lines().next().and_then(subtitle_in).unwrap_or_default().to_owned()
}

/// The day's summary: the sentences of a summary line among the file's
/// first two lines (after its subtitle, if any).
pub fn summary(log: &DayLog) -> String {
    log.preamble.lines().take(2).find_map(summary_in).unwrap_or_default().to_owned()
}

/// A day as one line of a list of days for an agent (`list_days`): its
/// date and weekday, its subtitle when it has one, and what says the day
/// best, its summary, or the start of its first entry where it has none.
pub fn day_line(date: NaiveDate, text: &str) -> String {
    let log = DayLog::parse(text);
    let (subtitle, summary) = (subtitle(&log), summary(&log));
    let about = if summary.is_empty() { preview(&log) } else { summary };
    let mut line = date.format("%Y-%m-%d %a").to_string();
    for part in [subtitle, about].iter().filter(|p| !p.is_empty()) {
        line.push_str(" | ");
        line.push_str(part);
    }
    line
}

fn mtime_ms(meta: &Metadata) -> Result<u64> {
    let since_epoch = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| Error::new("io", e.to_string()))?;
    Ok(since_epoch.as_millis() as u64)
}

fn detect_line_ending(text: &str) -> LineEnding {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count() - crlf;
    let cr = text.matches('\r').count() - crlf;
    match (crlf, lf, cr) {
        (_, _, 0) if crlf == 0 => LineEnding::Lf,
        (_, 0, 0) => LineEnding::Crlf,
        _ => LineEnding::Mixed,
    }
}

/// Writes to a hidden temp file next to `path`, then renames it into place,
/// so a crash mid-write can't leave a truncated file.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = path.with_file_name(format!(".{file_name}.todayd-tmp"));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        if let Ok(existing) = fs::metadata(path) {
            file.set_permissions(existing.permissions())?;
        }
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const DAY: &str = "2026-10-13";

    fn journal() -> (TempDir, Journal) {
        let dir = TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn file_names(dir: &TempDir) -> Vec<String> {
        fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn create_makes_the_folder_or_reuses_it() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("My Journal");
        Journal::create(&path).unwrap();
        assert!(path.is_dir());

        fs::write(path.join(format!("{DAY}.md")), "kept").unwrap();
        let journal = Journal::create(&path).unwrap();
        assert_eq!(journal.read_day(DAY).unwrap().content, "kept");

        let file = dir.path().join("not-a-folder");
        fs::write(&file, "").unwrap();
        assert!(Journal::create(&file).is_err());
    }

    /// The top index's rows, and Unsorted.
    fn shown(journal: &Journal) -> (Vec<String>, Vec<String>) {
        let pane = journal.pane().unwrap();
        (pane.indexes.iter().find(|i| i.name == "index").map(|i| i.rows.clone()).unwrap_or_default(), pane.unsorted)
    }

    /// Epic links, LINK-8: an index's rows are its links to notes, and the
    /// pane carries the notes' links to one another for the graph.
    #[test]
    fn the_pane_reads_rows_and_note_links_from_the_link_index() {
        let (dir, journal) = journal();
        let notes = dir.path().join("notes");
        fs::create_dir_all(&notes).unwrap();
        fs::write(notes.join("index.md"), "---\nkind: index\n---\n\n- [A](A.md) and [B](B.md)\n- `[not](C.md)`\n").unwrap();
        fs::write(notes.join("A.md"), "---\nstatus: active\n---\n\nSee [B](B.md#Plan), [B again](B.md) and [gone](Gone.md).\n").unwrap();
        fs::write(notes.join("B.md"), "---\nstatus: active\n---\n\nNothing.\n").unwrap();
        fs::write(notes.join("C.md"), "---\nstatus: archived\n---\n\nOnce [A](A.md).\n").unwrap();
        let pane = journal.pane().unwrap();
        let top = pane.indexes.iter().find(|i| i.name == crate::indexes::TOP).unwrap();
        assert_eq!(top.rows, ["A", "B"]);
        assert_eq!(pane.links, [crate::indexes::NoteEdge { from: "A".into(), to: "B".into() }]);
    }

    #[test]
    fn the_pane_is_the_top_index_and_what_it_does_not_reach() {
        let (dir, journal) = journal();
        for title in ["Bravo", "alpha", "Charlie"] {
            journal.create_note(title).unwrap();
        }
        // No top index: every note in Unsorted, by title, and no file made by reading.
        assert_eq!(shown(&journal), (vec![], vec!["alpha".to_owned(), "Bravo".into(), "Charlie".into()]));
        assert!(!dir.path().join("notes/index.md").exists());
        // Its first row writes it.
        assert!(journal.file_in_index("index", "Charlie").unwrap());
        assert!(!journal.file_in_index("index", "Charlie").unwrap());
        journal.file_in_index("index", "alpha").unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("notes/index.md")).unwrap(), "---\nkind: index\n---\n\n- [Charlie](Charlie.md)\n- [alpha](alpha.md)\n");
        assert_eq!(shown(&journal), (vec!["Charlie".to_owned(), "alpha".into()], vec!["Bravo".to_owned()]));
        // An index is no note, and no note takes its name or the top one's.
        assert_eq!(journal.notes().unwrap().len(), 3);
        assert_eq!(journal.create_note("Index").unwrap(), "Index 2");
        journal.set_note_field("Index 2", "status", "archived").unwrap();
        journal.delete_note("Index 2").unwrap();
        assert_eq!(journal.file_in_index("index", "index").unwrap_err().kind, "invalid");
        assert_eq!(journal.file_in_index("index", "Nope").unwrap_err().kind, "not_found");
        assert_eq!(journal.file_in_index("alpha", "Bravo").unwrap_err().kind, "invalid");

        // A reorder moves the rows' lines; a heading and my words stay.
        fs::write(dir.path().join("notes/index.md"), "---\nkind: index\n---\n\n## First\n\n- [Charlie](Charlie.md) soon\nmine\n- [alpha](alpha.md)\n- [Bravo](../notes/Bravo.md)\n").unwrap();
        journal.move_in_index("index", "Bravo", 0).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("notes/index.md")).unwrap(), "---\nkind: index\n---\n\n## First\n\n- [Bravo](../notes/Bravo.md)\nmine\n- [Charlie](Charlie.md) soon\n- [alpha](alpha.md)\n");
        // An archived note's row isn't counted in the places, and keeps its own.
        journal.set_note_field("Charlie", "status", "archived").unwrap();
        journal.move_in_index("index", "alpha", 0).unwrap();
        assert_eq!(shown(&journal).0, ["alpha", "Charlie", "Bravo"]);
        assert_eq!(journal.move_in_index("index", "Charlie", 0).unwrap_err().kind, "not_found");
        journal.set_note_field("Charlie", "status", "active").unwrap();

        // The top index deleted by hand: everything in Unsorted, and filing writes it again.
        fs::remove_file(dir.path().join("notes/index.md")).unwrap();
        assert_eq!(shown(&journal), (vec![], vec!["alpha".to_owned(), "Bravo".into(), "Charlie".into()]));
        journal.file_in_index("index", "Bravo").unwrap();
        assert_eq!(shown(&journal), (vec!["Bravo".to_owned()], vec!["alpha".to_owned(), "Charlie".into()]));
        assert!(crate::sync::paths::check("notes/index.md").is_ok());
    }

    #[test]
    fn an_index_holds_notes_and_indexes_and_leaves_them_when_it_goes() {
        let (dir, journal) = journal();
        for title in ["Kotor trip", "Ostia", "Budget"] {
            journal.create_note(title).unwrap();
        }
        let travel = journal.create_index("Travel", "index").unwrap();
        let trips = journal.create_index("Trips", &travel).unwrap();
        assert_eq!(journal.create_index("travel", "index").unwrap(), "travel 2");
        journal.delete_index("travel 2").unwrap();
        assert_eq!(journal.create_index("X", "Nope").unwrap_err().kind, "not_found");
        assert!(!dir.path().join("notes/X.md").exists());
        // A note in two indexes, one a level down.
        journal.file_in_index(&travel, "Kotor trip").unwrap();
        journal.file_in_index(&trips, "Kotor trip").unwrap();
        journal.file_in_index(&trips, "Ostia").unwrap();
        journal.add_to_note("Kotor trip", "Resort", "2026-11-08.md#12:40").unwrap();
        let pane = journal.pane().unwrap();
        let of = |name: &str| pane.indexes.iter().find(|i| i.name == name).unwrap();
        assert_eq!(of("index").rows, ["Travel"]);
        assert_eq!(of("Travel").rows, ["Trips", "Kotor trip"]);
        assert_eq!(of("Trips").rows, ["Kotor trip", "Ostia"]);
        // The log waiting two levels down counts on each row above, once.
        assert_eq!((of("index").waiting, of("Travel").waiting, of("Trips").waiting), (1, 1, 1));
        assert_eq!(of("Travel").oldest.as_deref(), Some("2026-11-08"));
        assert_eq!(pane.unsorted, ["Budget"]);
        let before = fs::read_to_string(dir.path().join("notes/Travel.md")).unwrap();
        journal.dismiss_from_note("Kotor trip", "2026-11-08.md#12:40").unwrap();
        assert_eq!(journal.pane().unwrap().indexes.iter().map(|i| i.waiting).sum::<usize>(), 0);
        assert_eq!(fs::read_to_string(dir.path().join("notes/Travel.md")).unwrap(), before);

        // Out of both, it is in Unsorted and still opens.
        assert!(journal.take_out_of_index(&travel, "Kotor trip").unwrap());
        assert!(journal.take_out_of_index(&trips, "Kotor trip").unwrap());
        assert!(!journal.take_out_of_index(&trips, "Kotor trip").unwrap());
        assert_eq!(journal.pane().unwrap().unsorted, ["Budget", "Kotor trip"]);
        assert!(journal.read_note("Kotor trip").is_ok());
        journal.file_in_index(&trips, "Kotor trip").unwrap();

        // An archived note keeps its links; a deleted one loses them everywhere.
        journal.set_note_field("Ostia", "status", "archived").unwrap();
        assert_eq!(journal.pane().unwrap().indexes.iter().find(|i| i.name == "Trips").unwrap().rows, ["Ostia", "Kotor trip"]);
        assert!(journal.pane().unwrap().unsorted.iter().all(|n| n != "Ostia"));
        journal.delete_note("Ostia").unwrap();
        assert!(!fs::read_to_string(dir.path().join("notes/Trips.md")).unwrap().contains("Ostia"));
        // A deleted index: out of the one that held it, into the trash, its note in Unsorted.
        assert_eq!(journal.delete_index("index").unwrap_err().kind, "invalid");
        assert_eq!(journal.delete_index("Budget").unwrap_err().kind, "invalid");
        journal.delete_index("Trips").unwrap();
        assert!(dir.path().join(".todayd/trash/notes/Trips/Trips.md").exists());
        let pane = journal.pane().unwrap();
        assert_eq!(pane.indexes.iter().find(|i| i.name == "Travel").unwrap().rows, Vec::<String>::new());
        assert_eq!(pane.unsorted, ["Budget", "Kotor trip"]);

        // Two indexes that only link each other show in Unsorted, and nothing hangs.
        fs::write(dir.path().join("notes/Ping.md"), "---\nkind: index\n---\n\n- [Pong](Pong.md)\n- [gone](Gone.md)\n- [web](https://example.com)\n").unwrap();
        fs::write(dir.path().join("notes/Pong.md"), "---\nkind: index\n---\n\n- [Ping](Ping.md)\n- [Ping](Ping.md)\n").unwrap();
        let pane = journal.pane().unwrap();
        assert_eq!(pane.unsorted, ["Budget", "Kotor trip", "Ping", "Pong"]);
        assert_eq!(pane.indexes.iter().map(|i| (i.name.as_str(), i.unread)).collect::<Vec<_>>().iter().filter(|(_, n)| *n > 0).copied().collect::<Vec<_>>().len(), 2);
        assert_eq!(pane.indexes.iter().find(|i| i.name == "Ping").unwrap().unread, 2);
        assert_eq!(pane.indexes.iter().find(|i| i.name == "Pong").unwrap().unread, 1);
    }

    #[test]
    fn the_listed_days_read_only_the_files_the_list_shows() {
        let (dir, journal) = journal();
        for date in ["2026-11-22", "2026-11-21", "2026-08-01", "2026-07-31", "2026-03-05", "2025-12-24"] {
            fs::write(dir.path().join(format!("{date}.md")), format!("<!-- entry 09:00 -->\n{date}\n")).unwrap();
        }
        let read = |latest, months: &[&str]| -> Vec<(String, bool)> {
            let months: Vec<String> = months.iter().map(|m| m.to_string()).collect();
            journal.days_listed("2026-11-22", latest, &months).unwrap().into_iter().map(|d| (d.date, d.detailed)).collect()
        };
        let which = |days: Vec<(String, bool)>| -> Vec<String> { days.into_iter().filter(|d| d.1).map(|d| d.0).collect() };
        // Every day is listed, newest first; read are those from the month three before today's.
        assert_eq!(read(0, &[]).len(), 6);
        assert_eq!(which(read(0, &[])), ["2026-11-22", "2026-11-21", "2026-08-01"]);
        // And the latest so many, however far back; and a month asked for.
        assert_eq!(which(read(4, &[])), ["2026-11-22", "2026-11-21", "2026-08-01", "2026-07-31"]);
        assert_eq!(which(read(0, &["2025-12"])), ["2026-11-22", "2026-11-21", "2026-08-01", "2025-12-24"]);
        // A day not read has its date's words and no preview; one read has its own.
        let days = journal.days_listed("2026-11-22", 0, &[]).unwrap();
        assert_eq!((days[5].label.as_str(), days[5].month.as_str(), days[5].preview.as_str(), days[5].has_log), ("Wed 24", "December 2025", "", true));
        assert_eq!(days[0].preview, "2026-11-22");
        // The months before today's wrap a year's start.
        assert_eq!((recent_from("2026-11-22"), recent_from("2026-02-10"), recent_from("2026-03-31")), ("2026-08-01".to_owned(), "2025-11-01".to_owned(), "2025-12-01".to_owned()));
    }

    /// Day summaries off: a day's row has its counts and none of the agent's
    /// words; a day with no log has a few words of its own; a day not read
    /// stays as it was, and no file is touched.
    #[test]
    fn with_day_summaries_off_a_day_is_said_in_counts() {
        let (dir, journal) = journal();
        let busy = "<!-- subtitle Bulb Season -->\n<!-- summary You ordered tulip bulbs. -->\n<!-- entry 09:00 -->\nBought bulbs.\n<!-- reply 09:05 -->\nWhich ones?\n<!-- entry 10:00 -->\nPlanted them.\n";
        fs::write(dir.path().join("2026-11-22.md"), busy).unwrap();
        fs::write(dir.path().join("2026-11-21.md"), "<!-- section todo -->\n- [ ] water\n").unwrap();
        fs::write(dir.path().join("2026-11-20.md"), "Only a line above any post.\n").unwrap();
        fs::write(dir.path().join("2025-12-24.md"), busy).unwrap();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        fs::write(dir.path().join("notes/Tulips.md"), "---\ncreated: 2026-11-22\nupdated: 2026-11-22\n---\n").unwrap();
        fs::write(dir.path().join("notes/Garden.md"), "---\nkind: index\ncreated: 2026-11-22\n---\n").unwrap();
        fs::write(dir.path().join("notes/Old.md"), "No dates.\n").unwrap();

        let mut days = journal.days_listed("2026-11-22", 0, &[]).unwrap();
        assert_eq!((days[0].subtitle.as_str(), days[0].stats.as_str()), ("Bulb Season", ""));
        journal.without_summaries(&mut days, "en");
        let row = |d: &Day| (d.subtitle.clone(), d.summary.clone(), d.stats.clone());
        assert_eq!(row(&days[0]), (String::new(), String::new(), "2 posts · 1 note".to_owned()));
        // No log: its few words, the same at each look.
        assert!(!days[1].has_log && !days[1].stats.is_empty());
        assert_eq!(days[1].stats, crate::daystats::quiet(NaiveDate::from_ymd_opt(2026, 11, 21).unwrap(), "en"));
        // Text above any post: nothing to count, so its first line shows as before.
        assert_eq!((days[2].stats.as_str(), days[2].preview.as_str()), ("", "Only a line above any post."));
        // A day not read says nothing yet.
        assert_eq!((days[3].detailed, days[3].stats.as_str()), (false, ""));
        assert_eq!(fs::read_to_string(dir.path().join("2026-11-22.md")).unwrap(), busy);

        journal.without_summaries(&mut days, "ko");
        assert_eq!(days[0].stats, "기록 2개 · 노트 1개");
    }

    #[test]
    fn a_note_of_the_old_kind_and_a_kind_the_app_does_not_know_are_notes() {
        let (dir, journal) = journal();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        let text = "## New\n\n- [Resort](../2026-11-08.md#12:40)\n";
        fs::write(dir.path().join("notes/Sample.md"), format!("---\nkind: note\nstatus: active\n---\n{text}")).unwrap();
        fs::write(dir.path().join("notes/Slip.md"), "---\nkind: indx\n---\n\n- [A](A.md)\n").unwrap();
        let notes = journal.notes().unwrap();
        // One kind (epics/one-note.md): what waits in its New counts, as any note's.
        assert_eq!(notes.iter().map(|t| (t.name.as_str(), t.new, t.oldest.as_deref())).collect::<Vec<_>>(), [("Sample", 1, Some("2026-11-08")), ("Slip", 0, None)]);
        assert!(journal.pane().unwrap().indexes.is_empty());
        let meta = crate::notes::meta("---\nkind: index\n---\n\n> A quote.\n");
        assert!(meta.index && meta.summary.is_empty());
    }

    #[test]
    fn a_journal_from_before_gets_its_top_index_from_the_order_it_had() {
        let (dir, journal) = journal();
        for title in ["Alpha", "Bravo", "Charlie", "Delta"] {
            journal.create_note(title).unwrap();
        }
        // Nothing to convert: no file is written.
        assert!(!journal.convert_order().unwrap());
        assert!(!dir.path().join("notes/index.md").exists());
        let set = |name: &str, key: &str, value: &str| {
            let path = dir.path().join(format!("notes/{name}.md"));
            fs::write(&path, crate::notes::with_field(&fs::read_to_string(&path).unwrap(), key, value)).unwrap();
        };
        set("Charlie", "order", "1");
        set("Alpha", "order", "2");
        set("Delta", "order", "3");
        set("Delta", "status", "archived");
        assert!(journal.convert_order().unwrap());
        // Those with a place first, then by title; the archived in its fold.
        assert_eq!(shown(&journal), (vec!["Charlie".to_owned(), "Alpha".into(), "Bravo".into()], vec![]));
        for name in ["Alpha", "Bravo", "Charlie", "Delta"] {
            assert!(!fs::read_to_string(dir.path().join(format!("notes/{name}.md"))).unwrap().contains("order"), "{name}");
        }
        // Once: a top index deleted later isn't written again by itself.
        assert!(!journal.convert_order().unwrap());
        fs::remove_file(dir.path().join("notes/index.md")).unwrap();
        assert!(!journal.convert_order().unwrap());
        assert!(!dir.path().join("notes/index.md").exists());
    }

    #[test]
    fn a_long_title_taken_is_cut_to_fit_its_number() {
        let (_dir, journal) = journal();
        let long = "x".repeat(60);
        assert_eq!(journal.create_note(&long).unwrap(), long);
        assert_eq!(journal.create_note(&long).unwrap(), format!("{} 2", "x".repeat(58)));
    }

    #[test]
    fn notes_are_made_read_and_written_with_their_front_matter_kept() {
        let (dir, journal) = journal();
        assert!(journal.notes().unwrap().is_empty());
        // A note starts with its name alone (TC-4).
        let name = journal.create_note("Kotor trip").unwrap();
        assert_eq!(name, "Kotor trip");
        assert_eq!(journal.create_note("kotor trip").unwrap(), "kotor trip 2");
        assert_eq!(journal.create_note("a/b").unwrap_err().kind, "invalid");
        assert_eq!(journal.create_note(" ").unwrap_err().kind, "invalid");
        let notes = journal.notes().unwrap();
        assert_eq!(notes.iter().map(|t| (t.name.as_str(), t.color.as_deref())).collect::<Vec<_>>(), [("Kotor trip", Some("blue")), ("kotor trip 2", Some("green"))]);
        assert_eq!(notes[0].summary, "");

        let opened = journal.read_note("Kotor trip").unwrap();
        assert_eq!(opened.file.content, "");
        journal.write_note("Kotor trip", "## New\n\n- [Resort](../2026-11-08.md#12:40)\n", opened.file.mtime, false).unwrap();
        let text = fs::read_to_string(dir.path().join("notes/Kotor trip.md")).unwrap();
        // Made today, and written today (`notes::stamped`).
        let today = crate::notes::today();
        assert!(text.starts_with(&format!("---\nstatus: active\ncolor: blue\ncreated: {today}\nupdated: {today}\n---\n\n## New\n")), "{text}");
        assert_eq!(journal.notes().unwrap()[0].new, 1);
        assert_eq!(journal.write_note("Kotor trip", "x", Some(1), false).unwrap_err().kind, "conflict");

        assert!(journal.add_to_note("Kotor trip", "Ferry", "2026-11-10.md#09:00").unwrap());
        assert!(!journal.add_to_note("Kotor trip", "Ferry", "2026-11-10.md#09:00").unwrap());
        assert_eq!(journal.add_to_note("Kotor trip", "x", "../etc").unwrap_err().kind, "invalid");
        // New takes as many as I put in: a waiting log is no debt (epic proposals).
        let count = || journal.notes().unwrap().into_iter().find(|t| t.name == "Kotor trip").unwrap();
        let mut filled = Vec::new();
        for d in 11..=20 {
            let target = format!("2026-11-{d}.md#09:00");
            assert!(journal.add_to_note("Kotor trip", "More", &target).unwrap());
            filled.push(target);
        }
        assert_eq!(count().new, 12);
        assert!(count().oldest.is_some());
        for target in &filled {
            assert!(journal.dismiss_from_note("Kotor trip", target).unwrap());
        }
        assert_eq!(journal.read_note("Kotor trip").unwrap().new.len(), 2);
        // A row with how the log bears on the note; out of New alone, and New settled after a merge another hand wrote.
        assert!(journal.add_to_note_line("Kotor trip", "Bus", "2026-11-21.md#09:00", "adds the bus's time.").unwrap());
        assert!(journal.add_to_note("Kotor trip", "Taxi", "2026-11-22.md#09:00").unwrap());
        assert_eq!(journal.add_to_note_line("Kotor trip", "x", "../etc", "y").unwrap_err().kind, "invalid");
        assert_eq!(journal.read_note("Kotor trip").unwrap().new.iter().map(|l| l.line.as_str()).collect::<Vec<_>>(), ["", "", "adds the bus's time", ""]);
        assert!(journal.take_out_of_new("Kotor trip", "2026-11-22.md#09:00").unwrap());
        assert!(!journal.take_out_of_new("Kotor trip", "2026-11-22.md#09:00").unwrap());
        assert!(!journal.settle_merge("Kotor trip", |_| (Vec::new(), Vec::new())).unwrap());
        let settle = |text: &str| crate::notes::new_items(text).into_iter().partition::<Vec<_>, _>(|l| l.label == "Bus");
        assert!(journal.settle_merge("Kotor trip", |text| { let (merged, left) = settle(text); (merged, left.into_iter().filter(|l| l.label == "Resort").map(|l| l.target).collect()) }).unwrap());
        assert_eq!(journal.read_note("Kotor trip").unwrap().new.iter().map(|l| (l.label.as_str(), l.left_out)).collect::<Vec<_>>(), [("Resort", true), ("Ferry", false)]);
        // A log waiting in New is a proposal: no N mark on its day (epic links, LINK-7). A note linking it has one.
        assert!(journal.note_dots("2026-11-10").unwrap().is_empty());
        fs::write(dir.path().join("notes/Ferries.md"), "---\nstatus: active\ncolor: teal\n---\n\nThe [ferry](../2026-11-10.md#09:00), and `[not](../2026-11-10.md#10:00)`.\n").unwrap();
        let dots = journal.note_dots("2026-11-10").unwrap();
        assert_eq!(dots, [NoteDot { created: "09:00".into(), note: "Ferries".into(), title: "Ferries".into(), color: Some("teal".into()) }]);
        assert!(journal.note_dots("2026-11-11").unwrap().is_empty());
        fs::remove_file(dir.path().join("notes/Ferries.md")).unwrap();
        assert!(journal.dismiss_from_note("Kotor trip", "2026-11-10.md#09:00").unwrap());
        journal.set_note_field("Kotor trip", "status", "archived").unwrap();
        assert_eq!(journal.read_note("Kotor trip").unwrap().meta.status, crate::notes::Status::Archived);
        // My summary, its old fields gone with it (TC-1); format and nightly are no settings now.
        fs::write(dir.path().join("notes/Kotor trip.md"), fs::read_to_string(dir.path().join("notes/Kotor trip.md")).unwrap().replace("status: archived", "description: Our trip\nformat: a plan\nnightly: off\nstatus: archived")).unwrap();
        assert_eq!(journal.read_note("Kotor trip").unwrap().meta.summary, "Our trip");
        journal.set_note_field("Kotor trip", "summary", "Our Kotor stay: the resort and two dinners.").unwrap();
        assert_eq!(journal.read_note("Kotor trip").unwrap().meta.summary, "Our Kotor stay: the resort and two dinners.");
        let text = fs::read_to_string(dir.path().join("notes/Kotor trip.md")).unwrap();
        assert!(!text.contains("description:") && !text.contains("format:") && !text.contains("nightly:"), "{text}");
        for key in ["links", "format", "nightly", "description"] {
            assert_eq!(journal.set_note_field("Kotor trip", key, "x").unwrap_err().kind, "invalid");
        }
        let opened = journal.read_note("Kotor trip").unwrap();
        // The summary is the document's first paragraph (TC-8).
        assert_eq!((opened.file.content.as_str(), opened.new.len()), ("> Our Kotor stay: the resort and two dinners.\n", 1));
        assert_eq!(journal.set_note_field("Kotor trip", "color", "mauve").unwrap_err().kind, "invalid");
        assert_eq!(journal.read_note("Nope").unwrap_err().kind, "not_found");
        let threads = journal.read_threads("Kotor trip").unwrap();
        assert_eq!((threads.content.as_str(), threads.mtime), ("", None));
        journal.write_threads("Kotor trip", "<!-- entry 2026-11-07 09:00 -->\nTrains?\n", None, false).unwrap();
        assert_eq!(journal.read_threads("Kotor trip").unwrap().content, "<!-- entry 2026-11-07 09:00 -->\nTrains?\n");
        assert!(crate::sync::paths::scan(dir.path()).unwrap().iter().any(|f| f.path == "notes/Kotor trip/threads.md"));
        assert_eq!(journal.read_threads("../x").unwrap_err().kind, "invalid");
        assert!(crate::sync::paths::check("notes/Kotor trip.md").is_ok());
        assert!(crate::sync::paths::scan(dir.path()).unwrap().iter().any(|f| f.path == "notes/Kotor trip.md"));
    }

    #[test]
    fn a_note_is_renamed_by_its_title_and_deleted_once_archived() {
        let (dir, journal) = journal();
        journal.create_note("Product issues").unwrap();
        journal.create_note("Kotor trip").unwrap();
        journal.set_note_field("Product issues", "title", "  Issues   and bugs ").unwrap();
        let notes = journal.notes().unwrap();
        // Its file keeps its name; it shows, and is ordered by, its title.
        assert_eq!(notes.iter().map(|t| (t.name.as_str(), t.title.as_str())).collect::<Vec<_>>(), [("Product issues", "Issues and bugs"), ("Kotor trip", "Kotor trip")]);
        assert!(dir.path().join("notes/Product issues.md").exists());
        assert_eq!(journal.read_note("Product issues").unwrap().meta.title, "Issues and bugs");
        assert_eq!(journal.set_note_field("Product issues", "title", &"x".repeat(61)).unwrap_err().kind, "invalid");
        journal.set_note_field("Product issues", "title", "").unwrap();
        assert_eq!(journal.notes().unwrap()[1].title, "Product issues");
        assert!(!fs::read_to_string(dir.path().join("notes/Product issues.md")).unwrap().contains("title:"));

        // Deleting: only an archived note, into the trash with its folder.
        journal.write_threads("Kotor trip", "<!-- entry 2026-11-07 09:00 -->\nTrains?\n", None, false).unwrap();
        assert_eq!(journal.delete_note("Kotor trip").unwrap_err().kind, "invalid");
        journal.set_note_field("Kotor trip", "status", "archived").unwrap();
        journal.delete_note("Kotor trip").unwrap();
        assert!(!dir.path().join("notes/Kotor trip.md").exists() && !dir.path().join("notes/Kotor trip").exists());
        assert!(dir.path().join(".todayd/trash/notes/Kotor trip/Kotor trip.md").exists());
        assert!(dir.path().join(".todayd/trash/notes/Kotor trip/Kotor trip/threads.md").exists());
        assert_eq!(journal.notes().unwrap().len(), 1);
        // A second one by that name goes beside the first.
        journal.create_note("Kotor trip").unwrap();
        journal.set_note_field("Kotor trip", "status", "archived").unwrap();
        journal.delete_note("Kotor trip").unwrap();
        assert!(dir.path().join(".todayd/trash/notes/Kotor trip 2/Kotor trip.md").exists());
        assert_eq!(journal.delete_note("Kotor trip").unwrap_err().kind, "not_found");
    }

    #[test]
    fn a_journal_whose_folder_is_gone_isnt_made_again_by_a_write() {
        let (dir, journal) = journal();
        fs::remove_dir_all(dir.path()).unwrap();
        let now = chrono::NaiveDateTime::parse_from_str("2026-11-07 10:00", crate::reminders::TIME).unwrap();
        assert_eq!(journal.reminder_lists(now).unwrap_err().kind, "not_found");
        assert!(journal.create_note("Kotor trip").is_err());
        assert!(!dir.path().exists());
    }

    #[test]
    fn reminder_lists_start_with_the_default_and_count() {
        let (dir, journal) = journal();
        let now = chrono::NaiveDateTime::parse_from_str("2026-11-07 10:00", crate::reminders::TIME).unwrap();
        let lists = journal.reminder_lists(now).unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!((lists[0].name.as_str(), lists[0].open, lists[0].due), ("Default Reminders", 0, 0));
        assert_eq!(fs::read_to_string(dir.path().join("reminders/Default Reminders.md")).unwrap(), "");

        let note = journal.read_list("Default Reminders").unwrap();
        let text = "# Reminders\n\n- [ ] 2026-11-06 09:00 yesterday\n- [ ] 2026-11-07 09:00 a\n- [ ] 2026-11-07 10:45 soon\n- [ ] 2026-11-07 18:00 tonight\n- [ ] 2026-11-08 09:00 b\n- [x] 2026-11-01 09:00 c\n";
        journal.write_list("Default Reminders", text, note.mtime, false).unwrap();
        assert_eq!(journal.write_list("Default Reminders", "x", Some(1), false).unwrap_err().kind, "conflict");
        fs::write(dir.path().join("reminders/Work.md"), "- [ ] 2026-11-01 09:00 w\n").unwrap();
        fs::write(dir.path().join("reminders/.hidden.md"), "").unwrap();
        let lists = journal.reminder_lists(now).unwrap();
        // At 10:00: a is past, soon within the hour, tonight later today, yesterday's not on the tab.
        let got: Vec<_> = lists.iter().map(|l| (l.name.as_str(), l.open, l.due, l.today, l.soon, l.late)).collect();
        assert_eq!(got, [("Default Reminders", 5, 2, 4, 2, 1), ("Work", 1, 1, 1, 0, 0)]);
        // Deleting the default with another list there doesn't bring it back.
        fs::remove_file(dir.path().join("reminders/Default Reminders.md")).unwrap();
        assert_eq!(journal.reminder_lists(now).unwrap().len(), 1);
        assert!(journal.read_list("../2026-10-13").is_err());
        assert!(journal.read_list(".hidden").is_err());
    }

    #[test]
    fn a_list_changes_as_it_is_on_disk() {
        let (dir, journal) = journal();
        let at = chrono::NaiveDateTime::parse_from_str("2026-11-07 09:00", crate::reminders::TIME).unwrap();
        let text = journal.change_list("Work", |t| Some(crate::reminders::add(t, "Call mom", at))).unwrap();
        assert_eq!(text, "- [ ] 2026-11-07 09:00 Call mom\n");
        assert_eq!(fs::read_to_string(dir.path().join("reminders/Work.md")).unwrap(), text);
        let gone = journal.change_list("Work", |t| crate::reminders::edit(t, "- [ ] x", &crate::reminders::Edit::Delete, at)).unwrap_err();
        assert_eq!(gone.kind, "gone");
    }

    #[cfg(unix)]
    #[test]
    fn the_jobs_list_shows_once_it_holds_a_job() {
        let (dir, journal) = journal();
        assert!(journal.job_list().is_none());
        fs::create_dir_all(dir.path().join("jobs")).unwrap();
        fs::write(dir.path().join("jobs/Jobs.md"), "").unwrap();
        assert!(journal.job_list().is_none());
        let at = chrono::NaiveDateTime::parse_from_str("2026-11-07 09:00", crate::reminders::TIME).unwrap();
        journal.change_list(crate::reminders::JOBS, |t| Some(crate::reminders::add(t, "Check the S&P", at))).unwrap();
        let list = journal.job_list().unwrap();
        assert_eq!((list.name.as_str(), list.open, list.today), ("@jobs", 1, 0));
        assert_eq!(fs::read_to_string(dir.path().join("jobs/Jobs.md")).unwrap(), "- [ ] 2026-11-07 09:00 Check the S&P\n");
        // Not among the reminder lists.
        assert!(journal.reminder_lists(at).unwrap().iter().all(|l| l.name != "@jobs"));
    }

    #[test]
    fn a_symlinked_reminders_folder_is_refused() {
        let (dir, journal) = journal();
        let outside = TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("reminders")).unwrap();
        assert!(journal.write_list("Default Reminders", "x", None, false).is_err());
    }

    #[test]
    fn only_exact_real_dates_are_accepted() {
        assert!(parse_date("2026-10-13").is_ok());
        assert!(parse_date("2024-02-29").is_ok());
        for bad in [
            "",
            "2026-1-3",
            "2026-13-01",
            "2026-02-30",
            "2026/10/13",
            "+026-10-13",
            "2026-10-13.md",
            "../../etc/x",
            "/etc/passwd",
        ] {
            assert_eq!(parse_date(bad).unwrap_err().kind, "invalid", "{bad:?}");
        }
        assert_eq!(day_title("2026-10-13", "2026-10-14", "en").unwrap(), "Tuesday, October 13");
        assert_eq!(day_title("2026-10-03", "2026-10-14", "en").unwrap(), "Saturday, October 3");
        // Another year's day says which only when it is more than half a year away: not the days around New Year.
        assert_eq!(day_title("2025-12-31", "2026-01-01", "en").unwrap(), "Wednesday, December 31");
        assert_eq!(day_title("2027-01-01", "2026-12-31", "en").unwrap(), "Friday, January 1");
        assert_eq!(day_title("2026-08-15", "2027-01-01", "en").unwrap(), "Saturday, August 15");
        assert_eq!(day_title("2026-06-15", "2027-01-01", "en").unwrap(), "Monday, Jun 15, 2026");
        assert_eq!(day_title("2025-10-13", "2026-10-14", "en").unwrap(), "Monday, Oct 13, 2025");
        // This year's day never does, however far.
        assert_eq!(day_title("2026-01-02", "2026-12-30", "en").unwrap(), "Friday, January 2");
        // In Korean the date comes first and the weekday last; a language with no wording of its own reads as English.
        assert_eq!(day_title("2026-10-13", "2026-10-14", "ko").unwrap(), "10월 13일 화요일");
        assert_eq!(day_title("2027-01-03", "2027-01-01", "ko").unwrap(), "1월 3일 일요일");
        assert_eq!(day_title("2025-12-31", "2026-01-01", "ko").unwrap(), "12월 31일 수요일");
        assert_eq!(day_title("2025-06-15", "2026-01-01", "ko").unwrap(), "2025년 6월 15일 일요일");
        assert_eq!(day_title("2026-10-13", "2026-10-14", "system").unwrap(), "Tuesday, October 13");
    }

    #[test]
    fn the_day_changes_at_the_day_start_hour() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        let day = |now: &str, start| day_of(at(now), start).to_string();
        assert_eq!(day("2026-10-18 00:00", 0), "2026-10-18");
        assert_eq!(day("2026-10-17 23:59", 0), "2026-10-17");
        assert_eq!(day("2026-10-18 03:59", 4), "2026-10-17");
        assert_eq!(day("2026-10-18 04:00", 4), "2026-10-18");
        assert_eq!(day("2026-03-01 01:00", 4), "2026-02-28");
        assert_eq!(day("2026-10-18 22:59", 23), "2026-10-17");
    }

    #[test]
    fn days_lists_only_day_files_newest_first() {
        let (dir, journal) = journal();
        let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        write("2026-09-30.md", "");
        write("2026-10-12.md", "\n  \n## Standup notes  \nbody");
        write("2025-12-31.md", "<!-- entry 09:12 -->\n\nlast year");
        write("notes.md", "");
        write("2026-10-11.MD", "");
        write("2026-10-11.txt", "");
        write("2026-02-30.md", "");
        write(".2026-10-09.md", "");
        fs::create_dir(dir.path().join("2026-10-10.md")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("notes.md"), dir.path().join("2026-10-08.md"))
            .unwrap();

        let days = journal.days().unwrap();
        let dates: Vec<_> = days.iter().map(|d| d.date.as_str()).collect();
        assert_eq!(dates, ["2026-10-12", "2026-09-30", "2025-12-31"]);
        assert_eq!(days[0].label, "Mon 12");
        assert_eq!(days[0].month, "October 2026");
        assert_eq!(days[0].preview, "Standup notes");
        assert_eq!(days[1].preview, "");
        assert_eq!(days[2].preview, "last year");
        assert_eq!(days.iter().map(|d| d.has_log).collect::<Vec<_>>(), [true, false, true]);
    }

    #[test]
    fn a_subtitle_line_is_no_part_of_the_log() {
        let (dir, journal) = journal();
        fs::write(dir.path().join("2026-10-27.md"), "<!-- subtitle Coffee Sorcery -->\n<!-- entry 08:51 -->\nsearch built\n").unwrap();
        fs::write(dir.path().join("2026-10-26.md"), "<!-- subtitle Quiet Day -->\n").unwrap();
        let days = journal.days().unwrap();
        assert_eq!((days[0].subtitle.as_str(), days[0].preview.as_str(), days[0].has_log), ("Coffee Sorcery", "search built", true));
        assert_eq!((days[1].subtitle.as_str(), days[1].preview.as_str(), days[1].has_log), ("Quiet Day", "", false));
    }

    #[test]
    fn previews_skip_sections_and_days_of_only_sections_have_no_log() {
        let (dir, journal) = journal();
        let write = |date: &str, text: &str| fs::write(dir.path().join(format!("{date}.md")), text).unwrap();
        let sections = "<!-- section today plugin=plan -->\n## Today\n- [x] ship\n";
        write("2026-10-01", sections);
        write("2026-10-02", &format!("{sections}<!-- entry 09:00 -->\n\n<!-- entry 09:30 -->\n# Standup\n"));
        write("2026-10-03", &format!("\u{feff}Rainy day.\n{sections}<!-- entry 09:00 -->\nfirst entry\n"));
        write("2026-10-04", &format!("\u{feff}Rainy day.\n{sections}"));
        // Past the old 1 kB preview window.
        write("2026-10-05", &format!("<!-- section long -->\n{}<!-- entry 09:00 -->\nlate\n", "x\n".repeat(2000)));

        let days = journal.days().unwrap();
        let rows: Vec<_> = days.iter().map(|d| (d.date.as_str(), d.preview.as_str(), d.has_log)).collect();
        assert_eq!(
            rows,
            [
                ("2026-10-05", "late", true),
                ("2026-10-04", "Rainy day.", true),
                ("2026-10-03", "first entry", true),
                ("2026-10-02", "Standup", true),
                ("2026-10-01", "", false),
            ]
        );
    }

    #[test]
    fn day_round_trips_byte_for_byte() {
        let (dir, journal) = journal();
        let path = dir.path().join(format!("{DAY}.md"));
        let text = "\u{feff}# Title\r\n\r\ntrailing spaces  \r\nno final newline";
        fs::write(&path, text).unwrap();

        let note = journal.read_day(DAY).unwrap();
        assert_eq!(note.line_ending, LineEnding::Crlf);
        journal.write_day(DAY, &note.content, note.mtime, false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn detects_line_endings() {
        assert_eq!(detect_line_ending(""), LineEnding::Lf);
        assert_eq!(detect_line_ending("a\nb\n"), LineEnding::Lf);
        assert_eq!(detect_line_ending("a\r\nb\r\n"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\r\nb\n"), LineEnding::Mixed);
        assert_eq!(detect_line_ending("a\rb"), LineEnding::Mixed);
    }

    #[test]
    fn write_refuses_when_file_changed_on_disk() {
        let (dir, journal) = journal();
        let path = dir.path().join(format!("{DAY}.md"));
        fs::write(&path, "one").unwrap();
        let note = journal.read_day(DAY).unwrap();

        let stale = Some(note.mtime.unwrap() - 1000);
        assert_eq!(journal.write_day(DAY, "mine", stale, false).unwrap_err().kind, "conflict");
        assert_eq!(fs::read_to_string(&path).unwrap(), "one");

        // Forced overwrite, and the "deleted underneath us" case.
        journal.write_day(DAY, "mine", stale, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        fs::remove_file(&path).unwrap();
        assert_eq!(journal.write_day(DAY, "x", stale, false).unwrap_err().kind, "conflict");
        assert!(!path.exists());
    }

    #[test]
    fn a_day_gets_a_file_only_once_it_has_content() {
        let (dir, journal) = journal();
        let path = dir.path().join(format!("{DAY}.md"));

        let note = journal.read_day(DAY).unwrap();
        assert_eq!((note.content.as_str(), note.mtime), ("", None));
        assert_eq!(journal.write_day(DAY, "", None, false).unwrap(), None);
        assert!(file_names(&dir).is_empty());

        let mtime = journal.write_day(DAY, "hi", None, false).unwrap();
        assert!(mtime.is_some());
        assert_eq!(file_names(&dir), [format!("{DAY}.md")]); // no temp file left

        // The file appeared since the caller last looked: don't replace it.
        assert_eq!(journal.write_day(DAY, "mine", None, false).unwrap_err().kind, "conflict");
        assert_eq!(fs::read_to_string(&path).unwrap(), "hi");

        // Emptying an existing file is an edit like any other.
        journal.write_day(DAY, "", mtime, false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn dates_that_are_not_dates_never_reach_the_disk() {
        let (dir, journal) = journal();
        for bad in ["../2026-10-13", "notes", "2026-10-13.md", ""] {
            assert_eq!(journal.read_day(bad).unwrap_err().kind, "invalid", "{bad:?}");
            assert_eq!(journal.write_day(bad, "x", None, true).unwrap_err().kind, "invalid");
        }
        assert!(file_names(&dir).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_day_is_not_read_or_replaced() {
        let (dir, journal) = journal();
        let target = dir.path().join("elsewhere.md");
        fs::write(&target, "target").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join(format!("{DAY}.md"))).unwrap();

        assert_eq!(journal.read_day(DAY).unwrap_err().kind, "invalid");
        assert_eq!(journal.write_day(DAY, "x", None, true).unwrap_err().kind, "invalid");
        assert_eq!(fs::read_to_string(&target).unwrap(), "target");
    }

    #[test]
    fn a_skill_opens_as_its_file_or_the_built_in_one_and_saves_as_mine() {
        let dir = TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        let built_in = crate::skills::built_in_text("research").unwrap();
        // Built in: its text, with no file's time; looking at it makes no file.
        let note = journal.read_skill("research").unwrap();
        assert_eq!((note.content.as_str(), note.mtime), (built_in, None));
        assert_eq!(journal.write_skill("research", built_in, None, false).unwrap(), None);
        assert!(!dir.path().join("skills").exists());
        // Changed: a file of mine, read back from then on.
        let mine = built_in.replace("A research:", "My kind of research:");
        let written = journal.write_skill("research", &mine, None, false).unwrap();
        assert!(written.is_some());
        let note = journal.read_skill("research").unwrap();
        assert_eq!((note.content.as_str(), note.mtime), (mine.as_str(), written));
        assert_eq!(crate::skills::skill_in(dir.path(), "research").unwrap().body.lines().next().unwrap().get(..19), Some("My kind of research"));
        // A new one starts empty; a name that isn't one is refused.
        assert_eq!(journal.read_skill("trip-prep").unwrap().content, "");
        assert_eq!(journal.read_skill("../x").unwrap_err().kind, "invalid");
        assert_eq!(journal.write_skill("Trip", "x", None, false).unwrap_err().kind, "invalid");
    }

    #[test]
    fn using_the_built_in_skill_puts_my_copy_in_the_trash() {
        let dir = TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        let built_in = crate::skills::built_in_text("research").unwrap();
        // No copy yet: nothing to take out.
        assert_eq!(journal.use_built_in_skill("research").unwrap_err().kind, "not_found");
        let mine = built_in.replace("A research:", "My kind of research:");
        journal.write_skill("research", &mine, None, false).unwrap();
        journal.use_built_in_skill("research").unwrap();
        let note = journal.read_skill("research").unwrap();
        assert_eq!((note.content.as_str(), note.mtime), (built_in, None));
        let trash = dir.path().join(".todayd/trash/skills");
        assert_eq!(fs::read_to_string(trash.join("research.md")).unwrap(), mine);
        // A second copy taken out keeps the first.
        journal.write_skill("research", "second", None, false).unwrap();
        journal.use_built_in_skill("research").unwrap();
        assert_eq!(fs::read_to_string(trash.join("research 2.md")).unwrap(), "second");
        // A skill of mine alone has no built-in one to go back to.
        journal.write_skill("trip-prep", "x", None, false).unwrap();
        assert_eq!(journal.use_built_in_skill("trip-prep").unwrap_err().kind, "invalid");
        assert!(dir.path().join("skills/trip-prep.md").exists());
    }
    /// Epic proposals: Recent lists the active notes by what last changed
    /// what they know, with the logs proposed for each; not an index,
    /// an archived note, or a copy of a file kept elsewhere (`source:`).
    #[test]
    fn recent_notes_are_mine_and_active_with_their_proposals() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        let notes = dir.path().join("notes");
        fs::create_dir_all(notes.join("Kotor trip")).unwrap();
        fs::create_dir_all(dir.path().join(".todayd")).unwrap();
        let note = |name: &str, front: &str, body: &str| fs::write(notes.join(format!("{name}.md")), format!("---\n{front}\n---\n\n{body}")).unwrap();
        note("Kotor trip", "title: Kotor\nstatus: active\ncolor: blue\nupdated: 2026-11-20", "## New\n\n- [Soba](../2026-11-30.md#10:00)\n\nA plan.\n");
        note("pantry", "status: active\nupdated: 2026-10-01", "Notes.\n");
        note("Docs copy", "status: active\nupdated: 2026-12-02\nsource: docs/progress.md", "Copied.\n");
        note("Old trip", "status: archived\nupdated: 2026-12-02", "Done.\n");
        note("Top", "kind: index\nupdated: 2026-12-02", "- [Kotor](Kotor%20trip.md)\n");
        note("Quiet", "status: active", "Nothing to go by.\n");
        fs::write(notes.join("Kotor trip/threads.md"), "<!-- entry 2026-12-01 21:44 -->\nA comment\n").unwrap();
        let row = |thread: &str, note: &str| crate::proposals::Proposal { thread: thread.into(), note: note.into(), words: "w".into(), line: "adds x".into(), proposed: "2026-12-02 00:05".into() };
        let mut waiting = crate::proposals::Proposals::default();
        waiting.add(row("2026-12-01.md#07:56", "pantry"));
        // For a log the note has already, a copy, and a note that is gone: not shown.
        waiting.add(row("2026-11-30.md#10:00", "Kotor trip"));
        waiting.add(row("2026-12-01.md#07:56", "Docs copy"));
        waiting.add(row("2026-12-01.md#07:56", "Gone"));
        fs::write(dir.path().join(crate::proposals::PATH), waiting.to_json()).unwrap();
        let recent = journal.recent_notes_since("2026-11-18");
        assert_eq!(
            recent.iter().map(|r| (r.name.as_str(), r.title.as_str(), r.why, r.at.as_str(), r.new, r.proposals.len())).collect::<Vec<_>>(),
            [("pantry", "pantry", crate::proposals::Why::Check, "2026-12-02 00:05", 0, 1), ("Kotor trip", "Kotor", crate::proposals::Why::Comment, "2026-12-01 21:44", 1, 0)]
        );
        // Long past the comment: only the note with a proposal to check is recent.
        assert_eq!(journal.recent_notes_since("2027-03-01").into_iter().map(|r| r.name).collect::<Vec<_>>(), ["pantry"]);
    }

    /// Today with the section that shows the plan, a list of the week from before the plan, and one entry.
    fn planned_day(week: &str, day: &str) -> String {
        format!("<!-- section weekly plugin=weekly-todo filled 07:00 -->\n## This week\n{week}\n<!-- section today plugin=plan filled 07:00 -->\n## Today\n{day}\n<!-- section notes -->\n## Notes\nfree\n<!-- entry 09:12 -->\nStarted.\n")
    }

    #[test]
    fn a_week_without_a_plan_reads_as_a_new_one_and_makes_no_file() {
        let (dir, journal) = journal();
        // Weeks start on Sunday unless the journal says: 2026-10-21 is a Wednesday.
        assert_eq!(journal.plan_week("2026-10-21").unwrap(), "2026-10-18");
        let plan = journal.read_plan("2026-10-18").unwrap();
        assert_eq!((plan.mtime, plan.content.as_str()), (None, crate::plans::skeleton("2026-10-18".parse().unwrap()).as_str()));
        // Saved as it was read: nothing was written in it.
        assert_eq!(journal.write_plan("2026-10-18", &plan.content, None, false).unwrap(), None);
        assert!(!dir.path().join("plans").exists());
        let written = crate::plans::with_block(&plan.content, "2026-10-20", "- [ ] dentist").unwrap();
        let mtime = journal.write_plan("2026-10-18", &written, None, false).unwrap();
        assert!(mtime.is_some());
        assert_eq!(fs::read_to_string(dir.path().join("plans/2026-10-18.md")).unwrap(), written);
        assert_eq!(journal.read_plan("2026-10-18").unwrap().mtime, mtime);
        // Changed since it was read: refused, as a day is.
        assert_eq!(journal.write_plan("2026-10-18", &written, None, false).unwrap_err().kind, "conflict");
        assert_eq!(journal.read_plan("2026-10-18x").unwrap_err().kind, "invalid");
    }

    #[test]
    fn a_plan_written_by_hand_reads_with_all_its_days() {
        let (dir, journal) = journal();
        fs::create_dir(dir.path().join("plans")).unwrap();
        fs::write(dir.path().join("plans/2026-10-18.md"), "<!-- section 2026-10-20 -->\n## Tuesday\n- [ ] dentist\n").unwrap();
        let plan = journal.read_plan("2026-10-18").unwrap();
        assert_eq!(DayLog::parse(&plan.content).sections.len(), 8);
        assert_eq!(crate::plans::block(&plan.content, "2026-10-20").as_deref(), Some("- [ ] dentist"));
        // The file itself is changed only by a save.
        assert_eq!(fs::read_to_string(dir.path().join("plans/2026-10-18.md")).unwrap(), "<!-- section 2026-10-20 -->\n## Tuesday\n- [ ] dentist\n");
    }

    #[test]
    fn this_weeks_new_plan_starts_from_todays_sections_and_follows_them() {
        let (dir, journal) = journal();
        let today = journal.today();
        let week = journal.plan_week(&today).unwrap();
        let day = planned_day("- [ ] paint the fence", "- [ ] call the bank");
        journal.write_day(&today, &day, None, false).unwrap();
        let plan = journal.read_plan(&week).unwrap();
        assert_eq!(plan.mtime, None);
        assert_eq!(crate::plans::block(&plan.content, "week").as_deref(), Some("- [ ] paint the fence"));
        assert_eq!(crate::plans::block(&plan.content, &today).as_deref(), Some("- [ ] call the bank"));
        // A tick on today's list goes into the plan, which is made by it; the rest of the day says nothing,
        // the old list of the week too: the plan has it now.
        let ticked = day.replace("- [ ] call the bank", "- [x] call the bank").replace("- [ ] paint the fence", "- [x] paint the fence").replace("Started.", "Started well.");
        journal.day_into_plan(&today, &day, &ticked).unwrap();
        let plan = journal.read_plan(&week).unwrap();
        assert!(plan.mtime.is_some());
        assert_eq!(crate::plans::block(&plan.content, "week").as_deref(), Some("- [ ] paint the fence"));
        assert_eq!(crate::plans::block(&plan.content, &today).as_deref(), Some("- [x] call the bank"));
        // A day that has ended does the same for its own week's plan, and leaves this week's as it is.
        journal.day_into_plan("2020-01-01", &day, &ticked.replace("call the bank", "call")).unwrap();
        assert_eq!(crate::plans::block(&journal.read_plan("2019-12-29").unwrap().content, "2020-01-01").as_deref(), Some("- [x] call"));
        assert_eq!(journal.read_plan(&week).unwrap().content, plan.content);
        // One whose list didn't change makes no plan.
        journal.day_into_plan("2020-02-05", &day, &day.replace("Started.", "Started late.")).unwrap();
        assert!(!dir.path().join("plans/2020-02-02.md").exists());
    }

    #[test]
    fn a_plans_change_goes_into_a_past_days_section_too() {
        let (dir, journal) = journal();
        // 2020-01-01 is a Wednesday of the week of 2019-12-29; Tuesday has a file too, Thursday none.
        let day = planned_day("- [ ] paint the fence", "- [ ] call the bank");
        journal.write_day("2020-01-01", &day, None, false).unwrap();
        journal.write_day("2019-12-31", &day, None, false).unwrap();
        let after = journal.change_plan("2019-12-29", |plan| crate::plans::with_block(&crate::plans::with_block(plan, "2020-01-01", "- [x] call the bank")?, "2020-01-02", "- [ ] buy stamps")).unwrap();
        assert_eq!(crate::plans::block(&after, "2020-01-01").as_deref(), Some("- [x] call the bank"));
        let now = journal.read_day("2020-01-01").unwrap().content;
        assert!(now.contains("## This week\n- [ ] paint the fence\n<!-- section today plugin=plan filled "), "{now}");
        assert!(now.contains("## Today\n- [x] call the bank\n<!-- section notes -->\n## Notes\nfree\n<!-- entry 09:12 -->\nStarted.\n"), "{now}");
        // The other days are as they were: Tuesday's list didn't change, and Thursday has no file to write in.
        assert_eq!(journal.read_day("2019-12-31").unwrap().content, day);
        assert!(!dir.path().join("2020-01-02.md").exists() && journal.read_day("2020-01-02").unwrap().mtime.is_none());
        // A section written by hand under another week's date reaches no day.
        journal.write_day("2020-03-04", &day, None, false).unwrap();
        journal.change_plan("2019-12-29", |plan| Some(format!("{plan}<!-- section 2020-03-04 -->\n## Elsewhere\n- [ ] stray\n"))).unwrap();
        assert_eq!(journal.read_day("2020-03-04").unwrap().content, day);
    }

    #[test]
    fn a_plans_change_is_written_into_todays_sections() {
        let (dir, journal) = journal();
        let today = journal.today();
        let week = journal.plan_week(&today).unwrap();
        let day = planned_day("- [ ] paint the fence", "- [ ] call the bank");
        journal.write_day(&today, &day, None, false).unwrap();
        let after = journal.change_plan(&week, |plan| crate::plans::with_line(&crate::plans::with_line(plan, "week", "- [ ] mow the lawn")?, &today, "- [ ] buy stamps")).unwrap();
        assert_eq!(crate::plans::block(&after, "week").as_deref(), Some("- [ ] paint the fence\n- [ ] mow the lawn"));
        let now = journal.read_day(&today).unwrap().content;
        // Today's own list follows; the week's list is the plan's alone.
        assert!(now.contains("## This week\n- [ ] paint the fence\n<!-- section today plugin=plan filled "), "{now}");
        assert!(now.contains("## Today\n- [ ] call the bank\n- [ ] buy stamps\n<!-- section notes -->\n## Notes\nfree\n<!-- entry 09:12 -->\nStarted.\n"), "{now}");
        // Another week's list isn't this week's: today stays as it is.
        let next = journal.plan_week(&(parse_date(&week).unwrap() + chrono::Days::new(7)).format("%Y-%m-%d").to_string()).unwrap();
        assert_ne!(next, week);
        journal.change_plan(&next, |plan| crate::plans::with_line(plan, "week", "- [ ] next week's")).unwrap();
        assert_eq!(journal.read_day(&today).unwrap().content, now);
        assert!(dir.path().join(format!("plans/{next}.md")).exists());
        // A day of the plan that it doesn't have.
        assert_eq!(journal.change_plan(&week, |plan| crate::plans::with_line(plan, "2020-01-01", "- [ ] x")).unwrap_err().kind, "invalid");
    }
}
