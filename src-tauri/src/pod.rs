//! This computer's connection to the pod, per journal (SYNC-3 and SYNC-4):
//! the commands behind settings' "Pod" section, and each connected
//! journal's live loop (`todayd_core::sync::live`), which syncs on its
//! own, open or not (journals epic). The sync itself is in the core
//! (`todayd_core::sync`); this keeps its state and the token in the app's
//! config folder, never in the journal. Every sync of the open journal
//! ends with a `pod-synced` event carrying the `PodStatus`, so the page
//! takes in what it wrote whoever started it.
//!
//! While the pod can be reached, today is made there and its tools run
//! there (SYNC-6): `day_coming`, `on_pod` and `refresh_on_pod` ask
//! it, and the live loop passes its run events on as `section-run`
//! events. The tools' secrets sync with each sync (`sync::secrets`).
//!
//! Where the pod keeps the journal besides itself (storage epic, STOR-3)
//! is the pod's to say: the `storage_*` commands pass the page's requests
//! on to it, and no credential for the storage ever passes through here.
//!
//! So is the pod's agent (agent epic, AGT-1): the `agent_*` commands ask
//! this device's pod, whichever journal is open. Its key goes through
//! once, to the pod, and is never kept here.
//!
//! A device has one pod (docs/epics/done/pods-and-journals.md, PJ-8): every
//! journal is on it or on this device only (`pods::device`).

use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, async_runtime::Mutex};
use tokio::sync::watch;
use todayd_core::{
    attachments,
    journal::{Error, Journal, Result},
    uploads,
    registry,
    runner::{RunEvent, Runner},
    settings,
    sync::{
        self,
        api::{AgentChange, AgentInfo, ThreadAnswer, Restore, StorageInfo},
        client::{self, Client},
        live,
        pods::{self, Pod},
        secrets::Replaced,
        state::{self, Summary},
    },
};

use crate::{AppState, config_dir};

/// One sync at a time per journal, by its folder.
#[derive(Default)]
pub struct SyncLocks(StdMutex<HashMap<PathBuf, Arc<Mutex<()>>>>);

impl SyncLocks {
    fn of(&self, root: &Path) -> Arc<Mutex<()>> {
        self.0.lock().unwrap().entry(root.to_owned()).or_default().clone()
    }
}

/// The running live loops, one per connected journal, by its folder.
#[derive(Default)]
pub struct Live(StdMutex<HashMap<PathBuf, Loop>>);

struct Loop {
    task: tauri::async_runtime::JoinHandle<()>,
    /// What the loop last knew of the pod's live updates.
    link: Arc<StdMutex<Reach>>,
    /// Cuts the loop's wait before its next try short (`pod_present`).
    wake: Arc<tokio::sync::Notify>,
    /// The network changed: the loop's connection is made again now.
    fresh: Arc<tokio::sync::Notify>,
}

/// The device's network changed, as its system says (Android's default
/// network: `MainActivity`; nothing tells a computer yet). Only what the
/// app does follows, never what it shows: once the words have settled,
/// every live loop drops its connection and makes it again at once, and
/// a private pod is reached over a new one, so that after a tunnel or a
/// move from Wi-Fi to mobile the app is in step in a second or two, not
/// after a request has waited out its time on a path that is gone. What
/// the app says of the pod stays `Reach`'s: offline only after
/// `OFFLINE_AFTER` out of reach, so a change made good sooner shows
/// nothing. Callable from any thread.
pub fn network_changed() {
    NETWORK.notify_one();
}

static NETWORK: std::sync::LazyLock<tokio::sync::Notify> = std::sync::LazyLock::new(tokio::sync::Notify::new);

/// A burst of words (lost, there, lost, there at a station's edge) is one
/// change: acted on once nothing more was said for this long.
const NETWORK_SETTLED: std::time::Duration = std::time::Duration::from_millis(1500);

/// Waits for `network_changed`, for the app's life (the setup starts it).
pub(crate) fn watch_network(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            NETWORK.notified().await;
            settled(&NETWORK, NETWORK_SETTLED).await;
            crate::private::network_changed();
            let loops = app.state::<Live>();
            let loops = loops.0.lock().unwrap();
            for running in loops.values() {
                running.fresh.notify_one();
            }
            // To the log only: nothing is shown for it.
            eprintln!("todayd: the network changed: {} live connection(s) made again", loops.len());
        }
    });
}

/// How often a computer looks at its clock for a sleep it woke from.
#[cfg(desktop)]
const SLEEP_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
/// The clock further on than the wait by this much: the computer slept.
#[cfg(desktop)]
const SLEEP_LEAST: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a wait of `SLEEP_LOOK` that took `wall` by the clock was a
/// sleep. A clock set forward reads the same, and costs a connection made
/// again.
#[cfg(desktop)]
fn slept(wall: std::time::Duration) -> bool {
    wall >= SLEEP_LOOK + SLEEP_LEAST
}

/// A computer back from sleep is a network changed (`network_changed`):
/// every connection it had is gone, and nothing says so. The timers that
/// would find out don't count the sleep (tokio's are the monotonic clock,
/// which stops with the computer, on Linux and macOS), so the live updates
/// waited out the rest of `SILENT`, up to 75 s awake, on a socket that was
/// dead, the app showing the pod reached and what it had before the sleep
/// (the developer, 2026-12-13: "it takes a while for the app to refresh
/// with data from the pod when it is awaken from the sleep"). Found by the
/// clock, which needs nothing of the system; a phone has its own word.
#[cfg(desktop)]
pub(crate) fn watch_sleep() {
    tauri::async_runtime::spawn(async {
        loop {
            let before = std::time::SystemTime::now();
            tokio::time::sleep(SLEEP_LOOK).await;
            if before.elapsed().is_ok_and(slept) {
                eprintln!("todayd: back from sleep");
                network_changed();
            }
        }
    });
}

/// Returns once `said` has been quiet for `quiet`.
async fn settled(said: &tokio::sync::Notify, quiet: std::time::Duration) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(quiet) => return,
            () = said.notified() => {}
        }
    }
}

/// Called by `MainActivity` when Android's default network changes.
#[cfg(target_os = "android")]
#[jni::jni_mangle("dev.todayd.app.MainActivity")]
pub fn network_changed_now<'caller>(_env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>) {
    network_changed();
}

/// How long the pod may be out of reach before the app says it is
/// offline: a private pod takes a few seconds to start, and the live
/// updates a few more to find it (the developer, 2026-11-21: "the slight
/// pod delay is expected"). Counted from when the loop started or lost
/// the pod, and for a pod asleep from when I came back.
const OFFLINE_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// A live loop's hold on its pod, as the app shows it.
struct Reach {
    /// The live updates are connected.
    up: bool,
    /// A private pod asleep, for want of use: expected, and no word of it.
    asleep: bool,
    /// What the last try said: why the pod is out of reach, when it is
    /// (no room, a password to type, the account suspended, a sandbox not
    /// trusted), which is said in other words than offline.
    last: live::Link,
    /// When the pod was last lost, or last asked for again: the start of
    /// `OFFLINE_AFTER`.
    since: std::time::Instant,
    /// Counts the changes, so a word due `OFFLINE_AFTER` later is said
    /// only if nothing changed in between.
    seq: u64,
}

impl Reach {
    fn new() -> Self {
        Self { up: false, asleep: false, last: live::Link::Down, since: std::time::Instant::now(), seq: 0 }
    }

    /// Whether the app counts the pod as reached: connected, asleep, or
    /// out of reach for less than `OFFLINE_AFTER`.
    fn online(&self) -> bool {
        self.up || self.asleep || self.since.elapsed() < OFFLINE_AFTER
    }

    /// Takes in what the loop says; `true` when the pod was just lost, so
    /// `OFFLINE_AFTER` starts now. A try that fails again changes nothing:
    /// the clock runs from the loss.
    fn take(&mut self, now: live::Link) -> bool {
        match now {
            live::Link::Up => (self.up, self.asleep, self.last) = (true, false, now),
            live::Link::Asleep => (self.up, self.asleep, self.last) = (false, true, now),
            live::Link::Down | live::Link::Full | live::Link::Password | live::Link::Suspended | live::Link::Untrusted => {
                // Why it is out of reach is the last try's to say.
                self.last = now;
                if self.up || self.asleep {
                    (self.up, self.asleep) = (false, false);
                    self.again();
                    return true;
                }
            }
        }
        false
    }

    /// Whether what the app shows for a pod out of reach is that there is
    /// no room for it, not that it is offline.
    fn waits_for_room(&self) -> bool {
        self.why() == Some("full")
    }

    /// Why the pod is shown out of reach, when it is for more than being
    /// offline (`Link::why`); none while the app counts it as reached.
    fn why(&self) -> Option<&'static str> {
        if self.online() { None } else { self.last.why() }
    }

    /// The pod is wanted again from now (lost, or asleep and I am back):
    /// it has `OFFLINE_AFTER` to be reached.
    fn again(&mut self) {
        self.asleep = false;
        self.since = std::time::Instant::now();
        self.seq += 1;
    }
}

impl Live {
    fn stop(&self, root: &Path) {
        if let Some(running) = self.0.lock().unwrap().remove(root) {
            running.task.abort();
        }
    }

    /// Whether the journal at `root` has a loop running, and whether the
    /// app counts its pod as reached (`Reach::online`).
    fn of(&self, root: &Path) -> Option<bool> {
        self.0.lock().unwrap().get(root).map(|running| running.link.lock().unwrap().online())
    }

    /// Whether the journal's pod is out of reach for want of room
    /// (`Reach::waits_for_room`).
    fn full(&self, root: &Path) -> bool {
        self.why(root) == Some("full")
    }

    /// Why the journal's pod is out of reach, if for more than being
    /// offline (`Reach::why`).
    fn why(&self, root: &Path) -> Option<&'static str> {
        self.0.lock().unwrap().get(root).and_then(|running| running.link.lock().unwrap().why())
    }
}

/// Takes in what a live loop says of its pod, and tells the page when
/// what it shows changes: `offline` only once the pod has been out of
/// reach for `OFFLINE_AFTER`, and never for a private pod asleep.
fn reach(app: &AppHandle, root: &Path, link: &Arc<StdMutex<Reach>>, now: live::Link) {
    let mut held = link.lock().unwrap();
    let was = (held.online(), held.why());
    if held.take(now) {
        offline_later(app, root, link, held.seq);
    }
    let (online, why) = (held.online(), held.why());
    drop(held);
    if (online, why) != was || now == live::Link::Up {
        emit_link(app, root, true, online, why);
    }
}

/// Says the pod is offline `OFFLINE_AFTER` from now, if nothing of its
/// link changed by then.
fn offline_later(app: &AppHandle, root: &Path, link: &Arc<StdMutex<Reach>>, seq: u64) {
    let (app, root, link) = (app.clone(), root.to_owned(), link.clone());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(OFFLINE_AFTER).await;
        let still = {
            let held = link.lock().unwrap();
            (held.seq == seq && !held.online()).then(|| held.why())
        };
        if let Some(why) = still {
            emit_link(&app, &root, true, false, why);
        }
    });
}

/// The `pod-link` event, sent when the open journal's connection to its
/// pod changes: `online` while the live updates are connected, and until
/// they have been lost for `OFFLINE_AFTER` (a private pod asleep counts
/// as online: `Reach`); `connected` false when the journal has no pod
/// (any more).
#[derive(Clone, Copy, Serialize)]
pub struct PodLink {
    connected: bool,
    online: bool,
    /// Not online because there is no room for a private pod's sandbox
    /// just now: the page says that, not "offline".
    full: bool,
    /// Why it isn't online, when it is for more than being offline:
    /// `full`, `password`, `suspended`, `untrusted` (`Link::why`), or
    /// `removed` (this device's access was removed). The footer says it.
    why: Option<&'static str>,
}

/// Whether the journal at `root` is the one open: the page hears only of it.
pub(crate) fn is_open(app: &AppHandle, root: &Path) -> bool {
    app.state::<AppState>().journal().is_ok_and(|j| j.root() == root)
}

fn emit_link(app: &AppHandle, root: &Path, connected: bool, online: bool, why: Option<&'static str>) {
    if is_open(app, root) {
        let _ = app.emit("pod-link", PodLink { connected, online, full: why == Some("full"), why });
    }
}

/// The pod's run ids and the ids its runs go by here: taken from this
/// computer's runner, so the editor tells them apart from its own runs.
#[derive(Default)]
pub struct RunIds(StdMutex<HashMap<u64, u64>>);

impl RunIds {
    fn local(&self, app: &AppHandle, pod_id: u64) -> u64 {
        *self.0.lock().unwrap().entry(pod_id).or_insert_with(|| app.state::<Runner>().next_run_id())
    }
}

#[derive(Clone, Serialize)]
pub struct PodStatus {
    connected: bool,
    address: String,
    /// What the journal's line calls the pod: a private pod's own name,
    /// else its address's host.
    name: String,
    /// The name the pod knows this computer by.
    device: String,
    /// Plain HTTP to another machine on a private network (anything else is
    /// refused): fine inside a tunnel, readable by others on a shared LAN.
    insecure: bool,
    /// A private pod (private.rs): it runs while it is used, and is
    /// checked before anything is sent to it.
    private: bool,
    /// The live loop is running: changes sync by themselves.
    live: bool,
    /// The live loop has the pod's live updates connected, or lost them
    /// less than `OFFLINE_AFTER` ago, or its private pod is asleep.
    online: bool,
    /// Not online because there is no room for its private pod just now.
    full: bool,
    /// Why it isn't online, as `PodLink::why`.
    why: Option<&'static str>,
    last: Option<Summary>,
    /// When a sync last reached the pod (`State::reached`).
    reached: Option<String>,
    /// Tool secrets here that took another device's value.
    secrets_replaced: Vec<Replaced>,
    /// The pod refused this computer's token at the last sync: its access
    /// was removed. The syncs stopped until it pairs again.
    refused: bool,
    /// Put on the pod moved the journal's folder into its pod's (PJ-10):
    /// where it is now; the page opens it there.
    #[serde(skip_serializing_if = "Option::is_none")]
    moved_to: Option<String>,
}

/// A journal's connection to its pod: the journal's key (its id, or its
/// path's), its sync state, the pod and this computer's token there.
struct Link {
    key: String,
    state: state::State,
    pod: Pod,
    token: String,
}

impl Link {
    /// A client for the journal on its pod: the journal it was connected
    /// to, or the folder's own id, else the first journal of a pod from
    /// before the journals epic.
    async fn client(&self, dir: &Path) -> Result<Client> {
        let client = crate::private::client(dir, &self.pod.address, &self.token).await?;
        let id = self.state.journal_id.as_deref().or(settings::is_id(&self.key).then_some(self.key.as_str()));
        Ok(match id {
            Some(id) => client.for_journal(id),
            None => client,
        })
    }
}

/// The key of the journal at `root`, its sync files moved to its id first
/// if it has gained one (`state::settle`).
fn key_of(dir: &Path, root: &Path) -> String {
    state::settle(dir, root).unwrap_or_else(|e| {
        eprintln!("todayd: could not move the sync state to the journal's id: {e}");
        state::key(root)
    })
}

/// Held while a journal's sync files are moved to its id (`settle`):
/// several commands load a connection at once when a journal opens.
static MOVING: StdMutex<()> = StdMutex::new(());

/// Moves the files this computer keeps for the journal at `root` to its
/// id, if it has gained one; its key.
pub(crate) fn settle(dir: &Path, root: &Path) -> String {
    let _moving = MOVING.lock().unwrap();
    key_of(dir, root)
}

