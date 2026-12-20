//! The notes guide's tools for indexes (docs/epics/done/topic-indexes.md,
//! TI-5): the agent files a note where I ask. An index is a file of
//! `notes/` whose lines link notes, notes and other indexes (core
//! `indexes.rs`, how it works `docs/areas/indexes.md`); the Notes
//! pane draws the top one, and a click on an index drills in.
//!
//! The agent does what a note's header does: it sees the indexes and what
//! each holds, puts a link at an index's end or takes one out, and makes an
//! index. Each lands at once and keeps what puts it back. It files only
//! when asked: nothing here runs by itself.
//!
//! Filing stands alone, as a reminder does (no `Checked::item`): several
//! filings in one answer aren't a task for a workflow's plan. A link in an
//! index changes no note, and is put back by a tick on the note's header.

use std::{io, sync::Arc};

use serde_json::{Map, Value, json};
use todayd_core::{indexes, notes};

use super::{
    Bounds, Checked, Lands, ThreadScope, Tool, fields, object, text,
    notes::{Kept, page_link},
    undo::Undo,
};
use crate::{
    agent::notes::WRITER,
    server::PodJournal,
    store::{Expect, Put},
};

pub struct ListIndexes;
pub struct FileInIndex;
pub struct CreateIndex;

/// What an index is said to be after its title in a list.
const INDEX: &str = " (index)";

/// What the model calls the top index.
const TOP_WORD: &str = "top";

/// A file of `notes/` the tools can name: a note or an index.
pub(super) struct Item {
    pub(super) name: String,
    pub(super) title: String,
    /// What it is, when not a note: said after its title in a list.
    pub(super) kind: &'static str,
}

/// Every note and index, the top index left out.
pub(super) fn items(journal: &PodJournal) -> io::Result<(Vec<Item>, indexes::Pane)> {
    let pane = journal.journal.pane().map_err(|e| io::Error::other(e.message))?;
    let mut all: Vec<Item> = journal
        .journal
        .notes()
        .map_err(|e| io::Error::other(e.message))?
        .into_iter()
        .map(|t| Item { kind: if t.status == notes::Status::Archived { " (archived)" } else { "" }, name: t.name, title: t.title })
        .collect();
    all.extend(pane.indexes.iter().filter(|i| i.name != indexes::TOP).map(|i| Item { name: i.name.clone(), title: i.title.clone(), kind: INDEX }));
    Ok((all, pane))
}

/// The item `asked` by its title or name, in whatever case. A title comes
/// first: the lists give titles, and a file keeps its name when its title
/// changes, so one's name can be another's title.
pub(super) fn find<'a>(all: &'a [Item], asked: &str) -> Option<&'a Item> {
    find_among(all, asked, |_| true)
}

/// The index `asked` by its title or name, a note of that name
/// left out (the developer's finding, 2026-11-19: with the note `Sailboat`
/// titled "Sailboat Overview" and an index titled "Sailboat", filing in
/// "Sailboat" found the note and was refused).
pub(super) fn find_index<'a>(all: &'a [Item], asked: &str) -> Option<&'a Item> {
    find_among(all, asked, |i| i.kind == INDEX)
}

fn find_among<'a>(all: &'a [Item], asked: &str, among: fn(&Item) -> bool) -> Option<&'a Item> {
    let tests: [fn(&Item, &str) -> bool; 4] = [|t, a| t.title == a, |t, a| t.name == a, |t, a| t.title.eq_ignore_ascii_case(a), |t, a| t.name.eq_ignore_ascii_case(a)];
    tests.iter().find_map(|is| all.iter().filter(|t| among(t)).find(|t| is(t, asked)))
}

/// The index `asked` names: the top one (`top`), or one by its name or
/// title. Its file's name and what to call it, or why not, for the model.
fn index_named(all: &[Item], asked: &str) -> Result<(String, String), String> {
    if asked.is_empty() || asked.eq_ignore_ascii_case(TOP_WORD) || asked == indexes::TOP {
        return Ok((indexes::TOP.to_owned(), "the top of the Notes pane".to_owned()));
    }
    if let Some(index) = find_index(all, asked) {
        return Ok((index.name.clone(), index.title.clone()));
    }
    match find(all, asked) {
        Some(item) => Err(format!("{} is no index: it is a note. The indexes are {}", item.title, index_titles(all))),
        None => Err(format!("There is no index called {asked}: the indexes are {}. Make one with create_index", index_titles(all))),
    }
}

fn index_titles(all: &[Item]) -> String {
    let mut titles = vec![TOP_WORD.to_owned()];
    titles.extend(all.iter().filter(|i| i.kind == INDEX).map(|i| i.title.clone()));
    titles.join(", ")
}

/// Index `name`'s file as it is, with its revision; the top index that
/// isn't there yet reads as a new one, with none.
pub(super) fn read_index(journal: &PodJournal, name: &str) -> io::Result<Option<(String, Option<u64>)>> {
    Ok(match journal.store.read(&notes::path(name))? {
        Some((bytes, rev)) => Some((String::from_utf8_lossy(&bytes).into_owned(), Some(rev))),
        None if name == indexes::TOP => Some((indexes::new_file(), None)),
        None => None,
    })
}

