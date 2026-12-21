//! The notes guide's tools (docs/epics/done/topics.md, TOP-8; the agent doing
//! what I can do, docs/epics/done/agent-workflows.md, WF-2): the agent knows my
//! notes, the documents in `notes/` (core `notes.rs`, how they work
//! `docs/areas/notes.md`), and changes them as I would on their pages.
//!
//! Each tool asks for an outcome and keeps the note coherent itself: its
//! New, its links and merged texts stay in step whatever it did. Each
//! lands as the page does: what lands at once there lands at once here,
//! with the same Undo; a change to a document waits for me as suggestions.
//! The tools that need the agent's own model (a merge, a take-out, a drafted change, a move) hand the scope a `NoteAct`
//! (`Checked::on_agent`), run with the agent (`act`). Every write keeps
//! what puts it back (`Checked::undo`, `undo.rs`).
//!
//! A note is found by its name or its title (WF-2: renamed by a title,
//! its file keeping its name). Deleting one is mine alone: the agent
//! archives it, and an archived note is deleted on its page.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, Mutex},
};

use serde_json::{Map, Value, json};
use todayd_core::{daylinks, daylog, indexes, template, notes};

use super::{
    AgentCall, Bounds, Checked, Lands, ThreadScope, Tool, fields, object, text,
    undo::{Undo, change},
};
use crate::{
    agent::Agent,
    server::PodJournal,
};

/// The most of a document `read_note` gives.
const MAX_DOCUMENT: usize = 40_000;

pub struct ListNotes;
pub struct ReadNote;
pub struct SetNote;
pub struct AddToNote;
pub struct RemoveFromNote;
pub struct MergeNote;
pub struct EditNote;
pub struct MoveContent;

/// A note's `note` input, for the schemas.
fn note_input() -> Value {
    json!({ "type": "string", "description": "The note's name or title, as list_notes gives it." })
}

/// The `key` field as a note's name or title, not checked against the
/// notes yet (`find` does, when the call runs).
fn note_name(fields: &Map<String, Value>, key: &str, tool: &str) -> Result<String, String> {
    let name = text(fields, key).map(notes::one_line).filter(|n| !n.is_empty()).ok_or_else(|| format!("{tool} takes the note's name, as list_notes gives it"))?;
    if name.chars().count() > notes::MAX_TITLE {
        return Err(format!("{name} isn't a note's name"));
    }
    Ok(name)
}

/// A log's link from the model (`2026-11-08.md#12:40`, or with `../`),
/// as a note lists it.
fn log_link(fields: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    let Some(link) = text(fields, key).map(str::trim).filter(|l| !l.is_empty()) else { return Ok(None) };
    let link = link.trim_start_matches("../");
    match daylinks::parse(link) {
        Some(found) if found.anchor.is_some() => Ok(Some(link.to_owned())),
        _ => Err(format!("{link} isn't a link to a log, as 2026-11-08.md#12:40")),
    }
}

/// A note as `list_notes` gives it.
struct Info {
    name: String,
    title: String,
    /// What it holds (TC-1).
    summary: String,
    archived: bool,
    new: usize,
}

fn all(journal: &PodJournal) -> io::Result<Vec<Info>> {
    let all = journal.journal.notes().map_err(|e| io::Error::other(e.message))?;
    Ok(all.into_iter().map(|t| Info { name: t.name, title: t.title, summary: t.summary, archived: t.status == notes::Status::Archived, new: t.new }).collect())
}

/// The note `asked` by its name or title (its case as the model wrote it
/// may differ): its name and file, or why not, in words for the model.
fn find(journal: &PodJournal, asked: &str) -> io::Result<Result<(String, String), String>> {
    let all = all(journal)?;
    let tests: [fn(&Info, &str) -> bool; 4] = [|t, a| t.name == a, |t, a| t.title == a, |t, a| t.name.eq_ignore_ascii_case(a), |t, a| t.title.eq_ignore_ascii_case(a)];
    let Some(found) = tests.iter().find_map(|is| all.iter().find(|t| is(t, asked))) else {
        return Ok(Err(match all.is_empty() {
            true => "There are no notes yet".into(),
            false => format!("There is no note called {asked}: the notes are {}", all.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(", ")),
        }));
    };
    Ok(match journal.store.read(&notes::path(&found.name))? {
        Some((bytes, _)) => Ok((found.name.clone(), String::from_utf8_lossy(&bytes).into_owned())),
        None => Err(format!("There is no note called {asked}")),
    })
}

/// How a note is named to the model: its title, and its file's name when
/// they differ.
fn named(name: &str, text: &str) -> String {
    let meta = notes::meta(text);
    match notes::title_of(name, &meta) {
        title if title == name => name.to_owned(),
        title => format!("{title} (file: {name})"),
    }
}

/// Note `name`'s page as a link the app opens (`notes/<name>.md`, the
/// name's spaces and brackets escaped), titled as I know it.
pub(crate) fn page_link(name: &str, text: &str) -> String {
    let title = notes::title_of(name, &notes::meta(text)).to_owned();
    let mut href = String::new();
    for c in name.chars() {
        match c {
            ' ' => href.push_str("%20"),
            '(' => href.push_str("%28"),
            ')' => href.push_str("%29"),
            '%' => href.push_str("%25"),
            c => href.push(c),
        }
    }
    format!("[{}](notes/{href}.md)", title.replace(['[', ']'], ""))
}

