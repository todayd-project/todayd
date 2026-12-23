//! The app's own updates, on a computer: a newer release is looked for at
//! start and once a day, said in one quiet line (Update.tsx), and installed
//! when asked. Tauri's updater does the work: it reads `latest.json` from
//! the endpoint in tauri.conf.json, downloads the archive it names, and
//! installs it only if its signature fits the public key in the config
//! and was made for the version announced (`requireSignedVersion`).
//!
//! Only where the app can replace itself (`on`): a Mac's app, and on Linux
//! an AppImage. A build installed by a package manager is updated by it,
//! and a dev build is not a release.
//!
//! `todayd --update` does the same with no window (`once`): the release
//! script's rehearsal runs an older build with it against the new archive
//! before a release is published (scripts/mac-release.sh).

use std::sync::Mutex;

use serde::Serialize;
use tauri::AppHandle;
use todayd_core::journal::{Error, Result};

/// The releases' page of a version, for "What's new".
const RELEASE_PAGE: &str = "https://github.com/todayd-project/todayd/releases/tag/v";

/// Where the app is with its update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Step {
    /// This build doesn't update itself: nothing is offered.
    Off,
    /// Not looked yet, or nothing was said the last time.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// `version` waits to be installed.
    Available,
    Updating,
    /// `version` is installed: the app's next start runs it.
    Ready,
    /// The check failed (no `version`), or the install of `version` did.
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Status {
    /// The version running.
    current: String,
    step: Step,
    /// The newer version found.
    version: Option<String>,
}

#[derive(Default)]
pub(crate) struct Updates {
    status: Mutex<Status>,
    #[cfg(desktop)]
    found: Mutex<Option<tauri_plugin_updater::Update>>,
}

/// Whether this build replaces itself with a newer one.
fn on(dev: bool, os: &str, appimage: bool) -> bool {
    !dev
        && match os {
            "macos" => true,
            // The updater replaces an AppImage's file and nothing else on Linux.
            "linux" => appimage,
            _ => false,
        }
}

#[cfg(desktop)]
fn on_here() -> bool {
    on(tauri::is_dev(), std::env::consts::OS, std::env::var_os("APPIMAGE").is_some())
}

/// What a check's answer makes of the status. A quiet check (the app's
/// own, unasked) says nothing of a failure or of being up to date, and
/// leaves a version found earlier as it is when it can't look.
fn after_check(was: &Status, found: std::result::Result<Option<String>, ()>, quiet: bool) -> Status {
    let (step, version) = match found {
        Ok(Some(version)) => (Step::Available, Some(version)),
        Ok(None) if quiet => (Step::Idle, None),
        Ok(None) => (Step::UpToDate, None),
        Err(()) if quiet => (was.step, was.version.clone()),
        Err(()) => (Step::Failed, None),
    };
    Status { current: was.current.clone(), step, version }
}

fn release_page(version: &str) -> String {
    format!("{RELEASE_PAGE}{}", version.trim_start_matches('v'))
}

#[cfg(desktop)]
mod desktop {
    use std::time::{Duration, SystemTime};

    use tauri::{Emitter, Manager};
    use tauri_plugin_updater::UpdaterExt;

    use super::*;

