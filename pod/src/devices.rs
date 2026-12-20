//! The devices allowed to talk to the pod, each with its own bearer token
//! (docs/epics/done/pod-sync.md, Q4). They live in `devices.json` in the pod's
//! data folder, never in the journal.
//!
//! A token is shown once, when it is made, and only its SHA-256 hash is
//! kept, so a copy of the file doesn't let anyone in. The file is
//! owner-only (`0600`) and written atomically. It is read on every request,
//! so a token added or removed from the command line counts at once,
//! without a restart.

use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::{Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FILE_NAME: &str = "devices.json";

/// The devices' and the pairing codes' files are read, changed and
/// written whole, through one temp file each: one change at a time in this
/// process. Two devices pairing at once lost a code ("That code is wrong
/// or too old") or failed on the other's temp file (docs/epics/
/// private-pod-memory.md, PM-14).
static CHANGING: Mutex<()> = Mutex::new(());

pub(crate) fn changing() -> MutexGuard<'static, ()> {
    CHANGING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Every token starts with this, so a pod token is easy to recognise.
const PREFIX: &str = "tdp_";

/// One device the pod lets in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    /// The token's SHA-256, hex.
    token_sha256: String,
    /// When the token was made, local time, `YYYY-MM-DD HH:MM`.
    pub created: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    devices: Vec<Device>,
    /// The hashes of the tokens whose access was removed by a new password
    /// (`keep_only`): such a device is told why it is refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

fn read(dir: &Path) -> io::Result<File> {
    match fs::read_to_string(dir.join(FILE_NAME)) {
        Ok(text) => serde_json::from_str::<File>(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{FILE_NAME}: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(File::default()),
        Err(e) => Err(e),
    }
}

/// The devices in the data folder `dir`; none if the file is missing.
/// A file that can't be read is an error rather than "no devices", so a
/// damaged file is noticed instead of locking every device out quietly.
pub fn list(dir: &Path) -> io::Result<Vec<Device>> {
    Ok(read(dir)?.devices)
}

/// Makes a token for a new device called `name` and returns it. Refused if
/// a device has that name already.
pub fn add(dir: &Path, name: &str) -> io::Result<String> {
    let _changing = changing();
    add_held(dir, name)
}

fn add_held(dir: &Path, name: &str) -> io::Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "A device needs a name on one line"));
    }
    let mut devices = list(dir)?;
    if devices.iter().any(|d| d.name == name) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("A device named {name} exists")));
    }
    let token = new_token()?;
    devices.push(Device {
        name: name.to_owned(),
        token_sha256: hash(&token),
        created: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
    });
    write(dir, devices)?;
    Ok(token)
}

/// Makes a token for a new device called `name`, or `name 2`, `name 3`…
/// if it is taken (a device pairing names itself). Returns the token and
/// the name it got.
pub fn add_unique(dir: &Path, name: &str) -> io::Result<(String, String)> {
    let _changing = changing();
    add_unique_held(dir, name)
}

/// `add_unique` with `changing` held by the caller.
pub(crate) fn add_unique_held(dir: &Path, name: &str) -> io::Result<(String, String)> {
    let base = name.trim();
    let devices = list(dir)?;
    let mut name = base.to_owned();
    let mut n = 2;
    while devices.iter().any(|d| d.name == name) {
        name = format!("{base} {n}");
        n += 1;
    }
    Ok((add_held(dir, &name)?, name))
}

/// Removes the device called `name`; its token stops working at once.
/// Returns whether there was one.
pub fn remove(dir: &Path, name: &str) -> io::Result<bool> {
    let _changing = changing();
    let mut devices = list(dir)?;
    let before = devices.len();
    devices.retain(|d| d.name != name);
    if devices.len() == before {
        return Ok(false);
    }
    write(dir, devices)?;
    Ok(true)
}

/// The device whose token this is, if any.
pub fn find(dir: &Path, token: &str) -> io::Result<Option<Device>> {
    let hashed = hash(token);
    Ok(list(dir)?.into_iter().find(|d| d.token_sha256 == hashed))
}

/// Keeps the device called `name` only: every other one's token stops
/// working at once, and is told its access was removed (`was_removed`).
/// Returns how many were removed.
pub fn keep_only(dir: &Path, name: &str) -> io::Result<usize> {
    let _changing = changing();
    let mut file = read(dir)?;
    let (kept, gone): (Vec<Device>, Vec<Device>) = file.devices.into_iter().partition(|d| d.name == name);
    let count = gone.len();
    file.removed.extend(gone.into_iter().map(|d| d.token_sha256));
    file.devices = kept;
    write_file(dir, file)?;
    Ok(count)
}

