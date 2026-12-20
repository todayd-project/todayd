//! The tools' secrets, synced between a device and its pod (SYNC-6). The
//! pod's copy is the source of truth: it runs the tools. Each device
//! keeps a copy in its own secrets.json for the journal, so a day it creates while the pod
//! is away still has its calendar.
//!
//! A device sends a secret only when it was saved there since the last
//! sync (`State::secrets_unsent`), with the time it was saved; the pod
//! keeps the later save (`accept`). Otherwise the device takes the pod's
//! values. So a device connecting with values of its own never pushes them
//! over the pod's: one the pod has never had goes up, a different one is
//! replaced, and the device remembers that to say so in settings.
//!
//! Secrets travel by their own route (`api::SECRETS`), never as journal
//! files, so they stay out of the pod's history. Only the secrets tools
//! declare sync (`tools::config::secret_keys`); the pod's token doesn't.

use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    api::{SecretChange, Secrets},
    client::Client,
    state::State,
};
use crate::{journal::Result, tools::config, secrets};

/// Now, as a secret's `saved_at`: sorts as text.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A secret on this device replaced by the pod's: shown in settings until
/// it is saved here again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replaced {
    pub key: String,
    /// The secret's name for people.
    pub label: String,
    /// The device whose value it now has.
    pub by: String,
}

/// The pod's side: takes the `changes` a device saved, each only if it is
/// newer than the pod's. Whether anything changed.
pub fn accept(pod: &mut BTreeMap<String, super::api::Saved>, changes: Vec<SecretChange>, device: &str) -> bool {
    let mut changed = false;
    for change in changes {
        if pod.get(&change.key).is_some_and(|saved| saved.saved_at >= change.saved_at) {
            continue;
        }
        pod.insert(change.key, super::api::Saved { value: change.value, saved_at: change.saved_at, by: device.to_owned() });
        changed = true;
    }
    changed
}

/// What this device sends: the secrets saved here since the last sync, and
/// those the pod has never had (stamped `now`).
fn to_send(local: &BTreeMap<String, Option<String>>, unsent: &BTreeMap<String, String>, pod: &Secrets, now: &str) -> Vec<SecretChange> {
    local
        .iter()
        .filter_map(|(key, value)| {
            let saved_at = match unsent.get(key) {
                Some(at) => at.clone(),
                None if value.is_some() && !pod.secrets.contains_key(key) => now.to_owned(),
                None => return None,
            };
            Some(SecretChange { key: key.clone(), value: value.clone(), saved_at })
        })
        .collect()
}

/// Values to write here, by key; `None` removes.
type Writes = Vec<(String, Option<String>)>;

/// What changes here to match the pod: the values to write (`None`:
/// remove), and the secrets whose value here was replaced by another's
/// rather than simply updated: one saved here that lost to a later save,
/// or one this device had before it ever synced it.
fn to_take(
    local: &BTreeMap<String, Option<String>>,
    unsent: &BTreeMap<String, String>,
    synced: &BTreeMap<String, String>,
    pod: &Secrets,
) -> (Writes, Vec<(String, String)>) {
    let (mut writes, mut replaced) = (Vec::new(), Vec::new());
    for (key, value) in local {
        let Some(saved) = pod.secrets.get(key) else { continue };
        if *value == saved.value {
            continue;
        }
        if unsent.contains_key(key) || (!synced.contains_key(key) && value.is_some()) {
            replaced.push((key.clone(), saved.by.clone()));
        }
        writes.push((key.clone(), saved.value.clone()));
    }
    (writes, replaced)
}

/// Syncs the tools' secrets in the journal's folder `dir` with the pod,
/// updating `state` (the caller saves it). Call it under the sync lock,
/// which `mark_saved` takes too.
pub async fn run(client: &Client, state: &mut State, dir: &Path) -> Result<()> {
    let keys = config::secret_keys();
    let local: BTreeMap<String, Option<String>> = keys.iter().map(|(key, _)| (key.clone(), secrets::get(dir, key))).collect();
    let mut pod = client.secrets().await?;
    let changes = to_send(&local, &state.secrets_unsent, &pod, &now());
    if !changes.is_empty() {
        let before = pod.rev;
        pod = client.put_secrets(&changes).await?;
        // Its own change, as with uploads (sync::run): no news to sync for.
        if state.rev == before && pod.rev == before + 1 {
            state.rev = pod.rev;
        }
    }
    let (writes, replaced) = to_take(&local, &state.secrets_unsent, &state.secrets_synced, &pod);
    for (key, value) in writes {
        match value {
            Some(value) => secrets::set(dir, &key, &value)?,
            None => secrets::remove(dir, &key)?,
        }
    }
    for (key, by) in replaced {
        let label = keys.iter().find(|(k, _)| *k == key).map_or_else(|| key.clone(), |(_, label)| label.clone());
        state.secrets_replaced.retain(|r| r.key != key);
        state.secrets_replaced.push(Replaced { key, label, by });
    }
    state.secrets_unsent.clear();
    for (key, saved) in &pod.secrets {
        state.secrets_synced.insert(key.clone(), saved.saved_at.clone());
    }
    Ok(())
}

