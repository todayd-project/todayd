//! What is suggested for my text on today, and never written: a change to
//! lines of mine (the edit-text guide) and the deletion of a reply, an
//! entry's text or a whole thread (the delete-posts guide).
//!
//! As the pod's agent's tools do (`pod/src/agent/tools/edit.rs`,
//! `delete.rs`), from the same code (`todayd_core::suggestions`): the day's
//! file stays as it is, and the suggestion is kept beside the journal's
//! files (`.todayd/conflicts/`), my lines against the agent's, where the
//! app shows it on the day as a diff to approve or reject, or a deletion
//! to confirm. The pod keeps a run's suggestions with its answer; here
//! each is kept as it is made, with or without `--drafts`: a day's text is
//! mine, and changes only by my hand.

use todayd_core::{
    daylog::DayLog,
    journal::Journal,
    local,
    merge::Conflict,
    suggestions::{self, What},
};

/// Whose a suggestion is when the server wasn't given a name (`--drafts`):
/// Claude's, in a project of mine, as its posts are marked (`post::VIA`).
const UNNAMED: &str = "Claude";

/// Suggests replacing `old`, text of mine on `today` found once, with
/// `new`, and says so. `thread` is the time of the entry asked in: the
/// text is looked for in its thread first, and the app points from it to
/// the suggestion.
pub fn edit(journal: &Journal, today: &str, drafts: Option<&str>, thread: Option<&str>, old: &str, new: &str) -> Result<String, String> {
    if let Some(why) = suggestions::edit_refused(old, new) {
        return Err(why);
    }
    let day = day(journal, today)?;
    let asked = asked_in(&day, today, thread)?;
    let block = asked.as_ref().map_or("", |(block, _)| block.as_str());
    let edit = suggestions::edit(&day, block, old, new)?;
    keep(journal, today, &day, drafts, asked.as_ref().map(|(_, created)| created.as_str()), edit.conflict)?;
    Ok("Suggested. It shows on the user's text in Todayd as a diff to approve or reject, and their text stays as it is until they approve. Say that it waits for them there, never that the text is changed.".into())
}

/// Suggests deleting a post of `today`, named by its `marker` line and the
/// first words of its text (`starts`), and says so. `what` is `reply`,
/// `entry` or `thread`.
pub fn delete(journal: &Journal, today: &str, drafts: Option<&str>, thread: Option<&str>, what: &str, marker: &str, starts: &str) -> Result<String, String> {
    let what = What::named(what.trim()).ok_or("`what` is reply, entry or thread.")?;
    let marker = marker.trim();
    if !marker.starts_with("<!-- ") {
        return Err("`marker` is the post's marker line, as <!-- reply 09:05 -->.".into());
    }
    let day = day(journal, today)?;
    let asked = asked_in(&day, today, thread)?;
    let conflict = suggestions::deletion(&day, what, marker, starts.trim())?;
    keep(journal, today, &day, drafts, asked.as_ref().map(|(_, created)| created.as_str()), conflict)?;
    Ok("Suggested. The user is asked in Todayd to confirm it, and nothing is deleted until they do. Say that it waits for them there, never that it is deleted.".into())
}

/// Today's file, which a suggestion is found in.
fn day(journal: &Journal, today: &str) -> Result<String, String> {
    let file = journal.read_day(today).map_err(|e| e.message)?;
    if file.mtime.is_none() {
        return Err("Today has no file yet.".into());
    }
    Ok(file.content)
}

