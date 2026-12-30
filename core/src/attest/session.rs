//! A device's session with a private pod (docs/areas/private-pod.md, "A
//! session, as built"; docs/epics/private-pod-sessions.md, PP-C1).
//!
//! A private pod exists only while it is used. So before anything is asked
//! of it, a device:
//!
//! 1. asks the pod's host for a session (`POST /session` of `todayd-session`
//!    there, pod/aws-nitro/session): the host starts the pod's sandbox if none
//!    runs, and answers with which boot of it this is and the bucket's
//!    short-lived credentials. The pod, not the device, says whether it is
//!    still in use (docs/areas/private-pod.md, "A session's end"): a device
//!    says I am there on real input (`present`), and starts a sandbox only
//!    then, never by itself (its live updates, its timer), but for a job
//!    due (`wake`, docs/epics/app-driven-jobs.md, WAKE-3).
//! 2. connects to the sandbox and checks what it is (`connect`);
//! 3. hands it the key, the bucket, the last revs this device saw and the
//!    time zone (`unlock`), and pairs with the code a pod with no devices
//!    answers with.
//!
//! The host is the operator's and is believed in nothing that matters: a
//! wrong boot id costs a check too many or a connection that fails (the
//! certificate is pinned), wrong credentials a pod that can't read, and
//! neither shows anyone the key or a journal.

use std::{
    collections::BTreeMap,
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::{
    account,
    connect::{self, Attested},
    from_hex,
    measure::{self, ms},
    names::Names,
    password,
    unlock::{self, Credentials, Place, Unlock},
};
use crate::{
    journal::{Error, Result},
    settings,
    sync::{
        client::{self, Client},
        pods, state,
    },
};

/// The private pod of this device, written by hand for now: the list of
/// good images is to ship with the app's release.
/// The names the host routes by end in this; nothing looks them up.
pub const DOMAIN: &str = "pods.todayd.example";
/// The port of the host's router (`todayd-route`).
const ROUTE_PORT: u16 = 443;
/// The host isn't asked again within this of its last answer.
const FRESH: Duration = Duration::from_secs(30);
/// An app says I am there at most this often (`Session::present`).
pub const PRESENT_EVERY: Duration = Duration::from_secs(60);
/// A sandbox is started only for a device I was at within this: what an
/// app does by itself (its live updates, its timer) finds the pod asleep.
const PRESENT_FOR: Duration = Duration::from_secs(120);
/// Starting a sandbox takes two seconds; a host under load, more.
const HOST_WAIT: Duration = Duration::from_secs(90);
/// The public list of good images is read at most this often
/// (`Session::listed`): a pod that keeps showing an image not on it has the
/// list's host asked once a minute, not at every try.
const LIST_EVERY: Duration = Duration::from_secs(60);
/// The list is four entries; nothing longer than this is read as one.
const LIST_BYTES: usize = 64 * 1024;

/// What a session needs of a private pod: the `aws-nitro` access of the
/// device's pod (`pod.json`, sync/pods.rs), with the pod's name. Written
/// there from an invitation (`code.rs`): a device's code, or a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The session service on the pod's host, `http://<address>:7540`, on
    /// a private network (0.1: the tailnet). Empty for a hosted pod.
    pub host: String,
    /// A hosted pod's control plane, asked in the host's place.
    pub control: Option<Control>,
    /// The pod's name on that host.
    pub pod: String,
    /// The pod's place in the bucket.
    pub prefix: String,
    /// The good images (PCR0), in hex.
    pub images: Vec<String>,
    /// The devices a sandbox boots with (PCR5), in hex.
    pub devices: String,
}

/// Where a hosted pod's sessions are asked for, and where it is reached
/// (docs/areas/private-pod.md, "From the app to its pod, end to end").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    /// The control plane's public address, `https://api.<domain>`: an
    /// ask there is signed with the account's key (account.rs).
    pub address: String,
    /// What the pods' names end in (`todayd.app`): the pod is at
    /// `https://<pod>.<domain>`, a name that is looked up, on the front.
    pub domain: String,
}

impl Control {
    /// The control plane at `address`, the pods' names ending in `domain`;
    /// without one, in the control plane's own (`api.todayd.app`:
    /// `todayd.app`).
    pub fn at(address: &str, domain: Option<&str>) -> std::result::Result<Self, String> {
        let address = address.trim().trim_end_matches('/').to_owned();
        let domain = match domain {
            Some(domain) => domain.trim().trim_matches('.').to_ascii_lowercase(),
            None => {
                let url = client::parse_address(&address).map_err(|e| e.message)?;
                url.host_str().and_then(|host| host.split_once('.')).map(|(_, rest)| rest.to_owned()).ok_or("give the domain the pods' names end in: the control plane's address has none")?
            }
        };
        Ok(Self { address, domain })
    }
}

/// An account as the control plane made it (`make_account`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Made {
    /// The pod's name, which is the account's: two words and a dash.
    pub pod: String,
    /// The pod's place in the bucket.
    pub prefix: String,
}

/// Makes an account at the control plane `control` from an invitation's
/// `code`: a salt of its own, the key from `password`, and only that key's
/// public half sent (account.rs). The password is then the pod's too: set
/// as the next one in the keychain, the first unlock makes the keyring.
pub async fn make_account(control: &str, code: &str, password: &str) -> Result<Made> {
    let control = control.trim().trim_end_matches('/').to_owned();
    client::check_transport(&control).await?;
    let salt = password::new_salt();
    let key = account_key(password.to_owned(), salt.clone(), password::KDF).await?;
    let unreachable = |why: String| Error::new("offline", format!("Could not reach the control plane at {control}: {why}"));
    let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(HOST_WAIT).no_proxy().build().map_err(|e| Error::new("io", e.to_string()))?;
    let body = serde_json::json!({ "code": code.trim(), "public": key.public(), "salt": salt, "kdf": password::KDF });
    let response = http.post(format!("{control}/account")).json_body(&body).send().await.map_err(|e| unreachable(cause(&e)))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
    if !status.is_success() {
        // The control plane's words are written for the person.
        let said = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| v["message"].as_str().map(str::to_owned));
        return Err(Error::new("private_pod", said.unwrap_or_else(|| format!("The control plane made no account: {status}"))));
    }
    serde_json::from_slice(&body).map_err(|_| Error::new("private_pod", "The control plane answered something else than an account"))
}

/// Whether an invitation's `code` would make an account at the control
/// plane `control` now, without using it: asked as the code is typed, so a
/// code used, withdrawn or run out is said before the password's steps.
/// `Ok(false)` from a control plane that can't check one yet (no `/code`):
/// the code is then checked only as the account is made.
pub async fn check_code(control: &str, code: &str) -> Result<bool> {
    if code.trim().is_empty() {
        return Err(Error::new("invalid", "Type the invitation code you were sent"));
    }
    let control = control.trim().trim_end_matches('/').to_owned();
    client::check_transport(&control).await?;
    let unreachable = |why: String| Error::new("offline", format!("Could not reach the control plane at {control}: {why}"));
    let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).no_proxy().build().map_err(|e| Error::new("io", e.to_string()))?;
    let body = serde_json::json!({ "code": code.trim() });
    let response = http.post(format!("{control}/code")).json_body(&body).send().await.map_err(|e| unreachable(cause(&e)))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::METHOD_NOT_ALLOWED {
        return Ok(false);
    }
    let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
    if !status.is_success() {
        return Err(refusal(&body, status));
    }
    Ok(true)
}

/// A control plane's refusal: its words, written for the person.
fn refusal(body: &[u8], status: reqwest::StatusCode) -> Error {
    let said = serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|v| v["message"].as_str().map(str::to_owned));
    Error::new("private_pod", said.unwrap_or_else(|| format!("The control plane said no: {status}")))
}

/// The hosted service an app joins with an invitation (docs/epics/
/// beta-accounts.md, ACCT-3): its control plane, and the sandboxes' images
/// a device trusts, which in wave 1 ship with the app (`hosted.json` in
/// src-tauri, updated by the operator's `sandbox push`).
#[derive(Debug, Clone, Deserialize)]
pub struct Service {
    /// `https://api.<domain>`.
    pub control: String,
    /// What the pods' names end in; the control plane's own domain if none.
    #[serde(default)]
    pub domain: Option<String>,
    /// The good images (PCR0), newest first, in hex.
    pub images: Vec<String>,
    /// The devices a sandbox boots with (PCR5), in hex.
    pub devices: String,
    /// Where the public list of good images is read (`published`): a file
    /// in a repository that holds nothing else, at its host's own address.
    /// A build with none takes only the images it ships with.
    #[serde(default)]
    pub list: Option<String>,
}

/// The public list of good images (docs/epics/beta-trust-chain.md,
/// TRUST-3): every image an app takes that its build didn't ship with is
/// in this file, which one host gives everyone alike, so that someone
/// rebuilding the source checks the list the apps use. `sandbox push`
/// writes it, from my computer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Published {
    /// The good images, newest first.
    pub images: Vec<Listed>,
    /// The devices a sandbox boots with (PCR5), in hex.
    pub devices: String,
}

/// One image of the list. The file says more of it (the commit it was
/// built from, the day it was listed), for whoever rebuilds it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Listed {
    /// PCR0, in hex.
    pub pcr0: String,
}

impl Published {
    /// The list in `text`: at least one image, every measurement a SHA-384.
    pub fn parse(text: &[u8]) -> std::result::Result<Self, String> {
        let list: Self = serde_json::from_slice(text).map_err(|e| format!("not a list of images: {e}"))?;
        let measured = |hash: &str| from_hex(hash).is_some_and(|bytes| bytes.len() == 48);
        if list.images.is_empty() || !list.images.iter().all(|image| measured(&image.pcr0)) || !measured(&list.devices) {
            return Err("a list with no image, or with something that isn't a measurement".to_owned());
        }
        Ok(list)
    }

    /// `config` as it is once the sandbox this device `refused` is taken
    /// on the list's word; none if the list doesn't hold what the sandbox
    /// showed. An image the device didn't know: put first, the last few of
    /// the file's own kept (an image switched back to still opens), with
    /// the list's devices. Devices it didn't expect, under an image it
    /// knows: the list's, when they are what the sandbox showed.
    pub fn take(&self, config: &Config, refused: &super::Refused) -> Option<Config> {
        match refused {
            super::Refused::Image(pcr0) if self.images.iter().any(|image| image.pcr0.eq_ignore_ascii_case(pcr0)) => {
                let mut images = vec![pcr0.to_ascii_lowercase()];
                images.extend(config.images.iter().filter(|image| !image.eq_ignore_ascii_case(pcr0)).take(3).cloned());
                Some(Config { images, devices: self.devices.to_ascii_lowercase(), ..config.clone() })
            }
            super::Refused::Devices(pcr5) if self.devices.eq_ignore_ascii_case(pcr5) => Some(Config { devices: pcr5.to_ascii_lowercase(), ..config.clone() }),
            _ => None,
        }
    }
}

