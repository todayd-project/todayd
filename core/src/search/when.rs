//! Dates said in the search (SRCH-5, docs/epics/search.md): a phrase in
//! the query that names a time, in English or Korean, read by rules into a
//! range of days, relative to today. The phrase is taken out of the words
//! searched, and the range limits the results.
//!
//! Month and weekday names are also ordinary words (march, may, sunday):
//! alone they are a date only with a qualifier (last, this, in, on) or
//! when the query has other words, and not while being typed (the last
//! word, before a space), so typing "maybe" doesn't pass through May.

use std::{ops::Range, sync::LazyLock};

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use regex::{Captures, Regex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct When {
    /// Where the phrase is in the query, in bytes.
    pub phrase: Range<usize>,
    /// The first and the last day, both included.
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl When {
    /// The days covered, for the chip: `Sat, Mar 14, 2026`, `March 2026`,
    /// `2026`, or `Oct 19 – Oct 25, 2026`.
    pub fn label(&self) -> String {
        let (from, to) = (self.from, self.to);
        let month_end = |d: NaiveDate| d.checked_add_months(Months::new(1)).and_then(|d| d.pred_opt()).unwrap_or(d);
        if from == to {
            from.format("%a, %b %-d, %Y").to_string()
        } else if from.ordinal() == 1 && to == NaiveDate::from_ymd_opt(from.year(), 12, 31).unwrap_or(to) {
            from.format("%Y").to_string()
        } else if from.day() == 1 && to == month_end(from) {
            from.format("%B %Y").to_string()
        } else if from.year() == to.year() {
            format!("{} – {}", from.format("%b %-d"), to.format("%b %-d, %Y"))
        } else {
            format!("{} – {}", from.format("%b %-d, %Y"), to.format("%b %-d, %Y"))
        }
    }
}

/// The first phrase in `query` that names a time, if any.
pub fn find(query: &str, today: NaiveDate, week_start: Weekday) -> Option<When> {
    candidates(query, &Now { today, week_start }).into_iter().find_map(|(phrase, from, to, ambiguous)| {
        // Part of something longer with dashes (1999-13-40 isn't 1999).
        if query[..phrase.start].ends_with('-') || query[phrase.end..].starts_with('-') {
            return None;
        }
        if ambiguous {
            let other_words = query[..phrase.start].chars().chain(query[phrase.end..].chars()).any(char::is_alphanumeric);
            let being_typed = phrase.end == query.len();
            if !other_words || being_typed {
                return None;
            }
        }
        Some(When { phrase, from, to })
    })
}

/// The days `text` names when all of it is the phrase: a date typed to go
/// to (the day list's "Go to date"), not a search. A month or weekday name
/// alone counts here, and so do month names cut to three letters (`mar 14`).
pub fn find_whole(text: &str, today: NaiveDate, week_start: Weekday) -> Option<When> {
    let text = SHORT_MONTH.replace_all(text.trim(), |c: &Captures| {
        let short = c[1].to_lowercase();
        MONTHS.iter().find(|m| m.starts_with(&short[..3])).map_or_else(|| c[0].to_owned(), |m| (*m).to_owned())
    });
    let (phrase, from, to, _) = candidates(&text, &Now { today, week_start }).into_iter().find(|c| c.0 == (0..text.len()))?;
    Some(When { phrase, from, to })
}

/// A month's name cut short: `mar`, `sept`, `Dec.`.
static SHORT_MONTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(jan|feb|mar|apr|jun|jul|aug|sept?|oct|nov|dec)\b\.?").expect("a valid pattern"));

/// Every phrase found in `query`, the first first and the longest of those
/// starting at the same place first.
fn candidates(query: &str, now: &Now) -> Vec<(Range<usize>, NaiveDate, NaiveDate, bool)> {
    let mut found: Vec<(Range<usize>, NaiveDate, NaiveDate, bool)> = Vec::new();
    for rule in RULES.iter() {
        for caps in rule.re.captures_iter(query) {
            let whole = caps.get(0).expect("the whole match");
            if let Some(((from, to), ambiguous)) = (rule.read)(&caps, now) {
                found.push((whole.range(), from, to, ambiguous));
            }
        }
    }
    found.sort_by(|a, b| a.0.start.cmp(&b.0.start).then_with(|| b.0.end.cmp(&a.0.end)));
    found
}

/// A range of days, and whether it was said in ordinary words alone.
type Read = Option<((NaiveDate, NaiveDate), bool)>;

struct Rule {
    re: Regex,
    read: fn(&Captures, &Now) -> Read,
}

const MONTHS: [&str; 12] =
    ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const KOREAN_WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
/// Particles a Korean phrase may carry (지난주에, 3월부터).
const PARTICLE: &str = "(?:에서|에는|부터|까지|에도|에|엔|의|도)?";
const NUMBER: &str = r"(\d{1,4}|a|an|one|two|three|four|five|six|seven|eight|nine|ten)";

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let months = MONTHS.join("|");
    let weekdays = WEEKDAYS.join("|");
    let rule = |re: &str, read: fn(&Captures, &Now) -> Read| Rule { re: Regex::new(&format!("(?i){re}")).expect("a valid rule"), read };
    vec![
        // 2025-03-14, 2025-03
        rule(r"\b(\d{4})-(\d{1,2})-(\d{1,2})\b", |c, _| {
            let day = NaiveDate::from_ymd_opt(num(c, 1)?, num(c, 2)?, num(c, 3)?)?;
            Some(((day, day), false))
        }),
        rule(r"\b(\d{4})-(\d{1,2})\b", |c, now| Some((now.month(num(c, 1)?, num(c, 2)?)?, false))),
        rule(r"\b(today|yesterday)\b", |c, now| {
            let day = if lower(c, 1) == "today" { now.today } else { now.today.pred_opt()? };
            Some(((day, day), false))
        }),
        rule(r"\b(this|last|past)\s+(week|month|year)\b", |c, now| {
            let unit = lower(c, 2);
            let range = match lower(c, 1).as_str() {
                "past" => now.past(1, &unit)?,
                which => now.unit_ago(usize::from(which == "last"), &unit)?,
            };
            Some((range, false))
        }),
        rule(&format!(r"\b(?:last|past)\s+{NUMBER}\s+(day|week|month|year)s?\b"), |c, now| Some((now.past(count(c, 1)?, &lower(c, 2))?, false))),
        rule(&format!(r"\b{NUMBER}\s+(day|week|month|year)s?\s+ago\b"), |c, now| Some((now.unit_ago(count(c, 1)?, &lower(c, 2))?, false))),
        rule(&format!(r"\b(?:(last|this|on)\s+)?({weekdays})\b"), |c, now| {
            let weekday = WEEKDAYS.iter().position(|w| *w == lower(c, 2))?;
            let qualifier = c.get(1).map(|m| m.as_str().to_lowercase());
            let day = now.weekday(weekday, qualifier.as_deref())?;
            Some(((day, day), qualifier.is_none()))
        }),
        rule(&format!(r"\b(?:(last|this|in)\s+)?({months})(?:\s+(\d{{1,2}})(?:st|nd|rd|th)?)?(?:,?\s+(\d{{4}}))?\b"), |c, now| {
            let month = MONTHS.iter().position(|m| *m == lower(c, 2))? as u32 + 1;
            let qualifier = c.get(1).map(|m| m.as_str().to_lowercase());
            let year = match (num(c, 4), qualifier.as_deref()) {
                (Some(year), _) => year,
                (None, Some("this")) => now.today.year(),
                (None, Some("last")) => now.last_month_named(month, false),
                (None, _) => now.last_month_named(month, true),
            };
            let ambiguous = qualifier.is_none() && c.get(3).is_none() && c.get(4).is_none();
            Some((now.month_or_day(year, month, num(c, 3), c.get(4).is_some() || qualifier.as_deref() == Some("this"))?, ambiguous))
        }),
        rule(r"\b(?:in\s+)?((?:19|20)\d{2})\b", |c, now| Some((now.year(num(c, 1)?)?, false))),
        // 오늘, 어제, 그제
        rule(&format!(r"\b(오늘|어제|그제|그저께){PARTICLE}\b"), |c, now| {
            let back = match &c[1] {
                "오늘" => 0,
                "어제" => 1,
                _ => 2,
            };
            let day = now.today.checked_sub_days(Days::new(back))?;
            Some(((day, day), false))
        }),
        // 이번 주, 지난주, 이번 달, 지난달
        rule(&format!(r"\b(이번|지난|저번)\s*(주|달){PARTICLE}\b"), |c, now| {
            let unit = if &c[2] == "주" { "week" } else { "month" };
            Some((now.unit_ago(usize::from(&c[1] != "이번"), unit)?, false))
        }),
        // 올해, 작년
        rule(&format!(r"\b(올해|금년|작년|지난해|재작년){PARTICLE}\b"), |c, now| Some((now.year(korean_year(&c[1], now))?, false))),
        // 3일 전, 2주 전, 3달 전, 3개월 전, 2년 전
        rule(&format!(r"\b(\d{{1,4}})\s*(일|주|달|개월|년)\s*전{PARTICLE}\b"), |c, now| {
            let unit = match &c[2] {
                "일" => "day",
                "주" => "week",
                "년" => "year",
                _ => "month",
            };
            Some((now.unit_ago(count(c, 1)?, unit)?, false))
        }),
        // 지난 월요일, 이번 금요일, 월요일
        rule(&format!(r"\b(?:(지난|저번|이번)\s*)?([{}])요일{PARTICLE}\b", KOREAN_WEEKDAYS.concat()), |c, now| {
            let weekday = KOREAN_WEEKDAYS.iter().position(|w| *w == &c[2])?;
            let qualifier = c.get(1).map(|m| if m.as_str() == "이번" { "this" } else { "last" });
            let day = now.weekday(weekday, qualifier)?;
            Some(((day, day), false))
        }),
        // 3월, 작년 3월, 2025년 3월 14일
        rule(&format!(r"\b(?:(올해|금년|작년|지난해|재작년)\s*|(\d{{4}})년\s*)?(\d{{1,2}})월(?:\s*(\d{{1,2}})일)?{PARTICLE}\b"), |c, now| {
            let month = num(c, 3)?;
            let said = c.get(1).map(|m| korean_year(m.as_str(), now)).or_else(|| num(c, 2));
            let year = said.unwrap_or_else(|| now.last_month_named(month, true));
            Some((now.month_or_day(year, month, num(c, 4), said.is_some())?, false))
        }),
        rule(&format!(r"\b(\d{{4}})년{PARTICLE}\b"), |c, now| Some((now.year(num(c, 1)?)?, false))),
    ]
});

