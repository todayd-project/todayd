//! On a private pod's host: sessions (docs/areas/private-pod.md, "A
//! session, as built"), and the host's part of the control plane
//! (docs/epics/beta-path.md, PATH-3). Like the rest of the host it is the
//! operator's: it decides when a sandbox runs and sees who asks and when,
//! and never a key or a journal.
//!
//! `POST /session` with `{"pod": "<name>", "start": true}`: starts the
//! pod's sandbox if none runs, and answers with which start of it this is
//! (`boot`), the bucket, and, when `credentials` is on, the host's role's
//! short-lived credentials for it, which the device hands to the sandbox
//! once it has checked it. With `"start": false` (what an app does by
//! itself) only a running sandbox is had, and none is `409` with the kind
//! `asleep`. With no room (as many sandboxes running or starting as the
//! host holds: `Host::slots`), `409` with the kind `busy`. Sandboxes of
//! different pods start side by side; a pod's own start and end are one at
//! a time.
//!
//! `"wake": true` says a device asks for a job due, with nobody at it
//! (docs/epics/app-driven-jobs.md, WAKE-1): it starts a sandbox like any
//! other ask, and is logged as a wake.
//!
//! The pod says whether it is in use (docs/areas/private-pod.md, "A
//! session's end"): every 15 s this asks each running sandbox's plain port
//! (`GET /activity`), all of them at once, and stops one idle for `quiet` with no work, one only
//! wakes used (`wake` in its answer) idle for `wake_quiet`, or one that has
//! claimed work for `working` with nothing from its owner, by `POST /stop`
//! with those numbers. The pod refuses a stop they no longer hold for; one
//! it takes, it ends by itself, its files written, within 30 s, or is
//! killed then. One that hasn't answered for a minute is killed. A
//! sandbox's end is the end of the key and of every plain text with it.
//!
//! For the control plane (PATH-3): `GET /room` (how many sandboxes this
//! host may run and which it runs), `POST /stop/<pod>` (a suspended
//! account's sandbox ended, as the watch ends one), and `POST
//! /delete/<pod>` (a deleted account's pod removed from the host, its
//! sandbox ended first; answered with the bucket, which the control plane
//! empties of the pod's prefix: docs/epics/beta-accounts.md, ACCT-7). For its numbers
//! (docs/epics/beta-console.md, CON-1): `/room` also says the host's pool
//! and image, and of each sandbox what the watch last saw, nothing more
//! asked of it; `GET /ended?after=<n>` the last 500 ends, each numbered
//! and with why it ended (`Why`), and a random value made at the
//! service's start (`run`), since the list is memory and begins again
//! with it. Times, sizes and counts only: never who asked.
//!
//! `GET /runs/<pod>`, for the front's router (docs/epics/done/beta-public-door.md,
//! DOOR-4) and the control plane: `204` if this host runs the pod's sandbox
//! now, `404` otherwise, the same for a pod that doesn't exist here and one
//! asleep.
//!
//! `GET /known/<pod>`, for development only: the images `sandbox push`
//! last vouched for (`known.json` in the pod's folder), which a device on
//! the tailnet takes without a code scanned again (core/src/attest/session.rs,
//! `known_by_host`). To drop before anyone else's pod.
//!
//! With `control` naming the control plane's addresses, asks from anyone
//! else are refused; without it anyone is taken, as on the tailnet, and
//! whoever reaches the port gets the credentials, so it listens on a
//! private network only.

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, Path as Named, Query, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{process::Command, sync::Mutex};

const METADATA: &str = "http://169.254.169.254/latest";
const WATCH_EVERY: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(15) };
/// A pod that took a stop has this long to end by itself.
const STOP_WAIT: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(30) };
/// A pod that hasn't answered `/activity` for this long is killed.
const SILENT_FOR: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(60) };
/// The ends kept for the control plane, the newest.
const ENDS_KEPT: usize = 500;

/// What the service is set to, from the environment (`Settings::from`),
/// each with its default (docs/epics/beta-path.md, PATH-3, "say if any
/// should change").
#[derive(Clone, Debug)]
pub struct Settings {
    /// `TODAYD_STORE_BUCKET` and `TODAYD_STORE_REGION`: no default.
    pub bucket: String,
    pub region: String,
    /// `TODAYD_SESSION_QUIET` (600 s): idle this long with no work, ended.
    pub quiet: Duration,
    /// `TODAYD_SESSION_WAKE_QUIET` (60 s): a session only wakes used ends
    /// this long after its work.
    pub wake_quiet: Duration,
    /// `TODAYD_SESSION_WORKING` (1800 s): working this long with nothing
    /// from its owner, ended.
    pub working: Duration,
    /// `TODAYD_SESSION_CONTROL`: the control plane's addresses, separated
    /// by commas; asks from anywhere else are refused. None by default:
    /// anyone, as on the tailnet.
    pub control: Vec<IpAddr>,
    /// `TODAYD_SESSION_CREDENTIALS` (`on` without `TODAYD_SESSION_CONTROL`,
    /// `off` with it): whether a session's answer carries the host's role's
    /// credentials. Behind the control plane it gives credentials for the
    /// account's prefix alone.
    pub credentials: bool,
    /// `TODAYD_SESSION_SLOTS`: the most sandboxes this host runs at once.
    /// Not set, it is as many as the host's pool holds (`Sandboxes::holds`,
    /// so a larger pool is more of them with nothing changed here); set,
    /// it is that many and never more than the pool holds.
    pub slots: Option<usize>,
}