/// Writes index `name` as `after`, changed from `before` at `rev` (none:
/// made now). What puts it back, or nothing when it changed meanwhile.
pub(super) fn write_index(journal: &PodJournal, name: &str, before: &str, rev: Option<u64>, after: &str) -> io::Result<Option<Undo>> {
    let path = notes::path(name);
    let (expect, undo) = match rev {
        Some(rev) => (Expect::Rev(rev), Undo::File { note: name.to_owned(), before: before.to_owned(), after: after.to_owned() }),
        None => (Expect::New, Undo::Made { note: name.to_owned(), text: after.to_owned() }),
    };
    Ok(match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
        Put::Stored(_) | Put::Merged(_) => Some(undo),
        Put::Moved(_) | Put::BaseMissing(_) => None,
    })
}

/// Where `name` is filed now, in words: "in Travel and Trips", or that it is in none.
fn filed_words(journal: &PodJournal, name: &str) -> String {
    let Ok(pane) = journal.journal.pane() else { return String::new() };
    let held: Vec<String> = pane.indexes.iter().filter(|i| i.rows.iter().any(|r| r == name)).map(|i| if i.name == indexes::TOP { "the top of the pane".to_owned() } else { i.title.clone() }).collect();
    match held.is_empty() {
        true => "It is in no index now: it shows under Unsorted in the Notes pane.".into(),
        false => format!("It is in {} now.", held.join(" and ")),
    }
}

fn name_field(fields: &Map<String, Value>, key: &str) -> String {
    text(fields, key).map(notes::one_line).unwrap_or_default()
}

// ---- Reading -------------------------------------------------------------

#[derive(Debug)]
pub struct ListCall;

impl Tool for ListIndexes {
    fn name(&self) -> &'static str {
        "list_indexes"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "How my notes are filed: the top of the Notes pane and every index, each with what it holds in order (notes and other indexes), and what is in no index (Unsorted). A note can be in several indexes. Read it before filing, and to say where a note is."
    }

    fn input(&self) -> Value {
        object(json!({}), &[])
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        fields(input, &[], self.name())?;
        Ok(Box::new(ListCall))
    }
}

impl Checked for ListCall {
    fn label(&self) -> String {
        "read how the notes are filed".into()
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (all, pane) = items(journal)?;
        let said = |name: &String| all.iter().find(|i| &i.name == name).map(|i| format!("- {}{}", i.title, i.kind));
        let mut out = String::new();
        let mut list = |title: &str, rows: &[String]| {
            let rows: Vec<String> = rows.iter().filter_map(said).collect();
            out.push_str(&format!("{title}:\n{}\n\n", if rows.is_empty() { "(nothing)".to_owned() } else { rows.join("\n") }));
        };
        let top = pane.indexes.iter().find(|i| i.name == indexes::TOP).map(|i| i.rows.clone()).unwrap_or_default();
        list("The top of the Notes pane (index: top)", &top);
        for index in pane.indexes.iter().filter(|i| i.name != indexes::TOP) {
            list(&format!("{} (index)", index.title), &index.rows);
        }
        list("Unsorted (reached from no index)", &pane.unsorted);
        Ok(out.trim_end().to_owned())
    }
}

// ---- Filing --------------------------------------------------------------

#[derive(Debug)]
pub struct FileCall {
    item: String,
    index: String,
    remove: bool,
    thread: Option<Arc<ThreadScope>>,
    kept: Kept,
}

impl Tool for FileInIndex {
    fn name(&self) -> &'static str {
        "file_in_index"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Files a note or an index in an index: its link goes at that index's end, so it shows there in the Notes pane. With remove true, takes its link out of that index instead; out of its last index it shows under Unsorted, and is neither archived nor deleted. A note can be in several indexes: to move one, file it in the new index, then remove it from the old. Only when I ask. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "item": { "type": "string", "description": "The note's, note's or index's name or title, as list_notes or list_indexes gives it." },
                "index": { "type": "string", "description": "The index's title, as list_indexes gives it, or top for the top of the Notes pane." },
                "remove": { "type": "boolean", "description": "true to take its link out of the index." },
            }),
            &["item", "index"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["item", "index", "remove"], self.name())?;
        let item = name_field(fields, "item");
        if item.is_empty() {
            return Err("file_in_index takes the item to file, by its name or title".into());
        }
        let remove = fields.get("remove").and_then(Value::as_bool).unwrap_or(false);
        Ok(Box::new(FileCall { item, index: name_field(fields, "index"), remove, thread: bounds.thread.clone(), kept: Kept::default() }))
    }
}

