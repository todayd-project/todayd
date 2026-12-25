//! This device's pod (docs/epics/done/pods-and-journals.md, One pod per
//! device; docs/areas/pod-manifest.md): `pod.json` in a folder the caller
//! names (the app's config folder), never in a journal. One file for every
//! kind of pod, in three parts:
//!
//! - what the pod is (`Description`): its name, its address, and how a
//!   device reaches and trusts it (`Access`), the one thing the kinds
//!   differ in. The same on every device, and what an invitation carries
//!   (attest/code.rs);
//! - this device's place on it, once paired: the name the pod knows the
//!   device by, and an id that names the device's token and the pod in a
//!   journal's sync state (state.rs);
//! - nothing secret: the token is in secrets.rs, a private pod's password
//!   in the OS's keychain.
//!
//! A device has at most one pod, set up once: every journal of the device
//! is on it or on the device only. It is replaced (`add` with another
//! address) only while no journal of the device is on it, and leaving it
//! (`remove`) takes the file away whole.
//!
//! Until 2026-11-20 this was two files that said how each kind was built:
//! `pods.json`, a list of one, and beside it `private-pod.json` for a
//! private pod, which was told from another by comparing addresses.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use super::state::{self, State};
use crate::{journal::{self, Error, Result}, registry, secrets};

pub const FILE_NAME: &str = "pod.json";
/// The file's format, and an invitation's.
pub const VERSION: u32 = 1;

/// What a pod is, the same on every device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Description {
    /// What settings calls it: a private pod's name on its host, any
    /// other's host name.
    pub name: String,
    /// Where its API is, without a trailing slash.
    pub address: String,
    pub access: Access,
}

/// How a device reaches a pod and why it trusts it. A new way is a new
/// kind here, with what that way needs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Access {
    /// Over TLS to its address, trusting whoever runs it.
    Direct,
    /// A private pod: an AWS Nitro Sandbox, started by its host's session
    /// service and checked by its attestation before anything is sent
    /// (attest/session.rs). The fields are Nitro's own.
    AwsNitro {
        /// The session service on the pod's host, `http://<address>:7540`:
        /// asked for a session when there is no `control`, and empty with one.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        /// The control plane of a hosted pod, `https://api.<domain>`:
        /// asked for a session by an ask signed with the account's key
        /// (attest/account.rs), which places the pod on a host. The pod is
        /// then reached at its address by its name, through the front.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        control: Option<String>,
        /// The pod's place in the bucket, which the device hands the pod
        /// at the unlock. The host's to know, once it tells it.
        prefix: String,
        /// The good images (PCR0), in hex.
        images: Vec<String>,
        /// The devices a sandbox boots with (PCR5), in hex.
        devices: String,
    },
}

impl Description {
    /// An ordinary pod at `address`, named by its host.
    pub fn direct(address: &str) -> Self {
        let address = normal(address);
        Self { name: host_name(&address), address, access: Access::Direct }
    }

    /// As it must be whatever its kind; why not, if not (what a kind's
    /// own fields must be is its own to check: `session::Config`).
    pub fn checked(self) -> std::result::Result<Self, String> {
        if self.name.trim().is_empty() {
            Err("the pod has no name".into())
        } else if !self.address.starts_with("https://") && !self.address.starts_with("http://") {
            Err("the pod's address is an https:// or http:// address".into())
        } else {
            Ok(Self { address: normal(&self.address), ..self })
        }
    }
}

/// An address's host, with its port if it has one: an ordinary pod's name.
fn host_name(address: &str) -> String {
    address.split_once("://").map_or(address, |(_, host)| host).to_owned()
}

/// `pod.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: u32,
    pub pod: Description,
    /// The name the pod knows this device by; none until it is paired (a
    /// private pod described here whose password isn't entered yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// `p_` and 8 random hex characters, made at the pairing: names the
    /// device's token, and the pod in each journal's sync state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// This device's pod as the rest of the app uses it: paired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pod {
    pub id: String,
    /// As entered, without a trailing slash.
    pub address: String,
    /// The name the pod knows this device by.
    pub device: String,
}

