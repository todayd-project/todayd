//! A reminder's entry on today, written by whoever is awake at its time
//! (docs/epics/app-driven-jobs.md, WAKE-7): the pod, the phone whose alarm
//! rings, the desktop app while it runs. A private pod is asleep at most
//! times, so the device that rings writes the entry itself, and it is on
//! today at once, reachable or not.
//!
//! Several writers, one entry. Every writer writes it the same way: no
//! author (it isn't the agent's words), the reminder's time in its marker
//! (`reminder due=2026-11-21T09:00`) and the same words (`post_text`).
//! Before writing, each looks at today and yesterday for that entry
//! (`posted_in`): its time and words, so a snooze, with a new time, posts
//! again, and the words as they were when it was posted. Two devices that
//! write it while out of reach of each other meet at the pod, which takes
//! the later copy out (`without_copies`): one with no reply and not
//! edited. A device writes only what came due a moment ago
//! (`post_just_due`), and never the pod's note of what it posted.

use std::path::Path;

use chrono::{Duration, NaiveDateTime};

use crate::{
    daylinks,
    daylog::{self, DayLog},
    journal::{self, Journal, Result},
    reminders::{self, Reminder},
    settings,
};

/// The word in the marker of a reminder's entry (`isReminder` in src/entries.ts).
pub const REMINDER: &str = "reminder";
/// Its time, in the marker: `due=2026-11-21T09:00`.
const DUE: &str = "due=";

/// The entry's text for a reminder: what to remember, and the link to
/// where it came from, as a day links it (no `../`).
pub fn post_text(r: &Reminder) -> String {
    let mut text = format!("Reminder: {}", r.text);
    if let Some(link) = &r.link {
        let target = match &link.anchor {
            Some(anchor) => format!("{}.md#{anchor}", link.date),
            None => daylinks::day_target(&link.date),
        };
        text.push_str(&format!(" ([context]({target}))"));
    }
    text
}

/// The rest of the entry's marker: `reminder due=…`.
pub fn rest(r: &Reminder) -> String {
    match r.when {
        Some(t) => format!("{REMINDER} {DUE}{}", t.format("%Y-%m-%dT%H:%M")),
        None => REMINDER.to_owned(),
    }
}

/// The reminder's entry, its time and words, if `rest` and `body` are one.
fn identity<'a>(rest: &'a str, body: &'a str) -> Option<(&'a str, &'a str)> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    if !words.contains(&REMINDER) {
        return None;
    }
    let due = words.iter().find_map(|w| w.strip_prefix(DUE))?;
    Some((due, body.trim()))
}

/// Whether `day` holds `r`'s entry: one with its time and words.
pub fn posted_in(day: &str, r: &Reminder) -> bool {
    let (rest, text) = (rest(r), post_text(r));
    let Some(want) = identity(&rest, &text) else { return false };
    DayLog::parse(day).entries.iter().any(|e| identity(&e.rest, &e.body) == Some(want))
}

/// `day` with `r`'s entry at its end, stamped `stamp` (or the first free
/// minute after it); `None` if it is there already.
pub fn with_entry(day: &str, r: &Reminder, stamp: &str) -> Option<String> {
    if posted_in(day, r) {
        return None;
    }
    let added = daylog::append_entry_by(day, stamp, &rest(r), &crate::requests::reply_text(&post_text(r)))?;
    Some(format!("{day}{added}"))
}

/// `day` with the later copies of a reminder's entry taken out, those with
/// no reply and not edited; `None` if it has none. What two writers out of
/// reach of each other left, once merged.
pub fn without_copies(day: &str) -> Option<String> {
    let log = DayLog::parse(day);
    let mut seen = Vec::new();
    let mut out = day.to_owned();
    let mut changed = false;
    for e in &log.entries {
        let Some(id) = identity(&e.rest, &e.body) else { continue };
        if !seen.contains(&id) {
            seen.push(id);
            continue;
        }
        if !e.replies.is_empty() || e.edited.is_some() {
            continue;
        }
        let block = format!("{}{}", e.marker, e.text());
        if let Some(at) = out.rfind(&block) {
            out.replace_range(at..at + block.len(), "");
            changed = true;
        }
    }
    changed.then_some(out)
}

/// How long after its time a device still writes a reminder's entry: its
/// alarm comes on time, and a device that was off writes nothing late.
pub const JUST_DUE: i64 = 15;

