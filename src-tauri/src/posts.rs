//! A thread's posts as a page shows them outside the editor: a log waiting
//! in a note's New, read back on its card (`thread`). Until 2026-11-30 a
//! note's chat was drawn from here too, as bubbles; a note has threads now,
//! in the editor (docs/epics/note-threads.md).
//!
//! Posts are rendered from markdown to HTML here, with any HTML in them
//! shown as text, so a post can't put markup of its own on the page.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use todayd_core::{daylog::DayLog, requests};

/// One post of a thread.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    /// Mine, or the agent's.
    pub mine: bool,
    /// When it was written, as its marker has it (`2026-11-07 09:05`).
    pub at: String,
    /// Its markdown.
    pub text: String,
    /// Its markdown as HTML, raw HTML in it escaped.
    pub html: String,
}

/// A plan's HTML with what each step waits on me for (from "⟵ " to its
/// line's end) in a span the page colours, as the editor does.
fn with_waits_marked(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("⟵ ") {
        // Its line ends at a line break or the paragraph's end, after any link in it.
        let tail = &rest[at..];
        let end = at + ["\n", "</p>", "<br", "</li>"].iter().filter_map(|stop| tail.find(stop)).min().unwrap_or(tail.len());
        out.push_str(&rest[..at]);
        out.push_str("<span class=\"plan-waits\">");
        out.push_str(&rest[at..end]);
        out.push_str("</span>");
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The states a plan's post is marked with (`agent::workflows` on the pod).
const PLAN_STATES: [&str; 5] = ["planned", "running", "waiting", "paused", "finished"];

/// Whether a post's marker words say it is a workflow's plan (WF-4).
fn is_plan(rest: &str) -> bool {
    let words: Vec<&str> = rest.split_whitespace().collect();
    words.contains(&"workflow") && PLAN_STATES.iter().any(|s| words.contains(s))
}

/// `entry` and its replies as messages, added to `out`.
fn posts(entry: &todayd_core::daylog::Entry, out: &mut Vec<Message>) {
    let posts = std::iter::once((&entry.created, &entry.rest, &entry.body)).chain(entry.replies.iter().map(|r| (&r.created, &r.rest, &r.body)));
    for (at, rest, body) in posts {
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let html = if is_plan(rest) { with_waits_marked(&html(body)) } else { html(body) };
        out.push(Message { mine: requests::author(rest).is_none(), at: at.clone(), text: body.to_owned(), html });
    }
}

/// The thread of the entry `anchor` points at in a day's `text` (its
/// creation time, a `T` for the space), as messages: what a log waiting in
/// a note's New says, read back on its card (2026-11-12). Empty when the
/// day has no such entry.
pub fn thread(text: &str, anchor: &str) -> Vec<Message> {
    let created = anchor.replace('T', " ");
    let log = DayLog::parse(text);
    let mut out = Vec::new();
    if let Some(entry) = log.entries.iter().find(|e| e.created == created) {
        posts(entry, &mut out);
    }
    out
}

/// `markdown` as HTML: tables, strikethrough and task lists on; raw HTML
/// shown as its text. The words may be an agent's that read a hostile page,
/// or a synced file's, so a link keeps its target only when `safe_link`
/// says so (else its words stay, as text), and a picture is shown only from
/// the journal's own files (`own_file`; else its alt text stays): none is
/// fetched from an address, which would tell that address the page was read.
pub fn html(markdown: &str) -> String {
    // A link or a picture can't hold another of its kind, so a flag each.
    let (mut link_dropped, mut image_dropped) = (false, false);
    let parser = Parser::new_ext(markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS).filter_map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Some(Event::Text(raw)),
        Event::Start(Tag::Link { ref dest_url, .. }) if !safe_link(dest_url) => {
            link_dropped = true;
            None
        }
        Event::End(TagEnd::Link) if link_dropped => {
            link_dropped = false;
            None
        }
        Event::Start(Tag::Image { ref dest_url, .. }) if !own_file(dest_url) => {
            image_dropped = true;
            None
        }
        Event::End(TagEnd::Image) if image_dropped => {
            image_dropped = false;
            None
        }
        other => Some(other),
    });
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, parser);
    out
}