/// The file in `dir`; none if it is missing, can't be read, or is of a
/// format this build doesn't know (the journals' sync then says they
/// aren't connected, and connecting again mends it).
pub fn manifest(dir: &Path) -> Option<Manifest> {
    let text = fs::read_to_string(dir.join(FILE_NAME)).ok()?;
    serde_json::from_str::<Manifest>(&text).ok().filter(|m| m.version == VERSION)
}

fn write(dir: &Path, manifest: &Manifest) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut text = serde_json::to_vec_pretty(manifest).map_err(io::Error::other)?;
    text.push(b'\n');
    journal::atomic_write(&dir.join(FILE_NAME), &text)
}

/// Writes what this device's pod is (a private pod, before its password
/// opens it and the device pairs; or the same pod again, with a new
/// image's measurements): the device keeps its place on a pod of the same
/// address, and has none yet on another. Another pod is refused while a
/// journal of this device is on the one it has (`ON_POD`).
///
/// For the pod this device is paired with, only the measurements may
/// change (`moved`): a description that names it with another host,
/// control plane or place, or as another kind of pod, is refused. Whoever
/// hands me a code or a file for my own pod can't have the device ask
/// their host for the sandbox and send it the key from my password (the
/// security review, 2026-11-28).
pub fn describe(dir: &Path, pod: Description) -> Result<()> {
    let pod = pod.checked().map_err(|why| Error::new("invalid", why))?;
    let (device, id) = match manifest(dir) {
        Some(had) if had.pod.address == pod.address => {
            if had.id.is_some() && moved(&had.pod, &pod) {
                return Err(Error::new("invalid", format!("This describes your pod {} with another host or place than the one this device is paired with, so it isn't taken: it may not be from your pod. To move to it all the same, disconnect from the pod first.", had.pod.name)));
            }
            (had.device, had.id)
        }
        Some(had) => {
            if let Some(id) = &had.id {
                refuse_on_pod(dir, &had.pod.address, id)?;
                secrets::remove(dir, &token_key(id))?;
            }
            (None, None)
        }
        None => (None, None),
    };
    Ok(write(dir, &Manifest { version: VERSION, pod, device, id })?)
}

/// Whether `new` puts the pod `had` somewhere else: another kind of pod,
/// or a private pod's session asked of another host or control plane, or
/// its store kept in another place. The measurements aren't looked at.
fn moved(had: &Description, new: &Description) -> bool {
    match (&had.access, &new.access) {
        (Access::Direct, Access::Direct) => false,
        (Access::AwsNitro { host, control, prefix, .. }, Access::AwsNitro { host: new_host, control: new_control, prefix: new_prefix, .. }) => {
            normal(host) != normal(new_host) || control.as_deref().map(normal) != new_control.as_deref().map(normal) || prefix != new_prefix || had.name != new.name
        }
        _ => true,
    }
}

/// Whether taking `pod` would change the images or devices this device
/// trusts for the pod it has (`None` when it has none, or another): asked
/// before a scanned code is taken, so I'm told (`pod_check_code`).
pub fn changes_trust(dir: &Path, pod: &Description) -> bool {
    let Some(had) = manifest(dir).filter(|had| had.id.is_some() && had.pod.address == normal(&pod.address)) else { return false };
    match (&had.pod.access, &pod.access) {
        (Access::AwsNitro { images, devices, .. }, Access::AwsNitro { images: new_images, devices: new_devices, .. }) => images != new_images || devices != new_devices,
        _ => false,
    }
}

/// The pods in `dir`: this device's, if it is paired with one.
pub fn list(dir: &Path) -> Vec<Pod> {
    device(dir).into_iter().collect()
}

/// This device's pod, if it is paired with one.
pub fn device(dir: &Path) -> Option<Pod> {
    let Manifest { pod, device, id, .. } = manifest(dir)?;
    Some(Pod { id: id?, address: pod.address, device: device? })
}

