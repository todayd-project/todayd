//! The journals a pod keeps (journals epic): `journals.json` in the pod's
//! data folder lists each journal's id and its folder under the journals
//! folder (`TODAYD_JOURNAL`, one subfolder per journal). Each journal's
//! index, history and tool secrets are in `journals/<id>/` of the data.
//!
//! The id and name are the journal's own, in its `.todayd.json` (core
//! `settings::identity`), which syncs; the registry only says where its
//! folder is. The file is written atomically and read again when it
//! changes, so `todayd-pod journal add` counts while the pod runs.
//!
//! A pod from before this epic kept one journal at the root of the
//! journals folder, its data in `journals/main/`: `migrate` moves it into
//! a subfolder, gives it an id and the name "Journal", and keeps `main` as
//! another name for it, so a device not yet updated keeps syncing.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use todayd_core::{
    journal,
    settings::{self, Identity},
    sync::api,
};

use crate::store;

pub const FILE_NAME: &str = "journals.json";
/// The name the journal of a pod from before this epic is given.
pub const FIRST_NAME: &str = "Journal";
/// Where a removed journal's folder goes, under the journals folder, and
/// its data, under the data folder: kept until the owner deletes them.
pub const REMOVED: &str = ".removed";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// The journal's folder under the journals folder. Named after the
    /// journal when it was made; renaming the journal leaves it.
    pub folder: String,
    /// The journal of a pod from before this epic, also reached as `main`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    journals: Vec<Entry>,
}

/// The journals in the data folder `data`; none if the file is missing.
/// A file that can't be read is an error, as for devices.
pub fn list(data: &Path) -> io::Result<Vec<Entry>> {
    match fs::read_to_string(data.join(FILE_NAME)) {
        Ok(text) => serde_json::from_str::<File>(&text)
            .map(|file| file.journals)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{FILE_NAME}: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn write(data: &Path, journals: Vec<Entry>) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(&File { journals }).map_err(io::Error::other)?;
    fs::create_dir_all(data)?;
    journal::atomic_write(&data.join(FILE_NAME), &text)
}

/// The journal's folder of the pod's data: its index, history and secrets.
pub fn data_dir(data: &Path, id: &str) -> PathBuf {
    data.join(store::JOURNALS).join(id)
}

/// The identity of a journal kept here, from its `.todayd.json`; one whose
/// file lost its id still has the registry's, named after its folder.
pub fn identity(root: &Path, entry: &Entry) -> Identity {
    settings::identity(root)
        .filter(|identity| identity.id == entry.id)
        .unwrap_or_else(|| Identity { id: entry.id.clone(), name: entry.folder.clone() })
}

/// A journal name another journal on the pod has: names are unique on a
/// pod, so two devices making "Work" don't make two journals that never
/// meet. The error's message says so.
#[derive(Debug)]
pub struct NameTaken(pub String);

impl std::fmt::Display for NameTaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The pod has a journal called {} already; pick another name", self.0)
    }
}

impl std::error::Error for NameTaken {}

/// Whether `error` is a `NameTaken`.
pub fn is_name_taken(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<NameTaken>())
}

/// The name of a journal other than `except` on the pod that is the same
/// as `name` (`settings::same_name`), if there is one.
pub fn taken_name(parent: &Path, journals: &[Entry], name: &str, except: Option<&str>) -> Option<String> {
    journals
        .iter()
        .filter(|j| Some(j.id.as_str()) != except)
        .map(|j| identity(&parent.join(&j.folder), j).name)
        .find(|other| settings::same_name(other, name))
}

/// Makes a journal called `name`: its folder under `parent`, its
/// `.todayd.json` with its id and name, and its line in the registry. The
/// id is `id` for a journal born on a device, else a new one; one the pod
/// has already is refused, and so is a name another journal has
/// (`NameTaken`).
pub fn add(parent: &Path, data: &Path, id: Option<&str>, name: &str) -> io::Result<Entry> {
    add_filled(parent, data, id, name, |_| Ok(()))
}

/// `add`, with `fill` writing the journal's files into its new folder
/// before the registry lists it, so a running pod opens it whole (a journal
/// restored from its storage). If `fill` fails, the folder goes.
pub fn add_filled(parent: &Path, data: &Path, id: Option<&str>, name: &str, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<Entry> {
    let name = settings::check_name(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.message))?;
    let mut journals = list(data)?;
    let id = match id {
        Some(id) if !settings::is_id(id) => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{id} is not a journal id"))),
        Some(id) => id.to_owned(),
        None => settings::new_id()?,
    };
    if journals.iter().any(|j| j.id == id) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("The pod has the journal {id} already")));
    }
    if let Some(other) = taken_name(parent, &journals, &name, None) {
        return Err(io::Error::other(NameTaken(other)));
    }
    let folder = free_folder(parent, &journals, &name);
    let root = parent.join(&folder);
    fs::create_dir_all(&root)?;
    let filled = settings::set_identity(&root, &Identity { id: id.clone(), name }).map_err(|e| io::Error::other(e.message)).and_then(|()| fill(&root));
    if let Err(e) = filled {
        let _ = fs::remove_dir_all(&root);
        return Err(e);
    }
    let entry = Entry { id, folder, main: false };
    journals.push(entry.clone());
    write(data, journals)?;
    Ok(entry)
}