fn lower(c: &Captures, i: usize) -> String {
    c.get(i).map_or_else(String::new, |m| m.as_str().to_lowercase())
}

fn num<T: std::str::FromStr>(c: &Captures, i: usize) -> Option<T> {
    c.get(i)?.as_str().parse().ok()
}

/// A count in digits or words (a week ago, three days ago), up to 10,000.
fn count(c: &Captures, i: usize) -> Option<usize> {
    let word = lower(c, i);
    let n = match word.as_str() {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        digits => digits.parse().ok()?,
    };
    (n <= 10_000).then_some(n)
}

fn korean_year(word: &str, now: &Now) -> i32 {
    now.today.year()
        - match word {
            "작년" | "지난해" => 1,
            "재작년" => 2,
            _ => 0,
        }
}

struct Now {
    today: NaiveDate,
    week_start: Weekday,
}

impl Now {
    fn week(&self, day: NaiveDate) -> (NaiveDate, NaiveDate) {
        let first = day.week(self.week_start).first_day();
        (first, first + Days::new(6))
    }

    fn month(&self, year: i32, month: u32) -> Option<(NaiveDate, NaiveDate)> {
        let first = NaiveDate::from_ymd_opt(year, month, 1)?;
        Some((first, first.checked_add_months(Months::new(1))?.pred_opt()?))
    }

