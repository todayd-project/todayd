//! The notes: their titles, one's document, a change to it, a new one;
//! and the indexes that file them (docs/areas/indexes.md): a new one,
//! linked in the top index or in another.
//! A note is named by its title, as the Notes pane shows it. What is read
//! and written is its document as its page in the app has it
//! (`Journal::read_note`, `write_note`): the front matter and the logs
//! waiting in New are never seen or touched here.

use todayd_core::{
    indexes::{self, Index},
    journal::{Journal, LineEnding, Note},
    notes::{self, Status},
};

/// Tries at a write, as `post::TRIES`: the app or the sync may write the
/// note between our read and our write.
const TRIES: usize = 5;

/// A change to a note's document.
pub enum Change<'a> {
    /// `old`, found exactly once in the document, becomes `new`.
    Replace { old: &'a str, new: &'a str },
    /// The whole document becomes this.
    Whole(&'a str),
}

/// The notes by title, one a line; an archived one says so. Then the indexes, the top one left out: a note is filed
/// in them, and a new index made in one.
pub fn list(journal: &Journal) -> Result<String, String> {
    let notes = journal.notes().map_err(|e| e.message)?;
    let indexes: Vec<String> = others(journal)?.into_iter().map(|i| format!("{} (index)", i.title)).collect();
    if notes.is_empty() && indexes.is_empty() {
        return Ok("The journal has no notes.".into());
    }
    let line = |t: &Note| {
        let mut line = t.title.clone();
        if t.status == Status::Archived {
            line.push_str(" (archived)");
        }
        line
    };
    Ok(notes.iter().map(line).chain(indexes).collect::<Vec<_>>().join("\n"))
}

/// The document of the note titled `title`, then, apart, the logs proposed
/// in its New, its Sources and what links to it, as the pod's agent reads
/// them (epic links); or the rows of the index, when no note has that
/// title (an index's body is its rows, a link a line).
pub fn read(journal: &Journal, title: &str) -> Result<String, String> {
    let (name, title, note) = match named(journal, title) {
        Ok(note) => (note.name, note.title, true),
        Err(not_a_note) => match index_named(journal, title) {
            Ok((name, title)) => (name, title, false),
            Err(_) => return Err(not_a_note),
        },
    };
    let read = journal.read_note(&name).map_err(|e| e.message)?;
    let doc = read.file.content.replace("\r\n", "\n");
    let doc = if doc.trim().is_empty() { format!("{title} has nothing written yet.") } else { doc };
    if !note {
        return Ok(doc);
    }
    let file = std::fs::read_to_string(journal.root().join(notes::path(&name))).unwrap_or_default();
    let apart = notes::proposed_tagged(&file) + &journal.links(|l| l.of_note(&name)).tagged();
    Ok(if apart.is_empty() { doc } else { format!("{}\n\n{apart}", doc.trim_end_matches('\n')) })
}

/// Changes the document of the note titled `title`, and says so. Nothing
/// is written when the text to replace isn't there exactly once. With
/// `drafts`, the agent's name, the note isn't written either: the change
/// waits as that agent's suggestions (`merge::drafted`).
pub fn edit(journal: &Journal, title: &str, change: &Change, drafts: Option<&str>) -> Result<String, String> {
    let note = named(journal, title)?;
    // A shared note's page follows its file: what goes on the web is the
    // user's own hand, not a tool's (docs/epics/share-note.md, SHARE-5).
    if todayd_core::share::is_shared(journal.root(), &note.name) {
        return Err(format!("{} is shared on the web by a link, so only the user changes it, in todayd: a change here would be published unread. Give the user the text to put in, or ask them to stop sharing the note first.", note.title));
    }
    change_file(journal, &note.name, &note.title, change, drafts)
}

/// Changes the body of the index titled `title` (`top` for the top index):
/// its rows, a link a line, and any line of mine among them. Its front
/// matter stays as on disk, as a note's does.
pub fn edit_index(journal: &Journal, title: &str, change: &Change) -> Result<String, String> {
    let (name, title) = index_named(journal, title)?;
    change_file(journal, &name, &title, change, None)
}

