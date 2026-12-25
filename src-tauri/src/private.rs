//! This device's private pod (docs/areas/private-pod.md, "A session, as
//! built"): a pod that runs only while it is used, on a host that must not
//! read it. Which pod that is comes from the device's `pod.json` in the
//! app's config folder, when its access is `aws-nitro` (sync/pods.rs).
//!
//! Every client the app makes for a pod goes through `client` here. For
//! the private pod it comes from the session (`todayd_core::attest::session`),
//! which asks the host to start the sandbox, checks it, and unlocks it
//! with my password before anything else is sent, the device's token
//! included. The password is kept in the OS's keychain (`OsKeychain`), and
//! set up, typed or replaced from settings (docs/areas/private-pod.md, "My
//! password, as built"); on the phone it is sealed by a key of the Android
//! Keystore. A device shows an invitation for another (`pod_device_code`),
//! and the phone scans it (`private_pod_scan`, `pod_take_code`): what the
//! pod is and the password, nothing typed.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use tauri::AppHandle;
use todayd_core::{
    attest::{
        code::{Invitation, Join},
        measure::{self, ms},
        password,
        session::{self, Config, Keychain, Secrets, Session},
    },
    journal::{Error, Result},
    sync::{client::Client, pods, state::Summary},
};

/// One private pod per device for now.
static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);

/// When the app started: a first sync is measured from it too.
static APP_STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Called as the app starts, so the measurements count from there.
pub(crate) fn app_started() {
    LazyLock::force(&APP_STARTED);
}

/// A sync of the journal kept under `key` with the pod at `address` is
/// done, in `took`: the first after each sandbox the session opened is
/// measured (`measure`), from when that sandbox was asked for and from the
/// app's start. Counts only, never a file's name.
pub(crate) fn synced(address: &str, key: &str, took: Duration, summary: &Summary) {
    static MEASURED: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);
    let Some(session) = SESSION.lock().unwrap().clone() else { return };
    if !same(&session.config().url(), address) {
        return;
    }
    let Some((sandbox, asked)) = session.opened() else { return };
    if MEASURED.lock().unwrap().insert(key.to_owned(), sandbox) == Some(sandbox) {
        return;
    }
    let fields = serde_json::json!({
        "journal": key,
        "sandbox": sandbox,
        "since_asked_ms": ms(asked.elapsed()),
        "since_app_ms": ms(APP_STARTED.elapsed()),
        "sync_ms": ms(took),
        "sent": summary.sent.len(),
        "received": summary.received.len(),
        "merged": summary.merged.len(),
        "held": summary.held.len(),
    });
    let line = format!(
        "first sync of a journal on sandbox {sandbox}: done {} ms after it was asked for, {} ms after the app started (the sync {} ms: {} sent, {} received)",
        ms(asked.elapsed()),
        ms(APP_STARTED.elapsed()),
        ms(took),
        summary.sent.len(),
        summary.received.len(),
    );
    measure::record(session.dir(), "first_sync", fields, &line);
}

fn same(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/') == b.trim().trim_end_matches('/')
}

/// Whether the pod at `address` is this device's private pod: by what its
/// file says it is, whether or not the rest of the file can be used. A
/// private pod whose file is broken is still one, and is never reached as
/// an ordinary pod (`client`).
pub(crate) fn is(dir: &Path, address: &str) -> bool {
    pods::manifest(dir).is_some_and(|manifest| matches!(manifest.pod.access, pods::Access::AwsNitro { .. }) && same(&manifest.pod.address, address))
}

/// Whether `address` is this device's pod at the hosted service: made by an
/// invitation, with its control plane in the file. Settings shows such a
/// pod's person nothing that only a pod I run myself needs.
pub(crate) fn hosted(dir: &Path, address: &str) -> bool {
    pods::manifest(dir).is_some_and(|manifest| matches!(manifest.pod.access, pods::Access::AwsNitro { control: Some(_), .. }) && same(&manifest.pod.address, address))
}

/// The name of this device's private pod (`test`), if `address` is it:
/// what the journal's line calls it.
pub(crate) fn name(dir: &Path, address: &str) -> Option<String> {
    match Config::read(dir) {
        Some(Ok(config)) if same(&config.url(), address) => Some(config.pod),
        _ => None,
    }
}

/// The session of this device's private pod, if it has one; why its file
/// can't be used, if it can't.
fn configured(dir: &Path) -> Option<Result<Arc<Session>>> {
    // Once a run, before the file is first read: a device on a hosted pod
    // trusts the newest image this build lists (`Service::trust`).
    static TRUSTED: std::sync::Once = std::sync::Once::new();
    TRUSTED.call_once(|| match session::Service::parse(HOSTED).map_err(|why| Error::new("invalid", why)).and_then(|service| service.trust(dir)) {
        Ok(true) => eprintln!("todayd: this build's newest image is now trusted for this device's pod"),
        Ok(false) => {}
        Err(e) => eprintln!("todayd: this build's newest image wasn't written into the pod's file: {}", e.message),
    });
    let config = match Config::read(dir)? {
        Ok(config) => config,
        Err(e) => return Some(Err(e)),
    };
    let mut session = SESSION.lock().unwrap();
    if let Some(session) = &*session
        && session.config().url() == config.url()
    {
        // The same pod, the file changed (a new image's measurements, after
        // a new image listed by the service): changed in place, so the clients made
        // before, a journal's live loop among them, check the new sandbox
        // under it. A new session would leave them on the old file.
        if session.config() != config {
            session.reconfigure(config);
        }
        return Some(Ok(session.clone()));
    }
    // Another pod.
    let keychain = Arc::new(OsKeychain { pod: config.pod.clone() });
    Some(Session::new(dir, config, keychain, &crate::pod::device_name()).inspect(|made| {
        // An image the pod shows that this device doesn't know is looked for in the service's public list.
        if let Ok(service) = session::Service::parse(HOSTED) {
            made.of_service(service);
        }
        *session = Some(made.clone());
    }))
}

