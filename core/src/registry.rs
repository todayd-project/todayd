//! The journals this device has opened (journals epic): `journals.json` in
//! a folder the caller names (the app's config folder), each with its id
//! (if it has one) and its folder. It is what the list of journals shows,
//! and how a journal found in a new folder (moved, renamed) keeps its
//! place: by its id. Whether a journal follows a pod is in its sync state
//! (sync/state.rs), keyed by the same id.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{journal, tools, secrets, settings, sync::state};

pub const FILE_NAME: &str = "journals.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Known {
    /// Its id, for a journal that has one (`settings::identity`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its folder when last opened.
    pub path: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    journals: Vec<Known>,
}

/// The journals in `dir`, in the order first opened; none if the file is
/// missing or can't be read.
pub fn list(dir: &Path) -> Vec<Known> {
    fs::read_to_string(dir.join(FILE_NAME)).ok().and_then(|text| serde_json::from_str::<File>(&text).ok()).map_or_else(Vec::new, |f| f.journals)
}

fn write(dir: &Path, journals: Vec<Known>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let text = serde_json::to_vec_pretty(&File { journals }).map_err(io::Error::other)?;
    journal::atomic_write(&dir.join(FILE_NAME), &text)
}

/// Notes that the journal at `root` was opened: the entry with its id
/// gets this folder; failing that, an entry for this folder without an id
/// gets its id; failing that, it is added. Any other entry for this folder
/// (a different journal was there) goes.
pub fn opened(dir: &Path, root: &Path) -> io::Result<()> {
    let me = Known { id: settings::identity(root).map(|identity| identity.id), path: root.to_string_lossy().into_owned() };
    let before = list(dir);
    let mine = |k: &Known| match &me.id {
        Some(_) if k.id == me.id => true,
        _ => k.path == me.path && k.id.is_none(),
    };
    let found = before.iter().position(|k| me.id.is_some() && k.id == me.id).or_else(|| before.iter().position(mine));
    let mut journals = Vec::with_capacity(before.len() + 1);
    for (i, known) in before.iter().enumerate() {
        if Some(i) == found {
            journals.push(me.clone());
        } else if known.path != me.path {
            journals.push(known.clone());
        }
    }
    if found.is_none() {
        journals.push(me);
    }
    if journals == before {
        return Ok(());
    }
    write(dir, journals)
}

