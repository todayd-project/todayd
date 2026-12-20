//! The post guide's tools: the agent writing posts of its own on today, as
//! it writes its replies (the developer, 2026-11-06: "adding an entry or
//! replying to another thread should be a skill"). `add_entry` posts a new
//! entry at the end of today's log; `reply_in_thread` replies in another
//! thread on today, found by its entry's marker line and first words, as
//! `propose_delete` finds a post. Both are the agent's words, marked `by
//! a1` with its name, and land without review (the developer's choice,
//! 2026-11-06); only my text stays reviewed. An image for a post comes
//! from `save_image` (web.rs), whose result is the line to put in it.
//!
//! Like `propose_edit`, a call writes nothing: the post is kept in the
//! run's thread (`ThreadScope::record_post`) and written with the answer
//! (`apply`, from answers.rs), in the same write that marks the request
//! done. Today only: no earlier day is in reach.

use serde_json::{Value, json};
use todayd_core::{
    daylog::{self, DayLog},
    requests,
};

use super::{Lands, Bounds, Checked, Tool, fields, object, text};
use crate::server::PodJournal;

/// The most text one post may have.
const MAX_TEXT: usize = 8_000;
/// The most posts one answer may make.
pub const MAX_POSTS: usize = 5;

/// A post the agent made in a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Post {
    /// A new entry at the end of today's log.
    Entry { text: String },
    /// A reply at the end of the thread whose entry has this marker line
    /// and starts with these words.
    Reply { marker: String, starts: String, text: String },
    /// A mail written for me to send (tools/mail.rs, `draft_mail`): a
    /// reply at the end of the thread asked in, whose entry was made at
    /// `created` and starts with `starts`, with `words` on its marker
    /// after the agent's name (`mail-draft mail=…`, drafts.rs).
    Draft { created: String, starts: String, text: String, words: String },
}

pub struct AddEntry;
pub struct ReplyInThread;

#[derive(Debug)]
pub struct PostCall {
    thread: std::sync::Arc<super::ThreadScope>,
    today: String,
    post: Post,
}

/// The post's text, checked.
fn post_text(fields: &serde_json::Map<String, Value>, tool: &str) -> Result<String, String> {
    let text = text(fields, "text").ok_or_else(|| format!("{tool} takes text"))?.trim();
    if text.is_empty() {
        return Err("Give the post's text".into());
    }
    if text.len() > MAX_TEXT {
        return Err(format!("A post of at most {MAX_TEXT} bytes, please"));
    }
    Ok(text.to_owned())
}

impl Tool for AddEntry {
    fn name(&self) -> &'static str {
        "add_entry"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Posts a new entry of your own at the end of today's log, in your name, written with your answer. Only when I ask for one. Markdown; an image saved with save_image shows by its line."
    }

    fn input(&self) -> Value {
        object(json!({ "text": { "type": "string", "description": "The entry's text, in markdown." } }), &["text"])
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("add_entry works only in a thread I asked in")?;
        let text = post_text(fields(input, &["text"], self.name())?, self.name())?;
        Ok(Box::new(PostCall { thread, today: bounds.today.format("%Y-%m-%d").to_string(), post: Post::Entry { text } }))
    }
}

