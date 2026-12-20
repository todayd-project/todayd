//! Recent searches (SRCH-3, docs/epics/search.md): `recent-searches.json`
//! in a folder the caller names (the app's config folder), so they are this
//! device's, across journals, and never synced. A search is remembered when
//! a result of it is opened, never saved by hand; the newest first.

use std::{fs, io, path::Path, sync::Mutex};

use serde::{Deserialize, Serialize};

use crate::journal;

pub const FILE_NAME: &str = "recent-searches.json";
/// How many are kept; the oldest go.
const KEPT: usize = 50;

/// One change at a time to the file (commands run on several threads).
static FILE: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
struct File {
    searches: Vec<String>,
}

/// The recent searches in `dir`, the newest first; none if the file is
/// missing or unreadable.
pub fn list(dir: &Path) -> Vec<String> {
    let _held = FILE.lock().unwrap();
    read(dir).searches
}

/// Remembers `query` as the newest search. The same search typed another
/// way (case, spaces) takes the earlier one's place. Returns them all.
pub fn record(dir: &Path, query: &str) -> io::Result<Vec<String>> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() {
        return Ok(list(dir));
    }
    change(dir, |searches| {
        searches.retain(|s| !same(s, &query));
        searches.insert(0, query);
        searches.truncate(KEPT);
    })
}

/// Forgets `query`. Returns the searches left.
pub fn forget(dir: &Path, query: &str) -> io::Result<Vec<String>> {
    change(dir, |searches| searches.retain(|s| !same(s, query)))
}

/// Forgets them all.
pub fn clear(dir: &Path) -> io::Result<()> {
    change(dir, Vec::clear).map(drop)
}

fn same(a: &str, b: &str) -> bool {
    let words = |s: &str| s.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    words(a) == words(b)
}

fn change(dir: &Path, edit: impl FnOnce(&mut Vec<String>)) -> io::Result<Vec<String>> {
    let _held = FILE.lock().unwrap();
    let mut file = read(dir);
    edit(&mut file.searches);
    fs::create_dir_all(dir)?;
    journal::atomic_write(&dir.join(FILE_NAME), &serde_json::to_vec_pretty(&file)?)?;
    Ok(file.searches)
}

fn read(dir: &Path) -> File {
    fs::read(dir.join(FILE_NAME)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_first_each_once() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list(dir.path()).is_empty());
        record(dir.path(), "dentist").unwrap();
        record(dir.path(), "  회의   지난주 ").unwrap();
        assert_eq!(record(dir.path(), "Dentist ").unwrap(), ["Dentist", "회의 지난주"]);
        assert_eq!(list(dir.path()), ["Dentist", "회의 지난주"]);
        assert_eq!(record(dir.path(), "   ").unwrap(), ["Dentist", "회의 지난주"]);
    }

    #[test]
    fn one_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), "dentist").unwrap();
        record(dir.path(), "plumber").unwrap();
        assert_eq!(forget(dir.path(), "DENTIST").unwrap(), ["plumber"]);
        assert_eq!(forget(dir.path(), "nothing").unwrap(), ["plumber"]);
        clear(dir.path()).unwrap();
        assert!(list(dir.path()).is_empty());
    }

    #[test]
    fn only_the_newest_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEPT + 5 {
            record(dir.path(), &format!("search {i}")).unwrap();
        }
        let searches = list(dir.path());
        assert_eq!(searches.len(), KEPT);
        assert_eq!(searches[0], format!("search {}", KEPT + 4));
    }

    #[test]
    fn an_unreadable_file_is_no_searches() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), "not json").unwrap();
        assert!(list(dir.path()).is_empty());
        assert_eq!(record(dir.path(), "dentist").unwrap(), ["dentist"]);
    }
}