pub fn get(dir: &Path, id: &str) -> Option<Pod> {
    device(dir).filter(|pod| pod.id == id)
}

/// The address as kept and compared.
fn normal(address: &str) -> String {
    address.trim().trim_end_matches('/').to_owned()
}

fn refuse_on_pod(dir: &Path, address: &str, id: &str) -> Result<()> {
    let on = journals(dir, id).len();
    if on == 0 {
        return Ok(());
    }
    let journals = if on == 1 { "a journal of this device is".to_owned() } else { format!("{on} journals of this device are") };
    Err(Error::new(ON_POD, format!("This device's pod is {address}, and {journals} on it: keep each on this device only first, then use another pod")))
}

/// Makes the pod at `address`, where this device is `device`, with its
/// token, this device's pod: paired again with the same pod (or for the
/// first time with the one described here), what the pod is stays as
/// written and the device's place is updated (one token per device per
/// pod); another pod replaces it, as an ordinary one, with its token,
/// unless a journal of this device is on the one it has (`ON_POD`).
pub fn add(dir: &Path, address: &str, device: &str, token: &str) -> Result<Pod> {
    let address = normal(address);
    let (pod, id) = match manifest(dir) {
        Some(had) if had.pod.address == address => (had.pod, had.id),
        Some(had) => {
            if let Some(id) = &had.id {
                refuse_on_pod(dir, &had.pod.address, id)?;
                secrets::remove(dir, &token_key(id))?;
            }
            (Description::direct(&address), None)
        }
        None => (Description::direct(&address), None),
    };
    let id = match id {
        Some(id) => id,
        None => new_id()?,
    };
    secrets::set(dir, &token_key(&id), token.trim())?;
    write(dir, &Manifest { version: VERSION, pod, device: Some(device.to_owned()), id: Some(id.clone()) })?;
    Ok(Pod { id, address, device: device.to_owned() })
}

/// Refused: this device's pod has journals on it, so another can't take
/// its place.
pub const ON_POD: &str = "on_pod";

/// The journals of this device connected to the pod `id`, by key, with their
/// state. A state of a journal no longer in this device's list isn't one: it
/// was left behind, and kept the pod from being left (2026-12-25).
pub fn journals(dir: &Path, id: &str) -> Vec<(String, State)> {
    let listed = registry::list(dir);
    // By its folder, or its id: a folder moved is in the list before its state says so.
    let here = |key: &str, s: &State| {
        s.journal.is_empty()
            || listed.iter().any(|k| k.path == s.journal || state::path_key(Path::new(&k.path)) == key || k.id.as_deref().is_some_and(|id| id == key || s.journal_id.as_deref() == Some(id)))
    };
    state::all(dir).into_iter().filter(|(key, s)| s.pod == id && here(key, s)).collect()
}