/// What a note tool's result ends with when it changed note `name`: its
/// page's link, for the reply (the developer's finding, 2026-11-09: a
/// change drafted into another note was named in plain words, and I had
/// to find its page to approve it).
pub(super) fn see(name: &str, text: &str) -> String {
    format!(" Put its page's link in your reply, as is: {}.", page_link(name, text))
}

/// Why note `name` (its file's `text`) isn't settled, if it isn't: logs
/// waiting in New (left out or updates too), changes of the agent's waiting
/// for my approval, or a move out of it not settled yet. Its content and
/// its title and summary change only
/// on a settled note: the developer, 2026-11-09, "pending merges create
/// not only complex implementation but also confusion" (the agent-workflows
/// epic). A log comes in or goes out of New, and New merges, at any time.
pub(crate) fn unsettled(journal: &PodJournal, name: &str, text: &str) -> Option<String> {
    let new = notes::new_count(text);
    let waiting: usize = todayd_core::merge::pending(journal.journal.root(), &notes::path(name)).map(|p| p.iter().filter(|(_, c)| c.by.is_some()).map(|(_, c)| c.conflicts.len()).sum()).unwrap_or(0);
    let moving = journal.data_dir().join("notes").join(name).join("moves.json").exists();
    let mut why = Vec::new();
    if new > 0 {
        why.push(format!("{new} {} waiting in New (merge_note merges them; remove_from_note takes one out)", if new == 1 { "log" } else { "logs" }));
    }
    if waiting > 0 {
        why.push(format!("{waiting} {} waiting for my approval on its page", if waiting == 1 { "change" } else { "changes" }));
    } else if moving {
        why.push("a move out of it not settled yet".into());
    }
    // A plan's step waiting there is managed from its own thread, or the
    // workflows' view: said, with the link (WF-8).
    let plan = (waiting > 0 || moving).then(|| crate::agent::workflows::waiting_on(journal, name)).flatten().map(|w| format!(" They are a step of the plan \"{}\", in {}: give me the link to manage it, {}.", w.title, crate::agent::workflows::where_is(journal, &w), crate::agent::workflows::MANAGE)).unwrap_or_default();
    (!why.is_empty()).then(|| format!("{} has {}. Its content, title and summary change only once it's settled: do that first, then this.{plan}", named(name, text), why.join(", and ")))
}

/// A write's undo, kept once it has run.
#[derive(Debug, Default)]
pub struct Kept(Mutex<Option<Undo>>);

impl Kept {
    pub(super) fn set(&self, undo: Undo) {
        *self.0.lock().unwrap() = Some(undo);
    }

    pub(super) fn get(&self) -> Option<Undo> {
        self.0.lock().unwrap().clone()
    }
}

fn acted(thread: &Option<Arc<ThreadScope>>) {
    if let Some(thread) = thread {
        thread.mark_acted();
    }
}

// ---- Reading -------------------------------------------------------------

#[derive(Debug)]
pub struct ListCall {
    /// The index whose notes are listed; none: every note.
    index: Option<String>,
}

#[derive(Debug)]
pub struct ReadCall {
    name: String,
    /// The comments under the note, whole, in place of the note.
    comments: bool,
}

impl Tool for ListNotes {
    fn name(&self) -> &'static str {
        "list_notes"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "My notes: each one's title (and its file's name, when they differ), its summary (what the note is for), how many logs its document links and how many notes and days link to it, when it last changed, whether it is archived, and how many logs are proposed in its New. With `index`, only the notes filed in that index and in the indexes under it; without, every note, after a line naming the indexes and how many notes each holds. When I name a group of notes or a subject an index covers, list that index, not everything. Find here the notes a question bears on, then open only those with read_note."
    }

    fn input(&self) -> Value {
        object(json!({ "index": { "type": "string", "description": "An index's title, as this list or list_indexes gives it: only the notes filed there, and in the indexes under it. Left out: every note." } }), &[])
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["index"], self.name())?;
        Ok(Box::new(ListCall { index: text(fields, "index").map(notes::one_line).filter(|i| !i.is_empty()) }))
    }
}

impl Tool for ReadNote {
    fn name(&self) -> &'static str {
        "read_note"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads one of my notes: its title and summary; the logs proposed in its New (<proposed>: put there by me or matched by you, not yet in the document, so not what the note says); its document, whose points link to the logs they came from; its Sources (<sources>: every log, day, note and web page the document links); and what links to it (<linked_from>: my notes and days). With `comments` true, the thread of comments under the note instead, every post whole with its time and who wrote it: for when the outline you were given of its earlier posts isn't enough."
    }

    fn input(&self) -> Value {
        object(json!({ "note": note_input(), "comments": { "type": "boolean", "description": "True to read the comments under the note, whole, instead of the note." } }), &["note"])
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "comments"], self.name())?;
        Ok(Box::new(ReadCall { name: note_name(fields, "note", self.name())?, comments: fields.get("comments").and_then(Value::as_bool).unwrap_or(false) }))
    }
}

