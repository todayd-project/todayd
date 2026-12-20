//! Secrets of this computer: the calendar's iCal addresses, later API keys.
//! They live in the app's config folder (`secrets.json`, beside `state.json`)
//! and never in the journal, where they would travel with the notes
//! (docs/areas/templates.md, "Settings and secrets").
//!
//! Only this module touches the file, so it can move to the OS keyring
//! later without changing its callers. Values are strings, as a keyring
//! stores them. The file is readable only by its owner (`0600`) and written
//! atomically, one key at a time, keeping the others.

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use serde_json::{Map, Value};

pub const FILE_NAME: &str = "secrets.json";

/// The secret called `name` in the config folder `dir`, if it is set.
pub fn get(dir: &Path, name: &str) -> Option<String> {
    Some(read_map(dir).remove(name)?.as_str()?.to_owned())
}

/// Stores `value` under `name`, keeping every other secret.
pub fn set(dir: &Path, name: &str, value: &str) -> io::Result<()> {
    let mut map = read_map(dir);
    map.insert(name.to_owned(), Value::String(value.to_owned()));
    write_map(dir, map)
}

/// Removes the secret called `name`, if it is set.
pub fn remove(dir: &Path, name: &str) -> io::Result<()> {
    let mut map = read_map(dir);
    if map.remove(name).is_none() {
        return Ok(());
    }
    write_map(dir, map)
}

/// The file's keys; empty if it is missing or isn't a JSON object.
fn read_map(dir: &Path) -> Map<String, Value> {
    match fs::read_to_string(dir.join(FILE_NAME)).map(|text| serde_json::from_str(&text)) {
        Ok(Ok(Value::Object(map))) => map,
        _ => Map::new(),
    }
}

/// Like `journal::atomic_write`, but the new file is created owner-only
/// rather than taking the old file's permissions, so a widened file is
/// narrowed again on the next write.
fn write_map(dir: &Path, map: Map<String, Value>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(FILE_NAME);
    let tmp = dir.join(format!(".{FILE_NAME}.todayd-tmp"));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        // `mode` applies only when the file is created; a leftover temp file
        // keeps its own.
        #[cfg(unix)]
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        file.write_all(Value::Object(map).to_string().as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn set_get_and_remove_keep_other_secrets() {
        let dir = TempDir::new().unwrap();
        assert_eq!(get(dir.path(), "calendar.ics_urls"), None);
        set(dir.path(), "calendar.ics_urls", "https://a\nhttps://b").unwrap();
        set(dir.path(), "llm.key", "k").unwrap();
        assert_eq!(get(dir.path(), "calendar.ics_urls").as_deref(), Some("https://a\nhttps://b"));
        remove(dir.path(), "calendar.ics_urls").unwrap();
        assert_eq!(get(dir.path(), "calendar.ics_urls"), None);
        assert_eq!(get(dir.path(), "llm.key").as_deref(), Some("k"));
        // Removing what isn't there writes nothing.
        remove(dir.path(), "nope").unwrap();
    }

    #[test]
    fn a_broken_file_reads_as_empty() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(FILE_NAME), "not json").unwrap();
        assert_eq!(get(dir.path(), "x"), None);
        fs::write(dir.path().join(FILE_NAME), r#"{"x": 3}"#).unwrap();
        assert_eq!(get(dir.path(), "x"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        set(dir.path(), "a", "1").unwrap();
        assert_eq!(mode(), 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        set(dir.path(), "b", "2").unwrap();
        assert_eq!(mode(), 0o600);
    }
}
