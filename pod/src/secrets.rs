//! A journal's tool secrets on the pod (SYNC-6), in the journal's folder
//! of the pod's data, never in the journal: the values in `secrets.json`,
//! as the core's secrets.rs keeps them (so the pod's runner reads them as
//! a device's does), and when and where each was saved in `secrets-saved.json`.
//! Devices send what they saved and take the rest (core
//! `sync::secrets`).

use std::{collections::BTreeMap, fs, io, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};
use todayd_core::{
    journal, secrets,
    sync::{
        api::{SecretChange, Saved},
        secrets::accept,
    },
};

const SAVED: &str = "secrets-saved.json";

#[derive(Clone, Serialize, Deserialize)]
struct When {
    saved_at: String,
    by: String,
}

pub struct Secrets {
    /// The journal's folder of the pod's data; the runner's secrets folder.
    dir: PathBuf,
    lock: Mutex<()>,
}

impl Secrets {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, lock: Mutex::new(()) }
    }

    /// Every secret ever saved, removed ones with no value.
    pub fn all(&self) -> io::Result<BTreeMap<String, Saved>> {
        let _guard = self.lock.lock().unwrap();
        self.read()
    }

    /// Takes the changes `device` saved that are newer than the pod's;
    /// every secret after, and whether anything changed.
    pub fn put(&self, changes: Vec<SecretChange>, device: &str, allowed: &[String]) -> io::Result<(BTreeMap<String, Saved>, bool)> {
        if let Some(change) = changes.iter().find(|c| !allowed.contains(&c.key)) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("No tool has a secret called {}", change.key)));
        }
        let _guard = self.lock.lock().unwrap();
        let mut all = self.read()?;
        let before = all.clone();
        if !accept(&mut all, changes, device) {
            return Ok((all, false));
        }
        for (key, saved) in &all {
            if before.get(key) == Some(saved) {
                continue;
            }
            match &saved.value {
                Some(value) => secrets::set(&self.dir, key, value)?,
                None => secrets::remove(&self.dir, key)?,
            }
        }
        let when: BTreeMap<&String, When> =
            all.iter().map(|(k, s)| (k, When { saved_at: s.saved_at.clone(), by: s.by.clone() })).collect();
        let text = serde_json::to_vec_pretty(&when).map_err(io::Error::other)?;
        fs::create_dir_all(&self.dir)?;
        journal::atomic_write(&self.dir.join(SAVED), &text)?;
        Ok((all, true))
    }

    fn read(&self) -> io::Result<BTreeMap<String, Saved>> {
        let when: BTreeMap<String, When> = match fs::read_to_string(self.dir.join(SAVED)) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{SAVED}: {e}")))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e),
        };
        Ok(when
            .into_iter()
            .map(|(key, w)| {
                let value = secrets::get(&self.dir, &key);
                (key, Saved { value, saved_at: w.saved_at, by: w.by })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn kept_beside_the_runners_secrets_and_removed_ones_remembered() {
        let dir = TempDir::new().unwrap();
        let store = Secrets::new(dir.path().to_owned());
        let allowed = vec!["calendar.ics_urls".to_owned()];
        let change = |value: Option<&str>, at: &str| SecretChange {
            key: "calendar.ics_urls".into(),
            value: value.map(str::to_owned),
            saved_at: at.into(),
        };
        let (all, changed) = store.put(vec![change(Some("https://a"), "T1")], "desk", &allowed).unwrap();
        assert!(changed);
        assert_eq!(all["calendar.ics_urls"].by, "desk");
        assert_eq!(secrets::get(dir.path(), "calendar.ics_urls").as_deref(), Some("https://a"));
        // An older save changes nothing.
        assert!(!store.put(vec![change(Some("old"), "T0")], "laptop", &allowed).unwrap().1);
        store.put(vec![change(None, "T2")], "laptop", &allowed).unwrap();
        assert_eq!(secrets::get(dir.path(), "calendar.ics_urls"), None);
        assert_eq!(store.all().unwrap()["calendar.ics_urls"], Saved { value: None, saved_at: "T2".into(), by: "laptop".into() });
        // Only the tools' secrets.
        let other = SecretChange { key: "pod.token.x".into(), value: Some("t".into()), saved_at: "T3".into() };
        assert!(store.put(vec![other], "desk", &allowed).is_err());
    }
}