    fn year(&self, year: i32) -> Option<(NaiveDate, NaiveDate)> {
        Some((NaiveDate::from_ymd_opt(year, 1, 1)?, NaiveDate::from_ymd_opt(year, 12, 31)?))
    }

    /// The day, week, month or year `n` of them before this one.
    fn unit_ago(&self, n: usize, unit: &str) -> Option<(NaiveDate, NaiveDate)> {
        let today = self.today;
        match unit {
            "day" => {
                let day = today.checked_sub_days(Days::new(n as u64))?;
                Some((day, day))
            }
            "week" => Some(self.week(today.checked_sub_days(Days::new(7 * n as u64))?)),
            "month" => {
                let day = today.with_day(1)?.checked_sub_months(Months::new(n as u32))?;
                self.month(day.year(), day.month())
            }
            _ => self.year(today.year() - n as i32),
        }
    }

    /// The last `n` days, weeks, months or years, up to today.
    fn past(&self, n: usize, unit: &str) -> Option<(NaiveDate, NaiveDate)> {
        let today = self.today;
        let after = match unit {
            "day" => today.checked_sub_days(Days::new(n as u64)),
            "week" => today.checked_sub_days(Days::new(7 * n as u64)),
            "month" => today.checked_sub_months(Months::new(n as u32)),
            _ => today.checked_sub_months(Months::new(12 * n as u32)),
        }?;
        Some((after.succ_opt()?, today))
    }

    /// The year of the last month named `month`: this one included, or not.
    fn last_month_named(&self, month: u32, this_one: bool) -> i32 {
        let now = self.today.month();
        if month < now || (this_one && month == now) { self.today.year() } else { self.today.year() - 1 }
    }