/// A client for the pod at `address` with this device's `token`. For the
/// private pod: once its sandbox runs, is checked and has the key.
pub(crate) async fn client(dir: &Path, address: &str, token: &str) -> Result<Client> {
    match configured(dir) {
        Some(Ok(session)) if same(&session.config().url(), address) => session.client(token).await,
        // A file that can't be used stops the private pod only, and says
        // why; every other pod is as it was. Told by the file's own word
        // for the pod at this address, not by the address's ending: a
        // hosted pod's is under the service's domain, and reached as an
        // ordinary pod it would be trusted by its certificate alone.
        Some(Err(e)) if is(dir, address) => Err(e),
        _ if is(dir, address) => Err(Error::new("private_pod", "This device's private pod can't be reached as it is described: open settings, Pod")),
        _ => Client::new(address, token),
    }
}

/// The session that shares notes on the web for the pod at `address`:
/// this device's private pod, at a service with a control plane (a hosted
/// pod; docs/epics/share-note.md). None for every other pod.
pub(crate) fn sharing(dir: &Path, address: &str) -> Option<Arc<Session>> {
    match configured(dir) {
        Some(Ok(session)) if same(&session.config().url(), address) && session.shares() => Some(session),
        _ => None,
    }
}

/// Wakes this device's private pod for a job due (app-driven jobs,
/// WAKE-4, WAKE-5): what it took up and which posted. `not_connected`
/// with no private pod.
pub(crate) async fn wake(dir: &Path, wait: Duration) -> Result<todayd_core::sync::api::Woken> {
    match configured(dir) {
        Some(Ok(session)) => session.wake(wait).await,
        Some(Err(e)) => Err(e),
        None => Err(Error::new("not_connected", "This device has no private pod")),
    }
}

/// I am at this computer (real input in the window, at most once a
/// minute: `pod_present`): said to the private pod, which counts it as use
/// (docs/areas/private-pod.md, "A session's end"), and which a session is
/// brought up for when the pod is asleep. The first word is also this
/// device's pairing, when the pod is new. Nothing for a pod no journal
/// here is on.
pub(crate) async fn present(app: &AppHandle) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    static SAID: Mutex<String> = Mutex::new(String::new());
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|last| last.elapsed() < session::PRESENT_EVERY) {
            return;
        }
        *last = Some(Instant::now());
    }
    let Ok(dir) = crate::config_dir(app) else { return };
    let session = match configured(&dir) {
        Some(Ok(session)) => session,
        _ => return,
    };
    let url = session.config().url();
    let paired = pods::list(&dir).into_iter().find(|pod| same(&pod.address, &url));
    if paired.as_ref().is_some_and(|pod| pods::journals(&dir, &pod.id).is_empty()) {
        return;
    }
    session.present();
    let result = match paired.and_then(|pod| pods::token(&dir, &pod.id)) {
        Some(token) => match session.client(&token).await {
            Ok(client) => client.present().await,
            Err(e) => Err(e),
        },
        None => session.attested().await.map(drop),
    };
    // Once per change, not at every word.
    let now = result.err().map(|e| e.message).unwrap_or_default();
    let mut said = SAID.lock().unwrap();
    if now != *said {
        eprintln!("todayd: the private pod: {}", if now.is_empty() { "reached again" } else { &now });
        *said = now;
    }
}

/// The private pod's secrets in the OS's keychain (the Secret Service),
/// under the service `todayd`: `private-pod-password`, the one waiting to
/// be taken (`private-pod-password-next`), and the key from before
/// passwords (`private-pod-key`, PP-C1), which goes once a password keeps
/// it. Nothing is made here: a password is set up or typed in settings.
pub(crate) struct OsKeychain {
    /// The private pod these entries are for: each is named by it
    /// (`private-pod-password.test`), so a device that leaves one private
    /// pod for another keeps both passwords apart, and a new pod finds
    /// none and is set up (2026-11-20; one name for whichever pod before).
    pod: String,
}

/// The secrets of the private pod this device is on, if it is on one.
#[cfg(target_os = "ios")]
pub(crate) fn secrets_of(dir: &Path) -> Option<OsKeychain> {
    OsKeychain::of(dir).ok()
}

const PASSWORD: &str = "private-pod-password";
const NEXT: &str = "private-pod-password-next";
const KEY: &str = "private-pod-key";

impl OsKeychain {
    /// The entries of this device's private pod.
    fn of(dir: &Path) -> Result<Self> {
        match Config::read(dir) {
            Some(config) => Ok(Self { pod: config?.pod }),
            None => Err(Error::new("private_pod", "This device has no private pod")),
        }
    }

    /// Every entry of this pod, and the session opened with them.
    #[cfg(target_os = "ios")]
    pub(crate) fn forget(&self) -> Result<()> {
        *SESSION.lock().unwrap() = None;
        for entry in [PASSWORD, NEXT, KEY] {
            self.delete(entry)?;
        }
        Ok(())
    }

    fn name(&self, entry: &str) -> String {
        format!("{entry}.{}", self.pod)
    }

    fn get(&self, entry: &str) -> Result<Option<String>> {
        keychain::get(&self.name(entry))
    }

    fn set(&self, entry: &str, value: &str) -> Result<()> {
        keychain::set(&self.name(entry), value)
    }

    fn delete(&self, entry: &str) -> Result<()> {
        keychain::delete(&self.name(entry))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod keychain {
    use super::*;

    fn failed(e: keyring::Error) -> Error {
        Error::new("private_pod", format!("This computer's keychain couldn't be used for the private pod: {e}"))
    }

    fn entry(name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("todayd", name).map_err(failed)
    }

    pub(super) fn get(name: &str) -> Result<Option<String>> {
        match entry(name)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    /// Put there and read back: a password that wasn't kept must not be
    /// what a journal is kept under.
    pub(super) fn set(name: &str, value: &str) -> Result<()> {
        let entry = entry(name)?;
        entry.set_password(value).map_err(failed)?;
        match entry.get_password() {
            Ok(kept) if kept == value => Ok(()),
            Ok(_) => Err(Error::new("private_pod", "This computer's keychain gave back something else than what was just put there")),
            Err(e) => Err(failed(e)),
        }
    }

    pub(super) fn delete(name: &str) -> Result<()> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(e)),
        }
    }
}