impl Checked for ListCall {
    fn label(&self) -> String {
        match &self.index {
            Some(index) => format!("read my notes in {index}"),
            None => "read my notes".into(),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let all = all(journal)?;
        if all.is_empty() {
            return Ok("There are no notes yet.".into());
        }
        let (items, pane) = super::indexes::items(journal)?;
        let rows: BTreeMap<&str, &Vec<String>> = pane.indexes.iter().map(|i| (i.name.as_str(), &i.rows)).collect();
        let is_note = |name: &str| all.iter().any(|t| t.name == name);
        let mut out = String::new();
        let within = match self.index.as_deref().filter(|i| !i.eq_ignore_ascii_case("top")) {
            Some(asked) => {
                let Some(index) = super::indexes::find_index(&items, asked) else {
                    let titles: Vec<&str> = pane.indexes.iter().filter(|i| i.name != indexes::TOP).map(|i| i.title.as_str()).collect();
                    return Ok(match titles.is_empty() {
                        true => format!("There is no index called {asked}: there are no indexes. Leave `index` out for every note"),
                        false => format!("There is no index called {asked}: the indexes are {}", titles.join(", ")),
                    });
                };
                let under = under(&index.name, &rows);
                if !under.iter().any(|name| is_note(name)) {
                    return Ok(format!("There are no notes in {}.", index.title));
                }
                Some(under)
            }
            None => {
                // The groups there are, so the next list can be one of them.
                let groups: Vec<String> = pane.indexes.iter().filter(|i| i.name != indexes::TOP).map(|i| format!("{} ({})", i.title, under(&i.name, &rows).iter().filter(|name| is_note(name)).count())).collect();
                if !groups.is_empty() {
                    out.push_str(&format!("Indexes, each with how many notes it holds (pass one as `index` for only its notes): {}\n\n", groups.join(", ")));
                }
                None
            }
        };
        for t in all.iter().filter(|t| within.as_ref().is_none_or(|under| under.contains(&t.name))) {
            let status = if t.archived { ", archived" } else { "" };
            let new = match t.new {
                0 => String::new(),
                1 => ", 1 log proposed in New".into(),
                n => format!(", {n} logs proposed in New"),
            };
            let file = if t.title == t.name { String::new() } else { format!(" (file: {})", t.name) };
            let links = journal.journal.links(|l| l.of_note(&t.name));
            out.push_str(&index_entry(t, &file, status, &new, &links, changed(journal, &t.name)));
        }
        Ok(out)
    }
}

/// Every file reached from index `from` by its rows and those of the
/// indexes under it, each once: a loop is walked once.
fn under(from: &str, rows: &BTreeMap<&str, &Vec<String>>) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut todo = vec![from];
    while let Some(name) = todo.pop() {
        for row in rows.get(name).into_iter().flat_map(|r| r.iter()) {
            if reached.insert(row.clone()) {
                todo.push(row);
            }
        }
    }
    reached
}

/// When note `name`'s file last changed, as a date (`2026-11-09`).
fn changed(journal: &PodJournal, name: &str) -> Option<String> {
    let at = std::fs::metadata(journal.journal.root().join(notes::path(name))).and_then(|m| m.modified()).ok()?;
    Some(chrono::DateTime::<chrono::Local>::from(at).format("%Y-%m-%d").to_string())
}

/// Note `t`'s line in the list (TC-6): its title and what it is, its
/// summary, the logs it links and what links it (the link index, epic
/// links), and its last change. Until 2026-11-30 its table of
/// contents came under it: of the 48,000 characters My Journal's 188
/// notes listed in, 30,600 were headings, most of them the project
/// docs', read by a job that wanted one note to teach from. A note's
/// headings are read with the note.
fn index_entry(t: &Info, file: &str, status: &str, new: &str, links: &todayd_core::links::NoteLinks, changed: Option<String>) -> String {
    let logs = links.logs();
    let mut facts = Vec::new();
    if logs > 0 {
        facts.push(format!("{logs} {}", if logs == 1 { "log" } else { "logs" }));
    }
    if !links.linked_from.is_empty() {
        facts.push(format!("linked from {}", links.linked_from.len()));
    }
    if let Some(day) = changed {
        facts.push(format!("changed {day}"));
    }
    let facts = if facts.is_empty() { String::new() } else { format!(" ({})", facts.join(", ")) };
    let summary = if t.summary.is_empty() { " (no summary yet)".into() } else { format!(" {}", t.summary) };
    format!("- {}{file}{status}{new}{facts}:{summary}\n", t.title)
}

/// The comments under note `name`, whole: each post's time, who wrote it
/// (`me`, or `by <id>` as its marker has it) and its text. Of a thread
/// longer than `MAX_DOCUMENT`, the latest posts that fit.
fn comments(journal: &PodJournal, name: &str) -> io::Result<String> {
    let Some((bytes, _)) = journal.store.read(&notes::threads_path(name))? else { return Ok(format!("{name} has no comments.")) };
    let text = String::from_utf8_lossy(&bytes);
    let log = todayd_core::daylog::DayLog::parse(&text);
    let mut posts: Vec<String> = Vec::new();
    for entry in &log.entries {
        let all = std::iter::once((entry.created.as_str(), entry.rest.as_str(), entry.body.as_str())).chain(entry.replies.iter().map(|r| (r.created.as_str(), r.rest.as_str(), r.body.as_str())));
        for (created, rest, body) in all {
            if body.trim().is_empty() {
                continue;
            }
            let who = todayd_core::requests::author(rest).map_or("me".to_owned(), |id| format!("by {id}"));
            posts.push(format!("{created} {who}:\n{}\n", body.trim()));
        }
    }
    if posts.is_empty() {
        return Ok(format!("{name} has no comments."));
    }
    let mut kept = 0;
    let mut size = 0;
    for post in posts.iter().rev() {
        size += post.len() + 1;
        if size > MAX_DOCUMENT && kept > 0 {
            break;
        }
        kept += 1;
    }
    let left = posts.len() - kept;
    let note = if left > 0 { format!("({left} earlier ones are left out)\n\n") } else { String::new() };
    Ok(format!("<comments note=\"{}\">\n{note}{}</comments>", name.replace('"', "'"), posts[left..].join("\n")))
}