impl Settings {
    pub fn from(env: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let (Some(bucket), Some(region)) = (env("TODAYD_STORE_BUCKET"), env("TODAYD_STORE_REGION")) else {
            return Err("set TODAYD_STORE_BUCKET and TODAYD_STORE_REGION".into());
        };
        let number = |name: &str, default: u64| -> Result<u64, String> { env(name).map_or(Ok(default), |value| value.trim().parse().map_err(|_| format!("{name}: not a number: {value}"))) };
        let control = env("TODAYD_SESSION_CONTROL")
            .map(|list| list.split(',').map(str::trim).filter(|a| !a.is_empty()).map(|a| a.parse::<IpAddr>().map(|a| a.to_canonical()).map_err(|_| format!("TODAYD_SESSION_CONTROL: not an address: {a}"))).collect::<Result<Vec<_>, _>>())
            .transpose()?
            .unwrap_or_default();
        let credentials = match env("TODAYD_SESSION_CREDENTIALS").as_deref() {
            None => control.is_empty(),
            Some("on") => true,
            Some("off") => false,
            Some(other) => return Err(format!("TODAYD_SESSION_CREDENTIALS: on or off, not {other}")),
        };
        let slots = env("TODAYD_SESSION_SLOTS").map(|_| number("TODAYD_SESSION_SLOTS", 0)).transpose()?.map(|slots| slots as usize);
        if slots == Some(0) {
            return Err("TODAYD_SESSION_SLOTS: at least 1".into());
        }
        Ok(Self {
            bucket,
            region,
            quiet: Duration::from_secs(number("TODAYD_SESSION_QUIET", 600)?),
            wake_quiet: Duration::from_secs(number("TODAYD_SESSION_WAKE_QUIET", 60)?),
            working: Duration::from_secs(number("TODAYD_SESSION_WORKING", 1800)?),
            control,
            credentials,
            slots,
        })
    }
}

/// A sandbox's start, state and end: `nitro-pod` and `systemctl` on a host
/// (`NitroPods`), a stand-in in the tests.
#[async_trait::async_trait]
pub trait Sandboxes: Send + Sync {
    /// Whether `pod` is a pod of this host that is a sandbox.
    fn exists(&self, pod: &str) -> bool;
    /// Whether a pod that isn't here is made at its first session (an
    /// account's pod, made with nothing typed on the host).
    fn makes(&self) -> bool;
    /// The pods here that are sandboxes, running or not.
    fn list(&self) -> Vec<String>;
    /// Those whose sandboxes are up now: asked at every start and every
    /// look of the watch, so in one go where the host can.
    async fn actives(&self) -> Vec<String> {
        let mut up = Vec::new();
        for pod in self.list() {
            if self.active(&pod).await {
                up.push(pod);
            }
        }
        up
    }
    /// How many of its sandboxes the host's memory holds at once; none if
    /// it can't be told.
    fn holds(&self) -> Option<usize> {
        None
    }
    /// The host's pool for sandboxes, in MiB; none if it can't be told.
    fn pool_mib(&self) -> Option<u64> {
        None
    }
    /// The image an account's new pod is made with.
    fn image(&self) -> Option<String> {
        None
    }
    /// Starts its sandbox, making the pod first if it isn't here.
    async fn start(&self, pod: &str) -> Result<(), String>;
    /// Ends it, and keeps it from being started again by itself.
    async fn stop(&self, pod: &str) -> Result<(), String>;
    /// Removes the pod from this host, its sandbox ended first: its folder,
    /// its settings and its address's number (a deleted account).
    async fn delete(&self, pod: &str) -> Result<(), String>;
    /// Whether its sandbox is up or coming up.
    async fn active(&self, pod: &str) -> bool;
    /// Whether its sandbox still runs (it may have ended by itself).
    async fn running(&self, pod: &str) -> bool;
    /// What names this start of it: another start, another id.
    async fn boot(&self, pod: &str) -> Option<String>;
    /// The pod's plain port, `http://<address>:<port>`, which only the host
    /// reaches; none for a pod whose sandbox never started here.
    fn plain(&self, pod: &str) -> Option<String>;
}

/// What a sandbox takes of the pool over its own memory, in MiB: 2, and 16
/// for each of its two devices (the disk, the network). Measured on
/// The first host, 2026-11-26: 1058 MiB of the pool for a sandbox of 1024.
const SANDBOX_OVER_MIB: u64 = 34;
/// What the pool has in use with no sandbox running (the same day).
const POOL_BASE_MIB: u64 = 4;
/// Slots over those a parent has to start with come by this many, each
/// such step for this much of the pool (docs/areas/private-pod.md, "What it
/// rests on").
const SLOTS_STEP: u64 = 8;
const SLOTS_STEP_MIB: u64 = 128;

/// How many sandboxes of `memory_mib` a pool of `pool_mib` holds at once,
/// on a parent with `slots_now` slots that can have `slots_most`.
pub fn held(pool_mib: u64, slots_now: u64, slots_most: u64, memory_mib: u64) -> usize {
    let needs = |n: u64| n * (memory_mib + SANDBOX_OVER_MIB) + POOL_BASE_MIB + n.saturating_sub(slots_now).div_ceil(SLOTS_STEP) * SLOTS_STEP_MIB;
    (0..=slots_most.max(slots_now)).rev().find(|n| needs(*n) <= pool_mib).unwrap_or(0) as usize
}

/// The host's sandboxes, by `nitro-pod` and `systemctl`.
pub struct NitroPods {
    pub pods: PathBuf,
    /// `TODAYD_SESSION_IMAGE`: the image an account's new pod is made
    /// with; none, and only pods made by hand are served, as before.
    pub image: Option<String>,
    /// `TODAYD_SESSION_MEMORY` (1024): its memory in MiB.
    pub memory: u64,
    /// Where the parent says what it has for sandboxes
    /// (`/sys/class/misc/nitro_enclaves`).
    pub parent: PathBuf,
}

impl NitroPods {
    pub fn from(env: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let memory = env("TODAYD_SESSION_MEMORY").map_or(Ok(1024), |m| m.trim().parse().map_err(|_| format!("TODAYD_SESSION_MEMORY: not a number: {m}")))?;
        Ok(Self { pods: PathBuf::from("/var/lib/todayd-nitro/pods"), image: env("TODAYD_SESSION_IMAGE"), memory, parent: PathBuf::from("/sys/class/misc/nitro_enclaves") })
    }

