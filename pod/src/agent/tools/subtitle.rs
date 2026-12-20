//! The day-subtitle guide's tool: sets a day's two-word subtitle, its
//! file's first line (`<!-- subtitle Coffee Sorcery -->`, docs/areas/day-log.md).
//!
//! The one tool that writes a day other than through a reply or a reviewed
//! suggestion: a subtitle is the agent's own words about a day, shown apart
//! from my text, so it is written at once (the developer, 2026-11-05: an
//! automatic feature, Q5). It touches only that line; the day is named from
//! a parsed date up to today, as `read_day`'s.

use std::io;

use chrono::NaiveDate;
use serde_json::{Value, json};
use todayd_core::daylog;

use super::{Lands, Bounds, Checked, Tool, day, day_words, fields, object, text};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes it, for the store's log.
const WRITER: &str = "agent";

pub struct SetSubtitle;

#[derive(Debug, PartialEq, Eq)]
pub struct SubtitleCall {
    date: NaiveDate,
    today: NaiveDate,
    words: String,
}

impl Tool for SetSubtitle {
    fn name(&self) -> &'static str {
        "set_subtitle"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Sets a day's subtitle, the two words shown under its date, in place of the one it had. Today or an earlier day."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "date": { "type": "string", "description": "The day, as YYYY-MM-DD; today or earlier." },
                "words": { "type": "string", "description": "The subtitle: two words, three at most." },
            }),
            &["date", "words"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["date", "words"], self.name())?;
        let date = day(fields, "date", bounds.today)?.ok_or("set_subtitle takes a date, as YYYY-MM-DD")?;
        let words = text(fields, "words").and_then(daylog::subtitle_words).ok_or("words is the subtitle, a few words on one line")?;
        if words.split_whitespace().count() > 4 {
            return Err("A subtitle is two words, three at most".into());
        }
        if !plain(&words) {
            return Err("A subtitle is words only: no markup, code or symbols".into());
        }
        Ok(Box::new(SubtitleCall { date, today: bounds.today, words }))
    }
}

/// Whether a subtitle is plain words, not markup or code: a model that
/// writes a tool call as text (`<invoke name="set_subtitle">`, the
/// developer's finding, 2026-11-06) gives no subtitle.
pub fn plain(words: &str) -> bool {
    !words.chars().any(|c| matches!(c, '<' | '>' | '=' | '{' | '}' | '[' | ']' | '/' | '\\' | '"' | '`'))
}

/// Sets `date`'s subtitle to `words` in the journal; whether there was a
/// day to set it on.
pub fn set(journal: &PodJournal, date: NaiveDate, words: &str) -> io::Result<bool> {
    set_lines(journal, date, Some(words), None)
}

/// Sets `date`'s subtitle and summary, those given, in one write; whether
/// there was a day to set them on.
pub fn set_lines(journal: &PodJournal, date: NaiveDate, subtitle: Option<&str>, summary: Option<&str>) -> io::Result<bool> {
    let path = format!("{}.md", date.format("%Y-%m-%d"));
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(&path)? else { return Ok(false) };
        let text = String::from_utf8_lossy(&bytes);
        let mut after = text.clone().into_owned();
        if let Some(words) = subtitle {
            let Some(set) = daylog::with_subtitle(&after, words) else { return Ok(false) };
            after = set;
        }
        if let Some(words) = summary {
            let Some(set) = daylog::with_summary(&after, words) else { return Ok(false) };
            after = set;
        }
        if after == text {
            return Ok(true);
        }
        match journal.store.put(&path, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(true),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

impl Checked for SubtitleCall {
    fn label(&self) -> String {
        format!("gave {} a subtitle", day_words(self.date, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        Ok(if set(journal, self.date, &self.words)? {
            format!("{} is now “{}”.", self.date.format("%Y-%m-%d"), self.words)
        } else {
            format!("Nothing was written on {}, so it has no subtitle.", self.date.format("%Y-%m-%d"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    #[test]
    fn a_few_words_on_a_day_up_to_today() {
        let b = bounds(&["day-subtitle"]);
        let call = |date: &str, words: &str| SetSubtitle.check(&json!({ "date": date, "words": words }), &b).map(|c| c.label());
        assert_eq!(call("2026-11-04", "Coffee Sorcery").unwrap(), "gave yesterday a subtitle");
        assert!(call("2026-11-06", "Too Soon").is_err());
        assert!(call("2026-11-04", "one two three four five").is_err());
        assert!(call("2026-11-04", " -->").is_err());
        assert!(call("2026-11-04", "<invoke name=\"set_subtitle\">").is_err());
        assert!(call("2026-11-04", "비 오는 낮잠").is_ok() && call("2026-11-04", "Rock 'n' Roll").is_ok());
        assert!(call("../secrets", "x").is_err());
    }
}