/// A folder name for a journal called `name`: the name with characters a
/// folder can't have replaced, and a number added if it is taken.
fn free_folder(parent: &Path, journals: &[Entry], name: &str) -> String {
    let base = settings::folder_name(name);
    let taken = |folder: &str| journals.iter().any(|j| j.folder == folder) || parent.join(folder).exists();
    let mut folder = base.clone();
    let mut n = 2;
    while taken(&folder) {
        folder = format!("{base} {n}");
        n += 1;
    }
    folder
}

/// Takes the journal `id` off the pod: its line in the registry goes, and
/// its folder and data move to `.removed/` under the journals folder and
/// the data folder, named by id and time. Returns where its folder went,
/// `None` if the pod has no such journal.
pub fn remove(parent: &Path, data: &Path, id: &str) -> io::Result<Option<PathBuf>> {
    let mut journals = list(data)?;
    let Some(at) = journals.iter().position(|j| j.id == id) else {
        return Ok(None);
    };
    let entry = journals.remove(at);
    write(data, journals)?;
    let name = format!("{}-{}", entry.id, chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let moved = parent.join(REMOVED).join(&name);
    fs::create_dir_all(parent.join(REMOVED))?;
    fs::rename(parent.join(&entry.folder), &moved)?;
    let dir = data_dir(data, &entry.id);
    if dir.exists() {
        fs::create_dir_all(data.join(REMOVED))?;
        fs::rename(dir, data.join(REMOVED).join(&name))?;
    }
    Ok(Some(moved))
}

/// Brings a pod from before this epic to one folder per journal; does
/// nothing once the registry exists. A journal at the root of `parent`
/// (day files, `.todayd.json`, `.todayd/`, `attachments/`) or data in
/// `journals/main/` becomes the first journal: its files move into a
/// subfolder (renames within the volume), its data to `journals/<id>/`,
/// and it gets an id and the name "Journal". Returns its entry, if any.
pub fn migrate(parent: &Path, data: &Path) -> io::Result<Option<Entry>> {
    if data.join(FILE_NAME).exists() {
        return Ok(None);
    }
    move_sync_3_index(data)?;
    let old_data = data_dir(data, api::ONE_JOURNAL);
    let at_root: Vec<PathBuf> = match fs::read_dir(parent) {
        Ok(entries) => entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| is_journal_part(p)).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    if at_root.is_empty() && !old_data.exists() {
        write(data, Vec::new())?;
        return Ok(None);
    }
    let id = settings::new_id()?;
    let folder = free_folder(parent, &[], FIRST_NAME);
    let root = parent.join(&folder);
    fs::create_dir_all(&root)?;
    for path in &at_root {
        fs::rename(path, root.join(path.file_name().expect("listed in a folder")))?;
    }
    let name = settings::identity(&root).map_or_else(|| FIRST_NAME.to_owned(), |identity| identity.name);
    settings::set_identity(&root, &Identity { id: id.clone(), name }).map_err(|e| io::Error::other(e.message))?;
    if old_data.exists() {
        fs::rename(&old_data, data_dir(data, &id))?;
    }
    let entry = Entry { id, folder, main: true };
    write(data, vec![entry.clone()])?;
    Ok(Some(entry))
}

/// Whether `path`, at the root of the journals folder, belongs to a
/// journal kept there before this epic.
fn is_journal_part(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    match name {
        settings::FILE_NAME | ".todayd" | "attachments" => true,
        _ => name.strip_suffix(".md").is_some_and(|date| journal::parse_date(date).is_ok()) && path.is_file(),
    }
}

/// A pod from SYNC-3 kept its index and history at the top of its data;
/// they move to `journals/main/`, which `migrate` then takes on.
fn move_sync_3_index(data: &Path) -> io::Result<()> {
    let dir = data_dir(data, api::ONE_JOURNAL);
    if dir.exists() || !data.join(store::INDEX).exists() {
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    if data.join(store::HISTORY).exists() {
        fs::rename(data.join(store::HISTORY), dir.join(store::HISTORY))?;
    }
    fs::rename(data.join(store::INDEX), dir.join(store::INDEX))?;
    eprintln!("Moved the journal's index and history into {}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_new_pod_has_no_journals_and_adds_them_in_folders_of_their_own() {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        assert_eq!(migrate(parent.path(), data.path()).unwrap(), None);
        assert!(list(data.path()).unwrap().is_empty());

        let work = add(parent.path(), data.path(), None, "Work").unwrap();
        assert_eq!(work.folder, "Work");
        let identity = settings::identity(&parent.path().join("Work")).unwrap();
        assert_eq!((identity.id.as_str(), identity.name.as_str()), (work.id.as_str(), "Work"));

        // A name another journal has is refused, whatever its case.
        let same = add(parent.path(), data.path(), None, " work ").unwrap_err();
        assert!(is_name_taken(&same) && same.to_string().contains("called Work"), "{same}");

        // A taken folder gets a number; an odd name a safe folder.
        fs::create_dir(parent.path().join("Home")).unwrap();
        let again = add(parent.path(), data.path(), Some("j_0123456789abcdef"), "Home").unwrap();
        assert_eq!((again.id.as_str(), again.folder.as_str()), ("j_0123456789abcdef", "Home 2"));
        assert_eq!(add(parent.path(), data.path(), None, "../.hidden/x").unwrap().folder, "-.hidden-x");
        assert_eq!(list(data.path()).unwrap().len(), 3);

        let taken = add(parent.path(), data.path(), Some("j_0123456789abcdef"), "Copy").unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        for (id, name) in [(Some("main"), "Ok"), (None, ""), (None, "a\nb")] {
            assert_eq!(add(parent.path(), data.path(), id, name).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
        // Migrating again does nothing.
        assert_eq!(migrate(parent.path(), data.path()).unwrap(), None);
    }

    #[test]
    fn a_removed_journal_is_kept_aside_with_its_data() {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let work = add(parent.path(), data.path(), None, "Work").unwrap();
        fs::write(parent.path().join("Work/2026-10-25.md"), "today\n").unwrap();
        fs::create_dir_all(data_dir(data.path(), &work.id)).unwrap();
        let moved = remove(parent.path(), data.path(), &work.id).unwrap().unwrap();
        assert_eq!(fs::read_to_string(moved.join("2026-10-25.md")).unwrap(), "today\n");
        assert!(!parent.path().join("Work").exists() && !data_dir(data.path(), &work.id).exists());
        assert_eq!(fs::read_dir(data.path().join(REMOVED)).unwrap().count(), 1);
        assert!(list(data.path()).unwrap().is_empty());
        assert_eq!(remove(parent.path(), data.path(), &work.id).unwrap(), None);
    }

    #[test]
    fn a_pod_from_before_moves_its_journal_into_a_folder_and_keeps_main() {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let p = parent.path();
        fs::write(p.join("2026-10-24.md"), "a day\n").unwrap();
        fs::write(p.join(".todayd.json"), r#"{"template": "demo"}"#).unwrap();
        fs::create_dir_all(p.join(".todayd/templates")).unwrap();
        fs::create_dir_all(p.join("attachments/2026-10-24")).unwrap();
        fs::write(p.join("notes.txt"), "not the journal's").unwrap();
        fs::create_dir_all(data_dir(data.path(), "main").join(store::HISTORY)).unwrap();
        fs::write(data_dir(data.path(), "main").join(store::INDEX), "{}").unwrap();

        let entry = migrate(p, data.path()).unwrap().unwrap();
        assert_eq!((entry.folder.as_str(), entry.main), (FIRST_NAME, true));
        let root = p.join(FIRST_NAME);
        assert_eq!(fs::read_to_string(root.join("2026-10-24.md")).unwrap(), "a day\n");
        assert!(root.join(".todayd/templates").is_dir() && root.join("attachments/2026-10-24").is_dir());
        assert!(p.join("notes.txt").exists() && !p.join("2026-10-24.md").exists());
        let identity = settings::identity(&root).unwrap();
        assert_eq!((identity.id.as_str(), identity.name.as_str()), (entry.id.as_str(), FIRST_NAME));
        assert_eq!(settings::read(&root).template.as_deref(), Some("demo"));
        assert!(data_dir(data.path(), &entry.id).join(store::INDEX).exists());
        assert!(!data_dir(data.path(), "main").exists());
        assert_eq!(list(data.path()).unwrap(), [entry]);
    }

    #[test]
    fn a_sync_3_pods_index_moves_into_its_journal() {
        let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        fs::write(data.path().join(store::INDEX), r#"{"rev":7,"files":{}}"#).unwrap();
        fs::create_dir(data.path().join(store::HISTORY)).unwrap();
        let entry = migrate(parent.path(), data.path()).unwrap().unwrap();
        let dir = data_dir(data.path(), &entry.id);
        assert!(dir.join(store::INDEX).exists() && dir.join(store::HISTORY).is_dir());
        assert!(!data.path().join(store::INDEX).exists());
    }
}