    async fn systemctl(&self, args: &[&str], pod: &str) -> Option<std::process::Output> {
        Command::new("systemctl").args(args).arg(format!("todayd-nitro@{pod}")).output().await.ok()
    }

    /// A number the parent says of what it has for sandboxes.
    fn parent_number(&self, file: &str) -> Option<u64> {
        std::fs::read_to_string(self.parent.join(file)).ok()?.trim().parse().ok()
    }

    async fn nitro_pod(args: &[&str]) -> Result<(), String> {
        let output = Command::new("/usr/local/bin/nitro-pod").args(args).output().await.map_err(|e| format!("nitro-pod: {e}"))?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()) }
    }
}

#[async_trait::async_trait]
impl Sandboxes for NitroPods {
    fn exists(&self, pod: &str) -> bool {
        // A sandbox's pod has its memory's size among its settings (`nitro-pod create`).
        is_name(pod) && self.pods.join(pod).join("memory").is_file()
    }

    fn makes(&self) -> bool {
        self.image.is_some()
    }

    fn list(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.pods) else {
            return Vec::new();
        };
        entries.filter_map(|e| e.ok()).filter(|e| e.path().join("memory").is_file()).filter_map(|e| e.file_name().into_string().ok()).filter(|pod| is_name(pod)).collect()
    }

    async fn actives(&self) -> Vec<String> {
        // One call for all of them: `todayd-nitro@<pod>.service loaded active running …` a line.
        // One coming up counts: it has its memory, or is about to.
        let listed = Command::new("systemctl").args(["list-units", "--type=service", "--state=active,activating", "--no-legend", "--plain", "todayd-nitro@*"]).output().await;
        let Ok(listed) = listed else { return Vec::new() };
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .filter_map(|line| line.split_whitespace().next()?.strip_prefix("todayd-nitro@")?.strip_suffix(".service").map(str::to_owned))
            .filter(|pod| self.exists(pod))
            .collect()
    }

    fn holds(&self) -> Option<usize> {
        Some(held(self.pool_mib()?, self.parent_number("pcie_slots")?, self.parent_number("pcie_slots_total")?, self.memory))
    }

    fn pool_mib(&self) -> Option<u64> {
        Some(self.parent_number("mem_pool/total")? / (1024 * 1024))
    }

    fn image(&self) -> Option<String> {
        self.image.clone()
    }

    async fn start(&self, pod: &str) -> Result<(), String> {
        if self.exists(pod) {
            return Self::nitro_pod(&["start", pod]).await;
        }
        let image = self.image.as_deref().ok_or("no such pod here")?;
        // `create` makes it and starts it.
        Self::nitro_pod(&["create", pod, image, "--memory", &self.memory.to_string()]).await
    }

    async fn stop(&self, pod: &str) -> Result<(), String> {
        Self::nitro_pod(&["stop", pod]).await
    }

    async fn delete(&self, pod: &str) -> Result<(), String> {
        Self::nitro_pod(&["destroy", pod, "--yes"]).await
    }

    async fn active(&self, pod: &str) -> bool {
        self.systemctl(&["is-active", "--quiet"], pod).await.is_some_and(|output| output.status.success())
    }

    async fn running(&self, pod: &str) -> bool {
        self.systemctl(&["show", "-p", "SubState", "--value"], pod).await.is_some_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "running")
    }

    async fn boot(&self, pod: &str) -> Option<String> {
        // systemd gives each start of the unit a new id, also when a sandbox
        // that ended by itself is started again.
        let output = self.systemctl(&["show", "-p", "InvocationID", "--value"], pod).await?;
        let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!id.is_empty() && self.active(pod).await).then_some(id)
    }

    fn plain(&self, pod: &str) -> Option<String> {
        // Each sandbox has an address of its own on this host, written by
        // `nitro-pod` as it starts (its `_up`; SLOT-1): every guest's own
        // address is the same, inside a network namespace.
        let address = std::fs::read_to_string(self.pods.join(pod).join("address")).ok()?;
        let address: std::net::Ipv4Addr = address.trim().parse().ok()?;
        Some(format!("http://{address}:7531"))
    }
}

pub struct Host {
    settings: Settings,
    /// The most sandboxes at once: the setting, or what the pool holds.
    slots: usize,
    sandboxes: Box<dyn Sandboxes>,
    /// A lock for each pod, held across its start, so two devices arriving
    /// together start one sandbox, and across its end, so none is had
    /// while it ends. Other pods aren't held up by it.
    pods: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// The pods being started now, which have their slots already. Held
    /// while the running ones are counted, and to take a pod out once its
    /// sandbox is up: so a pod is always in one count or the other.
    starting: Mutex<HashSet<String>>,
    /// What is known of each running pod. Taken before `ends` where both
    /// are: an end is kept as its pod leaves this, so `/room` asked before
    /// `/ended` never misses a sandbox that is in neither.
    watched: Mutex<HashMap<String, Watched>>,
    /// The last ends, for the control plane.
    ends: Mutex<Ends>,
    http: reqwest::Client,
}

struct Watched {
    /// When this was made: one made after the watch's look at what runs
    /// isn't taken for gone by it.
    made: Instant,
    /// Since when it hasn't answered `/activity`.
    silent_since: Option<Instant>,
    /// It is ending: a session waits for that.
    ending: bool,
    /// Since when it runs, as far as this service knows: its start, or the
    /// first time it was watched; and the same as the wall's time.
    since: Option<Instant>,
    since_wall: Option<u64>,
    /// Whose asks it ran for: a wake's, until the pod says its owner's came.
    by: Option<By>,
    /// How long its start took, when this service started it.
    start_ms: Option<u64>,
    /// What it said last: how long idle, and whether at work.
    idle_s: Option<u64>,
    working: Option<bool>,
    /// Its memory as it said it last, and the least it said it had
    /// available, with what it had in all.
    memory: Option<Memory>,
    low: Option<Memory>,
    /// The low last logged: a new one is logged once it is `LOW_STEP_MB`
    /// under it.
    logged_low: Option<u64>,
}

