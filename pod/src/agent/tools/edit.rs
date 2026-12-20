//! The edit-text guide's tool (AGT-7): a change to my own text, proposed
//! for review. It writes nothing: the call is kept in the run's thread
//! (`ThreadScope`), and the pod writes it with the answer, as a
//! conflicts file I approve or reject (answers.rs). My text anywhere on
//! today is in reach (the developer, 2026-11-06, as deletions already
//! were): my entries and replies, and the sections I write (no tool, or
//! the weekly todo); not the agent's posts, nor a section its tool
//! writes. The text is looked for in the thread asked in first, then in
//! the whole of today, as the day is when the call runs.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use todayd_core::{
    daylog::{DayLog, Entry},
    merge::{self, Conflict},
    requests,
};

use super::{Lands, Bounds, Checked, Tool, fields, object, text};
use crate::server::PodJournal;

/// What a suggestion's tool result says about the reply: none, unless
/// there is more to say than the suggestion shows (the developer,
/// 2026-11-05).
pub const QUIET: &str = "I see the suggestion, so don't describe it or repeat what I asked: when it is all you did, answer with only [no reply]. Write a reply only for what I need to know that it doesn't show: a choice you made, a question, or part of what I asked that you couldn't do.";

/// The most text one proposal may put in.
const MAX_NEW: usize = 8_000;

/// The sections whose text is mine to write, by tool: those with none
/// are headings I write under.
const MY_SECTIONS: &[&str] = &["weekly-todo"];

/// The thread a run answers in, for the tools that act on it.
pub struct ThreadScope {
    /// Its entry's marker line, without the line break: where the text is
    /// looked for (`merge::locate`).
    pub block: String,
    /// Its posts' text (the entry's own, then each reply's), and whether
    /// each is mine.
    posts: Vec<(bool, String)>,
    proposed: Mutex<Vec<Proposed>>,
    /// The agent's own posts on today made in the run (post.rs): written
    /// with its answer.
    made: Mutex<Vec<super::post::Post>>,
    /// The run wrote something at once (a reminder, reminders.rs): the
    /// request is checked with the answer, as for a post.
    acted: std::sync::atomic::AtomicBool,
    /// Set by a call that ends the run (`end_run`): what it answers.
    ends: Mutex<Option<String>>,
}

#[derive(Debug, Clone)]
struct Proposed {
    /// The marker line of the post or section changed; empty for a deletion.
    post: String,
    from: usize,
    to: usize,
    conflict: Conflict,
}

impl ThreadScope {
    /// The thread of `entry`, as the day was read.
    pub fn new(entry: &Entry) -> Self {
        let mine = |rest: &str| requests::author(rest).is_none();
        let posts = std::iter::once((mine(&entry.rest), entry.body.clone())).chain(entry.replies.iter().map(|r| (mine(&r.rest), r.body.clone()))).collect();
        Self { block: entry.marker.trim_end_matches(['\n', '\r']).to_owned(), posts, proposed: Mutex::default(), made: Mutex::default(), acted: Default::default(), ends: Mutex::default() }
    }

    /// No thread: a job's run, which may suggest deleting a post on today
    /// (delete.rs) but has no thread of its own to change.
    pub fn none() -> Self {
        Self { block: String::new(), posts: Vec::new(), proposed: Mutex::default(), made: Mutex::default(), acted: Default::default(), ends: Mutex::default() }
    }

    /// Whether the entry with this marker line and own text is this thread's.
    pub fn is_this(&self, marker: &str, body: &str) -> bool {
        marker.trim_end_matches(['\n', '\r']) == self.block && self.posts.first().is_some_and(|(_, text)| text == body)
    }

    /// Keeps a post the agent made (post.rs), to write with its answer.
    pub fn record_post(&self, post: super::post::Post) -> Result<(), String> {
        let mut made = self.made.lock().unwrap();
        if made.len() >= super::post::MAX_POSTS {
            return Err(format!("At most {} posts in one answer", super::post::MAX_POSTS));
        }
        made.push(post);
        Ok(())
    }

    /// The text of the thread's entry, its first post.
    pub fn first_post(&self) -> &str {
        self.posts.first().map_or("", |(_, text)| text.as_str())
    }