/// Writes on today, in the journal at `root`, the reminders that came due
/// within `JUST_DUE` minutes of `now` and aren't there (or yesterday), as
/// a sync would write it: today read again and written through its mtime
/// check. A repeating one moves to its next time, as the pod moves it.
/// Only into a day already started: a day is made from its template, which
/// is the app's or the pod's to do. The paths written.
pub fn post_just_due(root: &Path, now: NaiveDateTime) -> Result<Vec<String>> {
    let journal = Journal::open(root)?;
    let mut due = Vec::new();
    for name in journal.list_names()? {
        let text = journal.read_list(&name)?.content;
        due.extend(reminders::just_due(&text, now, Duration::minutes(JUST_DUE)).into_iter().map(|r| (name.clone(), r)));
    }
    if due.is_empty() {
        return Ok(Vec::new());
    }
    let today = journal::today(settings::read(root).day_start);
    let yesterday = (now.date() - Duration::days(1)).format("%Y-%m-%d").to_string();
    let before = journal.read_day(&yesterday).map(|n| n.content).unwrap_or_default();
    let mut written = Vec::new();
    for _ in 0..3 {
        let day = journal.read_day(&today)?;
        if day.mtime.is_none() {
            break;
        }
        let stamp = now.format("%H:%M").to_string();
        let mut after = day.content.clone();
        for (_, r) in due.iter().filter(|(_, r)| !posted_in(&before, r)) {
            if let Some(with) = with_entry(&after, r, &stamp) {
                after = with;
            }
        }
        if after == day.content {
            break;
        }
        match journal.write_day(&today, &after, day.mtime, false) {
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e),
            Ok(_) => {
                written.push(format!("{today}.md"));
                break;
            }
        }
    }
    for (name, r) in due.iter().filter(|(_, r)| r.repeat.is_some()) {
        let moved = journal.change_list(name, |text| {
            let Some(at) = reminders::parse(text).into_iter().find(|x| !x.done && x.when == r.when && x.repeat == r.repeat && x.text == r.text) else {
                return Some(text.to_owned());
            };
            reminders::complete(text, at.line, now)
        });
        match moved {
            Ok(_) => written.push(reminders::path(name)),
            Err(e) => eprintln!("todayd: could not move the reminder “{}” to its next time: {}", r.text, e.message),
        }
    }
    written.dedup();
    Ok(written)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn reminder(line: &str) -> Reminder {
        reminders::parse_line(line, 1).unwrap()
    }

    #[test]
    fn a_reminders_entry_is_known_by_its_time_and_words() {
        let r = reminder("- [ ] 2026-11-21 09:00 Call mom ([context](../2026-11-20.md#19:00))");
        let day = with_entry("<!-- entry 08:00 -->\nMorning\n", &r, "09:00").unwrap();
        assert!(day.ends_with("<!-- entry 09:00 reminder due=2026-11-21T09:00 -->\nReminder: Call mom ([context](2026-11-20.md#19:00))\n"), "{day}");
        assert!(posted_in(&day, &r) && with_entry(&day, &r, "09:05").is_none());
        // Snoozed: a new time, posted again.
        let snoozed = reminder("- [ ] 2026-11-21 10:00 Call mom ([context](../2026-11-20.md#19:00))");
        assert!(!posted_in(&day, &snoozed));
        // An entry of mine with the same words isn't it.
        assert!(!posted_in("<!-- entry 09:00 -->\nReminder: Call mom ([context](2026-11-20.md#19:00))\n", &r));
    }

    #[test]
    fn of_two_devices_copies_the_later_goes_unless_i_replied_or_edited() {
        let r = reminder("- [ ] 2026-11-21 09:00 Call mom");
        let phone = with_entry("<!-- entry 08:00 -->\nMorning\n", &r, "09:00").unwrap();
        // The pod's, written before the phone's reached it, merged after.
        let both = format!("{phone}<!-- entry 10:02 reminder due=2026-11-21T09:00 -->\nReminder: Call mom\n<!-- entry 10:05 -->\nLater\n");
        assert_eq!(without_copies(&both).unwrap(), format!("{phone}<!-- entry 10:05 -->\nLater\n"));
        assert_eq!(without_copies(&phone), None);
        let replied = format!("{phone}<!-- entry 10:02 reminder due=2026-11-21T09:00 -->\nReminder: Call mom\n<!-- reply 10:03 -->\ndone\n");
        assert_eq!(without_copies(&replied), None);
    }

    #[test]
    fn a_device_writes_what_just_came_due_into_today_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("reminders")).unwrap();
        fs::write(root.join("reminders/Default Reminders.md"), "- [ ] 2026-11-21 09:00 Call mom\n- [ ] 2026-11-21 08:00 every day Stretch\n- [ ] 2026-11-20 09:00 Long ago\n").unwrap();
        let today = journal::today(settings::read(root).day_start);
        let now = NaiveDateTime::parse_from_str(&format!("{today} 09:05"), "%Y-%m-%d %H:%M").unwrap();
        // Not started yet: nothing written.
        assert!(post_just_due(root, now).unwrap().is_empty());
        let list = format!("- [ ] {today} 09:00 Call mom\n- [ ] {today} 08:55 every day Stretch\n- [ ] 2026-01-01 09:00 Long ago\n");
        fs::write(root.join("reminders/Default Reminders.md"), &list).unwrap();
        fs::write(root.join(format!("{today}.md")), "<!-- entry 08:00 -->\nMorning\n").unwrap();
        let written = post_just_due(root, now).unwrap();
        assert_eq!(written, [format!("{today}.md"), "reminders/Default Reminders.md".to_owned()]);
        let day = fs::read_to_string(root.join(format!("{today}.md"))).unwrap();
        assert!(day.contains("Reminder: Call mom") && day.contains("Reminder: Stretch") && !day.contains("Long ago"), "{day}");
        // The repeating one moved on; again, nothing new.
        assert!(!fs::read_to_string(root.join("reminders/Default Reminders.md")).unwrap().contains(&format!("{today} 08:55")));
        post_just_due(root, now + Duration::minutes(1)).unwrap();
        assert_eq!(fs::read_to_string(root.join(format!("{today}.md"))).unwrap().matches("Reminder:").count(), 2);
    }
}