/// Forgets the journal whose folder is `path` on this device ("Forget"):
/// its entry, and its connection, merge bases and tool secrets, unless
/// those are another folder's of the same journal (a copy still there,
/// `state::belongs`). Its folder and any backups stay. The caller stops
/// its syncs first and settles its key (`state::settle`).
pub fn forget(dir: &Path, path: &str) -> io::Result<()> {
    let mut journals = list(dir);
    let Some(i) = journals.iter().position(|k| k.path == path) else {
        return Ok(());
    };
    let known = journals.remove(i);
    let root = Path::new(path);
    let key = if root.exists() { state::key(root) } else { known.id.clone().unwrap_or_else(|| state::path_key(root)) };
    let anothers = state::load(dir, &key).is_some_and(|s| {
        let other = Path::new(&s.journal);
        !s.journal.is_empty() && other != root && known.id.is_some() && settings::identity(other).map(|identity| identity.id) == known.id
    });
    if !anothers {
        state::remove(dir, &key)?;
        let folder = state::journal_dir(dir, &key);
        match fs::remove_file(folder.join(secrets::FILE_NAME)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        // Gone if nothing else was kept there.
        let _ = fs::remove_dir(folder);
    }
    write(dir, journals)
}

/// `path` with the folder `from` it was in replaced by `to`; `None` if it
/// wasn't in `from`.
pub fn rehomed(path: &str, from: &Path, to: &Path) -> Option<String> {
    let rest = Path::new(path).strip_prefix(from).ok()?;
    Some(to.join(rest).to_string_lossy().into_owned())
}

/// Follows the journals' folder from `from` to `to`, where the system has
/// already moved it with all in it (iOS gives an updated app's storage a
/// new path): every path kept in `dir` that was under `from`, in the list
/// and in the sync states, and what is kept by a path's key. Paths
/// elsewhere stay. Safe to run again after a failure.
pub fn follow_home(dir: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let mut journals = list(dir);
    let before = journals.clone();
    for known in &mut journals {
        if let Some(path) = rehomed(&known.path, from, to) {
            state::move_key(dir, &state::path_key(Path::new(&known.path)), &state::path_key(Path::new(&path)))?;
            known.path = path;
        }
    }
    for (key, mut state) in state::all(dir) {
        if let Some(path) = rehomed(&state.journal, from, to) {
            state.journal = path;
            state::save(dir, &key, &state)?;
        }
    }
    // Last: it says which keys are still to move.
    if journals == before { Ok(()) } else { write(dir, journals) }
}

/// A folder directly in `parent` that holds the journal `id`, by its own
/// `.todayd.json`: one this device made for it and then forgot. The first
/// by name if there are several.
pub fn find_in(parent: &Path, id: &str) -> Option<std::path::PathBuf> {
    let mut folders: Vec<_> = fs::read_dir(parent).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    folders.into_iter().find(|folder| settings::identity(folder).is_some_and(|identity| identity.id == id))
}

/// The folder of the journal at `root`'s tool secrets (`secrets.json`).
pub fn secrets_dir(dir: &Path, root: &Path) -> std::path::PathBuf {
    state::journal_dir(dir, &state::key(root))
}

/// Moves the tools' secrets kept for the whole computer before the
/// journals epic into each journal listed: copied to every one that has
/// none of its own yet, then taken out of the computer's file. The pod's
/// tokens stay there.
pub fn move_tool_secrets(dir: &Path) -> io::Result<()> {
    let old: Vec<(String, String)> =
        tools::config::secret_keys().into_iter().filter_map(|(key, _)| secrets::get(dir, &key).map(|value| (key, value))).collect();
    if old.is_empty() {
        return Ok(());
    }
    for known in list(dir) {
        let root = Path::new(&known.path);
        let key = known.id.clone().filter(|_| !root.exists()).unwrap_or_else(|| state::key(root));
        let folder = state::journal_dir(dir, &key);
        if folder.join(secrets::FILE_NAME).exists() {
            continue;
        }
        for (name, value) in &old {
            secrets::set(&folder, name, value)?;
        }
    }
    for (name, _) in &old {
        secrets::remove(dir, name)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Identity;
    use tempfile::TempDir;

    #[test]
    fn the_journals_folder_moved_by_the_system_is_followed() {
        let (dir, app) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let (from, to) = (app.path().join("A1/Journals"), app.path().join("B2/Journals"));
        let elsewhere = app.path().join("A1/Journals of old/Work");
        let (named, plain) = (from.join("my-pod/Home"), from.join("local/Plain"));
        for root in [&named, &plain, &elsewhere] {
            fs::create_dir_all(root).unwrap();
        }
        let id = "j_0123456789abcdef";
        with_id(&named, id);
        for root in [&named, &plain, &elsewhere] {
            opened(dir.path(), root).unwrap();
            connect(dir.path(), &state::key(root), root);
        }
        secrets::set(&secrets_dir(dir.path(), &plain), "calendar.ics_urls", "https://cal").unwrap();
        fs::create_dir_all(app.path().join("B2")).unwrap();
        fs::rename(&from, &to).unwrap();

        // Run twice: the second finds nothing to do.
        for _ in 0..2 {
            follow_home(dir.path(), &from, &to).unwrap();
            let (named, plain) = (to.join("my-pod/Home"), to.join("local/Plain"));
            let listed: Vec<_> = list(dir.path()).into_iter().map(|k| std::path::PathBuf::from(k.path)).collect();
            assert_eq!(listed, [named.clone(), plain.clone(), elsewhere.clone()]);
            for root in [&named, &plain, &elsewhere] {
                let state = state::load(dir.path(), &state::key(root)).expect("still connected");
                assert_eq!(Path::new(&state.journal), root);
            }
            assert_eq!(secrets::get(&secrets_dir(dir.path(), &plain), "calendar.ics_urls").as_deref(), Some("https://cal"));
        }
    }

    fn with_id(dir: &Path, id: &str) {
        settings::set_identity(dir, &Identity { id: id.into(), name: "J".into() }).unwrap();
    }

    #[test]
    fn a_journal_is_listed_once_and_followed_by_its_id() {
        let (dir, a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
        let path = |t: &TempDir| t.path().to_string_lossy().into_owned();
        opened(dir.path(), a.path()).unwrap();
        opened(dir.path(), a.path()).unwrap();
        assert_eq!(list(dir.path()), [Known { id: None, path: path(&a) }]);

        // It gains an id: the same entry.
        with_id(a.path(), "j_0123456789abcdef");
        opened(dir.path(), a.path()).unwrap();
        assert_eq!(list(dir.path()), [Known { id: Some("j_0123456789abcdef".into()), path: path(&a) }]);

        // Found in another folder (moved): the entry follows.
        with_id(b.path(), "j_0123456789abcdef");
        opened(dir.path(), b.path()).unwrap();
        assert_eq!(list(dir.path()), [Known { id: Some("j_0123456789abcdef".into()), path: path(&b) }]);

        // A different journal where an old one was: the old one loses the folder.
        with_id(a.path(), "j_1111111111111111");
        opened(dir.path(), a.path()).unwrap();
        with_id(b.path(), "j_2222222222222222");
        opened(dir.path(), b.path()).unwrap();
        let ids: Vec<_> = list(dir.path()).into_iter().map(|k| k.id.unwrap()).collect();
        assert_eq!(ids, ["j_1111111111111111", "j_2222222222222222"]);

        forget(dir.path(), &path(&a)).unwrap();
        assert_eq!(list(dir.path()).len(), 1);
    }

    #[test]
    fn a_forgotten_folder_of_a_journal_is_found_by_its_id() {
        let home = TempDir::new().unwrap();
        for name in ["Other", "Work 2", "Work"] {
            fs::create_dir(home.path().join(name)).unwrap();
        }
        with_id(&home.path().join("Other"), "j_1111111111111111");
        with_id(&home.path().join("Work 2"), "j_0123456789abcdef");
        with_id(&home.path().join("Work"), "j_0123456789abcdef");
        assert_eq!(find_in(home.path(), "j_0123456789abcdef"), Some(home.path().join("Work")));
        assert_eq!(find_in(home.path(), "j_2222222222222222"), None);
        assert_eq!(find_in(&home.path().join("missing"), "j_0123456789abcdef"), None);
    }

    fn connect(dir: &Path, key: &str, folder: &Path) {
        state::save(dir, key, &state::State { journal: folder.to_string_lossy().into_owned(), ..Default::default() }).unwrap();
        secrets::set(&state::journal_dir(dir, key), "calendar.ics_urls", "https://cal").unwrap();
    }

    #[test]
    fn forgetting_a_journal_keeps_its_files_and_drops_what_this_device_kept() {
        let (dir, a) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let id = "j_0123456789abcdef";
        with_id(a.path(), id);
        fs::write(a.path().join("2026-10-26.md"), "a day").unwrap();
        opened(dir.path(), a.path()).unwrap();
        connect(dir.path(), id, a.path());
        fs::create_dir_all(state::backups(dir.path(), id)).unwrap();

        forget(dir.path(), &a.path().to_string_lossy()).unwrap();
        assert!(list(dir.path()).is_empty());
        assert!(state::load(dir.path(), id).is_none());
        assert!(!state::journal_dir(dir.path(), id).exists());
        assert!(state::backups(dir.path(), id).exists());
        assert_eq!(fs::read_to_string(a.path().join("2026-10-26.md")).unwrap(), "a day");
    }

    #[test]
    fn forgetting_a_journal_whose_folder_is_gone_finds_it_by_its_id() {
        let (dir, a) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let id = "j_0123456789abcdef";
        let gone = a.path().join("gone");
        fs::create_dir(&gone).unwrap();
        with_id(&gone, id);
        opened(dir.path(), &gone).unwrap();
        connect(dir.path(), id, &gone);
        fs::remove_dir_all(&gone).unwrap();

        forget(dir.path(), &gone.to_string_lossy()).unwrap();
        assert!(list(dir.path()).is_empty());
        assert!(state::load(dir.path(), id).is_none());
        assert!(!state::journal_dir(dir.path(), id).exists());
    }

    #[test]
    fn forgetting_a_second_folder_of_a_journal_leaves_the_first_ones_sync() {
        let (dir, a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
        let id = "j_0123456789abcdef";
        with_id(a.path(), id);
        with_id(b.path(), id);
        connect(dir.path(), id, a.path());
        // The copy was opened last, so the list has it.
        opened(dir.path(), b.path()).unwrap();

        forget(dir.path(), &b.path().to_string_lossy()).unwrap();
        assert!(list(dir.path()).is_empty());
        assert!(state::load(dir.path(), id).is_some());
        assert!(secrets::get(&state::journal_dir(dir.path(), id), "calendar.ics_urls").is_some());
    }

    #[test]
    fn the_computers_tool_secrets_go_to_each_journal() {
        let (dir, a, b) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
        with_id(b.path(), "j_0123456789abcdef");
        opened(dir.path(), a.path()).unwrap();
        opened(dir.path(), b.path()).unwrap();
        secrets::set(dir.path(), "calendar.ics_urls", "https://cal").unwrap();
        secrets::set(dir.path(), "pod.token.p_1", "tdp_1").unwrap();
        move_tool_secrets(dir.path()).unwrap();
        for root in [a.path(), b.path()] {
            assert_eq!(secrets::get(&secrets_dir(dir.path(), root), "calendar.ics_urls").as_deref(), Some("https://cal"));
        }
        assert!(secrets_dir(dir.path(), b.path()).ends_with("j_0123456789abcdef"));
        assert_eq!(secrets::get(dir.path(), "calendar.ics_urls"), None);
        assert_eq!(secrets::get(dir.path(), "pod.token.p_1").as_deref(), Some("tdp_1"));
        // A journal with secrets of its own keeps them.
        secrets::set(&secrets_dir(dir.path(), a.path()), "calendar.ics_urls", "https://mine").unwrap();
        secrets::set(dir.path(), "calendar.ics_urls", "https://cal").unwrap();
        move_tool_secrets(dir.path()).unwrap();
        assert_eq!(secrets::get(&secrets_dir(dir.path(), a.path()), "calendar.ics_urls").as_deref(), Some("https://mine"));
    }
}
