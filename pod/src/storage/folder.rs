//! A folder as storage (STOR-1): the journal's files as they are on the
//! pod, in another folder (a mounted volume in Docker). A file's version is
//! its content's sha256. Built first because it needs no account, and to
//! keep the interface honest about storage that isn't git.
//!
//! The folder holds the journal's paths only (core `sync::paths`); other
//! files in it are left alone. A write checks each file is still the
//! version expected just before replacing it, atomically.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use todayd_core::{
    journal,
    sync::{paths, sha256_hex},
};

use super::{Batch, Change, Snapshot, Storage, Stored, Version, Written};

pub struct Folder {
    root: PathBuf,
    /// Each file's hash by its size and mtime, so a snapshot hashes only
    /// what changed since the last.
    hashes: Mutex<HashMap<String, (u64, u64, String)>>,
}

impl Folder {
    pub fn new(root: &Path) -> Self {
        Self { root: root.to_owned(), hashes: Mutex::default() }
    }

    /// The file's hash now; `None` if there is no file.
    fn current(&self, path: &str) -> io::Result<Option<String>> {
        match fs::read(paths::resolve(&self.root, path)?) {
            Ok(bytes) => Ok(Some(sha256_hex(&bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn put(&self, path: &str, bytes: &[u8], expect: Option<&Version>) -> io::Result<Option<Version>> {
        if self.current(path)?.as_ref() != expect {
            return Ok(None);
        }
        let full = paths::resolve(&self.root, path)?;
        fs::create_dir_all(full.parent().expect("inside the folder"))?;
        // Check the way again: the folders may be new.
        let full = paths::resolve(&self.root, path)?;
        journal::atomic_write(&full, bytes)?;
        Ok(Some(sha256_hex(bytes)))
    }

    fn delete(&self, path: &str, expect: &Version) -> io::Result<bool> {
        match self.current(path)? {
            Some(current) if current == *expect => {}
            Some(_) => return Ok(false),
            None => return Ok(true),
        }
        let full = paths::resolve(&self.root, path)?;
        fs::remove_file(&full)?;
        // Folders of attachments left empty go too, as on devices.
        let attachments = self.root.join("attachments");
        let mut parent = full.parent();
        while let Some(dir) = parent.filter(|d| d.starts_with(&attachments)) {
            if fs::remove_dir(dir).is_err() {
                break;
            }
            parent = dir.parent();
        }
        Ok(true)
    }
}

impl Storage for Folder {
    fn snapshot(&self) -> io::Result<Snapshot> {
        if !self.root.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("The folder {} isn't there; is it mounted?", self.root.display())));
        }
        let mut hashes = self.hashes.lock().unwrap();
        let mut snapshot = Snapshot::default();
        let mut seen = HashMap::new();
        for found in paths::scan(&self.root)? {
            let sha256 = match hashes.get(&found.path) {
                Some((size, mtime, sha256)) if *size == found.size && *mtime == found.mtime => sha256.clone(),
                _ => match fs::read(self.root.join(&found.path)) {
                    Ok(bytes) => sha256_hex(&bytes),
                    Err(e) => {
                        snapshot.unreadable.insert(found.path, e.to_string());
                        continue;
                    }
                },
            };
            seen.insert(found.path.clone(), (found.size, found.mtime, sha256.clone()));
            snapshot.files.insert(found.path, Stored { version: sha256.clone(), sha256: Some(sha256) });
        }
        *hashes = seen;
        Ok(snapshot)
    }

    fn read(&self, path: &str, version: &Version) -> io::Result<Vec<u8>> {
        let bytes = fs::read(paths::resolve(&self.root, path)?)?;
        if sha256_hex(&bytes) != *version {
            return Err(io::Error::other(format!("{path} changed in the folder")));
        }
        Ok(bytes)
    }

    fn write(&self, batch: Batch) -> io::Result<Written> {
        let mut written = Written::default();
        for change in batch.changes {
            match change {
                Change::Put { path, bytes, expect } => match self.put(&path, &bytes, expect.as_ref())? {
                    Some(version) => {
                        written.done.insert(path, Some(version));
                    }
                    None => written.refused.push(path),
                },
                Change::Delete { path, expect } => {
                    if self.delete(&path, &expect)? {
                        written.done.insert(path, None);
                    } else {
                        written.refused.push(path);
                    }
                }
            }
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const DAY: &str = "2026-10-28.md";

    fn put(path: &str, bytes: &[u8], expect: Option<&str>) -> Change {
        Change::Put { path: path.into(), bytes: bytes.to_vec(), expect: expect.map(Into::into) }
    }

    #[test]
    fn writes_check_the_version_they_replace() {
        let dir = TempDir::new().unwrap();
        let folder = Folder::new(dir.path());
        let one = sha256_hex(b"one");
        let written = folder.write(Batch { changes: vec![put(DAY, b"one", None)], ..Batch::default() }).unwrap();
        assert_eq!(written.done[DAY], Some(one.clone()));
        // Expected new, but there is a file now.
        let written = folder.write(Batch { changes: vec![put(DAY, b"two", None)], ..Batch::default() }).unwrap();
        assert_eq!(written.refused, [DAY]);
        let written = folder.write(Batch { changes: vec![put(DAY, b"two", Some(&one))], ..Batch::default() }).unwrap();
        assert!(written.refused.is_empty());
        let delete = Change::Delete { path: DAY.into(), expect: one };
        assert_eq!(folder.write(Batch { changes: vec![delete], ..Batch::default() }).unwrap().refused, [DAY]);
        assert_eq!(fs::read(dir.path().join(DAY)).unwrap(), b"two");
    }

    #[test]
    fn a_snapshot_lists_the_journals_paths_only() {
        let dir = TempDir::new().unwrap();
        let folder = Folder::new(dir.path());
        let image = "attachments/2026-10-28/a.png";
        folder.write(Batch { changes: vec![put(DAY, b"day", None), put(image, b"png", None)], ..Batch::default() }).unwrap();
        fs::write(dir.path().join("README.md"), "mine").unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        let snapshot = folder.snapshot().unwrap();
        assert_eq!(snapshot.files.keys().collect::<Vec<_>>(), [DAY, image]);
        assert_eq!(folder.read(DAY, &snapshot.files[DAY].version).unwrap(), b"day");
        // Deleting the image takes its emptied folders along.
        let delete = Change::Delete { path: image.into(), expect: sha256_hex(b"png") };
        folder.write(Batch { changes: vec![delete], ..Batch::default() }).unwrap();
        assert!(!dir.path().join("attachments").exists());
        assert!(dir.path().join("README.md").exists());
    }

    #[test]
    fn a_missing_folder_is_an_error_not_an_empty_journal() {
        let dir = TempDir::new().unwrap();
        let folder = Folder::new(&dir.path().join("not mounted"));
        assert_eq!(folder.snapshot().unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