/// The phone's keychain: each secret in a file of the app's config folder
/// (`private-pod-password.sealed`, …), sealed by an AES key of the Android
/// Keystore that never leaves it (`PodSecrets.kt`, called through JNI). The
/// Keystore's key isn't in a backup: a file restored without it can't be
/// opened, and is taken as none, so the password is entered again.
#[cfg(target_os = "android")]
pub(crate) mod keychain {
    use std::{
        fs,
        path::PathBuf,
        sync::OnceLock,
    };

    use jni::{
        JavaVM,
        objects::{Global, JByteArray, JClass, JValue},
        jni_sig, jni_str,
    };

    use super::*;

    struct Java {
        vm: JavaVM,
        class: Global<JClass<'static>>,
        dir: PathBuf,
    }

    static JAVA: OnceLock<Java> = OnceLock::new();

    /// `MainActivity.initSecrets` (Kotlin), on a thread of Java's, where
    /// the app's classes can be found; `dir` is the config folder.
    #[jni::jni_mangle("dev.todayd.app.MainActivity")]
    pub fn init_secrets<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, dir: jni::objects::JString<'caller>) {
        env.with_env(|env| init(env, &dir)).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    mod native {
        /// `Native.initSecrets` (Kotlin): the same, for a sync started by
        /// a reminder's button with no activity.
        #[jni::jni_mangle("dev.todayd.app.Native")]
        pub fn init_secrets<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, dir: jni::objects::JString<'caller>) {
            env.with_env(|env| super::init(env, &dir)).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
        }
    }

    fn init(env: &mut jni::Env, dir: &jni::objects::JString) -> jni::errors::Result<()> {
        if JAVA.get().is_none() {
            let dir = PathBuf::from(dir.try_to_string(env)?);
            let class = env.find_class(jni_str!("dev/todayd/app/PodSecrets"))?;
            let class = env.new_global_ref(class)?;
            let _ = JAVA.set(Java { vm: env.get_java_vm()?, class, dir });
        }
        Ok(())
    }

    fn none() -> Error {
        Error::new("private_pod", "The phone's keystore isn't ready: open the app again")
    }

    fn call(method: &'static jni::strings::JNIStr, bytes: &[u8]) -> Result<Vec<u8>> {
        let java = JAVA.get().ok_or_else(none)?;
        java.vm
            .attach_current_thread_for_scope(|env| -> jni::errors::Result<Vec<u8>> {
                let input = env.byte_array_from_slice(bytes)?;
                let output = env.call_static_method(&*java.class, method, jni_sig!((data: jbyte[]) -> jbyte[]), &[JValue::from(&input)])?.l()?;
                let output = env.cast_local::<JByteArray>(output)?;
                env.convert_byte_array(&output)
            })
            .map_err(|e| Error::new("private_pod", format!("The phone's keystore couldn't be used for the private pod: {e}")))
    }

    fn path(name: &str) -> Result<PathBuf> {
        Ok(JAVA.get().ok_or_else(none)?.dir.join(format!("{name}.sealed")))
    }

    pub(super) fn get(name: &str) -> Result<Option<String>> {
        let Ok(sealed) = fs::read(path(name)?) else { return Ok(None) };
        match call(jni_str!("open"), &sealed).map(String::from_utf8) {
            Ok(Ok(value)) => Ok(Some(value)),
            _ => {
                eprintln!("todayd: the private pod's {name} couldn't be opened with this phone's keystore: taken as none");
                Ok(None)
            }
        }
    }

    /// Put there and read back: a password that wasn't kept must not be
    /// what a journal is kept under.
    pub(super) fn set(name: &str, value: &str) -> Result<()> {
        let sealed = call(jni_str!("seal"), value.as_bytes())?;
        todayd_core::journal::atomic_write(&path(name)?, &sealed).map_err(|e| Error::new("io", e.to_string()))?;
        match get(name)? {
            Some(kept) if kept == value => Ok(()),
            _ => Err(Error::new("private_pod", "The phone's keystore gave back something else than what was just put there")),
        }
    }

    pub(super) fn delete(name: &str) -> Result<()> {
        match fs::remove_file(path(name)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::new("io", e.to_string())),
            _ => Ok(()),
        }
    }
}

/// An iPhone's Keychain. Each secret is this phone's alone: not in a backup
/// put on another, nor in iCloud's. Read once the phone has been unlocked
/// since it started, so a sync with the screen locked can.
#[cfg(target_os = "ios")]
pub(crate) mod keychain {
    use security_framework::{
        access_control::{ProtectionMode, SecAccessControl},
        item::{ItemClass, ItemSearchOptions},
        passwords::{PasswordOptions, delete_generic_password, get_generic_password, set_generic_password_options},
    };

    use super::*;

    const SERVICE: &str = "todayd";
    /// `errSecItemNotFound`.
    const NOT_THERE: i32 = -25300;

    fn failed(e: security_framework::base::Error) -> Error {
        Error::new("private_pod", format!("This phone's Keychain couldn't be used for the private pod: {e}"))
    }

    pub(super) fn get(name: &str) -> Result<Option<String>> {
        match get_generic_password(SERVICE, name) {
            Ok(value) => String::from_utf8(value).map(Some).map_err(|_| Error::new("private_pod", "This phone's Keychain gave back something that isn't text")),
            Err(e) if e.code() == NOT_THERE => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    /// Put there and read back, as on a computer. The one before goes
    /// first: an item's protection is set as it is made.
    pub(super) fn set(name: &str, value: &str) -> Result<()> {
        let mut options = PasswordOptions::new_generic_password(SERVICE, name);
        options.set_access_control(SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly), 0).map_err(failed)?);
        delete(name)?;
        set_generic_password_options(value.as_bytes(), options).map_err(failed)?;
        match get(name)? {
            Some(kept) if kept == value => Ok(()),
            _ => Err(Error::new("private_pod", "This phone's Keychain gave back something else than what was just put there")),
        }
    }