impl Service {
    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("the hosted service's description: {e}"))
    }

    fn config(&self, made: &Made) -> std::result::Result<Config, String> {
        Config::hosted(Control::at(&self.control, self.domain.as_deref())?, made, self.images.clone(), self.devices.clone())
    }

    /// Has a device already on a pod of this service trust this build's
    /// newest image, as the operator's `sandbox push` does for the computer
    /// it runs on: the image put first in the pod's file in `dir`, the last
    /// few of the file's own kept (an image switched back to still opens),
    /// the devices as the build has them. Without it a paired device checks
    /// its pod against the file as it was written when it joined, and a new
    /// build of the app on a phone refused the pod's new image until the
    /// pod's code was scanned again. Whether the file changed: not for a
    /// device with no pod, a pod of another service or one I host myself,
    /// or a file that holds the image already (a build older than the file).
    pub fn trust(&self, dir: &Path) -> Result<bool> {
        let (Some(Ok(config)), Some(newest)) = (Config::read(dir), self.images.first()) else { return Ok(false) };
        let ours = Control::at(&self.control, self.domain.as_deref()).ok();
        if ours.is_none() || config.control != ours {
            return Ok(false);
        }
        if config.images.iter().any(|image| image.eq_ignore_ascii_case(newest)) && config.devices.eq_ignore_ascii_case(&self.devices) {
            return Ok(false);
        }
        let mut images = vec![newest.clone()];
        images.extend(config.images.iter().filter(|image| !image.eq_ignore_ascii_case(newest)).take(3).cloned());
        Config { images, devices: self.devices.clone(), ..config }.write(dir)?;
        Ok(true)
    }

    /// Whether `config` is a pod of this service: only such a pod's images
    /// are taken from the service's list.
    fn serves(&self, config: &Config) -> bool {
        config.control.is_some() && config.control == Control::at(&self.control, self.domain.as_deref()).ok()
    }

    /// The public list as its host has it now: one GET, with nothing of
    /// this device's in it. The address is the one this build names and no
    /// other: a redirect is not followed (the list would then be whatever
    /// the place redirected to says), no proxy of the environment is used,
    /// and an answer longer than a list is not read to its end.
    pub async fn published(&self) -> std::result::Result<Published, String> {
        let address = self.list.as_deref().ok_or("this build names no list")?;
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).no_proxy().build().map_err(|e| e.to_string())?;
        let mut response = http.get(address).send().await.map_err(|e| cause(&e))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(format!("{address} answered {}", response.status()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| cause(&e))? {
            body.extend_from_slice(&chunk);
            if body.len() > LIST_BYTES {
                return Err(format!("{address} answered with more than a list"));
            }
        }
        Published::parse(&body)
    }
}

/// Joins the hosted service with an invitation's `code` (docs/epics/
/// beta-accounts.md, ACCT-2, ACCT-3): the account made at its control plane
/// with the key from `password` (`make_account`), and the pod's file written
/// as this device's in `dir`. The caller then keeps `password` as the next
/// one in the keychain: the first unlock makes the pod's keyring with it,
/// and pairs this device. Nothing is sent while the device is on a pod, the
/// password isn't one to take, or the app's description of the service
/// can't make a pod's file: a code is used once.
pub async fn join(dir: &Path, service: &Service, code: &str, password: &str) -> Result<Config> {
    if let Some(had) = pods::manifest(dir) {
        return Err(Error::new("invalid", format!("This device is on the pod {} already: disconnect from it first", had.pod.name)));
    }
    if code.trim().is_empty() {
        return Err(Error::new("invalid", "Type the invitation code you were sent"));
    }
    if let Some(problem) = password::problems(password).into_iter().next() {
        return Err(Error::new("invalid", problem));
    }
    let probe = Made { pod: "amber-otter".into(), prefix: "pods/amber-otter".into() };
    service.config(&probe).map_err(|why| Error::new("invalid", format!("This app's description of the service can't be used: {why}")))?;
    let made = make_account(&service.control, code, password).await?;
    let config = service.config(&made).map_err(|why| Error::new("invalid", why))?;
    config.write(dir)?;
    Ok(config)
}

/// A device's way onto a hosted pod that is in use already, typed
/// (docs/epics/beta-first-start.md, START-3): the pod's `name`, as it was
/// said when the pod was made, written as this device's pod in `dir`.
/// Nothing is sent: the caller unlocks it with the password after, which
/// pairs this device, and removes the file if that fails. A hosted pod's
/// place in the bucket is `pods/<name>`, as the control plane gives every
/// account. Refused while the device is on a pod.
pub fn enter(dir: &Path, service: &Service, name: &str) -> Result<Config> {
    if let Some(had) = pods::manifest(dir) {
        return Err(Error::new("invalid", format!("This device is on the pod {} already: disconnect from it first", had.pod.name)));
    }
    let name = name.trim().to_lowercase();
    let word = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase());
    if !name.split_once('-').is_some_and(|(first, second)| word(first) && word(second)) {
        return Err(Error::new("invalid", "A pod's name is two words with a dash between them, like maple-harbor"));
    }
    let made = Made { prefix: format!("pods/{name}"), pod: name };
    let config = service.config(&made).map_err(|why| Error::new("invalid", format!("This app's description of the service can't be used: {why}")))?;
    config.write(dir)?;
    Ok(config)
}

impl Config {
    /// A hosted pod's, for the account `made` at `control`.
    pub fn hosted(control: Control, made: &Made, images: Vec<String>, devices: String) -> std::result::Result<Self, String> {
        Self { host: String::new(), control: Some(control), pod: made.pod.clone(), prefix: made.prefix.clone(), images, devices }.checked()
    }

    /// This device's private pod, from the file in the config folder
    /// `dir`: `None` if the device has no pod or another kind of pod, and
    /// why it can't be used if it can't.
    pub fn read(dir: &Path) -> Option<Result<Self>> {
        let manifest = pods::manifest(dir)?;
        Some(Self::of(&manifest.pod)?.map_err(|why| Error::new("invalid", format!("{} can't be used: {why}", pods::FILE_NAME))))
    }

    /// A pod's description as a session takes it: `None` for a pod that
    /// isn't a Nitro Sandbox; why not, if its fields aren't what they must be.
    pub fn of(pod: &pods::Description) -> Option<std::result::Result<Self, String>> {
        let pods::Access::AwsNitro { host, control, prefix, images, devices } = &pod.access else { return None };
        // A hosted pod's address is its name under the pods' domain.
        let control = control.as_ref().map(|address| Control {
            address: address.trim().trim_end_matches('/').to_owned(),
            domain: pod.address.trim().trim_end_matches('/').strip_prefix(&format!("https://{}.", pod.name)).unwrap_or_default().to_owned(),
        });
        let config = Self { host: host.clone(), control, pod: pod.name.clone(), prefix: prefix.clone(), images: images.clone(), devices: devices.clone() };
        Some(config.checked().and_then(|config| {
            // The router finds a sandbox by this name: no other address reaches it.
            if config.url() == pod.address.trim().trim_end_matches('/') { Ok(config) } else { Err(format!("the address of the private pod {} is {}", config.pod, config.url())) }
        }))
    }

    /// The pod as the file and an invitation describe it.
    pub fn description(&self) -> pods::Description {
        pods::Description {
            name: self.pod.clone(),
            address: self.url(),
            access: pods::Access::AwsNitro { host: self.host.clone(), control: self.control.as_ref().map(|control| control.address.clone()), prefix: self.prefix.clone(), images: self.images.clone(), devices: self.devices.clone() },
        }
    }

    /// The fields as they must be; why not, if not.
    pub fn checked(self) -> std::result::Result<Self, String> {
        let name = !self.pod.is_empty() && self.pod.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let http = |address: &str| address.starts_with("http://") || address.starts_with("https://");
        let domain = |domain: &str| !domain.is_empty() && domain.split('.').all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        if !name {
            Err("a pod's name is lower-case letters, digits and dashes".into())
        } else if let Some(control) = &self.control
            && (!http(&control.address) || !domain(&control.domain) || !self.host.is_empty())
        {
            Err("a hosted pod has its control plane's http:// or https:// address, no host, and its own address `https://<name>.<domain>`".into())
        } else if self.control.is_none() && !http(&self.host) {
            Err("the host is an http:// or https:// address".into())
        } else if self.images.is_empty() || self.images.iter().any(|image| from_hex(image).is_none()) || from_hex(&self.devices).is_none() {
            Err("`images` and `devices` are a sandbox's measurements in hex (`todayd-pod attest` shows them)".into())
        } else {
            Ok(self)
        }
    }

    /// Makes it this device's pod's description (`pods::describe`): a
    /// device already on this pod keeps its place.
    pub fn write(&self, dir: &Path) -> Result<()> {
        pods::describe(dir, self.description())
    }

    /// The pod's address, which its name decides: looked up for a hosted
    /// pod, and a name nothing looks up for one asked of its host.
    pub fn url(&self) -> String {
        format!("https://{}.{}", self.pod, self.control.as_ref().map_or(DOMAIN, |control| &control.domain))
    }
}

/// What the host answers a session with.
#[derive(Deserialize)]
struct Granted {
    /// Names this start of the sandbox: another one is another sandbox.
    boot: String,
    /// The port of the host's router, when it isn't 443.
    #[serde(default)]
    port: Option<u16>,
    /// The host started the sandbox for this ask, and how long that took.
    #[serde(default)]
    started: bool,
    #[serde(default)]
    start_ms: Option<u64>,
    store: Bucket,
    credentials: Credentials,
    /// The ticket for the sandbox's meter of Todayd's credits, from the
    /// control plane: handed on in the unlock, nothing else done with it.
    #[serde(default)]
    meter: Option<super::meter::Ticket>,
}

#[derive(Deserialize)]
struct Bucket {
    bucket: String,
    region: String,
    /// How many bytes the account may keep there, where the control plane
    /// says (`unlock::Place::room`).
    #[serde(default)]
    room: Option<u64>,
}

#[derive(Serialize)]
struct Ask<'a> {
    pod: &'a str,
    /// Start the sandbox if none runs; else only the running one is had.
    start: bool,
    /// For a job due, with nobody at the device: the host logs it so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    wake: bool,
}

/// The host's answer to an `Ask` with `start: false` and no sandbox.
const ASLEEP: &str = "asleep";
/// What an ask says of a pod asleep: kind `offline`, so whatever waits
/// for the pod waits for it too, and this message, so the app tells a
/// pod asleep, which is expected, from one it can't reach (`is_asleep`).
const ASLEEP_MESSAGE: &str = "The private pod is asleep: it starts again at what you do next";