/// The connection of the journal at `root`, if it has one.
/// The journals this computer knows that are on its private pod: those
/// whose jobs it wakes the pod for (app-driven jobs, WAKE-4).
#[cfg(desktop)]
pub(crate) fn on_private_pod(dir: &Path) -> Vec<PathBuf> {
    registry::list(dir)
        .into_iter()
        .map(|known| PathBuf::from(known.path))
        .filter(|root| root.is_dir() && link(dir, root).is_some_and(|link| crate::private::is(dir, &link.pod.address)))
        .collect()
}

/// The journals this device knows on its pod (one pod per device).
#[cfg(target_os = "android")]
pub(crate) fn on_device_pod(dir: &Path) -> Vec<PathBuf> {
    let Some(pod) = pods::device(dir) else { return Vec::new() };
    registry::list(dir).into_iter().map(|known| PathBuf::from(known.path)).filter(|root| root.is_dir() && link(dir, root).is_some_and(|link| link.pod.id == pod.id)).collect()
}

/// Wakes this device's pod for the jobs due (app-driven jobs, WAKE-5): a
/// private pod's sandbox started for it, any other pod asked to look now.
/// What it took up and which posted.
#[cfg(target_os = "android")]
pub(crate) async fn wake_device_pod(dir: &Path, wait: std::time::Duration) -> Result<todayd_core::sync::api::Woken> {
    let pod = device_pod(dir)?;
    if crate::private::is(dir, &pod.address) {
        return crate::private::wake(dir, wait).await;
    }
    client::check_transport(&pod.address).await?;
    let token = pods::token(dir, &pod.id).ok_or_else(|| Error::new("not_connected", "This device isn't paired with its pod"))?;
    Client::new(&pod.address, &token)?.wake(wait).await
}

/// Whether the journal at `root` is a pod's: one with none is answered on
/// this computer (local.rs).
pub(crate) fn has_pod(dir: &Path, root: &Path) -> bool {
    link(dir, root).is_some()
}

fn link(dir: &Path, root: &Path) -> Option<Link> {
    let (key, sync_state) = {
        let _moving = MOVING.lock().unwrap();
        let key = key_of(dir, root);
        let sync_state = state::load(dir, &key)?;
        if !state::belongs(&sync_state, root) {
            eprintln!("todayd: {} is a second folder of the journal in {}; only that one syncs", root.display(), sync_state.journal);
            return None;
        }
        (key, sync_state)
    };
    let pod = pods::get(dir, &sync_state.pod)?;
    let token = pods::token(dir, &pod.id)?;
    Some(Link { key, state: sync_state, pod, token })
}

fn status_of(app: &AppHandle, root: &Path) -> Result<PodStatus> {
    let running = app.state::<Live>().of(root);
    let dir = config_dir(app)?;
    Ok(match link(&dir, root) {
        Some(Link { state: s, pod, .. }) => PodStatus {
            connected: true,
            insecure: client::is_insecure(&pod.address),
            private: crate::private::is(&dir, &pod.address),
            name: pod_name(&dir, &pod.address),
            address: pod.address,
            device: pod.device,
            live: running.is_some(),
            online: running == Some(true),
            full: app.state::<Live>().full(root),
            why: if s.last.as_ref().is_some_and(|last| last.refused) { Some("removed") } else { app.state::<Live>().why(root) },
            refused: s.last.as_ref().is_some_and(|last| last.refused),
            last: s.last,
            reached: s.reached,
            secrets_replaced: s.secrets_replaced,
            moved_to: None,
        },
        None => PodStatus {
            connected: false,
            address: String::new(),
            name: String::new(),
            device: String::new(),
            insecure: false,
            private: false,
            live: false,
            online: false,
            full: false,
            why: None,
            last: None,
            reached: None,
            secrets_replaced: Vec::new(),
            refused: false,
            moved_to: None,
        },
    })
}

/// A pod's address without its scheme, port or path: `home.tail.ts.net`.
fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', ':']).next().unwrap_or(rest).to_owned()
}

fn status(app: &AppHandle, state: &AppState) -> Result<PodStatus> {
    status_of(app, state.journal()?.root())
}

/// Whether the open journal is connected to a pod, and its last sync.
#[tauri::command(async)]
pub fn pod_status(app: AppHandle, state: State<AppState>) -> Result<PodStatus> {
    status(&app, &state)
}

/// Put on the pod (docs/epics/done/pods-and-journals.md, PJ-1 and PJ-8): the
/// open journal goes on this device's pod, the one way a journal gets
/// one. With `address` and a `code`, this device pairs first (as `device`):
/// the pod it has paired again, or its first. The pod makes the journal
/// with its id, or has it already and the first sync merges the two; a
/// name the pod has for another journal renames this one (decision 4). A
/// journal whose access was removed is paired again and syncs on.
#[tauri::command]
pub async fn pod_connect(app: AppHandle, state: State<'_, AppState>, address: Option<String>, code: Option<String>, device: Option<String>) -> Result<PodStatus> {
    let journal = state.journal()?;
    let root = journal.root().to_owned();
    let dir = config_dir(&app)?;
    let pod = match (address, code) {
        (Some(address), Some(code)) if !code.trim().is_empty() => pair(&dir, &address, &code, device.as_deref().unwrap_or_default()).await?,
        _ => device_pod(&dir)?,
    };
    if let Some(had) = link(&dir, &root) {
        if had.pod.id != pod.id {
            return Err(Error::new("connected", format!("This journal syncs with {}: keep it on this device only first", had.pod.address)));
        }
        // Paired again with its own pod: the syncs go on as they were.
        let status = sync_journal(&app, &root).await?;
        start(&app, &root);
        return status_of(&app, &root).or(Ok(status));
    }
    client::check_transport(&pod.address).await?;
    let mut identity = match settings::identity(&root) {
        Some(identity) => identity,
        None => {
            let identity = settings::Identity { id: settings::new_id()?, name: settings::check_name(&journal.name())? };
            settings::set_identity(&root, &identity)?;
            identity
        }
    };
    let client = client_for(&dir, &pod).await?;
    let named = identity.name.clone();
    let mut tries = 1;
    loop {
        match client.create_journal(Some(&identity.id), &identity.name).await {
            Ok(_) => {
                // The pod wrote its own `.todayd.json` for the journal; this
                // folder's replaces it, so its settings aren't backed up and lost.
                let client = client.for_journal(&identity.id);
                let rev = client.list().await?.files.into_iter().find(|f| f.path == settings::FILE_NAME).map(|f| f.rev);
                let bytes = std::fs::read(root.join(settings::FILE_NAME))?;
                client.put(settings::FILE_NAME, bytes, rev).await?;
                break;
            }
            // The pod has it already: this folder is a copy of it, merged
            // with the pod's by the first sync.
            Err(e) if e.kind == sync::api::EXISTS => break,
            // Another journal of the pod has this name: this one takes
            // the next free one, and both are kept.
            Err(e) if e.kind == sync::api::NAME_TAKEN && tries < 20 => {
                tries += 1;
                identity.name = numbered(&named, tries);
                settings::set_identity(&root, &identity)?;
            }
            Err(e) => return Err(e),
        }
    }
    // Its folder goes into its pod's (PJ-10): moved from `local/`, or
    // copied from a folder of mine elsewhere, which stays as it is.
    let home = pod_home(&app, &dir, &pod)?;
    let moved = if root.parent() == Some(home.as_path()) { None } else { Some(into_pod_home(&app, &state, &dir, &root, &home)?) };
    let root = moved.clone().unwrap_or(root);
    let mut status = connect(&app, &root, &pod, &identity.id).await?;
    status.moved_to = moved.map(|to| to.to_string_lossy().into_owned());
    Ok(status)
}

/// Moves the local journal at `root` into `home`, its pod's folder (the
/// open one closed first: the page opens it again where it is now), or
/// copies it there if it is a folder of mine outside `~/Journals`. Where
/// it is now; the list of journals follows it, by its id.
fn into_pod_home(app: &AppHandle, state: &AppState, dir: &Path, root: &Path, home: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(home)?;
    let name = root.file_name().map_or_else(|| "journal".into(), |n| n.to_string_lossy().into_owned());
    let to = crate::new_journal_folder(home, &name);
    if is_open(app, root) {
        crate::close_journal(app, state);
    }
    let ours = crate::journals_home(app).is_ok_and(|journals| root.starts_with(journals));
    if ours {
        std::fs::rename(root, &to)?;
        // `local/` left empty stays: new journals go there.
    } else if let Err(e) = copy_tree(root, &to) {
        let _ = std::fs::remove_dir_all(&to);
        return Err(e.into());
    }
    let to = todayd_core::journal::Journal::open(&to)?.root().to_owned();
    registry::opened(dir, &to)?;
    Ok(to)
}

/// The folder of this device's pod's journals: `~/Journals/<pod>/`, named
/// as settings names the pod, cut to its first part for an address
/// (`todayd-pod`), so the file manager says which journals are the pod's
/// (the developer, 2026-11-20; the same on a phone).
pub(crate) fn pod_home(app: &AppHandle, dir: &Path, pod: &Pod) -> Result<PathBuf> {
    Ok(crate::journals_home(app)?.join(pod_folder_name(dir, &pod.address)))
}

fn pod_folder_name(dir: &Path, address: &str) -> String {
    let short = |host: String| if host.parse::<std::net::IpAddr>().is_ok() { host } else { host.split('.').next().unwrap_or_default().to_owned() };
    let name = crate::private::name(dir, address).unwrap_or_else(|| short(host(address)));
    let name = settings::folder_name(&name);
    // Never the local journals' own folder.
    if name.eq_ignore_ascii_case(crate::LOCAL_FOLDER) { format!("{name}-pod") } else { name }
}

/// Puts the journals this device knows that sit right in `~/Journals/`
/// (before PJ-10) into `local/` or their pod's folder, once, at the start;
/// the last journal opened follows. Delete once every device has run it
/// (the developer's computer and phone).
pub(crate) fn arrange_folders(app: &AppHandle) {
    let (Ok(dir), Ok(journals)) = (config_dir(app), crate::journals_home(app)) else { return };
    let last = crate::last_journal(app);
    for (from, to) in arrange_in(&dir, &journals) {
        eprintln!("todayd: moved {} to {}", from.display(), to.display());
        if last.as_deref() == Some(&*from.to_string_lossy()) {
            crate::remember_journal(app, &to);
        }
    }
}

/// `arrange_folders` over the config folder `dir` and the journals'
/// folder `journals`: each journal listed whose folder is right in
/// `journals` moves (a rename) into `<pod>/` if it is on this device's pod,
/// else into `local/`; its list entry follows by its id. A folder of mine
/// elsewhere stays. What moved, from and to.
fn arrange_in(dir: &Path, journals: &Path) -> Vec<(PathBuf, PathBuf)> {
    let device = pods::device(dir);
    let mut moved = Vec::new();
    for known in registry::list(dir) {
        let root = PathBuf::from(&known.path);
        if root.parent() != Some(journals) || !root.is_dir() || known.id.is_none() {
            continue;
        }
        let on_pod = device.as_ref().filter(|pod| link(dir, &root).is_some_and(|l| l.pod.id == pod.id));
        let home = journals.join(on_pod.map_or_else(|| crate::LOCAL_FOLDER.to_owned(), |pod| pod_folder_name(dir, &pod.address)));
        let result = (|| -> Result<PathBuf> {
            std::fs::create_dir_all(&home)?;
            let name = root.file_name().map_or_else(|| "journal".into(), |n| n.to_string_lossy().into_owned());
            let to = crate::new_journal_folder(&home, &name);
            std::fs::rename(&root, &to)?;
            registry::opened(dir, &to)?;
            Ok(to)
        })();
        match result {
            Ok(to) => moved.push((root, to)),
            Err(e) => eprintln!("todayd: could not move {} into its folder: {}", root.display(), e.message),
        }
    }
    moved
}

/// `name` with ` n`, kept to a name's length.
fn numbered(name: &str, n: u32) -> String {
    let suffix = format!(" {n}");
    let room = settings::MAX_NAME.saturating_sub(suffix.chars().count());
    format!("{}{suffix}", name.chars().take(room).collect::<String>().trim_end())
}

/// This device's pod, for settings' Pod section; none before it has one.
#[tauri::command(async)]
pub fn pod_device(app: AppHandle) -> Result<Option<DevicePod>> {
    let dir = config_dir(&app)?;
    Ok(pods::device(&dir).map(|pod| device_status(&dir, pod)))
}

/// I am at this computer: real input in the window, at most once a minute
/// (`src/present.ts`). What keeps a private pod's session (private.rs).
#[tauri::command]
pub async fn pod_present(app: AppHandle) {
    crate::private::present(&app).await;
    // A pod asleep is now being started for me: from here it has
    // `OFFLINE_AFTER` to be reached before the app says it is offline, and
    // every loop that hasn't got its pod tries again now.
    let live = app.state::<Live>();
    for (root, running) in live.0.lock().unwrap().iter() {
        let mut held = running.link.lock().unwrap();
        if held.asleep {
            held.again();
            offline_later(&app, root, &running.link, held.seq);
        }
        if !held.up {
            running.wake.notify_waiters();
        }
    }
}

/// Starts the live loop of every connected journal this computer knows,
/// open or not, that isn't running yet: each syncs in the background, so
/// switching opens a journal in step. Called when a journal is opened;
/// answers with the open journal's status.
#[tauri::command(async)]
pub fn pod_start(app: AppHandle, state: State<AppState>) -> Result<PodStatus> {
    let root = state.journal()?.root().to_owned();
    let dir = config_dir(&app)?;
    let mut roots: Vec<PathBuf> = registry::list(&dir).into_iter().map(|known| PathBuf::from(known.path)).collect();
    if !roots.contains(&root) {
        roots.push(root.clone());
    }
    for known in roots {
        if known.is_dir() && link(&dir, &known).is_some() {
            start(&app, &known);
        }
    }
    if app.state::<Live>().of(&root).is_none() {
        emit_link(&app, &root, false, false, None);
    }
    status_of(&app, &root)
}