impl Checked for ReadCall {
    fn label(&self) -> String {
        format!("read {}", self.name)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (name, text) = match find(journal, &self.name)? {
            Ok(found) => found,
            Err(why) => return Ok(why),
        };
        if self.comments {
            return comments(journal, &name);
        }
        let meta = notes::meta(&text);
        let attr = |v: &str| v.replace('"', "'");
        let mut out = format!(
            "<note title=\"{}\" file=\"{}\" status=\"{}\">\n<summary>{}</summary>\n",
            attr(notes::title_of(&name, &meta)),
            attr(&name),
            if meta.status == notes::Status::Archived { "archived" } else { "active" },
            meta.summary,
        );
        // New's rows are proposals (epic links): logs put there by me or
        // matched by you, not yet in the document, so not its links.
        out.push_str(&notes::proposed_tagged(&text));
        // Its links are from notes/: from a day, they're the day's own.
        // Its summary is given above, apart (TC-8).
        let mut doc = notes::content_of(&text).replace("](../", "](");
        if doc.len() > MAX_DOCUMENT {
            let mut end = MAX_DOCUMENT;
            while !doc.is_char_boundary(end) {
                end -= 1;
            }
            doc.truncate(end);
            doc.push_str("\n(the rest is left out)");
        }
        let doc = doc.trim();
        out.push_str(&format!("<document>\n{}\n</document>\n", if doc.is_empty() { "(empty: nothing merged yet)" } else { doc }));
        // What its text links and what links it, from the link index (epic links).
        out.push_str(&journal.journal.links(|l| l.of_note(&name)).tagged());
        out.push_str("</note>");
        Ok(out)
    }
}

// ---- Making one, and its fields -----------------------------------------

#[derive(Debug)]
pub struct SetCall {
    name: String,
    /// The fields to set, as the front matter has them: `None` takes one out.
    set: Vec<(&'static str, Option<String>)>,
    thread: Option<Arc<ThreadScope>>,
    kept: Kept,
}

impl Tool for SetNote {
    fn name(&self) -> &'static str {
        "set_note"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Changes one of my notes' settings, as I would in its header: `title` renames it (its file keeps its name), `summary` rewrites the line saying what the note is for, the kind of log that belongs in it (only when I ask; set this way it is mine, kept as written), `color` its colour, `archived` true archives it (no more logs come in; it can be put back). Give only what changes. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "note": note_input(),
                "title": { "type": "string", "description": "Its new title, at most 60 characters; empty shows its file's name again." },
                "summary": { "type": "string", "description": "What the note is for, the kind of log that belongs in it, not what it holds now, one or two short sentences in its document's language: at most 240 characters, a Korean, Chinese or Japanese one counting two." },
                "color": { "type": "string", "enum": template::COLORS },
                "archived": { "type": "boolean" },
            }),
            &["note"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "title", "summary", "color", "archived"], self.name())?;
        let name = note_name(fields, "note", self.name())?;
        let mut set = Vec::new();
        if let Some(title) = text(fields, "title").map(notes::one_line) {
            if title.chars().count() > notes::MAX_TITLE {
                return Err(format!("title is at most {} characters", notes::MAX_TITLE));
            }
            set.push(("title", (!title.is_empty()).then_some(title)));
        }
        if let Some(summary) = text(fields, "summary").map(notes::one_line) {
            // The one rule for a summary's length (`notes::check_summary`): too long goes back to you to shorten.
            let summary = notes::check_summary(&summary)?;
            if summary.is_empty() {
                return Err("summary is one or two short sentences: give one".into());
            }
            set.push(("summary", Some(summary)));
        }
        if let Some(color) = text(fields, "color") {
            if !template::COLORS.contains(&color) {
                return Err(format!("color is one of {}", template::COLORS.join(", ")));
            }
            set.push(("color", Some(color.to_owned())));
        }
        if let Some(archived) = fields.get("archived").and_then(Value::as_bool) {
            set.push(("status", Some(if archived { "archived" } else { "active" }.to_owned())));
        }
        if set.is_empty() {
            return Err("set_note takes what to change: title, summary, color or archived".into());
        }
        Ok(Box::new(SetCall { name, set, thread: bounds.thread.clone(), kept: Kept::default() }))
    }
}

/// Front matter field `key` of `text` as it is written, if there.
fn field(text: &str, key: &str) -> Option<String> {
    notes::split(text).0.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"').to_owned()))
}