/// Whether `e` says the private pod is asleep: it ended for want of use,
/// and starts again at what I do next. Not a pod out of reach.
pub fn is_asleep(e: &Error) -> bool {
    e.kind == "offline" && e.message == ASLEEP_MESSAGE
}

/// The `kind` of an error for an account the service has suspended: its
/// pod isn't started, and the control plane's words say whom to write to.
pub const SUSPENDED: &str = "private_pod_suspended";
/// The `kind` of an error for a sandbox this device doesn't trust: its
/// image isn't one the device lists, or its attestation doesn't hold. It
/// was sent nothing.
pub const UNTRUSTED: &str = "private_pod_untrusted";

/// The answers that say there is no room for the pod's sandbox now: a
/// host's own (`busy`, every slot of it taken), and the control plane's
/// (`no_room`, every host full).
const FULL: [&str; 2] = ["busy", "no_room"];
/// What an ask says then: kind `offline`, so whatever waits for the pod
/// waits for room too and is tried again, and this message, so the app
/// tells it from a pod it can't reach (`is_full`) and says so in its own
/// words (docs/epics/beta-many-sandboxes.md, SLOT-3).
const FULL_MESSAGE: &str = "The service is full just now: your pod starts when there is room. Your journal is on this device, and syncs then";

/// The control plane's answer to an address that asks it too often
/// (the control plane's count of callers): kind `offline`, so the ask is
/// made again later like any for a pod out of reach.
const TOO_MANY: &str = "too_many";
const TOO_MANY_MESSAGE: &str = "The service is asked too often from your network just now: try again in a minute";

/// Whether `e` says there was no room to start the private pod: it is
/// asked for again, and nothing of the journal on this device waits on it.
pub fn is_full(e: &Error) -> bool {
    e.kind == "offline" && e.message == FULL_MESSAGE
}

/// The `kind` of an error for a private pod this device has no secret for
/// yet: its password is to be set up, or typed, in settings.
pub const NO_SECRET: &str = "private_pod_setup";
/// The `kind` of an error for a password that doesn't open the pod.
pub const WRONG_PASSWORD: &str = "private_pod_password";
/// The `kind` of an error for a new password sent to the pod with no
/// answer: it may or may not have been taken.
pub const UNANSWERED: &str = "private_pod_unanswered";
/// The `kind` of an error for a hosted pod's password replaced: not yet
/// possible (docs/epics/beta-accounts.md, Q2).
pub const HOSTED_PASSWORD: &str = "private_pod_hosted_password";
const HOSTED_PASSWORD_MESSAGE: &str = "A hosted pod's password can't be replaced yet. It stays as it is";
/// Where a device remembers the last keyring generation it saw of each pod.
const GENERATIONS: &str = "private-pod-keyring.json";

/// What this device keeps of its private pod's secret (the OS's keychain).
#[derive(Default, Clone)]
pub struct Secrets {
    /// My password (password.rs).
    pub password: Option<String>,
    /// A new password not yet known to open the pod: set up, or replacing
    /// `password`, and confirmed from my password manager. It becomes the
    /// password once the pod takes it (`Keychain::promote`).
    pub next: Option<String>,
    /// The key of PP-C1, 64 hex digits, from before passwords: used until
    /// a password is set, which keeps this key as the journal key.
    pub key: Option<String>,
}

/// Where the device keeps its secrets. May block.
pub trait Keychain: Send + Sync {
    fn read(&self) -> Result<Secrets>;
    /// The pod took `next`: it becomes the password, and the old password
    /// and the key go.
    fn promote(&self) -> Result<()>;
    /// The pod surely didn't take `next`: it goes, and nothing is pending.
    fn forget_next(&self) -> Result<()>;
}

/// A key and nothing else, as before passwords (the pod's tests, and
/// `todayd-pod unlock`).
pub struct FixedKey(pub String);

impl Keychain for FixedKey {
    fn read(&self) -> Result<Secrets> {
        Ok(Secrets { key: Some(self.0.clone()), ..Secrets::default() })
    }

    fn promote(&self) -> Result<()> {
        Ok(())
    }

    fn forget_next(&self) -> Result<()> {
        Ok(())
    }
}

/// The sandbox this device has checked and unlocked.
struct Open {
    boot: String,
    /// The file it was checked and unlocked under: another (a new image's
    /// measurements) is checked again.
    config: Config,
    attested: Arc<Attested>,
    /// The credentials it was last handed, by their id.
    credentials: String,
    asked: Instant,
    /// The pod's keyring as last known: its salt makes the key from the
    /// current password when a new one is set.
    keyring: Option<password::Info>,
}

pub struct Session {
    dir: PathBuf,
    /// The file as last read: changed in place (`reconfigure`), so a
    /// client made before (a live loop's) sees a new image's measurements.
    config: std::sync::RwLock<Config>,
    keychain: Arc<dyn Keychain>,
    /// The name this device asks to be known by, when it pairs.
    device: String,
    /// To the host, or the control plane; never to the pod.
    host: reqwest::Client,
    /// The control plane's name and the pod's, with the last address of
    /// each that proved good, for a lookup that fails (names.rs).
    names: Names,
    /// A hosted pod's account key, made from the password (Argon2id) once
    /// for the secrets it was made from, by their hash.
    account: Mutex<Option<([u8; 32], Arc<account::Key>)>>,
    /// The secrets the pod last refused, by a hash: not tried again, nor
    /// a sandbox asked for, until the keychain holds others.
    refused: std::sync::Mutex<Option<[u8; 32]>>,
    /// The pod refused this device's token (401): the sandbox is checked
    /// and unlocked again at the next use, which finds whether the
    /// password here still opens it, and pairs again if it does.
    stale: AtomicBool,
    open: Mutex<Option<Open>>,
    /// A request to the pod failed since the host was last asked.
    doubted: AtomicBool,
    /// The device's network changed: the connection to the sandbox is
    /// made again at the next use (`network_changed`).
    renew: AtomicBool,
    /// When I was last at this device, and when the pod last said its
    /// session ended: a sandbox is started only for me, after that.
    present: std::sync::Mutex<(Instant, Option<Instant>)>,
    /// The sandboxes this session has opened (checked and unlocked), and
    /// when the last one began to be asked for: a first sync after it is
    /// measured (`opened`).
    opened: std::sync::Mutex<(u64, Option<Instant>)>,
    /// The hosted service this build joins, when the pod is one of its
    /// own (`of_service`), and when its public list was last read.
    service: std::sync::OnceLock<Service>,
    listed: std::sync::Mutex<Option<Instant>>,
    #[cfg(feature = "unattested")]
    unchecked: bool,
    /// For tests: where the front is, in place of what a hosted pod's
    /// name resolves to.
    #[cfg(feature = "unattested")]
    front: Option<SocketAddr>,
    /// For tests: how many seconds this device's clock is ahead, in its asks.
    #[cfg(feature = "unattested")]
    clock_ahead: std::sync::atomic::AtomicU64,
}

impl Session {
    /// A session for the pod of `config`, with this device's files in
    /// `dir`. Nothing is asked of anyone yet.
    pub fn new(dir: &Path, config: Config, keychain: Arc<dyn Keychain>, device: &str) -> Result<Arc<Self>> {
        let names = Names::system();
        let host = host_client(&names).build().map_err(|e| Error::new("io", e.to_string()))?;
        Ok(Arc::new(Self {
            dir: dir.to_owned(),
            config: std::sync::RwLock::new(config),
            keychain,
            device: device.to_owned(),
            host,
            names,
            account: Mutex::default(),
            refused: std::sync::Mutex::new(None),
            stale: AtomicBool::new(false),
            open: Mutex::default(),
            doubted: AtomicBool::new(false),
            renew: AtomicBool::new(false),
            // An app starting is me opening it.
            present: std::sync::Mutex::new((Instant::now(), None)),
            opened: std::sync::Mutex::new((0, None)),
            service: std::sync::OnceLock::new(),
            listed: std::sync::Mutex::new(None),
            #[cfg(feature = "unattested")]
            unchecked: false,
            #[cfg(feature = "unattested")]
            front: None,
            #[cfg(feature = "unattested")]
            clock_ahead: Default::default(),
        }))
    }

    /// `unchecked`, for a hosted pod whose front is at `front`: its name
    /// isn't looked up.
    #[cfg(feature = "unattested")]
    pub fn unchecked_through(dir: &Path, config: Config, keychain: Arc<dyn Keychain>, device: &str, front: SocketAddr) -> Result<Arc<Self>> {
        let mut session = Self::unchecked(dir, config, keychain, device)?;
        Arc::get_mut(&mut session).expect("just made").front = Some(front);
        Ok(session)
    }

    /// `unchecked`, for a hosted pod whose names `names` looks up, and
    /// whose control plane shows a certificate signed by `root`.
    #[cfg(feature = "unattested")]
    pub fn unchecked_by_name(dir: &Path, config: Config, keychain: Arc<dyn Keychain>, device: &str, names: Names, root: reqwest::Certificate) -> Result<Arc<Self>> {
        let mut session = Self::unchecked(dir, config, keychain, device)?;
        let made = Arc::get_mut(&mut session).expect("just made");
        // No connection kept open: each ask looks the name up.
        made.host = host_client(&names).tls_certs_only([root]).pool_max_idle_per_host(0).build().map_err(|e| Error::new("io", e.to_string()))?;
        made.names = names;
        Ok(session)
    }

    /// For tests: this device's clock is `seconds` ahead in what it asks.
    #[cfg(feature = "unattested")]
    pub fn clock_ahead(&self, seconds: u64) {
        self.clock_ahead.store(seconds, Ordering::Relaxed);
    }

    /// For tests on a computer that is no sandbox: the pod's document
    /// isn't checked (`connect::unchecked`).
    #[cfg(feature = "unattested")]
    pub fn unchecked(dir: &Path, config: Config, keychain: Arc<dyn Keychain>, device: &str) -> Result<Arc<Self>> {
        let mut session = Self::new(dir, config, keychain, device)?;
        Arc::get_mut(&mut session).expect("just made").unchecked = true;
        Ok(session)
    }