    pub(super) fn delete(name: &str) -> Result<()> {
        match delete_generic_password(SERVICE, name) {
            Err(e) if e.code() != NOT_THERE => Err(failed(e)),
            _ => Ok(()),
        }
    }

    /// Every secret of the app's. The Keychain outlives a deleted app, so
    /// one put on the phone again starts by letting go of what the last
    /// one kept (lib.rs, the first start).
    pub(crate) fn forget_all() -> Result<()> {
        match ItemSearchOptions::new().class(ItemClass::generic_password()).service(SERVICE).delete() {
            Err(e) if e.code() != NOT_THERE => Err(failed(e)),
            _ => Ok(()),
        }
    }
}

impl Keychain for OsKeychain {
    fn read(&self) -> Result<Secrets> {
        Ok(Secrets { password: self.get(PASSWORD)?, next: self.get(NEXT)?, key: self.get(KEY)? })
    }

    fn forget_next(&self) -> Result<()> {
        self.delete(NEXT)
    }

    fn promote(&self) -> Result<()> {
        let Some(next) = self.get(NEXT)? else { return Ok(()) };
        self.set(PASSWORD, &next)?;
        self.delete(NEXT)?;
        self.delete(KEY)
    }
}

/// The private pod, for settings: none unless the device's pod is one.
#[derive(serde::Serialize)]
pub struct PrivateStatus {
    /// The pod's name on its host.
    pod: String,
    address: String,
    /// What this computer keeps: a password, or the key from before passwords.
    password: bool,
    key: bool,
    /// The keyring's generation this computer last saw; 0 for none.
    generation: u64,
    /// The pod refused what this computer keeps: the password was
    /// replaced on another device (or is wrong), and the new one is to be
    /// entered here.
    refused: bool,
    /// A hosted pod's: its password isn't replaced here.
    hosted: bool,
}

#[tauri::command]
pub async fn private_pod_status(app: AppHandle) -> Result<Option<PrivateStatus>> {
    let dir = crate::config_dir(&app)?;
    let session = match configured(&dir) {
        None => return Ok(None),
        Some(session) => session?,
    };
    let kept = OsKeychain::of(&dir)?;
    let secrets = tauri::async_runtime::spawn_blocking(move || kept.read()).await.map_err(|e| Error::new("io", e.to_string()))??;
    let config = session.config();
    Ok(Some(PrivateStatus { address: config.url(), pod: config.pod, password: secrets.password.is_some(), key: secrets.key.is_some(), generation: session.generation(), refused: session.password_refused(), hosted: config.control.is_some() }))
}

/// A new password, as a password manager makes them (password.rs).
#[tauri::command]
pub fn private_pod_new_password() -> String {
    password::generate()
}

/// Why `password` isn't taken; none if it is. One of my own is checked
/// against known breaches too (the first 5 hex digits of its SHA-1 leave
/// this computer); one that can't be checked isn't taken.
#[tauri::command]
pub async fn private_pod_check_password(password: String) -> Vec<String> {
    let mut problems = password::problems(&password);
    if problems.is_empty() {
        match password::breached(&password).await {
            Ok(false) => {}
            Ok(true) => problems.push("It is in a known breach: anyone guessing tries it early".into()),
            Err(why) => problems.push(format!("{why}. Try again, or use the one made here")),
        }
    }
    problems
}

/// The device's network changed (pod.rs, `network_changed`): this device's
/// private pod is reached over a new connection at its next use.
pub(crate) fn network_changed() {
    if let Some(session) = SESSION.lock().unwrap().clone() {
        session.network_changed();
    }
}

/// Whether the private pod can be reached now, checked and unlocked: asked
/// before a password is set over the key or replaced, so the change isn't
/// begun, and the new one saved, when it can't be finished.
#[tauri::command]
pub async fn private_pod_reach(app: AppHandle) -> Result<()> {
    let dir = crate::config_dir(&app)?;
    let session = configured(&dir).ok_or_else(|| Error::new("private_pod", "This computer has no private pod"))??;
    session.present();
    session.attested().await.map(drop)
}

/// Whether the private pod has a password already: a device joining it
/// is then asked to enter it, and to make one for a pod that has none.
#[tauri::command]
pub async fn private_pod_has_password(app: AppHandle) -> Result<bool> {
    let dir = crate::config_dir(&app)?;
    let session = configured(&dir).ok_or_else(|| Error::new("private_pod", "This computer has no private pod"))??;
    session.present();
    session.has_password().await
}

/// Whether `password` is the one this computer keeps: asked first when
/// replacing it, before the new one is saved over it in my manager. The
/// pod checks it again when the new one is set.
#[tauri::command]
pub async fn private_pod_is_current(app: AppHandle, password: String) -> Result<bool> {
    let entries = OsKeychain::of(&crate::config_dir(&app)?)?;
    let kept = tauri::async_runtime::spawn_blocking(move || entries.get(PASSWORD)).await.map_err(|e| Error::new("io", e.to_string()))??;
    Ok(kept.is_some_and(|kept| password::same(&kept, &password)))
}

/// Puts the private pod under `password`, confirmed from my password
/// manager: set up for a new pod, set for one kept under the key from
/// before passwords, or replacing the password (with `current`, which the
/// pod checks; it removes every other device's access). The keyring's
/// generation now.
#[tauri::command]
pub async fn private_pod_set_password(app: AppHandle, password: String, current: Option<String>) -> Result<u64> {
    if let Some(problem) = password::problems(&password).into_iter().next() {
        return Err(Error::new("invalid", problem));
    }
    let dir = crate::config_dir(&app)?;
    let session = configured(&dir).ok_or_else(|| Error::new("private_pod", "This computer has no private pod"))??;
    let (entries, next) = (OsKeychain::of(&dir)?, password.clone());
    tauri::async_runtime::spawn_blocking(move || entries.set(NEXT, &next)).await.map_err(|e| Error::new("io", e.to_string()))??;
    session.set_password(&password, current.as_deref()).await
}