impl Default for Watched {
    fn default() -> Self {
        Self { made: Instant::now(), silent_since: None, ending: false, since: None, since_wall: None, by: None, start_ms: None, idle_s: None, working: None, memory: None, low: None, logged_low: None }
    }
}

impl Watched {
    /// From now, if not known before.
    fn seen_from_now(&mut self) {
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.since_wall = Some(wall_now());
        }
    }

    /// Its end, as the control plane is told it.
    fn end(&self, pod: &str, why: Why) -> End {
        End { n: 0, pod: pod.to_owned(), started: self.since_wall, ended: wall_now(), by: self.by.unwrap_or(By::Owner), start_ms: self.start_ms, low_mb: self.low.map(|low| low.available_mb), total_mb: self.low.map(|low| low.total_mb), why }
    }
}

/// Whose asks a sandbox ran for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Owner,
    /// Only wakes, for jobs due with nobody at a device.
    Wake,
}

/// Why a sandbox ended (docs/epics/beta-console.md, CON-1, the table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Nothing asked of it for `quiet`.
    Idle,
    /// Only wakes used it, and they were done.
    Woken,
    /// It claimed work for `working` with nothing from its owner.
    Working,
    /// The control plane's word.
    Stopped,
    /// It didn't answer for `SILENT_FOR`, and was killed.
    Silent,
    /// It took a stop and hadn't ended in `STOP_WAIT`: killed.
    Late,
    /// Its start failed.
    Failed,
    /// It was no longer running, and nobody had asked it to end.
    Gone,
}

/// A sandbox's end, as `GET /ended` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// Its number in this run of the service, from 1.
    pub n: u64,
    pub pod: String,
    /// Seconds since 1970: since when it ran as far as the service knows,
    /// and when it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<u64>,
    pub ended: u64,
    pub by: By,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    /// The least memory it said it had available, and what it had in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_mb: Option<u64>,
    pub why: Why,
}

/// What `GET /ended` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// Made at the service's start: another value is another list.
    pub run: String,
    pub ended: Vec<End>,
}

/// The last ends, numbered.
struct Ends {
    run: String,
    last: u64,
    list: std::collections::VecDeque<End>,
}

impl Ends {
    fn new() -> Self {
        let mut run = [0u8; 16];
        getrandom::fill(&mut run).expect("the OS gives random bytes");
        Self { run: run.iter().map(|b| format!("{b:02x}")).collect(), last: 0, list: Default::default() }
    }

    /// Whether an end of `pod` was kept after the number `after`.
    fn ended_since(&self, pod: &str, after: u64) -> bool {
        self.list.iter().rev().take_while(|end| end.n > after).any(|end| end.pod == pod)
    }

    fn keep(&mut self, mut end: End) {
        self.last += 1;
        end.n = self.last;
        self.list.push_back(end);
        if self.list.len() > ENDS_KEPT {
            self.list.pop_front();
        }
    }
}

fn wall_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A new low of a sandbox's memory is logged when it is this many MB under
/// the last one logged.
const LOW_STEP_MB: u64 = 16;

#[derive(Deserialize)]
struct Ask {
    pod: String,
    #[serde(default = "yes")]
    start: bool,
    /// For a job due, with nobody at the device.
    #[serde(default)]
    wake: bool,
}

fn yes() -> bool {
    true
}

/// The pod's `GET /activity` (pod/src/activity.rs).
#[derive(Debug, Clone, Deserialize)]
struct Activity {
    idle: u64,
    working: bool,
    mine: u64,
    #[serde(default)]
    stopping: bool,
    /// Only wakes used it: nothing of its owner's came.
    #[serde(default)]
    wake: bool,
    #[serde(default)]
    memory: Option<Memory>,
}

/// The guest's memory as the pod says it (`core/src/attest/unlock.rs`).
#[derive(Debug, Clone, Copy, Deserialize)]
struct Memory {
    total_mb: u64,
    available_mb: u64,
    #[serde(default)]
    volumes_mb: Option<u64>,
}

/// Why a pod is asked to stop: the numbers sent, which must still hold.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    Idle(u64),
    /// Idle, a session only wakes used.
    Woken(u64),
    Mine(u64),
}

#[derive(Serialize)]
struct Granted {
    pod: String,
    boot: String,
    /// This call started the sandbox.
    started: bool,
    /// How long that took, to the pod's `/health`.
    #[serde(skip_serializing_if = "Option::is_none")]
    start_ms: Option<u64>,
    store: Bucket,
    /// None when the control plane gives them (`Settings::credentials`).
    #[serde(skip_serializing_if = "Option::is_none")]
    credentials: Option<Credentials>,
}

#[derive(Serialize)]
struct Bucket {
    bucket: String,
    region: String,
}

/// As the pod's unlock takes them (`core/src/attest/unlock.rs`).
#[derive(Serialize)]
struct Credentials {
    access_key: String,
    secret_key: String,
    session_token: String,
}

/// What `GET /room` answers.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Room {
    /// Sandboxes this host runs at once.
    pub slots: usize,
    /// The pods whose sandboxes run now, those ending left out.
    pub running: Vec<String>,
    /// The host's pool for sandboxes, and the image a new pod is made with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Every sandbox up or ending, with what the watch last saw of it.
    #[serde(default)]
    pub sandboxes: Vec<Sandbox>,
}

/// A sandbox as the watch last saw it: nothing is asked of it for this.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sandbox {
    pub pod: String,
    /// Seconds since 1970: its start, or, for one this run of the service
    /// found running, when it was first watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    /// Missing for one this run of the service didn't start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_mb: Option<u64>,
    #[serde(default)]
    pub ending: bool,
}

