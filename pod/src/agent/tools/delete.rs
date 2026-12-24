//! The delete-posts guide's tool: deleting a reply, an entry's text, or a
//! whole thread on today, proposed for me to confirm (the developer,
//! 2026-11-05: "agent should be able to delete the entries. they will need
//! my confirmation"). Any entry on today is in reach, the agent's replies
//! included (the developer's choice, over the thread asked in only).
//!
//! As `propose_edit`, it writes nothing: the proposal is kept in the run's
//! thread and written with the answer as a suggestion by the agent
//! (`merge::Conflict`). A deletion is a suggestion with no lines of its
//! own (`other` empty): for a reply or a whole thread, `kept` runs from
//! its marker, and the app asks "Delete this reply?" rather than showing a
//! diff (`src/conflicts.ts`, `isDeletion`).

use std::sync::Arc;

use serde_json::{Value, json};
use todayd_core::{merge::Conflict, suggestions::{self, What}};

use super::{Lands, Bounds, Checked, Tool, ThreadScope, fields, object, text};
use crate::server::PodJournal;

pub struct ProposeDelete;

#[derive(Debug)]
pub struct DeleteCall {
    thread: Arc<ThreadScope>,
    today: String,
    what: What,
    marker: String,
    starts: String,
}

impl Tool for ProposeDelete {
    fn name(&self) -> &'static str {
        "propose_delete"
    }
    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn description(&self) -> &'static str {
        "Suggests deleting something on today, which I confirm or keep; nothing is deleted until I confirm. `what` is `reply` (one reply), `entry` (an entry's own text; its replies stay) or `thread` (an entry with all its replies). `marker` is the post's marker line copied exactly (for a reply, the reply's; for an entry or thread, the entry's), and `starts` the first words of its text, so it is found once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "what": { "type": "string", "enum": ["reply", "entry", "thread"] },
                "marker": { "type": "string", "description": "The post's marker line, exactly: <!-- reply 09:05 --> or <!-- entry 09:00 -->" },
                "starts": { "type": "string", "description": "The first words of the post's text, copied exactly." },
            }),
            &["what", "marker", "starts"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("propose_delete works only in a thread I asked in")?;
        let fields = fields(input, &["what", "marker", "starts"], self.name())?;
        let what = text(fields, "what").and_then(What::named).ok_or("what is reply, entry or thread")?;
        let (Some(marker), Some(starts)) = (text(fields, "marker"), text(fields, "starts")) else {
            return Err("propose_delete takes the post's marker line and the first words of its text".into());
        };
        let marker = marker.trim().to_owned();
        if !marker.starts_with("<!-- ") {
            return Err("marker is the post's marker line, as <!-- reply 09:05 -->".into());
        }
        Ok(Box::new(DeleteCall { thread, today: bounds.today.format("%Y-%m-%d").to_string(), what, marker, starts: starts.trim().to_owned() }))
    }
}

/// What deleting means in `day`: the suggestion, or why there is none
/// (`suggestions::deletion`).
fn proposal(day: &str, what: What, marker: &str, starts: &str) -> Result<Conflict, String> {
    suggestions::deletion(day, what, marker, starts)
}

impl Checked for DeleteCall {
    fn label(&self) -> String {
        match self.what {
            What::Reply => "suggested deleting a reply",
            What::Entry => "suggested deleting an entry's text",
            What::Thread => "suggested deleting a thread",
        }
        .into()
    }

    fn run(&self, journal: &PodJournal) -> std::io::Result<String> {
        Ok(match self.run_content(journal)? {
            Ok(Value::String(text)) => text,
            Ok(other) => other.to_string(),
            Err(why) => why,
        })
    }

    fn run_content(&self, journal: &PodJournal) -> std::io::Result<Result<Value, String>> {
        let Some((bytes, _)) = journal.store.read(&format!("{}.md", self.today))? else {
            return Ok(Err("Today has no file yet".into()));
        };
        let day = String::from_utf8_lossy(&bytes);
        let conflict = match proposal(&day, self.what, &self.marker, &self.starts) {
            Ok(c) => c,
            Err(why) => return Ok(Err(why)),
        };
        if let Err(why) = self.thread.record_delete(conflict) {
            return Ok(Err(why));
        }
        Ok(Ok(Value::String(format!("Suggested. I'm asked to confirm it; nothing is deleted until I do. {}", super::edit::QUIET))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nA test.\n<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n<!-- entry 10:00 -->\nAlone.\n\n<!-- entry 10:00 -->\nAnother at ten.\n";

    #[test]
    fn a_reply_an_entrys_text_or_a_whole_thread() {
        let reply = proposal(DAY, What::Reply, "<!-- reply 09:06 by a1 \"Iris\" -->", "Its").unwrap();
        assert_eq!((reply.block.as_str(), reply.kept.as_str(), reply.other.as_str()), ("<!-- entry 09:00 -->", "<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n", ""));
        let text = proposal(DAY, What::Entry, "<!-- entry 09:00 -->", "First").unwrap();
        assert_eq!(text.kept, "First.\n");
        let thread = proposal(DAY, What::Thread, "<!-- entry 09:00 -->", "First").unwrap();
        assert_eq!(thread.kept, "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nA test.\n<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n");
        // An entry with no replies goes whole; two at one time are told apart by their words.
        assert_eq!(proposal(DAY, What::Entry, "<!-- entry 10:00 -->", "Alone").unwrap().kept, "<!-- entry 10:00 -->\nAlone.\n\n");
        assert!(proposal(DAY, What::Entry, "<!-- entry 10:00 -->", "").unwrap_err().contains("More than one"));
        assert!(proposal(DAY, What::Reply, "<!-- reply 09:07 -->", "A").unwrap_err().contains("no reply"));
        assert!(proposal(DAY, What::Thread, "<!-- entry 11:00 -->", "").is_err());
    }
}
