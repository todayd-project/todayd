//! What is read of the days: one day's log whole, and a search by words
//! over the days and the notes, as the app's search finds them.

use std::{
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use todayd_core::{
    journal::{self, Journal},
    memory,
    search::{self, Found, Kind, Piece, Query, SearchIndex},
    settings,
};

/// Tries at opening the index, a tenth of a second apart: another session's
/// server may be searching (an index has one writer).
const OPEN_TRIES: usize = 30;

/// The most facts a search gives, as the pod's agent's search does.
const FACTS_MOST: usize = 6;

/// The day `date`'s file as it is written: its sections, and its entries
/// and their replies under their marker lines.
pub fn day(journal: &Journal, date: &str) -> Result<String, String> {
    let note = journal.read_day(date).map_err(|e| e.message)?;
    if note.content.trim().is_empty() {
        return Ok(format!("{date} has nothing written."));
    }
    Ok(note.content.replace("\r\n", "\n"))
}

/// The entries and sections of the days, and the sections of the notes,
/// that have the words of `query`, at most `limit` of each; a time said in
/// it (`last week`) is the days to look in. The index is this server's
/// own, under `cache`: the app keeps its own open while it runs.
pub fn search(journal: &Journal, cache: &Path, query: &str, limit: usize) -> Result<String, String> {
    let root = journal.root();
    let settings = settings::read(root);
    let today = journal::today(settings.day_start);
    let parsed = Query::with_dates(query, journal::parse_date(&today).map_err(|e| e.message)?, settings.week_start);
    if parsed.is_empty() {
        return Err("`query` has no words to search for.".into());
    }
    let (days, notes) = {
        // Open for this search only, so a server left running in another
        // session doesn't keep the next one out.
        let index = open(&index_dir(cache, root), root)?.with_link_index(journal);
        index.catch_up().map_err(|e| e.message)?;
        let hits = index.search(&parsed, &today, limit).map_err(|e| e.message)?;
        (search::show(root, &hits, &parsed, &today), index.notes(&parsed, limit).map_err(|e| e.message)?)
    };
    // The facts I had the agent memorize (`remember`), found by any of the words, as the pod's agent's search finds them:
    // past the size a run is given Facts whole at (`memory::FACTS_GIVEN`), this is how one is looked up.
    let facts = search::more::facts(root, &parsed, true, FACTS_MOST.min(limit));
    if days.is_empty() && notes.is_empty() && facts.is_empty() {
        return Ok("Nothing found.".into());
    }
    let mut out = String::new();
    if !days.is_empty() {
        out.push_str("In the days (read one with `read_day`):\n");
        for found in &days {
            out.push_str(&format!("- {}, {}{}: {}\n", found.date, part(found), if found.partial { " (some of the words)" } else { "" }, line(&found.snippet)));
        }
    }
    if !notes.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("In the notes (read one with `read_note`):\n");
        for found in &notes {
            let under = if found.heading.is_empty() { String::new() } else { format!(", under {}", found.heading) };
            out.push_str(&format!("- {}{}{}: {}\n", found.title, under, if found.archived { " (archived)" } else { "" }, line(&found.snippet)));
        }
    }
    if !facts.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("In the facts I had memorized ({}; each line as `remember` takes it to change or forget it):\n", memory::link(memory::FACTS)));
        for fact in &facts {
            // Without its source link, as a run's prompt gives Facts.
            out.push_str(&format!("{}\n", memory::without_sources(&fact.bullet).trim_end()));
        }
    }
    Ok(out)
}

/// Which part of its day a result is.
fn part(found: &Found) -> String {
    match found.kind {
        Kind::Entry => format!("entry {}", found.title),
        Kind::Section => format!("section {}", found.title),
        _ => "the top of the day".into(),
    }
}

/// A snippet on one line.
fn line(snippet: &[Piece]) -> String {
    let text: String = snippet.iter().map(|piece| piece.text.as_str()).collect();
    text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ")
}

fn open(dir: &Path, root: &Path) -> Result<SearchIndex, String> {
    for _ in 1..OPEN_TRIES {
        match SearchIndex::open(dir, root) {
            Err(e) if e.kind == "busy" => thread::sleep(Duration::from_millis(100)),
            other => return other.map_err(|e| e.message),
        }
    }
    SearchIndex::open(dir, root).map_err(|e| e.message)
}