/// Notes that the secret `key` was saved on this device, to be sent at the
/// next sync.
pub fn mark_saved(state: &mut State, key: &str) {
    state.secrets_unsent.insert(key.to_owned(), now());
    state.secrets_replaced.retain(|r| r.key != key);
}

#[cfg(test)]
mod tests {
    use super::super::api::Saved;
    use super::*;

    fn saved(value: Option<&str>, at: &str, by: &str) -> Saved {
        Saved { value: value.map(str::to_owned), saved_at: at.to_owned(), by: by.to_owned() }
    }

    fn map<V: Clone>(pairs: &[(&str, V)]) -> BTreeMap<String, V> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn pod(pairs: &[(&str, Saved)]) -> Secrets {
        Secrets { rev: 1, secrets: map(pairs) }
    }

    const KEY: &str = "calendar.ics_urls";

    #[test]
    fn the_pod_keeps_the_later_save() {
        let mut secrets = map(&[(KEY, saved(Some("a"), "2026-10-25T10:00:00.000Z", "desk"))]);
        let change = |value: &str, at: &str| SecretChange { key: KEY.into(), value: Some(value.into()), saved_at: at.into() };
        assert!(!accept(&mut secrets, vec![change("old", "2026-10-25T09:00:00.000Z")], "laptop"));
        assert_eq!(secrets[KEY].value.as_deref(), Some("a"));
        assert!(accept(&mut secrets, vec![change("new", "2026-10-25T11:00:00.000Z")], "laptop"));
        assert_eq!(secrets[KEY], saved(Some("new"), "2026-10-25T11:00:00.000Z", "laptop"));
    }

    #[test]
    fn only_saves_made_here_and_values_the_pod_never_had_go_up() {
        let local = map(&[(KEY, Some("mine".to_owned())), ("llm.key", Some("k".to_owned())), ("other.x", None)]);
        let pod = pod(&[(KEY, saved(Some("pods"), "2026-10-25T10:00:00.000Z", "desk"))]);
        // Connecting: the calendar isn't sent over the pod's, the key the pod lacks is.
        let sent = to_send(&local, &BTreeMap::new(), &pod, "NOW");
        assert_eq!(sent, vec![SecretChange { key: "llm.key".into(), value: Some("k".into()), saved_at: "NOW".into() }]);
        // Saved here: sent with the time it was saved, also a removal.
        let unsent = map(&[(KEY, "T1".to_owned()), ("other.x", "T2".to_owned())]);
        let sent = to_send(&local, &unsent, &pod, "NOW");
        assert_eq!(sent.len(), 3);
        assert_eq!(sent.iter().find(|c| c.key == "other.x").unwrap().value, None);
    }

    #[test]
    fn the_pods_values_are_taken_and_replacements_noted() {
        let local = map(&[(KEY, Some("mine".to_owned())), ("llm.key", Some("k".to_owned()))]);
        let pod = pod(&[(KEY, saved(Some("pods"), "T", "desk")), ("llm.key", saved(None, "T", "desk"))]);
        // Never synced: both replaced, the one this device had noted.
        let (writes, replaced) = to_take(&local, &BTreeMap::new(), &BTreeMap::new(), &pod);
        assert_eq!(writes, vec![(KEY.to_owned(), Some("pods".to_owned())), ("llm.key".to_owned(), None)]);
        assert_eq!(replaced.len(), 2);
        // Synced before: another device's change, simply taken.
        let synced = map(&[(KEY, "S".to_owned()), ("llm.key", "S".to_owned())]);
        let (writes, replaced) = to_take(&local, &BTreeMap::new(), &synced, &pod);
        assert_eq!((writes.len(), replaced.len()), (2, 0));
        // Saved here and lost to a later save elsewhere: noted.
        let (_, replaced) = to_take(&local, &map(&[(KEY, "T0".to_owned())]), &synced, &pod);
        assert_eq!(replaced, vec![(KEY.to_owned(), "desk".to_owned())]);
    }
}
