//! Which files of a journal sync, and finding them (docs/epics/done/pod-sync.md,
//! Q5). The one rule both sides use: a device scanning its journal and the
//! pod accepting a file.
//!
//! What syncs: day files `YYYY-MM-DD.md` in the root, `.todayd.json`,
//! everything under `.todayd/` and `attachments/`, the reminder lists,
//! `.md` files right in `reminders/`, the agent's memory files in
//! `memory/` (memory.rs), and the notes, `.md` files right in `notes/`
//! with each one's threads in its folder (notes.rs), and the weeks' plans,
//! `plans/YYYY-MM-DD.md` (plans.rs). Paths are relative to
//! the journal, with `/` between parts. Hidden files and folders (the app's
//! temp files among them) don't sync, nor do symlinks, which an atomic
//! write would replace with a regular file.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::journal;

/// Longest path accepted, in bytes.
const MAX_LEN: usize = 512;

/// Checks that `path` is one that syncs, and is safe to join to a journal
/// root: no `..`, no empty or hidden parts, no backslashes.
pub fn check(path: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.len() > MAX_LEN {
        return Err("A path must have 1 to 512 bytes");
    }
    if path.contains('\\') || path.chars().any(char::is_control) {
        return Err("A path must not have backslashes or control characters");
    }
    if path == ".todayd.json" {
        return Ok(());
    }
    let parts: Vec<&str> = path.split('/').collect();
    let (first, rest) = (parts[0], &parts[1..]);
    // `.todayd` is the one hidden part allowed, as the first.
    if rest.iter().any(|p| p.is_empty() || p.starts_with('.')) {
        return Err("A path must not have empty or hidden parts");
    }
    match (first, rest.len()) {
        (".todayd" | "attachments", 1..) => Ok(()),
        (crate::reminders::FOLDER, 1) if crate::reminders::list_name(path).is_some() => Ok(()),
        (crate::reminders::JOBS_FOLDER, 1) if path == crate::reminders::JOBS_PATH => Ok(()),
        (crate::memory::FOLDER, 1) if crate::memory::file_of(path).is_some() => Ok(()),
        (crate::skills::FOLDER, 1) if crate::skills::name_of(path).is_some() => Ok(()),
        (crate::notes::FOLDER, 1) if crate::notes::name_of(path).is_some() => Ok(()),
        (crate::notes::FOLDER, 2) if crate::notes::is_note_file(path) => Ok(()),
        (crate::articles::FOLDER, 1) if crate::articles::name_of(path).is_some() => Ok(()),
        (crate::plans::FOLDER, 1) if crate::plans::week_of(path).is_some() => Ok(()),
        (name, 0) if name.strip_suffix(".md").is_some_and(|stem| journal::parse_date(stem).is_ok()) => Ok(()),
        _ => Err("Only days, attachments, reminder lists, jobs, memory files, skills, notes, articles, plans, .todayd.json and .todayd/ sync"),
    }
}

/// Where a journal keeps the prompts sent to the models, if it is set to
/// (`settings::Settings::keep_prompts`; CRED-8).
pub const PROMPTS: &str = ".todayd/prompts/";

/// Whether this device takes `path` when it syncs: everything, but on a
/// phone the prompts log, which is for reading on a computer and can be
/// large. A file not taken is left alone on both sides: never fetched,
/// never taken for deleted.
pub fn taken_here(path: &str) -> bool {
    !(cfg!(any(target_os = "android", target_os = "ios")) && path.starts_with(PROMPTS))
}

/// The full path of the synced `path` in the journal at `root`, refused if
/// `path` doesn't sync or a part of it on disk is a symlink or not a folder.
/// Parts that don't exist yet are fine: a download creates them.
pub fn resolve(root: &Path, path: &str) -> io::Result<PathBuf> {
    check(path).map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let mut full = root.to_owned();
    let parts: Vec<&str> = path.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        full.push(part);
        let last = i + 1 == parts.len();
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{path}: a symlink is in the way")));
            }
            Ok(meta) if !last && !meta.is_dir() => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{path}: a file is in the way")));
            }
            Ok(meta) if last && !meta.is_file() => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{path}: not a regular file")));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(root.join(path))
}

/// A synced file found in a journal, before it is hashed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub size: u64,
    /// Modification time in ms since the epoch: with the size, how a scan
    /// tells a file is unchanged without hashing it again.
    pub mtime: u64,
}

