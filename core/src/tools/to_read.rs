//! `to-read` (epic `reader.md`, READ-8): the articles waiting to be read,
//! on today. A line an article, its title linked to its page's address
//! (which opens the kept copy in the app) with its reading time, then the
//! way to the whole list; nothing on a day when nothing waits.
//!
//! Filled when the day is made, as every section is: an article kept
//! later in the day is in tomorrow's, or in today's after a refresh.

use async_trait::async_trait;

use super::{Context, Fill, FillError, FillInput, Sink};
use crate::{articles, journal::Journal};

pub struct ToRead;

/// The articles listed when the section's marker says no number of lines.
const LINES: usize = 6;

#[async_trait]
impl Fill for ToRead {
    fn name(&self) -> &'static str {
        "to-read"
    }

    fn title(&self) -> &'static str {
        "To read"
    }

    async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        let Some(root) = &input.journal else { return Ok(()) };
        let journal = Journal::open(root).map_err(|e| FillError::Failed(e.message))?;
        out.push(&lines(&journal.articles(), input.max_lines.unwrap_or(LINES)));
        Ok(())
    }
}

/// The section's text for `all` the journal's articles, in at most `most`
/// lines: the ones waiting, as the list has them (the latest kept first),
/// then the link to the list, which says how many more wait.
fn lines(all: &[articles::Article], most: usize) -> String {
    let waiting: Vec<&articles::Article> = all.iter().filter(|a| a.meta.read.is_none()).collect();
    if waiting.is_empty() {
        return String::new();
    }
    let shown = most.max(2) - 1;
    let mut out = String::new();
    for a in waiting.iter().take(shown) {
        // A title's brackets would end the link's words.
        let title: String = if a.meta.title.is_empty() { a.name.clone() } else { a.meta.title.clone() }.chars().map(|c| if c == '[' { '(' } else if c == ']' { ')' } else { c }).collect();
        out.push_str(&format!("- [{title}]({}) · {} min\n", a.meta.url, a.minutes));
    }
    let more = waiting.len().saturating_sub(shown);
    let words = if more > 0 { format!("All articles: {more} more to read") } else { "All articles".to_owned() };
    out.push_str(&format!("- [{words}]({})\n", articles::LIST_LINK));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(title: &str, read: bool, words: usize) -> articles::Article {
        let meta = articles::Meta { url: format!("https://a.example/{}", title.to_lowercase().replace(' ', "-")), title: title.to_owned(), read: read.then(|| "2026-12-05".to_owned()), words, ..articles::Meta::default() };
        articles::Article { name: title.to_owned(), minutes: meta.minutes(), meta }
    }

    #[test]
    fn lists_what_waits_with_the_way_to_the_rest_and_nothing_when_nothing_waits() {
        let all = [article("The cost of answers", false, 2500), article("A [bracketed] title", false, 100), article("Third", false, 700), article("Read already", true, 900)];
        assert_eq!(lines(&all, 6), "- [The cost of answers](https://a.example/the-cost-of-answers) · 11 min\n- [A (bracketed) title](https://a.example/a-[bracketed]-title) · 1 min\n- [Third](https://a.example/third) · 3 min\n- [All articles](articles/)\n");
        // Fewer lines than articles: the first of them, and how many more.
        assert_eq!(lines(&all, 2), "- [The cost of answers](https://a.example/the-cost-of-answers) · 11 min\n- [All articles: 2 more to read](articles/)\n");
        assert_eq!(lines(&all[3..], 6), "");
        assert_eq!(lines(&[], 6), "");
    }

    #[tokio::test]
    async fn fills_from_the_journal_it_is_run_for() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("articles")).unwrap();
        let kept = article("The cost of answers", false, 2500);
        std::fs::write(dir.path().join(articles::path("The cost of answers")), articles::file(&kept.meta, "Its words.")).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let input = FillInput { date: "2026-12-05".into(), now: "07:00".into(), section_id: "reading".into(), template_body: String::new(), previous: None, config: serde_json::Value::Null, week_start: chrono::Weekday::Mon, max_lines: None, journal: Some(dir.path().to_owned()) };
        ToRead.fill(input, &Context::new(None), &mut Sink::new(tx)).await.unwrap();
        assert_eq!(rx.recv().await.as_deref(), Some("- [The cost of answers](https://a.example/the-cost-of-answers) · 11 min\n- [All articles](articles/)\n"));
    }
}
