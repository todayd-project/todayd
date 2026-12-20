//! `create_note`: a note made by its title, and, when given, with its text in
//! one call and filed in an index (docs/epics/done/uploads.md, UP-5). One
//! tool since one kind of note (docs/epics/one-note.md, NOTE-4); until then
//! `create_topic` made one by its title in a thread, and this one made a
//! plain note with its text. Text the agent drafts with me still goes
//! through `edit_note`, as suggestions; a note's whole text in the call is
//! for what I gave or what is brought in from a file, by the hundred from a
//! program's calls (`workflows::plan_calls`) or once at my word. It lands at
//! once and keeps what puts it back.
//!
//! It only adds: a new file under a free name, and a row at an index's
//! end. Nothing that exists is rewritten but that index.

use std::{io, sync::Arc};

use serde_json::{Value, json};
use todayd_core::{indexes, notes};

use super::{
    Bounds, Checked, Lands, ThreadScope, Tool, fields, object, text,
    indexes::{find, find_index, items, read_index, write_index},
    notes::{Kept, add, see, thread_link},
    undo::Undo,
};
use crate::{
    agent::notes::WRITER,
    server::PodJournal,
    store::{Expect, Put},
};

pub struct CreateNote;

/// The longest title a note may show; its file's name is cut shorter.
const MAX_TITLE: usize = 120;
/// The most text a note is made with.
pub const MAX_TEXT: usize = 40_000;

#[derive(Debug)]
pub struct NoteCall {
    title: String,
    text: String,
    index: String,
    /// The index a new index is made in; empty for the top of the pane.
    within: String,
    /// Earlier days' logs aren't searched for it (`search_earlier` false).
    earlier: bool,
    /// The thread asked in, to go into its New (`add_this`): its date,
    /// target and words.
    first: Option<(String, String, String)>,
    thread: Option<Arc<ThreadScope>>,
    /// The day's thread a note made with its text was asked in, as the
    /// note's changes keep it (`agent::changes`): its day, its entry's
    /// creation time and its first words.
    asked: Option<(String, String, String)>,
    kept: Kept,
}

/// A file's name from a title: what a name can't hold becomes a space, cut
/// to a name's length.
pub fn name_from(title: &str) -> String {
    let cleaned: String = title.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c }).collect();
    let cleaned = notes::one_line(cleaned.trim_start_matches(['.', '@', ' ']));
    // Room left for the number a taken name gets (`Packing list 12`).
    let cut: String = cleaned.chars().take(notes::MAX_TITLE - 6).collect();
    let cut = cut.trim().to_owned();
    if cut.is_empty() { "Note".to_owned() } else { cut }
}