/// Whether this token's access was removed by a new password.
pub fn was_removed(dir: &Path, token: &str) -> io::Result<bool> {
    let hashed = hash(token);
    Ok(read(dir)?.removed.contains(&hashed))
}

/// 32 random bytes from the OS, hex.
fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("No random bytes: {e}")))?;
    Ok(format!("{PREFIX}{}", hex(&bytes)))
}

pub(crate) fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write(dir: &Path, devices: Vec<Device>) -> io::Result<()> {
    let removed = read(dir)?.removed;
    write_file(dir, File { devices, removed })
}

fn write_file(dir: &Path, file: File) -> io::Result<()> {
    let mut text = serde_json::to_string_pretty(&file)?;
    text.push('\n');
    write_private(dir, FILE_NAME, &text)
}

/// Written like `secrets.json` in the core: a temp file created owner-only,
/// then renamed into place.
pub(crate) fn write_private(dir: &Path, file_name: &str, text: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(file_name);
    let tmp = dir.join(format!(".{file_name}.todayd-tmp"));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(text.as_bytes())?;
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
    fn a_new_token_finds_its_device_and_only_its_hash_is_kept() {
        let dir = TempDir::new().unwrap();
        let token = add(dir.path(), "desktop").unwrap();
        assert!(token.starts_with(PREFIX) && token.len() == PREFIX.len() + 64);
        assert_eq!(find(dir.path(), &token).unwrap().unwrap().name, "desktop");
        assert_eq!(find(dir.path(), "tdp_wrong").unwrap(), None);
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!text.contains(&token));
    }

    #[test]
    fn each_device_has_its_own_token() {
        let dir = TempDir::new().unwrap();
        let desktop = add(dir.path(), "desktop").unwrap();
        let laptop = add(dir.path(), "laptop").unwrap();
        assert_ne!(desktop, laptop);
        assert_eq!(find(dir.path(), &laptop).unwrap().unwrap().name, "laptop");
    }

    #[test]
    fn a_taken_or_blank_name_is_refused() {
        let dir = TempDir::new().unwrap();
        add(dir.path(), "desktop").unwrap();
        assert_eq!(add(dir.path(), "desktop").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(add(dir.path(), " ").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(add(dir.path(), "a\nb").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(list(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn a_device_pairing_with_a_taken_name_gets_a_number() {
        let dir = TempDir::new().unwrap();
        add(dir.path(), "laptop").unwrap();
        assert_eq!(add_unique(dir.path(), " laptop ").unwrap().1, "laptop 2");
        assert_eq!(add_unique(dir.path(), "laptop").unwrap().1, "laptop 3");
        assert_eq!(add_unique(dir.path(), "phone").unwrap().1, "phone");
    }

    #[test]
    fn a_removed_device_is_let_in_no_more() {
        let dir = TempDir::new().unwrap();
        let token = add(dir.path(), "desktop").unwrap();
        let kept = add(dir.path(), "laptop").unwrap();
        assert!(remove(dir.path(), "desktop").unwrap());
        assert!(!remove(dir.path(), "desktop").unwrap());
        assert_eq!(find(dir.path(), &token).unwrap(), None);
        assert!(find(dir.path(), &kept).unwrap().is_some());
    }

    #[test]
    fn a_new_password_keeps_one_device_and_the_others_are_told() {
        let dir = TempDir::new().unwrap();
        let desk = add(dir.path(), "desk").unwrap();
        let phone = add(dir.path(), "phone").unwrap();
        let laptop = add(dir.path(), "laptop").unwrap();
        assert_eq!(keep_only(dir.path(), "desk").unwrap(), 2);
        assert!(find(dir.path(), &desk).unwrap().is_some());
        for gone in [&phone, &laptop] {
            assert_eq!(find(dir.path(), gone).unwrap(), None);
            assert!(was_removed(dir.path(), gone).unwrap());
        }
        assert!(!was_removed(dir.path(), &desk).unwrap());
        // A device paired after still counts, and the removed stay told.
        let again = add(dir.path(), "phone").unwrap();
        assert!(find(dir.path(), &again).unwrap().is_some());
        assert!(was_removed(dir.path(), &phone).unwrap());
    }

    #[test]
    fn no_file_is_no_devices_but_a_damaged_one_is_an_error() {
        let dir = TempDir::new().unwrap();
        assert!(list(dir.path()).unwrap().is_empty());
        fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
        assert_eq!(list(dir.path()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        add(dir.path(), "desktop").unwrap();
        let mode = fs::metadata(dir.path().join(FILE_NAME)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