fn start(app: &AppHandle, root: &Path) {
    let live = app.state::<Live>();
    let mut running = live.0.lock().unwrap();
    if running.get(root).is_some_and(|r| !r.task.inner().is_finished()) {
        return;
    }
    // Not offline yet: a private pod takes a few seconds to start.
    let held = Arc::new(StdMutex::new(Reach::new()));
    let wake = Arc::new(tokio::sync::Notify::new());
    let fresh = Arc::new(tokio::sync::Notify::new());
    emit_link(app, root, true, true, None);
    offline_later(app, root, &held, 0);
    let (app, root_owned, link_held, wake_held, fresh_held) = (app.clone(), root.to_owned(), held.clone(), wake.clone(), fresh.clone());
    let task = tauri::async_runtime::spawn(async move {
        let Ok(dir) = config_dir(&app) else { return };
        let Some(first) = link(&dir, &root_owned) else { return };
        // A private pod's client waits here for its sandbox; one that
        // can't be had now (the host is away) is asked for again.
        let client = loop {
            match first.client(&dir).await {
                Ok(client) => break client,
                // A password to set up or type in settings: waited for too.
                Err(e) if ["offline", "private_pod", todayd_core::attest::session::NO_SECRET, todayd_core::attest::session::WRONG_PASSWORD, todayd_core::attest::session::SUSPENDED, todayd_core::attest::session::UNTRUSTED].contains(&e.kind) => {
                    reach(&app, &root_owned, &link_held, live::Link::of(&e));
                    // I am back (`pod_present`): asked again now.
                    tokio::select! {
                        () = tokio::time::sleep(std::time::Duration::from_secs(10)) => {}
                        () = wake_held.notified() => {}
                    }
                }
                Err(_) => return,
            }
        };
        let sync = {
            let (app, root) = (app.clone(), Arc::new(root_owned.clone()));
            move || {
                let (app, root) = (app.clone(), root.clone());
                Box::pin(async move {
                    let status = sync_journal(&app, &root).await.ok()?;
                    let reached = status.last.as_ref().is_some_and(|l| l.error.is_none());
                    reached.then(|| link(&config_dir(&app).ok()?, &root).map(|l| l.state.rev)).flatten()
                }) as live::SyncFuture
            }
        };
        // The editor shows the open journal only; another's runs reach it
        // by sync.
        let on_run = {
            let (app, root) = (app.clone(), root_owned.clone());
            move |run: RunEvent| {
                if is_open(&app, &root) {
                    let run_id = app.state::<RunIds>().local(&app, run.run_id);
                    let _ = app.emit("section-run", RunEvent { run_id, ..run });
                }
            }
        };
        // The agent's answers as they are written (AGT-3); `all`: they
        // replace those shown.
        let on_answers = {
            let (app, root) = (app.clone(), root_owned.clone());
            move |answers: Vec<ThreadAnswer>, all: bool| {
                if is_open(&app, &root) {
                    let _ = app.emit("agent-answers", AgentAnswers { answers, all });
                }
            }
        };
        let on_link = {
            let (app, root, held) = (app.clone(), root_owned.clone(), link_held.clone());
            move |now: live::Link| reach(&app, &root, &held, now)
        };
        live::run(&root_owned, &client, first.state.rev, sync, on_run, on_answers, on_link, &wake_held, &fresh_held).await;
    });
    running.insert(root.to_owned(), Loop { task, link: held, wake, fresh });
}

/// Syncs the open journal now. Rejects with `kind: "not_connected"` if it
/// has no pod; a sync that fails (the pod can't be reached) resolves, with
/// the reason in `last.error`.
#[tauri::command]
pub async fn pod_sync(app: AppHandle, state: State<'_, AppState>) -> Result<PodStatus> {
    let root = state.journal()?.root().to_owned();
    sync_journal(&app, &root).await
}

/// Syncs the journal at `root` with its pod, saves the sync state and tells
/// the page what was done (`pod-synced`).
pub(crate) async fn sync_journal(app: &AppHandle, root: &Path) -> Result<PodStatus> {
    sync_journal_with(app, root, false).await
}

/// How many files new to this device a sync fetches before it says so on
/// the journal's row under Pod: fewer come and go unseen.
const COUNTED_FROM: usize = 10;

/// `sync_journal`; `later`: the attachments new to this device are left
/// for the next sync (a journal just ticked, PJ-9). The files it fetches,
/// and the files it sends, are counted on the journal's row (`pod-work`)
/// when there are many.
async fn sync_journal_with(app: &AppHandle, root: &Path, later: bool) -> Result<PodStatus> {
    let dir = config_dir(app)?;
    let lock = app.state::<SyncLocks>().of(root);
    let _guard = lock.lock().await;
    // By the pod's id for it where the folder has none yet, on its first sync: its row under the pod is by that
    // one, and showed a spinner with no count (2026-12-25).
    let id = settings::identity(root)
        .map(|i| i.id)
        .or_else(|| link(&dir, root)?.state.journal_id)
        .unwrap_or_else(|| root.to_string_lossy().into_owned());
    let counted = AtomicBool::new(false);
    let progress = |done: usize, total: usize, attachment: bool| {
        if total < COUNTED_FROM && !later {
            return;
        }
        counted.store(true, Ordering::Relaxed);
        let words = if attachment { format!("photos: {done} of {total}") } else { format!("bringing it here… {done} of {total} files") };
        working(app, &id, Some(&words));
    };
    // What goes to the pod is counted the same way: a journal put on the pod sends every file.
    let sending = |done: usize, total: usize| {
        if total < COUNTED_FROM {
            return;
        }
        counted.store(true, Ordering::Relaxed);
        working(app, &id, Some(&format!("sending… {done} of {total} files")));
    };
    let synced = sync_files_with(&dir, root, &sync::Options { later, progress: Some(&progress), sending: Some(&sending) }).await;
    if counted.load(Ordering::Relaxed) {
        working(app, &id, None);
    }
    let sync_state = synced?;
    // The first good one of a journal being brought here, whoever began it.
    if sync_state.last.as_ref().is_some_and(|last| last.error.is_none())
        && let Some(id) = &sync_state.journal_id
    {
        match crate::arrivals::here(&dir, id) {
            Ok(true) => drop(app.emit("arrivals", ())),
            Ok(false) => {}
            Err(e) => eprintln!("todayd: could not note that a journal is here: {}", e.message),
        }
    }
    // A sync may have brought reminders, or taken them (notifications.rs).
    let lists = |paths: &[String]| paths.iter().any(|p| p.starts_with("reminders/") || p.starts_with("jobs/"));
    if sync_state.last.as_ref().is_some_and(|l| lists(&l.received) || lists(&l.merged) || lists(&l.removed) || lists(&l.overwritten)) {
        crate::notifications::reconcile(app);
        #[cfg(desktop)]
        crate::wake::again();
    }
    // The pod refused the token: no more tries until this computer pairs
    // again (`pod_start` then starts the loop), or the app starts again.
    let refused = sync_state.last.as_ref().is_some_and(|last| last.refused);
    if refused {
        app.state::<Live>().stop(root);
    }
    let status = status_of(app, root)?;
    // Only for the open journal: the page shows that one.
    if is_open(app, root) {
        let _ = app.emit("pod-synced", status.clone());
        if refused {
            emit_link(app, root, true, false, Some("removed"));
        }
    }
    Ok(status)
}

/// The sync itself, with no app: the files and the tools' secrets, the
/// state saved, and a journal's id taken in. A notification's button on
/// the phone syncs this way while the app isn't running (`notifications.rs`);
/// the caller holds the journal's sync lock, if there is one.
pub(crate) async fn sync_files(dir: &Path, root: &Path) -> Result<state::State> {
    sync_files_with(dir, root, &sync::Options::default()).await
}

async fn sync_files_with(dir: &Path, root: &Path, options: &sync::Options<'_>) -> Result<state::State> {
    let not_connected = || Error::new("not_connected", "This journal isn't connected to a pod");
    let link = link(dir, root).ok_or_else(not_connected)?;
    let key = link.key.clone();
    let mut sync_state = link.state.clone();
    // A folder moved: its state names where it is now.
    sync_state.journal = root.to_string_lossy().into_owned();
    // Checked again on each sync: the name may point somewhere new.
    if let Err(e) = client::check_transport(&link.pod.address).await {
        sync_state.last = Some(Summary { time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), error: Some(e.message), ..Summary::default() });
    } else {
        // A private pod that can't be started, checked or unlocked: the
        // sync says why, as one that didn't reach its pod.
        match link.client(dir).await {
            Err(e) if crate::private::is(dir, &link.pod.address) => {
                let unreached = e.kind == "offline";
                sync_state.last = Some(Summary { time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), error: Some(e.message), unreached, ..Summary::default() });
            }
            Err(e) => return Err(e),
            Ok(client) => {
                let began = std::time::Instant::now();
                let summary = sync::run_with(root, &client, &mut sync_state, &state::backups(dir, &key), &state::bases(dir, &key), options).await;
                if summary.error.is_none() {
                    crate::private::synced(&link.pod.address, &key, began.elapsed(), &summary);
                }
                if summary.error.is_none()
                    && let Err(e) = sync::secrets::run(&client, &mut sync_state, &state::journal_dir(dir, &key)).await
                    && let Some(last) = &mut sync_state.last
                {
                    last.error = Some(format!("The tools' secrets didn't sync: {}", e.message));
                }
            }
        }
    }
    // A sync that brought the journal's id moves its files to it now, or finds them moved while it ran.
    let _moving = MOVING.lock().unwrap();
    state::finish(dir, &key, root, &sync_state)?;
    Ok(sync_state)
}

/// Ends the connection of the journal at `root`: its live loop, its sync
/// state and bases; its files and backups stay, and the pairing too.
async fn disconnect(app: &AppHandle, dir: &Path, root: &Path) -> Result<()> {
    app.state::<Live>().stop(root);
    emit_link(app, root, false, false, None);
    let lock = app.state::<SyncLocks>().of(root);
    let _guard = lock.lock().await;
    let key = settle(dir, root);
    Ok(state::remove(dir, &key)?)
}

/// A client for this device's pod, for what is the pod's and no journal's
/// (its agent, a code for another device); `not_connected` with none.
pub(crate) async fn device_client(app: &AppHandle) -> Result<Client> {
    let dir = config_dir(app)?;
    let pod = device_pod(&dir)?;
    client::check_transport(&pod.address).await?;
    client_for(&dir, &pod).await
}

/// This device's pod; `not_connected` if it has none yet.
fn device_pod(dir: &Path) -> Result<Pod> {
    pods::device(dir).ok_or_else(|| Error::new("not_connected", "This device has no pod: connect to one in settings first"))
}

/// A client for the open journal's pod; `not_connected` if it has none.
async fn open_client(app: &AppHandle, state: &AppState) -> Result<Client> {
    let root = state.journal()?.root().to_owned();
    let dir = config_dir(app)?;
    let link = link(&dir, &root).ok_or_else(|| Error::new("not_connected", "This journal isn't connected to a pod"))?;
    client::check_transport(&link.pod.address).await?;
    link.client(&dir).await
}

/// Where the open journal's pod keeps it besides itself.
#[tauri::command]
pub async fn storage_status(app: AppHandle, state: State<'_, AppState>) -> Result<StorageInfo> {
    open_client(&app, &state).await?.storage().await
}

/// Asks the pod to keep the open journal in the git repo at `url` too: the
/// answer carries the deploy key to add there.
#[tauri::command]
pub async fn storage_connect(app: AppHandle, state: State<'_, AppState>, url: String) -> Result<StorageInfo> {
    open_client(&app, &state).await?.connect_storage(&url).await
}

/// Asks the pod to check it can read and push to the repo; a refusal says
/// why (kind `storage`).
#[tauri::command]
pub async fn storage_check(app: AppHandle, state: State<'_, AppState>) -> Result<StorageInfo> {
    open_client(&app, &state).await?.check_storage().await
}

/// Has the pod bring the repo to the journal as it is now (a pod that
/// only exports); answers when the pod is done.
#[tauri::command]
pub async fn storage_export(app: AppHandle, state: State<'_, AppState>) -> Result<StorageInfo> {
    open_client(&app, &state).await?.export_storage().await
}

#[tauri::command]
pub async fn storage_disconnect(app: AppHandle, state: State<'_, AppState>) -> Result<StorageInfo> {
    open_client(&app, &state).await?.disconnect_storage().await
}

/// The open journal's Gmail as its pod has it (docs/epics/gmail.md):
/// whether an account is connected, never its password.
#[tauri::command]
pub async fn mail_status(app: AppHandle, state: State<'_, AppState>) -> Result<todayd_core::sync::api::MailInfo> {
    open_client(&app, &state).await?.mail().await
}

/// Has the pod sign in to Gmail and keep the account; the app password
/// goes to the pod and is kept nowhere on this device. Without one, the
/// saved one stays (a change of the label). A refusal says why (kind `mail`).
#[tauri::command]
pub async fn mail_connect(app: AppHandle, state: State<'_, AppState>, address: String, password: Option<String>, mailbox: Option<String>) -> Result<todayd_core::sync::api::MailInfo> {
    let account = todayd_core::sync::api::ConnectMail { address, password: password.filter(|p| !p.trim().is_empty()), mailbox };
    open_client(&app, &state).await?.connect_mail(&account).await
}

#[tauri::command]
pub async fn mail_disconnect(app: AppHandle, state: State<'_, AppState>) -> Result<todayd_core::sync::api::MailInfo> {
    open_client(&app, &state).await?.disconnect_mail().await
}

/// This device's pod's agent; `not_connected` for a device with no pod.
#[tauri::command]
pub async fn agent_status(app: AppHandle) -> Result<AgentInfo> {
    device_client(&app).await?.agent().await
}

/// Names the agent, picks its model or sends its key to the pod.
#[tauri::command]
pub async fn agent_change(app: AppHandle, change: AgentChange) -> Result<AgentInfo> {
    device_client(&app).await?.change_agent(&change).await
}

/// How full this device's pod is (settings' Storage row, and the footer's
/// word from 90%): none for a pod with no limit said, one that keeps its
/// journals on its own disks, or one that hasn't counted yet.
#[tauri::command]
pub async fn pod_room(app: AppHandle) -> Result<Option<todayd_core::sync::api::RoomSaid>> {
    Ok(device_client(&app).await?.room().await?.and_then(|room| room.said()))
}

/// What the agent's calls cost over the last `days` days (settings' cost
/// details): by feature, journal and item.
#[tauri::command]
pub async fn agent_usage(app: AppHandle, days: u32) -> Result<todayd_core::sync::api::UsageReport> {
    device_client(&app).await?.agent_usage(days).await
}

/// Has the pod call the agent's model once.
#[tauri::command]
pub async fn agent_check(app: AppHandle) -> Result<AgentInfo> {
    device_client(&app).await?.check_agent().await
}

/// A request to the agent on the page's day that waits for Send: the
/// thread (its entry's place and creation time) and the post its last line
/// is in (0 the entry's own text, `n` its reply `n - 1`).
#[derive(Clone, Serialize)]
pub struct Unsent {
    entry: usize,
    created: String,
    post: usize,
    /// It has a `//` line: asked outright, so not offered as a note.
    asked: bool,
}

/// The requests in `text` to the agent `agent`, called `name`, not yet sent, found by the
/// core as the pod finds them, so Send shows exactly when the pod would
/// answer once it is pressed.
#[tauri::command]
pub fn agent_requests(state: State<AppState>, text: String, agent: String, name: String) -> Vec<Unsent> {
    let log = todayd_core::daylog::DayLog::parse(&text);
    // The journal's triggers, with the agent's name as it is now.
    let list = state.journal().map(|j| todayd_core::settings::read(j.root()).triggers).unwrap_or_else(|_| todayd_core::settings::Settings::default().triggers);
    let triggers = todayd_core::requests::Triggers::new(&list, &name);
    // A day's file or a note's threads: asked the same way.
    let found = todayd_core::requests::unanswered(&log, &agent, &triggers);
    found
        .into_iter()
        .filter(|r| !r.complete)
        .filter_map(|r| Some(Unsent { post: *r.posts.last()?, entry: r.entry, created: r.created, asked: r.asked }))
        .collect()
}

/// The `agent-answers` event.
#[derive(Clone, Serialize)]
struct AgentAnswers {
    answers: Vec<ThreadAnswer>,
    all: bool,
}

/// The agent's name for a note starting from `words`, a log (TC-4).
/// Fails off a pod, or without an agent; the box then takes a name as typed.
#[tauri::command]
pub async fn note_check(app: AppHandle, state: State<'_, AppState>, words: String) -> Result<todayd_core::sync::api::NoteCheck> {
    open_client(&app, &state).await?.note_check(&words).await
}