    /// Notes that the run did what was asked by writing at once.
    pub fn mark_acted(&self) {
        self.acted.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the run wrote something at once (`mark_acted`).
    pub fn acted(&self) -> bool {
        self.acted.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The run ends once this round's calls are done, answering `text`
    /// (`Scope::take_end`): what it did shows by itself.
    pub fn end_run(&self, text: &str) {
        *self.ends.lock().unwrap() = Some(text.to_owned());
    }

    /// What the run answers, if a call ended it; taken.
    pub fn take_end(&self) -> Option<String> {
        self.ends.lock().unwrap().take()
    }

    /// The posts made in the run, in order.
    pub fn made(&self) -> Vec<super::post::Post> {
        self.made.lock().unwrap().clone()
    }

    /// Keeps a deletion the agent proposed (delete.rs), unless it overlaps
    /// one proposed before.
    pub fn record_delete(&self, conflict: Conflict) -> Result<(), String> {
        let mut proposed = self.proposed.lock().unwrap();
        if proposed.iter().any(|p| p.conflict.block == conflict.block && (p.conflict.kept.contains(&conflict.kept) || conflict.kept.contains(&p.conflict.kept))) {
            return Err("You already suggested a change or deletion there: one suggestion per post".into());
        }
        proposed.push(Proposed { post: String::new(), from: 0, to: 0, conflict });
        Ok(())
    }

    /// Keeps an edit, unless it overlaps one proposed before.
    fn record_edit(&self, edit: Proposed) -> Result<(), String> {
        let mut proposed = self.proposed.lock().unwrap();
        if proposed.iter().any(|p| p.post == edit.post && p.from < edit.to && edit.from < p.to) {
            return Err("You already suggested a change to those lines: put it all in one".into());
        }
        if proposed.iter().any(|p| p.post.is_empty() && p.conflict.block == edit.conflict.block && p.conflict.kept.contains(&edit.conflict.kept)) {
            return Err("You already suggested deleting that".into());
        }
        proposed.push(edit);
        Ok(())
    }

    /// The edits proposed in the run, in order.
    pub fn proposed(&self) -> Vec<Conflict> {
        self.proposed.lock().unwrap().iter().map(|p| p.conflict.clone()).collect()
    }
}

pub struct ProposeEdit;

#[derive(Debug)]
pub struct EditCall {
    thread: Arc<ThreadScope>,
    today: String,
    old: String,
    new: String,
}

impl Tool for ProposeEdit {
    fn name(&self) -> &'static str {
        "propose_edit"
    }
    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn description(&self) -> &'static str {
        "Suggests a change to my own text on today (an entry or reply of mine, in this thread or another, or a section I write, such as this week's todos), shown to me as a diff to approve or reject; nothing changes until I approve. `old` is text copied exactly from my text, found once (in this thread first, then anywhere on today); the change covers the whole lines it is in. `new` takes its place."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "old": { "type": "string", "description": "The exact text to change, copied from my text on today." },
                "new": { "type": "string", "description": "What goes in its place." },
            }),
            &["old", "new"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        Ok(Box::new(checked(input, bounds)?))
    }
}

/// `ProposeEdit`'s check, as its typed call.
fn checked(input: &Value, bounds: &Bounds) -> Result<EditCall, String> {
    let thread = bounds.thread.clone().ok_or("propose_edit works only in a thread I asked in")?;
    let fields = fields(input, &["old", "new"], "propose_edit")?;
    let (Some(old), Some(new)) = (text(fields, "old"), text(fields, "new")) else {
        return Err("propose_edit takes old and new, as text".into());
    };
    if old.trim().is_empty() {
        return Err("old is the text to change, copied from my text".into());
    }
    if new.len() > MAX_NEW {
        return Err(format!("new is longer than {MAX_NEW} bytes: suggest a smaller change"));
    }
    if new.lines().any(|line| line.starts_with("<!--") || todayd_core::daylog::is_marker(line)) {
        return Err("new can't have lines that read as the journal's markers (<!-- …)".into());
    }
    Ok(EditCall { thread, today: bounds.today.format("%Y-%m-%d").to_string(), old: old.to_owned(), new: new.to_owned() })
}

/// A post or section of today where text may be found.
struct Place<'a> {
    /// The marker line of its entry or section (`merge::locate`'s block).
    block: &'a str,
    /// Its own marker line, with its line ending, and its text.
    marker: &'a str,
    body: &'a str,
    in_thread: bool,
    /// Why it isn't mine to change, if it isn't.
    not_mine: Option<&'static str>,
}