    /// A month, or a day of it. A day said without its year that is still
    /// to come this year is last year's, unless `year_said`.
    fn month_or_day(&self, year: i32, month: u32, day: Option<u32>, year_said: bool) -> Option<(NaiveDate, NaiveDate)> {
        let Some(day) = day else { return self.month(year, month) };
        let mut date = NaiveDate::from_ymd_opt(year, month, day)?;
        if date > self.today && !year_said {
            date = NaiveDate::from_ymd_opt(year - 1, month, day)?;
        }
        Some((date, date))
    }

    /// A weekday (0 for Monday): this week's (`this`), the last one before
    /// today (`last`), or the last one up to today.
    fn weekday(&self, weekday: usize, qualifier: Option<&str>) -> Option<NaiveDate> {
        let today = self.today;
        let back = |from: NaiveDate| (from.weekday().num_days_from_monday() as u64 + 7 - weekday as u64) % 7;
        match qualifier {
            Some("this") => {
                let first = self.week(today).0;
                let ahead = (weekday as u64 + 7 - first.weekday().num_days_from_monday() as u64) % 7;
                first.checked_add_days(Days::new(ahead))
            }
            Some("last") => {
                let yesterday = today.pred_opt()?;
                yesterday.checked_sub_days(Days::new(back(yesterday)))
            }
            _ => today.checked_sub_days(Days::new(back(today))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Wednesday.
    const TODAY: &str = "2026-10-28";

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// The phrase found and its days, as `from..to` (or one day).
    fn said(query: &str) -> Option<(String, String)> {
        let when = find(query, date(TODAY), Weekday::Mon)?;
        let days = if when.from == when.to { when.from.to_string() } else { format!("{}..{}", when.from, when.to) };
        Some((query[when.phrase].to_owned(), days))
    }

    fn days(query: &str) -> String {
        said(query).unwrap_or_else(|| panic!("no date in {query:?}")).1
    }

    /// The days `text` names as a whole, as `from..to` (or one day).
    fn whole(text: &str) -> Option<String> {
        let when = find_whole(text, date(TODAY), Weekday::Mon)?;
        Some(if when.from == when.to { when.from.to_string() } else { format!("{}..{}", when.from, when.to) })
    }

    #[test]
    fn a_date_typed_to_go_to() {
        assert_eq!(whole("mar 14").as_deref(), Some("2026-03-14"));
        assert_eq!(whole(" Sept 3, 2025 ").as_deref(), Some("2025-09-03"));
        assert_eq!(whole("Dec. 24").as_deref(), Some("2025-12-24"));
        assert_eq!(whole("2025-03-14").as_deref(), Some("2025-03-14"));
        // A name alone is a date here, unlike in a search.
        assert_eq!(whole("march").as_deref(), Some("2026-03-01..2026-03-31"));
        assert_eq!(whole("friday").as_deref(), Some("2026-10-23"));
        assert_eq!(whole("last friday").as_deref(), Some("2026-10-23"));
        assert_eq!(whole("2024").as_deref(), Some("2024-01-01..2024-12-31"));
        assert_eq!(whole("지난주").as_deref(), Some("2026-10-19..2026-10-25"));
        // Only when all of it is a date.
        assert_eq!(whole("march notes"), None);
        assert_eq!(whole("marching"), None);
        assert_eq!(whole(""), None);
    }

    #[test]
    fn english_phrases() {
        assert_eq!(days("today"), "2026-10-28");
        assert_eq!(days("Yesterday"), "2026-10-27");
        assert_eq!(days("this week"), "2026-10-26..2026-11-01");
        assert_eq!(days("last week"), "2026-10-19..2026-10-25");
        assert_eq!(days("this month"), "2026-10-01..2026-10-31");
        assert_eq!(days("last month"), "2026-09-01..2026-09-30");
        assert_eq!(days("last year"), "2025-01-01..2025-12-31");
        assert_eq!(days("past week"), "2026-10-22..2026-10-28");
        assert_eq!(days("last 3 days"), "2026-10-26..2026-10-28");
        assert_eq!(days("3 days ago"), "2026-10-25");
        assert_eq!(days("a week ago"), "2026-10-19..2026-10-25");
        assert_eq!(days("two months ago"), "2026-08-01..2026-08-31");
        assert_eq!(days("last monday"), "2026-10-26");
        assert_eq!(days("last wednesday"), "2026-10-21");
        assert_eq!(days("this friday"), "2026-10-30");
        assert_eq!(days("on sunday"), "2026-10-25");
        assert_eq!(days("in march"), "2026-03-01..2026-03-31");
        assert_eq!(days("last march"), "2026-03-01..2026-03-31");
        assert_eq!(days("last october"), "2025-10-01..2025-10-31");
        assert_eq!(days("in november"), "2025-11-01..2025-11-30");
        assert_eq!(days("march 2025"), "2025-03-01..2025-03-31");
        assert_eq!(days("dentist march 14"), "2026-03-14");
        assert_eq!(days("dentist december 24th"), "2025-12-24");
        assert_eq!(days("2025"), "2025-01-01..2025-12-31");
        assert_eq!(days("in 2025"), "2025-01-01..2025-12-31");
        assert_eq!(days("2025-03-14"), "2025-03-14");
        assert_eq!(days("2025-03"), "2025-03-01..2025-03-31");
    }

    #[test]
    fn korean_phrases() {
        assert_eq!(days("오늘"), "2026-10-28");
        assert_eq!(days("어제"), "2026-10-27");
        assert_eq!(days("그저께"), "2026-10-26");
        assert_eq!(days("지난주"), "2026-10-19..2026-10-25");
        assert_eq!(days("회의 지난 주에"), "2026-10-19..2026-10-25");
        assert_eq!(days("이번 달"), "2026-10-01..2026-10-31");
        assert_eq!(days("지난달"), "2026-09-01..2026-09-30");
        assert_eq!(days("작년"), "2025-01-01..2025-12-31");
        assert_eq!(days("3일 전"), "2026-10-25");
        assert_eq!(days("2주 전"), "2026-10-12..2026-10-18");
        assert_eq!(days("3개월 전"), "2026-07-01..2026-07-31");
        assert_eq!(days("지난 월요일"), "2026-10-26");
        assert_eq!(days("금요일"), "2026-10-23");
        assert_eq!(days("3월"), "2026-03-01..2026-03-31");
        assert_eq!(days("11월"), "2025-11-01..2025-11-30");
        assert_eq!(days("작년 3월"), "2025-03-01..2025-03-31");
        assert_eq!(days("2025년 3월 14일"), "2025-03-14");
        assert_eq!(days("2025년"), "2025-01-01..2025-12-31");
        assert_eq!(days("치과 3월부터"), "2026-03-01..2026-03-31");
    }

    #[test]
    fn the_phrase_is_where_it_was_said() {
        assert_eq!(said("dentist last march"), Some(("last march".into(), "2026-03-01..2026-03-31".into())));
        assert_eq!(said("회의 지난주에 search"), Some(("지난주에".into(), "2026-10-19..2026-10-25".into())));
        // The first phrase, at its longest.
        assert_eq!(said("march 2025 and today").unwrap().0, "march 2025");
    }

    #[test]
    fn ordinary_words_are_left_alone() {
        // Alone, or while being typed: a word.
        assert_eq!(said("march"), None);
        assert_eq!(said("may"), None);
        assert_eq!(said("sunday"), None);
        assert_eq!(said("dentist may"), None);
        // With other words, and typed past: a date.
        assert_eq!(days("dentist may "), "2026-05-01..2026-05-31");
        assert_eq!(days("may dentist"), "2026-05-01..2026-05-31");
        assert_eq!(days("dentist sunday "), "2026-10-25");
        // Not dates at all.
        for query in ["mayday", "marches", "S&P 500 6712", "3 days", "todays", "week", "the past", "3월급", "1999-13-40"] {
            assert_eq!(said(query), None, "{query}");
        }
    }

    #[test]
    fn weeks_start_on_the_journals_week_start() {
        let when = find("last week", date(TODAY), Weekday::Sun).unwrap();
        assert_eq!((when.from, when.to), (date("2026-10-18"), date("2026-10-24")));
        assert_eq!(find("this sunday", date(TODAY), Weekday::Sun).unwrap().from, date("2026-10-25"));
    }

    #[test]
    fn labels() {
        let label = |from: &str, to: &str| When { phrase: 0..0, from: date(from), to: date(to) }.label();
        assert_eq!(label("2026-03-14", "2026-03-14"), "Sat, Mar 14, 2026");
        assert_eq!(label("2026-03-01", "2026-03-31"), "March 2026");
        assert_eq!(label("2025-01-01", "2025-12-31"), "2025");
        assert_eq!(label("2026-10-19", "2026-10-25"), "Oct 19 – Oct 25, 2026");
        assert_eq!(label("2025-12-29", "2026-01-04"), "Dec 29, 2025 – Jan 4, 2026");
    }
}
