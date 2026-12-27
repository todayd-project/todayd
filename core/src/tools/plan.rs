//! `plan` (docs/areas/plan.md): the section of a day that shows the
//! day's own list from the week's plan (`plans.rs`). It is filled from the
//! plan's file; what I change in it on today is written back to the plan
//! by the save (`Journal::day_into_plan`), not by the tool.
//!
//! Until 2026-12-27 a second tool, `weekly-todo`, showed the week's list on
//! each day (docs/areas/templates.md, "This week"). The week's list is now
//! on the plan's page only.

use async_trait::async_trait;

use super::{Context, Fill, FillError, FillInput, Sink};
use crate::{journal::Journal, plans};

pub struct Plan;

#[async_trait]
impl Fill for Plan {
    fn name(&self) -> &'static str {
        plans::DAY_TOOL
    }

    fn title(&self) -> &'static str {
        "Plan for the day"
    }

    /// A day with nothing planned starts from the template's text.
    fn uses_template_text(&self) -> bool {
        true
    }

    /// All of the list, whatever `max_lines` says: it is my own text, and
    /// a line left out would be a todo lost.
    async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        out.push(planned(&input, &input.date).as_deref().unwrap_or(&input.template_body));
        Ok(())
    }

    fn can_refresh(&self, input: &FillInput) -> bool {
        planned(input, &input.date).is_some()
    }
}

/// The list of the section `id` in the plan of the week the day being
/// filled is in, if the week has a plan on disk and something is written
/// there.
fn planned(input: &FillInput, id: &str) -> Option<String> {
    let journal = Journal::open(input.journal.as_ref()?).ok()?;
    let plan = journal.read_plan(&journal.plan_week(&input.date).ok()?).ok()?;
    plan.mtime?;
    plans::block(&plan.content, id).filter(|list| !plans::is_blank(list))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Previous;
    use chrono::Weekday;
    use tokio::sync::mpsc::unbounded_channel;

    fn input(date: &str, previous: Option<&str>, week_start: Weekday) -> FillInput {
        FillInput {
            date: date.to_owned(),
            now: "07:00".to_owned(),
            section_id: "today".to_owned(),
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

    async fn filled(tool: &dyn Fill, input: FillInput) -> String {
        let (tx, mut rx) = unbounded_channel();
        tool.fill(input, &Context::new(None), &mut Sink::new(tx)).await.unwrap();
        let mut text = String::new();
        while let Ok(part) = rx.try_recv() {
            text.push_str(&part);
        }
        text
    }

    #[tokio::test]
    async fn the_section_is_filled_from_the_weeks_plan() {
        let dir = tempfile::TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        // The journal's weeks start on Sunday: 2026-10-18.
        let week = journal.plan_week("2026-10-21").unwrap();
        assert_eq!(week, "2026-10-18");
        let at = |date: &str| FillInput { journal: Some(dir.path().to_owned()), template_body: "- [ ] \n".to_owned(), ..input(date, Some("2026-10-20"), Weekday::Sun) };
        // No plan yet: the day's list from the template, whatever the day before held.
        assert_eq!(filled(&Plan, at("2026-10-21")).await, "- [ ] \n");
        assert!(!Plan.can_refresh(&at("2026-10-21")));
        // Planned: from the plan.
        journal.change_plan(&week, |plan| plans::with_block(&plans::with_block(plan, plans::WEEK, "- [ ] paint the fence")?, "2026-10-21", "- [ ] dentist\n- [ ] buy stamps")).unwrap();
        assert_eq!(filled(&Plan, at("2026-10-21")).await, "- [ ] dentist\n- [ ] buy stamps");
        assert!(Plan.can_refresh(&at("2026-10-21")));
        // A day with nothing planned starts from the template.
        assert_eq!(filled(&Plan, at("2026-10-22")).await, "- [ ] \n");
    }
}