/// The edit replacing `old` with `new` in my text on `day`, for the thread
/// whose entry's marker line is `thread`: the post's marker line, the lines
/// it covers in its text, and the suggestion; or why there is none.
fn proposal(day: &str, thread: &str, old: &str, new: &str) -> Result<Proposed, String> {
    let log = DayLog::parse(day);
    let line = |m: &str| m.trim_end_matches(['\n', '\r']).len();
    let mut places = Vec::new();
    for section in &log.sections {
        let mine = section.fields.runs.as_deref().is_none_or(|p| MY_SECTIONS.contains(&p));
        let not_mine = (!mine).then_some("That section is written by its tool, which would write over a change: you can suggest changes only to my own text");
        places.push(Place { block: &section.marker[..line(&section.marker)], marker: &section.marker, body: &section.body, in_thread: false, not_mine });
    }
    const AGENTS: &str = "That isn't my text: you can suggest changes only to my own entries, replies and sections on today";
    for entry in &log.entries {
        let block = &entry.marker[..line(&entry.marker)];
        let in_thread = block == thread;
        let mine = |rest: &str| requests::author(rest).is_none();
        places.push(Place { block, marker: &entry.marker, body: &entry.body, in_thread, not_mine: (!mine(&entry.rest)).then_some(AGENTS) });
        for reply in &entry.replies {
            places.push(Place { block, marker: &reply.marker, body: &reply.body, in_thread, not_mine: (!mine(&reply.rest)).then_some(AGENTS) });
        }
    }
    let found: Vec<(&Place, usize)> = places.iter().flat_map(|p| p.body.match_indices(old).map(move |(at, _)| (p, at))).collect();
    let here: Vec<_> = found.iter().filter(|(p, _)| p.in_thread).collect();
    let (place, at) = match (&here[..], &found[..]) {
        ([one], _) => **one,
        ([_, _, ..], _) => return Err("old is in this thread more than once: give more of it, so it is found once".into()),
        ([], []) => return Err("old isn't on today: copy it exactly from my text".into()),
        ([], [one]) => *one,
        ([], _) => return Err("old is on today more than once: give more of it, so it is found once".into()),
    };
    if let Some(why) = place.not_mine {
        return Err(why.into());
    }
    let body = place.body;
    // Widened to whole lines.
    let from = body[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = at + old.len();
    let to = if body[..end].ends_with('\n') { end } else { body[end..].find('\n').map_or(body.len(), |i| end + i + 1) };
    let kept = &body[from..to];
    let mut other = format!("{}{new}{}", &body[from..at], &body[end..to]);
    if kept.ends_with('\n') && !other.is_empty() && !other.ends_with('\n') {
        other.push('\n');
    }
    if other == kept {
        return Err("new is the same as the text there now".into());
    }
    // The app and the pod place a suggestion by its block and its text
    // (`merge::locate`): the same lines earlier in the block would take it.
    let start = day.find(&format!("{}{body}", place.marker)).ok_or("Today changed while I looked: try again")?;
    if merge::locate(day, place.block, kept) != Some(start + place.marker.len() + from) {
        return Err("Those lines come earlier in the same entry or section too: give more of them, so they are found once".into());
    }
    let conflict = Conflict { block: place.block.to_owned(), base: kept.to_owned(), kept: kept.to_owned(), other };
    Ok(Proposed { post: place.marker[..line(place.marker)].to_owned(), from, to, conflict })
}

impl std::fmt::Debug for ThreadScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThreadScope").field("block", &self.block).finish_non_exhaustive()
    }
}