    pub fn config(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    /// The hosted service this build joins, said once by the app: a
    /// sandbox of one of its pods that shows an image this device doesn't
    /// know is looked for in the service's public list (`listed`).
    pub fn of_service(&self, service: Service) {
        let _ = self.service.set(service);
    }

    /// The file changed for the same pod (a new image's measurements, after
    /// the operator's `sandbox push`): every client of this session checks the
    /// sandbox again under it at its next use.
    pub fn reconfigure(&self, config: Config) {
        *self.config.write().unwrap() = config;
        self.doubt();
    }

    /// A client for the pod with this device's `token`, once the pod is
    /// running, checked and unlocked. Nothing reaches the pod before that,
    /// the token included.
    pub async fn client(self: &Arc<Self>, token: &str) -> Result<Client> {
        let attested = self.attested().await?;
        Client::attested(&self.config().url(), token, attested.http.clone(), self.clone())
    }

    /// I am at this device (real input, at most every `PRESENT_EVERY`): a
    /// sandbox may be started for me again. The caller then tells the pod
    /// (`Client::present`), which brings a session up if there is none.
    pub fn present(&self) {
        self.present.lock().unwrap().0 = Instant::now();
    }

    /// The pod said its session ended (`Pushed::Ended`): none is started
    /// again until I do something.
    pub fn ended(&self) {
        self.present.lock().unwrap().1 = Some(Instant::now());
        self.doubt();
    }

    /// How many sandboxes this session has opened, and when the last one
    /// began to be asked for; none before the first.
    pub fn opened(&self) -> Option<(u64, Instant)> {
        let (count, at) = *self.opened.lock().unwrap();
        Some((count, at?))
    }

    /// Where this device keeps its files, measurements among them.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether a sandbox may be started now: I was here lately, and since
    /// the last session ended.
    fn may_start(&self) -> bool {
        let (present, ended) = *self.present.lock().unwrap();
        present.elapsed() < PRESENT_FOR && ended.is_none_or(|ended| present > ended)
    }

    /// The connection to the pod's sandbox, running, checked and unlocked:
    /// the one already open, when the host still says it is that sandbox.
    pub async fn attested(&self) -> Result<Arc<Attested>> {
        self.attested_as(false).await
    }

    /// Wakes the pod for a job due (WAKE-3): a sandbox started if none
    /// runs, whether or not I am here, checked and unlocked; then the pod
    /// looks at its jobs at once, and this waits up to `wait` for the runs
    /// it took up. What it took up, and which posted.
    pub async fn wake(self: &Arc<Self>, wait: Duration) -> Result<crate::sync::api::Woken> {
        let attested = self.attested_as(true).await?;
        let token = self.token().ok_or_else(|| Error::new("not_connected", "This device isn't paired with its private pod"))?;
        // No session for the client: a failure isn't to bring another up.
        let woken = Client::attested(&self.config().url(), &token, attested.http.clone(), None)?.wake(wait).await;
        if woken.is_err() {
            self.doubt();
        }
        woken
    }

    /// `attested`, starting a sandbox for a wake whether or not I am here.
    async fn attested_as(&self, wake: bool) -> Result<Arc<Attested>> {
        // Nothing to unlock with, or what the pod refused: nobody is asked.
        let secrets = self.secrets().await?;
        if secrets.password.is_none() && secrets.next.is_none() && secrets.key.is_none() {
            return Err(Error::new(NO_SECRET, "The private pod has no password on this computer yet: set it up, or type it, in settings"));
        }
        if *self.refused.lock().unwrap() == Some(secrets.hash()) {
            return Err(wrong_password());
        }
        let mut open = self.open.lock().await;
        if self.stale.swap(false, Ordering::Relaxed) {
            *open = None;
        }
        let renew = self.renew.swap(false, Ordering::Relaxed);
        let doubted = self.doubted.swap(false, Ordering::Relaxed) || renew;
        let config = self.config();
        if let Some(open) = &*open
            && open.asked.elapsed() < FRESH
            && !doubted
            && open.config == config
        {
            return Ok(open.attested.clone());
        }
        let asked = Instant::now();
        let (granted, address) = self.ask(wake).await.inspect_err(|e| {
            *open = None;
            // The control plane refused the account's key: the password here isn't the account's.
            if e.kind == WRONG_PASSWORD {
                *self.refused.lock().unwrap() = Some(secrets.hash());
            }
        })?;
        let host_took = asked.elapsed();
        if let Some(open) = &mut *open
            && open.boot == granted.boot
            && open.config == config
        {
            open.asked = Instant::now();
            // The network changed: the same sandbox over a connection made
            // and checked again, with nothing to unlock. The old one's
            // kept-open connections go with it, once nothing uses them.
            if renew {
                open.attested = Arc::new(self.connect(address).await.inspect_err(|_| self.renew.store(true, Ordering::Relaxed))?);
            }
            // A role's credentials last hours: the pod gets the new ones
            // by an unlock with the key it already has.
            if open.credentials != granted.credentials.access_key {
                let attested = open.attested.clone();
                let id = granted.credentials.access_key.clone();
                open.keyring = self.unlock(&attested, granted).await?.1;
                open.credentials = id;
            }
            return Ok(open.attested.clone());
        }
        // Another sandbox, or the first: nothing of the old one is kept.
        *open = None;
        let checking = Instant::now();
        let attested = Arc::new(self.connect(address).await?);
        let check_took = checking.elapsed();
        let (boot, credentials) = (granted.boot.clone(), granted.credentials.access_key.clone());
        let (started, start_ms) = (granted.started, granted.start_ms);
        let unlocking = Instant::now();
        let ticket = granted.meter.as_ref().map(|meter| meter.ticket.clone());
        let (unlocked, keyring) = self.unlock(&attested, granted).await.inspect_err(|e| {
            if e.kind == WRONG_PASSWORD {
                *self.refused.lock().unwrap() = Some(secrets.hash());
            }
        })?;
        let unlock_took = unlocking.elapsed();
        // A pod with no devices: this one is its first, whatever token it
        // held before (a pod made again under the same name).
        if let Some(code) = &unlocked.pairing_code {
            let url = self.config().url();
            let paired = Client::attested(&url, "", attested.http.clone(), None)?.pair_with(code, &self.device, ticket.as_deref()).await?;
            pods::add(&self.dir, &url, &paired.device, &paired.token)?;
        }
        {
            let mut opened = self.opened.lock().unwrap();
            *opened = (opened.0 + 1, Some(asked));
        }
        let fields = serde_json::json!({
            "pod": config.pod,
            "boot": boot.chars().take(8).collect::<String>(),
            "started_by_host": started,
            "host_start_ms": start_ms,
            "host_ms": ms(host_took),
            "check_ms": ms(check_took),
            "unlock_ms": ms(unlock_took),
            "key_ms": KEY_MS.load(Ordering::Relaxed),
            "pod_unlock_ms": unlocked.took_ms,
            "paired": unlocked.pairing_code.is_some(),
            "journals": unlocked.journals.len(),
            "memory": unlocked.memory,
            "total_ms": ms(asked.elapsed()),
        });
        let memory = unlocked.memory.map(|m| format!(", {} of {} MB left", m.available_mb, m.total_mb)).unwrap_or_default();
        let line = format!(
            "{} sandbox in {} ms: host {} ms{}, check {} ms, unlock {} ms ({} in the pod, the password's key {} ms), {} journals{memory}",
            if started { "a new" } else { "a running" },
            ms(asked.elapsed()),
            ms(host_took),
            start_ms.map(|ms| format!(" (started in {ms})")).unwrap_or_default(),
            ms(check_took),
            ms(unlock_took),
            unlocked.took_ms.map(|ms| format!("{ms} ms")).unwrap_or_else(|| "?".into()),
            KEY_MS.load(Ordering::Relaxed),
            unlocked.journals.len(),
        );
        measure::record(&self.dir, "session", fields, &line);
        *open = Some(Open { boot, config, attested: attested.clone(), credentials, asked: Instant::now(), keyring });
        Ok(attested)
    }

    /// The pod refused this device's token: its access was removed when
    /// the password was replaced on another device (or never was). The
    /// next use unlocks again, and pairs again with the new password.
    pub fn token_refused(&self) {
        self.stale.store(true, Ordering::Relaxed);
    }

    /// Whether the pod refused what this device keeps: its password was
    /// replaced on another device, or is wrong.
    pub fn password_refused(&self) -> bool {
        self.refused.lock().unwrap().is_some()
    }

    /// The next use checks and unlocks the sandbox again, even the one that
    /// runs: to try what the keychain holds now.
    pub async fn reopen(&self) {
        *self.open.lock().await = None;
        *self.refused.lock().unwrap() = None;
    }

    /// The device's network changed (a tunnel's end, Wi-Fi to mobile): the
    /// connections kept open to the sandbox belong to a path that may be
    /// gone, and a request sent into one waits out its whole time. The
    /// next use asks for the session and connects again; a sandbox that
    /// still runs isn't unlocked again.
    pub fn network_changed(&self) {
        self.renew.store(true, Ordering::Relaxed);
    }

    /// A request to the pod didn't reach it: the sandbox may be gone, so
    /// the host is asked at the next use, however lately it was.
    pub fn doubt(&self) {
        self.doubted.store(true, Ordering::Relaxed);
    }

    /// Asks the host for the pod's session; where its router is. `wake`:
    /// for a job due, a sandbox is started whether or not I am here.
    async fn ask(&self, wake: bool) -> Result<(Granted, SocketAddr)> {
        let config = self.config();
        if let Some(control) = &config.control {
            return self.ask_control(&config, control, wake).await;
        }
        // The credentials come back over this: a private network only.
        client::check_transport(&config.host).await?;
        let base = client::parse_address(&config.host)?;
        let host = base.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_owned();
        let unreachable = |why: String| Error::new("offline", format!("Could not reach the private pod's host at {}: {why}", config.host.trim_end_matches('/')));
        let address = tokio::net::lookup_host((host.as_str(), ROUTE_PORT)).await.ok().and_then(|mut found| found.next()).ok_or_else(|| unreachable("no such address".into()))?;
        let url = format!("{}/session", config.host.trim_end_matches('/'));
        let response = self.host.post(url).json_body(&Ask { pod: &config.pod, start: wake || self.may_start(), wake }).send().await.map_err(|e| unreachable(cause(&e)))?;
        let status = response.status();
        let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
        if !status.is_success() {
            let said = serde_json::from_slice::<serde_json::Value>(&body).ok();
            if said.as_ref().is_some_and(|said| said["kind"] == ASLEEP) {
                return Err(Error::new("offline", ASLEEP_MESSAGE));
            }
            if said.as_ref().is_some_and(|said| said["kind"].as_str().is_some_and(|kind| FULL.contains(&kind))) {
                return Err(Error::new("offline", FULL_MESSAGE));
            }
            let said = said.and_then(|v| v["message"].as_str().map(str::to_owned));
            return Err(Error::new("private_pod", format!("The private pod's host gave no session: {}", said.unwrap_or_else(|| status.to_string()))));
        }
        let granted: Granted = serde_json::from_slice(&body).map_err(|_| Error::new("private_pod", "The private pod's host answered something else than a session"))?;
        let address = SocketAddr::new(address.ip(), granted.port.unwrap_or(ROUTE_PORT));
        Ok((granted, address))
    }

    /// Asks a hosted pod's control plane for its session, by an ask signed
    /// with the account's key; where the front is, by the pod's name. An
    /// ask refused for its time is made once more at the control plane's
    /// (account.rs, `Refused::Time`): a device's clock may be off.
    async fn ask_control(&self, config: &Config, control: &Control, wake: bool) -> Result<(Granted, SocketAddr)> {
        // The credentials come back over this: https, but for a private network.
        client::check_transport(&control.address).await?;
        let unreachable = |why: String| Error::new("offline", format!("Could not reach the private pod's control plane at {}: {why}", control.address));
        let key = self.account_key(config, control).await?;
        let start = wake || self.may_start();
        #[allow(unused_mut)]
        let mut at = SystemTime::now();
        #[cfg(feature = "unattested")]
        {
            at += Duration::from_secs(self.clock_ahead.load(Ordering::Relaxed));
        }
        let mut again = true;
        let granted: Granted = loop {
            let signed = key.sign(&account::Ask::session_at(&config.pod, start, wake, at));
            let response = self.host.post(format!("{}/session", control.address)).json_body(&signed).send().await.map_err(|e| unreachable(cause(&e)))?;
            self.names.answered(response.url(), response.remote_addr());
            let status = response.status();
            let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
            if status.is_success() {
                break serde_json::from_slice(&body).map_err(|_| Error::new("private_pod", "The private pod's control plane answered something else than a session"))?;
            }
            let said = serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default();
            match said["kind"].as_str() {
                Some(ASLEEP) => return Err(Error::new("offline", ASLEEP_MESSAGE)),
                Some(kind) if FULL.contains(&kind) => return Err(Error::new("offline", FULL_MESSAGE)),
                // Asked too often from this network (the control plane's
                // limits by address): out of reach for now, tried again.
                Some(TOO_MANY) => return Err(Error::new("offline", said["message"].as_str().unwrap_or(TOO_MANY_MESSAGE).to_owned())),
                // The control plane answers and can't start the pod (no host
                // of its answers, or one failed to): a pod out of reach,
                // waited for and asked for again like any, in its words.
                Some("down") => return Err(Error::new("offline", said["message"].as_str().unwrap_or("The service can't start your pod just now").to_owned())),
                Some("time") if again && said["now"].as_u64().is_some() => {
                    at = UNIX_EPOCH + Duration::from_secs(said["now"].as_u64().unwrap_or_default());
                    again = false;
                }
                // No such account, or not its key: one answer for both.
                Some("refused") => {
                    *self.account.lock().await = None;
                    return Err(Error::new(WRONG_PASSWORD, format!("The password on this computer isn't the one of the account {}: type the current one in settings", config.pod)));
                }
                Some("suspended") => return Err(Error::new(SUSPENDED, said["message"].as_str().unwrap_or("This account is suspended: its pod isn't started").to_owned())),
                // The rest is said in words written for the person.
                _ => return Err(Error::new("private_pod", said["message"].as_str().map(str::to_owned).unwrap_or_else(|| format!("The private pod's control plane gave no session: {status}")))),
            }
        };
        #[cfg(feature = "unattested")]
        if let Some(front) = self.front {
            return Ok((granted, front));
        }
        let name = format!("{}.{}", config.pod, control.domain);
        let port = granted.port.unwrap_or(ROUTE_PORT);
        let address = self.names.find(&name).await.ok().and_then(|found| found.first().copied()).ok_or_else(|| Error::new("offline", format!("Could not reach the private pod: {name} isn't a name that is found")))?;
        Ok((granted, SocketAddr::new(address, port)))
    }

    /// Whether this pod's service may share a note on the web: a hosted
    /// pod's, which has a control plane (docs/epics/share-note.md).
    pub fn shares(&self) -> bool {
        self.config().control.is_some()
    }

    /// Asks the control plane, by an ask signed with the account's key, for
    /// a new share of a note (`share`: none; its answer has `id`, `token`
    /// and `link`), or for the account's share `share` to stop. An ask
    /// refused for its time is made once more at the control plane's, as a
    /// session's is.
    pub async fn share_ask(&self, share: Option<&str>) -> Result<serde_json::Value> {
        let config = self.config();
        let Some(control) = &config.control else {
            return Err(Error::new("not_offered", "Notes are shared on the web from a hosted pod only"));
        };
        client::check_transport(&control.address).await?;
        let unreachable = |why: String| Error::new("offline", format!("Could not reach the service to share the note: {why}"));
        let key = self.account_key(&config, control).await?;
        let path = if share.is_some() { "share/stop" } else { "share" };
        let mut at = SystemTime::now();
        let mut again = true;
        loop {
            let signed = key.sign(&account::Ask::share_at(&config.pod, share, at));
            let response = self.host.post(format!("{}/{path}", control.address)).json_body(&signed).send().await.map_err(|e| unreachable(cause(&e)))?;
            self.names.answered(response.url(), response.remote_addr());
            let status = response.status();
            let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
            let said = serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default();
            if status.is_success() {
                return Ok(said);
            }
            match said["kind"].as_str() {
                Some("time") if again && said["now"].as_u64().is_some() => {
                    at = UNIX_EPOCH + Duration::from_secs(said["now"].as_u64().unwrap_or_default());
                    again = false;
                }
                Some(TOO_MANY) => return Err(Error::new("offline", said["message"].as_str().unwrap_or(TOO_MANY_MESSAGE).to_owned())),
                Some("refused") => {
                    *self.account.lock().await = None;
                    return Err(Error::new(WRONG_PASSWORD, format!("The password on this computer isn't the one of the account {}: type the current one in settings", config.pod)));
                }
                // A service that shares nothing, an account that shares its most, a suspended one: in its words.
                Some(kind @ ("not_offered" | "full" | "suspended")) => return Err(Error::new(if kind == "suspended" { SUSPENDED } else { "share" }, said["message"].as_str().unwrap_or("The note can't be shared").to_owned())),
                _ => return Err(Error::new("share", said["message"].as_str().map(str::to_owned).unwrap_or_else(|| format!("The service didn't share the note: {status}")))),
            }
        }
    }

    /// The account's key, from what this device keeps: the password, or
    /// the one a new pod is being set up with. Its salt is the account's,
    /// asked of the control plane by the pod's name.
    async fn account_key(&self, config: &Config, control: &Control) -> Result<Arc<account::Key>> {
        #[derive(Deserialize)]
        struct SaltOf {
            salt: String,
            kdf: password::Kdf,
        }
        let secrets = self.secrets().await?;
        let mut kept = self.account.lock().await;
        if let Some((hash, key)) = &*kept
            && *hash == secrets.hash()
        {
            return Ok(key.clone());
        }
        let Some(password) = secrets.password.clone().or(secrets.next.clone()) else {
            return Err(Error::new(NO_SECRET, "The private pod has no password on this computer yet: set it up, or type it, in settings"));
        };
        let unreachable = |why: String| Error::new("offline", format!("Could not reach the private pod's control plane at {}: {why}", control.address));
        let response = self.host.get(format!("{}/salt/{}", control.address, config.pod)).send().await.map_err(|e| unreachable(cause(&e)))?;
        self.names.answered(response.url(), response.remote_addr());
        let status = response.status();
        let body = response.bytes().await.map_err(|e| unreachable(cause(&e)))?;
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::new("offline", TOO_MANY_MESSAGE));
        }
        let salt_of: SaltOf = serde_json::from_slice(&body).ok().filter(|_| status.is_success()).ok_or_else(|| Error::new("private_pod", format!("The private pod's control plane gave no salt for the account: {status}")))?;
        let key = Arc::new(account_key(password, salt_of.salt, salt_of.kdf).await?);
        *kept = Some((secrets.hash(), key.clone()));
        Ok(key)
    }

    /// Connects and checks the sandbox. A hosted pod's image this device
    /// doesn't know is looked for in the public list, and the sandbox
    /// checked again if it is there (`listed`). In a build with
    /// `host-vouches`, an image this device doesn't know, but its host lists
    /// as pushed, is taken and checked again (for development: `known_by_host`).
    ///
    /// A hosted pod that proved itself has its address kept, for a lookup
    /// that fails (names.rs).
    async fn connect(&self, address: SocketAddr) -> Result<Attested> {
        let attested = self.connect_known(address).await?;
        let config = self.config();
        if let Some(control) = &config.control {
            self.names.keep(&format!("{}.{}", config.pod, control.domain), address.ip());
        }
        Ok(attested)
    }

    async fn connect_known(&self, address: SocketAddr) -> Result<Attested> {
        let refused = |e: connect::Error| match e {
            connect::Error::Unreachable(why) => Error::new("offline", format!("Could not reach the private pod: {why}")),
            connect::Error::Refused(refused) => Error::new(UNTRUSTED, format!("The private pod isn't trusted, and was sent nothing: {refused}")),
        };
        #[cfg(feature = "unattested")]
        if self.unchecked {
            return connect::unchecked(&self.config().url(), Some(address)).await.map_err(refused);
        }
        match self.connect_checked(address).await {
            Err(connect::Error::Refused(unknown @ (super::Refused::Image(_) | super::Refused::Devices(_)))) if self.listed(&unknown).await => self.connect_checked(address).await.map_err(refused),
            #[cfg(feature = "host-vouches")]
            Err(connect::Error::Refused(super::Refused::Image(pcr0))) if self.known_by_host(&pcr0).await => self.connect_checked(address).await.map_err(refused),
            other => other.map_err(refused),
        }
    }

    async fn connect_checked(&self, address: SocketAddr) -> std::result::Result<Attested, connect::Error> {
        let config = self.config();
        let url = config.url();
        let images: Vec<Vec<u8>> = config.images.iter().filter_map(|image| from_hex(image)).collect();
        let devices = from_hex(&config.devices).unwrap_or_default();
        connect::connect(&connect::Pod { url: &url, address: Some(address), images: &images, devices: &devices }).await
    }

    /// Whether the sandbox this device `refused`, for an image or devices
    /// it doesn't know, is one the public list holds (docs/epics/
    /// beta-trust-chain.md, TRUST-3): then the device's file takes it
    /// (`Published::take`), and the sandbox is checked again under it. So a
    /// new image is taken with no new build of the app and no code scanned
    /// again, and only one that everyone can see was listed. Only for a
    /// pod of the service this build joins, and the list read at most once
    /// a minute: until then, and when it can't be read, the refusal stands.
    async fn listed(&self, refused: &super::Refused) -> bool {
        let Some(service) = self.service.get() else { return false };
        let config = self.config();
        if !service.serves(&config) || service.list.is_none() {
            return false;
        }
        {
            let mut read = self.listed.lock().unwrap();
            if read.is_some_and(|at| at.elapsed() < LIST_EVERY) {
                return false;
            }
            *read = Some(Instant::now());
        }
        let published = match service.published().await {
            Ok(published) => published,
            Err(why) => {
                eprintln!("todayd: the list of good images couldn't be read: {why}");
                return false;
            }
        };
        let Some(config) = published.take(&config, refused) else { return false };
        if let Err(e) = config.write(&self.dir) {
            eprintln!("todayd: could not keep the image the list holds: {}", e.message);
            return false;
        }
        eprintln!("todayd: the pod's image {}… is on the list of good images, and is now trusted for this device's pod", &config.images[0][..config.images[0].len().min(8)]);
        *self.config.write().unwrap() = config;
        true
    }

    /// For development only, while every device reaches its pod over the
    /// tailnet (the developer, 2026-11-21: "I don't want to scan again"):
    /// the image `pcr0` this device refused is taken if the host lists it
    /// as the one `sandbox push` last vouched for (`GET /known/<pod>`), with
    /// the same devices, and written into this device's file. It lets the
    /// host vouch for its own image, which the attestation exists to refuse:
    /// to drop before anyone else's pod, when the good images ship with the
    /// app. Only a host on the tailnet is asked.
    ///
    /// In no build unless asked for (the feature `host-vouches`, which no
    /// app's or pod's Cargo.toml turns on; the security review, 2026-11-28).
    #[cfg(feature = "host-vouches")]
    async fn known_by_host(&self, pcr0: &str) -> bool {
        #[derive(Deserialize)]
        struct Known {
            images: Vec<String>,
            devices: String,
        }
        let config = self.config();
        // Never for a hosted pod: nobody vouches for its image but the app's own list.
        if config.control.is_some() || !on_tailnet(&config.host) {
            return false;
        }
        let url = format!("{}/known/{}", config.host.trim_end_matches('/'), config.pod);
        let known = match self.host.get(url).timeout(Duration::from_secs(10)).send().await {
            Ok(response) if response.status().is_success() => response.bytes().await.ok().and_then(|body| serde_json::from_slice::<Known>(&body).ok()),
            _ => None,
        };
        let Some(known) = known else { return false };
        let pcr0 = pcr0.to_ascii_lowercase();
        if !known.images.iter().any(|image| image.eq_ignore_ascii_case(&pcr0)) || !known.devices.eq_ignore_ascii_case(&config.devices) {
            return false;
        }
        // The newest first; the last few kept, so an image switched back to still opens.
        let mut images = vec![pcr0.clone()];
        images.extend(config.images.iter().filter(|image| !image.eq_ignore_ascii_case(&pcr0)).take(3).cloned());
        let config = Config { images, ..config };
        if let Err(e) = config.write(&self.dir) {
            eprintln!("todayd: could not keep the image the host listed: {}", e.message);
            return false;
        }
        eprintln!("todayd: took the private pod's image {}… as its host lists it (development only)", &pcr0[..pcr0.len().min(8)]);
        *self.config.write().unwrap() = config;
        true
    }

    /// Whether the pod has a password already (a keyring in its store):
    /// asked of its sandbox, started and checked, with nothing unlocked and
    /// nothing of this device's sent. For a device joining the pod: a new
    /// pod's password is made, one that has a password is entered (the
    /// developer, 2026-11-20: settings offered both, and left it to me to
    /// know which).
    ///
    /// A hosted pod always has one: its account was made from it, and
    /// nothing can be asked for it without it (a session's ask is signed
    /// with the key the password makes), so nothing is asked.
    pub async fn has_password(&self) -> Result<bool> {
        if self.config().control.is_some() {
            return Ok(true);
        }
        let (granted, address) = self.ask(false).await?;
        let attested = self.connect(address).await?;
        let store = Place { bucket: granted.store.bucket, region: granted.store.region, prefix: self.config().prefix, room: granted.store.room };
        let info = unlock::keyring(&attested, &self.config().url(), &unlock::Ask { store, credentials: granted.credentials, meter: granted.meter })
            .await
            .map_err(|refused| Error::new("private_pod", format!("The private pod didn't say whether it has a password: {refused}")))?;
        Ok(info.is_some())
    }

    /// Unlocks the sandbox with what this device keeps: the password, or
    /// a new one confirmed and not yet taken, or the key from before
    /// passwords.
    /// Its answer, and the keyring as it then is.
    async fn unlock(&self, attested: &Attested, granted: Granted) -> Result<(unlock::Unlocked, Option<password::Info>)> {
        let secrets = self.secrets().await?;
        let url = self.config().url();
        let store = Place { bucket: granted.store.bucket, region: granted.store.region, prefix: self.config().prefix, room: granted.store.room };
        let ask = Unlock {
            key: None,
            plain: false,
            password: None,
            create: false,
            generation: self.generation(),
            pair: true,
            token: self.token(),
            store: store.clone(),
            credentials: granted.credentials.clone(),
            seen: self.seen(),
            time_zone: iana_time_zone::get_timezone().ok(),
            meter: granted.meter.clone(),
        };
        let not_unlocked = |refused: unlock::Refusal| {
            let kind = if refused.kind == unlock::WRONG_PASSWORD { WRONG_PASSWORD } else { "private_pod" };
            Error::new(kind, format!("The private pod wasn't unlocked: {refused}"))
        };
        if secrets.password.is_none() && secrets.next.is_none() {
            let Some(key) = secrets.key else {
                return Err(Error::new(NO_SECRET, "The private pod has no password on this computer yet: set it up, or type it, in settings"));
            };
            return unlock::unlock(attested, &url, &Unlock { key: Some(key), ..ask }).await.map(|unlocked| (unlocked, None)).map_err(|refused| match refused.kind.as_str() {
                unlock::WRONG_PASSWORD => Error::new(WRONG_PASSWORD, "The private pod's key is kept under a password now: type the password in settings"),
                _ => not_unlocked(refused),
            });
        }
        let info = unlock::keyring(attested, &url, &unlock::Ask { store, credentials: granted.credentials, meter: granted.meter }).await.map_err(not_unlocked)?;
        let Some(info) = info else {
            // No keyring: a new pod, set up from this device with the new
            // password; or a pod of before passwords, whose key is still
            // here until the password is set (`set_password`).
            if let (Some(next), None, None) = (&secrets.next, &secrets.password, &secrets.key) {
                let made = derived(next.clone(), password::new_salt(), password::KDF).await?;
                let info = password::Info { generation: 1, salt: made.salt.clone(), kdf: made.kdf };
                let unlocked = unlock::unlock(attested, &url, &Unlock { password: Some(made), create: true, ..ask }).await.map_err(not_unlocked)?;
                self.taken(&unlocked, true).await?;
                return Ok((unlocked, Some(info)));
            }
            if let Some(key) = secrets.key {
                return unlock::unlock(attested, &url, &Unlock { key: Some(key), ..ask }).await.map(|unlocked| (unlocked, None)).map_err(not_unlocked);
            }
            return Err(Error::new("private_pod", "The private pod keeps no journal under a password: it is another pod, or its bucket was emptied"));
        };
        // The password, then the new one: a replacement whose answer was
        // lost has the new one in the pod and the old one here.
        let tries = [(secrets.password, false), (secrets.next, true)];
        for (password, next) in tries.into_iter().filter_map(|(p, next)| Some((p?, next))) {
            let made = derived(password, info.salt.clone(), info.kdf).await?;
            match unlock::unlock(attested, &url, &Unlock { password: Some(made), ..ask.clone() }).await {
                Ok(unlocked) => {
                    self.taken(&unlocked, next).await?;
                    return Ok((unlocked, Some(info)));
                }
                Err(refused) if refused.kind == unlock::WRONG_PASSWORD => continue,
                Err(refused) => return Err(not_unlocked(refused)),
            }
        }
        Err(wrong_password())
    }

    /// The pod was unlocked: the generation it said is remembered, and a
    /// new password it took becomes the password.
    async fn taken(&self, unlocked: &unlock::Unlocked, next: bool) -> Result<()> {
        if let Some(generation) = unlocked.generation {
            self.remember_generation(generation)?;
        }
        if next {
            let keychain = self.keychain.clone();
            tokio::task::spawn_blocking(move || keychain.promote()).await.map_err(|e| Error::new("io", e.to_string()))??;
        }
        Ok(())
    }

    async fn secrets(&self) -> Result<Secrets> {
        let keychain = self.keychain.clone();
        tokio::task::spawn_blocking(move || keychain.read()).await.map_err(|e| Error::new("io", e.to_string()))?
    }

    /// Puts the pod's journal under `password`, which the caller has put
    /// in the keychain as the next one: for a new pod, the keyring is made
    /// by the unlock; for one kept under a key or another password, a new
    /// keyring entry replaces the old, and every other device's access is
    /// removed when it replaces a password. Replacing one needs `current`,
    /// which the pod checks. The keyring's generation now.
    pub async fn set_password(&self, password: &str, current: Option<&str>) -> Result<u64> {
        if current.is_some_and(|current| password::same(current, password)) {
            return Err(Error::new("invalid", "That's the current password: choose another"));
        }
        let secrets = self.secrets().await?;
        if secrets.next.as_deref() != Some(password) {
            return Err(Error::new("private_pod", "The new password isn't in this computer's keychain"));
        }
        self.present();
        if secrets.password.is_none() && secrets.key.is_none() {
            self.attested().await?;
            return Ok(self.generation());
        }
        // The control plane keeps the account's key from the old password,
        // and has no way yet to take a new one (docs/epics/beta-accounts.md,
        // Q2): a new keyring here would lock the account out of its pod.
        if self.config().control.is_some() {
            let keychain = self.keychain.clone();
            let _ = tokio::task::spawn_blocking(move || keychain.forget_next()).await;
            return Err(Error::new(HOSTED_PASSWORD, HOSTED_PASSWORD_MESSAGE));
        }
        // Until the request is sent, a failure surely changed nothing: the
        // new password goes from the keychain, and the old one is all
        // there is. Sent with no answer, it may have been taken: kept, and
        // the next unlock finds out which opens the pod.
        let unsent = async |e: Error| {
            let keychain = self.keychain.clone();
            let _ = tokio::task::spawn_blocking(move || keychain.forget_next()).await;
            e
        };
        let attested = match self.attested().await {
            Ok(attested) => attested,
            Err(e) => return Err(unsent(e).await),
        };
        let url = self.config().url();
        let Some(token) = self.token() else {
            return Err(unsent(Error::new("not_connected", "This computer isn't paired with its private pod")).await);
        };
        let keyring = self.open.lock().await.as_ref().and_then(|open| open.keyring.clone());
        let current = match (&keyring, current) {
            (Some(info), Some(current)) => match derived(current.to_owned(), info.salt.clone(), info.kdf).await {
                Ok(made) => Some(made.key),
                Err(e) => return Err(unsent(e).await),
            },
            (Some(_), None) => return Err(unsent(Error::new(WRONG_PASSWORD, "The current password is needed to replace it")).await),
            (None, _) => None,
        };
        let made = match derived(password.to_owned(), password::new_salt(), password::KDF).await {
            Ok(made) => made,
            Err(e) => return Err(unsent(e).await),
        };
        let new = password::Info { generation: 0, salt: made.salt.clone(), kdf: made.kdf };
        let ask = unlock::SetPassword { new: made, current };
        let replaced = match unlock::set_password(&attested, &url, &token, &ask).await {
            Ok(replaced) => replaced,
            Err(refused) if refused.kind == "offline" => {
                return Err(Error::new(UNANSWERED, format!("The pod didn't answer ({refused}): the new password may or may not be taken. Keep both saved; the next time the pod is reached, this computer finds out which one opens it")));
            }
            Err(refused) => {
                let kind = if refused.kind == unlock::WRONG_PASSWORD { WRONG_PASSWORD } else { "private_pod" };
                return Err(unsent(Error::new(kind, format!("The password wasn't set: {refused}"))).await);
            }
        };
        self.remember_generation(replaced.generation)?;
        if let Some(open) = &mut *self.open.lock().await {
            open.keyring = Some(password::Info { generation: replaced.generation, ..new });
        }
        let keychain = self.keychain.clone();
        tokio::task::spawn_blocking(move || keychain.promote()).await.map_err(|e| Error::new("io", e.to_string()))??;
        Ok(replaced.generation)
    }

    /// This device's token for its private pod, once paired.
    fn token(&self) -> Option<String> {
        let url = self.config().url();
        let pod = pods::list(&self.dir).into_iter().find(|pod| pod.address == url)?;
        pods::token(&self.dir, &pod.id)
    }

    /// The last keyring generation this device saw of its pod; 0 for none.
    pub fn generation(&self) -> u64 {
        let known: BTreeMap<String, u64> = fs::read(self.dir.join(GENERATIONS)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        known.get(&self.config().url()).copied().unwrap_or(0)
    }

    fn remember_generation(&self, generation: u64) -> Result<()> {
        let path = self.dir.join(GENERATIONS);
        let mut known: BTreeMap<String, u64> = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let entry = known.entry(self.config().url()).or_default();
        if *entry >= generation {
            return Ok(());
        }
        *entry = generation;
        crate::journal::atomic_write(&path, &serde_json::to_vec_pretty(&known).expect("serializes")).map_err(|e| Error::new("io", e.to_string()))
    }

    /// The last rev this device saw of each journal it follows on the pod:
    /// what its syncs remember (state.rs). A pod shown an older copy than
    /// that refuses to serve it.
    fn seen(&self) -> BTreeMap<String, u64> {
        let Some(pod) = pods::list(&self.dir).into_iter().find(|pod| pod.address == self.config().url()) else {
            return BTreeMap::new();
        };
        let id = |key: &str, state: &state::State| state.journal_id.clone().or_else(|| settings::is_id(key).then(|| key.to_owned()));
        pods::journals(&self.dir, &pod.id).iter().filter(|(_, state)| state.rev > 0).filter_map(|(key, state)| Some((id(key, state)?, state.rev))).collect()
    }
}