/// Has the agent fold a note's New into its document (TOP-4), then syncs
/// the result here; how many logs went in.
///
/// `only`: the logs of New to merge, by target (all of them without);
/// `notes`: how I want one log folded in, by its target; `note`: for all.
#[tauri::command]
pub async fn note_merge(app: AppHandle, state: State<'_, AppState>, name: String, note: Option<String>, only: Option<Vec<String>>, notes: Option<std::collections::BTreeMap<String, String>>) -> Result<todayd_core::sync::api::NoteMerged> {
    let ask = todayd_core::sync::api::NoteMergeAsk { name, note: note.unwrap_or_default().trim().to_owned(), only: only.unwrap_or_default(), notes: notes.unwrap_or_default() };
    open_client(&app, &state).await?.note_merge_ask(&ask).await
}

/// How the pod's agent would fold each log waiting in a note's New into
/// it, by the log's target: the hint on its card.
#[tauri::command]
pub async fn note_plans(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<todayd_core::sync::api::NotePlans> {
    open_client(&app, &state).await?.note_plans(&name).await
}

/// A note's document as it was, from the pod's history: its earlier
/// versions, the newest first.
#[tauri::command]
pub async fn note_history(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<todayd_core::sync::api::NoteHistory> {
    open_client(&app, &state).await?.note_history(&name).await
}

/// One earlier version of a note's document.
#[tauri::command]
pub async fn note_version(app: AppHandle, state: State<'_, AppState>, name: String, rev: u64) -> Result<todayd_core::sync::api::NoteVersion> {
    open_client(&app, &state).await?.note_version(&name, rev).await
}

/// Takes a log out of a note on the pod, what was merged from it too.
#[tauri::command]
pub async fn note_take_out(app: AppHandle, state: State<'_, AppState>, name: String, target: String) -> Result<bool> {
    open_client(&app, &state).await?.note_take_out(&name, &target).await
}

/// Routes the thread at `target` now ("Route now"): the agent puts it in the
/// notes it fits, on the pod. Then syncs it here.
#[tauri::command]
pub async fn note_route(app: AppHandle, state: State<'_, AppState>, target: String) -> Result<todayd_core::sync::api::NoteRouted> {
    open_client(&app, &state).await?.note_route(&target).await
}

/// Keeps a log the agent proposed (epic proposals): on the pod, the
/// log goes into the note's New with its line. Then syncs it here.
#[tauri::command]
pub async fn note_keep(app: AppHandle, state: State<'_, AppState>, note: String, thread: String) -> Result<bool> {
    open_client(&app, &state).await?.note_keep(&note, &thread).await
}

/// Drops a log the agent proposed: a wrong match, told to the pod.
#[tauri::command]
pub async fn note_drop(app: AppHandle, state: State<'_, AppState>, note: String, thread: String) -> Result<bool> {
    open_client(&app, &state).await?.note_drop(&note, &thread).await
}

/// The journal's workflows, for the workflows' view (WF-8).
#[tauri::command]
pub async fn workflows_list(app: AppHandle, state: State<'_, AppState>) -> Result<todayd_core::sync::api::Workflows> {
    // A local journal's are kept beside it, and run by the app (docs/epics/local-agent.md, LOCAL-20).
    let root = state.journal()?.root().to_owned();
    if crate::local::is_local(&app, &root) {
        return crate::local::workflows(&root).await;
    }
    open_client(&app, &state).await?.workflows().await
}

/// A button of the workflows' view: the pod's runner takes its word as it
/// takes a plan's post's (WF-8).
#[tauri::command]
pub async fn workflow_act(app: AppHandle, state: State<'_, AppState>, id: String, word: String) -> Result<String> {
    let root = state.journal()?.root().to_owned();
    if crate::local::is_local(&app, &root) {
        return crate::local::workflow_act(&app, &root, &id, &word).await;
    }
    open_client(&app, &state).await?.workflow_act(&id, &word).await
}

/// Whose a note's line is on the pod (TC-9): `agent`, `mine`, or `none`.
/// With `hand_back`, a line of mine becomes the agent's to keep.
#[tauri::command]
pub async fn note_line(app: AppHandle, state: State<'_, AppState>, name: String, hand_back: bool) -> Result<String> {
    open_client(&app, &state).await?.note_line(&name, hand_back).await
}

// --- A note shared on the web by a link (docs/epics/share-note.md).
// Only these commands share a note or stop a share, each from a press of
// mine: the agent and the MCP server have no tool for either.

/// The names of the open journal's notes shared on the web, as the pod
/// last said (`.todayd/shared.json`): for the list's marks. A file anyone
/// wrote there shares nothing; the pod's own list does.
#[tauri::command]
pub fn notes_shared(state: State<'_, AppState>) -> Result<Vec<String>> {
    let root = state.journal()?.root().to_owned();
    Ok(std::fs::read(root.join(todayd_core::share::SHARED_PATH)).map(|bytes| todayd_core::share::shared_names(&bytes)).unwrap_or_default())
}

/// Every note the open journal shares on the web, the oldest share first,
/// each with its title as its file here has it: what settings lists, to
/// look over and stop. Not offered, and empty, for a journal whose pod
/// doesn't share.
#[tauri::command]
pub async fn notes_shares(app: AppHandle, state: State<'_, AppState>) -> Result<todayd_core::sync::api::ShareList> {
    let root = state.journal()?.root().to_owned();
    let dir = config_dir(&app)?;
    let offered = link(&dir, &root).is_some_and(|link| crate::private::sharing(&dir, &link.pod.address).is_some());
    if !offered {
        return Ok(todayd_core::sync::api::ShareList::default());
    }
    let mut list = open_client(&app, &state).await?.shares().await?;
    for share in &mut list.shares {
        if let Ok(text) = std::fs::read_to_string(root.join(todayd_core::notes::path(&share.name))) {
            share.title = todayd_core::notes::title_of(&share.name, &todayd_core::notes::meta(&text)).to_owned();
        }
    }
    Ok(list)
}

/// Whether the open journal's pod shares notes on the web (a hosted pod),
/// and note `name`'s share if it has one. Not offered, with no word why,
/// for a journal with another pod or none: the page shows nothing then.
#[tauri::command]
pub async fn note_share_state(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<todayd_core::sync::api::ShareState> {
    let root = state.journal()?.root().to_owned();
    let dir = config_dir(&app)?;
    let offered = link(&dir, &root).is_some_and(|link| crate::private::sharing(&dir, &link.pod.address).is_some());
    if !offered {
        return Ok(todayd_core::sync::api::ShareState::default());
    }
    open_client(&app, &state).await?.share_state(&name).await
}

/// Shares note `name` on the web, with `description` above it on its page
/// (empty for none): the service makes the link, the pod writes the page.
/// A share the pod didn't take is stopped where it was made, so no link
/// is left that shows nothing.
#[tauri::command]
pub async fn note_share(app: AppHandle, state: State<'_, AppState>, name: String, description: String) -> Result<todayd_core::sync::api::ShareState> {
    let root = state.journal()?.root().to_owned();
    let dir = config_dir(&app)?;
    let session = link(&dir, &root).and_then(|link| crate::private::sharing(&dir, &link.pod.address));
    let session = session.ok_or_else(|| Error::new("not_offered", "Notes are shared on the web from a hosted pod only"))?;
    let description = todayd_core::share::check_description(&description).map_err(|why| Error::new("invalid", why))?;
    // The note as it is here is what I mean to share: the pod has it first.
    sync_journal(&app, &root).await?;
    let client = open_client(&app, &state).await?;
    if client.share_state(&name).await?.shared.is_some() {
        return Err(Error::new("share", "This note is shared already"));
    }
    let made = session.share_ask(None).await?;
    let text = |key: &str| made[key].as_str().map(str::to_owned).ok_or_else(|| Error::new("share", "The service's answer wasn't a share"));
    let ask = todayd_core::sync::api::ShareAsk { name, id: text("id")?, token: text("token")?, link: text("link")?, description };
    match client.share_note(&ask).await {
        Ok(state) => {
            // The pod's word that it is shared (`.todayd/shared.json`), for the list.
            let _ = sync_journal(&app, &root).await;
            Ok(state)
        }
        Err(e) => {
            if let Err(left) = session.share_ask(Some(&ask.id)).await {
                eprintln!("todayd: a share the pod didn't take wasn't stopped at the service: {}", left.message);
            }
            Err(e)
        }
    }
}

/// Changes the words above shared note `name` on its page (empty for none).
#[tauri::command]
pub async fn note_share_describe(app: AppHandle, state: State<'_, AppState>, name: String, description: String) -> Result<todayd_core::sync::api::ShareState> {
    let description = todayd_core::share::check_description(&description).map_err(|why| Error::new("invalid", why))?;
    open_client(&app, &state).await?.share_describe(&name, &description).await
}

/// Stops sharing note `name`: its link answers as one that never was.
#[tauri::command]
pub async fn note_share_stop(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<todayd_core::sync::api::ShareState> {
    let stopped = open_client(&app, &state).await?.share_stop(&name).await?;
    let root = state.journal()?.root().to_owned();
    let _ = sync_journal(&app, &root).await;
    Ok(stopped)
}

/// Has the agent write a note's summary again now (TC-8): `written`,
/// `suggested`, `unchanged`, `waiting`, `busy` or `empty`.
#[tauri::command]
pub async fn note_summary(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<String> {
    open_client(&app, &state).await?.note_summary(&name).await
}

/// Has the pod keep the page at `url` as an article ("Read here", epic
/// `reader.md`), and brings its file here: its name, or why the page can't
/// be read in the app.
#[tauri::command]
pub async fn keep_article(app: AppHandle, state: State<'_, AppState>, url: String) -> Result<todayd_core::sync::api::ArticleKept> {
    let kept = open_client(&app, &state).await?.keep_article(&url).await?;
    if kept.name.is_some() {
        // The article is the pod's file until a sync brings it: now, not at
        // the next change. A sync that fails leaves it for the next one.
        let root = state.journal()?.root().to_owned();
        let _ = sync_journal(&app, &root).await;
    }
    Ok(kept)
}

/// A note's last merge, if Undo would still put it back: `None` with none.
#[tauri::command]
pub async fn note_last_merge(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<Option<todayd_core::sync::api::NoteLastMerge>> {
    Ok(open_client(&app, &state).await?.note_last_merge(&name).await?.last)
}

/// Puts back a note's document from before its last merge (TOP-4).
#[tauri::command]
pub async fn note_undo(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<()> {
    open_client(&app, &state).await?.note_undo(&name).await
}

/// Asks the agent again in the thread of today's entry at `entry`, created
/// at `created`, after its answer failed (AGT-3).
#[tauri::command]
pub async fn agent_again(app: AppHandle, state: State<'_, AppState>, date: String, entry: usize, created: String) -> Result<()> {
    if crate::local::is_local(&app, state.journal()?.root()) {
        return crate::local::again(&app, state, &date, &created).await;
    }
    open_client(&app, &state).await?.ask_again(&date, entry, &created).await
}

/// Stops the agent's answer under way in the thread of the entry at
/// `entry`, created at `created`.
#[tauri::command]
pub async fn agent_stop(app: AppHandle, state: State<'_, AppState>, date: String, entry: usize, created: String) -> Result<()> {
    let root = state.journal()?.root().to_owned();
    if crate::local::is_local(&app, &root) {
        crate::local::stop(&root, &date, &created);
        return Ok(());
    }
    open_client(&app, &state).await?.stop_answer(&date, entry, &created).await
}

/// A client for the pod of the journal at `root`, if it is connected and
/// the way there is safe.
pub(crate) async fn client_of(app: &AppHandle, root: &Path) -> Option<Client> {
    let dir = config_dir(app).ok()?;
    let link = link(&dir, root)?;
    client::check_transport(&link.pod.address).await.ok()?;
    link.client(&dir).await.ok()
}

/// How long a new day waits for the pod's answer before this device makes
/// it itself; the pod's then merges with it when it comes.
const POD_ANSWERS_IN: std::time::Duration = std::time::Duration::from_secs(5);

/// The days being made now, by journal and date: one making for whoever
/// asks, each waiting as long as it likes. The sender goes with the making.
#[derive(Default)]
pub struct DaysComing(StdMutex<HashMap<(PathBuf, String), watch::Receiver<()>>>);

/// Makes today, `date`, in the background, for a journal with a pod: there
/// if the pod answers, else here (SYNC-6); `day-made` says it is over. The
/// receiver's `changed` ends with it. `None` for a journal with no pod.
///
/// Until 2026-12-27 the page waited for all of it, the pod's start and a
/// sync of everything with the photos: "Go to today" did nothing for most
/// of a minute on a phone.
pub fn day_coming(app: &AppHandle, runner: &Runner, journal: &Journal, date: &str) -> Option<watch::Receiver<()>> {
    let root = journal.root().to_owned();
    link(&config_dir(app).ok()?, &root)?;
    let key = (root.clone(), date.to_owned());
    let days = app.state::<DaysComing>();
    let mut days = days.0.lock().unwrap();
    if let Some(coming) = days.get(&key) {
        return Some(coming.clone());
    }
    let (made, coming) = watch::channel(());
    days.insert(key.clone(), coming.clone());
    let (app, runner, journal, date) = (app.clone(), runner.clone(), journal.clone(), date.to_owned());
    tauri::async_runtime::spawn(async move {
        let asked = {
            let (app, root, date) = (app.clone(), root.clone(), date.clone());
            async move {
                let Some(client) = client_of(&app, &root).await else { return false };
                client.start_day(&date).await.inspect_err(|e| eprintln!("todayd: the pod didn't make today, so this device does: {}", e.message)).is_ok()
            }
        };
        // The text first: photos new to this device come with the next sync.
        let synced = async { drop(sync_journal_with(&app, &root, true).await) };
        if let Err(e) = make_day(&runner, &journal, &date, asked, synced).await {
            eprintln!("todayd: today wasn't made: {}", e.message);
        }
        app.state::<DaysComing>().0.lock().unwrap().remove(&key);
        drop(made);
        if is_open(&app, &root) {
            let _ = app.emit("day-made", &date);
        }
    });
    Some(coming)
}

/// The making itself. `asked`: the pod's answer, whether it made the day,
/// let run to its end when it is late (a pod being started isn't left half
/// way); `synced` brings the day here. I may have written in the day
/// meanwhile: made here, it then gets the template's sections round that.
async fn make_day(runner: &Runner, journal: &Journal, date: &str, asked: impl Future<Output = bool> + Send + 'static, synced: impl Future<Output = ()>) -> Result<()> {
    let asked = tokio::spawn(asked);
    if matches!(tokio::time::timeout(POD_ANSWERS_IN, asked).await, Ok(Ok(true))) {
        synced.await;
        // Here now, or the sync failed.
        if journal.read_day(date)?.mtime.is_some() {
            return Ok(());
        }
    }
    if journal.read_day(date)?.mtime.is_none() {
        runner.start_day(journal, date).await?;
    }
    // Written in while the pod was asked. With no usable template there is nothing to add.
    if journal.read_day(date)?.mtime.is_some()
        && let Err(e) = runner.add_sections(journal, date).await
        && e.kind != "invalid"
    {
        return Err(e);
    }
    Ok(())
}

/// Runs `call` on the journal's pod. `None` if the journal has no pod or
/// the pod couldn't do it (unreachable, failing): the caller runs it here.
/// The runner's refusals (nothing to refresh from) are the answer.
pub async fn on_pod<T, F, Fut>(app: &AppHandle, root: &Path, call: F) -> Option<Result<T>>
where
    F: FnOnce(Client) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let client = client_of(app, root).await?;
    match call(client).await {
        Err(e) if !matches!(e.kind, "invalid" | "not_found" | "conflict") => {
            eprintln!("todayd: running the tool here, as the pod couldn't: {}", e.message);
            None
        }
        result => Some(result),
    }
}

/// Refreshes a section on the pod; the run's id here (see `on_pod`).
pub async fn refresh_on_pod(app: &AppHandle, root: &Path, date: &str, section_id: &str) -> Option<Result<u64>> {
    let pod_id = on_pod(app, root, |client| async move { client.refresh(date, section_id).await }).await?;
    Some(pod_id.map(|id| app.state::<RunIds>().local(app, id)))
}

/// A tool secret, `key` in secrets.json, was saved on this computer: if
/// the journal at `root` is connected, it goes to the pod with the next
/// sync, which starts now.
pub fn secret_saved(app: &AppHandle, root: &Path, key: &str) {
    let (app, root, key) = (app.clone(), root.to_owned(), key.to_owned());
    tauri::async_runtime::spawn(async move {
        let Ok(dir) = config_dir(&app) else { return };
        {
            let lock = app.state::<SyncLocks>().of(&root);
            let _guard = lock.lock().await;
            let Some(Link { key: journal, state: mut sync_state, .. }) = link(&dir, &root) else { return };
            sync::secrets::mark_saved(&mut sync_state, &key);
            if let Err(e) = state::save(&dir, &journal, &sync_state) {
                eprintln!("todayd: could not note the saved secret for the pod: {e}");
                return;
            }
        }
        let _ = sync_journal(&app, &root).await;
    });
}

/// Whether the day `date` of the open journal is as this computer last
/// synced it: its file unchanged since (size and mtime, as a sync checks).
/// `None` if the journal has no pod. A day with no file counts as synced.
#[tauri::command(async)]
pub fn day_synced(app: AppHandle, state: State<AppState>, date: &str) -> Result<Option<bool>> {
    let journal = state.journal()?;
    let Some(Link { state: sync_state, .. }) = link(&config_dir(&app)?, journal.root()) else {
        return Ok(None);
    };
    let path = format!("{date}.md");
    Ok(Some(match (std::fs::metadata(journal.root().join(&path)), sync_state.files.get(&path)) {
        (Ok(meta), Some(synced)) => meta.len() == synced.size && sync::paths::mtime_ms(&meta) == synced.mtime,
        (Ok(_), None) => false,
        (Err(_), _) => true,
    }))
}

// Pairing and getting a journal from the pod (pods-and-journals epic, PJ-8):
// each call acts on this device's one pod.

/// This device's pod, for settings' Pod section.
#[derive(Clone, Serialize)]
pub struct DevicePod {
    address: String,
    /// What settings calls it: a private pod's own name, else its host.
    name: String,
    /// The name the pod knows this device by.
    device: String,
    /// A private pod (private.rs): checked before anything is sent to it.
    private: bool,
    /// At the hosted service, made by an invitation (`private::hosted`).
    hosted: bool,
    /// Plain HTTP to another machine on a private network.
    insecure: bool,
    /// How many journals of this device are on it: another pod can take
    /// its place only with none.
    journals: usize,
}

fn device_status(dir: &Path, pod: Pod) -> DevicePod {
    DevicePod {
        private: crate::private::is(dir, &pod.address),
        hosted: crate::private::hosted(dir, &pod.address),
        insecure: client::is_insecure(&pod.address),
        name: pod_name(dir, &pod.address),
        journals: pods::journals(dir, &pod.id).len(),
        address: pod.address,
        device: pod.device,
    }
}

/// A journal on this device's pod, whether it is the open folder's,
/// whether this device has a folder for it, and whether that folder syncs
/// with the pod: ticked under Pod (PJ-9), its folder `path`.
#[derive(Clone, Serialize)]
pub struct PodJournal {
    id: String,
    name: String,
    here: bool,
    local: bool,
    ticked: bool,
    path: Option<String>,
}

/// What a line calls the pod at `address`: a private pod's own name, else
/// its host.
fn pod_name(dir: &Path, address: &str) -> String {
    crate::private::name(dir, address).unwrap_or_else(|| host(address))
}

/// The folder of the journal `id` on this computer, if it has one where it
/// was last opened. Found by each folder's own id: a folder opened from
/// the pod is listed before its first sync brings the id.
fn local_folder(dir: &Path, id: &str) -> Option<PathBuf> {
    registry::list(dir).into_iter().map(|k| PathBuf::from(k.path)).find(|root| settings::identity(root).is_some_and(|i| i.id == id))
}

async fn client_for(dir: &Path, pod: &Pod) -> Result<Client> {
    let token = pods::token(dir, &pod.id).ok_or_else(|| Error::new("not_connected", "This device has no token for that pod; give its address and a code"))?;
    crate::private::client(dir, &pod.address, &token).await
}

/// Pairs this device with the pod at `address` using a code made on the
/// pod or on a paired device, asking to be known as `device`. A token made
/// with `todayd-pod token add` works in place of a code.
async fn pair(dir: &Path, address: &str, code: &str, device: &str) -> Result<Pod> {
    client::check_transport(address).await?;
    let code = code.trim();
    let (token, device) = if code.starts_with("tdp_") {
        let device = crate::private::client(dir, address, code).await?.device().await?;
        (code.to_owned(), device)
    } else {
        let device = if device.trim().is_empty() { hostname() } else { device.to_owned() };
        let paired = crate::private::client(dir, address, "").await?.pair_as(code, &device).await?;
        (paired.token, paired.device)
    };
    Ok(pods::add(dir, address, &device, &token)?)
}

/// Makes the pod at `address` this device's, paired with a `code`:
/// Connect to a pod… and Switch pod… in settings' Pod section, and
/// the first start's "I already have a journal on a pod". Another pod
/// than this device's is refused while a journal is on that one
/// (`pods::ON_POD`). Paired again with its own pod (its access was
/// removed), the journals' syncs start again.
#[tauri::command]
pub async fn pod_pair(app: AppHandle, address: String, code: String, device: String) -> Result<DevicePod> {
    pair_and_start(&app, &address, &code, &device).await
}

/// `pod_pair`'s work, also for a scanned code (private.rs, `pod_take_code`).
pub(crate) async fn pair_and_start(app: &AppHandle, address: &str, code: &str, device: &str) -> Result<DevicePod> {
    let dir = config_dir(app)?;
    let pod = pair(&dir, address, code, device).await?;
    for (_, sync_state) in pods::journals(&dir, &pod.id) {
        let root = PathBuf::from(&sync_state.journal);
        if root.is_dir() && link(&dir, &root).is_some() {
            start(app, &root);
        }
    }
    Ok(device_status(&dir, pod))
}

/// This device's name, offered as its name on the pod.
#[tauri::command(async)]
pub fn device_name() -> String {
    hostname()
}

#[cfg(desktop)]
fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty()).unwrap_or_else(|| "computer".into())
}

/// iOS tells an app no more than this of the name its owner gave it.
#[cfg(target_os = "ios")]
fn hostname() -> String {
    "iPhone".into()
}

/// A phone has no hostname to speak of: its model ("Pixel 8").
#[cfg(target_os = "android")]
fn hostname() -> String {
    std::process::Command::new("getprop")
        .arg("ro.product.model")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
        .unwrap_or_else(|| "phone".into())
}

/// The journals on this device's pod; `here` marks the open folder's.
#[tauri::command]
pub async fn pod_journals(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<PodJournal>> {
    let dir = config_dir(&app)?;
    let pod = device_pod(&dir)?;
    client::check_transport(&pod.address).await?;
    let mine = state.journal().ok().and_then(|j| settings::identity(j.root())).map(|i| i.id);
    let journals = client_for(&dir, &pod).await?.journals().await?;
    Ok(journals
        .into_iter()
        .map(|j| {
            let folder = local_folder(&dir, &j.id);
            let ticked = folder.as_deref().and_then(|root| link(&dir, root)).is_some_and(|l| l.pod.id == pod.id);
            PodJournal { here: mine.as_deref() == Some(j.id.as_str()), local: folder.is_some(), ticked, path: folder.map(|f| f.to_string_lossy().into_owned()), id: j.id, name: j.name }
        })
        .collect())
}

/// Saves the open folder's connection to `journal` on `pod`, syncs and
/// starts the live loop.
async fn connect(app: &AppHandle, root: &Path, pod: &Pod, journal: &str) -> Result<PodStatus> {
    connect_with(app, root, pod, journal, false).await
}

/// `connect`; `later`: its first sync leaves the attachments for the next.
async fn connect_with(app: &AppHandle, root: &Path, pod: &Pod, journal: &str, later: bool) -> Result<PodStatus> {
    let dir = config_dir(app)?;
    {
        let lock = app.state::<SyncLocks>().of(root);
        let _guard = lock.lock().await;
        let sync_state = state::State {
            pod: pod.id.clone(),
            journal_id: Some(journal.to_owned()),
            journal: root.to_string_lossy().into_owned(),
            ..state::State::default()
        };
        state::save(&dir, &state::key(root), &sync_state)?;
    }
    // On its way, and to be found as that only now (arrivals.rs).
    let _ = app.emit("arrivals", ());
    let status = sync_journal_with(app, root, later).await?;
    start(app, root);
    status_of(app, root).or(Ok(status))
}

/// Makes the journal kept in the git repo at `url` on this device's pod
/// (STOR-4), or answers with the key to add to the repo first.
#[tauri::command]
pub async fn pod_restore(app: AppHandle, url: String) -> Result<Restore> {
    let dir = config_dir(&app)?;
    let pod = device_pod(&dir)?;
    client::check_transport(&pod.address).await?;
    client_for(&dir, &pod).await?.restore(&url).await
}

/// Opens the journal `id` (called `name`) of this device's pod here (the
/// first start's "I already have a journal on a pod"): brought here as a
/// tick brings it, the text first, then opened while its photos follow,
/// counted (`pod-work`; the developer, 2026-11-20: a big journal kept the
/// welcome screen waiting with no word). One folder per journal: one here
/// already is used, never copied to a second.
#[tauri::command]
pub async fn pod_open_journal(app: AppHandle, state: State<'_, AppState>, id: String, name: String) -> Result<crate::JournalInfo> {
    working(&app, &id, Some("bringing it here…"));
    let brought = tick(&app, &id, &name).await;
    working(&app, &id, None);
    // A pod that can't be reached: it is ticked and opens empty, filled at
    // the next sync.
    if let Err(e) = brought
        && e.kind != "offline"
    {
        return Err(e);
    }
    let dir = config_dir(&app)?;
    let folder = local_folder(&dir, &id).ok_or_else(|| Error::new("not_found", format!("{name} couldn't be brought here")))?;
    crate::open_journal(&app, &state, &folder)
}

/// A pairing code for another device: Add a device… on settings' Pod
/// section, from this device's pod.
#[tauri::command]
pub async fn pod_pairing_code(app: AppHandle) -> Result<sync::api::PairingCode> {
    device_client(&app).await?.pairing_code().await
}

// The pod's journals ticked on this device (pods-and-journals, PJ-9): a
// pod journal's folder here is the pod's copy, brought here when ticked
// and deleted when unticked, once the pod has all of it. A journal leaves
// the pod's side only as a copy with a new id (`pod_local_copy`).

/// What this device is doing with a journal, by its id, in a few words
/// ("bringing it here…"): shown on its row under Pod while it works, and
/// again if settings is opened before it ends (the `pod-work` event).
#[derive(Default)]
pub struct Work(StdMutex<BTreeMap<String, String>>);

fn working(app: &AppHandle, id: &str, words: Option<&str>) {
    let held = app.state::<Work>();
    let now = {
        let mut work = held.0.lock().unwrap();
        match words {
            Some(words) => work.insert(id.to_owned(), words.to_owned()),
            None => work.remove(id),
        };
        work.clone()
    };
    let _ = app.emit("pod-work", now);
}

/// How much a journal of this device's pod holds, for the question before
/// it is ticked: its files and their bytes.
#[derive(Serialize)]
pub struct JournalSize {
    files: usize,
    bytes: u64,
}

#[tauri::command]
pub async fn pod_journal_size(app: AppHandle, id: String) -> Result<JournalSize> {
    let listing = device_client(&app).await?.for_journal(&id).list().await?;
    let files = listing.files.iter().filter(|f| !f.deleted);
    Ok(files.fold(JournalSize { files: 0, bytes: 0 }, |size, f| JournalSize { files: size.files + 1, bytes: size.bytes + f.size }))
}

/// Whether this device is working on the open journal now (its photos
/// still coming, say): an image not found here yet says so.
#[tauri::command(async)]
pub fn pod_busy(app: AppHandle, state: State<AppState>) -> bool {
    let Ok(journal) = state.journal() else { return false };
    let Some(id) = settings::identity(journal.root()).map(|i| i.id) else { return false };
    app.state::<Work>().0.lock().unwrap().contains_key(&id)
}

/// What this device is doing with its pod's journals now, by id.
#[tauri::command(async)]
pub fn pod_work(app: AppHandle) -> BTreeMap<String, String> {
    app.state::<Work>().0.lock().unwrap().clone()
}

/// Ticks the journal `id` (called `name`) of this device's pod: its copy
/// brought here, into its folder in `~/Journals/` (one left from before
/// is used again and merged), synced and kept in step. The app stays on
/// the journal open.
#[tauri::command]
pub async fn pod_tick(app: AppHandle, id: String, name: String) -> Result<()> {
    working(&app, &id, Some("bringing it here…"));
    let result = tick(&app, &id, &name).await;
    working(&app, &id, None);
    result
}

async fn tick(app: &AppHandle, id: &str, name: &str) -> Result<()> {
    let dir = config_dir(app)?;
    let pod = device_pod(&dir)?;
    let home = pod_home(app, &dir, &pod)?;
    let folder = match local_folder(&dir, id).or_else(|| registry::find_in(&home, id)) {
        Some(folder) => folder,
        None => {
            let folder = crate::new_journal_folder(&home, name);
            std::fs::create_dir_all(&folder)?;
            folder
        }
    };
    let root = todayd_core::journal::Journal::open(&folder)?.root().to_owned();
    registry::opened(&dir, &root)?;
    let had = link(&dir, &root);
    if had.as_ref().is_some_and(|l| l.pod.id == pod.id) {
        return Ok(());
    }
    if had.is_some() {
        disconnect(app, &dir, &root).await?;
    }
    #[cfg(mobile)]
    crate::arrivals::expect(&dir, id)?;
    // The text first: the journal is ready once it is here. Its photos
    // come after, counted on its row, while it can be used.
    let status = connect_with(app, &root, &pod, id, true).await?;
    // Listed again, now with the id its first sync brought.
    registry::opened(&dir, &root)?;
    if status.last.as_ref().is_some_and(|last| last.later > 0) {
        let (app, root) = (app.clone(), root.clone());
        tauri::async_runtime::spawn(async move {
            let _ = sync_journal(&app, &root).await;
        });
    }
    match status.last.and_then(|last| last.error) {
        Some(why) => Err(Error::new("offline", format!("It is ticked, and will come here once the pod can be reached: {why}"))),
        None => Ok(()),
    }
}

/// An untick done: whether it was the open journal, and where the files
/// the pod hadn't got were moved, if they were.
#[derive(Serialize)]
pub struct Unticked {
    open: bool,
    moved_to: Option<String>,
}

/// Unticks the pod journal whose folder is `path`: a last sync, then its
/// folder is deleted once the pod has all of it (`state::not_on_pod`).
/// Files it hasn't got refuse it (`not_on_pod`, their count) unless
/// `leftovers` says what to do with them: `move`, to a plain folder
/// beside the journals, `<name> (not on the pod)`, keeping their
/// subfolders; `delete`, with the folder. A sync that can't reach the pod
/// refuses it whatever. Nothing is deleted on a refusal. The open journal
/// is closed first, and opened again if it stays.
#[tauri::command]
pub async fn pod_untick(app: AppHandle, state: State<'_, AppState>, path: String, leftovers: Option<String>) -> Result<Unticked> {
    let dir = config_dir(&app)?;
    let root = PathBuf::from(&path);
    let id = settings::identity(&root).map(|i| i.id).unwrap_or_else(|| path.clone());
    let words = match leftovers.as_deref() {
        Some("move") => "moving the other files out…",
        Some("delete") => "removing it…",
        _ => "sending the last changes…",
    };
    working(&app, &id, Some(words));
    let result = untick(&app, &state, &dir, &root, leftovers.as_deref()).await;
    working(&app, &id, None);
    result
}

/// What a refusal for files the pod hasn't got says: their count first.
fn not_on_pod_words(count: usize) -> String {
    let (files, are) = if count == 1 { ("1 file here", "isn't") } else { (&*format!("{count} files here"), "aren't") };
    format!("{files} {are} on the pod: only days, notes, attachments and the app's own files sync")
}

async fn untick(app: &AppHandle, state: &AppState, dir: &Path, root: &Path, leftovers: Option<&str>) -> Result<Unticked> {
    if link(dir, root).is_none() {
        return Err(Error::new("not_connected", "This journal isn't on the pod"));
    }
    let open = is_open(app, root);
    app.state::<Live>().stop(root);
    let lock = app.state::<SyncLocks>().of(root);
    let guard = lock.lock().await;
    // Closed before the last sync, so nothing is written after it.
    if open {
        crate::close_journal(app, state);
    }
    let checked = async {
        let synced = sync_files(dir, root).await?;
        if let Some(why) = synced.last.as_ref().and_then(|last| last.error.as_ref()) {
            return Err(Error::new("offline", format!("Its last changes couldn't be sent: {why}. Nothing was deleted")));
        }
        let missing = state::not_on_pod(root, &synced)?;
        if missing.is_empty() {
            return Ok(None);
        }
        match leftovers {
            Some("delete") => Ok(None),
            Some("move") => {
                let to = move_out(app, root, &missing)?;
                let left = state::not_on_pod(root, &synced)?;
                if !left.is_empty() {
                    return Err(Error::new("not_on_pod", format!("{}, and couldn't be moved out", not_on_pod_words(left.len()))));
                }
                Ok(Some(to.to_string_lossy().into_owned()))
            }
            _ => Err(Error::new("not_on_pod", not_on_pod_words(missing.len()))),
        }
    }
    .await;
    let moved_to = match checked {
        Ok(moved_to) => moved_to,
        Err(e) => {
            drop(guard);
            if open {
                let _ = crate::open_journal(app, state, root);
            }
            start(app, root);
            return Err(e);
        }
    };
    let key = settle(dir, root);
    state::remove(dir, &key)?;
    registry::forget(dir, &root.to_string_lossy())?;
    std::fs::remove_dir_all(root)?;
    // Its pod's folder, once empty, goes too (after a switch of pods).
    if let Some(parent) = root.parent()
        && crate::journals_home(app).is_ok_and(|journals| parent.parent() == Some(journals.as_path()))
        && parent.file_name().is_some_and(|n| n != crate::LOCAL_FOLDER)
    {
        let _ = std::fs::remove_dir(parent);
    }
    drop(guard);
    crate::notifications::reconcile(app);
    Ok(Unticked { open, moved_to })
}

/// Moves `paths` (relative to the journal at `root`) into a new folder
/// beside the journals, `<name> (not on the pod)`, keeping their
/// subfolders. The folder.
fn move_out(app: &AppHandle, root: &Path, paths: &[String]) -> Result<PathBuf> {
    let name = settings::read(root).name.unwrap_or_else(|| root.file_name().map_or_else(|| "journal".into(), |n| n.to_string_lossy().into_owned()));
    let to = crate::new_journal_folder(&crate::journals_home(app)?, &format!("{name} (not on the pod)"));
    for path in paths {
        let (from, target) = (root.join(path), to.join(path));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Another disk: copied, then taken away.
        if std::fs::rename(&from, &target).is_err() {
            if std::fs::symlink_metadata(&from)?.file_type().is_symlink() {
                #[cfg(unix)]
                std::os::unix::fs::symlink(std::fs::read_link(&from)?, &target)?;
            } else {
                std::fs::copy(&from, &target)?;
            }
            std::fs::remove_file(&from)?;
        }
    }
    Ok(to)
}

/// The files of the open journal that never sync (`state::never_sync`):
/// on a pod journal's Sync row, they stay on this device only.
#[tauri::command(async)]
pub fn pod_never_sync(state: State<AppState>) -> Result<Vec<String>> {
    Ok(state::never_sync(state.journal()?.root())?)
}

/// Opens the folder of a journal this device knows in the file manager
/// (Show them…).
#[cfg(desktop)]
#[tauri::command]
pub fn pod_show_folder(app: AppHandle, path: String) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let moved_out = path.ends_with(" (not on the pod)") && Path::new(&path).parent() == crate::journals_home(&app).ok().as_deref();
    let known = moved_out || registry::list(&config_dir(&app)?).into_iter().any(|k| k.path == path);
    if !known {
        return Err(Error::new("not_found", "This device doesn't know that folder"));
    }
    app.opener().open_path(&path, None::<&str>).map_err(|e| Error::new("io", format!("Could not open {path}: {e}")))
}

#[cfg(mobile)]
#[tauri::command]
pub fn pod_show_folder(path: String) -> Result<()> {
    let _ = path;
    Err(Error::new("invalid", "A phone has no file manager for the app's folders"))
}

/// A copy just made: its folder and its name.
#[derive(Serialize)]
pub struct Copied {
    path: String,
    name: String,
}

/// Make a local copy… of the pod journal at `path`: its files copied to a
/// new folder in `~/Journals/local/` of the original's folder name, with
/// a new id and its name with
/// " - copy" after it (" - copy 2"… when that is taken here: the
/// developer, 2026-11-20), a local journal of its own (this device's tool
/// secrets for it copied too). The pod journal is as it was.
///
/// A whole sync comes first, photos and all, and the copy is refused if
/// it doesn't bring everything (`missing_before_copy`): a journal just
/// ticked has its text here before its photos, and a copy made then went
/// without them, with no word.
#[tauri::command]
pub async fn pod_local_copy(app: AppHandle, path: String) -> Result<Copied> {
    let from = PathBuf::from(&path);
    let identity = settings::identity(&from).ok_or_else(|| Error::new("invalid", "This journal has no id to copy from"))?;
    working(&app, &identity.id, Some("bringing it all here first…"));
    let result = async {
        if link(&config_dir(&app)?, &from).is_some() {
            let status = sync_journal(&app, &from).await?;
            if let Some(why) = status.last.as_ref().and_then(missing_before_copy) {
                return Err(Error::new("incomplete", why));
            }
        }
        working(&app, &identity.id, Some("copying…"));
        local_copy(&app, &from, identity.name.clone()).await
    }
    .await;
    working(&app, &identity.id, None);
    result
}

/// Why a copy can't be made after the sync `last`: it didn't reach the
/// pod, or left files of the pod's out (a photo it couldn't fetch or
/// write). `None`: everything the pod has is here.
fn missing_before_copy(last: &Summary) -> Option<String> {
    if let Some(why) = &last.error {
        return Some(format!("Nothing was copied: its photos and latest changes couldn't all be brought here first ({why}). Try again once the pod can be reached."));
    }
    let left = last.later + last.held.iter().filter(|h| h.path.starts_with("attachments/")).count();
    match left {
        0 => None,
        1 => Some("Nothing was copied: 1 photo or attachment couldn't be brought here first. Try again in a moment.".into()),
        n => Some(format!("Nothing was copied: {n} photos and attachments couldn't be brought here first. Try again in a moment.")),
    }
}

/// `name` with " - copy" after it, " - copy 2" and on when a journal of
/// `taken` has it (any case), kept to a name's length.
fn copy_name(name: &str, taken: &[String]) -> String {
    let free = |candidate: &String| !taken.iter().any(|t| t.to_lowercase() == candidate.to_lowercase());
    (1..)
        .map(|n| {
            let suffix = if n == 1 { " - copy".to_owned() } else { format!(" - copy {n}") };
            let room = settings::MAX_NAME.saturating_sub(suffix.chars().count());
            format!("{}{suffix}", name.chars().take(room).collect::<String>().trim_end())
        })
        .find(free)
        .expect("a free name")
}

async fn local_copy(app: &AppHandle, from: &Path, name: String) -> Result<Copied> {
    let dir = config_dir(app)?;
    let taken: Vec<String> = registry::list(&dir).into_iter().filter_map(|k| settings::read(Path::new(&k.path)).name).collect();
    let name = copy_name(&name, &taken);
    let home = crate::local_home(app)?;
    std::fs::create_dir_all(&home)?;
    // The folder keeps the original's name: being in `local/` says it is a
    // copy kept here (the developer, 2026-11-20); only the journal's name
    // says "copy".
    let folder_name = from.file_name().map_or_else(|| name.clone(), |n| n.to_string_lossy().into_owned());
    let folder = crate::new_journal_folder(&home, &folder_name);
    let (source, target) = (from.to_owned(), folder.clone());
    let copied = tauri::async_runtime::spawn_blocking(move || copy_tree(&source, &target)).await.map_err(|e| Error::new("io", e.to_string()))?;
    if let Err(e) = copied {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e.into());
    }
    settings::set_identity(&folder, &settings::Identity { id: settings::new_id()?, name: name.clone() })?;
    let root = todayd_core::journal::Journal::open(&folder)?.root().to_owned();
    registry::opened(&dir, &root)?;
    let secrets = registry::secrets_dir(&dir, from).join(todayd_core::secrets::FILE_NAME);
    if secrets.is_file() {
        let to = registry::secrets_dir(&dir, &root);
        std::fs::create_dir_all(&to)?;
        std::fs::copy(&secrets, to.join(todayd_core::secrets::FILE_NAME))?;
    }
    Ok(Copied { path: root.to_string_lossy().into_owned(), name })
}

/// Copies the folder `from` to `to`, which doesn't exist yet: files and
/// folders, symlinks as symlinks.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for item in std::fs::read_dir(from)? {
        let item = item?;
        let (source, target) = (item.path(), to.join(item.file_name()));
        let kind = std::fs::symlink_metadata(&source)?.file_type();
        if kind.is_dir() {
            copy_tree(&source, &target)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&source)?, &target)?;
        } else {
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

/// What "Copy a report" puts on the clipboard (docs/epics/
/// beta-first-start.md, START-7): what helps me find a problem and nothing
/// of the journal. The build, the device, the time, the pod by its name
/// (which is the account's), the newest image this build trusts, and where
/// the open journal's sync stands: a failed sync is said, never its words,
/// which can name a file.
struct Report<'a> {
    version: &'a str,
    device: &'a str,
    now: &'a str,
    /// This device's pod, as its journals' lines call it.
    pod: Option<&'a str>,
    /// The images this build trusts for a hosted pod, newest first.
    images: &'a [String],
    status: Option<&'a PodStatus>,
    /// This run's session with a private pod, in a line (`private::session_line`).
    session: Option<&'a str>,
}

impl Report<'_> {
    fn text(&self) -> String {
        let mut lines = vec![
            format!("Todayd {} ({} {}{})", self.version, std::env::consts::OS, std::env::consts::ARCH, if cfg!(debug_assertions) { ", dev build" } else { "" }),
            format!("Device: {}", self.device),
            format!("Time: {}", self.now),
            format!("Pod: {}", self.pod.unwrap_or("none")),
        ];
        if let Some(newest) = self.images.first() {
            lines.push(format!("Newest image trusted: {} (of {})", newest.chars().take(16).collect::<String>(), self.images.len()));
        }
        lines.push(match self.status {
            Some(status) if status.connected => {
                let reach = match (status.online, status.why) {
                    (true, _) => "in reach".to_owned(),
                    (false, Some(why)) => format!("out of reach ({why})"),
                    (false, None) if status.live => "out of reach".to_owned(),
                    (false, None) => "not syncing".to_owned(),
                };
                let reached = status.reached.as_deref().map(|at| format!(", last reached {at}")).unwrap_or_default();
                let last = status.last.as_ref().map(|last| format!(", last sync {}{}", last.time, if last.error.is_some() { " failed" } else { "" })).unwrap_or_default();
                format!("Open journal: on the pod, {reach}{reached}{last}")
            }
            Some(_) => "Open journal: on this device only".to_owned(),
            None => "Open journal: none".to_owned(),
        });
        lines.extend(self.session.map(str::to_owned));
        lines.join("\n")
    }
}