/// Changes the document of file `name` of `notes/`, a note or an index,
/// titled `title` in what is said.
fn change_file(journal: &Journal, name: &str, title: &str, change: &Change, drafts: Option<&str>) -> Result<String, String> {
    for _ in 0..TRIES {
        let read = journal.read_note(name).map_err(|e| e.message)?;
        // The core puts a document back among its front matter and New
        // with `\n` (`notes::with_document`): a file with other line
        // endings would come out mixed, so it is left to the app.
        if read.file.line_ending != LineEnding::Lf {
            return Err(format!("{} has Windows line endings; it can be read here, but not changed.", title));
        }
        let doc = read.file.content;
        // The new text's links to notes by their files; the document's own stay.
        let mut links = String::new();
        let mut right = |text: &str| {
            let (text, said) = crate::post::links_right(journal, notes::FOLDER, text, Some(&doc));
            links = said;
            text
        };
        let next = match change {
            Change::Replace { old, new } => {
                let (old, new) = (old.replace("\r\n", "\n"), right(&new.replace("\r\n", "\n")));
                match doc.matches(&old).count() {
                    0 => return Err(format!("{} doesn't have that text (`old`). Read it again: it may have changed.", title)),
                    1 => doc.replacen(&old, &new, 1),
                    n => return Err(format!("{} has that text (`old`) in {n} places. Give more of it, so it names one.", title)),
                }
            }
            Change::Whole(text) => ended(&right(text)),
        };
        if next == doc {
            return Ok(format!("{} already reads so; nothing was changed.", title));
        }
        if let Some(agent) = drafts {
            let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let (n, _) = todayd_core::merge::drafted(journal.root(), &notes::path(name), todayd_core::local::AGENT, agent, &at, &doc, &next).map_err(|e| e.to_string())?;
            return Ok(match n {
                0 => format!("{} already reads so, but for blank lines; nothing was changed.", title),
                n => format!("Drafted {n} change{} to {}: {} to approve or reject on the note's page in Todayd, and the note reads as before until then. Tell the user they wait there. A further change to this note is made against the note as it reads now.{links}", if n == 1 { "" } else { "s" }, title, if n == 1 { "it waits for the user" } else { "they wait for the user" }),
            });
        }
        match journal.write_note(name, &next, read.file.mtime, false) {
            Ok(_) => return Ok(format!("Changed {}.{links}", title)),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(e.message),
        }
    }
    Err(format!("{} kept changing on disk; nothing was changed.", title))
}

/// Makes a note titled `title`, its document
/// `content` if given, filed at the end of the index titled `within` if
/// one is named (`top` for the top index; none leaves it in Unsorted), and
/// says so. A title that is taken makes nothing: the one there is to be
/// edited. Nor does an index that isn't there: it is looked for first.
pub fn create(journal: &Journal, title: &str, content: Option<&str>, within: Option<&str>) -> Result<String, String> {
    let title = title.trim();
    if !matching(journal, title)?.is_empty() {
        return Err(format!("There is a note titled {title} already. Change it with `edit_note`, or give another title."));
    }
    let index = within.map(str::trim).filter(|w| !w.is_empty()).map(|within| index_named(journal, within)).transpose()?;
    let name = journal.create_note(title).map_err(|e| e.message)?;
    let mut links = String::new();
    if let Some(content) = content {
        let read = journal.read_note(&name).map_err(|e| e.message)?;
        let (content, said) = crate::post::links_right(journal, notes::FOLDER, content, None);
        links = said;
        journal.write_note(&name, &ended(&content), read.file.mtime, false).map_err(|e| e.message)?;
    }
    let made = format!("Created the note {name}");
    match index {
        None => Ok(format!("{made}.{links}")),
        Some((index, said)) => match journal.file_in_index(&index, &name) {
            Ok(_) => Ok(format!("{made} in {said}.{links}")),
            Err(e) => Err(format!("{made}, but it isn't in {said}: {}. It is in Unsorted; `edit_index` can file it.", e.message)),
        },
    }
}