/// Whether `host` (`http://<address>:7540`) is on the tailnet: an address
/// in 100.64.0.0/10, or a name under `.ts.net`.
#[cfg(any(test, feature = "host-vouches"))]
fn on_tailnet(host: &str) -> bool {
    let Ok(url) = client::parse_address(host) else { return false };
    let name = url.host_str().unwrap_or_default();
    match name.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]),
        Err(_) => name.ends_with(".ts.net"),
    }
}

fn wrong_password() -> Error {
    Error::new(WRONG_PASSWORD, "The private pod's password on this computer doesn't open it: it was replaced on another device, or it is wrong. Type the current one in settings")
}

impl Secrets {
    /// To know them again, without keeping them.
    fn hash(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for part in [&self.password, &self.next, &self.key] {
            hash.update(part.as_deref().unwrap_or("\u{0}").as_bytes());
            hash.update([0xff]);
        }
        hash.finalize().into()
    }
}

/// The key made from `password`, off the async threads (password.rs).
async fn derived(password: String, salt: String, kdf: password::Kdf) -> Result<password::Made> {
    let started = Instant::now();
    let made = tokio::task::spawn_blocking(move || password::derive(&password, &salt, kdf)).await.map_err(|e| Error::new("io", e.to_string()))?.map_err(|why| Error::new("private_pod", why));
    KEY_MS.store(ms(started.elapsed()), Ordering::Relaxed);
    made
}

