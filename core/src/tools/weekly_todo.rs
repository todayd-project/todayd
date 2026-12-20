//! `weekly-todo` (docs/areas/templates.md, "Weekly todo"): the section starts
//! from the same section on the latest earlier day of the same week, so each
//! day's file stands alone. A new week starts from the section's text in the
//! template (a checklist, a bullet list, or nothing).

use async_trait::async_trait;
use chrono::NaiveDate;

use super::{Context, Fill, FillError, FillInput, Sink};

pub struct WeeklyTodo;

#[async_trait]
impl Fill for WeeklyTodo {
    fn name(&self) -> &'static str {
        "weekly-todo"
    }

    fn title(&self) -> &'static str {
        "Weekly todo"
    }

    /// A new week starts from the template's text.
    fn uses_template_text(&self) -> bool {
        true
    }

    /// All of the list, whatever `max_lines` says: it is my own text, and
    /// a line left out would be a todo lost.
    async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        out.push(this_week(&input).unwrap_or(&input.template_body));
        Ok(())
    }

    fn can_refresh(&self, input: &FillInput) -> bool {
        this_week(input).is_some()
    }
}

/// The previous day's list, if that day is in the same week as the day being
/// filled.
fn this_week(input: &FillInput) -> Option<&str> {
    let previous = input.previous.as_ref()?;
    let week = |date: &str| Some(date.parse::<NaiveDate>().ok()?.week(input.week_start).first_day());
    let same = week(&input.date)? == week(&previous.date)?;
    same.then_some(previous.body.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Previous;
    use chrono::Weekday;

    fn input(date: &str, previous: Option<&str>, week_start: Weekday) -> FillInput {
        FillInput {
            date: date.to_owned(),
            now: "07:00".to_owned(),
            section_id: "weekly".to_owned(),
            template_body: String::new(),
            previous: previous.map(|d| Previous {
                date: d.to_owned(),
                body: "- [x] done\n- [ ] open\n".to_owned(),
            }),
            config: serde_json::Value::Null,
            week_start,
            max_lines: None,
            journal: None,
        }
    }

    #[test]
    fn copies_only_from_the_same_week() {
        // 2026-10-19 is a Monday, 2026-10-25 a Sunday.
        let monday = Weekday::Mon;
        assert_eq!(this_week(&input("2026-10-22", Some("2026-10-19"), monday)), Some("- [x] done\n- [ ] open\n"));
        assert_eq!(this_week(&input("2026-10-25", Some("2026-10-19"), monday)), Some("- [x] done\n- [ ] open\n"));
        assert_eq!(this_week(&input("2026-10-26", Some("2026-10-25"), monday)), None);
        assert_eq!(this_week(&input("2026-10-19", None, monday)), None);
    }

    #[test]
    fn follows_the_week_start() {
        // With weeks from Sunday, Sunday the 25th starts a new week.
        assert_eq!(this_week(&input("2026-10-25", Some("2026-10-24"), Weekday::Sun)), None);
        assert!(this_week(&input("2026-10-26", Some("2026-10-25"), Weekday::Sun)).is_some());
        // A week from Wednesday: Tuesday the 27th is still in the week of the 21st.
        assert!(this_week(&input("2026-10-27", Some("2026-10-21"), Weekday::Wed)).is_some());
        assert!(this_week(&input("2026-10-28", Some("2026-10-27"), Weekday::Wed)).is_none());
    }
}