    /// The first look, once the app has started.
    const FIRST: Duration = Duration::from_secs(10);
    /// A day between looks, by the wall's clock: a timer stops while the computer sleeps (as wake.rs).
    const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
    const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);

    fn set(app: &AppHandle, change: impl FnOnce(&mut Status)) -> Status {
        let updates = app.state::<Updates>();
        let status = {
            let mut status = updates.status.lock().unwrap();
            change(&mut status);
            status.clone()
        };
        let _ = app.emit("update", &status);
        status
    }

    /// Looks for a newer release for as long as the app runs.
    pub(crate) fn start(app: &AppHandle) {
        let current = app.package_info().version.to_string();
        set(app, |s| *s = Status { current, step: if on_here() { Step::Idle } else { Step::Off }, version: None });
        if !on_here() {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST).await;
            loop {
                check(&app, true).await;
                let looked = SystemTime::now();
                while looked.elapsed().is_ok_and(|since| since < EVERY) {
                    tokio::time::sleep(LOOK_EVERY).await;
                }
            }
        });
    }

    pub(crate) async fn check(app: &AppHandle, quiet: bool) -> Status {
        let was = app.state::<Updates>().status.lock().unwrap().clone();
        // An update being installed, or installed, is not looked past.
        if matches!(was.step, Step::Off | Step::Checking | Step::Updating | Step::Ready) {
            return was;
        }
        if !quiet {
            set(app, |s| s.step = Step::Checking);
        }
        let found = match app.updater() {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let found = match found {
            Ok(update) => {
                let version = update.as_ref().map(|u| u.version.clone());
                *app.state::<Updates>().found.lock().unwrap() = update;
                Ok(version)
            }
            Err(e) => {
                eprintln!("todayd: no look for an update: {e}");
                Err(())
            }
        };
        set(app, |s| *s = after_check(&was, found, quiet))
    }

    pub(crate) async fn install(app: &AppHandle) -> Result<Status> {
        let update = app.state::<Updates>().found.lock().unwrap().clone().ok_or_else(|| Error::new("update", "No update was found"))?;
        {
            let step = app.state::<Updates>().status.lock().unwrap().step;
            if matches!(step, Step::Updating | Step::Ready) {
                return Ok(app.state::<Updates>().status.lock().unwrap().clone());
            }
        }
        set(app, |s| s.step = Step::Updating);
        match update.download_and_install(|_, _| {}, || {}).await {
            Ok(()) => Ok(set(app, |s| s.step = Step::Ready)),
            Err(e) => {
                eprintln!("todayd: the update to {} was not installed: {e}", update.version);
                Ok(set(app, |s| s.step = Step::Failed))
            }
        }
    }

    /// `todayd --update`: looks, installs what it finds, and says what it did. No window.
    pub(crate) fn once(context: tauri::Context) -> bool {
        if !on_here() {
            eprintln!("todayd --update: this build doesn't update itself");
            return false;
        }
        let app = match tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build()).build(context) {
            Ok(app) => app,
            Err(e) => {
                eprintln!("todayd --update: {e}");
                return false;
            }
        };
        let current = app.package_info().version.to_string();
        tauri::async_runtime::block_on(async {
            let update = match app.updater() {
                Ok(updater) => updater.check().await,
                Err(e) => Err(e),
            };
            match update {
                Ok(None) => {
                    eprintln!("todayd --update: {current} is up to date");
                    true
                }
                Ok(Some(update)) => match update.download_and_install(|_, _| {}, || {}).await {
                    Ok(()) => {
                        eprintln!("todayd --update: {current} updated to {}", update.version);
                        true
                    }
                    Err(e) => {
                        eprintln!("todayd --update: {} was not installed: {e}", update.version);
                        false
                    }
                },
                Err(e) => {
                    eprintln!("todayd --update: no look for an update: {e}");
                    false
                }
            }
        })
    }
}

#[cfg(desktop)]
pub(crate) use desktop::{once, start};

/// Where the app is with its update; each change comes as an `update` event too.
#[tauri::command]
pub(crate) fn update_status(updates: tauri::State<Updates>) -> Status {
    updates.status.lock().unwrap().clone()
}

/// Looks for a newer release now (Settings' "Check for updates").
#[tauri::command]
pub(crate) async fn update_check(app: AppHandle) -> Status {
    #[cfg(desktop)]
    return desktop::check(&app, false).await;
    #[cfg(mobile)]
    {
        let _ = app;
        Status { step: Step::Off, ..Status::default() }
    }
}

/// Downloads and installs the release found. The app goes on running as it is until its restart.
#[tauri::command]
pub(crate) async fn update_install(app: AppHandle) -> Result<Status> {
    #[cfg(desktop)]
    return desktop::install(&app).await;
    #[cfg(mobile)]
    {
        let _ = app;
        Err(Error::new("update", "A phone's app is updated by its store"))
    }
}