/// Copy a report: the text for the clipboard (`Report`).
#[tauri::command(async)]
pub fn report(app: AppHandle, state: State<AppState>) -> Result<String> {
    let dir = config_dir(&app)?;
    let pod = pods::device(&dir).map(|pod| pod_name(&dir, &pod.address));
    let status = state.journal().ok().and_then(|journal| status_of(&app, journal.root()).ok());
    let images = crate::private::trusted_images();
    let session = crate::private::session_line();
    let report = Report {
        version: &app.package_info().version.to_string(),
        device: &device_name(),
        now: &chrono::Local::now().format("%Y-%m-%d %H:%M %:z").to_string(),
        pod: pod.as_deref(),
        images: &images,
        status: status.as_ref(),
        session: session.as_deref(),
    };
    Ok(report.text())
}

/// Removes this device's pod, once no journal of this device is on it
/// (each unticked first, as Switch pod… does).
#[tauri::command(async)]
pub fn pod_leave(app: AppHandle) -> Result<()> {
    let dir = config_dir(&app)?;
    // On an iPhone the password goes with the pod: the phone may be lent or another's, and its Keychain
    // shows an app's entry nowhere, so nothing else would take it out. Elsewhere it stays (pods::remove).
    #[cfg(target_os = "ios")]
    let secrets = crate::private::secrets_of(&dir);
    pods::remove(&dir)?;
    #[cfg(target_os = "ios")]
    if let Some(secrets) = secrets {
        secrets.forget()?;
    }
    Ok(())
}

