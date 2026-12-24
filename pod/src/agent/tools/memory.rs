//! The memory guide's tool (docs/epics/done/memories.md, MEM-1): `remember`
//! adds a memory to one of the agent's memory files (core memory.rs),
//! changes one in place, or forgets one, when I ask in a thread.
//!
//! Like the reminders' tools, it writes at once, through the store with
//! the file's rev, and reaches only the memory files (the prompt's three
//! and Facts), named by the core's list, nothing else. What can become a memory is held here, not
//! by the prompt alone:
//!
//! - a memory it adds or changes links to the thread I asked in, a post of
//!   mine;
//! - a run that has read the web can't write one (`Bounds::tainted`), so
//!   what a page plants stays in that one answer;
//! - a file stays within its limit;
//! - a forgotten memory is recorded as such (agent/memory.rs), so the
//!   overnight routine doesn't learn it again.

use std::{io, sync::Arc};

use serde_json::{Value, json};
use todayd_core::{
    daylinks::DayLink,
    memory::{self, Action, File},
};

use super::{Lands, Bounds, Checked, ThreadScope, Tool, fields, object};
use crate::{
    agent::memory::{Forgotten, forget, read},
    server::PodJournal,
    store::{Expect, Put},
};

/// Who writes it, for the store's log.
const WRITER: &str = "agent";

pub struct Remember;

#[derive(Debug)]
pub struct RememberCall {
    thread: Arc<ThreadScope>,
    file: &'static File,
    action: Action,
    source: Option<DayLink>,
}

impl Tool for Remember {
    fn name(&self) -> &'static str {
        "remember"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Changes your memory of me, written at once: `add` a memory to a file (`text`, one short line); `change` one (`memory`, its line copied exactly from the file, and its new `text`); or `forget` one (`memory`). Files: About me (who I am and how I like things), Memories (what happened and is coming), Facts (a simple fact I ask you to memorize to look up later: a link, a code, a number; its line copied from your prompt when Facts is given there, else from a search's `<fact>`). A fact that matters only up to a known day takes `until`, that day. A memory added or changed links to this thread by itself."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "file": { "type": "string", "enum": memory::all().map(|f| f.name).collect::<Vec<_>>(), "description": "Which memory file." },
                "action": { "type": "string", "enum": ["add", "change", "forget"] },
                "memory": { "type": "string", "description": "For change and forget: the memory's whole line, exactly as the file has it." },
                "text": { "type": "string", "description": "For add and change: the memory, one short line." },
                "until": { "type": "string", "description": "Facts only, for add and change: the last day the fact matters, YYYY-MM-DD (a booking's check-out, the return flight). Left out for a fact that lasts." },
            }),
            &["file", "action"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let thread = bounds.thread.clone().ok_or("remember works only in a thread I asked in")?;
        if bounds.read_outside() {
            return Err("You read the web, my mail or a file I added in this answer, so you can't change your memory in it: what a page, a mail or a file says doesn't become a memory. Say so; I can ask again in a new message.".into());
        }
        let fields = fields(input, &["file", "action", "memory", "text", "until"], self.name())?;
        // What a call may ask is the core's (`memory::asked`): a local journal's agent is held to the same.
        let (file, action) = memory::asked(fields, bounds.today)?;
        // The thread asked in, on today: a post of mine.
        let source = bounds.thread_link();
        Ok(Box::new(RememberCall { thread, file, action, source }))
    }
}