impl Tool for ReplyInThread {
    fn name(&self) -> &'static str {
        "reply_in_thread"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Replies in another thread on today, in your name, written with your answer: the thread whose entry has `marker` (its marker line, copied exactly) and starts with `starts` (its first words, copied exactly). Only when I ask; not this thread, where your answer goes."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "marker": { "type": "string", "description": "The thread's entry marker line, exactly: <!-- entry 09:00 -->" },
                "starts": { "type": "string", "description": "The first words of that entry's text, copied exactly." },
                "text": { "type": "string", "description": "The reply's text, in markdown." },
            }),
            &["marker", "starts", "text"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("reply_in_thread works only in a thread I asked in")?;
        let fields = fields(input, &["marker", "starts", "text"], self.name())?;
        let (Some(marker), Some(starts)) = (text(fields, "marker"), text(fields, "starts")) else {
            return Err("reply_in_thread takes the entry's marker line and its first words".into());
        };
        let marker = marker.trim().to_owned();
        if !marker.starts_with("<!-- entry ") {
            return Err("marker is the thread's entry marker line, as <!-- entry 09:00 -->".into());
        }
        let text = post_text(fields, self.name())?;
        Ok(Box::new(PostCall { thread, today: bounds.today.format("%Y-%m-%d").to_string(), post: Post::Reply { marker, starts: starts.trim().to_owned(), text } }))
    }
}

/// The entry a reply goes to in `day`: its index, or why there is none.
fn target(day: &DayLog, marker: &str, starts: &str) -> Result<usize, String> {
    let found: Vec<usize> = day.entries.iter().enumerate().filter(|(_, e)| e.marker.trim() == marker && e.body.trim_start().starts_with(starts)).map(|(i, _)| i).collect();
    match found[..] {
        [i] => Ok(i),
        [] => Err("There is no entry on today with that marker and start: copy both exactly from the day".into()),
        _ => Err("More than one entry has that marker and start: give more of its first words".into()),
    }
}

