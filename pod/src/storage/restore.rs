//! Making a journal on the pod from its storage (STOR-4): a pod that was
//! replaced or wiped starts with the journal kept there, with the same id,
//! so devices that kept it connect to it again.
//!
//! The storage is reached before the journal exists, so its folder (for
//! git: the deploy key, the known hosts and the clone) waits in
//! `restoring/<key>/` of the pod's data until a restore succeeds, then
//! moves into the journal's data, connected. A restore tried again before
//! the key was added uses the same key.
//!
//! The journal's files are copied into its folder before the registry lists
//! it, so a running pod opens it whole and a device never meets it half
//! made. Its first storage sync finds both sides the same and records them.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use todayd_core::{
    journal, settings,
    sync::{paths, sha256_hex},
};

use super::{Backend, Config, Held, MAX_WAIT, QUIET, Storage};
use crate::journals::{self, Entry};

const RESTORING: &str = "restoring";
const NO_JOURNAL: &str = "There is no Todayd journal there: it has no .todayd.json with a journal id";

/// A restore that couldn't reach the storage (for git: most often the key
/// not added yet). The error's message says why.
#[derive(Debug)]
pub struct Unreachable(pub String);

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unreachable {}

/// Whether `error` is an `Unreachable`.
pub fn is_unreachable(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<Unreachable>())
}

/// What a restore made.
#[derive(Debug)]
pub struct Restored {
    pub entry: Entry,
    pub name: String,
    /// Files copied into the journal.
    pub files: usize,
    /// Files the storage has but couldn't give, with why: its first sync
    /// tries them again.
    pub held: Vec<Held>,
    pub config: Config,
}

/// The storage folder a restore from `backend` uses until it succeeds.
pub fn pending_dir(data: &Path, backend: &Backend) -> PathBuf {
    let key = sha256_hex(&serde_json::to_vec(backend).expect("a backend serializes"));
    data.join(RESTORING).join(&key[..16])
}

/// The public key a restore from the git repo `backend` uses, made if
/// missing: to add to the repo before the restore can read it.
pub fn deploy_key(data: &Path, backend: &Backend) -> io::Result<String> {
    super::git::deploy_key(&pending_dir(data, backend))
}

/// The journal a storage holds: the id in its `.todayd.json`, and the name
/// if it has a usable one. `None` if it holds none.
pub fn journal_in(storage: &dyn Storage) -> io::Result<Option<(String, Option<String>)>> {
    let snapshot = storage.snapshot()?;
    let Some(stored) = snapshot.files.get(settings::FILE_NAME) else {
        return Ok(None);
    };
    let bytes = storage.read(settings::FILE_NAME, &stored.version)?;
    Ok(settings::id_in(&bytes).map(|id| (id, settings::name_in(&bytes))))
}