impl Checked for FileCall {
    fn label(&self) -> String {
        match self.remove {
            true => format!("took {} out of {}", self.item, self.index),
            false => format!("filed {} in {}", self.item, self.index),
        }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (all, _) = items(journal)?;
        let Some(item) = find(&all, &self.item) else {
            return Ok(format!("There is no note or index called {}: see list_notes and list_indexes", self.item));
        };
        let (index, called) = match index_named(&all, &self.index) {
            Ok(found) => found,
            Err(why) => return Ok(why),
        };
        if index == item.name {
            return Ok("An index doesn't go in itself.".into());
        }
        let Some((before, rev)) = read_index(journal, &index)? else { return Ok(format!("There is no index called {}", self.index)) };
        let after = match self.remove {
            true => indexes::without_row(&before, &item.name),
            false => indexes::with_row(&before, &item.name, &item.title),
        };
        let Some(after) = after else {
            // As asked already: the file isn't touched.
            return Ok(match self.remove {
                true => format!("{} isn't in {called}. {}", item.title, filed_words(journal, &item.name)),
                false => format!("{} is in {called} already. {}", item.title, filed_words(journal, &item.name)),
            });
        };
        let Some(undo) = write_index(journal, &index, &before, rev, &after)? else { return Ok(format!("{called} changed meanwhile: try again")) };
        self.kept.set(undo);
        if let Some(thread) = &self.thread {
            thread.mark_acted();
        }
        let did = if self.remove { format!("Took {} out of {called}.", item.title) } else { format!("Filed {} in {called}.", item.title) };
        Ok(format!("{did} {}{}", filed_words(journal, &item.name), see(journal, &[&item.name, &index])))
    }

    fn undo(&self) -> Option<Undo> {
        self.kept.get()
    }
}

/// The links of `names` (a note's page; an index, which the app opens in
/// the Notes pane) for the reply: each one I name there is a tap away
/// (the developer's screenshot, 2026-11-14: the notes moved were links,
/// the index they went into plain words). The top index has none.
fn see(journal: &PodJournal, names: &[&str]) -> String {
    let links: Vec<String> = names
        .iter()
        .filter(|name| **name != indexes::TOP)
        .filter_map(|name| match journal.store.read(&notes::path(name)) {
            Ok(Some((bytes, _))) => Some(page_link(name, &String::from_utf8_lossy(&bytes))),
            _ => None,
        })
        .collect();
    match links.is_empty() {
        true => String::new(),
        false => format!(" Name each in your reply by its link, as is: {}.", links.join(" and ")),
    }
}

// ---- Making one ----------------------------------------------------------

#[derive(Debug)]
pub struct CreateCall {
    title: String,
    within: String,
    thread: Option<Arc<ThreadScope>>,
    kept: Kept,
}

impl Tool for CreateIndex {
    fn name(&self) -> &'static str {
        "create_index"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Makes an index, a list of notes and other indexes that the Notes pane drills into, and links it at the end of another index (within), or at the top of the pane. It starts empty: file notes in it with file_in_index. Only when I ask for one. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "title": { "type": "string", "description": "The index's name: 1 to 3 words, in my language, like Travel." },
                "within": { "type": "string", "description": "The index it goes in, by its title, or top (the default) for the top of the Notes pane." },
            }),
            &["title"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["title", "within"], self.name())?;
        let title = name_field(fields, "title");
        if title.is_empty() {
            return Err("create_index takes the index's title".into());
        }
        Ok(Box::new(CreateCall { title, within: name_field(fields, "within"), thread: bounds.thread.clone(), kept: Kept::default() }))
    }
}

impl Checked for CreateCall {
    fn label(&self) -> String {
        format!("made the index {}", self.title)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let (all, _) = items(journal)?;
        if let Some(there) = find_index(&all, &self.title) {
            return Ok(format!("There is an index called {} already: file in it with file_in_index.", there.title));
        }
        let (within, called) = match index_named(&all, &self.within) {
            Ok(found) => found,
            Err(why) => return Ok(why),
        };
        let (name, text) = match journal.journal.new_index(&self.title) {
            Ok(made) => made,
            Err(e) => return Ok(e.message),
        };
        match journal.store.put(&notes::path(&name), text.as_bytes(), Expect::New, None, WRITER)? {
            Put::Stored(_) => {}
            Put::Merged(_) | Put::Moved(_) | Put::BaseMissing(_) => return Ok("The notes changed meanwhile: try again".into()),
        }
        let mut undo = vec![Undo::Made { note: name.clone(), text }];
        let linked = match read_index(journal, &within)? {
            Some((before, rev)) => match indexes::with_row(&before, &name, &name) {
                Some(after) => write_index(journal, &within, &before, rev, &after)?,
                None => None,
            },
            None => None,
        };
        let said = match linked {
            Some(link) => {
                undo.push(link);
                format!("Made the index {name}, in {called}: it is empty.{}", see(journal, &[&name, &within]))
            }
            None => format!("Made the index {name}, but {called} changed meanwhile, so it isn't linked there: file it with file_in_index."),
        };
        self.kept.set(Undo::Many { all: undo });
        if let Some(thread) = &self.thread {
            thread.mark_acted();
        }
        Ok(said)
    }

    fn undo(&self) -> Option<Undo> {
        self.kept.get()
    }
}