impl Sandbox {
    fn of(pod: &str, watched: Option<&Watched>) -> Self {
        let w = watched;
        Sandbox {
            pod: pod.to_owned(),
            since: w.and_then(|w| w.since_wall),
            by: w.and_then(|w| w.by),
            start_ms: w.and_then(|w| w.start_ms),
            idle_s: w.and_then(|w| w.idle_s),
            working: w.and_then(|w| w.working),
            available_mb: w.and_then(|w| w.memory).map(|m| m.available_mb),
            low_mb: w.and_then(|w| w.low).map(|m| m.available_mb),
            total_mb: w.and_then(|w| w.memory.or(w.low)).map(|m| m.total_mb),
            ending: w.is_some_and(|w| w.ending),
        }
    }
}

type Refused = (StatusCode, Json<Value>);

fn refused(status: StatusCode, message: impl Into<String>) -> Refused {
    (status, Json(json!({ "message": message.into() })))
}

/// Why a sandbox that took a stop ends: what the stop was sent for.
fn why_of(stop: &Stop) -> Why {
    match stop {
        Stop::Idle(_) => Why::Idle,
        Stop::Woken(_) => Why::Woken,
        Stop::Mine(_) => Why::Working,
    }
}

/// Why a pod that says it is stopping ends, when this run of the service
/// didn't send the stop (it took one before a restart): what its numbers
/// say, since the pod takes a stop only for them.
fn why_stopping(activity: &Activity) -> Why {
    if activity.working {
        Why::Working
    } else if activity.wake {
        Why::Woken
    } else {
        Why::Idle
    }
}

/// Whether a pod's activity calls for a stop, and which.
fn to_stop(activity: &Activity, quiet: Duration, wake_quiet: Duration, working: Duration) -> Option<Stop> {
    if !activity.working && activity.wake && activity.idle >= wake_quiet.as_secs() {
        Some(Stop::Woken(wake_quiet.as_secs()))
    } else if !activity.working && activity.idle >= quiet.as_secs() {
        Some(Stop::Idle(quiet.as_secs()))
    } else if activity.working && activity.mine >= working.as_secs() {
        Some(Stop::Mine(working.as_secs()))
    } else {
        None
    }
}