/// The thread asked in, named by its entry's time (`14:30`; the last of
/// that minute): its entry's marker line, where text is looked for first,
/// and its created time, which the app points from. `None` when none is
/// named.
fn asked_in(day: &str, today: &str, thread: Option<&str>) -> Result<Option<(String, String)>, String> {
    let Some(time) = thread.map(str::trim) else { return Ok(None) };
    let log = DayLog::parse(day);
    // A time on another calendar date is written with its date; the time alone names it too (`post::find`).
    let named = |created: &str| created == time || created.rsplit_once(' ').is_some_and(|(_, t)| t == time);
    match log.entries.iter().rfind(|entry| named(&entry.created)) {
        Some(entry) => Ok(Some((entry.marker.trim_end_matches(['\n', '\r']).to_owned(), entry.created.clone()))),
        None => Err(format!("{today} has no entry at {time}: `thread` is the time of the entry asked in. Its entries: {}.", log.entries.iter().map(|e| e.created.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// Keeps a suggestion for today beside the journal's files, by the agent
/// named `drafts`.
fn keep(journal: &Journal, today: &str, day: &str, drafts: Option<&str>, asked_in: Option<&str>, conflict: Conflict) -> Result<(), String> {
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    suggestions::keep(journal.root(), &format!("{today}.md"), day, local::AGENT, drafts.unwrap_or(UNNAMED), &at, asked_in, conflict).map_err(|e| e.to_string())?.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use todayd_core::merge::{self, Conflicts};

    const TODAY: &str = "2026-11-18";
    const DAY: &str = "<!-- section week plugin=weekly-todo -->\n## This week\n- [ ] taxes\n\n<!-- section market plugin=stocks -->\n## Market\nUp a little.\n\n<!-- entry 09:00 -->\nPlanted the tomatoes.\nA long second line, which rambles.\n<!-- reply 09:05 by a1 \"Otis\" via claude -->\nNoted.\n<!-- reply 09:06 -->\nTighten the second line.\n\n<!-- entry 10:00 -->\nPlanted the tomatoes.\nAlone here.\n";

    fn journal(day: Option<&str>) -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(day) = day {
            fs::write(dir.path().join(format!("{TODAY}.md")), day).unwrap();
        }
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn waiting(dir: &tempfile::TempDir) -> Vec<Conflicts> {
        merge::pending(dir.path(), &format!("{TODAY}.md")).unwrap().into_iter().map(|(_, kept)| kept).collect()
    }

    fn read(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(dir.path().join(format!("{TODAY}.md"))).unwrap()
    }

    #[test]
    fn a_change_to_my_text_waits_beside_the_day_and_the_day_stays() {
        let (dir, journal) = journal(Some(DAY));
        let said = edit(&journal, TODAY, Some("Otis"), Some("09:00"), "long second line, which rambles", "short second line").unwrap();
        assert!(said.starts_with("Suggested. It shows on the user's text in Todayd as a diff"), "{said}");
        assert_eq!(read(&dir), DAY);
        let kept = waiting(&dir);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].file.as_str(), kept[0].by.as_deref(), kept[0].device.as_str(), kept[0].asked_in.as_deref()), ("2026-11-18.md", Some("a1"), "Otis", Some("09:00")));
        let conflict = &kept[0].conflicts[0];
        assert_eq!((conflict.block.as_str(), conflict.kept.as_str(), conflict.other.as_str()), ("<!-- entry 09:00 -->", "A long second line, which rambles.\n", "A short second line.\n"));
        // Found in the day where the app will draw it.
        assert_eq!(merge::locate(DAY, &conflict.block, &conflict.kept), DAY.find("A long second line"));

        // Text in the thread asked in wins over the same elsewhere; a section of mine is in reach.
        edit(&journal, TODAY, Some("Otis"), Some("09:00"), "Planted the tomatoes.", "Planted six tomatoes.").unwrap();
        edit(&journal, TODAY, Some("Otis"), None, "- [ ] taxes", "- [x] taxes").unwrap();
        let kept = waiting(&dir);
        let of = |text: &str| kept.iter().find(|k| k.conflicts[0].kept == text).unwrap();
        assert_eq!((of("Planted the tomatoes.\n").conflicts[0].block.as_str(), of("Planted the tomatoes.\n").asked_in.as_deref()), ("<!-- entry 09:00 -->", Some("09:00")));
        assert_eq!((of("- [ ] taxes\n").conflicts[0].block.as_str(), of("- [ ] taxes\n").asked_in.as_deref()), ("<!-- section week plugin=weekly-todo -->", None));
        assert_eq!(kept.len(), 3);
        assert_eq!(read(&dir), DAY);
    }

    #[test]
    fn a_change_outside_the_app_is_a_suggestion_too() {
        let (dir, journal) = journal(Some(DAY));
        edit(&journal, TODAY, None, None, "Alone here.", "On its own here.").unwrap();
        let kept = waiting(&dir);
        assert_eq!((kept[0].by.as_deref(), kept[0].device.as_str()), (Some("a1"), "Claude"));
        assert_eq!(read(&dir), DAY);
    }

    #[test]
    fn a_change_that_names_no_text_of_mine_is_refused_and_nothing_is_kept() {
        let (dir, journal) = journal(Some(DAY));
        let refused = |thread: Option<&str>, old: &str, new: &str| edit(&journal, TODAY, Some("Otis"), thread, old, new).unwrap_err();
        assert!(refused(None, " ", "x").contains("old is the text to change"));
        assert!(refused(None, "Alone here.", "<!-- entry 11:00 -->\nsplit").contains("markers"));
        assert!(refused(None, "Alone here.", &"x".repeat(suggestions::MAX_NEW + 1)).contains("longer"));
        assert!(refused(None, "Nowhere at all", "x").contains("isn't on today"));
        assert!(refused(None, "Planted the tomatoes.", "x").contains("more than once"));
        assert!(refused(None, "Noted.", "x").contains("isn't my text"));
        assert!(refused(None, "Up a little.", "x").contains("its tool"));
        assert!(refused(None, "Alone here.", "Alone here.").contains("the same"));
        assert_eq!(refused(Some("11:00"), "Alone here.", "x"), "2026-11-18 has no entry at 11:00: `thread` is the time of the entry asked in. Its entries: 09:00, 10:00.");
        assert!(waiting(&dir).is_empty() && !dir.path().join(".todayd").exists());
        // Lines a suggestion waits on take no second one.
        edit(&journal, TODAY, Some("Otis"), None, "Alone here.", "On its own.").unwrap();
        assert!(refused(None, "Alone", "By itself").contains("already suggested"));
        assert_eq!(waiting(&dir).len(), 1);
        assert_eq!(read(&dir), DAY);

        let (_dir, empty) = super::tests::journal(None);
        assert_eq!(edit(&empty, TODAY, None, None, "x", "y").unwrap_err(), "Today has no file yet.");
    }

    #[test]
    fn a_deletion_waits_to_be_confirmed_and_the_day_stays() {
        let (dir, journal) = journal(Some(DAY));
        let said = delete(&journal, TODAY, Some("Otis"), Some("09:00"), "reply", " <!-- reply 09:06 --> ", "Tighten").unwrap();
        assert!(said.starts_with("Suggested. The user is asked in Todayd to confirm it"), "{said}");
        let kept = waiting(&dir);
        assert_eq!((kept[0].by.as_deref(), kept[0].device.as_str(), kept[0].asked_in.as_deref()), (Some("a1"), "Otis", Some("09:00")));
        // A deletion as the app knows one: no lines of its own, the day's from a marker on.
        assert_eq!((kept[0].conflicts[0].block.as_str(), kept[0].conflicts[0].kept.as_str(), kept[0].conflicts[0].other.as_str()), ("<!-- entry 09:00 -->", "<!-- reply 09:06 -->\nTighten the second line.\n\n", ""));

        // A whole thread, an agent's reply with it; it meets the reply's deletion, so that one is refused.
        assert!(delete(&journal, TODAY, Some("Otis"), None, "thread", "<!-- entry 09:00 -->", "Planted").unwrap_err().contains("already suggested"));
        delete(&journal, TODAY, None, None, "thread", "<!-- entry 10:00 -->", "Planted").unwrap();
        let kept = waiting(&dir);
        assert_eq!(kept.len(), 2);
        let unnamed = kept.iter().find(|k| k.device == "Claude").unwrap();
        assert_eq!((unnamed.by.as_deref(), unnamed.conflicts[0].kept.as_str()), (Some("a1"), "<!-- entry 10:00 -->\nPlanted the tomatoes.\nAlone here.\n"));
        // An entry's own text, its replies staying.
        let (dir2, other) = super::tests::journal(Some(DAY));
        delete(&other, TODAY, Some("Otis"), None, "entry", "<!-- entry 09:00 -->", "Planted").unwrap();
        assert_eq!(waiting(&dir2)[0].conflicts[0].kept, "Planted the tomatoes.\nA long second line, which rambles.\n");
        assert_eq!((read(&dir), read(&dir2)), (DAY.to_owned(), DAY.to_owned()));
    }

    #[test]
    fn a_deletion_that_names_no_post_is_refused() {
        let (dir, journal) = journal(Some(DAY));
        let refused = |what: &str, marker: &str, starts: &str| delete(&journal, TODAY, Some("Otis"), None, what, marker, starts).unwrap_err();
        assert_eq!(refused("day", "<!-- entry 09:00 -->", "Planted"), "`what` is reply, entry or thread.");
        assert!(refused("reply", "reply 09:06", "Tighten").starts_with("`marker` is the post's marker line"));
        assert!(refused("reply", "<!-- reply 09:07 -->", "Tighten").contains("no reply on today"));
        assert!(refused("entry", "<!-- entry 09:00 -->", "Watered").contains("no entry on today"));
        assert!(delete(&journal, TODAY, Some("Otis"), Some("11:00"), "thread", "<!-- entry 09:00 -->", "Planted").unwrap_err().contains("has no entry at 11:00"));
        assert!(waiting(&dir).is_empty());
        let (_dir, empty) = super::tests::journal(None);
        assert_eq!(delete(&empty, TODAY, None, None, "thread", "<!-- entry 09:00 -->", "x").unwrap_err(), "Today has no file yet.");
    }
}
