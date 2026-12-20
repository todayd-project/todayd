//! Sharing to Todayd from another app on the phone (use case "Collect from
//! my phone"; `docs/areas/android.md`). Android lists the app for shared
//! images and text (the manifest's `SEND` filters); `MainActivity.kt` copies
//! the shared images into the app's cache, since a shared image is a
//! content address only the receiving activity may read for a while, and
//! hands their paths with the text here as JSON (`shared_content`), whether
//! the share started the app or found it running. The page takes it
//! (`take_share`), told by a `share` event if it is up, and adds it to today
//! as a new entry with a reply started under it (the developer, 2026-11-06:
//! "open on it, reply ready").

// Used on the phone only, and in the tests everywhere.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

/// What another app shared: its text, its subject (a page's title, often)
/// and its files (images, or files for the agent), as copies in the app's
/// cache.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

impl Share {
    /// Whether there is anything to add.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.text.as_deref().is_none_or(|t| t.trim().is_empty()) && self.subject.as_deref().is_none_or(|t| t.trim().is_empty())
    }
}

static SHARE: Mutex<Option<Share>> = Mutex::new(None);
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

pub fn set_app(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

/// The share from `json`, as `MainActivity` sends it, if it has anything.
pub fn share_of(json: &str) -> Option<Share> {
    serde_json::from_str::<Share>(json).ok().filter(|s| !s.is_empty())
}

/// Keeps a share for the page, and tells it if it is up.
fn keep(share: Share) {
    *SHARE.lock().unwrap() = Some(share);
    if let Some(app) = APP.get() {
        use tauri::Emitter;
        let _ = app.emit("share", ());
    }
}

/// The share waiting for the page, taken once.
#[tauri::command]
pub fn take_share() -> Option<Share> {
    SHARE.lock().unwrap().take()
}

/// Adds a share's files (`MainActivity` copied them into the cache's
/// `shared/` folder): an image to the attachments of `date`, named from
/// the sending app's name for it and its bytes' format (`add_named_image`);
/// any other file to the pod, for the agent, as one picked is (`pod::upload`,
/// which refuses what isn't a kind taken). The copies are removed. Only
/// files in a folder named `shared`.
#[tauri::command]
pub async fn add_shared_files(app: tauri::AppHandle, state: tauri::State<'_, crate::AppState>, date: String, files: Vec<std::path::PathBuf>) -> todayd_core::journal::Result<todayd_core::attachments::Added> {
    let journal = state.journal()?;
    let mut added = todayd_core::attachments::Added::default();
    for file in files {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shown = shown_name(&name).to_owned();
        let kept = if !in_shared(&file) {
            Err(todayd_core::journal::Error::new("invalid", "Not a shared file"))
        } else {
            match crate::pod::read_for_upload(&file) {
                Ok(bytes) => match journal.add_named_image(&date, &shown, &bytes) {
                    Err(e) if e.kind == "not_image" => crate::pod::upload(&app, &state, &shown, bytes).await,
                    other => other,
                },
                Err(e) => Err(e),
            }
        };
        match kept {
            Ok(attachment) => added.added.push(attachment),
            Err(e) => added.refused.push(format!("{shown} ({})", e.message)),
        }
        if in_shared(&file) {
            let _ = std::fs::remove_file(&file);
        }
    }
    Ok(added)
}

/// Whether `file` is in a folder named `shared`, where `MainActivity` puts a share's copies.
fn in_shared(file: &std::path::Path) -> bool {
    file.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "shared")
}

/// A copy's name without the `<n>-` that `MainActivity` puts before it, to keep two apart.
fn shown_name(name: &str) -> &str {
    name.split_once('-').map_or(name, |(_, rest)| rest)
}

/// Called by `MainActivity` with what was shared, as JSON.
#[cfg(target_os = "android")]
#[jni::jni_mangle("dev.todayd.app.MainActivity")]
pub fn shared_content<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, json: jni::objects::JString<'caller>) {
    env.with_env(|env| -> jni::errors::Result<()> {
        if let Some(share) = share_of(&json.try_to_string(env)?) {
            keep(share);
        }
        Ok(())
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_from_its_json() {
        let share = share_of(r#"{"text":"https://x.com/levelsio/status/1","subject":null,"files":[]}"#).unwrap();
        assert_eq!(share.text.as_deref(), Some("https://x.com/levelsio/status/1"));
        let photo = share_of(r#"{"files":["/cache/shared/a.png"]}"#).unwrap();
        assert_eq!(photo.files, ["/cache/shared/a.png"]);
        // Nothing in it: nothing to add.
        assert_eq!(share_of(r#"{"text":"  ","files":[]}"#), None);
        assert_eq!(share_of("not json"), None);
        keep(photo.clone());
        assert_eq!(take_share(), Some(photo));
        assert_eq!(take_share(), None);
    }

    #[test]
    fn a_shared_copy_by_its_folder_and_its_name() {
        assert!(in_shared(std::path::Path::new("/cache/shared/0-report.pdf")));
        assert!(!in_shared(std::path::Path::new("/data/journal/0-report.pdf")));
        assert_eq!(shown_name("0-report.pdf"), "report.pdf");
        assert_eq!(shown_name("12-a-b.csv"), "a-b.csv");
        assert_eq!(shown_name("plain"), "plain");
    }
}