impl Host {
    pub fn new(settings: Settings, sandboxes: Box<dyn Sandboxes>) -> Result<Arc<Self>, String> {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(5)).no_proxy().build().map_err(|e| e.to_string())?;
        let slots = match (settings.slots, sandboxes.holds()) {
            (_, Some(0)) => return Err("the host's pool holds no sandbox of this size (nitro_enclaves.mempool, TODAYD_SESSION_MEMORY)".into()),
            (Some(set), Some(holds)) if set > holds => {
                eprintln!("TODAYD_SESSION_SLOTS is {set} and the host's pool holds {holds}: {holds} it is");
                holds
            }
            (Some(set), _) => set,
            (None, Some(holds)) => holds,
            // A host that can't say (none but the tests' stand-in): one, as before.
            (None, None) => 1,
        };
        Ok(Arc::new(Self { settings, slots, sandboxes, pods: Mutex::default(), starting: Mutex::default(), watched: Mutex::default(), ends: Mutex::new(Ends::new()), http }))
    }

    /// The pod's own lock.
    async fn lock_of(&self, pod: &str) -> Arc<Mutex<()>> {
        self.pods.lock().await.entry(pod.to_owned()).or_default().clone()
    }

    /// The first line of the log.
    pub fn said(&self) -> String {
        let s = &self.settings;
        let from = if s.control.is_empty() { "anyone".to_string() } else { format!("only {}", s.control.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")) };
        format!(
            "{} sandbox(es) at once ({}); asks from {from}; credentials {}; a new pod {}; a sandbox ends once idle {} s ({} s if only wakes used it), or working {} s with nothing from its owner",
            self.slots,
            match (s.slots, self.sandboxes.holds()) {
                (Some(_), Some(holds)) => format!("set; the pool holds {holds}"),
                (Some(_), None) => "set".into(),
                (None, Some(_)) => "what the pool holds".into(),
                (None, None) => "not set".into(),
            },
            if s.credentials { "given" } else { "not given" },
            if self.sandboxes.makes() { "made at its first session" } else { "made by hand only" },
            s.quiet.as_secs(),
            s.wake_quiet.as_secs(),
            s.working.as_secs()
        )
    }
}

/// The service's routes, with the watch of its sandboxes started.
pub fn app(host: Arc<Host>) -> Router {
    // Sandboxes found running (this program was restarted) are watched
    // like the others: the pod knows how long it has been idle.
    tokio::spawn(watch(host.clone()));
    Router::new()
        .route("/session", post(session))
        .route("/known/{pod}", get(known))
        .route("/runs/{pod}", get(runs))
        .route("/room", get(room))
        .route("/ended", get(ended_list))
        .route("/stop/{pod}", post(stop))
        .route("/delete/{pod}", post(delete))
        .layer(middleware::from_fn_with_state(host.clone(), only_control))
        .with_state(host)
}

/// Serves `app` on `listener` until it fails.
pub async fn serve(listener: tokio::net::TcpListener, host: Arc<Host>) -> std::io::Result<()> {
    axum::serve(listener, app(host).into_make_service_with_connect_info::<SocketAddr>()).await
}

/// Behind the control plane, its asks only.
async fn only_control(State(host): State<Arc<Host>>, ConnectInfo(from): ConnectInfo<SocketAddr>, request: Request, next: Next) -> Response {
    let control = &host.settings.control;
    if !control.is_empty() && !control.contains(&from.ip().to_canonical()) {
        eprintln!("{}: refused, not the control plane", from.ip());
        return refused(StatusCode::FORBIDDEN, "not the control plane").into_response();
    }
    next.run(request).await
}

/// Whether the pod is served here: one of its own, or one it makes.
fn served(host: &Host, pod: &str) -> bool {
    is_name(pod) && (host.sandboxes.exists(pod) || host.sandboxes.makes())
}

async fn session(State(host): State<Arc<Host>>, ConnectInfo(from): ConnectInfo<SocketAddr>, Json(ask): Json<Ask>) -> Result<Json<Granted>, Refused> {
    let pod = ask.pod;
    if !served(&host, &pod) {
        return Err(refused(StatusCode::NOT_FOUND, format!("no pod {pod} that is a sandbox here")));
    }
    // A sandbox ending is waited for, outside the lock its end takes: the
    // next session is another one.
    let begun = Instant::now();
    while host.watched.lock().await.get(&pod).is_some_and(|w| w.ending) && begun.elapsed() < STOP_WAIT + Duration::from_secs(10) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    // In a task of its own: a caller that goes away mid-start doesn't
    // leave the start half done, its slot taken for good.
    let (started, start_ms) = tokio::spawn(started(host.clone(), pod.clone(), ask.start, ask.wake, from.ip())).await.map_err(|_| refused(StatusCode::BAD_GATEWAY, "the pod's sandbox didn't start"))??;
    let boot = host.sandboxes.boot(&pod).await.ok_or_else(|| refused(StatusCode::BAD_GATEWAY, "the pod's sandbox ended as it was asked about"))?;
    let credentials = if host.settings.credentials {
        Some(credentials(&host.http).await.map_err(|why| {
            eprintln!("no credentials for the bucket: {why}");
            refused(StatusCode::BAD_GATEWAY, "the host has no credentials for the bucket")
        })?)
    } else {
        None
    };
    let store = Bucket { bucket: host.settings.bucket.clone(), region: host.settings.region.clone() };
    Ok(Json(Granted { pod, boot, started, start_ms, store, credentials }))
}

/// Has the pod's sandbox running: whether this call started it, and how
/// long that took. One at a time for a pod; pods side by side.
async fn started(host: Arc<Host>, pod: String, start: bool, wake: bool, from: IpAddr) -> Result<(bool, Option<u64>), Refused> {
    let own = host.lock_of(&pod).await;
    let _own = own.lock().await;
    if host.sandboxes.active(&pod).await {
        return Ok((false, None));
    }
    if !start {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "asleep", "message": format!("{pod} isn't running: a session starts at its owner's word") }))));
    }
    {
        // A slot each for those running and those starting.
        let mut starting = host.starting.lock().await;
        let mut others: HashSet<String> = host.sandboxes.actives().await.into_iter().collect();
        others.extend(starting.iter().cloned());
        others.remove(&pod);
        if others.len() >= host.slots {
            let mut others: Vec<String> = others.into_iter().collect();
            others.sort();
            eprintln!("{pod}: not started for {from}: {} running", others.join(", "));
            let message = if host.slots == 1 {
                format!("The host is running another pod, {}: one runs at a time, and {pod} can start once that one has ended (ten minutes after it was last used)", others[0])
            } else {
                format!("The host is running {} pods, as many as it may", others.len())
            };
            return Err((StatusCode::CONFLICT, Json(json!({ "kind": "busy", "message": message }))));
        }
        starting.insert(pod.clone());
    }
    let (begun, begun_wall) = (Instant::now(), wall_now());
    let done = host.sandboxes.start(&pod).await;
    if done.is_err() {
        // Stopped, so that it isn't started again by itself (`Restart=always`)
        // into a slot nobody counted, as one was on 2026-11-26.
        if let Err(why) = host.sandboxes.stop(&pod).await {
            eprintln!("{pod}: not stopped after its start failed: {why}");
        }
    }
    // Up, so counted among the running, or stopped: its slot either way.
    host.starting.lock().await.remove(&pod);
    let by = if wake { By::Wake } else { By::Owner };
    if let Err(why) = done {
        eprintln!("{pod}: didn't start: {why}");
        let mut watched = host.watched.lock().await;
        // Seen by the watch as it came up, maybe: it was never a session.
        watched.remove(&pod);
        let failed = Watched { since_wall: Some(begun_wall), by: Some(by), ..Watched::default() };
        host.ends.lock().await.keep(failed.end(&pod, Why::Failed));
        return Err(refused(StatusCode::BAD_GATEWAY, "the pod's sandbox didn't start"));
    }
    let took = begun.elapsed().as_millis() as u64;
    eprintln!("{pod}: started for {from}{} in {took} ms", if wake { "'s wake" } else { "" });
    let mut watched = host.watched.lock().await;
    // One that ran before this start and wasn't seen to end: it ended with
    // nobody asking. One the watch made while this started is this one.
    if let Some(before) = watched.remove(&pod)
        && before.made < begun
        && before.since.is_some()
    {
        eprintln!("{pod}: gone, and nobody had asked it to end");
        host.ends.lock().await.keep(before.end(&pod, Why::Gone));
    }
    watched.insert(pod.clone(), Watched { since: Some(begun), since_wall: Some(begun_wall), by: Some(by), start_ms: Some(took), ..Watched::default() });
    Ok((true, Some(took)))
}

/// Whether this host runs the pod's sandbox now: one answer for a pod that
/// isn't here and one asleep, or ending.
async fn runs(State(host): State<Arc<Host>>, Named(pod): Named<String>) -> StatusCode {
    running_answer(runs_now(&host, &pod).await)
}

async fn runs_now(host: &Host, pod: &str) -> bool {
    let here = host.sandboxes.exists(pod);
    let ending = host.watched.lock().await.get(pod).is_some_and(|w| w.ending);
    here && !ending && host.sandboxes.active(pod).await
}

fn running_answer(runs: bool) -> StatusCode {
    if runs { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }
}

/// How many sandboxes this host may run, which it runs, and what the watch
/// last saw of each: those up, and those ending whose end isn't kept yet.
async fn room(State(host): State<Arc<Host>>) -> Json<Room> {
    let mut running = host.sandboxes.actives().await;
    let watched = host.watched.lock().await;
    let mut all: Vec<String> = running.iter().chain(watched.keys()).cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    all.retain(|pod| is_name(pod));
    running.retain(|pod| !watched.get(pod).is_some_and(|w| w.ending));
    running.sort();
    let sandboxes = all.iter().map(|pod| Sandbox::of(pod, watched.get(pod))).collect();
    Json(Room { slots: host.slots, running, pool_mib: host.sandboxes.pool_mib(), image: host.sandboxes.image(), sandboxes })
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: u64,
}