/// The private pod's password, typed (a new computer, or one replaced on
/// another device): kept once the pod takes it, and not kept if it
/// doesn't. This computer pairs with the pod at the unlock if it isn't.
#[tauri::command]
pub async fn private_pod_use_password(app: AppHandle, password: String) -> Result<()> {
    let dir = crate::config_dir(&app)?;
    use_password(&dir, password).await
}

async fn use_password(dir: &Path, password: String) -> Result<()> {
    let session = configured(dir).ok_or_else(|| Error::new("private_pod", "This computer has no private pod"))??;
    let entries = Arc::new(OsKeychain::of(dir)?);
    let kept = entries.clone();
    let had = tauri::async_runtime::spawn_blocking(move || kept.read()).await.map_err(|e| Error::new("io", e.to_string()))??;
    // With nothing kept, it is the password: a pod without a keyring is
    // then refused, not set up. With a password kept, it is tried after it.
    let name = if had.password.is_none() && had.key.is_none() { PASSWORD } else { NEXT };
    let (kept, typed) = (entries.clone(), password.clone());
    tauri::async_runtime::spawn_blocking(move || kept.set(name, &typed)).await.map_err(|e| Error::new("io", e.to_string()))??;
    session.present();
    session.reopen().await;
    match session.attested().await {
        // The password kept opened it: the typed one isn't needed.
        Ok(_) if name == NEXT => {
            let _ = tauri::async_runtime::spawn_blocking(move || entries.delete(NEXT)).await;
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = tauri::async_runtime::spawn_blocking(move || entries.delete(name)).await;
            Err(e)
        }
    }
}

/// A code's text as a QR code in SVG, black on white.
fn qr_svg(text: &str) -> Result<String> {
    let qr = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L).map_err(|e| Error::new("private_pod", format!("The code couldn't be drawn: {e}")))?;
    Ok(qr.render::<qrcode::render::svg::Color>().quiet_zone(true).min_dimensions(256, 256).dark_color(qrcode::render::svg::Color("#000000")).light_color(qrcode::render::svg::Color("#ffffff")).build())
}

/// Add a device…: an invitation to this device's pod (code.rs) as a QR
/// code, whatever the pod's kind (the developer, 2026-11-20: every pod has
/// a code to scan): what the pod is, as this device's file says it, and a
/// way to join. A private pod's is my password, which this device keeps
/// (not asked for first: that would save nothing over typing it on the
/// other device); an ordinary pod's is a pairing code made now, also
/// given as text, to type on a computer.
///
/// A private pod's code is given only after I say so in a dialog of the
/// system's own (`shown_by_me`): the code holds my password, and the page
/// that asks may not be the app's own code any more (a script let in by a
/// note's or an answer's text). A script
/// can ask for the code; it can't press the system's button.
#[derive(serde::Serialize)]
pub struct DeviceCode {
    svg: String,
    private: bool,
    address: String,
    /// An ordinary pod's pairing code and how long it is good for.
    code: Option<String>,
    minutes: Option<u64>,
}

/// Asks, in the system's own dialog, whether the code that holds the
/// password of the pod `name` may be shown. No title: GTK's dialog shows
/// one twice, in its bar and as its heading (the developer, 2026-11-28: "I
/// don't like duplicates"), and with none the plugin puts the app's name.
async fn shown_by_me(app: &AppHandle, name: &str) -> Result<bool> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let dialog = app
        .dialog()
        .message(format!("⚠  WARNING: this code opens your journal\n\nIt holds the password of your pod {name}: whoever scans or copies it can read and change everything in it. Show it only to add a device of your own."))
        .title("")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Show the code".into(), "Cancel".into()));
    tauri::async_runtime::spawn_blocking(move || dialog.blocking_show()).await.map_err(|e| Error::new("io", e.to_string()))
}

#[tauri::command]
pub async fn pod_device_code(app: AppHandle) -> Result<DeviceCode> {
    let dir = crate::config_dir(&app)?;
    let pod = pods::manifest(&dir).filter(|manifest| manifest.id.is_some()).ok_or_else(|| Error::new("not_connected", "This device has no pod"))?.pod;
    let address = pod.address.clone();
    if matches!(pod.access, pods::Access::AwsNitro { .. }) {
        if !shown_by_me(&app, &pod.name).await? {
            return Err(Error::new("cancelled", "The code wasn't shown"));
        }
        let entries = OsKeychain::of(&dir)?;
        let kept = tauri::async_runtime::spawn_blocking(move || entries.get(PASSWORD)).await.map_err(|e| Error::new("io", e.to_string()))??;
        let Some(password) = kept else {
            return Err(Error::new("private_pod", "This device has no password for the private pod"));
        };
        let svg = qr_svg(&Invitation::new(pod, Some(Join::Password(password))).text())?;
        return Ok(DeviceCode { svg, private: true, address, code: None, minutes: None });
    }
    let pairing = crate::pod::device_client(&app).await?.pairing_code().await?;
    let svg = qr_svg(&Invitation::new(pod, Some(Join::Code(pairing.code.clone()))).text())?;
    Ok(DeviceCode { svg, private: false, address, code: Some(pairing.code), minutes: Some(pairing.minutes) })
}

/// What a scanned code is for, before anything is changed for it: the
/// pod's name, and whether it is this device's own pod (then taking it
/// needs no leaving first). What isn't an invitation is refused here.
#[derive(serde::Serialize)]
pub struct CodeFor {
    name: String,
    private: bool,
    same: bool,
    /// It is this device's own pod, with other images or devices to trust
    /// than the ones the device has for it: asked about before it is taken.
    trusts: bool,
}