impl Checked for EditCall {
    fn label(&self) -> String {
        "suggested an edit".into()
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
        let result = proposal(&day, &self.thread.block, &self.old, &self.new).and_then(|edit| self.thread.record_edit(edit));
        Ok(result.map(|()| Value::String(format!("Suggested. It shows on my text as a diff for me to approve or reject; nothing changes until I approve. {QUIET}"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    const DAY: &str = "<!-- section weekly plugin=weekly-todo -->\n## This week\n- [ ] taxes\n- [ ] call the bank\n\n<!-- section market plugin=stocks -->\n## Market\nNVDA up 3%.\n\n<!-- section notes -->\n## Notes\nBuy milk.\n\n<!-- entry 09:00 -->\nFirst line of mine.\nA rambling second line, which goes on.\n<!-- reply 09:05 by a1 -->\nThe agent's words.\n<!-- reply 09:06 -->\n// tighten the second line\n\n<!-- entry 10:00 -->\nAnother entry.\nFirst line of mine.\n\n<!-- entry 11:00 by a1 \"Iris\" -->\nIris posted this.\n";
    const THREAD: &str = "<!-- entry 09:00 -->";

    fn edit(old: &str, new: &str) -> Result<Proposed, String> {
        proposal(DAY, THREAD, old, new)
    }

    fn scope() -> ThreadScope {
        ThreadScope::new(&DayLog::parse(DAY).entries[0])
    }

    #[test]
    fn a_change_to_my_text_covers_whole_lines() {
        let c = edit("rambling second line, which goes on", "short second line").unwrap().conflict;
        assert_eq!((c.block.as_str(), c.kept.as_str(), c.other.as_str()), (THREAD, "A rambling second line, which goes on.\n", "A short second line.\n"));
        assert_eq!(c.base, c.kept);
        // Lines already proposed for can't be proposed again.
        let thread = scope();
        thread.record_edit(edit("rambling", "short").unwrap()).unwrap();
        assert!(thread.record_edit(edit("which goes on.", "x").unwrap()).unwrap_err().contains("already suggested"));
        thread.record_edit(edit("First line of mine.", "Line one").unwrap()).unwrap();
        assert_eq!(thread.proposed().len(), 2);
    }

    #[test]
    fn my_text_anywhere_on_today_is_in_reach() {
        // Another entry, and my sections: the weekly todo, and one with no tool.
        let other = edit("Another entry.", "Another one.").unwrap().conflict;
        assert_eq!((other.block.as_str(), other.kept.as_str()), ("<!-- entry 10:00 -->", "Another entry.\n"));
        let todo = edit("- [ ] taxes", "- [x] taxes").unwrap().conflict;
        assert_eq!((todo.block.as_str(), todo.kept.as_str(), todo.other.as_str()), ("<!-- section weekly plugin=weekly-todo -->", "- [ ] taxes\n", "- [x] taxes\n"));
        assert_eq!(merge::locate(DAY, &todo.block, &todo.kept), DAY.find("- [ ] taxes"));
        let added = edit("- [ ] call the bank", "- [ ] call the bank\n- [ ] call mom").unwrap().conflict;
        assert_eq!(added.other, "- [ ] call the bank\n- [ ] call mom\n");
        assert_eq!(edit("Buy milk.", "Buy oat milk.").unwrap().conflict.block, "<!-- section notes -->");
        // Text in the thread asked in wins over the same text elsewhere.
        let mine = edit("First line of mine.", "Line one.").unwrap().conflict;
        assert_eq!((mine.block.as_str(), mine.kept.as_str()), (THREAD, "First line of mine.\n"));
    }

    #[test]
    fn not_the_agents_text_nor_a_tools() {
        let refused = |old: &str, new: &str| edit(old, new).err().unwrap_or_default();
        assert!(refused("The agent's words", "x").contains("isn't my text"));
        assert!(refused("Iris posted", "x").contains("isn't my text"));
        assert!(refused("NVDA up", "x").contains("its tool"));
        assert!(refused("Nowhere at all", "x").contains("isn't on today"));
        assert!(refused("line", "x").contains("more than once"));
        assert!(refused("First line of mine.", "First line of mine.").contains("the same"));
    }

    #[test]
    fn the_call_is_checked_before_it_runs() {
        let mut in_thread = bounds(&["edit-text"]);
        in_thread.thread = Some(Arc::new(scope()));
        let refused = |input: Value| checked(&input, &in_thread).err().unwrap_or_default();
        assert!(!refused(json!({ "old": " ", "new": "x" })).is_empty());
        assert!(refused(json!({ "old": "First line", "new": "<!-- entry 11:00 -->\nsplit" })).contains("markers"));
        assert!(checked(&json!({ "old": "First line", "new": "x", "path": "../x" }), &in_thread).is_err());
        assert!(checked(&json!({ "old": "First line", "new": "x" }), &in_thread).is_ok());
        // Outside a thread (an agent section), the tool doesn't work.
        assert!(checked(&json!({ "old": "First line", "new": "x" }), &bounds(&["edit-text"])).err().unwrap().contains("only in a thread"));
    }
}
