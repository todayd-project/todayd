//! The journals being brought to a phone from its pod, from Add to phone until each is opened or let be: the page
//! says how far one is, and then that it is ready (Arrived.tsx). It never switches by itself under someone writing.
//! Kept in `state.json` by the journals' ids (a phone's folders may move with an update), so it outlives the app.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::AppHandle;
use todayd_core::{journal::Result, registry, settings, sync::state};

use crate::{config_dir, prefs};

/// The journals on their way or here and not yet opened (`Kept`), the first asked for first.
const ARRIVALS: &str = "arrivals";
/// How to switch journals: `due` once a journal has been opened or let be, `said` when that line was put away.
const HINT: &str = "switch_hint";

#[derive(Serialize, Deserialize)]
struct Kept {
    id: String,
    /// Its text is all here. Kept: a later sync of its photos may fail.
    here: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Arrival {
    id: String,
    name: String,
    path: String,
    /// Its text is all here.
    ready: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Arrivals {
    journals: Vec<Arrival>,
    /// The line on how to switch journals is to be shown, the once.
    hint: bool,
}

fn kept(dir: &Path) -> Vec<Kept> {
    prefs::value(dir, ARRIVALS).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// The journal `id` is on its way.
pub(crate) fn expect(dir: &Path, id: &str) -> Result<()> {
    let mut kept = kept(dir);
    if !kept.iter().any(|had| had.id == id) {
        kept.push(Kept { id: id.to_owned(), here: false });
        prefs::set_value(dir, ARRIVALS, json!(kept))?;
    }
    Ok(())
}

/// A sync of the journal `id` ended well: whether that is news, of one on its way.
pub(crate) fn here(dir: &Path, id: &str) -> Result<bool> {
    let mut kept = kept(dir);
    let Some(one) = kept.iter_mut().find(|had| had.id == id && !had.here) else { return Ok(false) };
    one.here = true;
    prefs::set_value(dir, ARRIVALS, json!(kept))?;
    Ok(true)
}

/// The journal `id` was opened, or let be for now: no more said of it, and how to switch is said once.
pub(crate) fn done(dir: &Path, id: &str) -> Result<()> {
    let mut kept = kept(dir);
    let before = kept.len();
    kept.retain(|had| had.id != id);
    if kept.len() == before {
        return Ok(());
    }
    prefs::set_value(dir, ARRIVALS, json!(kept))?;
    if prefs::value(dir, HINT).is_none() && registry::list(dir).len() > 1 {
        prefs::set_value(dir, HINT, json!("due"))?;
    }
    Ok(())
}

fn read(dir: &Path) -> Arrivals {
    let listed = registry::list(dir);
    let states = state::all(dir);
    let journals = kept(dir)
        .into_iter()
        // One taken off the phone since has no state, and isn't on its way.
        .filter_map(|Kept { id, here }| {
            let (key, state) = states.iter().find(|(key, s)| *key == id || s.journal_id.as_deref() == Some(&id))?;
            let path = listed.iter().find(|k| k.id.as_deref() == Some(&id) || k.path == state.journal || state::path_key(Path::new(&k.path)) == *key)?.path.clone();
            let root = Path::new(&path);
            let name = settings::read(root).name.or_else(|| Some(root.file_name()?.to_string_lossy().into_owned()))?;
            Some(Arrival { id, name, path, ready: here })
        })
        .collect();
    Arrivals { journals, hint: prefs::value(dir, HINT).as_ref().and_then(|v| v.as_str()) == Some("due") }
}

#[tauri::command(async)]
pub fn arrivals(app: AppHandle) -> Result<Arrivals> {
    Ok(read(&config_dir(&app)?))
}

/// Not now: the journal `id` stays here, and isn't spoken of again.
#[tauri::command(async)]
pub fn arrival_let_be(app: AppHandle, id: &str) -> Result<Arrivals> {
    let dir = config_dir(&app)?;
    done(&dir, id)?;
    Ok(read(&dir))
}

/// The line on how to switch journals was read.
#[tauri::command(async)]
pub fn switch_hint_said(app: AppHandle) -> Result<()> {
    prefs::set_value(&config_dir(&app)?, HINT, json!("said"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_brought_is_on_its_way_then_ready_until_opened_and_switching_is_told_once() {
        let (config, at) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let dir = config.path();
        let folder = |name: &str| {
            let folder = at.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            registry::opened(dir, &folder).unwrap();
            folder
        };
        folder("Mine");
        let garden = folder("Garden");
        let on = state::State { pod: "p_1".into(), journal_id: Some("j_1".into()), journal: garden.to_string_lossy().into_owned(), ..Default::default() };
        expect(dir, "j_1").unwrap();
        expect(dir, "j_1").unwrap();
        assert!(read(dir).journals.is_empty(), "nothing of it here yet");
        state::save(dir, &state::path_key(&garden), &on).unwrap();
        let said = read(dir);
        assert_eq!(said.journals.iter().map(|a| (a.name.as_str(), a.ready)).collect::<Vec<_>>(), [("Garden", false)]);
        assert!(!here(dir, "j_2").unwrap(), "not one on its way");
        assert!(here(dir, "j_1").unwrap() && !here(dir, "j_1").unwrap(), "news once");
        assert!(read(dir).journals[0].ready && !read(dir).hint);
        // Another journal opened changes nothing; this one ends it, and how to switch is due.
        done(dir, "j_2").unwrap();
        assert_eq!(read(dir).journals.len(), 1);
        done(dir, "j_1").unwrap();
        assert_eq!(read(dir), Arrivals { journals: vec![], hint: true });
        prefs::set_value(dir, HINT, json!("said")).unwrap();
        expect(dir, "j_1").unwrap();
        done(dir, "j_1").unwrap();
        assert!(!read(dir).hint, "told once");
    }
}