impl Checked for PostCall {
    fn label(&self) -> String {
        match &self.post {
            Post::Entry { .. } => "posted an entry".into(),
            Post::Reply { marker, .. } => match daylog::marker_fields(marker) {
                Some((created, _, _)) => format!("replied in the {created} thread"),
                None => "replied in another thread".into(),
            },
            Post::Draft { .. } => "wrote a mail for me to send".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> std::io::Result<String> {
        Ok(match self.run_content(journal)? {
            Ok(Value::String(text)) => text,
            Ok(other) => other.to_string(),
            Err(why) => why,
        })
    }

    fn run_content(&self, journal: &PodJournal) -> std::io::Result<Result<Value, String>> {
        if let Post::Reply { marker, starts, .. } = &self.post {
            let Some((bytes, _)) = journal.store.read(&format!("{}.md", self.today))? else {
                return Ok(Err("Today has no file yet".into()));
            };
            let day = DayLog::parse(&String::from_utf8_lossy(&bytes));
            let i = match target(&day, marker, starts) {
                Ok(i) => i,
                Err(why) => return Ok(Err(why)),
            };
            if self.thread.is_this(&day.entries[i].marker, &day.entries[i].body) {
                return Ok(Err("That's the thread you're answering in: say it in your answer".into()));
            }
        }
        if let Err(why) = self.thread.record_post(self.post.clone()) {
            return Ok(Err(why));
        }
        Ok(Ok(Value::String(
            "Posted: it is written on today with your answer, in your name. I see it there, so don't repeat it: when it is all you did, answer with only [no reply]; write a reply only for what I need to know that it doesn't show."
                .into(),
        )))
    }
}

/// `day` with the agent's `posts` written in, each stamped `stamp` and
/// marked `by` (`requests::by`); a reply whose thread is gone is left out
/// and told on the pod's log.
pub fn apply(day: &str, posts: &[Post], stamp: &str, by: &str) -> String {
    let mut out = day.to_owned();
    for post in posts {
        match post {
            Post::Entry { text } => {
                if let Some(added) = daylog::append_entry_by(&out, stamp, by, &requests::reply_text(text)) {
                    out.push_str(&added);
                }
            }
            Post::Reply { marker, starts, text } => match target(&DayLog::parse(&out), marker, starts) {
                Ok(i) => {
                    if let Some(more) = daylog::append_reply_to(&out, i, stamp, by, &requests::reply_text(text)) {
                        out = more;
                    }
                }
                Err(why) => eprintln!("Left out the agent's reply in {marker}: {why}"),
            },
            // The thread asked in, found by when its entry was made: its
            // marker gains words as the request is answered.
            Post::Draft { created, starts, text, words } => match DayLog::parse(&out).entries.iter().rposition(|e| e.created == *created && e.body.trim_start().starts_with(starts.as_str())) {
                Some(i) => {
                    if let Some(more) = daylog::append_reply_to(&out, i, stamp, &format!("{by} {words}"), &requests::reply_text(text)) {
                        out = more;
                    }
                }
                None => eprintln!("Left out the agent's draft of a mail: its thread is gone"),
            },
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{ThreadScope, check, tests::bounds};
    use super::*;

    const DAY: &str = "<!-- entry 09:00 -->\nMeme ideas.\n<!-- reply 09:01 -->\nbuy the dip\n\n<!-- entry 10:00 -->\n// post an entry\n";

    fn in_thread() -> Bounds {
        let mut b = bounds(&["post"]);
        b.thread = Some(Arc::new(ThreadScope::new(&DayLog::parse(DAY).entries[1])));
        b
    }

    #[test]
    fn posts_are_checked_and_labelled() {
        let b = in_thread();
        let call = |name: &str, input: Value| check(name, &input, &b).map(|c| c.label());
        assert_eq!(call("add_entry", json!({ "text": "Hi." })), Ok("posted an entry".into()));
        assert!(call("add_entry", json!({ "text": "  " })).is_err());
        assert!(call("add_entry", json!({ "text": "x".repeat(MAX_TEXT + 1) })).is_err());
        assert_eq!(call("reply_in_thread", json!({ "marker": "<!-- entry 09:00 -->", "starts": "Meme", "text": "Here." })), Ok("replied in the 09:00 thread".into()));
        assert!(call("reply_in_thread", json!({ "marker": "<!-- reply 09:01 -->", "starts": "buy", "text": "x" })).is_err());
        // Only in a thread: an agent's section has no place to answer from.
        assert!(check("add_entry", &json!({ "text": "Hi." }), &bounds(&["post"])).unwrap_err().contains("only in a thread"));
    }

    #[test]
    fn written_with_the_answer_in_the_agents_name() {
        let by = requests::by("a1", "Iris");
        let posts = [
            Post::Entry { text: "![Dip](attachments/2026-11-06/dip.jpg)\nBuy the dip.".into() },
            Post::Reply { marker: "<!-- entry 09:00 -->".into(), starts: "Meme".into(), text: "One more: the slide.".into() },
            Post::Reply { marker: "<!-- entry 08:00 -->".into(), starts: "".into(), text: "Gone.".into() },
        ];
        assert_eq!(
            apply(DAY, &posts, "10:05", &by),
            "<!-- entry 09:00 -->\nMeme ideas.\n<!-- reply 09:01 -->\nbuy the dip\n<!-- reply 10:05 by a1 \"Iris\" -->\nOne more: the slide.\n\n<!-- entry 10:00 -->\n// post an entry\n<!-- entry 10:05 by a1 \"Iris\" -->\n![Dip](attachments/2026-11-06/dip.jpg)\nBuy the dip.\n"
        );
        // A line that would read as a marker is set in.
        assert!(apply(DAY, &[Post::Entry { text: "<!-- entry 11:00 -->\nx".into() }], "10:05", &by).ends_with("-->\n <!-- entry 11:00 -->\nx\n"));
    }

    #[test]
    fn a_reply_finds_its_thread_once_and_not_this_one() {
        let day = DayLog::parse(DAY);
        assert_eq!(target(&day, "<!-- entry 09:00 -->", "Meme"), Ok(0));
        assert!(target(&day, "<!-- entry 09:00 -->", "Other").is_err());
        let thread = ThreadScope::new(&day.entries[1]);
        assert!(thread.is_this(&day.entries[1].marker, &day.entries[1].body) && !thread.is_this(&day.entries[0].marker, &day.entries[0].body));
    }
}