// Folders no journal uses (the developer, 2026-11-20): on a phone the
// journals' folders are in the app's private storage, which no file manager
// reaches, so a folder left by Remove (a local journal's) or by an untick's
// "Move them out" stays there for good unless the app deletes it.

/// The folders no journal uses, under the journals' folder: their names
/// (relative to it) and their bytes in all.
#[derive(Serialize)]
pub struct Leftovers {
    folders: Vec<String>,
    bytes: u64,
}

/// The folders in `journals` that no journal this device knows (`known`,
/// their folders) is in: a folder that holds a known journal further down
/// (`local/`, a pod's folder) is gone through, not counted; `local/` and
/// `keep` (this device's pod's folder) are never counted themselves.
fn leftovers_in(journals: &Path, known: &[PathBuf], keep: Option<&str>) -> Vec<PathBuf> {
    // Compared by their real paths: a link in either spelling (Android's
    // /data/user/0 for /data/data) must not make a journal look unused.
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    let journals = &real(journals);
    let known: &[PathBuf] = &known.iter().map(|k| real(k)).collect::<Vec<_>>();
    fn walk(dir: &Path, known: &[PathBuf], parent: bool, keep: Option<&str>, out: &mut Vec<PathBuf>) {
        let Ok(items) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<PathBuf> = items.flatten().map(|i| i.path()).filter(|p| p.is_dir() && !p.is_symlink()).collect();
        items.sort();
        for folder in items {
            if known.iter().any(|k| k == &folder) {
                continue;
            }
            let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let holder = parent && (name == crate::LOCAL_FOLDER || Some(name.as_str()) == keep);
            if holder || known.iter().any(|k| k.starts_with(&folder)) {
                walk(&folder, known, false, keep, out);
            } else {
                out.push(folder);
            }
        }
    }
    let mut out = Vec::new();
    walk(journals, known, true, keep, &mut out);
    out
}