/// Makes a journal on the pod (journals folder `parent`, data folder
/// `data`) from the one kept in `backend`, connected to it. Refused if the
/// storage can't be reached (`Unreachable`; for git: the key not added yet), holds no
/// journal, or holds one the pod has already or whose name another journal
/// has (`journals::NameTaken`).
pub fn restore(parent: &Path, data: &Path, backend: Backend) -> io::Result<Restored> {
    let dir = pending_dir(data, &backend);
    if let Backend::Git { .. } = &backend {
        super::git::deploy_key(&dir)?;
    }
    let unreachable = |e: io::Error| io::Error::new(e.kind(), Unreachable(e.to_string()));
    super::reach(&dir, &backend).map_err(unreachable)?;
    let storage = backend.open(&dir);
    let snapshot = storage.snapshot().map_err(unreachable)?;
    let no_journal = || io::Error::new(io::ErrorKind::InvalidData, NO_JOURNAL);
    let settings_file = snapshot.files.get(settings::FILE_NAME).ok_or_else(no_journal)?;
    let bytes = storage.read(settings::FILE_NAME, &settings_file.version)?;
    let id = settings::id_in(&bytes).ok_or_else(no_journal)?;
    if let Some(entry) = journals::list(data)?.into_iter().find(|j| j.id == id) {
        let name = journals::identity(&parent.join(&entry.folder), &entry).name;
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("The pod has this journal already: {name} ({id})")));
    }
    let name = settings::name_in(&bytes).unwrap_or_else(|| journals::FIRST_NAME.to_owned());

    let (mut files, mut held) = (0, Vec::new());
    let entry = journals::add_filled(parent, data, Some(&id), &name, |root| {
        for (path, stored) in &snapshot.files {
            match storage.read(path, &stored.version) {
                Ok(bytes) => {
                    let full = paths::resolve(root, path)?;
                    fs::create_dir_all(full.parent().expect("inside the journal"))?;
                    journal::atomic_write(&full, &bytes)?;
                    files += 1;
                }
                Err(e) => held.push(Held { path: path.clone(), reason: e.to_string() }),
            }
        }
        Ok(())
    })?;
    held.extend(snapshot.unreadable.iter().map(|(path, reason)| Held { path: path.clone(), reason: reason.clone() }));
    drop(storage);

    // Its storage folder moves into the journal's data, already checked.
    let journal_data = journals::data_dir(data, &entry.id);
    fs::create_dir_all(&journal_data)?;
    let to = super::dir(&journal_data);
    if dir.exists() {
        fs::rename(&dir, &to)?;
    } else {
        fs::create_dir_all(&to)?;
    }
    let config = super::write_config(&to, backend, QUIET, MAX_WAIT, 1)?;
    Ok(Restored { entry, name, files, held, config })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage;
    use tempfile::TempDir;

    const ID: &str = "j_0123456789abcdef";

    struct Fixture {
        parent: TempDir,
        data: TempDir,
        folder: TempDir,
    }

    fn fixture() -> Fixture {
        Fixture { parent: TempDir::new().unwrap(), data: TempDir::new().unwrap(), folder: TempDir::new().unwrap() }
    }

    impl Fixture {
        fn backend(&self) -> Backend {
            Backend::Folder { path: self.folder.path().to_owned() }
        }

        fn in_folder(&self, path: &str, text: &str) {
            let full = self.folder.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }

        fn restore(&self) -> io::Result<Restored> {
            restore(self.parent.path(), self.data.path(), self.backend())
        }
    }

    #[test]
    fn a_journal_is_made_from_its_storage_with_its_id_and_connected() {
        let f = fixture();
        f.in_folder(".todayd.json", &format!("{{\"id\": \"{ID}\", \"name\": \"Work\", \"template\": \"demo\"}}"));
        f.in_folder("2026-10-28.md", "a day\n");
        f.in_folder(".todayd/templates/demo.md", "# Demo\n");
        f.in_folder("attachments/2026-10-28/a.png", "png");
        f.in_folder("README.md", "not the journal's");

        let restored = f.restore().unwrap();
        assert_eq!((restored.entry.id.as_str(), restored.name.as_str(), restored.files), (ID, "Work", 4));
        assert!(restored.held.is_empty());
        let root = f.parent.path().join(&restored.entry.folder);
        assert_eq!(fs::read_to_string(root.join("2026-10-28.md")).unwrap(), "a day\n");
        assert!(root.join(".todayd/templates/demo.md").is_file() && root.join("attachments/2026-10-28/a.png").is_file());
        assert!(!root.join("README.md").exists());
        assert_eq!(settings::read(&root).template.as_deref(), Some("demo"));
        assert_eq!(journals::list(f.data.path()).unwrap(), std::slice::from_ref(&restored.entry));

        // Connected and checked, its pending folder gone.
        let dir = storage::dir(&journals::data_dir(f.data.path(), ID));
        let config = storage::config(&dir).unwrap().unwrap();
        assert_eq!((config.backend, config.retry), (f.backend(), 1));
        assert!(!f.data.path().join(RESTORING).exists());

        // Again: the pod has it now.
        assert_eq!(f.restore().unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn a_storage_without_a_journal_or_a_journal_named_like_another_is_refused() {
        let f = fixture();
        f.in_folder("2026-10-28.md", "a day\n");
        assert_eq!(f.restore().unwrap_err().to_string(), NO_JOURNAL);
        f.in_folder(".todayd.json", "{\"name\": \"Work\"}");
        assert_eq!(f.restore().unwrap_err().to_string(), NO_JOURNAL);

        journals::add(f.parent.path(), f.data.path(), None, "Work").unwrap();
        f.in_folder(".todayd.json", &format!("{{\"id\": \"{ID}\", \"name\": \"work\"}}"));
        assert!(journals::is_name_taken(&f.restore().unwrap_err()));
        // Nothing was left behind.
        assert_eq!(journals::list(f.data.path()).unwrap().len(), 1);
        assert_eq!(fs::read_dir(f.parent.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_journal_without_a_name_is_called_journal() {
        let f = fixture();
        f.in_folder(".todayd.json", &format!("{{\"id\": \"{ID}\"}}"));
        assert_eq!(f.restore().unwrap().name, journals::FIRST_NAME);
    }

    #[test]
    fn a_storage_not_there_is_refused() {
        let f = fixture();
        let backend = Backend::Folder { path: f.folder.path().join("missing") };
        let refused = restore(f.parent.path(), f.data.path(), backend).unwrap_err();
        assert!(is_unreachable(&refused) && refused.kind() == io::ErrorKind::NotFound, "{refused}");
    }

    #[test]
    fn a_restore_waits_with_the_same_key_until_the_repo_takes_it() {
        let f = fixture();
        let backend = Backend::Git { url: "git@github.com:me/journal.git".into(), branch: "main".into() };
        let key = deploy_key(f.data.path(), &backend).unwrap();
        assert!(key.starts_with("ssh-ed25519 "), "{key}");
        assert_eq!(deploy_key(f.data.path(), &backend).unwrap(), key);
        let other = Backend::Git { url: "git@github.com:me/other.git".into(), branch: "main".into() };
        assert_ne!(deploy_key(f.data.path(), &other).unwrap(), key);
    }
}