/// The ends kept, those after the number asked.
async fn ended_list(State(host): State<Arc<Host>>, Query(after): Query<After>) -> Json<Ended> {
    let ends = host.ends.lock().await;
    Json(Ended { run: ends.run.clone(), ended: ends.list.iter().filter(|end| end.n > after.after).cloned().collect() })
}

/// The control plane's word: the pod's sandbox ends now (a suspended
/// account), as the watch ends one that didn't answer. `204` once it has
/// ended, or if none ran.
async fn stop(State(host): State<Arc<Host>>, Named(pod): Named<String>) -> StatusCode {
    if !host.sandboxes.exists(&pod) || !host.sandboxes.active(&pod).await {
        return StatusCode::NO_CONTENT;
    }
    eprintln!("{pod}: stopped at the control plane's word");
    end(&host, &pod, false, Why::Stopped).await;
    StatusCode::NO_CONTENT
}

/// What `POST /delete/<pod>` answers: whether the pod was here, and the
/// bucket its objects are in.
#[derive(Serialize)]
struct Deleted {
    here: bool,
    store: Bucket,
}

/// The control plane's word: the pod is deleted (its account is). Its
/// sandbox ended if it runs, then the pod removed from this host. A pod
/// that isn't here is answered as one removed, so the word can be sent to
/// every host, and again.
async fn delete(State(host): State<Arc<Host>>, Named(pod): Named<String>) -> Result<Json<Deleted>, Refused> {
    if !is_name(&pod) {
        return Err(refused(StatusCode::NOT_FOUND, "not a pod's name"));
    }
    let store = Bucket { bucket: host.settings.bucket.clone(), region: host.settings.region.clone() };
    if !host.sandboxes.exists(&pod) {
        return Ok(Json(Deleted { here: false, store }));
    }
    if host.sandboxes.active(&pod).await {
        eprintln!("{pod}: stopped, its account deleted");
        end(&host, &pod, false, Why::Stopped).await;
    }
    let own = host.lock_of(&pod).await;
    let _own = own.lock().await;
    host.sandboxes.delete(&pod).await.map_err(|why| {
        eprintln!("{pod}: not deleted: {why}");
        refused(StatusCode::INTERNAL_SERVER_ERROR, format!("{pod} wasn't deleted: {why}"))
    })?;
    eprintln!("{pod}: deleted from this host");
    Ok(Json(Deleted { here: true, store }))
}

/// The images `sandbox push` last vouched for, for development only.
async fn known(Named(pod): Named<String>) -> Result<Json<Value>, Refused> {
    let none = || refused(StatusCode::NOT_FOUND, format!("no known image for {pod}"));
    if !is_name(&pod) {
        return Err(none());
    }
    let text = std::fs::read_to_string(Path::new("/var/lib/todayd-nitro/pods").join(&pod).join("known.json")).map_err(|_| none())?;
    serde_json::from_str(&text).map(Json).map_err(|_| none())
}

/// Asks each running sandbox whether it is in use, and ends those that
/// say they aren't, or don't answer: all of them at once, so one that is
/// slow to answer holds up none of the others.
async fn watch(host: Arc<Host>) {
    loop {
        tokio::time::sleep(WATCH_EVERY).await;
        let asked = Instant::now();
        let active: HashSet<String> = host.sandboxes.actives().await.into_iter().collect();
        // What is known of a sandbox goes with it, kept as an end: it ended
        // with nobody asking. One that is ending keeps its mark until its
        // end is done (`end`), whatever its unit says; one made since the
        // ask is newer than its answer.
        {
            let mut watched = host.watched.lock().await;
            let gone: Vec<String> = watched.iter().filter(|(pod, w)| !w.ending && w.made < asked && !active.contains(*pod)).map(|(pod, _)| pod.clone()).collect();
            if !gone.is_empty() {
                let mut ends = host.ends.lock().await;
                for pod in gone {
                    let w = watched.remove(&pod).expect("listed just now");
                    if w.since.is_some() {
                        eprintln!("{pod}: gone, and nobody had asked it to end");
                        ends.keep(w.end(&pod, Why::Gone));
                    }
                }
            }
        }
        let mut looks = tokio::task::JoinSet::new();
        for pod in active {
            looks.spawn(look(host.clone(), pod));
        }
        while looks.join_next().await.is_some() {}
    }
}