/// The scheme of `target` as a browser reads it (`javascript` of
/// `" Java\tScript:alert(1)"`: it drops spaces and control characters and
/// takes any case), lowercased; `None` for a target without one.
fn scheme(target: &str) -> Option<String> {
    let cleaned: String = target.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    let end = cleaned.find([':', '/', '?', '#'])?;
    (cleaned[end..].starts_with(':')).then(|| cleaned[..end].to_ascii_lowercase())
}

/// Whether a link may keep `target`: a web or mail address, or one with no
/// scheme (a file of the journal, a day, a heading). Never `javascript:`,
/// `data:` or any other, which the webview would run or open as a page.
fn safe_link(target: &str) -> bool {
    match scheme(target) {
        Some(scheme) => matches!(scheme.as_str(), "http" | "https" | "mailto"),
        None => !target.trim_start().starts_with("//"),
    }
}

/// Whether a picture's `target` is a file of the journal: no scheme and no
/// host (`//example.com/x.png`).
fn own_file(target: &str) -> bool {
    scheme(target).is_none() && !target.trim_start().starts_with("//")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "<!-- entry 2026-11-07 09:00 done -->\nWhich train from **TIV**?\n<!-- reply 2026-11-07 09:01 by a1 \"Iris\" -->\nThe shuttle, then <b>change</b>.\n<!-- entry 2026-11-07 09:05 sent -->\nAnd back?\n";

    #[test]
    fn a_threads_posts_in_file_order() {
        let found = thread(CHAT, "2026-11-07T09:00");
        assert_eq!(found.iter().map(|m| (m.mine, m.at.as_str(), m.text.as_str())).collect::<Vec<_>>(), [
            (true, "2026-11-07 09:00", "Which train from **TIV**?"),
            (false, "2026-11-07 09:01", "The shuttle, then <b>change</b>."),
        ]);
        assert_eq!(found[0].html, "<p>Which train from <strong>TIV</strong>?</p>\n");
        // HTML in a post is text, not markup.
        assert_eq!(found[1].html, "<p>The shuttle, then &lt;b&gt;change&lt;/b&gt;.</p>\n");
        assert!(thread(CHAT, "2026-11-07T08:00").is_empty() && thread("", "09:00").is_empty());
    }

    #[test]
    fn what_a_plans_step_waits_on_is_marked() {
        let waiting = "<!-- entry 2026-11-09 12:55 -->\nx\n<!-- reply 2026-11-09 12:56 by a1 workflow waiting -->\n○ 1. Add limits ⟵ waits for you: 1 change on [Budget](notes/Household%20budget%202026.md)\n\nWaiting.\n";
        let html = &thread(waiting, "2026-11-09T12:55")[1].html;
        assert!(html.contains("<span class=\"plan-waits\">⟵ waits for you: 1 change on <a href=\"notes/Household%20budget%202026.md\">Budget</a></span>"), "{html}");
    }

    #[test]
    fn an_image_in_a_message_is_an_img_with_its_journal_path() {
        let html = html("This bug again\n\n![shot 1](attachments/2026-11-08/shot%201.png)");
        assert!(html.contains(r#"<img src="attachments/2026-11-08/shot%201.png" alt="shot 1" />"#), "{html}");
    }

    #[test]
    fn a_link_that_would_run_script_keeps_its_words_and_loses_its_target() {
        for target in ["javascript:alert(1)", "JaVaScRiPt:alert(1)", " javascript:alert(1)", "java&#9;script:alert(1)", "data:text/html,<script>1</script>", "vbscript:x", "file:///etc/passwd", "//evil.example/x"] {
            let html = html(&format!("See [the source]({target}) here"));
            assert!(!html.contains("<a"), "{target}: {html}");
            assert!(html.contains("See the source here"), "{target}: {html}");
        }
        for target in ["https://example.com/a?b=c#d", "http://example.com", "mailto:kim@example.com", "../2026-11-07.md#13:45", "Kotor%20trip.md", "#heading", "notes/a:b.md"] {
            let html = html(&format!("[words]({target})"));
            assert!(html.contains("<a href="), "{target}: {html}");
        }
    }

    #[test]
    fn a_picture_from_an_address_is_its_alt_text_not_an_img() {
        for target in ["https://evil.example/p.png?d=secret", "http://evil.example/p.png", "//evil.example/p.png", "data:image/svg+xml,<svg/>"] {
            let html = html(&format!("Here ![a chart]({target}) it is"));
            assert!(!html.contains("<img"), "{target}: {html}");
            assert!(html.contains("Here a chart it is"), "{target}: {html}");
        }
    }
}
