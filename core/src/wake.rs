//! Jobs driven by the app (docs/epics/app-driven-jobs.md): what every
//! device needs to wake its private pod at a job's time. The pod runs the
//! job; the device's part is seconds: when to wake (`next_due`), the wake
//! itself (`Session::wake`, attest/session.rs), and, once the journal is
//! synced, what was posted (`posts_since`).

use std::{fs, path::Path};

use chrono::NaiveDateTime;

use crate::{daylog::DayLog, reminders};

/// The word in the marker of a job's post (pod/src/agent/jobs.rs, `JOB`).
const JOB: &str = "job";

/// The next time a job is due in the journals at `roots`, as their lists
/// were last synced, later than `after` (the time of the last wake): a
/// time passed is due now. `None` when no open job has a time.
pub fn next_due<P: AsRef<Path>>(roots: &[P], after: Option<NaiveDateTime>) -> Option<NaiveDateTime> {
    roots
        .iter()
        .filter_map(|root| fs::read_to_string(root.as_ref().join(reminders::JOBS_PATH)).ok())
        .flat_map(|text| reminders::parse(&text))
        .filter(|job| !job.done && !job.text.trim().is_empty())
        .filter_map(|job| job.when)
        .filter(|when| after.is_none_or(|after| *when > after))
        .min()
}

/// A job's post, as a notification shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    /// Its stamp on the day (`09:01`), where a tap takes the page.
    pub created: String,
    /// Its first line: the job's heading on an entry, the answer's start in
    /// a thread; the bold and the link to its context left out.
    pub title: String,
    /// The line after, if any.
    pub text: String,
}

/// The posts marked `job` on `date` of the journal at `root`, made at
/// `since` (`HH:MM`) or later: what a wake brought, once synced.
pub fn posts_since(root: &Path, date: &str, since: &str) -> Vec<Post> {
    let Ok(text) = fs::read_to_string(root.join(format!("{date}.md"))) else { return Vec::new() };
    let log = DayLog::parse(&text);
    let is_job = |rest: &str| rest.split_whitespace().any(|word| word == JOB);
    let mut found = Vec::new();
    for entry in &log.entries {
        if is_job(&entry.rest) {
            found.push((entry.created.as_str(), entry.body.as_str()));
        }
        found.extend(entry.replies.iter().filter(|r| is_job(&r.rest)).map(|r| (r.created.as_str(), r.body.as_str())));
    }
    found
        .into_iter()
        .filter(|(created, _)| *created >= since)
        .filter_map(|(created, body)| {
            let mut lines = shown_lines(body);
            Some(Post { created: created.to_owned(), title: lines.next()?, text: lines.next().unwrap_or_default() })
        })
        .collect()
}

/// A post's lines worth showing: not empty, not a late run's note, without
/// bold or the link to its context.
fn shown_lines(body: &str) -> impl Iterator<Item = String> + '_ {
    body.lines().map(str::trim).filter(|line| !line.is_empty() && !(line.starts_with("_Late:") && line.ends_with('_'))).map(|line| {
        let line = line.replace("**", "");
        match line.find(" ([context](") {
            Some(at) if line.ends_with("))") => line[..at].to_owned(),
            _ => line,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, reminders::TIME).unwrap()
    }

    #[test]
    fn the_next_job_due_across_journals_after_the_last_wake() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for (root, list) in [(&a, "- [ ] 2026-11-21 09:00 every day Check the S&P\n- [x] 2026-11-20 07:00 Done\n"), (&b, "- [ ] 2026-11-21 08:30 Weather\n- [ ] 2026-11-22 07:00 Later\n")] {
            fs::create_dir_all(root.path().join("jobs")).unwrap();
            fs::write(root.path().join(reminders::JOBS_PATH), list).unwrap();
        }
        let roots = [a.path(), b.path()];
        assert_eq!(next_due(&roots, None), Some(at("2026-11-21 08:30")));
        // Woken for 08:30, the list not yet synced: the next one after it.
        assert_eq!(next_due(&roots, Some(at("2026-11-21 08:30"))), Some(at("2026-11-21 09:00")));
        assert_eq!(next_due(&roots, Some(at("2026-11-22 07:00"))), None);
        assert_eq!(next_due(&[tempfile::tempdir().unwrap().path()], None), None);
    }

    #[test]
    fn the_posts_a_wake_brought_are_shown_by_their_first_lines() {
        let root = tempfile::tempdir().unwrap();
        let day = "<!-- entry 07:00 by a1 \"Juno\" job -->\n**Weather** ([context](2026-11-20.md#19:00))\n\nSunny, 21°C.\n\
                   <!-- entry 08:00 -->\n// check the S&P later\n<!-- reply 09:00 by a1 \"Juno\" job -->\n_Late: due 08:30, run at 09:00._\n\nDown 1.2%.\nOn rates.\n";
        fs::write(root.path().join("2026-11-21.md"), day).unwrap();
        let shown = |since: &str| posts_since(root.path(), "2026-11-21", since).into_iter().map(|p| (p.created, p.title, p.text)).collect::<Vec<_>>();
        assert_eq!(shown("08:30"), [("09:00".into(), "Down 1.2%.".into(), "On rates.".into())]);
        assert_eq!(shown("07:00")[0], ("07:00".into(), "Weather".into(), "Sunny, 21°C.".into()));
        assert!(shown("09:01").is_empty());
        assert!(posts_since(root.path(), "2026-11-22", "00:00").is_empty());
    }
}