impl Checked for SetCall {
    fn label(&self) -> String {
        format!("changed {}", self.name)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (name, text) = match find(journal, &self.name)? {
            Ok(found) => found,
            Err(why) => return Ok(why),
        };
        if self.set.iter().any(|(key, _)| matches!(*key, "title" | "summary"))
            && let Some(why) = unsettled(journal, &name, &text)
        {
            return Ok(why);
        }
        let was: Vec<(String, Option<String>)> = self.set.iter().map(|(key, _)| (key.to_string(), field(&text, key))).collect();
        let done = change(journal, &name, |text| {
            let mut text = text.to_owned();
            for (key, value) in &self.set {
                text = match value {
                    // An old description and format go with it (TC-1).
                    Some(value) if *key == "summary" => notes::with_summary(&text, value).ok()?,
                    Some(value) => notes::with_field(&text, key, value),
                    None => notes::without_field(&text, key),
                };
            }
            Some(text)
        });
        if let Err(why) = done {
            return Ok(why);
        }
        self.kept.set(Undo::Fields { note: name.clone(), was });
        acted(&self.thread);
        let what: Vec<&str> = self.set.iter().map(|(k, _)| *k).collect();
        let mut out = format!("Changed {}'s {}.", named(&name, &text), what.join(", "));
        if self.set.iter().any(|(k, v)| *k == "status" && v.as_deref() == Some("archived")) {
            out.push_str(" Archived: no more logs come in; it can be unarchived, and only I can delete it, on its page.");
            // What a deletion would break (LINK-9): its links stay, but I should know.
            if let Some(linked) = journal.journal.links(|l| l.of_note(&name)).linked_from_words() {
                out.push_str(&format!(" {linked}: tell me so."));
            }
        }
        Ok(out)
    }

    fn item(&self) -> Option<String> {
        Some(notes::path(&self.name))
    }

    fn undo(&self) -> Option<Undo> {
        self.kept.get()
    }
}

// ---- Logs in and out -----------------------------------------------------

#[derive(Debug)]
pub struct AddCall {
    thread: Option<Arc<ThreadScope>>,
    name: String,
    /// The log's target, `2026-11-07.md#13:52`, and its words when known
    /// (the thread asked in); else read from its day.
    target: String,
    label: Option<String>,
    /// How the agent would fold it in, for the log's card.
    plan: Option<String>,
    kept: Kept,
}

impl Tool for AddToNote {
    fn name(&self) -> &'static str {
        "add_to_note"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Puts a log into one of my notes' New, where it waits to be merged into the document: the thread I asked in (\"add this to Kotor\"), or the log at `log` (its link, 2026-11-07.md#13:52). `plan` says how you would fold it into the document: its card shows it (\"would …\") for me to correct before I merge, and the merge follows it. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "note": note_input(),
                "log": { "type": "string", "description": "The log's link; leave it out for the thread I asked in." },
                "plan": { "type": "string", "description": "One line, at most 120 characters, in the log's language, reading on from \"I would\": what you'd take from the log, where it goes (a heading the note has, a new one, or the list the note is) and as what (a new item, a line, a change to a point already there). Name the log's own things, not \"the log\": \"add Katsuya in Seongsu as a new item under Tonkatsu\". Plan no further than what you know of the note's document." },
            }),
            &["note", "plan"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "log", "plan"], self.name())?;
        let name = note_name(fields, "note", self.name())?;
        let (target, label) = match log_link(fields, "log")? {
            Some(target) => (target, None),
            None => {
                let thread = bounds.thread.as_ref().ok_or("add_to_note takes the log's link outside a thread")?;
                let (_, target, label) = thread_link(thread, bounds)?;
                (target, Some(label))
            }
        };
        // Asked for, not insisted on: a log added without one still goes in, its card with no line.
        let plan = text(fields, "plan").map(str::to_owned);
        Ok(Box::new(AddCall { thread: bounds.thread.clone(), name, target, label, plan, kept: Kept::default() }))
    }
}

impl Checked for AddCall {
    fn label(&self) -> String {
        format!("added a log to {}", self.name)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (name, text) = match find(journal, &self.name)? {
            Ok(found) => found,
            Err(why) => return Ok(why),
        };
        let label = match &self.label {
            Some(label) => label.clone(),
            None => match crate::agent::notes::log_label(journal, &self.target)? {
                Some(label) => label,
                None => return Ok(format!("There is no log at {}", self.target)),
            },
        };
        if crate::agent::notes::add_new(journal, &name, &label, &self.target)? {
            crate::agent::notes::note_routed(journal, self.target.get(..10).unwrap_or_default(), &self.target, &name)?;
            // As the router's: the card's line (the developer, 2026-11-24: a log I asked the agent to add had none).
            if let Some(plan) = &self.plan {
                crate::agent::notes::note_plan(journal, &name, &self.target, plan)?;
            }
            acted(&self.thread);
            self.kept.set(Undo::OutOfNew { note: name.clone(), log: self.target.clone() });
            return Ok(format!("Added it to {}'s New: it goes into the document when I merge it (Merge on its card on the note's page).{}", named(&name, &text), see(&name, &text)));
        }
        Ok(already(&named(&name, &text), &text, &self.target, "That log"))
    }

    fn item(&self) -> Option<String> {
        Some(notes::path(&self.name))
    }

    fn undo(&self) -> Option<Undo> {
        self.kept.get()
    }
}

/// The thread asked in, on today: its date, its target and its words for
/// a note's New.
pub(super) fn thread_link(thread: &ThreadScope, bounds: &Bounds) -> Result<(String, String, String), String> {
    if bounds.note.is_some() {
        return Err("A thread under a note isn't a log: give the log's link (`log`)".into());
    }
    let (created, _, _) = daylog::marker_fields(&thread.block).ok_or("The thread asked in has no marker I can read")?;
    let date = bounds.today.format("%Y-%m-%d").to_string();
    let target = daylinks::entry_target(&date, created);
    let label = crate::agent::notes::label(thread.first_post()).unwrap_or_else(|| target.clone());
    Ok((date, target, label))
}