/// One look at one running sandbox.
async fn look(host: Arc<Host>, pod: String) {
    // One starting is watched once it is up: its start says when that is.
    if host.starting.lock().await.contains(&pod) || host.watched.lock().await.get(&pod).is_some_and(|w| w.ending) {
        return;
    }
    // An end kept while it was asked is this one's: nothing of it is made
    // again from the answer (it would be taken for gone).
    let ends_before = host.ends.lock().await.last;
    // With no address it counts as not answering.
    let plain = host.sandboxes.plain(&pod).unwrap_or_default();
    let activity = match host.http.get(format!("{plain}/activity")).send().await.and_then(|r| r.error_for_status()) {
        Ok(response) => response.text().await.ok().and_then(|body| serde_json::from_str::<Activity>(&body).ok()),
        Err(_) => None,
    };
    let Some(activity) = activity else {
        let silent = {
            let mut watched = host.watched.lock().await;
            if !watched.contains_key(&pod) && host.ends.lock().await.ended_since(&pod, ends_before) {
                return;
            }
            let watched = watched.entry(pod.clone()).or_default();
            watched.seen_from_now();
            watched.silent_since.get_or_insert_with(Instant::now).elapsed()
        };
        if silent >= SILENT_FOR {
            eprintln!("{pod}: no answer for {} s: killed", silent.as_secs());
            end(&host, &pod, false, Why::Silent).await;
        }
        return;
    };
    {
        let mut watched = host.watched.lock().await;
        if !watched.contains_key(&pod) && host.ends.lock().await.ended_since(&pod, ends_before) {
            return;
        }
        let watched = watched.entry(pod.clone()).or_default();
        watched.silent_since = None;
        watched.seen_from_now();
        // Its owner's ask, once come, is the session's.
        watched.by = Some(if activity.wake && watched.by != Some(By::Owner) { By::Wake } else { By::Owner });
        (watched.idle_s, watched.working, watched.memory) = (Some(activity.idle), Some(activity.working), activity.memory.or(watched.memory));
        if let Some(memory) = activity.memory
            && let Some(line) = new_low(watched, memory)
        {
            eprintln!("{pod}: {line}");
        }
    }
    if activity.stopping {
        tokio::spawn(ended(host.clone(), pod, why_stopping(&activity)));
        return;
    }
    let s = &host.settings;
    let Some(stop) = to_stop(&activity, s.quiet, s.wake_quiet, s.working) else { return };
    let body = match stop {
        Stop::Idle(secs) => json!({ "idle": secs }),
        Stop::Woken(secs) => json!({ "idle": secs, "wake": true }),
        Stop::Mine(secs) => json!({ "mine": secs }),
    };
    let taken = host.http.post(format!("{plain}/stop")).header("content-type", "application/json").body(body.to_string()).send().await;
    match taken.map(|r| r.status()) {
        Ok(StatusCode::ACCEPTED) => {
            eprintln!("{pod}: stopping, {stop:?} ({activity:?})");
            tokio::spawn(ended(host.clone(), pod, why_of(&stop)));
        }
        Ok(StatusCode::CONFLICT) => eprintln!("{pod}: the stop was called off, in use again"),
        Ok(status) => eprintln!("{pod}: the stop was answered {status}"),
        Err(e) => eprintln!("{pod}: the stop didn't reach it: {e}"),
    }
}

/// A pod that took a stop, for `why`: waits for it to end by itself, its
/// files written, and kills it after `STOP_WAIT`.
async fn ended(host: Arc<Host>, pod: String, why: Why) {
    host.watched.lock().await.entry(pod.clone()).or_default().ending = true;
    let begun = Instant::now();
    while host.sandboxes.running(&pod).await && begun.elapsed() < STOP_WAIT {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let by_itself = !host.sandboxes.running(&pod).await;
    end(&host, &pod, by_itself, if by_itself { why } else { Why::Late }).await;
}

/// Stops the pod: kills the sandbox if it still runs, and keeps it from
/// being started again by itself (`Restart=always`) if it ended. Its end
/// is kept, as `why`.
async fn end(host: &Host, pod: &str, by_itself: bool, why: Why) {
    let own = host.lock_of(pod).await;
    let _own = own.lock().await;
    let summary = {
        let mut watched = host.watched.lock().await;
        let watched = watched.entry(pod.to_owned()).or_default();
        watched.ending = true;
        summary(watched)
    };
    match host.sandboxes.stop(pod).await {
        Ok(()) => eprintln!("{pod}: ended{}{summary}", if by_itself { " by itself" } else { "" }),
        Err(why) => eprintln!("{pod}: didn't stop: {why}"),
    }
    let mut watched = host.watched.lock().await;
    let gone = watched.remove(pod).unwrap_or_default();
    host.ends.lock().await.keep(gone.end(pod, why));
}

/// Takes a reading of a pod's memory; the line to log if it is a new low,
/// `LOW_STEP_MB` under the last one logged.
fn new_low(watched: &mut Watched, memory: Memory) -> Option<String> {
    if watched.low.is_none_or(|low| memory.available_mb < low.available_mb) {
        watched.low = Some(memory);
    }
    if watched.logged_low.is_some_and(|logged| memory.available_mb + LOW_STEP_MB > logged) {
        return None;
    }
    watched.logged_low = Some(memory.available_mb);
    let volumes = memory.volumes_mb.map(|mb| format!(", {mb} MB in its folders")).unwrap_or_default();
    Some(format!("memory {} of {} MB available{volumes}, the least this session", memory.available_mb, memory.total_mb))
}

/// How long a pod ran and its least memory, for the line of its end.
fn summary(watched: &Watched) -> String {
    let ran = watched.since.map(|since| {
        let secs = since.elapsed().as_secs();
        format!(" after {} min {} s", secs / 60, secs % 60)
    });
    let low = watched.low.map(|low| format!("; memory at its least {} of {} MB available", low.available_mb, low.total_mb));
    format!("{}{}", ran.unwrap_or_default(), low.unwrap_or_default())
}

/// A pod's name, as `nitro-pod` holds them to.
pub fn is_name(pod: &str) -> bool {
    let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (1..=31).contains(&pod.len()) && fine(pod.as_bytes()[0]) && pod.bytes().all(|b| fine(b) || b == b'-')
}

/// The instance's role's credentials, as its metadata gives them now.
async fn credentials(http: &reqwest::Client) -> Result<Credentials, String> {
    let said = |e: reqwest::Error| e.to_string();
    let text = |response: reqwest::Response| async move { response.error_for_status().map_err(said)?.text().await.map_err(said) };
    let token = text(http.put(format!("{METADATA}/api/token")).header("X-aws-ec2-metadata-token-ttl-seconds", "60").send().await.map_err(said)?).await?;
    let get = |path: String| http.get(format!("{METADATA}/meta-data/iam/security-credentials/{path}")).header("X-aws-ec2-metadata-token", &token).send();
    let role = text(get(String::new()).await.map_err(said)?).await?;
    let role = role.lines().next().unwrap_or_default().trim().to_owned();
    if role.is_empty() {
        return Err("the instance has no role".into());
    }
    from_metadata(&text(get(role).await.map_err(said)?).await?)
}

fn from_metadata(body: &str) -> Result<Credentials, String> {
    let given: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let field = |name: &str| given[name].as_str().map(str::to_owned).ok_or_else(|| format!("the role's credentials have no {name}"));
    Ok(Credentials { access_key: field("AccessKeyId")?, secret_key: field("SecretAccessKey")?, session_token: field("Token")? })
}

#[cfg(test)]
mod tests;