/// Every synced file in the journal at `root`, sorted by path. Folders
/// that can't be read and names that aren't UTF-8 are skipped.
pub fn scan(root: &Path) -> io::Result<Vec<Found>> {
    let mut found = Vec::new();
    for item in fs::read_dir(root)? {
        let item = item?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        let kind = item.file_type()?;
        if kind.is_dir() && (name == ".todayd" || name == "attachments" || name == crate::reminders::FOLDER || name == crate::reminders::JOBS_FOLDER || name == crate::memory::FOLDER || name == crate::skills::FOLDER || name == crate::notes::FOLDER || name == crate::articles::FOLDER || name == crate::plans::FOLDER) {
            walk(&item.path(), &name, &mut found);
        } else if kind.is_file() && check(&name).is_ok() {
            push(&mut found, item.path(), name);
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

fn walk(dir: &Path, prefix: &str, found: &mut Vec<Found>) {
    let Ok(items) = fs::read_dir(dir) else {
        return;
    };
    for item in items.flatten() {
        let (Ok(name), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}/{name}");
        if kind.is_dir() {
            walk(&item.path(), &path, found);
        } else if kind.is_file() && check(&path).is_ok() {
            push(found, item.path(), path);
        }
    }
}

fn push(found: &mut Vec<Found>, full: PathBuf, path: String) {
    if let Ok(meta) = fs::symlink_metadata(&full) {
        found.push(Found { path, size: meta.len(), mtime: mtime_ms(&meta) });
    }
}

pub fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn the_rule() {
        for ok in [
            "2026-10-24.md",
            ".todayd.json",
            ".todayd/templates/demo.md",
            "attachments/2026-10-18/화이트보드.png",
            "attachments/2026-10-18/my photo.png",
            "reminders/Reminders.md",
            "reminders/가족.md",
            "jobs/Jobs.md",
            "memory/About me.md",
            "memory/Memories.md",
            "memory/Facts.md",
            "articles/The Second Look of Getting Everything Right.md",
            "plans/2026-10-18.md",
        ] {
            assert_eq!(check(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "notes.md",
            "2026-02-30.md",
            "sub/2026-10-24.md",
            "../2026-10-24.md",
            "attachments/../2026-10-24.md",
            "attachments/./x.png",
            "attachments//x.png",
            "attachments/.hidden.png",
            "attachments/2026-10-18/.shot.png.todayd-tmp",
            ".2026-10-24.md.todayd-tmp",
            "/2026-10-24.md",
            "attachments\\x.png",
            "attachments",
            ".todayd",
            ".git/config",
            "attachments/a\nb.png",
            "reminders",
            "reminders/a/b.md",
            "reminders/a.txt",
            "reminders/.a.md",
            "reminders/@jobs.md",
            "jobs/Other.md",
            "jobs/a/Jobs.md",
            "memory/Other.md",
            "memory/a/Memories.md",
            "articles/a/b.md",
            "plans/notes.md",
            "plans/2026/2026-10-18.md",
            "articles/a.html",
            "articles/.a.md",
        ] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn scan_finds_what_syncs_and_skips_the_rest() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let write = |p: &str| {
            let full = root.join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, p).unwrap();
        };
        for p in [
            "2026-10-24.md",
            ".todayd.json",
            ".todayd/templates/demo.md",
            "attachments/2026-10-18/a.png",
            "notes.md",
            "sub/2026-10-23.md",
            ".hidden.md",
            ".2026-10-24.md.todayd-tmp",
            "attachments/2026-10-18/.b.png",
            "attachments/.cache/c.png",
            "reminders/Reminders.md",
            "reminders/old/x.md",
            "memory/Memories.md",
            "memory/Notes.md",
            "jobs/Jobs.md",
            "jobs/Other.md",
            "articles/An essay.md",
            "articles/page.html",
            "plans/2026-10-18.md",
            "plans/draft.md",
        ] {
            write(p);
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("2026-10-24.md"), root.join("2026-10-22.md")).unwrap();
            std::os::unix::fs::symlink(root.join("sub"), root.join("attachments/linked")).unwrap();
        }
        let paths: Vec<String> = scan(root).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(paths, [".todayd.json", ".todayd/templates/demo.md", "2026-10-24.md", "articles/An essay.md", "attachments/2026-10-18/a.png", "jobs/Jobs.md", "memory/Memories.md", "plans/2026-10-18.md", "reminders/Reminders.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_refuses_symlinks_on_the_way() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root = dir.path();
        std::os::unix::fs::symlink(outside.path(), root.join("attachments")).unwrap();
        assert!(resolve(root, "attachments/2026-10-18/a.png").is_err());
        assert_eq!(resolve(root, "2026-10-24.md").unwrap(), root.join("2026-10-24.md"));
        assert!(resolve(root, "../x.md").is_err());
        fs::create_dir(root.join("2026-10-23.md")).unwrap();
        assert!(resolve(root, "2026-10-23.md").is_err());
    }
}