/// The folder of the index of the journal at `root`: one per journal,
/// named by its path.
fn index_dir(cache: &Path, root: &Path) -> PathBuf {
    let key: String = root.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    cache.join("search").join(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const LOG: &str = "# Sunday\n\n<!-- entry 09:10 -->\nStandup notes.\n\n<!-- entry 14:32 -->\nThe migration is running.\n<!-- reply 14:40 -->\nHalf way.\n";

    fn journal() -> (tempfile::TempDir, Journal, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::write(root.join("2026-11-15.md"), LOG).unwrap();
        fs::write(root.join("2026-11-16.md"), "<!-- entry 08:00 -->\nPlanted the tomatoes.\n").unwrap();
        fs::write(root.join("notes/Garden.md"), "---\nstatus: active\n---\n> What grows where.\n\n## Beds\nTomatoes in the first bed.\n").unwrap();
        let journal = Journal::open(&root).unwrap();
        let cache = dir.path().join("cache");
        (dir, journal, cache)
    }

    #[test]
    fn a_day_is_read_whole_as_written() {
        let (_dir, journal, _cache) = journal();
        assert_eq!(day(&journal, "2026-11-15").unwrap(), LOG);
        assert_eq!(day(&journal, "2026-11-14").unwrap(), "2026-11-14 has nothing written.");
        assert!(day(&journal, "yesterday").is_err());
    }

    #[test]
    fn a_search_finds_entries_and_note_sections_by_their_words() {
        let (_dir, journal, cache) = journal();
        let found = search(&journal, &cache, "tomatoes", 10).unwrap();
        assert!(found.contains("- 2026-11-16, entry 08:00: Planted the tomatoes."), "{found}");
        assert!(found.contains("- Garden, under Beds: "), "{found}");
        assert!(!found.contains("migration"), "{found}");

        // A reply's words find its entry; only the days have them.
        let found = search(&journal, &cache, "half way", 10).unwrap();
        assert!(found.starts_with("In the days") && found.contains("- 2026-11-15, entry 14:32: "), "{found}");
        assert!(!found.contains("In the notes"), "{found}");

        assert_eq!(search(&journal, &cache, "submarine", 10).unwrap(), "Nothing found.");
        assert!(search(&journal, &cache, "  ", 10).is_err());
    }

    #[test]
    fn a_search_finds_the_facts_i_had_memorized() {
        let (_dir, journal, cache) = journal();
        fs::create_dir(journal.root().join("memory")).unwrap();
        fs::write(journal.root().join("memory/Facts.md"), "- The locker code is 4411 ([from](../2026-11-15.md#09:10))\n- The router's page is at 192.0.2.1\n").unwrap();
        let found = search(&journal, &cache, "locker code", 10).unwrap();
        assert_eq!(found, "In the facts I had memorized ([Facts](memory/Facts.md); each line as `remember` takes it to change or forget it):\n- The locker code is 4411\n");
        // After what the days have.
        fs::write(journal.root().join("2026-11-17.md"), "<!-- entry 10:00 -->\nReset the router.\n").unwrap();
        let found = search(&journal, &cache, "router", 10).unwrap();
        assert!(found.starts_with("In the days") && found.ends_with("\n\nIn the facts I had memorized ([Facts](memory/Facts.md); each line as `remember` takes it to change or forget it):\n- The router's page is at 192.0.2.1\n"), "{found}");
    }

    #[test]
    fn a_search_finds_what_was_written_since_the_last_one() {
        let (_dir, journal, cache) = journal();
        assert_eq!(search(&journal, &cache, "harvest", 10).unwrap(), "Nothing found.");
        fs::write(journal.root().join("2026-11-17.md"), "<!-- entry 10:00 -->\nFirst harvest.\n").unwrap();
        assert!(search(&journal, &cache, "harvest", 10).unwrap().contains("- 2026-11-17, entry 10:00: First harvest."));
        // The index is outside the journal.
        assert!(cache.join("search").is_dir());
        assert!(!journal.root().join("search").exists());
    }
}