/// Adds the thread to note `name`'s New, noting it for the router: what
/// to tell the model.
pub(super) fn add(journal: &PodJournal, thread: &ThreadScope, name: &str, date: &str, target: &str, label: &str) -> io::Result<String> {
    if crate::agent::notes::add_new(journal, name, label, target)? {
        crate::agent::notes::note_routed(journal, date, target, name)?;
        thread.mark_acted();
        return Ok(format!("Added this thread to {name}'s New: it goes into the document when I merge it (Merge on its card on the note's page)."));
    }
    let text = journal.store.read(&notes::path(name))?.map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    Ok(already(name, &text, target, "This thread"))
}

/// Why a log wasn't added to note `named` (its file `text`): its document
/// links it, or it waits in its New, a proposal left the one row it was
/// (epic links, LINK-4).
fn already(named: &str, text: &str, target: &str, what: &str) -> String {
    if notes::cited(text).iter().any(|t| t == target) {
        format!("{what} is in {named}'s document already, linked there. If its thread has grown since, I get the new part as an update from →N on it.")
    } else {
        format!("{what} is proposed in {named}'s New already: it goes into the document when I merge it.")
    }
}

impl Tool for RemoveFromNote {
    fn name(&self) -> &'static str {
        "remove_from_note"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Takes a log out of one of my notes, by its link: out of New if it waits there (`dismiss` true: for good, never routed there again; false: the router may put it in again), or, if its document links it, its points and links out of the document (your model rewrites the document; it lands with Undo on the note's page). Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "note": note_input(),
                "log": { "type": "string", "description": "The log's link, as the note lists it: 2026-11-07.md#13:52." },
                "dismiss": { "type": "boolean", "description": "true (the default): it doesn't belong, never routed there again." },
            }),
            &["note", "log"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "log", "dismiss"], self.name())?;
        let name = note_name(fields, "note", self.name())?;
        let target = log_link(fields, "log")?.ok_or("remove_from_note takes the log's link")?;
        let dismiss = fields.get("dismiss").and_then(Value::as_bool).unwrap_or(true);
        Ok(act_call(NoteAct::Remove { name: name.clone(), target, dismiss, thread: bounds.thread.clone() }, format!("took a log out of {name}"), &name))
    }
}

/// Takes the log at `target` out of note `name`'s New, when it waits there:
/// what to tell the model and its undo, or `None` when it isn't in New.
fn out_of_new(journal: &PodJournal, name: &str, text: &str, target: &str, dismiss: bool) -> Result<Option<(String, Undo)>, String> {
    let Some(log) = notes::new_items(text).into_iter().find(|l| l.target == target) else { return Ok(None) };
    change(journal, name, |t| notes::without_new(t, target))?;
    let noted = match dismiss {
        true => crate::agent::notes::note_routed(journal, target.get(..10).unwrap_or_default(), target, name),
        false => crate::agent::notes::forget_routed(journal, target, name),
    };
    noted.map_err(|e| e.to_string())?;
    let said = format!("Took it out of {}'s New{}.", named(name, text), if dismiss { ", for good" } else { "" });
    Ok(Some((said, Undo::IntoNew { note: name.to_owned(), label: log.label, log: target.to_owned() })))
}

// ---- What the agent's model does ------------------------------------------

/// A call run with the agent (`on_agent`), once.
#[derive(Debug)]
pub struct ActCall {
    act: Mutex<Option<NoteAct>>,
    label: String,
    item: String,
}

impl Checked for ActCall {
    fn label(&self) -> String {
        self.label.clone()
    }

    fn run(&self, _: &PodJournal) -> io::Result<String> {
        Ok("That needs your own model: it can't be done from here.".into())
    }

    fn on_agent(&self) -> Option<AgentCall> {
        self.act.lock().unwrap().take().map(AgentCall::Note)
    }

    fn item(&self) -> Option<String> {
        Some(self.item.clone())
    }
}

fn act_call(act: NoteAct, label: String, name: &str) -> Box<dyn Checked> {
    Box::new(ActCall { act: Mutex::new(Some(act)), label, item: notes::path(name) })
}

/// A note tool's call run with the agent (`act`): those that need its own
/// model, and `remove_from_note`, which does when the log was merged.
#[derive(Debug)]
pub enum NoteAct {
    Merge { name: String, note: String, thread: Option<Arc<ThreadScope>> },
    Remove { name: String, target: String, dismiss: bool, thread: Option<Arc<ThreadScope>> },
    /// `asked`: the thread asked in, as the note's changes keep it (`agent::changes`): its file's key, its entry's creation time and its first words.
    Edit { name: String, change: String, thread: Option<Arc<ThreadScope>>, asked: Option<(String, String, String)> },
    Move { from: String, to: String, what: String, thread: Option<Arc<ThreadScope>> },
}

