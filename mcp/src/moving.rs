//! A move of part of one note's document into another's: what the pod's
//! agent does with `move_content` (`pod/src/agent/notes.rs`), on the
//! journal's files. On the pod a model's call of its own picks the items
//! that move; here the caller is the model, so the first call lists the
//! document item by item (`notes::pieces`) and the second names those that
//! move by their numbers. The rest is the core's, word for word as on the
//! pod: the items go under their own headings in the other note
//! (`notes::with_pieces`) and out of the first (`merge::removals`).
//!
//! With `--drafts` both changes wait as the agent's suggestions, the
//! removals one by one, so a removal rejected leaves that item in both
//! notes; into an empty document the items are written at once, as on the
//! pod. Without it both notes are written.

use std::hash::{DefaultHasher, Hash, Hasher};

use todayd_core::{
    journal::{Journal, LineEnding, Note},
    merge,
    notes::{self, Piece},
};

use crate::note::{named, page_link, unsettled};

/// The most of one item shown in the list, in characters, as the pod
/// shows its model.
const MAX_ITEM: usize = 1_500;

/// The two notes of a move, read: each one's document as its page has it,
/// and its file's mtime.
struct Read {
    from: Note,
    to: Note,
    source: String,
    source_seen: Option<u64>,
    dest: String,
    dest_seen: Option<u64>,
}

/// Reads the notes titled `from` and `to` for a move, or says why nothing
/// can move between them.
fn read(journal: &Journal, from: &str, to: &str) -> Result<Read, String> {
    let (from, to) = (named(journal, from)?, named(journal, to)?);
    if from.name == to.name {
        return Err("That's the same note.".into());
    }
    for note in [&from, &to] {
        // As a change to its document (`note::edit`; share-note.md, SHARE-5).
        if todayd_core::share::is_shared(journal.root(), &note.name) {
            return Err(format!("{} is shared on the web by a link, so only the user changes it, in Todayd: a change here would be published unread.", note.title));
        }
        if let Some(why) = unsettled(journal, note) {
            return Err(why);
        }
    }
    let page = |note: &Note| -> Result<(String, Option<u64>), String> {
        let read = journal.read_note(&note.name).map_err(|e| e.message)?;
        // A document goes back among its front matter with `\n` (`notes::with_document`).
        if read.file.line_ending != LineEnding::Lf {
            return Err(format!("{} has Windows line endings; it can be read here, but not changed.", note.title));
        }
        Ok((read.file.content, read.file.mtime))
    };
    let ((source, source_seen), (dest, dest_seen)) = (page(&from)?, page(&to)?);
    if notes::pieces(notes::content(&source)).is_empty() {
        return Err(format!("{}'s document is empty: nothing to move.", from.title));
    }
    Ok(Read { from, to, source, source_seen, dest, dest_seen })
}

/// A word for document `doc` as it was listed: a second call that names
/// items by their numbers gives it back, so a document changed in between
/// isn't cut by numbers that are no longer its own.
fn word(doc: &str) -> String {
    let mut hasher = DefaultHasher::new();
    doc.hash(&mut hasher);
    format!("{:08x}", hasher.finish() as u32)
}

/// The document of the note titled `from` item by item, numbered, each
/// with the heading it is under: what a move to the note titled `to` picks
/// from. It changes nothing.
pub fn list(journal: &Journal, from: &str, to: &str) -> Result<String, String> {
    let read = read(journal, from, to)?;
    let parts = notes::pieces(notes::content(&read.source));
    let listed = word(&read.source);
    let mut out = format!("{}'s document, in {} {}. Call `move_content` again with `items`, the numbers of those to move to {}, and `listed` \"{listed}\". Judge every item on its own, as a list often mixes kinds: name one whose subject is what moves, not one that mentions it in passing.\n\n<items>\n", read.from.title, parts.len(), if parts.len() == 1 { "item" } else { "items" }, read.to.title);
    for (i, part) in parts.iter().enumerate() {
        let mut shown = part.text.clone();
        if shown.len() > MAX_ITEM {
            let mut end = MAX_ITEM;
            while !shown.is_char_boundary(end) {
                end -= 1;
            }
            shown.truncate(end);
            shown.push_str(" (…)");
        }
        let under = if part.heading().is_empty() { String::new() } else { format!(" under=\"{}\"", part.heading().trim_start_matches('#').trim().replace('"', "'")) };
        out.push_str(&format!("<item n=\"{}\"{under}>\n{shown}\n</item>\n", i + 1));
    }
    out.push_str(&format!("</items>\nlisted: {listed}"));
    Ok(out)
}