#[tauri::command(async)]
pub fn pod_check_code(app: AppHandle, code: String) -> Result<CodeFor> {
    let dir = crate::config_dir(&app)?;
    let pod = Invitation::parse(&code)?.pod;
    let same = pods::device(&dir).is_some_and(|mine| same(&mine.address, &pod.address));
    let trusts = pods::changes_trust(&dir, &pod);
    Ok(CodeFor { private: matches!(pod.access, pods::Access::AwsNitro { .. }), name: pod.name, same, trusts })
}

/// A scanned code taken, of either kind of pod: this device is on that
/// pod after.
#[tauri::command]
pub async fn pod_take_code(app: AppHandle, code: String) -> Result<()> {
    take(&app, Invitation::parse(&code)?).await
}

/// Joins the pod an invitation is to. An ordinary pod: paired with, under
/// this device's own name, by the pairing code or the token. A private
/// pod: what it is becomes this device's pod's description (the same pod's
/// again brings the measurements of the image it runs now: a code shown
/// after a new image is listed is the phone's update), and the password is taken
/// as a typed one is, kept if the pod takes it; with none, the keychain's
/// opens it, and if the keychain has none either the pod is taken all the
/// same, to be joined with its password in settings. The device pairs at
/// the unlock.
async fn take(app: &AppHandle, invitation: Invitation) -> Result<()> {
    let dir = crate::config_dir(app)?;
    let Invitation { pod, join, .. } = invitation;
    match (&pod.access, join) {
        (pods::Access::Direct, Some(Join::Code(secret) | Join::Token(secret))) => crate::pod::pair_and_start(app, &pod.address, &secret, "").await.map(|_| ()),
        (pods::Access::AwsNitro { .. }, join) => {
            pods::describe(&dir, pod)?;
            match join {
                Some(Join::Password(password)) => use_password(&dir, password).await,
                _ => {
                    let session = configured(&dir).ok_or_else(|| Error::new("private_pod", "The private pod's description didn't take"))??;
                    session.present();
                    match session.attested().await {
                        Ok(_) => Ok(()),
                        // No password for it here yet (a new pod, a new computer): the pod is taken, and
                        // joining it goes on in settings with its password, made or entered. Not a failure.
                        Err(e) if e.kind == session::NO_SECRET => Ok(()),
                        Err(e) => Err(e),
                    }
                }
            }
        }
        (pods::Access::Direct, _) => Err(Error::new("invalid", "That isn't a pod's code: it has no pairing code or token")),
    }
}

/// The hosted service this build joins (docs/epics/beta-accounts.md,
/// ACCT-3): its control plane, the images a device trusts from its first
/// start, and where the public list of good images is read for one it
/// doesn't know (docs/epics/beta-trust-chain.md, TRUST-3).
/// the service puts a new image first in both.
const HOSTED: &str = include_str!("../hosted.json");

/// What Join with an invitation… made: the pod's name, which is the
/// account's and is kept with the password, and whether the pod opened.
/// When it didn't (no room, offline), the account and this device's pod
/// file are there all the same, the password kept: it opens at the next use.
#[derive(serde::Serialize)]
pub struct Joined {
    pod: String,
    address: String,
    opened: bool,
    /// Why it didn't open, in the session's words.
    why: Option<String>,
}

/// Whether an invitation's code would make a pod now, asked as it is
/// typed (`session::check_code`): `false` when the service can't check one
/// yet, and the code is then checked as the pod is made.
#[tauri::command]
pub async fn private_pod_check_code(code: String) -> Result<bool> {
    let service = session::Service::parse(HOSTED).map_err(|why| Error::new("invalid", why))?;
    session::check_code(&service.control, &code).await
}

/// Join with an invitation… (docs/epics/beta-accounts.md, ACCT-2 to ACCT-4):
/// the account made at the hosted service from the code and the password
/// (`session::join`: only the public half of the key from the password is
/// sent), this device's pod file written, the password kept as the one the
/// pod is set up with, then the pod opened: its keyring made, this device
/// paired. Only on a device with no pod. A computer also keeps the pod's
/// file in `pod_files`, for Load from a file… later.
#[tauri::command]
pub async fn private_pod_join(app: AppHandle, code: String, password: String) -> Result<Joined> {
    let dir = crate::config_dir(&app)?;
    let service = session::Service::parse(HOSTED).map_err(|why| Error::new("invalid", why))?;
    let config = session::join(&dir, &service, &code, &password).await?;
    #[cfg(desktop)]
    if let Some(folder) = pod_files(&app) {
        let text = Invitation::new(config.description(), None).text();
        if let Err(e) = std::fs::write(folder.join(format!("{}.json", config.pod)), text) {
            eprintln!("todayd: the pod's file wasn't kept in {}: {e}", folder.display());
        }
    }
    let joined = |opened: bool, why: Option<String>| Joined { pod: config.pod.clone(), address: config.url(), opened, why };
    // From here the account is made: what fails is said, never a failure
    // that would have the code typed again.
    let entries = OsKeychain { pod: config.pod.clone() };
    let next = password.clone();
    let kept = tauri::async_runtime::spawn_blocking(move || entries.set(NEXT, &next)).await.map_err(|e| Error::new("io", e.to_string())).and_then(|kept| kept);
    if let Err(e) = kept {
        return Ok(joined(false, Some(format!("{}. Type the password under Pod to open it", e.message))));
    }
    let session = match configured(&dir) {
        Some(Ok(session)) => session,
        Some(Err(e)) => return Ok(joined(false, Some(e.message))),
        None => return Ok(joined(false, Some("The pod's file wasn't written".into()))),
    };
    session.present();
    Ok(match session.attested().await {
        Ok(_) => joined(true, None),
        Err(e) => joined(false, Some(e.message)),
    })
}