impl Tool for MergeNote {
    fn name(&self) -> &'static str {
        "merge_note"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Merges the logs waiting in one of my notes' New into its document, as Merge on its page does: your model writes them in, in the shape the document has, each point linked to its log, and its summary with them. `how` says how this merge should go, this once, in my words (\"one line per restaurant\"): never content to add, which goes through edit_note for my approval. The merge's model reads the logs whole but not our conversation: when a log is a thread on more than this note (one thread put into two notes), the note names the part that belongs here (\"only the networking half: SNI passthrough, IPv6, tunnels, SSH; the attestation part is in another note\"). Lands at once, with Undo on the note's page."
    }

    fn input(&self) -> Value {
        object(json!({ "note": note_input(), "how": { "type": "string", "description": "How this merge should go, in my words, and which part of a thread belongs in this note when not all of it does; optional, one line, at most 1,000 characters." } }), &["note"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "how"], self.name())?;
        let name = note_name(fields, "note", self.name())?;
        let note = text(fields, "how").unwrap_or_default().trim().to_owned();
        Ok(act_call(NoteAct::Merge { name: name.clone(), note, thread: bounds.thread.clone() }, format!("merging {name}"), &name))
    }
}

impl Tool for EditNote {
    fn name(&self) -> &'static str {
        "edit_note"
    }

    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Changes one of my notes' document as I ask: add, reword, move or delete a point or a whole section, put in what you just looked up, or lay the whole document out anew (a checklist, a plan by day). Your model drafts it from `change`; the changes wait on the note's page as suggestions I approve or reject, one by one (an empty document takes it whole). In your reply, say they're there to confirm."
    }

    fn input(&self) -> Value {
        object(json!({ "note": note_input(), "change": { "type": "string", "description": "The change as I asked for it, written out in full: the model that drafts it sees only the document and these words, so what you looked up or we worked out goes in here, with its figures and the pages' addresses." } }), &["note", "change"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["note", "change"], self.name())?;
        let name = note_name(fields, "note", self.name())?;
        let change = text(fields, "change").map(str::trim).filter(|c| !c.is_empty()).ok_or("edit_note takes the change, in my words")?.to_owned();
        // Where it is asked: under a note, or in a thread of today.
        let asked = bounds.thread.as_ref().and_then(|thread| {
            let (created, _, _) = daylog::marker_fields(&thread.block)?;
            let key = match &bounds.note {
                Some(note) => notes::threads_key(note),
                None => bounds.today.format("%Y-%m-%d").to_string(),
            };
            Some((key, created.to_owned(), crate::agent::notes::label(thread.first_post()).unwrap_or_default()))
        });
        Ok(act_call(NoteAct::Edit { name: name.clone(), change, thread: bounds.thread.clone(), asked }, format!("drafting a change to {name}"), &name))
    }
}

impl Tool for MoveContent {
    fn name(&self) -> &'static str {
        "move_content"
    }

    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Moves what is about something (`what`, in my words: \"the feature ideas\", \"Ostia\") from one of my notes' document to another's, item by item, word for word with their links. Both notes must be settled (nothing in New, nothing waiting for my approval): merge first. Into an empty document they land at once; into one with text, as suggestions there. Their removal from the first note waits for me as suggestions on its page; a removal I reject leaves that section in both notes. Make the other note first if there's none (create_note, search_earlier false)."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "from": note_input(),
                "to": note_input(),
                "what": { "type": "string", "description": "What to move, in my words." },
            }),
            &["from", "to", "what"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["from", "to", "what"], self.name())?;
        let from = note_name(fields, "from", self.name())?;
        let to = note_name(fields, "to", self.name())?;
        let what = text(fields, "what").map(str::trim).filter(|w| !w.is_empty()).ok_or("move_content takes what to move, in my words")?.to_owned();
        Ok(act_call(NoteAct::Move { from: from.clone(), to: to.clone(), what, thread: bounds.thread.clone() }, format!("moving from {from} to {to}"), &from))
    }
}