impl Tool for CreateNote {
    fn name(&self) -> &'static str {
        "create_note"
    }

    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn undoable(&self) -> bool {
        true
    }

    fn description(&self) -> &'static str {
        "Makes a note titled `title` (short: what it is about, 2 to 5 words when you name it). Alone, the note starts empty: I write in it, and logs I add to it wait in its New. `add_this` puts the thread asked in into its New as its first log. `search_earlier` false keeps earlier days' logs out (when what belongs is moved in from another note, or a plan adds the logs itself); earlier days aren't searched by themselves for now, so add the logs you find with add_to_note. `text` makes it with its whole markdown in the same call: for a note brought in from elsewhere, or text I gave you; text you draft for me to review goes through edit_note instead. `index` files it in that index; if there is none of that name it is made, inside the index `within` names, or at the top of the Notes pane without one. Without `index` the note shows under Unsorted. A title already taken gets a number after it; nothing that exists is overwritten. Written at once."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "title": { "type": "string", "description": "The note's title, one line, at most 120 characters." },
                "text": { "type": "string", "description": "The note's markdown, without its title and without front matter; at most 40,000 bytes. Left out, the note starts empty." },
                "add_this": { "type": "boolean", "description": "true when the thread asked in holds a log about the subject (more than the ask to make the note): it goes into the note's New." },
                "search_earlier": { "type": "boolean", "description": "false to leave earlier days' logs out (default true)." },
                "index": { "type": "string", "description": "The index to file it in, by its title." },
                "within": { "type": "string", "description": "When `index` has to be made: the index it goes in, by its title (Notes, for Notes > Keep Notes). It must exist." },
            }),
            &["title"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["title", "text", "index", "within", "add_this", "search_earlier"], self.name())?;
        let title = notes::one_line(text(fields, "title").unwrap_or_default());
        if title.is_empty() {
            return Err("create_note takes the note's title".into());
        }
        if title.chars().count() > MAX_TITLE {
            return Err(format!("A title of at most {MAX_TITLE} characters"));
        }
        let body = text(fields, "text").unwrap_or_default().trim_matches('\n').to_owned();
        // Given and empty is a mistake (a program's call for a file with nothing in it); left out, the note starts empty.
        if fields.contains_key("text") && body.trim().is_empty() {
            return Err("create_note takes the note's text, or no `text` for a note that starts empty".into());
        }
        if body.len() > MAX_TEXT {
            return Err(format!("A note of at most {MAX_TEXT} bytes: this one has {}", body.len()));
        }
        if body.contains('\0') {
            return Err("A note is text".into());
        }
        // The text can't open with front matter of its own: the app writes it.
        if body.trim_start().starts_with("---") {
            return Err("The text starts with ---, which would read as the note's settings: leave front matter out".into());
        }
        let first = match (fields.get("add_this").and_then(Value::as_bool).unwrap_or(false), &bounds.thread) {
            (true, Some(thread)) => Some(thread_link(thread, bounds)?),
            (true, None) => return Err("add_this works only in a thread I asked in".into()),
            (false, _) => None,
        };
        let earlier = fields.get("search_earlier").and_then(Value::as_bool).unwrap_or(true);
        // A note written from a day's thread has that thread already, with no
        // link to it in its text: the night's matching passes it, as it does a
        // thread `edit_note` changed a note from (the developer, 2026-12-20:
        // the thread Plant Log was made in was proposed to it the next morning).
        let asked = bounds.thread.as_ref().filter(|_| !body.is_empty() && bounds.note.is_none()).and_then(|thread| {
            let (created, _, _) = todayd_core::daylog::marker_fields(&thread.block)?;
            Some((bounds.today.format("%Y-%m-%d").to_string(), created.to_owned(), crate::agent::notes::label(thread.first_post()).unwrap_or_default()))
        });
        Ok(Box::new(NoteCall { title, text: body, index: notes::one_line(text(fields, "index").unwrap_or_default()), within: notes::one_line(text(fields, "within").unwrap_or_default()), earlier, first, thread: bounds.thread.clone(), asked, kept: Kept::default() }))
    }
}

impl Checked for NoteCall {
    fn label(&self) -> String {
        if self.text.is_empty() { "made a note".into() } else { format!("made the note {}", self.title) }
    }

    fn item(&self) -> Option<String> {
        Some(notes::path(&name_from(&self.title)))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let wanted = name_from(&self.title);
        let mut made = None;
        for _ in 0..5 {
            let (name, front) = match journal.journal.new_note(&wanted) {
                Ok(new) => new,
                Err(e) => return Ok(e.message),
            };
            // The title as given, when its file's name had to differ.
            let front = if name == self.title { front } else { notes::with_field(&front, "title", &self.title) };
            let file = if self.text.is_empty() { front } else { format!("{}\n\n{}\n", front.trim_end(), self.text) };
            match journal.store.put(&notes::path(&name), file.as_bytes(), Expect::New, None, WRITER)? {
                Put::Stored(_) => {
                    made = Some((name, file));
                    break;
                }
                // Made meanwhile, on a device: the next free name.
                Put::Merged(_) | Put::Moved(_) | Put::BaseMissing(_) => continue,
            }
        }
        let Some((name, file)) = made else { return Ok("The notes kept changing: try again".into()) };
        if !self.earlier {
            crate::agent::notes::skip_earlier(journal, &name)?;
        }
        if let Some((key, entry, label)) = &self.asked
            && let Err(e) = crate::agent::changes::landed(journal, &name, 0, &[], Some((key, entry, label)))
        {
            eprintln!("todayd: could not keep where the note {name} was made: {e}");
        }
        let mut said = match self.text.is_empty() {
            true => format!("Made the note {name}: it's in the Notes tab, and logs about it go into its New from now on."),
            false => format!("Made the note {name}."),
        };
        // The thread asked in, as its first log; what puts the note back is the file as it then is.
        let mut file = file;
        if let (Some((date, target, label)), Some(thread)) = (&self.first, &self.thread) {
            said.push(' ');
            said.push_str(&add(journal, thread, &name, date, target, label)?);
            if let Some((bytes, _)) = journal.store.read(&notes::path(&name))? {
                file = String::from_utf8_lossy(&bytes).into_owned();
            }
        }
        let link = see(&name, &file);
        let mut undo = vec![Undo::Made { note: name.clone(), text: file }];
        if !self.index.is_empty() {
            match file_in(journal, &self.index, &self.within, &name, &self.title)? {
                Ok((index, more)) => {
                    undo.extend(more);
                    said.push_str(&format!(" It is in the index {index}."));
                }
                Err(why) => said.push_str(&format!(" It isn't filed: {why}")),
            }
        }
        said.push_str(&link);
        self.kept.set(if undo.len() == 1 { undo.remove(0) } else { Undo::Many { all: undo } });
        if let Some(thread) = &self.thread {
            thread.mark_acted();
        }
        Ok(said)
    }

