//! The welcome's lessons (docs/epics/beta-first-start.md, "The lessons"):
//! the tutorial as the first jobs, so a person learns what a job is by
//! getting some. When the agent is named on a new pod's first journal, seven
//! one-time jobs are added there, at 08:00 on the next seven mornings (a
//! week of them, the week's plan among them since 2026-12-31), each
//! a lesson the agent teaches from the tour guide (`core/guides/tour.md`,
//! "Lessons"). One job a lesson, not one repeating: a job has no end after
//! n runs, and the agent would have to keep count. They end by themselves,
//! the Jobs list shows what is coming, and "stop the lessons" cancels them
//! as any job.

use std::io;

use chrono::{Duration, NaiveDateTime, NaiveTime};
use todayd_core::reminders;

use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// What each lesson is about, in its job's words.
pub const LESSONS: [&str; 7] = [
    "the day log",
    "notes and reminders",
    "the week's plan",
    "asking you",
    "calculating and charting with Python",
    "my files, and who can see them",
    "jobs, like these lessons",
];

/// When each comes: 08:00 (the developer, 2026-12-01).
const AT: NaiveTime = NaiveTime::from_hms_opt(8, 0, 0).unwrap();

/// The lessons' jobs as the jobs list holds them, from the morning after
/// `now`, one a day.
pub fn jobs(now: NaiveDateTime) -> Vec<String> {
    LESSONS
        .iter()
        .enumerate()
        .map(|(i, about)| {
            let when = (now.date() + Duration::days(i as i64 + 1)).and_time(AT);
            let task = format!("Todayd lesson {} of {}: {about}. Read the tour guide (read_skill tour) and teach me its lesson {}.", i + 1, LESSONS.len(), i + 1);
            reminders::bullet_repeating(false, when, None, &task, None)
        })
        .collect()
}

/// Adds the lessons to `journal`'s jobs if it has no jobs list yet (a new
/// journal's): whether they were added. A journal with jobs of its own is
/// left as it is.
pub fn add(journal: &PodJournal, now: NaiveDateTime) -> io::Result<bool> {
    if journal.store.read(reminders::JOBS_PATH)?.is_some() {
        return Ok(false);
    }
    let text = jobs(now).iter().fold(reminders::NEW_LIST.to_owned(), |text, job| reminders::place(&text, job));
    Ok(match journal.store.put(reminders::JOBS_PATH, text.as_bytes(), Expect::New, None, "agent")? {
        Put::Stored(_) | Put::Merged(_) => true,
        // Made meanwhile: it has jobs of its own.
        Put::Moved(_) | Put::BaseMissing(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_lessons_at_eight_on_the_next_seven_mornings_each_once() {
        let now = NaiveDateTime::parse_from_str("2026-12-01 21:40", "%Y-%m-%d %H:%M").unwrap();
        let jobs = jobs(now);
        assert_eq!(jobs.len(), 7);
        assert_eq!(jobs[0], "- [ ] 2026-12-02 08:00 Todayd lesson 1 of 7: the day log. Read the tour guide (read_skill tour) and teach me its lesson 1.");
        assert!(jobs[2].starts_with("- [ ] 2026-12-04 08:00 Todayd lesson 3 of 7: the week's plan."));
        assert!(jobs[6].starts_with("- [ ] 2026-12-08 08:00 Todayd lesson 7 of 7: jobs, like these lessons."));
        // Each reads back as a job that doesn't repeat.
        for (n, job) in jobs.iter().enumerate() {
            let read = reminders::parse_line(job, n + 1).unwrap();
            assert!(read.repeat.is_none(), "{job}");
        }
    }
}
