//! The app's own updates, on a computer: a newer release is looked for at
//! start and once a day, said in one quiet line (Update.tsx), and installed
//! when asked. Tauri's updater does the work: it reads `latest.json` from
//! the endpoint in tauri.conf.json, downloads the archive it names, and
//! installs it only if its signature fits the public key in the config
//! and was made for the version announced (`requireSignedVersion`).
//!
//! On a Mac the new version is put into the app's folder as it stands
//! (`mac`): the plugin's own install puts a new folder in its place, and
//! the Dock, which knows a kept app by its folder and not by its path,
//! then showed the app a second time beside its kept icon. Its restart
//! is the app's own too (`mac::open_after`): Tauri's starts the new
//! version while the old one still runs, and the Dock gives a second
//! running copy of an app an icon of its own.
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
        match put_in(&update).await {
            Ok(()) => Ok(set(app, |s| s.step = Step::Ready)),
            Err(e) => {
                eprintln!("todayd: the update to {} was not installed: {e}", update.version);
                Ok(set(app, |s| s.step = Step::Failed))
            }
        }
    }

    /// Downloads `update`, which the plugin checks against its signature, and installs it: on a Mac into the
    /// app's folder as it stands, and where that can't be done, or anywhere else, as the plugin does.
    async fn put_in(update: &tauri_plugin_updater::Update) -> tauri_plugin_updater::Result<()> {
        let archive = update.download(|_, _| {}, || {}).await?;
        #[cfg(target_os = "macos")]
        if let Some(bundle) = std::env::current_exe().ok().and_then(|exe| mac::bundle(&exe)) {
            match mac::install(&bundle, &archive) {
                Ok(true) => return Ok(()),
                // Nothing was changed: the plugin's way, which can ask for an administrator.
                Ok(false) => {}
                Err(e) => eprintln!("todayd: the update wasn't put into the app's folder as it stands: {e}"),
            }
        }
        update.install(archive)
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
                Ok(Some(update)) => match put_in(&update).await {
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

/// A Mac's install that keeps the app's folder.
///
/// The Dock keeps an app by its folder's identity, not by its path. The
/// plugin's install puts a new `Todayd.app` where the old one was, so
/// after an update the kept icon pointed at a folder that was gone and the
/// running app got a second icon beside it (the developer's Dock at the
/// update to 0.3.1, 2026-12-24: the kept tile's reference to the app was
/// stale). Here the folder stays and what is in it, `Contents`, is
/// exchanged for the new version's in one step.
#[cfg(target_os = "macos")]
mod mac {
    use std::{
        ffi::CString,
        io,
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
        path::{Component, Path, PathBuf},
    };

    /// The app's folder that the program `exe` runs from (`Todayd.app/Contents/MacOS/todayd`).
    pub(super) fn bundle(exe: &Path) -> Option<PathBuf> {
        let contents = exe.parent()?.parent()?;
        let bundle = contents.parent()?;
        (contents.file_name()? == "Contents" && bundle.extension()? == "app").then(|| bundle.to_owned())
    }

    /// Puts the app in `archive` (a release's `.app.tar.gz`, its signature checked by the caller) into the
    /// folder `bundle`. `Ok(false)` when this way isn't open, with nothing changed: the archive holds more
    /// than `Contents`, no folder on the app's volume can be written to unpack in, or the exchange is refused
    /// (an app only an administrator may change, a volume that can't exchange two folders).
    pub(super) fn install(bundle: &Path, archive: &[u8]) -> io::Result<bool> {
        let contents = bundle.join("Contents");
        if !std::fs::symlink_metadata(bundle)?.is_dir() || !std::fs::symlink_metadata(&contents)?.is_dir() {
            return Ok(false);
        }
        // The exchange is within one volume: unpacked in the system's temporary folder when it is on the app's, else beside the app.
        let volume = std::fs::metadata(bundle)?.dev();
        let places = [Some(std::env::temp_dir()), bundle.parent().map(Path::to_owned)];
        let Some(staged) = places.into_iter().flatten().filter(|dir| dir.metadata().is_ok_and(|m| m.dev() == volume)).find_map(|dir| tempfile::Builder::new().prefix("todayd-update-").tempdir_in(dir).ok()) else {
            return Ok(false);
        };
        let mut unpacked = tar::Archive::new(flate2::read::GzDecoder::new(archive));
        for entry in unpacked.entries()? {
            let mut entry = entry?;
            // Under the archive's one folder (`Todayd.app`), and nowhere above it.
            let path: PathBuf = entry.path()?.components().skip(1).collect();
            let mut parts = path.components();
            match parts.next() {
                None => continue,
                Some(Component::Normal(first)) if first == "Contents" => {}
                Some(_) => return Ok(false),
            }
            if !parts.all(|part| matches!(part, Component::Normal(_))) {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("the archive names a file outside the app: {}", path.display())));
            }
            let to = staged.path().join(&path);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            entry.unpack(&to)?;
        }
        let new = staged.path().join("Contents");
        if !std::fs::symlink_metadata(&new).is_ok_and(|meta| meta.is_dir()) {
            return Ok(false);
        }
        if let Err(e) = exchange(&new, &contents) {
            eprintln!("todayd: the app's contents can't be exchanged in its folder ({e})");
            return Ok(false);
        }
        // The folder's time tells the system to read the app again (its version, its icon), as the plugin does. The old contents go with `staged`.
        let _ = std::process::Command::new("/usr/bin/touch").arg(bundle).status();
        Ok(true)
    }

    /// How long the app's end is waited for before `open_after` runs its program anyway, in tenths of a second.
    const END_WAIT: u32 = 100;

    /// Runs `program` once the process `pid` has ended: how the app starts again after an update.
    ///
    /// Tauri's restart runs `open -n` on the app while it still runs. The Dock then has two running copies
    /// of one app, the kept icon taken by the old one, and gives the new one an icon of its own, which
    /// stays when the old copy ends a moment later (the developer's Dock at the update to 0.3.3,
    /// 2026-12-25, with the app's folder kept: the Dock's log shows a tile inserted for the launch). So the
    /// app ends first and is opened after, as a person quitting it and clicking its icon does. The waiting
    /// is a shell's, in a process group of its own, which outlives the app.
    pub(super) fn open_after(pid: u32, program: &str, args: &[&std::ffi::OsStr]) -> io::Result<()> {
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        // A process that ended but wasn't collected by its parent still answers `kill -0`: the wait has an end.
        let wait = format!(r#"n=0; while kill -0 "$1" 2>/dev/null && [ "$n" -lt {END_WAIT} ]; do sleep 0.1; n=$((n+1)); done; shift; exec "$@""#);
        std::process::Command::new("/bin/sh").arg("-c").arg(wait).arg("sh").arg(pid.to_string()).arg(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map(drop)
    }

    /// Exchanges two folders of one volume in one step: neither path is ever empty.
    fn exchange(one: &Path, other: &Path) -> io::Result<()> {
        let (one, other) = (CString::new(one.as_os_str().as_bytes())?, CString::new(other.as_os_str().as_bytes())?);
        // SAFETY: two NUL-terminated strings that outlive the call, which only reads them.
        if unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A release's archive: `Todayd.app` with `files` in it, each a path and its text.
        fn archive(files: &[(&str, &str)]) -> Vec<u8> {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
            for (path, text) in files {
                let mut header = tar::Header::new_gnu();
                header.set_size(text.len() as u64);
                header.set_mode(0o755);
                header.set_cksum();
                tar.append_data(&mut header, format!("Todayd.app/{path}"), text.as_bytes()).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap()
        }

        /// An installed app, version "old", in a folder of its own.
        fn installed() -> (tempfile::TempDir, PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let bundle = dir.path().join("Todayd.app");
            std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
            std::fs::write(bundle.join("Contents/MacOS/todayd"), "old").unwrap();
            std::fs::write(bundle.join("Contents/only-in-old"), "old").unwrap();
            (dir, bundle)
        }

        #[test]
        fn the_apps_folder_is_found_from_its_program() {
            assert_eq!(bundle(Path::new("/Applications/Todayd.app/Contents/MacOS/todayd")), Some(PathBuf::from("/Applications/Todayd.app")));
            assert_eq!(bundle(Path::new("/repo/target/release/todayd")), None);
            assert_eq!(bundle(Path::new("/Contents/MacOS/todayd")), None);
        }

        #[test]
        fn an_update_keeps_the_apps_folder_and_changes_all_that_is_in_it() {
            let (dir, bundle) = installed();
            let folder = std::fs::metadata(&bundle).unwrap().ino();
            assert!(install(&bundle, &archive(&[("Contents/MacOS/todayd", "new"), ("Contents/Info.plist", "0.3.2")])).unwrap());
            // The same folder, which is what the Dock keeps an app by; in it the new version alone.
            assert_eq!(std::fs::metadata(&bundle).unwrap().ino(), folder);
            assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/todayd")).unwrap(), "new");
            assert_eq!(std::fs::read_to_string(bundle.join("Contents/Info.plist")).unwrap(), "0.3.2");
            assert!(!bundle.join("Contents/only-in-old").exists());
            // Nothing is left beside the app, and its program can be started.
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(bundle.join("Contents/MacOS/todayd")).unwrap().permissions().mode() & 0o111, 0o111);
            let beside: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
            assert_eq!(beside, ["Todayd.app"]);
        }

        #[test]
        fn an_archive_that_is_more_than_the_apps_contents_is_left_to_the_plugin() {
            let (_dir, bundle) = installed();
            assert!(!install(&bundle, &archive(&[("Contents/MacOS/todayd", "new"), ("Extras/readme", "more")])).unwrap());
            assert!(!install(&bundle, &archive(&[("readme", "no contents")])).unwrap());
            assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/todayd")).unwrap(), "old");
            assert!(bundle.join("Contents/only-in-old").exists());
        }

        #[test]
        fn an_archive_that_names_a_file_outside_the_app_changes_nothing() {
            let (dir, bundle) = installed();
            // `tar` refuses `..` in a name it is given, so the name is written into the header as it is.
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
            let mut header = tar::Header::new_gnu();
            let name = b"Todayd.app/Contents/../../outside";
            header.as_old_mut().name[..name.len()].copy_from_slice(name);
            header.set_size(3);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append(&header, &b"out"[..]).unwrap();
            let archive = tar.into_inner().unwrap().finish().unwrap();
            assert!(install(&bundle, &archive).is_err());
            assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/todayd")).unwrap(), "old");
            assert!(!dir.path().join("outside").exists());
        }

        #[test]
        fn the_app_is_opened_again_only_once_it_has_ended() {
            let dir = tempfile::tempdir().unwrap();
            let opened = dir.path().join("opened");
            // The app, still running: a process that ends when its input does.
            let mut app = std::process::Command::new("/bin/cat").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
            open_after(app.id(), "/usr/bin/touch", &[opened.as_os_str()]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            assert!(!opened.exists(), "opened while the app still ran");
            drop(app.stdin.take());
            app.wait().unwrap();
            let waited = std::time::Instant::now();
            while !opened.exists() && waited.elapsed() < std::time::Duration::from_secs(5) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(opened.exists(), "not opened after the app ended");
        }

        #[test]
        fn an_app_that_cant_be_changed_is_left_to_the_plugin() {
            use std::os::unix::fs::PermissionsExt;
            let (_dir, bundle) = installed();
            std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o555)).unwrap();
            let done = install(&bundle, &archive(&[("Contents/MacOS/todayd", "new")]));
            std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(!done.unwrap());
            assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/todayd")).unwrap(), "old");
        }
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
    // A Mac's app is opened again once this one is gone, so the Dock shows it once (`mac::open_after`).
    #[cfg(target_os = "macos")]
    if let Some(bundle) = std::env::current_exe().ok().and_then(|exe| mac::bundle(&exe)) {
        match mac::open_after(std::process::id(), "/usr/bin/open", &[bundle.as_os_str()]) {
            Ok(()) => return app.exit(0),
            Err(e) => eprintln!("todayd: nothing to open the app once it has ended ({e}): restarting as Tauri does"),
        }
    }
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
