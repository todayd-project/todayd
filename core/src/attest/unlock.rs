//! What a client hands a private pod once it has checked it
//! (docs/areas/private-pod.md, "The unlock"): the pod boots with nothing of
//! its customer's and serves nothing, and everything a customer could
//! differ in comes here, over the attested connection, and stays in the
//! pod's memory.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{connect::Attested, password};
use crate::sync::api::JournalInfo;

pub const PATH: &str = "/unlock";
/// The `kind` of a pod's answer to anything else while it is locked (423).
pub const LOCKED: &str = "locked";
/// A pod already unlocked with another key (409).
pub const OTHER_KEY: &str = "other_key";
/// What is kept isn't what this client should find: an old copy put back,
/// a journal gone, an object changed (409).
pub const REFUSED: &str = "refused";
/// The password doesn't open the pod's keyring: it is wrong, or it was
/// replaced on another device (403). Also a key given to a pod whose key
/// is kept under a password.
pub const WRONG_PASSWORD: &str = "password";
/// No keyring is kept at the place, and none was to be made (404).
pub const NO_KEYRING: &str = "no_keyring";
/// A hosted pod, asked without the ticket of its session, or with one
/// that isn't its own (403): it answers its owner's devices only.
pub const NO_TICKET: &str = "no_ticket";

/// What the pod's keyring is, before an unlock (`Ask`, answered with
/// `Keyring`): the salt to make a key from my password under.
pub const KEYRING_PATH: &str = "/keyring";
/// A new password for the pod, from a paired device of an unlocked pod
/// (`password::Made`, answered with `Replaced`).
pub const SET_PASSWORD_PATH: &str = "/api/v1/keyring";

/// Where the pod's lasting copy is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub bucket: String,
    pub region: String,
    /// The pod's place in the bucket.
    pub prefix: String,
    /// How many bytes the pod may keep there, everything counted, where
    /// whoever gave the place set a limit (a hosted pod's account).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<u64>,
}

/// The bucket's credentials. They guard against deleting and writing over;
/// reading is guarded by the key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub access_key: String,
    pub secret_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_token: Option<String>,
}

// No `Debug`: it holds the key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Unlock {
    /// The customer's key, 64 hex digits. Without one, `plain` has to be
    /// said: a missing key is never read as "keep it unencrypted".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub plain: bool,
    /// In place of the key: one made from my password under the keyring's
    /// salt (password.rs), which opens the journal key the pod keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<password::Made>,
    /// With a password: make the keyring if there is none (a new pod),
    /// under a new journal key.
    #[serde(default)]
    pub create: bool,
    /// The last keyring generation this client saw: an older keyring, or
    /// none where one was, is refused.
    #[serde(default)]
    pub generation: u64,
    /// A device that pairs if it must: the pod gives a code to pair with
    /// when `token` isn't one of its devices (none yet, or removed when the
    /// password was replaced). Whoever unlocks holds the key, so the pod
    /// gives one.
    #[serde(default)]
    pub pair: bool,
    /// The device's token, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub store: Place,
    pub credentials: Credentials,
    /// The last rev this client's devices saw of each journal, by its id.
    /// The pod refuses a copy behind it, or without the journal.
    #[serde(default)]
    pub seen: BTreeMap<String, u64>,
    /// The customer's time zone, by its name (`Asia/Seoul`): a sandbox
    /// boots in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// The control plane's ticket for this start of the sandbox, which its
    /// meter of Todayd's credits opens with (meter.rs), passed on as the
    /// session's answer gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<super::meter::Ticket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unlocked {
    /// The journals the pod now serves, with their revs: what to say is
    /// `seen` the next time.
    pub journals: Vec<JournalInfo>,
    /// A pod with no devices yet, or a device that isn't one of its own:
    /// the code to pair with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_code: Option<String>,
    /// It was unlocked already, with this key: only the credentials were
    /// taken.
    #[serde(default)]
    pub again: bool,
    /// The pod's memory as its system counts it, when it can say: a
    /// sandbox has no console to tell its owner, or its host, anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    /// How long the unlock took in the pod, from the ask to the answer:
    /// the store read back and the journals loaded. The rest of what the
    /// device waited is the network's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_ms: Option<u64>,
    /// The keyring's generation, for a pod kept under a password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
}

/// Asks a locked pod what its keyring is (`KEYRING_PATH`).
#[derive(Clone, Serialize, Deserialize)]
pub struct Ask {
    pub store: Place,
    pub credentials: Credentials,
    /// The session's ticket, as an unlock brings it (`Unlock::meter`): a
    /// hosted pod answers only who brings it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<super::meter::Ticket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyring {
    /// None: no keyring is kept there.
    pub keyring: Option<password::Info>,
}