/// Makes an index titled `title`, linked at the end of the index titled
/// `within`, or of the top index (the Notes pane's first level) when none
/// is named; and says so. A title any note or index has makes
/// nothing.
pub fn create_index(journal: &Journal, title: &str, within: Option<&str>) -> Result<String, String> {
    let title = title.trim();
    let taken = |t: &str, name: &str| t.to_lowercase() == title.to_lowercase() || name.to_lowercase() == title.to_lowercase();
    if !matching(journal, title)?.is_empty() || others(journal)?.iter().any(|i| taken(&i.title, &i.name)) || title.eq_ignore_ascii_case(indexes::TOP) {
        return Err(format!("{title} is taken by a note or an index already. Give another title."));
    }
    let (parent, said) = match within.map(str::trim).filter(|w| !w.is_empty() && !w.eq_ignore_ascii_case("top")) {
        None => (indexes::TOP.to_owned(), "the top index".to_owned()),
        Some(within) => index_named(journal, within)?,
    };
    let name = journal.create_index(title, &parent).map_err(|e| e.message)?;
    Ok(format!("Created the index {name} in {said}."))
}

/// The indexes but the top one, by title.
fn others(journal: &Journal) -> Result<Vec<Index>, String> {
    let mut found: Vec<Index> = journal.pane().map_err(|e| e.message)?.indexes.into_iter().filter(|i| i.name != indexes::TOP).collect();
    found.sort_by_key(|i| (i.title.to_lowercase(), i.name.clone()));
    Ok(found)
}

/// The name and title of the index titled `title`, `top` (or `index`) for
/// the top index, or why there isn't one.
fn index_named(journal: &Journal, title: &str) -> Result<(String, String), String> {
    let title = title.trim();
    if title.eq_ignore_ascii_case("top") || title.eq_ignore_ascii_case(indexes::TOP) {
        return match journal.pane().map_err(|e| e.message)?.indexes.into_iter().find(|i| i.name == indexes::TOP) {
            Some(_) => Ok((indexes::TOP.to_owned(), "the top index".to_owned())),
            None => Err("The journal has no top index yet: it is written with its first row.".into()),
        };
    }
    let wanted = title.to_lowercase();
    let mut found: Vec<Index> = others(journal)?.into_iter().filter(|i| i.title.to_lowercase() == wanted || i.name.to_lowercase() == wanted).collect();
    if found.len() > 1 && found.iter().filter(|i| i.title == title).count() == 1 {
        found.retain(|i| i.title == title);
    }
    match found.len() {
        0 => Err(format!("No index is titled {title}. `list_notes` marks the indexes `(index)`; `top` is the top index.")),
        1 => {
            let index = found.remove(0);
            Ok((index.name, index.title))
        }
        n => Err(format!("{n} indexes are titled {title}; they can't be told apart here.")),
    }
}

/// `text` as a document: its line endings `\n`, and the last line ended.
fn ended(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    if text.ends_with('\n') { text } else { format!("{text}\n") }
}

/// The notes whose title or file's name is `title`, in any case.
fn matching(journal: &Journal, title: &str) -> Result<Vec<Note>, String> {
    let wanted = title.trim().to_lowercase();
    let notes = journal.notes().map_err(|e| e.message)?;
    Ok(notes.into_iter().filter(|t| t.title.to_lowercase() == wanted || t.name.to_lowercase() == wanted).collect())
}

