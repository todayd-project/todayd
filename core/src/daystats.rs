//! A day's row in the day list while the journal's day summaries are off
//! (`day_summaries` in its settings, `areas/day-log.md`): what the day held
//! in counts, "6 posts · 1 note", or, for a day with no log, a few light
//! words. Worded here, in the page's language, from the catalog
//! the page uses (`locale`): the texts below are its keys.

use chrono::{Datelike, NaiveDate};

use crate::locale::t;

/// What a day with no log says, one of these by its date, so a day keeps
/// its words from one look to the next.
const QUIET: [&str; 5] = ["Blank page", "Off the record", "Gone fishing", "Nothing to report", "A quiet one"];

/// The counts of a day with a log: its posts and the notes made that day,
/// one that is none left out. No more than the two, as the row has room for
/// no more (the developer, 2027-01-01: with its threads too, the notes were
/// always cut off). Empty when both are none (a day of text above its first post).
pub fn counts(posts: usize, notes: usize, language: &str) -> String {
    let parts = [(posts, "1 post", "{n} posts"), (notes, "1 note", "{n} notes")];
    parts.iter().filter(|(n, _, _)| *n > 0).map(|&(n, one, many)| if n == 1 { t(language, one).to_owned() } else { t(language, many).replace("{n}", &n.to_string()) }).collect::<Vec<_>>().join(" · ")
}

/// The words of a day with no log.
pub fn quiet(date: NaiveDate, language: &str) -> &'static str {
    // Spread, so a week of such days doesn't read as the list above in order.
    let at = (date.ordinal() as usize * 3 + date.year().unsigned_abs() as usize) % QUIET.len();
    t(language, QUIET[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_said_in_its_posts_and_the_notes_made() {
        assert_eq!(counts(6, 1, "en"), "6 posts · 1 note");
        assert_eq!(counts(32, 12, "en"), "32 posts · 12 notes");
        // No note made: its posts alone.
        assert_eq!(counts(4, 0, "en"), "4 posts");
        assert_eq!(counts(1, 0, "en"), "1 post");
        assert_eq!(counts(0, 2, "en"), "2 notes");
        assert_eq!(counts(0, 0, "en"), "");
        assert_eq!(counts(6, 1, "ko"), "기록 6개 · 노트 1개");
    }

    #[test]
    fn a_day_with_no_log_keeps_its_words_and_has_them_in_korean() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        assert_eq!(quiet(day(3), "en"), quiet(day(3), "en"));
        // A week of them isn't one line seven times.
        let week: std::collections::HashSet<_> = (1..=7).map(|d| quiet(day(d), "en")).collect();
        assert_eq!(week.len(), QUIET.len());
        for words in QUIET {
            assert_ne!(t("ko", words), words, "{words:?} has no Korean line");
        }
    }
}