fn bytes_in(dir: &Path) -> u64 {
    let Ok(items) = std::fs::read_dir(dir) else { return 0 };
    items
        .flatten()
        .map(|item| match item.file_type() {
            Ok(kind) if kind.is_dir() => bytes_in(&item.path()),
            Ok(kind) if kind.is_file() => item.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn leftovers(app: &AppHandle) -> Result<(PathBuf, Vec<PathBuf>)> {
    let dir = config_dir(app)?;
    let journals = crate::journals_home(app)?;
    // The journal list keeps one folder per journal, so a folder a sync
    // still names counts too: a second tick's folder once took the first
    // one's place there, and the first, still syncing, was deleted here.
    let known: Vec<PathBuf> = registry::list(&dir)
        .into_iter()
        .map(|k| PathBuf::from(k.path))
        .chain(state::all(&dir).into_iter().filter(|(_, s)| !s.journal.is_empty()).map(|(_, s)| PathBuf::from(s.journal)))
        .collect();
    let keep = pods::device(&dir).map(|pod| pod_folder_name(&dir, &pod.address));
    let found = leftovers_in(&journals, &known, keep.as_deref());
    Ok((journals, found))
}

/// The folders no journal uses, for settings' line on a phone.
#[tauri::command(async)]
pub fn leftover_folders(app: AppHandle) -> Result<Leftovers> {
    let (journals, found) = leftovers(&app)?;
    let bytes = found.iter().map(|f| bytes_in(f)).sum();
    let folders = found.iter().map(|f| f.strip_prefix(&journals).unwrap_or(f).to_string_lossy().into_owned()).collect();
    Ok(Leftovers { folders, bytes })
}

/// Deletes the folders no journal uses, found again now, for good (asked
/// first, in settings). How many went.
#[tauri::command(async)]
pub fn delete_leftover_folders(app: AppHandle) -> Result<usize> {
    let (journals, found) = leftovers(&app)?;
    for folder in &found {
        // Never outside the journals' folder.
        if folder.starts_with(&journals) && folder != &journals {
            std::fs::remove_dir_all(folder)?;
        }
    }
    Ok(found.len())
}

// The journals this computer knows, for the switcher (journals epic, JRN-3).

/// A journal in the switcher: local only, or with its pod and whether it
/// is in step.
#[derive(Serialize)]
pub struct KnownJournal {
    path: String,
    name: String,
    open: bool,
    /// Its folder is where it was last opened.
    found: bool,
    /// The address of its pod; `None`: on this computer only.
    pod: Option<String>,
    /// For a journal with a pod: `in_step` (its live updates connected, or
    /// lost for less than `OFFLINE_AFTER`, and the last sync fine),
    /// `offline` (the pod can't be reached, for `OFFLINE_AFTER` now) or
    /// `failed` (the last sync stopped for another reason) or `refused`
    /// (the pod refused this computer's token: its access was removed);
    /// `coming` until its first sync has ended.
    sync: Option<&'static str>,
    /// When a sync last reached its pod.
    reached: Option<String>,
}

/// The folder of a journal this computer knows, as `known_journals` lists
/// it: settings' Day shows the rules of a journal that isn't the open one
/// (docs/epics/local-agent.md, LOCAL-3), and no other folder is read or
/// written by a path the page names.
fn known_root(dir: &Path, path: &str) -> Result<PathBuf> {
    if !registry::list(dir).iter().any(|known| known.path == path) {
        return Err(Error::new("invalid", "That folder isn't one of this device's journals."));
    }
    Ok(PathBuf::from(path))
}

/// The settings of the known journal at `path`, open or not.
#[tauri::command(async)]
pub fn settings_at(app: AppHandle, path: &str) -> Result<settings::Settings> {
    Ok(settings::read(&known_root(&config_dir(&app)?, path)?))
}

/// Changes one setting of the known journal at `path` and returns all of
/// them as they now are.
#[tauri::command(async)]
pub fn set_setting_at(app: AppHandle, path: &str, key: &str, value: serde_json::Value) -> Result<settings::Settings> {
    settings::set(&known_root(&config_dir(&app)?, path)?, key, value)
}

/// The journals this computer has opened, in the order first opened.
#[tauri::command(async)]
pub fn known_journals(app: AppHandle, state: State<AppState>) -> Result<Vec<KnownJournal>> {
    let dir = config_dir(&app)?;
    let open = state.journal().ok().map(|j| j.root().to_owned());
    Ok(registry::list(&dir)
        .into_iter()
        .map(|known| {
            let root = PathBuf::from(&known.path);
            let found = root.is_dir();
            let name = settings::read(&root).name.unwrap_or_else(|| root.file_name().map_or_else(|| known.path.clone(), |n| n.to_string_lossy().into_owned()));
            let link = if found { link(&dir, &root) } else { None };
            let sync = link.as_ref().map(|l| {
                // Out of reach is the live link's to say, once it has lasted (`OFFLINE_AFTER`).
                let failed = l.state.last.as_ref().is_some_and(|last| last.error.is_some() && !last.unreached);
                if l.state.last.as_ref().is_some_and(|last| last.refused) {
                    return "refused";
                }
                // Its first sync hasn't ended.
                if l.state.last.is_none() {
                    return "coming";
                }
                match app.state::<Live>().of(&root) {
                    Some(true) if !failed => "in_step",
                    Some(true) => "failed",
                    // Out of reach for want of room on the service: said as that.
                    _ if app.state::<Live>().full(&root) => "full",
                    _ => "offline",
                }
            });
            let reached = link.as_ref().and_then(|l| l.state.reached.clone());
            KnownJournal { open: open.as_deref() == Some(root.as_path()), found, pod: link.map(|l| l.pod.address), sync, reached, name, path: known.path }
        })
        .collect())
}

/// Opens the journal this computer knows at `path` (the switcher).
#[tauri::command(async)]
pub fn open_known_journal(app: AppHandle, state: State<AppState>, path: String) -> Result<crate::JournalInfo> {
    let known = registry::list(&config_dir(&app)?).into_iter().any(|k| k.path == path);
    if !known {
        return Err(Error::new("not_found", "This computer doesn't know that journal"));
    }
    crate::open_journal(&app, &state, Path::new(&path))
}

/// Forgets the journal this computer knows at `path` ("Forget"): stops its
/// syncs and takes it off the list, with its connection and tool secrets
/// here (`registry::forget`). Its folder stays as it is, and the pod keeps
/// its copy. The open journal is closed. Whether it was the open one.
#[tauri::command]
pub async fn forget_journal(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<bool> {
    let dir = config_dir(&app)?;
    if !registry::list(&dir).into_iter().any(|k| k.path == path) {
        return Err(Error::new("not_found", "This computer doesn't know that journal"));
    }
    let root = PathBuf::from(&path);
    app.state::<Live>().stop(&root);
    let lock = app.state::<SyncLocks>().of(&root);
    let _guard = lock.lock().await;
    if root.is_dir() {
        settle(&dir, &root);
    }
    registry::forget(&dir, &path)?;
    crate::notifications::reconcile(&app);
    let open = state.journal().is_ok_and(|j| j.root() == root);
    if open {
        crate::close_journal(&app, &state);
    }
    Ok(open)
}

/// Why a file that is no image can't go to the pod, as a refusal's reason.
const NO_POD_FOR_FILES: &str = "this journal has no pod, and a file for the agent is kept on one";

/// Adds files to the day `date` (a drop, the picker): an image goes into
/// the journal's attachments as before; any other file goes to the pod as
/// a file for the agent (docs/epics/done/uploads.md, UP-1), and its line names
/// it. One that can't be added is refused with its reason, and doesn't
/// stop the others.
#[tauri::command]
pub async fn add_files(app: AppHandle, state: State<'_, AppState>, date: String, paths: Vec<PathBuf>) -> Result<attachments::Added> {
    let journal = state.journal()?;
    todayd_core::journal::parse_date(&date)?;
    let mut result = attachments::Added::default();
    for path in paths {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let added = match journal.add_image_file(&date, &path) {
            Err(e) if e.kind == "not_image" => match read_for_upload(&path) {
                Ok(bytes) => upload(&app, &state, &name, bytes).await,
                Err(e) => Err(e),
            },
            other => other,
        };
        match added {
            Ok(attachment) => result.added.push(attachment),
            Err(e) => result.refused.push(format!("{name} ({})", e.message)),
        }
    }
    Ok(result)
}

/// A file's bytes, unless it is plainly too large to send.
pub(crate) fn read_for_upload(path: &Path) -> Result<Vec<u8>> {
    if std::fs::metadata(path)?.len() > uploads::MAX_SIZE as u64 {
        return Err(Error::new("upload", format!("larger than {}, the most a file can be", uploads::size_label(uploads::MAX_SIZE as u64))));
    }
    Ok(std::fs::read(path)?)
}

/// Sends a file that is no image to the open journal's pod. Its kind is
/// checked here first, by its bytes, so a file not taken never leaves
/// this device; the pod checks again.
pub(crate) async fn upload(app: &AppHandle, state: &AppState, name: &str, bytes: Vec<u8>) -> Result<attachments::Attachment> {
    if bytes.len() > uploads::MAX_SIZE {
        return Err(Error::new("upload", format!("larger than {}, the most a file can be", uploads::size_label(uploads::MAX_SIZE as u64))));
    }
    if uploads::Kind::of(name, &bytes).is_none() {
        return Err(Error::new("upload", format!("not a kind of file that can be added: only images, and {} for the agent", uploads::KINDS)));
    }
    let client = match open_client(app, state).await {
        Ok(client) => client,
        Err(e) if e.kind == "not_connected" => return Err(Error::new("not_connected", NO_POD_FOR_FILES)),
        Err(e) => return Err(e),
    };
    let upload = client.upload(name, bytes).await?;
    Ok(attachments::Attachment { path: format!("{}{}", uploads::SCHEME, upload.id), markdown: upload.markdown() })
}

/// Shows the native file picker and adds the chosen files as `add_files`
/// does. Nothing chosen (cancelled) gives an empty result.
#[cfg(desktop)]
#[tauri::command]
pub async fn pick_files(app: AppHandle, state: State<'_, AppState>, date: String) -> Result<attachments::Added> {
    use tauri_plugin_dialog::DialogExt;
    state.journal()?;
    todayd_core::journal::parse_date(&date)?;
    let dialog = app.dialog().file().set_title("Add images or files");
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_files()).await.map_err(|e| Error::new("io", e.to_string()))?;
    let Some(picked) = picked else {
        return Ok(attachments::Added::default());
    };
    let paths = picked.into_iter().map(|file| file.into_path().map_err(|e| Error::new("invalid", e.to_string()))).collect::<Result<Vec<_>>>()?;
    add_files(app, state, date, paths).await
}

/// A phone picks through the page's file input (`add_file_data`).
#[cfg(mobile)]
#[tauri::command]
pub async fn pick_files(date: String) -> Result<attachments::Added> {
    let _ = date;
    Ok(attachments::Added::default())
}

/// Keeps one file sent from the page (Android's picker gives the page a
/// file and no path), as base64: an image in the journal, anything else
/// on the pod.
#[tauri::command]
pub async fn add_file_data(app: AppHandle, state: State<'_, AppState>, date: String, name: String, data: String) -> Result<attachments::Attachment> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| Error::new("invalid", format!("Bad file data: {e}")))?;
    match state.journal()?.add_named_image(&date, &name, &bytes) {
        Err(e) if e.kind == "not_image" => upload(&app, &state, &name, bytes).await,
        other => other,
    }
}

/// The ids of the files for the agent the open journal's pod keeps: a
/// chip whose id isn't among them says its file is gone.
#[tauri::command]
pub async fn upload_ids(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<String>> {
    Ok(open_client(&app, &state).await?.uploads().await?.into_iter().map(|upload| upload.id).collect())
}

/// Deletes a file for the agent on the pod.
#[tauri::command]
pub async fn remove_upload(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<()> {
    open_client(&app, &state).await?.delete_upload(&id).await
}

#[cfg(test)]
mod tests {
    use super::{OFFLINE_AFTER, Reach, SLEEP_LOOK, arrange_in, copy_name, host, leftovers_in, missing_before_copy, numbered, pod_folder_name};
    use todayd_core::sync::state::{Held, Summary};
    use todayd_core::sync::live::Link;

    /// Settings' Day reads and sets the rules of a journal this device
    /// knows by its folder, and of no other folder.
    #[test]
    fn a_journals_rules_are_reached_by_its_folder_only_if_it_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("Garden log");
        std::fs::create_dir_all(&journal).unwrap();
        todayd_core::registry::opened(dir.path(), &journal).unwrap();
        let path = journal.to_str().unwrap();
        let root = super::known_root(dir.path(), path).unwrap();
        todayd_core::settings::set(&root, "day_start", 4.into()).unwrap();
        assert_eq!(todayd_core::settings::read(&root).day_start, 4);
        let other = dir.path().join("Not a journal");
        std::fs::create_dir_all(&other).unwrap();
        assert!(super::known_root(dir.path(), other.to_str().unwrap()).is_err());
    }

    /// A look at the clock that took far longer than its wait was a sleep;
    /// one held up a little by a busy computer wasn't.
    #[test]
    fn a_wait_that_took_much_longer_by_the_clock_was_a_sleep() {
        let secs = std::time::Duration::from_secs;
        assert!(!super::slept(SLEEP_LOOK) && !super::slept(SLEEP_LOOK + secs(3)));
        assert!(super::slept(SLEEP_LOOK + secs(10)) && super::slept(secs(8 * 3600)));
    }

    /// A report says the build, the device, the pod and where the sync
    /// stands, and nothing of the journal: not a failed sync's words, which
    /// can name a file, nor the files a sync moved.
    #[test]
    fn a_report_says_where_things_stand_and_nothing_of_the_journal() {
        use super::{PodStatus, Report};
        let status = |connected: bool, online: bool, why: Option<&'static str>, last: Option<Summary>| PodStatus {
            connected,
            address: "https://maple-harbor.todayd.app".into(),
            name: "maple-harbor".into(),
            device: "laptop".into(),
            insecure: false,
            private: true,
            live: connected,
            online,
            full: why == Some("full"),
            why,
            last,
            reached: connected.then(|| "2026-11-30 08:29".to_owned()),
            secrets_replaced: Vec::new(),
            refused: false,
            moved_to: None,
        };
        let images = ["867717db0a1b2c3d4e5f60718293a4b5".to_owned(), "00".repeat(48)];
        let failed = Summary { time: "2026-11-30 08:31".into(), error: Some("notes/Health.md couldn't be sent".into()), sent: vec!["2026-11-30.md".into()], ..Summary::default() };
        let full = status(true, false, Some("full"), Some(failed));
        let report = |pod: Option<&str>, status: Option<&PodStatus>| Report { version: "0.1.0", device: "laptop", now: "2026-11-30 08:32 +00:00", pod, images: &images, status, session: None }.text();
        let text = report(Some("maple-harbor"), Some(&full));
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("Todayd 0.1.0 ("), "{text}");
        assert_eq!(lines[1..5], ["Device: laptop", "Time: 2026-11-30 08:32 +00:00", "Pod: maple-harbor", "Newest image trusted: 867717db0a1b2c3d (of 2)"]);
        assert_eq!(lines[5], "Open journal: on the pod, out of reach (full), last reached 2026-11-30 08:29, last sync 2026-11-30 08:31 failed");
        assert!(!text.contains("Health") && !text.contains(".md"), "{text}");
        let fine = status(true, true, None, None);
        assert!(report(Some("maple-harbor"), Some(&fine)).ends_with("Open journal: on the pod, in reach, last reached 2026-11-30 08:29"));
        let local = status(false, false, None, None);
        assert!(report(None, Some(&local)).ends_with("Pod: none\nNewest image trusted: 867717db0a1b2c3d (of 2)\nOpen journal: on this device only"));
        assert!(report(None, None).ends_with("Open journal: none"));
        let with = Report { version: "0.1.0", device: "laptop", now: "", pod: None, images: &images, status: None, session: Some("Sandboxes this run: 2 opened, the last asked for 40 s ago; keyring 1; app up 900 s") }.text();
        assert!(with.ends_with("Open journal: none\nSandboxes this run: 2 opened, the last asked for 40 s ago; keyring 1; app up 900 s"));
    }

    /// A burst of words that the network changed is one change: acted on
    /// once, after the last of them.
    #[tokio::test]
    async fn a_burst_of_network_changes_settles_once() {
        use std::{sync::Arc, time::{Duration, Instant}};
        let said = Arc::new(tokio::sync::Notify::new());
        let teller = said.clone();
        let begun = Instant::now();
        tokio::spawn(async move {
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_millis(60)).await;
                teller.notify_one();
            }
        });
        super::settled(&said, Duration::from_millis(200)).await;
        // After the last word at about 240 ms, and its quiet: not at the first quiet of 200 ms.
        assert!(begun.elapsed() >= Duration::from_millis(400), "{:?}", begun.elapsed());
        // And nothing is left to act on a second time.
        assert!(tokio::time::timeout(Duration::from_millis(100), said.notified()).await.is_err());
    }

    /// `since` as if it were `ago` back.
    fn aged(reach: &mut Reach, ago: std::time::Duration) {
        reach.since = std::time::Instant::now() - ago;
    }

    #[test]
    fn a_copy_waits_for_every_photo_and_says_why_when_one_is_missing() {
        let held = |path: &str| Held { path: path.into(), reason: "Could not write it".into() };
        assert_eq!(missing_before_copy(&Summary::default()), None, "everything here");
        let other = Summary { held: vec![held("2026-11-20.md")], ..Summary::default() };
        assert_eq!(missing_before_copy(&other), None, "a day of mine held is still here to copy");
        let one = Summary { held: vec![held("attachments/2026-10-16/a.png")], ..Summary::default() };
        assert!(missing_before_copy(&one).unwrap().contains("1 photo"));
        let two = Summary { later: 1, held: vec![held("attachments/2026-10-16/a.png")], ..Summary::default() };
        assert!(missing_before_copy(&two).unwrap().contains("2 photos"));
        let offline = Summary { error: Some("The pod can't be reached".into()), ..Summary::default() };
        let why = missing_before_copy(&offline).unwrap();
        assert!(why.starts_with("Nothing was copied") && why.contains("can't be reached"), "{why}");
    }

    #[test]
    fn a_pod_starting_or_just_lost_is_not_offline_until_it_has_been_for_a_while() {
        // A loop just started: the private pod is booting.
        let mut reach = Reach::new();
        assert!(reach.online());
        assert!(!reach.take(Link::Down), "a failed first try keeps the clock from the start");
        assert!(reach.online());
        aged(&mut reach, OFFLINE_AFTER);
        assert!(!reach.online(), "out of reach for OFFLINE_AFTER");
        assert!(!reach.take(Link::Down), "another failed try doesn't restart the clock");
        assert!(!reach.online());

        // Reached, then lost: the clock starts at the loss.
        reach.take(Link::Up);
        assert!(reach.online());
        let seq = reach.seq;
        assert!(reach.take(Link::Down));
        assert!(reach.seq > seq, "a word due later is for this loss only");
        assert!(reach.online());
        aged(&mut reach, OFFLINE_AFTER);
        assert!(!reach.online());
    }

    #[test]
    fn a_pod_asleep_is_not_offline_until_it_stays_out_of_reach_after_i_come_back() {
        let mut reach = Reach::new();
        reach.take(Link::Up);
        assert!(!reach.take(Link::Asleep));
        aged(&mut reach, OFFLINE_AFTER * 100);
        assert!(reach.online(), "asleep for hours: expected, nothing said");
        assert!(!reach.take(Link::Asleep));
        assert!(reach.online());

        // I am back (`pod_present`): it has OFFLINE_AFTER from now.
        reach.again();
        assert!(reach.online());
        aged(&mut reach, OFFLINE_AFTER);
        assert!(!reach.online(), "still not reached a while after I came back");

        // A pod asleep whose host can't be reached is lost from then.
        let mut reach = Reach::new();
        reach.take(Link::Asleep);
        aged(&mut reach, OFFLINE_AFTER * 100);
        assert!(reach.take(Link::Down));
        assert!(reach.online());
    }

    #[test]
    fn no_room_for_the_pod_is_said_as_that_once_it_has_lasted_and_not_as_offline() {
        // A loop just started, and every slot taken: nothing said at first, as for a pod booting.
        let mut reach = Reach::new();
        assert!(!reach.take(Link::Full));
        assert!(reach.online() && !reach.waits_for_room());
        aged(&mut reach, OFFLINE_AFTER);
        assert!(!reach.online() && reach.waits_for_room());
        // The next try can't reach the control plane at all: offline, in those words.
        assert!(!reach.take(Link::Down));
        assert!(!reach.online() && !reach.waits_for_room());
        // Room again.
        reach.take(Link::Up);
        assert!(reach.online() && !reach.waits_for_room());
        // Lost, and no room when asked for again: the clock from the loss.
        assert!(reach.take(Link::Full));
        assert!(reach.online() && !reach.waits_for_room());
        aged(&mut reach, OFFLINE_AFTER);
        assert!(reach.waits_for_room());
        // Asleep is asleep, whatever was said before.
        reach.take(Link::Asleep);
        assert!(reach.online() && !reach.waits_for_room());
        // A password to type, an account suspended, a sandbox not trusted: each said as itself once it has lasted.
        for (said, why) in [(Link::Password, "password"), (Link::Suspended, "suspended"), (Link::Untrusted, "untrusted")] {
            let mut reach = Reach::new();
            assert!(!reach.take(said));
            assert_eq!(reach.why(), None, "nothing said at first");
            aged(&mut reach, OFFLINE_AFTER);
            assert_eq!(reach.why(), Some(why));
            reach.take(Link::Down);
            assert_eq!(reach.why(), None, "then only offline");
        }
    }

    #[test]
    fn folders_no_journal_uses_are_found_and_the_journals_own_never() {
        let journals = tempfile::TempDir::new().unwrap();
        // The real path: a Mac's temporary folder is under `/var`, a link to `/private/var`.
        let home = &journals.path().canonicalize().unwrap();
        let made = |p: &str| {
            std::fs::create_dir_all(home.join(p)).unwrap();
            home.join(p)
        };
        let mine = made("test/My Journal");
        let kept = made("local/Notes");
        made("local/Removed");
        made("My Journal (not on the pod)/daily");
        made("todayd-pod/Old");
        made("todayd-pod/Old/attachments");
        made("test/Unticked before");
        let known = [mine, kept];
        let found: Vec<String> = leftovers_in(home, &known, Some("test")).into_iter().map(|f| f.strip_prefix(home).unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(found, ["My Journal (not on the pod)", "local/Removed", "test/Unticked before", "todayd-pod"]);
        // Nothing left over: `local/` and the pod's folder, empty, aren't counted.
        let empty = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(empty.path().join("local")).unwrap();
        std::fs::create_dir_all(empty.path().join("test")).unwrap();
        assert!(leftovers_in(empty.path(), &[], Some("test")).is_empty());
    }

    #[test]
    fn a_journal_named_under_another_spelling_of_its_path_isnt_left_over() {
        // Android: the app's storage is /data/user/0/… and /data/data/….
        let real = tempfile::TempDir::new().unwrap();
        let journals = real.path().join("Journals");
        std::fs::create_dir_all(journals.join("test/My Journal")).unwrap();
        let link = tempfile::TempDir::new().unwrap();
        let other = link.path().join("app");
        std::os::unix::fs::symlink(real.path(), &other).unwrap();
        // Listed by its real path, walked from the link, and the other way.
        let listed = [std::fs::canonicalize(journals.join("test/My Journal")).unwrap()];
        assert!(leftovers_in(&other.join("Journals"), &listed, Some("test")).is_empty());
        assert!(leftovers_in(&journals, &[other.join("Journals/test/My Journal")], Some("test")).is_empty());
    }

    #[test]
    fn a_copy_is_named_with_copy_after_and_a_number_when_taken() {
        let taken = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(copy_name("My Journal", &taken(&["My Journal"])), "My Journal - copy");
        assert_eq!(copy_name("My Journal", &taken(&["My Journal", "my journal - COPY"])), "My Journal - copy 2");
        assert_eq!(copy_name(&"x".repeat(60), &[]).chars().count(), 60);
    }
    use todayd_core::{registry, settings, sync::{pods, state}};

    #[test]
    fn journals_right_in_the_journals_folder_move_into_local_or_their_pods_once() {
        let (config, journals, elsewhere) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let (dir, home) = (config.path(), journals.path());
        let journal = |at: std::path::PathBuf, id: &str| {
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("2026-11-20.md"), "a day").unwrap();
            settings::set_identity(&at, &settings::Identity { id: id.into(), name: "J".into() }).unwrap();
            registry::opened(dir, &at).unwrap();
            at
        };
        let mine = journal(home.join("My Journal"), "j_1111111111111111");
        let trial = journal(home.join("Private Trial"), "j_2222222222222222");
        let notes = journal(elsewhere.path().join("notes"), "j_3333333333333333");
        let pod = pods::add(dir, "https://todayd-pod.tail0a1b2c.ts.net", "desk", "tdp_1").unwrap();
        let on = state::State { pod: pod.id.clone(), journal: mine.to_string_lossy().into_owned(), ..state::State::default() };
        state::save(dir, "j_1111111111111111", &on).unwrap();

        let moved = arrange_in(dir, home);
        assert_eq!(moved, [(mine.clone(), home.join("todayd-pod/My Journal")), (trial.clone(), home.join("local/Private Trial"))]);
        assert_eq!(std::fs::read_to_string(home.join("todayd-pod/My Journal/2026-11-20.md")).unwrap(), "a day");
        let listed: Vec<String> = registry::list(dir).into_iter().map(|k| k.path).collect();
        let at = |p: std::path::PathBuf| p.to_string_lossy().into_owned();
        assert_eq!(listed, [at(home.join("todayd-pod/My Journal")), at(home.join("local/Private Trial")), at(notes.clone())]);
        // Still on the pod where it is now.
        assert!(super::link(dir, &home.join("todayd-pod/My Journal")).is_some());
        // Run again, nothing moves.
        assert!(arrange_in(dir, home).is_empty());
    }

    #[test]
    fn a_pods_folder_is_named_by_the_first_part_of_its_host_and_never_local() {
        let dir = tempfile::TempDir::new().unwrap();
        assert_eq!(pod_folder_name(dir.path(), "https://todayd-pod.tail0a1b2c.ts.net"), "todayd-pod");
        assert_eq!(pod_folder_name(dir.path(), "http://10.0.0.2:7531"), "10.0.0.2");
        assert_eq!(pod_folder_name(dir.path(), "https://local.example.net"), "local-pod");
    }

    #[test]
    fn a_pod_is_called_by_its_host() {
        assert_eq!(host("https://todayd-pod.tail0a1b2c.ts.net"), "todayd-pod.tail0a1b2c.ts.net");
        assert_eq!(host("http://10.0.0.2:7531/"), "10.0.0.2");
    }

    #[test]
    fn a_name_the_pod_has_takes_a_number() {
        assert_eq!(numbered("My Journal", 2), "My Journal 2");
        assert_eq!(numbered("Week 2", 3), "Week 2 3");
        assert_eq!(numbered(&"x".repeat(60), 12).chars().count(), 60);
    }

    /// A journal with a template of one plain section, and a runner for it.
    fn new_day() -> (tempfile::TempDir, super::Journal, super::Runner) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".todayd/templates")).unwrap();
        std::fs::write(dir.path().join(".todayd/templates/plain.md"), "<!-- section plan color=blue -->\n## Plan\n").unwrap();
        todayd_core::settings::set(dir.path(), "template", "plain".into()).unwrap();
        let journal = super::Journal::open(dir.path()).unwrap();
        let runner = super::Runner::new(std::sync::Arc::new(|_| {}), std::sync::Arc::new(|_, _| None), Default::default(), todayd_core::tools::Context::new(None));
        (dir, journal, runner)
    }
    const NEW_DAY: &str = "2026-03-10";
    const MINE: &str = "<!-- entry 07:10 -->\nWatered the beans\n";

    /// The pod made it: brought here as it is, and nothing made here.
    #[tokio::test(start_paused = true)]
    async fn a_new_day_the_pod_makes_is_the_pods() {
        let (dir, journal, runner) = new_day();
        let file = dir.path().join(format!("{NEW_DAY}.md"));
        let theirs = "<!-- section plan color=blue -->\n## Plan\n<!-- entry 06:30 -->\nFrom the desk\n";
        super::make_day(&runner, &journal, NEW_DAY, async { true }, async { std::fs::write(&file, theirs).unwrap() }).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    }

    /// No answer in a few seconds, or a refusal: made here, round what I
    /// wrote on the empty page meanwhile (2026-12-27).
    #[tokio::test(start_paused = true)]
    async fn a_new_day_the_pod_doesnt_make_is_made_here_round_what_i_wrote() {
        let late = async {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            true
        };
        let (dir, journal, runner) = new_day();
        let file = dir.path().join(format!("{NEW_DAY}.md"));
        std::fs::write(&file, MINE).unwrap();
        let began = tokio::time::Instant::now();
        super::make_day(&runner, &journal, NEW_DAY, late, async { panic!("nothing to bring") }).await.unwrap();
        assert!(began.elapsed() < std::time::Duration::from_secs(6), "{:?}", began.elapsed());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("## Plan\n") && text.ends_with(MINE), "{text}");

        let (dir, journal, runner) = new_day();
        super::make_day(&runner, &journal, NEW_DAY, async { false }, async { panic!("nothing to bring") }).await.unwrap();
        assert!(std::fs::read_to_string(dir.path().join(format!("{NEW_DAY}.md"))).unwrap().contains("## Plan\n"));
    }
}