/// The one note titled `title`, or why there isn't one.
fn named(journal: &Journal, title: &str) -> Result<Note, String> {
    let title = title.trim();
    let mut found = matching(journal, title)?;
    // Two titles apart only in their case: the one written as asked.
    if found.len() > 1 && found.iter().filter(|t| t.title == title).count() == 1 {
        found.retain(|t| t.title == title);
    }
    match found.len() {
        0 => Err(format!("No note is titled {title}. `list_notes` has the titles.")),
        1 => Ok(found.remove(0)),
        n => Err(format!("{n} notes are titled {title}; they can't be told apart here.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const GARDEN: &str = "---\ntitle: The garden\nstatus: active\ncolor: green\n---\n\n## New\n- [Bought seeds](../2026-11-15.md#09:10)\n\n> What grows where.\n\n## Beds\nTomatoes in the first.\n\n## Tools\nA spade.\n";

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("notes")).unwrap();
        fs::write(dir.path().join("notes/garden.md"), GARDEN).unwrap();
        fs::write(dir.path().join("notes/Recipes.md"), "---\nkind: note\nstatus: archived\n---\nSoup.\n").unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    /// A change written at once, as outside the app.
    fn edit(journal: &Journal, title: &str, change: &Change) -> Result<String, String> {
        super::edit(journal, title, change, None)
    }

    /// For a local journal's agent a change waits as its suggestions: the
    /// note is as it was, and each change is there to approve or reject.
    #[test]
    fn a_change_for_the_apps_agent_is_drafted_and_the_note_left_as_it_was() {
        let (dir, journal) = journal();
        let said = super::edit(&journal, "The garden", &Change::Replace { old: "Tomatoes in the first.", new: "Tomatoes and basil in the first." }, Some("Otis")).unwrap();
        assert!(said.starts_with("Drafted 1 change to The garden: it waits for the user to approve or reject on the note's page in Todayd, and the note reads as before until then."), "{said}");
        assert_eq!(garden(&dir), GARDEN);
        let waiting = todayd_core::merge::pending(dir.path(), "notes/garden.md").unwrap();
        assert_eq!(waiting.len(), 1);
        let file = &waiting[0].1;
        assert_eq!((file.by.as_deref(), file.device.as_str(), file.conflicts.len()), (Some("a1"), "Otis", 1));
        assert!(file.conflicts[0].kept.contains("Tomatoes in the first.") && file.conflicts[0].other.contains("Tomatoes and basil in the first."));
        // What it is found by is in the document as the page has it.
        assert!(journal.read_note("garden").unwrap().file.content.contains(&file.conflicts[0].kept));
        // Nothing to change drafts nothing; and what is refused when written is refused here.
        assert!(super::edit(&journal, "The garden", &Change::Replace { old: "Potatoes", new: "x" }, Some("Otis")).unwrap_err().contains("doesn't have that text"));
        assert_eq!(todayd_core::merge::pending(dir.path(), "notes/garden.md").unwrap().len(), 1);
        // An index's rows are written, as a new note is: nothing of mine is changed by them.
        assert_eq!(garden(&dir), GARDEN);
    }

    fn garden(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(dir.path().join("notes/garden.md")).unwrap()
    }

    #[test]
    fn the_list_has_every_title_and_says_what_is_a_note_or_archived() {
        let (_dir, journal) = journal();
        assert_eq!(list(&journal).unwrap(), "Recipes (archived)\nThe garden");
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(list(&Journal::open(empty.path()).unwrap()).unwrap(), "The journal has no notes.");
    }

    #[test]
    fn a_note_is_read_by_its_title_without_its_front_matter_and_new_its_proposals_and_links_apart() {
        let (dir, journal) = journal();
        // Another note links it and a log and a page (epic links, LINK-2).
        fs::write(dir.path().join("notes/Spring.md"), "---\nstatus: active\n---\nSow per [the garden](garden.md#Beds), as [I found](../2026-11-14.md#08:00) and [read](https://seeds.example).\n").unwrap();
        let doc = "> What grows where.\n\n## Beds\nTomatoes in the first.\n\n## Tools\nA spade.\n";
        let read_as = format!("{doc}\n<proposed>\n- [Bought seeds](2026-11-15.md#09:10)\n</proposed>\n<linked_from>\n- note: [Spring](notes/Spring.md)\n</linked_from>\n");
        assert_eq!(read(&journal, "The garden").unwrap(), read_as);
        // In any case, and by its file's name.
        assert_eq!(read(&journal, " the GARDEN ").unwrap(), read_as);
        assert_eq!(read(&journal, "garden").unwrap(), read_as);
        assert_eq!(read(&journal, "Spring").unwrap(), "Sow per [the garden](garden.md#Beds), as [I found](../2026-11-14.md#08:00) and [read](https://seeds.example).\n\n<sources>\n- note: [the garden](notes/garden.md#Beds)\n- log: [I found](2026-11-14.md#08:00)\n- page: [read](https://seeds.example)\n</sources>\n");
        assert_eq!(read(&journal, "Recipes").unwrap(), "Soup.\n");
        assert!(read(&journal, "Cooking").unwrap_err().starts_with("No note is titled Cooking."));
    }

    #[test]
    fn a_replacement_changes_its_text_and_nothing_else() {
        let (dir, journal) = journal();
        let said = edit(&journal, "The garden", &Change::Replace { old: "Tomatoes in the first.", new: "Tomatoes in the first.\nBeans in the second." }).unwrap();
        assert_eq!(said, "Changed The garden.");
        // With the day of the change in its front matter (core `notes::stamped`).
        let stamped = GARDEN.replace("color: green\n", &format!("color: green\nupdated: {}\n", todayd_core::notes::today()));
        assert_eq!(garden(&dir), stamped.replace("Tomatoes in the first.", "Tomatoes in the first.\nBeans in the second."));
        // Text taken out.
        edit(&journal, "The garden", &Change::Replace { old: "\nBeans in the second.", new: "" }).unwrap();
        assert_eq!(garden(&dir), stamped);
    }

    #[test]
    fn a_note_shared_on_the_web_is_read_but_not_changed() {
        let (dir, journal) = journal();
        fs::create_dir_all(dir.path().join(".todayd")).unwrap();
        fs::write(dir.path().join(todayd_core::share::SHARED_PATH), todayd_core::share::shared_file(&["garden".to_owned()])).unwrap();
        assert!(read(&journal, "The garden").unwrap().contains("Tomatoes"));
        for change in [Change::Replace { old: "Tomatoes", new: "Leeks" }, Change::Whole("All new.")] {
            let refused = edit(&journal, "The garden", &change).unwrap_err();
            assert!(refused.contains("shared on the web"), "{refused}");
        }
        assert_eq!(garden(&dir), GARDEN);
        // Another note is changed as ever.
        edit(&journal, "Recipes", &Change::Whole("Stew.")).unwrap();
    }

    #[test]
    fn a_replacement_needs_its_text_exactly_once() {
        let (dir, journal) = journal();
        assert!(edit(&journal, "The garden", &Change::Replace { old: "Potatoes", new: "x" }).unwrap_err().contains("doesn't have that text"));
        assert!(edit(&journal, "The garden", &Change::Replace { old: "## ", new: "### " }).unwrap_err().contains("in 2 places"));
        // The front matter and New aren't the document's to change.
        assert!(edit(&journal, "The garden", &Change::Replace { old: "Bought seeds", new: "x" }).is_err());
        assert!(edit(&journal, "The garden", &Change::Replace { old: "color: green", new: "x" }).is_err());
        assert_eq!(garden(&dir), GARDEN);
    }

    #[test]
    fn a_whole_document_keeps_the_front_matter_and_new() {
        let (dir, journal) = journal();
        edit(&journal, "The garden", &Change::Whole("> Only herbs now.\n\n## Herbs\nBasil.")).unwrap();
        assert_eq!(garden(&dir), format!("---\ntitle: The garden\nstatus: active\ncolor: green\nupdated: {}\n---\n\n## New\n- [Bought seeds](../2026-11-15.md#09:10)\n\n> Only herbs now.\n\n## Herbs\nBasil.\n", todayd_core::notes::today()));
        assert_eq!(edit(&journal, "The garden", &Change::Whole("> Only herbs now.\n\n## Herbs\nBasil.\n")).unwrap(), "The garden already reads so; nothing was changed.");
    }

    #[test]
    fn a_file_with_other_line_endings_is_read_and_not_changed() {
        let (dir, journal) = journal();
        let crlf = GARDEN.replace('\n', "\r\n");
        fs::write(dir.path().join("notes/garden.md"), &crlf).unwrap();
        assert!(!read(&journal, "The garden").unwrap().contains('\r'));
        assert!(edit(&journal, "The garden", &Change::Replace { old: "A spade.", new: "A rake." }).unwrap_err().contains("line endings"));
        assert_eq!(garden(&dir), crlf);
    }

    #[test]
    fn a_new_note_gets_its_title_and_its_document() {
        let (dir, journal) = journal();
        assert_eq!(create(&journal, "Trips", Some("## Lisbon\nIn May."), None).unwrap(), "Created the note Trips.");
        assert_eq!(read(&journal, "Trips").unwrap(), "## Lisbon\nIn May.\n");
        let file = fs::read_to_string(dir.path().join("notes/Trips.md")).unwrap();
        assert!(file.starts_with("---\n") && file.contains("status: active") && !file.contains("kind:"), "{file}");

        assert_eq!(create(&journal, "Reading", None, None).unwrap(), "Created the note Reading.");
        assert_eq!(read(&journal, "Reading").unwrap(), "Reading has nothing written yet.");
        assert_eq!(list(&journal).unwrap(), "Reading\nRecipes (archived)\nThe garden\nTrips");
    }

    #[test]
    fn a_title_that_is_taken_or_cant_be_one_makes_nothing() {
        let (dir, journal) = journal();
        assert!(create(&journal, "the garden", Some("x"), None).unwrap_err().contains("already"));
        assert!(create(&journal, "recipes", None, None).unwrap_err().contains("already"));
        assert!(create(&journal, "a/b", None, None).is_err());
        assert!(create(&journal, "  ", None, None).is_err());
        assert_eq!(fs::read_dir(dir.path().join("notes")).unwrap().count(), 2);
    }

    #[test]
    fn a_note_linked_by_its_title_is_written_by_its_file_and_the_documents_own_links_stay() {
        let dir = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        fs::write(dir.path().join("notes/Peak list.md"), "---\ntitle: Peaks to climb\nstatus: active\n---\nRope.\n").unwrap();
        fs::write(dir.path().join("notes/Trips.md"), "---\nstatus: active\n---\nMine: [peaks](Peaks%20to%20climb.md).\n").unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        let said = edit(&journal, "Trips", &Change::Replace { old: "Mine:".into(), new: "See [the list](notes/Peaks%20to%20climb.md#Gear) and [x](Nothing.md). Mine:".into() }).unwrap();
        assert!(said.starts_with("Changed Trips. The link `notes/Peaks%20to%20climb.md#Gear` was written as `Peak%20list.md#Gear`") && said.contains("`Nothing.md` names no note"), "{said}");
        assert!(fs::read_to_string(dir.path().join("notes/Trips.md")).unwrap().ends_with("See [the list](Peak%20list.md#Gear) and [x](Nothing.md). Mine: [peaks](Peaks%20to%20climb.md).\n"));
        create(&journal, "Gear", Some("From [the list](Peaks%20to%20climb.md).\n"), None).unwrap();
        assert!(fs::read_to_string(dir.path().join("notes/Gear.md")).unwrap().ends_with("From [the list](Peak%20list.md).\n"));
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let said = crate::post::add_entry(&journal, "2026-12-01", now, "Packed per [the list](notes/Peaks%20to%20climb.md).").unwrap();
        assert!(said.contains("was written as `notes/Peak%20list.md`"), "{said}");
        assert!(fs::read_to_string(dir.path().join("2026-12-01.md")).unwrap().contains("Packed per [the list](notes/Peak%20list.md)."));
    }
}