/// "I use Todayd on another device", typed (docs/epics/beta-first-start.md,
/// START-3): the pod's name and its password, as they were saved when the
/// pod was made. The name becomes this device's pod (`session::enter`), and
/// the password opens it as a typed one does (`use_password`): kept once
/// the pod takes it, the device paired at the unlock. If it doesn't open,
/// whatever the reason, the device is left with no pod, so the form can be
/// filled again: a wrong name and a wrong password are refused alike.
#[tauri::command]
pub async fn private_pod_enter(app: AppHandle, name: String, password: String) -> Result<()> {
    let dir = crate::config_dir(&app)?;
    if password.is_empty() {
        return Err(Error::new("invalid", "Type the pod's password"));
    }
    let service = session::Service::parse(HOSTED).map_err(|why| Error::new("invalid", why))?;
    session::enter(&dir, &service, &name)?;
    let opened = use_password(&dir, password).await;
    if opened.is_err() {
        *SESSION.lock().unwrap() = None;
        if let Err(e) = pods::remove(&dir) {
            eprintln!("todayd: the pod's file wasn't removed after a failed way in: {}", e.message);
        }
    }
    opened
}

/// This run's session with the private pod, for a report (`pod::report`):
/// how many sandboxes it opened and how long ago the last was asked for,
/// and the keyring's generation this device last saw. Nothing is asked of
/// the pod for it, so a report never starts a sandbox. None with no
/// session yet.
pub(crate) fn session_line() -> Option<String> {
    let session = SESSION.lock().unwrap().clone()?;
    let opened = match session.opened() {
        Some((count, asked)) => format!("{count} opened, the last asked for {} s ago", asked.elapsed().as_secs()),
        None => "none opened yet".to_owned(),
    };
    Some(format!("Sandboxes this run: {opened}; keyring {}; app up {} s", session.generation(), APP_STARTED.elapsed().as_secs()))
}

/// The images this build trusts for a hosted pod, newest first (`hosted.json`); none if the file can't be read.
pub fn trusted_images() -> Vec<String> {
    session::Service::parse(HOSTED).map(|service| service.images).unwrap_or_default()
}

/// Where a computer keeps the files of the pods it may join, one
/// invitation each, named by the pod (`nitro-pod.json`): `pods/` in
/// `~/.config/todayd/`, my own folder beside the app's. Made if it isn't
/// there; none if it can't be.
#[cfg(desktop)]
fn pod_files(app: &AppHandle) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    let folder = app.path().config_dir().ok()?.join("todayd").join("pods");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Load from a file… (desktop, a quick way in for the developer,
/// 2026-11-20): a JSON file picked is an invitation (code.rs), and its pod
/// becomes this computer's, whatever its kind: an ordinary pod's with a
/// pairing code or a token; a private pod's with its password, or with
/// none, when the keychain has it (the keyring's generations beside the
/// file come along if there are). The picker opens in `pod_files`. Only on
/// a computer with no pod (one pod per device). False if nothing was picked.
#[cfg(desktop)]
#[tauri::command]
pub async fn pod_load_file(app: AppHandle) -> Result<bool> {
    use tauri_plugin_dialog::DialogExt;
    let dir = crate::config_dir(&app)?;
    if let Some(pod) = pods::device(&dir) {
        return Err(Error::new("invalid", format!("This computer's pod is {}: Disconnect… under Switch pod… first", pod.address)));
    }
    // The picker opens where a pod's files are kept (the developer, 2026-11-20: a well-known place, not
    // wherever the file was last saved): `~/.config/todayd/pods/`, made here so there is somewhere to put one.
    let mut dialog = app.dialog().file().set_title("A pod's file (JSON)").add_filter("JSON", &["json"]);
    if let Some(kept) = pod_files(&app) {
        dialog = dialog.set_directory(kept);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file()).await.map_err(|e| Error::new("io", e.to_string()))?;
    let Some(picked) = picked else { return Ok(false) };
    let path = picked.into_path().map_err(|e| Error::new("invalid", e.to_string()))?;
    let text = std::fs::read_to_string(&path).map_err(|e| Error::new("io", format!("{} couldn't be read: {e}", path.display())))?;
    let invitation = Invitation::parse(&text)?;
    let keyring = path.with_file_name("private-pod-keyring.json");
    if keyring.is_file() && !dir.join("private-pod-keyring.json").exists() {
        std::fs::copy(&keyring, dir.join("private-pod-keyring.json")).map_err(|e| Error::new("io", e.to_string()))?;
    }
    take(&app, invitation).await?;
    Ok(true)
}

#[cfg(mobile)]
#[tauri::command]
pub async fn pod_load_file() -> Result<bool> {
    Err(Error::new("invalid", "A phone takes a private pod by scanning its code"))
}

/// A code scanned with the phone's camera (on Android Google's code scanner,
/// which needs no permission: `PodCodePlugin` in Kotlin; on an iPhone
/// scan.rs); none if I backed out.
#[tauri::command]
pub async fn private_pod_scan(app: AppHandle) -> Result<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        #[derive(serde::Deserialize)]
        struct Scanned {
            code: Option<String>,
        }
        let scanned = tauri::async_runtime::spawn_blocking(move || app.state::<Scanner>().0.run_mobile_plugin::<Scanned>("scan", ()))
            .await
            .map_err(|e| Error::new("io", e.to_string()))?
            .map_err(|e| Error::new("private_pod", format!("The camera couldn't scan: {e}")))?;
        Ok(scanned.code)
    }
    #[cfg(target_os = "ios")]
    {
        use tauri::Manager;
        let window = app.webview_windows().into_values().next().ok_or_else(|| Error::new("io", "The app has no window"))?;
        crate::scan::scan(window).await
    }
    #[cfg(desktop)]
    {
        let _ = app;
        Err(Error::new("private_pod", "Scanning a code needs a phone"))
    }
}

#[cfg(target_os = "android")]
struct Scanner(tauri::plugin::PluginHandle<tauri::Wry>);