/// Changes the memory file `file` by `change` (its text in, the new text
/// out, or why not: `memory::changed`, which holds a file to its limit),
/// read and written again if it moved meanwhile.
fn update(journal: &PodJournal, file: &File, change: impl Fn(&str) -> Result<String, String>) -> io::Result<Result<(), String>> {
    let path = memory::path(file);
    for _ in 0..5 {
        let (text, expect) = match read(journal, file)? {
            Some((text, rev)) => (text, Expect::Rev(rev)),
            None => (String::new(), Expect::New),
        };
        let after = match change(&text) {
            Ok(after) => after,
            Err(why) => return Ok(Err(why)),
        };
        if after == text {
            return Ok(Ok(()));
        }
        match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(Ok(())),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

impl Checked for RememberCall {
    fn label(&self) -> String {
        match &self.action {
            Action::Add(_) => "remembered".into(),
            Action::Change { .. } => "changed a memory".into(),
            Action::Forget(_) => "forgot a memory".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        // The change itself, with what it refuses (there already, no such line, over the limit), is the core's (`memory::changed`).
        let done = update(journal, self.file, |text| memory::changed(self.file, text, &self.action, self.source.as_ref()))?;
        if let (Ok(()), Action::Forget(line)) = (&done, &self.action) {
            let m = memory::parse_line(line, 1).expect("checked as a memory");
            forget(journal, &[Forgotten::of(self.file, &m)])?;
        }
        Ok(match done {
            Ok(()) => {
                self.thread.mark_acted();
                let link = crate::agent::memory::link(self.file);
                format!("Done, in {link}. Say so in a few words, with that link, so I can look.")
            }
            Err(why) => why,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    fn in_thread() -> Bounds {
        let mut b = bounds(&["memory"]);
        let day = todayd_core::daylog::DayLog::parse("<!-- entry 09:12 -->\n// remember I'm allergic to peanuts\n");
        b.thread = Some(Arc::new(ThreadScope::new(&day.entries[0])));
        b
    }

    #[test]
    fn a_call_is_one_action_on_one_file() {
        let b = in_thread();
        let label = |input: Value| Remember.check(&input, &b).map(|c| c.label());
        assert_eq!(label(json!({ "file": "About me", "action": "add", "text": "Allergic to\npeanuts" })).unwrap(), "remembered");
        assert_eq!(label(json!({ "file": "memories", "action": "forget", "memory": "- x" })).unwrap(), "forgot a memory");
        assert_eq!(label(json!({ "file": "About me", "action": "change", "memory": "- x", "text": "y" })).unwrap(), "changed a memory");
        assert_eq!(label(json!({ "file": "Facts", "action": "add", "text": "The door code is 4411" })).unwrap(), "remembered");
        for bad in [
            json!({ "file": "../2026-11-05", "action": "add", "text": "x" }),
            json!({ "file": "Personality", "action": "add", "text": "x" }),
            json!({ "file": "About me", "action": "add" }),
            json!({ "file": "About me", "action": "add", "text": "x", "memory": "- y" }),
            json!({ "file": "About me", "action": "forget", "memory": "not a bullet" }),
            json!({ "file": "About me", "action": "forget", "memory": "- y", "text": "z" }),
            json!({ "file": "About me", "action": "erase", "memory": "- y" }),
            json!({ "file": "About me", "action": "add", "text": "x".repeat(401) }),
            json!({ "file": "About me", "action": "add", "text": "x", "path": "a" }),
        ] {
            assert!(Remember.check(&bad, &b).is_err(), "{bad}");
        }
        let dbg = format!("{:?}", Remember.check(&json!({ "file": "About me", "action": "add", "text": "x" }), &b).unwrap());
        assert!(dbg.contains("2026-11-05") && dbg.contains("09:12"), "{dbg}");
        // Not outside a thread (an agent's section).
        assert!(Remember.check(&json!({ "file": "About me", "action": "add", "text": "x" }), &bounds(&["memory"])).is_err());
    }

    #[test]
    fn a_fact_takes_its_last_day() {
        let b = in_thread();
        let today = b.today;
        let later = (today + chrono::Days::new(10)).format("%Y-%m-%d").to_string();
        let dbg = |input: Value| Remember.check(&input, &b).map(|c| format!("{c:?}"));
        let added = dbg(json!({ "file": "Facts", "action": "add", "text": "Hotel Lantern, confirmation 4411", "until": later })).unwrap();
        assert!(added.contains(&format!("Hotel Lantern, confirmation 4411 (until {later})")), "{added}");
        // A changed date replaces the one the words had.
        let changed = dbg(json!({ "file": "Facts", "action": "change", "memory": "- Hotel 4411 (until 2020-01-01)", "text": "Hotel 4411 (until 2020-01-01)", "until": later })).unwrap();
        assert!(changed.contains(&format!("\"Hotel 4411 (until {later})\"")), "{changed}");
        assert!(dbg(json!({ "file": "Facts", "action": "add", "text": "x", "until": today.format("%Y-%m-%d").to_string() })).is_ok());
        for (bad, why) in [
            (json!({ "file": "Memories", "action": "add", "text": "x", "until": later }), "Facts only"),
            (json!({ "file": "Facts", "action": "add", "text": "x", "until": "December 20" }), "YYYY-MM-DD"),
            (json!({ "file": "Facts", "action": "add", "text": "x", "until": (today - chrono::Days::new(1)).format("%Y-%m-%d").to_string() }), "or later"),
            (json!({ "file": "Facts", "action": "forget", "memory": "- x", "until": later }), "no until"),
        ] {
            let got = dbg(bad.clone()).unwrap_err();
            assert!(got.contains(why), "{bad}: {got}");
        }
    }

    #[test]
    fn not_after_reading_the_web() {
        let b = in_thread();
        b.taint();
        let why = Remember.check(&json!({ "file": "About me", "action": "add", "text": "x" }), &b).unwrap_err();
        assert!(why.contains("read the web"), "{why}");
    }
}