/// Forgets this device's pod: its token and the file, whole, so nothing of
/// a pod the device left decides what it may join next. Only with no
/// journal of this device on it (`ON_POD`). A private pod's password stays
/// in the keychain: a secret of mine, not a part of the file.
pub fn remove(dir: &Path) -> Result<()> {
    let Some(had) = manifest(dir) else { return Ok(()) };
    if let Some(id) = &had.id {
        if !journals(dir, id).is_empty() {
            return Err(Error::new(ON_POD, "A journal of this device is still on the pod"));
        }
        // What a journal no longer here left of its sync.
        for (key, _) in state::all(dir).into_iter().filter(|(_, s)| &s.pod == id) {
            state::remove(dir, &key)?;
        }
        secrets::remove(dir, &token_key(id))?;
    }
    match fs::remove_file(dir.join(FILE_NAME)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Where the token for the pod `id` is kept (secrets.rs).
pub fn token_key(id: &str) -> String {
    format!("pod.token.{id}")
}

pub fn token(dir: &Path, id: &str) -> Option<String> {
    secrets::get(dir, &token_key(id))
}

fn new_id() -> io::Result<String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("No random bytes: {e}")))?;
    Ok(format!("p_{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn on(dir: &Path, key: &str, pod: &Pod) {
        state::save(dir, key, &State { pod: pod.id.clone(), ..State::default() }).unwrap();
    }

    fn nitro(name: &str) -> Description {
        Description {
            name: name.into(),
            address: format!("https://{name}.pods.todayd.example"),
            access: Access::AwsNitro { host: "http://100.64.0.7:7540".into(), control: None, prefix: "me".into(), images: vec!["0a0b".into()], devices: "0c".into() },
        }
    }

    #[test]
    fn paired_again_the_pod_stays_with_its_new_token() {
        let dir = TempDir::new().unwrap();
        let pod = add(dir.path(), " http://127.0.0.1:7531/ ", "desk", "tdp_1").unwrap();
        assert_eq!(pod.address, "http://127.0.0.1:7531");
        assert_eq!(token(dir.path(), &pod.id).as_deref(), Some("tdp_1"));
        let again = add(dir.path(), "http://127.0.0.1:7531", "desk 2", "tdp_2").unwrap();
        assert_eq!((again.id.as_str(), again.device.as_str()), (pod.id.as_str(), "desk 2"));
        assert_eq!(token(dir.path(), &pod.id).as_deref(), Some("tdp_2"));
        assert_eq!(device(dir.path()), Some(again.clone()));
        on(dir.path(), "j_1111111111111111", &again);
        assert_eq!(remove(dir.path()).unwrap_err().kind, ON_POD);
        state::remove(dir.path(), "j_1111111111111111").unwrap();
        remove(dir.path()).unwrap();
        assert!(device(dir.path()).is_none() && token(dir.path(), &pod.id).is_none());
        assert!(!dir.path().join(FILE_NAME).exists(), "the file goes whole");
    }

    #[test]
    fn what_a_journal_gone_left_of_its_sync_doesnt_keep_the_pod() {
        let dir = TempDir::new().unwrap();
        let pod = add(dir.path(), "http://127.0.0.1:7531", "desk", "tdp_1").unwrap();
        let folder = dir.path().join("Garden");
        fs::create_dir_all(&folder).unwrap();
        let root = folder.to_string_lossy().into_owned();
        registry::opened(dir.path(), &folder).unwrap();
        let key = state::path_key(&folder);
        state::save(dir.path(), &key, &State { pod: pod.id.clone(), journal: root.clone(), ..State::default() }).unwrap();
        assert_eq!(remove(dir.path()).unwrap_err().kind, ON_POD, "still in the list");
        registry::forget(dir.path(), &root).unwrap();
        state::save(dir.path(), &key, &State { pod: pod.id.clone(), journal: root, ..State::default() }).unwrap();
        assert!(journals(dir.path(), &pod.id).is_empty());
        remove(dir.path()).unwrap();
        assert!(device(dir.path()).is_none() && state::all(dir.path()).is_empty());
    }

    #[test]
    fn another_pod_takes_its_place_only_with_no_journal_on_it() {
        let dir = TempDir::new().unwrap();
        let old = add(dir.path(), "http://10.0.0.1:7531", "desk", "tdp_1").unwrap();
        on(dir.path(), "j_1111111111111111", &old);
        let refused = add(dir.path(), "http://10.0.0.2:7531", "desk", "tdp_2").unwrap_err();
        assert_eq!(refused.kind, ON_POD);
        assert_eq!(describe(dir.path(), nitro("test")).unwrap_err().kind, ON_POD);
        assert_eq!(device(dir.path()), Some(old.clone()));

        state::remove(dir.path(), "j_1111111111111111").unwrap();
        let new = add(dir.path(), "http://10.0.0.2:7531", "desk", "tdp_2").unwrap();
        assert_eq!(list(dir.path()), [new.clone()]);
        assert!(token(dir.path(), &old.id).is_none());
        assert_eq!(token(dir.path(), &new.id).as_deref(), Some("tdp_2"));
    }

    #[test]
    fn the_file_says_what_the_pod_is_the_same_way_for_both_kinds() {
        let dir = TempDir::new().unwrap();
        let read = || serde_json::from_str::<serde_json::Value>(&fs::read_to_string(dir.path().join(FILE_NAME)).unwrap()).unwrap();

        // An ordinary pod: named by its host, reached directly.
        let pod = add(dir.path(), "https://pod.example.ts.net/", "laptop", "tdp_1").unwrap();
        assert_eq!(
            read(),
            serde_json::json!({
                "version": 1,
                "pod": { "name": "pod.example.ts.net", "address": "https://pod.example.ts.net", "access": { "kind": "direct" } },
                "device": "laptop",
                "id": pod.id,
            })
        );
        remove(dir.path()).unwrap();

        // A private pod: described first, with no place for the device on
        // it until its password opens it and the device pairs.
        describe(dir.path(), nitro("test")).unwrap();
        assert_eq!(
            read(),
            serde_json::json!({
                "version": 1,
                "pod": {
                    "name": "test",
                    "address": "https://test.pods.todayd.example",
                    "access": { "kind": "aws-nitro", "host": "http://100.64.0.7:7540", "prefix": "me", "images": ["0a0b"], "devices": "0c" },
                },
            })
        );
        assert!(device(dir.path()).is_none());
        let paired = add(dir.path(), "https://test.pods.todayd.example", "phone", "tdp_2").unwrap();
        assert_eq!(manifest(dir.path()).unwrap().pod, nitro("test"), "pairing keeps what the pod is");
        assert_eq!(device(dir.path()), Some(paired.clone()));

        // The same pod described again (a new image): the device keeps its place.
        let mut newer = nitro("test");
        if let Access::AwsNitro { images, .. } = &mut newer.access {
            *images = vec!["0d0e".into()];
        }
        assert!(changes_trust(dir.path(), &newer) && !changes_trust(dir.path(), &nitro("test")));
        describe(dir.path(), newer.clone()).unwrap();
        assert_eq!(manifest(dir.path()).unwrap().pod, newer);
        assert_eq!(device(dir.path()), Some(paired.clone()));

        // But never with another host, control plane or place, or as an
        // ordinary pod: a code for my own pod can't send the device elsewhere.
        let with = |change: &dyn Fn(&mut String, &mut Option<String>, &mut String)| {
            let mut other = newer.clone();
            if let Access::AwsNitro { host, control, prefix, .. } = &mut other.access {
                change(host, control, prefix);
            }
            other
        };
        for other in [
            with(&|host, _, _| *host = "http://100.64.0.99:7540".into()),
            with(&|_, control, _| *control = Some("https://api.evil.example".into())),
            with(&|_, _, prefix| *prefix = "theirs".into()),
            Description { access: Access::Direct, ..newer.clone() },
        ] {
            assert!(describe(dir.path(), other).unwrap_err().message.contains("another host or place"));
            assert_eq!(manifest(dir.path()).unwrap().pod, newer);
        }
        assert_eq!(device(dir.path()), Some(paired));
    }

    #[test]
    fn a_file_of_another_format_or_a_bad_description_isnt_taken() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(FILE_NAME), r#"{ "version": 2, "pod": { "name": "x", "address": "https://x", "access": { "kind": "direct" } } }"#).unwrap();
        assert!(manifest(dir.path()).is_none());
        fs::write(dir.path().join(FILE_NAME), r#"{ "pods": [] }"#).unwrap();
        assert!(manifest(dir.path()).is_none());
        assert!(describe(dir.path(), Description { address: "x.example".into(), ..nitro("test") }).unwrap_err().message.contains("address"));
        assert!(describe(dir.path(), Description { name: " ".into(), ..nitro("test") }).unwrap_err().message.contains("name"));
    }
}