/// The account's key made from `password`, off the async threads (account.rs).
async fn account_key(password: String, salt: String, kdf: password::Kdf) -> Result<account::Key> {
    tokio::task::spawn_blocking(move || account::Key::from_password(&password, &salt, kdf)).await.map_err(|e| Error::new("io", e.to_string()))?.map_err(|why| Error::new("private_pod", why))
}

/// How long the last key took to make from a password (Argon2id), for the
/// session's measurement: the phone's time is the one in question.
static KEY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The client for the host or the control plane, its names looked up by
/// `names`.
fn host_client(names: &Names) -> reqwest::ClientBuilder {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(HOST_WAIT).no_proxy().dns_resolver(names.clone())
}

/// `json` without reqwest's feature for it: the core's client is built
/// with as little as it needs.
trait JsonBody {
    fn json_body<T: Serialize>(self, body: &T) -> Self;
}

impl JsonBody for reqwest::RequestBuilder {
    fn json_body<T: Serialize>(self, body: &T) -> Self {
        self.header(reqwest::header::CONTENT_TYPE, "application/json").body(serde_json::to_vec(body).expect("serializes"))
    }
}

fn cause(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "it took too long to answer".into();
    }
    let mut inner: &dyn std::error::Error = e;
    while let Some(source) = inner.source() {
        inner = source;
    }
    inner.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_host_on_the_tailnet_is_asked_for_its_images() {
        assert!(on_tailnet("http://100.64.12.3:7540"));
        assert!(on_tailnet("http://pod-host-1.tail0a1b2c.ts.net:7540"));
        assert!(!on_tailnet("http://192.168.1.5:7540") && !on_tailnet("https://pods.example.com") && !on_tailnet("http://100.200.0.1:7540"));
    }

    #[test]
    fn a_pods_name_typed_on_another_device_becomes_its_pod_and_nothing_else_does() {
        let dir = tempfile::tempdir().unwrap();
        let service = Service::parse(r#"{ "control": "https://api.todayd.app", "images": ["0a0b"], "devices": "0c" }"#).unwrap();
        for wrong in ["", "maple", "maple harbor", "maple-", "-harbor", "maple-harbor-two", "maple-h4rbor", "https://maple-harbor.todayd.app"] {
            assert_eq!(enter(dir.path(), &service, wrong).unwrap_err().kind, "invalid", "{wrong}");
            assert!(pods::manifest(dir.path()).is_none(), "{wrong}");
        }
        // As typed from where it was saved: capitals and spaces around it are no difference.
        let config = enter(dir.path(), &service, " Maple-Harbor ").unwrap();
        assert_eq!((config.pod.as_str(), config.prefix.as_str()), ("maple-harbor", "pods/maple-harbor"));
        assert_eq!(config.url(), "https://maple-harbor.todayd.app");
        assert_eq!(Config::read(dir.path()).unwrap().unwrap(), config);
        // One pod per device.
        assert!(enter(dir.path(), &service, "quiet-orbit").unwrap_err().message.contains("maple-harbor already"));
    }

    #[test]
    fn a_new_build_has_a_device_on_the_service_trust_its_newest_image() {
        let dir = tempfile::tempdir().unwrap();
        let service = |images: &str, devices: &str| Service::parse(&format!(r#"{{ "control": "https://api.todayd.app", "images": {images}, "devices": "{devices}" }}"#)).unwrap();
        let read = || Config::read(dir.path()).unwrap().unwrap();
        // No pod: nothing to change.
        assert!(!service(r#"["0a"]"#, "0c").trust(dir.path()).unwrap());
        assert!(pods::manifest(dir.path()).is_none());
        // Joined on an older build, with the images of its day.
        enter(dir.path(), &service(r#"["04", "03", "02", "01"]"#, "0c"), "maple-harbor").unwrap();
        // The same build again, and one older than the file: as it was.
        assert!(!service(r#"["04", "03", "02", "01"]"#, "0c").trust(dir.path()).unwrap());
        assert!(!service(r#"["03", "02", "01"]"#, "0c").trust(dir.path()).unwrap());
        assert_eq!(read().images, ["04", "03", "02", "01"]);
        // A build after two pushes: its newest first, the last three of the file's kept.
        assert!(service(r#"["06", "05", "04", "03"]"#, "0c").trust(dir.path()).unwrap());
        let config = read();
        assert_eq!((config.images.as_slice(), config.pod.as_str(), config.prefix.as_str()), (["06", "04", "03", "02"].map(String::from).as_slice(), "maple-harbor", "pods/maple-harbor"));
        // The devices a sandbox boots with, changed alone.
        assert!(service(r#"["06"]"#, "0d").trust(dir.path()).unwrap());
        assert_eq!((read().images, read().devices), (config.images, "0d".to_owned()));
        // A pod of another service, and one I host myself, keep their own lists.
        let other = Service::parse(r#"{ "control": "https://api.elsewhere.example", "images": ["0f"], "devices": "0d" }"#).unwrap();
        assert!(!other.trust(dir.path()).unwrap());
        fs::write(dir.path().join(pods::FILE_NAME), r#"{ "version": 1, "pod": { "name": "test", "address": "https://test.pods.todayd.example", "access": { "kind": "aws-nitro", "host": "http://100.64.0.7:7540", "prefix": "me", "images": ["0a0b"], "devices": "0c" } } }"#).unwrap();
        assert!(!service(r#"["06"]"#, "0d").trust(dir.path()).unwrap());
        assert_eq!(read().images, ["0a0b"]);
    }

    /// A host that answers every request with `response`, whole.
    async fn answering(response: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut asked = [0u8; 2048];
                let _ = stream.read(&mut asked).await;
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        format!("http://{address}/images.json")
    }

    fn ok(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    /// A measurement: `byte`, 48 times, in hex.
    fn measured(byte: u8) -> String {
        super::super::hex(&[byte; 48])
    }

    fn list_of(images: &[u8], devices: u8) -> String {
        let images: Vec<String> = images.iter().map(|image| format!(r#"{{ "pcr0": "{}", "commit": "c50431d", "listed": "2026-12-16" }}"#, measured(*image))).collect();
        format!(r#"{{ "images": [{}], "devices": "{}" }}"#, images.join(", "), measured(devices))
    }

    fn service_with(list: Option<String>, images: &[u8], devices: u8) -> Service {
        Service { control: "https://api.todayd.app".into(), domain: None, images: images.iter().map(|image| measured(*image)).collect(), devices: measured(devices), list }
    }

    #[test]
    fn the_list_is_held_to_measurements_and_takes_only_what_it_holds() {
        assert!(Published::parse(b"<html>").is_err());
        assert!(Published::parse(br#"{ "images": [], "devices": "0c" }"#).is_err());
        assert!(Published::parse(br#"{ "images": [{ "pcr0": "0a" }], "devices": "0c" }"#).is_err());
        assert!(Published::parse(format!(r#"{{ "images": [{{ "pcr0": "{}" }}], "devices": "0c" }}"#, measured(1)).as_bytes()).is_err());
        let list = Published::parse(list_of(&[6, 5], 0xd).as_bytes()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let config = enter(dir.path(), &service_with(None, &[4, 3, 2, 1], 0xc), "maple-harbor").unwrap();
        // An image the list holds: first, the last three of the file's own kept, the list's devices.
        let taken = list.take(&config, &super::super::Refused::Image(measured(5).to_ascii_uppercase())).unwrap();
        assert_eq!((taken.images, taken.devices, taken.pod), ([5, 4, 3, 2].map(measured).to_vec(), measured(0xd), config.pod.clone()));
        // One it doesn't hold, and devices that aren't its own: nothing.
        assert_eq!(list.take(&config, &super::super::Refused::Image(measured(7))), None);
        assert_eq!(list.take(&config, &super::super::Refused::Devices(measured(0xe))), None);
        // Its devices, under an image the device knows: the devices alone.
        let taken = list.take(&config, &super::super::Refused::Devices(measured(0xd))).unwrap();
        assert_eq!((taken.images, taken.devices), (config.images.clone(), measured(0xd)));
        // Nothing else a sandbox is refused for is the list's to answer.
        assert_eq!(list.take(&config, &super::super::Refused::DebugMode), None);
    }

    #[tokio::test]
    async fn the_list_is_read_from_the_address_the_build_names_and_nowhere_else() {
        let good = answering(ok(&list_of(&[6, 5], 0xd))).await;
        let list = service_with(Some(good.clone()), &[4], 0xc).published().await.unwrap();
        assert_eq!((list.images.len(), list.images[0].pcr0.clone(), list.devices), (2, measured(6), measured(0xd)));
        // A build that names none.
        assert!(service_with(None, &[4], 0xc).published().await.is_err());
        // A redirect, to a list that would parse: not followed.
        let redirect = answering(format!("HTTP/1.1 302 Found\r\nLocation: {good}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")).await;
        assert!(service_with(Some(redirect), &[4], 0xc).published().await.unwrap_err().contains("302"));
        // Not found, something that isn't a list, and more than a list.
        let missing = answering("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()).await;
        assert!(service_with(Some(missing), &[4], 0xc).published().await.unwrap_err().contains("404"));
        assert!(service_with(Some(answering(ok("<html>")).await), &[4], 0xc).published().await.is_err());
        let long = format!(r#"{{ "images": [{{ "pcr0": "{}" }}], "devices": "{}", "more": "{}" }}"#, measured(6), measured(0xd), "a".repeat(LIST_BYTES));
        assert!(service_with(Some(answering(ok(&long)).await), &[4], 0xc).published().await.unwrap_err().contains("more than a list"));
        // Nobody there.
        assert!(service_with(Some("http://127.0.0.1:1/images.json".into()), &[4], 0xc).published().await.is_err());
    }

    /// Over the network, so by hand (`cargo test -p todayd-core -- --ignored
    /// the_public_list`), after a push for one: the list GitHub gives is one
    /// the app reads, and holds the newest image this checkout ships with.
    #[tokio::test]
    #[ignore]
    async fn the_public_list_as_its_host_has_it_holds_this_builds_newest_image() {
        let service = Service::parse(include_str!("../../../src-tauri/hosted.json")).unwrap();
        let list = service.published().await.unwrap();
        assert!(list.images.iter().any(|image| image.pcr0.eq_ignore_ascii_case(&service.images[0])), "{} isn't on the list", service.images[0]);
        assert!(list.devices.eq_ignore_ascii_case(&service.devices));
    }

    #[tokio::test]
    async fn an_image_the_device_doesnt_know_is_taken_when_the_public_list_holds_it() {
        let refused_image = |image: u8| super::super::Refused::Image(measured(image));
        let session = |dir: &Path, service: Option<Service>| {
            let session = Session::new(dir, Config::read(dir).unwrap().unwrap(), Arc::new(FixedKey("a password".into())), "a computer").unwrap();
            if let Some(service) = service {
                session.of_service(service);
            }
            session
        };
        let dir = tempfile::tempdir().unwrap();
        let read = || Config::read(dir.path()).unwrap().unwrap();
        let list = answering(ok(&list_of(&[6, 5], 0xd))).await;
        let service = service_with(Some(list.clone()), &[4, 3, 2, 1], 0xc);
        enter(dir.path(), &service, "maple-harbor").unwrap();
        // A session the app named no service to, and a build that names no list: the refusal stands.
        assert!(!session(dir.path(), None).listed(&refused_image(6)).await);
        assert!(!session(dir.path(), Some(service_with(None, &[4], 0xc))).listed(&refused_image(6)).await);
        // An image the list doesn't hold: refused, the file as it was; and the list not read again within the minute, whatever is asked.
        let hosted = session(dir.path(), Some(service.clone()));
        assert!(!hosted.listed(&refused_image(7)).await);
        assert!(!hosted.listed(&refused_image(6)).await);
        assert_eq!(read().images, [4, 3, 2, 1].map(measured));
        // One it holds: in the file and in the session, with the list's devices.
        let hosted = session(dir.path(), Some(service.clone()));
        assert!(hosted.listed(&refused_image(6)).await);
        assert_eq!((read().images, read().devices), ([6, 4, 3, 2].map(measured).to_vec(), measured(0xd)));
        assert_eq!(hosted.config(), read());
        // A list that can't be read takes nothing.
        let unread = session(dir.path(), Some(service_with(Some("http://127.0.0.1:1/images.json".into()), &[4], 0xc)));
        assert!(!unread.listed(&refused_image(5)).await);
        // A pod of another service, and one I host myself, are not the list's to speak for.
        let other = Service { control: "https://api.elsewhere.example".into(), ..service.clone() };
        assert!(!session(dir.path(), Some(other)).listed(&refused_image(5)).await);
        fs::write(dir.path().join(pods::FILE_NAME), format!(r#"{{ "version": 1, "pod": {{ "name": "test", "address": "https://test.pods.todayd.example", "access": {{ "kind": "aws-nitro", "host": "http://100.64.0.7:7540", "prefix": "me", "images": ["{}"], "devices": "{}" }} }} }}"#, measured(4), measured(0xc))).unwrap();
        assert!(!session(dir.path(), Some(service)).listed(&refused_image(6)).await);
        assert_eq!(read().images, [measured(4)]);
    }

    #[test]
    fn the_file_is_read_and_held_to_what_it_must_say() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Config::read(dir.path()).is_none());
        let write = |name: &str, address: &str, access: &str| {
            let text = format!(r#"{{ "version": 1, "pod": {{ "name": "{name}", "address": "{address}", "access": {access} }} }}"#);
            fs::write(dir.path().join(pods::FILE_NAME), text).unwrap()
        };
        let nitro = r#"{ "kind": "aws-nitro", "host": "http://100.64.0.7:7540", "prefix": "me", "images": ["0a0b"], "devices": "0c" }"#;
        write("test", "https://test.pods.todayd.example", nitro);
        let config = Config::read(dir.path()).unwrap().unwrap();
        assert_eq!(config.url(), "https://test.pods.todayd.example");
        assert_eq!(Config::of(&config.description()).unwrap().unwrap(), config);
        // A hosted pod: its control plane in the host's place, its address a name under the pods' domain.
        let hosted = r#"{ "kind": "aws-nitro", "control": "https://api.todayd.app", "prefix": "pods/amber-otter", "images": ["0a0b"], "devices": "0c" }"#;
        write("amber-otter", "https://amber-otter.todayd.app", hosted);
        let config = Config::read(dir.path()).unwrap().unwrap();
        assert_eq!(config.control, Some(Control::at("https://api.todayd.app/", None).unwrap()));
        assert_eq!((config.url().as_str(), config.host.as_str()), ("https://amber-otter.todayd.app", ""));
        assert_eq!(Config::of(&config.description()).unwrap().unwrap(), config);
        assert!(!serde_json::to_string(&config.description()).unwrap().contains("host"));
        assert_eq!(Control::at("http://127.0.0.1:7541", Some("Pods.Example.")).unwrap().domain, "pods.example");
        assert!(Control::at("http://localhost:7541", None).is_err());
        // Another kind of pod isn't a session's.
        write("pod.example.ts.net", "https://pod.example.ts.net", r#"{ "kind": "direct" }"#);
        assert!(Config::read(dir.path()).is_none());
        for (name, address, access) in [
            ("Test.x", "https://Test.x.pods.todayd.example", nitro),
            ("test", "https://elsewhere.example", nitro),
            ("amber-otter", "https://amber-otter", hosted),
            ("amber-otter", "https://other-name.todayd.app", hosted),
            ("amber-otter", "https://amber-otter.todayd.app", r#"{ "kind": "aws-nitro", "control": "api.todayd.app", "prefix": "p", "images": ["0a"], "devices": "0c" }"#),
            ("amber-otter", "https://amber-otter.todayd.app", r#"{ "kind": "aws-nitro", "control": "https://api.todayd.app", "host": "http://100.64.0.7:7540", "prefix": "p", "images": ["0a"], "devices": "0c" }"#),
            ("test", "https://test.pods.todayd.example", r#"{ "kind": "aws-nitro", "host": "h", "prefix": "me", "images": ["0a"], "devices": "0c" }"#),
            ("test", "https://test.pods.todayd.example", r#"{ "kind": "aws-nitro", "host": "http://h", "prefix": "me", "images": [], "devices": "0c" }"#),
            ("test", "https://test.pods.todayd.example", r#"{ "kind": "aws-nitro", "host": "http://h", "prefix": "me", "images": ["zz"], "devices": "0c" }"#),
        ] {
            write(name, address, access);
            assert_eq!(Config::read(dir.path()).unwrap().unwrap_err().kind, "invalid", "{name} {address} {access}");
        }
    }
}