/// Runs a note tool's call with the agent: what to tell the model, and
/// what puts it back. A note not found, or a change it can't make, is
/// told to the model as the result, not as a failure.
pub async fn act(agent: &Arc<Agent>, journal: &Arc<PodJournal>, act: NoteAct) -> Result<(String, Option<Undo>), String> {
    let found = |asked: &str| -> Result<Result<(String, String), String>, String> { find(journal, asked).map_err(|e| e.to_string()) };
    macro_rules! note {
        ($asked:expr) => {
            match found($asked)? {
                Ok(found) => found,
                Err(why) => return Ok((why, None)),
            }
        };
    }
    match act {
        NoteAct::Merge { name, note, thread } => {
            let (name, text) = note!(&name);
            let done = crate::agent::notes::merge(agent, journal, &name, &crate::agent::notes::MergeHow::note(&note)).await?;
            if done.merged == 0 && done.left_out == 0 {
                return Ok((format!("Nothing waits in {}'s New.", named(&name, &text)), None));
            }
            acted(&thread);
            let mut out = format!("Merged {} {} into {}.", done.merged, if done.merged == 1 { "log" } else { "logs" }, named(&name, &text));
            if done.left_out > 0 {
                out.push_str(&format!(" {} didn't fit and wait in New, marked left out.", done.left_out));
            }
            if !done.cut.is_empty() {
                out.push_str(&format!(" {} too long to read whole: merged as far as read, the rest waits in New as an update; merge again for it, and say so.", if done.cut.len() == 1 { "One was".to_owned() } else { format!("{} were", done.cut.len()) }));
            }
            out.push_str(" Undo is on the note's page.");
            out.push_str(&see(&name, &text));
            Ok((out, Some(Undo::Merge { note: name })))
        }
        NoteAct::Remove { name, target, dismiss, thread } => {
            let (name, text) = note!(&name);
            let (j, n, t, tg) = (journal.clone(), name.clone(), text.clone(), target.clone());
            if let Some((said, undo)) = tokio::task::spawn_blocking(move || out_of_new(&j, &n, &t, &tg, dismiss)).await.map_err(|e| e.to_string())?? {
                acted(&thread);
                return Ok((said, Some(undo)));
            }
            // Not proposed in New: in the note only if its document links it (epic links).
            if !notes::cited(&text).contains(&target) {
                return Ok((format!("That log isn't in {}.", named(&name, &text)), None));
            }
            if let Some(why) = unsettled(journal, &name, &text) {
                return Ok((why, None));
            }
            crate::agent::notes::take_out(agent, journal, &name, &target).await?;
            acted(&thread);
            Ok((format!("Took the log out of {}: its points and the links to it, so its N mark goes. Undo is on the note's page.{}", named(&name, &text), see(&name, &text)), Some(Undo::Merge { note: name })))
        }
        NoteAct::Edit { name, change, thread, asked } => {
            let (name, text) = note!(&name);
            if let Some(why) = unsettled(journal, &name, &text) {
                return Ok((why, None));
            }
            let rev_before = journal.store.read(&notes::path(&name)).ok().flatten().map_or(0, |(_, rev)| rev);
            // Asked in a day's thread: that log is the change's source (not a thread under a note, which is no log).
            let from = asked.as_ref().filter(|(key, _, _)| notes::threads_of(key).is_none()).map(|(key, entry, label)| (todayd_core::daylinks::entry_target(key, entry), label.clone()));
            let (waiting, before, made) = crate::agent::notes::edit(agent, journal, &name, &change, from.as_ref().map(|(t, l)| (t.as_str(), l.as_str()))).await?;
            // Kept with the thread it was asked in: the note's page says what changed it (docs/epics/note-threads.md).
            if let Some((key, entry, label)) = &asked {
                let kept = match waiting {
                    0 => crate::agent::changes::landed(journal, &name, rev_before, &[], Some((key, entry, label))),
                    _ => crate::agent::changes::drafted(journal, &name, key, entry, label, rev_before, &before),
                };
                if let Err(e) = kept {
                    eprintln!("todayd: could not keep what changed the note {name}: {e}");
                }
            }
            // What code did to the document's parts, to hold against what I asked.
            let made = made.map(|m| format!(" Of the document's parts: {}; every other part is as it was.", m.words())).unwrap_or_default();
            acted(&thread);
            let undo = Some(Undo::Draft { note: name.clone(), before });
            Ok(match waiting {
                0 => (format!("Wrote it into {}'s empty document.{}", named(&name, &text), see(&name, &text)), undo),
                n => (format!("{n} {} on {}'s page for me to approve or reject.{}", if n == 1 { "change waits" } else { "changes wait" }, named(&name, &text), see(&name, &text)) + &made, undo),
            })
        }
        NoteAct::Move { from, to, what, thread } => {
            let (from, source) = note!(&from);
            let (to, dest) = note!(&to);
            for (name, text) in [(&from, &source), (&to, &dest)] {
                if let Some(why) = unsettled(journal, name, text) {
                    return Ok((why, None));
                }
            }
            let moved = crate::agent::notes::move_content(agent, journal, &from, &to, &what).await?;
            if moved.parts == 0 {
                return Ok((format!("Nothing in {} is about {what}.", named(&from, &source)), None));
            }
            acted(&thread);
            let items = format!("{} {}{}", moved.parts, if moved.parts == 1 { "item" } else { "items" }, if moved.suggested { " (as suggestions there, its document having text)" } else { "" });
            let mut out = format!("Moved to {}: {items}.", named(&to, &dest));
            if moved.waiting > 0 {
                out.push_str(&format!(" Their removal from {} waits for me on its page ({} {}); a removal I reject leaves that item in both notes.", named(&from, &source), moved.waiting, if moved.waiting == 1 { "change" } else { "changes" }));
            }
            out.push_str(&format!(" Put both pages' links in your reply, as is: {} and {}.", page_link(&to, &dest), page_link(&from, &source)));
            Ok((out, Some(moved.undo)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_link_is_titled_and_opens_by_the_files_name() {
        let text = "---\ntitle: Issues and bugs\n---\n\nBody\n";
        assert_eq!(page_link("Feature ideas, issues (old)", text), "[Issues and bugs](notes/Feature%20ideas,%20issues%20%28old%29.md)");
        assert_eq!(page_link("Kotor trip", "Body\n"), "[Kotor trip](notes/Kotor%20trip.md)");
    }

    #[test]
    fn a_summary_too_long_goes_back_to_the_agent_to_shorten() {
        let b = crate::agent::tools::tests::bounds(&["notes"]);
        let long = "Seven Seoul restaurants to try, with maps; a dinner booked for Nov 14. ".repeat(4);
        let why = SetNote.check(&json!({ "note": "Foodies", "summary": long }), &b).err().unwrap();
        assert!(why.contains("at most 240 characters"), "{why}");
        assert!(SetNote.check(&json!({ "note": "Foodies", "summary": "서울 맛집 일곱 곳과 11월 14일 저녁 예약." }), &b).is_ok());
    }
}