/// Starts the app again, as the version just installed. The page saves the open note first.
#[tauri::command]
pub(crate) fn update_restart(app: AppHandle) {
    app.restart();
}

/// Opens the found release's page in the browser ("What's new").
#[tauri::command]
pub(crate) fn update_notes(app: AppHandle, updates: tauri::State<Updates>) -> Result<()> {
    let version = updates.status.lock().unwrap().version.clone().ok_or_else(|| Error::new("update", "No update was found"))?;
    crate::open_url(&app, &release_page(&version))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(step: Step, version: Option<&str>) -> Status {
        Status { current: "0.2.0".into(), step, version: version.map(str::to_owned) }
    }

    #[test]
    fn only_a_build_that_can_replace_itself_updates() {
        assert!(on(false, "macos", false));
        assert!(on(false, "linux", true));
        assert!(!on(false, "linux", false), "a package manager's build is updated by it");
        assert!(!on(true, "macos", false), "a dev build is no release");
        assert!(!on(false, "windows", false));
        assert!(!on(false, "android", false));
    }

    #[test]
    fn a_check_asked_for_says_what_it_found() {
        let was = status(Step::Checking, None);
        assert_eq!(after_check(&was, Ok(Some("0.3.0".into())), false), status(Step::Available, Some("0.3.0")));
        assert_eq!(after_check(&was, Ok(None), false), status(Step::UpToDate, None));
        assert_eq!(after_check(&was, Err(()), false), status(Step::Failed, None));
    }

    #[test]
    fn the_apps_own_check_speaks_only_of_an_update() {
        let was = status(Step::Idle, None);
        assert_eq!(after_check(&was, Ok(Some("0.3.0".into())), true), status(Step::Available, Some("0.3.0")));
        assert_eq!(after_check(&was, Ok(None), true), status(Step::Idle, None));
        assert_eq!(after_check(&was, Err(()), true), was);
        // Offline a day later: the update found yesterday is still offered.
        let found = status(Step::Available, Some("0.3.0"));
        assert_eq!(after_check(&found, Err(()), true), found);
    }

    #[test]
    fn whats_new_is_the_versions_release_page() {
        assert_eq!(release_page("0.3.0"), "https://github.com/todayd-project/todayd/releases/tag/v0.3.0");
        assert_eq!(release_page("v0.3.0"), "https://github.com/todayd-project/todayd/releases/tag/v0.3.0");
    }

    /// A release with a wrong endpoint or key strands every app that installs it: what the repository's
    /// config says is checked here, and what a built app does by the release script's rehearsal.
    #[test]
    fn the_config_names_the_releases_and_a_public_key() {
        use base64::Engine;
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert_eq!(updater["endpoints"], serde_json::json!(["https://github.com/todayd-project/todayd/releases/latest/download/latest.json"]));
        assert_eq!(updater["requireSignedVersion"], true);
        assert!(updater.get("dangerousInsecureTransportProtocol").is_none());
        assert!(updater.get("allowDowngrades").is_none());
        // The key as `tauri signer generate` writes it: base64 of minisign's two lines.
        let key = base64::engine::general_purpose::STANDARD.decode(updater["pubkey"].as_str().unwrap()).unwrap();
        let key = String::from_utf8(key).unwrap();
        let mut lines = key.lines();
        assert!(lines.next().unwrap().starts_with("untrusted comment: minisign public key"));
        let raw = base64::engine::general_purpose::STANDARD.decode(lines.next().unwrap()).unwrap();
        assert_eq!((raw.len(), &raw[..2]), (42, &b"Ed"[..]), "an Ed25519 public key");
    }

    /// One version, the workspace's: the page's package says the same, and tauri.conf.json none of its own.
    #[test]
    fn the_version_is_the_workspaces() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(config.get("version").is_none(), "tauri.conf.json takes the version from Cargo.toml");
        let package: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
        assert_eq!(package["version"], env!("CARGO_PKG_VERSION"));
    }
}