/// `content` under a document's summary `lead` (`notes::split_lead`), a
/// blank line between them.
fn under_lead(lead: &str, content: &str) -> String {
    match lead.is_empty() || content.is_empty() || lead.ends_with("\n\n") {
        true => format!("{lead}{content}"),
        false => format!("{}\n\n{content}", lead.trim_end_matches('\n')),
    }
}

/// Moves the items numbered `items` (from 1, as `list` gave them with the
/// word `listed`) from the note titled `from` to the one titled `to`, and
/// says where they are and what waits. With `drafts`, the agent's name,
/// the changes wait as its suggestions, but into an empty document.
pub fn moved(journal: &Journal, from: &str, to: &str, items: &[u64], listed: &str, drafts: Option<&str>) -> Result<String, String> {
    let read = read(journal, from, to)?;
    let (from, to) = (&read.from, &read.to);
    if listed.trim().trim_matches('"') != word(&read.source) {
        return Err(format!("{}'s document isn't as it was listed (`listed`): it changed since, or wasn't listed. Call `move_content` without `items` for its items as they are now.", from.title));
    }
    let (lead, content) = notes::split_lead(&read.source);
    let parts = notes::pieces(content);
    if let Some(n) = items.iter().find(|n| !(1..=parts.len() as u64).contains(n)) {
        return Err(format!("{} has no item {n}: its items are 1 to {}.", from.title, parts.len()));
    }
    let mut picked: Vec<usize> = items.iter().map(|n| *n as usize - 1).collect();
    picked.sort_unstable();
    picked.dedup();
    if picked.is_empty() {
        return Err("`items` names no item to move.".into());
    }
    let moving: Vec<Piece> = picked.into_iter().map(|i| parts[i].clone()).collect();
    // Under its headings where the other document has them (`notes::with_pieces`), its summary as it is.
    let (dest_lead, dest_content) = notes::split_lead(&read.dest);
    let empty = dest_content.trim().is_empty();
    let joined = under_lead(dest_lead, &notes::with_pieces(dest_content, &moving));
    let n = moving.len();
    let mut suggested = false;
    let mut waiting = 0;
    match drafts {
        // Into a document with text: for the user to approve, as any change to it.
        Some(agent) if !empty => {
            let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            merge::drafted(journal.root(), &notes::path(&to.name), todayd_core::local::AGENT, agent, &at, &read.dest, &joined).map_err(|e| e.to_string())?;
            suggested = true;
        }
        _ => {
            journal.write_note(&to.name, &joined, read.dest_seen, false).map_err(|e| if e.kind == "conflict" { format!("{} changed on disk meanwhile; nothing was moved.", to.title) } else { e.message })?;
        }
    }
    match drafts {
        // Out of where they were: each removal a suggestion of its own.
        Some(agent) => {
            let conflicts = merge::removals(&read.source, &moving);
            waiting = conflicts.len();
            if waiting > 0 {
                let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                merge::save(journal.root(), &merge::Conflicts { file: notes::path(&from.name), device: agent.to_owned(), at, by: Some(todayd_core::local::AGENT.to_owned()), asked_in: None, conflicts }).map_err(|e| e.to_string())?;
            }
        }
        None => {
            let left = under_lead(lead, &notes::without_items(content, &moving));
            if let Err(e) = journal.write_note(&from.name, &left, read.source_seen, false) {
                return Err(format!("The {} now in {}, but {} couldn't be written ({}) and still has {}: take {} out of it with `edit_note`.", if n == 1 { "item is" } else { "items are" }, to.title, from.title, e.message, if n == 1 { "it" } else { "them" }, if n == 1 { "it" } else { "them" }));
            }
        }
    }
    let mut out = format!("Moved to {}: {n} {}{}.", to.title, if n == 1 { "item" } else { "items" }, if suggested { " (as suggestions there, its document having text)" } else { "" });
    match drafts {
        Some(_) => out.push_str(&format!(" Their removal from {} waits for the user on its page ({waiting} {}); a removal they reject leaves that item in both notes. Tell the user what waits where.", from.title, if waiting == 1 { "change" } else { "changes" })),
        None => out.push_str(&format!(" They are out of {}.", from.title)),
    }
    out.push_str(&format!(" The notes' pages: {} and {}.", page_link(&to.name, &to.title), page_link(&from.name, &from.title)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TRIP: &str = "---\ntitle: The trip\nstatus: active\n---\n\n> Where we go and what we take.\n\n## Plan\n\n- Ferry on Friday ([booked](../2026-11-15.md#09:10))\n- Hike on Saturday\n\n## Gear\n\n- A tent\n- Two stoves\n\nBoots are at the cobbler's.\n";
    const GEAR: &str = "---\nstatus: active\n---\n\n## Gear\n\n- A lamp\n";

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("notes")).unwrap();
        fs::write(dir.path().join("notes/trip.md"), TRIP).unwrap();
        fs::write(dir.path().join("notes/Gear.md"), GEAR).unwrap();
        fs::write(dir.path().join("notes/Empty.md"), "---\nstatus: active\n---\n").unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn file(dir: &tempfile::TempDir, name: &str) -> String {
        fs::read_to_string(dir.path().join(format!("notes/{name}.md"))).unwrap()
    }

    /// The word a list of `from`'s items ends with.
    fn listed(journal: &Journal, from: &str, to: &str) -> String {
        list(journal, from, to).unwrap().rsplit_once("listed: ").unwrap().1.to_owned()
    }

    #[test]
    fn a_documents_items_are_listed_with_their_headings_and_nothing_changes() {
        let (dir, journal) = journal();
        let said = list(&journal, "The trip", "Gear").unwrap();
        assert!(said.starts_with("The trip's document, in 5 items. Call `move_content` again with `items`, the numbers of those to move to Gear, and `listed` \""), "{said}");
        // The summary is no item; a list's items are one each.
        assert!(said.contains("<items>\n<item n=\"1\" under=\"Plan\">\n- Ferry on Friday ([booked](../2026-11-15.md#09:10))\n</item>\n<item n=\"2\" under=\"Plan\">\n- Hike on Saturday\n</item>\n<item n=\"3\" under=\"Gear\">\n- A tent\n</item>\n"), "{said}");
        assert!(said.contains("<item n=\"5\" under=\"Gear\">\nBoots are at the cobbler's.\n</item>\n</items>\nlisted: "), "{said}");
        assert_eq!((file(&dir, "trip"), file(&dir, "Gear")), (TRIP.to_owned(), GEAR.to_owned()));
    }

    #[test]
    fn items_move_under_their_heading_and_out_of_where_they_were() {
        let (dir, journal) = journal();
        let word = listed(&journal, "The trip", "Gear");
        let said = moved(&journal, "The trip", "gear", &[4, 3, 5, 3], &word, None).unwrap();
        assert_eq!(said, "Moved to Gear: 3 items. They are out of The trip. The notes' pages: [Gear](notes/Gear.md) and [The trip](notes/trip.md).");
        let today = notes::today();
        // Word for word, at the end of the heading the other note has; the heading left empty goes.
        assert_eq!(file(&dir, "Gear"), format!("---\nstatus: active\nupdated: {today}\n---\n\n## Gear\n\n- A lamp\n- A tent\n- Two stoves\n\nBoots are at the cobbler's.\n"));
        assert_eq!(file(&dir, "trip"), format!("---\ntitle: The trip\nstatus: active\nupdated: {today}\n---\n\n> Where we go and what we take.\n\n## Plan\n\n- Ferry on Friday ([booked](../2026-11-15.md#09:10))\n- Hike on Saturday\n"));
        // Into an empty document, with its heading and its link.
        let word = listed(&journal, "The trip", "Empty");
        moved(&journal, "The trip", "Empty", &[1], &word, None).unwrap();
        assert!(file(&dir, "Empty").ends_with("---\n\n## Plan\n\n- Ferry on Friday ([booked](../2026-11-15.md#09:10))\n"), "{}", file(&dir, "Empty"));
        assert!(file(&dir, "trip").ends_with("## Plan\n\n- Hike on Saturday\n"));
    }

    #[test]
    fn for_the_apps_agent_a_move_waits_as_suggestions_on_both_notes() {
        let (dir, journal) = journal();
        let word = listed(&journal, "The trip", "Gear");
        let said = moved(&journal, "The trip", "Gear", &[3, 5], &word, Some("Otis")).unwrap();
        assert_eq!(said, "Moved to Gear: 2 items (as suggestions there, its document having text). Their removal from The trip waits for the user on its page (2 changes); a removal they reject leaves that item in both notes. Tell the user what waits where. The notes' pages: [Gear](notes/Gear.md) and [The trip](notes/trip.md).");
        assert_eq!((file(&dir, "trip"), file(&dir, "Gear")), (TRIP.to_owned(), GEAR.to_owned()));
        let into = merge::pending(dir.path(), "notes/Gear.md").unwrap();
        assert_eq!(into.len(), 1);
        assert_eq!((into[0].1.by.as_deref(), into[0].1.device.as_str()), (Some("a1"), "Otis"));
        assert!(into[0].1.conflicts.iter().any(|c| c.other.contains("- A tent")) && into[0].1.conflicts.iter().any(|c| c.other.contains("Boots are at the cobbler's.")), "{:?}", into[0].1.conflicts);
        // Each removal is a suggestion of its own, found in the document as its page has it.
        let out = merge::pending(dir.path(), "notes/trip.md").unwrap();
        assert_eq!(out.len(), 1);
        let removals = &out[0].1.conflicts;
        assert_eq!(removals.iter().map(|c| (c.block.as_str(), c.kept.as_str(), c.other.as_str())).collect::<Vec<_>>(), [("## Gear", "\n- A tent", ""), ("## Gear", "\nBoots are at the cobbler's.", "")]);
        let page = journal.read_note("trip").unwrap().file.content;
        assert!(removals.iter().all(|c| merge::locate(&page, &c.block, &c.kept).is_some()));
        // Neither note is settled now: nothing more moves until the user has answered.
        let refused = list(&journal, "The trip", "Empty").unwrap_err();
        assert!(refused.contains("2 changes waiting for the user's approval"), "{refused}");
    }

    #[test]
    fn into_an_empty_document_the_items_are_written_and_only_their_removal_waits() {
        let (dir, journal) = journal();
        let word = listed(&journal, "The trip", "Empty");
        let said = moved(&journal, "The trip", "Empty", &[2], &word, Some("Otis")).unwrap();
        assert!(said.starts_with("Moved to Empty: 1 item. Their removal from The trip waits for the user on its page (1 change)"), "{said}");
        assert!(file(&dir, "Empty").ends_with("---\n\n## Plan\n\n- Hike on Saturday\n"), "{}", file(&dir, "Empty"));
        assert_eq!(file(&dir, "trip"), TRIP);
        assert!(merge::pending(dir.path(), "notes/Empty.md").unwrap().is_empty());
        assert_eq!(merge::pending(dir.path(), "notes/trip.md").unwrap()[0].1.conflicts.len(), 1);
    }

    #[test]
    fn a_move_is_refused_between_unsettled_or_shared_notes_by_stale_numbers_or_with_nothing_to_move() {
        let (dir, journal) = journal();
        let word = listed(&journal, "The trip", "Gear");
        assert_eq!(list(&journal, "The trip", "trip").unwrap_err(), "That's the same note.");
        assert!(list(&journal, "The trip", "Nowhere").unwrap_err().starts_with("No note is titled Nowhere."));
        assert_eq!(list(&journal, "Empty", "Gear").unwrap_err(), "Empty's document is empty: nothing to move.");
        assert_eq!(moved(&journal, "The trip", "Gear", &[6], &word, None).unwrap_err(), "The trip has no item 6: its items are 1 to 5.");
        assert_eq!(moved(&journal, "The trip", "Gear", &[0], &word, None).unwrap_err(), "The trip has no item 0: its items are 1 to 5.");
        assert_eq!(moved(&journal, "The trip", "Gear", &[], &word, None).unwrap_err(), "`items` names no item to move.");
        assert!(moved(&journal, "The trip", "Gear", &[1], "", None).unwrap_err().contains("isn't as it was listed"));
        // A log waiting in New: merged first.
        fs::write(dir.path().join("notes/Gear.md"), GEAR.replace("---\n\n", "---\n\n## New\n\n- [A lamp](../2026-11-15.md#09:10)\n\n")).unwrap();
        assert!(list(&journal, "The trip", "Gear").unwrap_err().starts_with("Gear has 1 log waiting in New"));
        fs::write(dir.path().join("notes/Gear.md"), GEAR).unwrap();
        // The document changed since it was listed.
        fs::write(dir.path().join("notes/trip.md"), TRIP.replace("- A tent\n", "")).unwrap();
        assert!(moved(&journal, "The trip", "Gear", &[3], &word, None).unwrap_err().contains("isn't as it was listed"));
        fs::write(dir.path().join("notes/trip.md"), TRIP).unwrap();
        fs::create_dir_all(dir.path().join(".todayd")).unwrap();
        fs::write(dir.path().join(todayd_core::share::SHARED_PATH), todayd_core::share::shared_file(&["Gear".to_owned()])).unwrap();
        assert!(list(&journal, "The trip", "Gear").unwrap_err().contains("shared on the web"));
        assert_eq!((file(&dir, "trip"), file(&dir, "Gear")), (TRIP.to_owned(), GEAR.to_owned()));
    }
}