/// The app's plugin for scanning a code (Kotlin's `PodCodePlugin`).
#[cfg(target_os = "android")]
pub fn scanner_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri::Manager;
    tauri::plugin::Builder::new("pod-code")
        .setup(|app, api| {
            app.manage(Scanner(api.register_android_plugin("dev.todayd.app", "PodCodePlugin")?));
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hosted pod whose file can't be used (its measurements aren't
    /// hex) is still a private pod: no client is made for it as an ordinary
    /// pod, which would send this device's token over TLS that trusts the
    /// name's certificate.
    #[tokio::test]
    async fn a_private_pod_with_a_broken_file_is_never_reached_as_an_ordinary_pod() {
        let dir = tempfile::TempDir::new().unwrap();
        let address = "https://amber-otter.todayd.app";
        let file = serde_json::json!({
            "version": 1,
            "pod": { "name": "amber-otter", "address": address, "access": { "kind": "aws-nitro", "control": "https://api.todayd.app", "prefix": "pods/amber-otter", "images": ["not hex"], "devices": "0c" } },
            "device": "desk",
            "id": "p_12345678",
        });
        std::fs::write(dir.path().join(pods::FILE_NAME), file.to_string()).unwrap();
        assert!(is(dir.path(), address) && is(dir.path(), &format!("{address}/")));
        assert!(client(dir.path(), address, "tdp_token").await.is_err());
        // Another address is another pod, as before.
        assert!(!is(dir.path(), "https://pod.example.ts.net"));
        assert!(client(dir.path(), "https://pod.example.ts.net", "tdp_token").await.is_ok());
    }

    /// The service this build ships makes a hosted pod's file at
    /// `api.todayd.app`, its pods under `todayd.app`.
    #[test]
    fn the_shipped_service_is_the_hosted_one_and_makes_a_pod_file() {
        let service = session::Service::parse(HOSTED).unwrap();
        assert_eq!(service.control, "https://api.todayd.app");
        let made = session::Made { pod: "amber-otter".into(), prefix: "pods/amber-otter".into() };
        let control = session::Control::at(&service.control, service.domain.as_deref()).unwrap();
        let config = Config::hosted(control, &made, service.images, service.devices).unwrap();
        assert_eq!(config.url(), "https://amber-otter.todayd.app");
    }

    /// A keychain in memory, for the run below.
    struct InMemory(Mutex<Secrets>);

    impl Keychain for InMemory {
        fn read(&self) -> Result<Secrets> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn promote(&self) -> Result<()> {
            let mut kept = self.0.lock().unwrap();
            kept.password = kept.next.take();
            Ok(())
        }

        fn forget_next(&self) -> Result<()> {
            self.0.lock().unwrap().next = None;
            Ok(())
        }
    }

    /// One run against the deployed service, as Join with an invitation…
    /// does it, without the window: the shipped `hosted.json`, an invitation
    /// code for the service, the account made, the pod's sandbox
    /// checked against the shipped images (the real attestation), unlocked
    /// with its first keyring, this device paired, and a test journal made
    /// with an entry written and read back. Uses up the code, and leaves an
    /// account on the service. The device's folder (`TODAYD_E2E_DIR`, made
    /// empty) keeps the pod's file, the token and the password (`password`).
    ///
    /// `TODAYD_E2E_CODE=… TODAYD_E2E_DIR=… cargo test -p todayd --lib joins_the_deployed_service -- --ignored --nocapture`
    #[test]
    #[ignore = "uses an invitation code on the deployed service"]
    fn joins_the_deployed_service() {
        let code = std::env::var("TODAYD_E2E_CODE").expect("TODAYD_E2E_CODE: an invitation code for the service");
        let dir = std::path::PathBuf::from(std::env::var("TODAYD_E2E_DIR").expect("TODAYD_E2E_DIR: an empty folder to keep the device's files in"));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none(), "{} isn't empty", dir.display());
        let password = password::generate();
        std::fs::write(dir.join("password"), format!("{password}\n")).unwrap();
        let service = session::Service::parse(HOSTED).unwrap();
        tauri::async_runtime::block_on(async {
            let started = Instant::now();
            let config = session::join(&dir, &service, &code, &password).await.unwrap();
            println!("account made in {} ms: {} at {}", ms(started.elapsed()), config.pod, config.url());
            let keys = Arc::new(InMemory(Mutex::new(Secrets { next: Some(password.clone()), ..Secrets::default() })));
            let device = Session::new(&dir, config.clone(), keys.clone(), "e2e").unwrap();
            device.present();
            let opening = Instant::now();
            let attested = device.attested().await.unwrap();
            println!("opened in {} ms: {} runs image {}, checked against hosted.json", ms(opening.elapsed()), attested.document.module_id, todayd_core::attest::hex(attested.document.pcr(0)));
            assert_eq!(keys.read().unwrap().password.as_deref(), Some(password.as_str()), "the pod took the password: its keyring is made");
            let token = pods::list(&dir).first().and_then(|pod| pods::token(&dir, &pod.id)).expect("paired at the unlock");
            let client = device.client(&token).await.unwrap();
            let journal = client.create_journal(None, "Test journal (e2e)").await.unwrap().id;
            let entry = b"<!-- entry 21:00 -->\nWritten by the join's end-to-end run\n".to_vec();
            device.client(&token).await.unwrap().for_journal(&journal).put("2026-11-26.md", entry.clone(), None).await.unwrap();
            assert_eq!(device.client(&token).await.unwrap().for_journal(&journal).get("2026-11-26.md").await.unwrap(), entry);
            let journals = device.client(&token).await.unwrap().journals().await.unwrap();
            println!("the pod's journals: {:?}", journals.iter().map(|j| &j.name).collect::<Vec<_>>());
            // The same password from a second device's start: the account's key is made again and the pod opens.
            let again = Session::new(&dir, config, Arc::new(InMemory(Mutex::new(Secrets { password: Some(password), ..Secrets::default() }))), "e2e").unwrap();
            again.present();
            again.attested().await.unwrap();
            println!("opened again from the password alone: done in {} ms in all", ms(started.elapsed()));
        });
    }
}