    fn undo(&self) -> Option<Undo> {
        self.kept.get()
    }
}

/// Files note `name` at the end of the index titled `asked`, making the
/// index at the top of the pane first if there is none: the index's name
/// and what puts it back, or why it isn't filed.
fn file_in(journal: &PodJournal, asked: &str, within: &str, name: &str, title: &str) -> io::Result<Result<(String, Vec<Undo>), String>> {
    let (all, _) = items(journal)?;
    let mut undo = Vec::new();
    let index = match find_index(&all, asked).or_else(|| find(&all, asked)) {
        Some(item) if item.kind == " (index)" => item.name.clone(),
        Some(item) => return Ok(Err(format!("{} is a note, not an index.", item.title))),
        None => {
            // Where the new index goes: inside one of mine, or at the top.
            let parent = match within.is_empty() || within.eq_ignore_ascii_case("top") {
                true => indexes::TOP.to_owned(),
                false => match find_index(&all, within) {
                    Some(item) => item.name.clone(),
                    _ => return Ok(Err(format!("there is no index called {within} to make {asked} in."))),
                },
            };
            let (index, text) = match journal.journal.new_index(asked) {
                Ok(new) => new,
                Err(e) => return Ok(Err(e.message)),
            };
            match journal.store.put(&notes::path(&index), text.as_bytes(), Expect::New, None, WRITER)? {
                Put::Stored(_) => {}
                Put::Merged(_) | Put::Moved(_) | Put::BaseMissing(_) => return Ok(Err("the notes changed meanwhile.".into())),
            }
            undo.push(Undo::Made { note: index.clone(), text });
            // Linked where it goes, so the index itself is in reach.
            if let Some((before, rev)) = read_index(journal, &parent)?
                && let Some(after) = indexes::with_row(&before, &index, &index)
                && let Some(link) = write_index(journal, &parent, &before, rev, &after)?
            {
                undo.push(link);
            }
            index
        }
    };
    for _ in 0..5 {
        let Some((before, rev)) = read_index(journal, &index)? else { return Ok(Err(format!("the index {index} is gone."))) };
        let Some(after) = indexes::with_row(&before, name, title) else { return Ok(Ok((index, undo))) };
        match journal.store.put(&notes::path(&index), after.as_bytes(), rev.map_or(Expect::New, Expect::Rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => {
                // The row alone is taken out again: the index's text isn't
                // kept with every note of a long plan.
                undo.push(Undo::OutOfIndex { index: index.clone(), name: name.to_owned() });
                return Ok(Ok((index, undo)));
            }
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Ok(Err(format!("the index {index} kept changing.")))
}

#[cfg(test)]
mod tests {
    use super::super::{check, tests::bounds};
    use super::*;

    #[test]
    fn a_note_is_checked_before_it_is_made() {
        let b = bounds(&["notes"]);
        let call = |input: Value| check("create_note", &input, &b).map(|c| c.label());
        assert_eq!(call(json!({ "title": "Packing  list", "text": "- socks" })), Ok("made the note Packing list".into()));
        assert!(call(json!({ "title": "", "text": "x" })).is_err());
        assert!(call(json!({ "title": "A", "text": "  \n" })).is_err());
        assert!(call(json!({ "title": "A", "text": "x".repeat(MAX_TEXT + 1) })).unwrap_err().contains("at most 40000 bytes"));
        assert!(call(json!({ "title": "A", "text": "---\nkind: index\n---\nx" })).unwrap_err().contains("front matter"));
        assert!(call(json!({ "title": "A", "text": "x", "path": "../x" })).is_err());
        assert!(call(json!({ "title": "t".repeat(121), "text": "x" })).is_err());
    }

    #[test]
    fn a_title_becomes_a_name_a_file_can_have() {
        assert_eq!(name_from("Packing list"), "Packing list");
        assert_eq!(name_from("Tax: 2021/22 \"final\"?"), "Tax 2021 22 final");
        assert_eq!(name_from("..hidden"), "hidden");
        assert_eq!(name_from("???"), "Note");
        let long = name_from(&"word ".repeat(40));
        assert!(long.chars().count() <= notes::MAX_TITLE - 6 && notes::is_name(&long), "{long}");
        assert!(notes::is_name(&name_from("한글 제목: 메모")));
    }
}