/// A new password for the pod (`SET_PASSWORD_PATH`).
#[derive(Clone, Serialize, Deserialize)]
pub struct SetPassword {
    /// The key made from the new password, under a new salt.
    pub new: password::Made,
    /// The key made from the current password under the keyring's salt,
    /// 64 hex digits: a pod with a keyring takes a new password only with
    /// it, so a device left open isn't enough to take the pod from me.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

/// A new password taken (`SET_PASSWORD_PATH`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Replaced {
    pub generation: u64,
    /// The devices whose access was removed.
    pub removed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub total_mb: u64,
    /// What is left for programs, the folders in memory taken off.
    pub available_mb: u64,
    /// What the folders in memory hold (`Shmem`): in a sandbox, the
    /// journals and the pod's data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volumes_mb: Option<u64>,
}

impl Memory {
    /// The system's memory now, from `/proc/meminfo`; none where there is
    /// no such file.
    pub fn now() -> Option<Self> {
        Self::from_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
    }

    fn from_meminfo(text: &str) -> Option<Self> {
        let mb = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':')?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()).map(|kb| kb / 1024);
        Some(Self { total_mb: mb("MemTotal")?, available_mb: mb("MemAvailable")?, volumes_mb: mb("Shmem") })
    }
}

/// Why the pod said no: its `kind` and its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: String,
    pub message: String,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Unlocks the pod at `url` over a connection already checked.
pub async fn unlock(attested: &Attested, url: &str, unlock: &Unlock) -> Result<Unlocked, Refusal> {
    // Reading a journal back takes longer than the client's usual wait.
    post(attested, url, PATH, None, unlock, 300).await
}

/// What the pod's keyring is: asked before an unlock with a password.
pub async fn keyring(attested: &Attested, url: &str, ask: &Ask) -> Result<Option<password::Info>, Refusal> {
    Ok(post::<_, Keyring>(attested, url, KEYRING_PATH, None, ask, 60).await?.keyring)
}

/// Puts the pod's journal key under a new password, as the paired device
/// of `token`. A replacement removes every other device's access.
pub async fn set_password(attested: &Attested, url: &str, token: &str, ask: &SetPassword) -> Result<Replaced, Refusal> {
    post(attested, url, SET_PASSWORD_PATH, Some(token), ask, 60).await
}

async fn post<B: Serialize, T: serde::de::DeserializeOwned>(attested: &Attested, url: &str, path: &str, token: Option<&str>, body: &B, wait_s: u64) -> Result<T, Refusal> {
    let other = |message: String| Refusal { kind: "pod".into(), message };
    let body = serde_json::to_vec(body).map_err(|e| other(e.to_string()))?;
    let send = || {
        let mut request = attested
            .http
            .post(format!("{}{path}", url.trim_end_matches('/')))
            .timeout(std::time::Duration::from_secs(wait_s))
            .header("content-type", "application/json")
            .body(body.clone());
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        request.send()
    };
    let offline = |e: reqwest::Error| Refusal { kind: "offline".into(), message: format!("The pod didn't answer: {e}") };
    let mut response = send().await.map_err(offline)?;
    // Asked too often (every caller together, DOOR-3): once more, after its wait.
    if let Some(wait) = super::connect::busy_wait(&response) {
        tokio::time::sleep(wait).await;
        response = send().await.map_err(offline)?;
    }
    let status = response.status();
    let body = response.bytes().await.map_err(|e| Refusal { kind: "offline".into(), message: format!("The pod's answer broke off: {e}") })?;
    if status.is_success() {
        return serde_json::from_slice(&body).map_err(|e| other(format!("The pod's answer can't be read: {e}")));
    }
    let said = serde_json::from_slice::<serde_json::Value>(&body).ok();
    let field = |name: &str| said.as_ref().and_then(|v| v.get(name).and_then(|m| m.as_str()).map(str::to_owned));
    Err(Refusal { kind: field("kind").unwrap_or_else(|| "pod".into()), message: field("message").unwrap_or_else(|| format!("The pod answered {status}")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_read_from_meminfo() {
        let text = "MemTotal:         704512 kB\nMemFree:  1000 kB\nMemAvailable:     215040 kB\nShmemHugePages: 0 kB\nShmem:             40960 kB\n";
        assert_eq!(Memory::from_meminfo(text), Some(Memory { total_mb: 688, available_mb: 210, volumes_mb: Some(40) }));
        assert_eq!(Memory::from_meminfo("MemTotal: 1024 kB\n"), None);
    }
}
