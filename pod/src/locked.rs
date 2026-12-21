//! A pod that starts locked (docs/areas/private-pod.md, "The unlock"). A
//! private pod's sandbox boots from an image that is the same for every
//! customer and measured, so nothing of a customer's can be in it: not the
//! key, not the bucket's credentials, not even the time zone. The pod
//! starts with none of them and serves only `/health`, `/attestation` and
//! `/unlock`; everything else answers that it is locked.
//!
//! A client checks the pod (`todayd_core::attest::connect`) and then posts
//! an `Unlock` on that connection. The pod reads its files and journals
//! back from the object store with what it was handed, and from then on
//! this router passes every request to the pod's own. The key and the
//! credentials are in memory only.
//!
//! - Unlocked again with the same key: the credentials are replaced
//!   (short-lived ones run out while a pod runs) and nothing else.
//! - With another key: refused.
//! - With my password (docs/areas/private-pod.md, "My password, as built"):
//!   the device sends a key made from it, which opens the journal key in
//!   the pod's keyring (keyring.rs). A new password is set by a paired
//!   device of the unlocked pod (`set_password`): a new keyring entry, and,
//!   when it replaces one, every other device's access removed.
//! - An unlock that failed after files were written leaves folders that
//!   are no start from nothing; the pod then refuses every unlock until it
//!   is started again, which for a sandbox is a new sandbox.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};

use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sha2::{Digest, Sha256};
use todayd_core::attest::{
    meter,
    password::{self, Made},
    unlock::{self, Credentials, Place, Unlock, Unlocked},
};
use tower::ServiceExt;

use crate::{
    devices,
    durable::{
        Durable, Mode, Scope,
        objects::Objects,
        seal::{Keys, from_hex},
    },
    keyring::{self, Ring},
    limit::{DoorLimits, Doors, too_many},
    pairing,
    server::{self, Attester, AttestationQuery, Background, Pod},
};

/// Replaces the object store's credentials.
pub type Renew = Box<dyn Fn(Credentials) + Send + Sync>;
/// Opens the object store at a place (main.rs: S3; tests: one in memory).
pub type Open = Box<dyn Fn(&Place, Credentials) -> io::Result<(Arc<dyn Objects>, Renew)> + Send + Sync>;
/// Asks the control plane the image names whether a ticket is one it made
/// (main.rs; tests: a closure). Blocks.
pub type Check = Arc<dyn Fn(&meter::Ticket) -> Result<meter::Checked, Unchecked> + Send + Sync>;

/// A ticket not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unchecked {
    /// The control plane didn't make it, or its account isn't in use.
    Refused,
    /// The control plane couldn't be asked; why.
    Unreached(String),
}

/// Whether two tickets are the same, in a time that doesn't say where
/// they differ.
pub(crate) fn same_ticket(a: &str, b: &str) -> bool {
    aws_lc_rs::constant_time::verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

/// Makes the pod on its lasting copy, its other files already back.
pub type Build = Box<dyn Fn(Arc<Durable>) -> io::Result<Pod> + Send + Sync>;

pub struct Gate {
    journals: PathBuf,
    data: PathBuf,
    certificate_hash: Option<[u8; 32]>,
    attester: Option<Attester>,
    open: Open,
    /// How `/keyring` opens a store, to read a keyring and no more: `open`
    /// unless set (`with_reader`).
    reader: Option<Open>,
    build: Build,
    background: Option<Background>,
    /// One unlock at a time.
    turn: tokio::sync::Mutex<()>,
    /// What it answers without a token, held to so many a minute (limit.rs).
    doors: Doors,
    state: RwLock<Lock>,
    /// Where the session's ticket for the meter of Todayd's credits goes,
    /// from the first unlock that brings one with the right key; on a
    /// hosted pod (`check`), the one ticket the control plane took.
    tickets: Option<crate::agent::service::Tickets>,
    /// A hosted pod: it answers an unlock, and an ask for its keyring,
    /// only with the ticket of its session (`admitted`).
    check: Option<Check>,
    /// How many tickets may be with the control plane at once: a flood of
    /// made-up ones is turned away here, not passed on.
    checking: tokio::sync::Semaphore,
    /// The room the control plane said with the ticket it took (`meter::Checked::room`).
    room: Mutex<Option<u64>>,
}

enum Lock {
    Locked,
    /// An unlock failed part way; why.
    Spoiled(String),
    Open(Opened),
}

struct Opened {
    router: Router,
    pod: Arc<Pod>,
    /// The SHA-256 of the key it was unlocked with (the journal key, or
    /// the one from my password); none for a plain pod.
    key: Option<[u8; 32]>,
    renew: Renew,
    /// The journal key; none for a plain pod.
    journal: Option<[u8; 32]>,
    /// The pod's place, with no key, where the keyring is.
    place: Scope,
    /// The keyring as last read or written, with its tag.
    ring: Option<(Ring, String)>,
}

/// What an unlock opens the pod with.
enum Secret {
    Plain,
    /// The journal key itself, as before passwords.
    Key([u8; 32]),
    /// A key made from my password; `create`: make the keyring if none.
    Password { key: [u8; 32], made: Made, create: bool },
}

/// What the unlock found: the journal key and the keyring.
struct Started {
    pod: Pod,
    renew: Renew,
    code: Option<String>,
    journal: Option<[u8; 32]>,
    place: Scope,
    ring: Option<(Ring, String)>,
}

fn refused(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Gate {
    /// A locked pod on the empty folders `journals` and `data`. `build`
    /// makes the pod once the store is open; `background` is what then runs
    /// beside its journals.
    pub fn new(journals: &Path, data: &Path, open: Open, build: Build, background: Option<Background>) -> Self {
        Self { journals: journals.to_owned(), data: data.to_owned(), certificate_hash: None, attester: None, open, reader: None, build, background, turn: tokio::sync::Mutex::new(()), doors: Doors::default(), state: RwLock::new(Lock::Locked), tickets: None, check: None, checking: tokio::sync::Semaphore::new(8), room: Mutex::new(None) }
    }

    /// The pod as one whose TLS ends in itself, with this certificate.
    pub fn with_certificate(mut self, hash: [u8; 32]) -> Self {
        self.certificate_hash = Some(hash);
        self
    }

    /// With `attester` as the attestation device (tests).
    pub fn with_attester(mut self, attester: Attester) -> Self {
        self.attester = Some(attester);
        self
    }

    /// Holds what it answers without a token to `limits` (limit.rs).
    pub fn with_door_limits(mut self, limits: DoorLimits) -> Self {
        self.doors = Doors::new(limits);
        self
    }

    /// `/keyring`, which anyone may ask before any key is shown, opens a
    /// store with `reader`, not with the unlock's `open`: whatever `open`
    /// keeps of the store it opened (the pod's process keeps the bucket
    /// todayd's keys are read from) is the unlock's alone to set. Before,
    /// a stranger's ask for a keyring during my unlock left the pod reading
    /// those keys from the stranger's bucket (the security review, 2026-11-28).
    pub fn with_reader(mut self, reader: Open) -> Self {
        self.reader = Some(reader);
        self
    }

    /// Puts the session's ticket an unlock brings in `tickets`.
    pub fn with_tickets(mut self, tickets: crate::agent::service::Tickets) -> Self {
        self.tickets = Some(tickets);
        self
    }

    /// A hosted pod: nothing is unlocked, and no keyring read, for a caller
    /// without the ticket of this sandbox's session, which `check` asks the
    /// control plane about once. A stranger with no account could before
    /// unlock a fresh sandbox with a store of their own, or use up the
    /// wrong keys everyone shares, and keep the owner out (the security
    /// review, 2026-11-28; docs/areas/private-pod.md, "Only with the
    /// session's ticket").
    pub fn with_ticket_check(mut self, check: Check) -> Self {
        self.tickets.get_or_insert_with(Default::default);
        self.check = Some(check);
        self
    }

    /// The room the pod holds itself to: on a hosted pod what the control
    /// plane said with the session's ticket, whatever the device says;
    /// elsewhere what the unlock says, if anything.
    fn room_for(&self, said: Option<u64>) -> Option<u64> {
        if self.check.is_some() { *self.room.lock().unwrap() } else { said }
    }

    /// The ticket the control plane took, on a hosted pod.
    fn kept_ticket(&self) -> Option<meter::Ticket> {
        self.tickets.as_ref().and_then(|tickets| tickets.lock().unwrap().clone())
    }

    /// The ticket `ask` brings, kept if none is.
    fn take_ticket(&self, ask: &Unlock) {
        if let (Some(tickets), Some(ticket)) = (&self.tickets, &ask.meter) {
            tickets.lock().unwrap().get_or_insert_with(|| ticket.clone());
        }
    }

    /// The pod, once unlocked.
    pub fn pod(&self) -> Option<Arc<Pod>> {
        match &*self.state.read().unwrap() {
            Lock::Open(opened) => Some(opened.pod.clone()),
            _ => None,
        }
    }

    /// Everything of the unlock that reads and writes: the store opened,
    /// the journal key had (from the keyring, made with it, or given), the
    /// pod's files and journals back, the pod made. Blocks.
    fn start(&self, ask: Unlock, secret: Secret) -> io::Result<Started> {
        let (objects, renew) = (self.open)(&ask.store, ask.credentials)?;
        let place = Scope::new(objects.clone(), &ask.store.prefix, None);
        let prefix = ask.store.prefix.trim_matches('/');
        let ring = keyring::read(&place)?;
        let gone = || refused("The pod's keyring isn't where a device saw it: an empty or another copy was put in its place, or this is another place");
        let (journal, ring) = match (secret, ring) {
            (Secret::Plain | Secret::Key(_), Some(_)) => {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "This pod's key is kept under a password: unlock it with the password"));
            }
            (Secret::Plain, None) if ask.generation > 0 => return Err(gone()),
            (Secret::Plain, None) => (None, None),
            (Secret::Key(_), None) if ask.generation > 0 => return Err(gone()),
            (Secret::Key(key), None) => (Some(key), None),
            (Secret::Password { key, .. }, Some((ring, tag))) => {
                if ring.generation < ask.generation {
                    return Err(refused(format!("The pod's keyring is of generation {}, older than the {} a device saw: an old copy was put back", ring.generation, ask.generation)));
                }
                (Some(ring.open(prefix, &key)?), Some((ring, tag)))
            }
            (Secret::Password { .. }, None) if ask.generation > 0 => return Err(gone()),
            (Secret::Password { key, made, create: true }, None) => {
                let mut journal = [0u8; 32];
                getrandom::fill(&mut journal).map_err(|e| io::Error::other(format!("No random bytes: {e}")))?;
                let ring = Ring::make(prefix, 1, &made.salt, made.kdf, &key, &journal);
                let tag = keyring::write(&place, &ring, None)?;
                (Some(journal), Some((ring, tag)))
            }
            (Secret::Password { create: false, .. }, None) => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "No journal is kept on this pod under a password"));
            }
        };
        let keys = journal.as_ref().map(Keys::new);
        let mode = if keys.is_some() { Mode::Encrypted } else { Mode::Plain };
        let durable = Arc::new(Durable::new(objects, &ask.store.prefix, keys, mode, &self.data)?.with_seen(ask.seen.clone()).with_room(self.room_for(ask.store.room)));
        durable.start()?;
        let pod = (self.build)(durable)?;
        // A journal a device saw and the copy doesn't list: the copy is an
        // older one, or an empty one, put in its place.
        if let Some(gone) = ask.seen.keys().find(|id| pod.journal(id).is_none()) {
            return Err(refused(format!("The journal {gone}, which a device saw, isn't in what is kept: an old or empty copy was put in its place, or this is another key or place")));
        }
        let code = if wants_code(&self.data, ask.pair, ask.token.as_deref())? { Some(pairing::create(&self.data)?) } else { None };
        Ok(Started { pod, renew, code, journal, place, ring })
    }
}

/// A locked pod's router: its own three routes, and the pod's for
/// everything else once it is unlocked.
pub fn router(gate: Arc<Gate>) -> Router {
    Router::new()
        .route("/health", get(server::health))
        .route("/attestation", get(attestation))
        .route(unlock::PATH, post(unlock_pod))
        .route(unlock::KEYRING_PATH, post(keyring_info))
        .route(unlock::SET_PASSWORD_PATH, post(set_password))
        .fallback(pass_on)
        .with_state(gate)
}

async fn attestation(State(gate): State<Arc<Gate>>, Query(query): Query<AttestationQuery>) -> Response {
    server::attestation_of(&gate.doors, gate.certificate_hash, gate.attester.clone(), query).await
}

async fn pass_on(State(gate): State<Arc<Gate>>, request: Request) -> Response {
    let router = match &*gate.state.read().unwrap() {
        Lock::Open(opened) => Some(opened.router.clone()),
        _ => None,
    };
    match router {
        Some(router) => router.oneshot(request).await.into_response(),
        None => server::error(StatusCode::LOCKED, unlock::LOCKED, "This pod is locked: it waits for its key"),
    }
}

/// On a hosted pod, whether the caller brought the ticket of this
/// sandbox's session, for the place `prefix`; else the refusal. The first
/// ticket is asked of the control plane, which says whose place it is for;
/// every one after is held to that one, with nothing asked. Not under the
/// gate's turn: a stranger's ask holds nobody up, and counts for nothing.
async fn admitted(gate: &Arc<Gate>, ticket: Option<&meter::Ticket>, prefix: &str) -> Result<(), Response> {
    let Some(check) = &gate.check else { return Ok(()) };
    let no = |words: &str| server::error(StatusCode::FORBIDDEN, unlock::NO_TICKET, words);
    let other = "This isn't the ticket of this pod's session: ask for a session again";
    let Some(ticket) = ticket else {
        return Err(no("This pod answers only a device that brings its session's ticket: update the app"));
    };
    if let Some(kept) = gate.kept_ticket() {
        return if same_ticket(&kept.ticket, &ticket.ticket) { Ok(()) } else { Err(no(other)) };
    }
    // What couldn't be a ticket isn't asked about.
    let hex64 = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex64(&ticket.ticket) || ticket.pod.is_empty() || ticket.pod.len() > 64 || ticket.boot.is_empty() || ticket.boot.len() > 64 {
        return Err(no(other));
    }
    let Ok(_one) = gate.checking.try_acquire() else {
        return Err(too_many(std::time::Duration::from_secs(2), "Too many sessions are being checked just now: wait and try again"));
    };
    let checked = {
        let (check, ticket) = (check.clone(), ticket.clone());
        tokio::task::spawn_blocking(move || check(&ticket)).await.unwrap_or_else(|e| Err(Unchecked::Unreached(e.to_string())))
    };
    match checked {
        Ok(checked) if checked.prefix.trim_matches('/') == prefix.trim_matches('/') => {
            let kept = gate.tickets.as_ref().map(|tickets| tickets.lock().unwrap().get_or_insert_with(|| ticket.clone()).clone());
            *gate.room.lock().unwrap() = checked.room;
            // Two came at once: the first one kept is the pod's.
            if kept.is_some_and(|kept| same_ticket(&kept.ticket, &ticket.ticket)) { Ok(()) } else { Err(no(other)) }
        }
        Ok(_) => Err(no("This ticket is for another account's place: the pod opens only its own")),
        Err(Unchecked::Refused) => Err(no(other)),
        Err(Unchecked::Unreached(why)) => {
            eprintln!("The session's ticket couldn't be checked: {why}");
            Err(server::error(StatusCode::BAD_GATEWAY, "control", "The pod couldn't ask Todayd whether this session is its own: try again in a while"))
        }
    }
}

fn empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none())
}

/// Whether `zone` names a time zone this system knows (`Asia/Seoul`).
fn zone_known(zone: &str) -> bool {
    !zone.is_empty()
        && zone.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+')))
        && Path::new("/usr/share/zoneinfo").join(zone).is_file()
}

/// Whether the unlock is answered with a code to pair with. No console in a
/// sandbox: the first device's code goes back to whoever holds the key; and
/// so does one for a device that isn't one of the pod's (a new device with
/// my password, or one removed when it was replaced, which comes back by
/// the new one).
fn wants_code(data: &Path, pair: bool, token: Option<&str>) -> io::Result<bool> {
    if devices::list(data)?.is_empty() {
        return Ok(true);
    }
    if !pair {
        return Ok(false);
    }
    Ok(match token {
        Some(token) => devices::find(data, token)?.is_none(),
        None => true,
    })
}

fn key_bytes(hex: &str) -> Option<[u8; 32]> {
    from_hex(hex).and_then(|bytes| bytes.try_into().ok())
}

async fn unlock_pod(State(gate): State<Arc<Gate>>, Json(ask): Json<Unlock>) -> Response {
    // In a task of its own: a request whose caller goes away is dropped
    // where it waits, and one dropped while the journals were read back
    // left them in the folders and the pod locked, refusing every unlock
    // after it ("these hold files") until it was stopped (the hosted pod,
    // 2026-12-13: a device gone ten seconds into a start). The unlock is
    // finished whoever still listens, and the next device finds it open.
    tokio::spawn(unlock_now(gate, ask)).await.unwrap_or_else(|e| {
        eprintln!("The unlock stopped: {e}");
        server::error(StatusCode::INTERNAL_SERVER_ERROR, "io", "The pod's unlock stopped part way. Start the pod again")
    })
}

async fn unlock_now(gate: Arc<Gate>, ask: Unlock) -> Response {
    let invalid = |message: &str| server::error(StatusCode::BAD_REQUEST, "invalid", message);
    let secret = match (&ask.key, &ask.password, ask.plain) {
        (Some(key), None, false) => match key_bytes(key) {
            Some(key) => Secret::Key(key),
            None => return invalid("The key is 64 hex digits"),
        },
        (None, Some(made), false) => match key_bytes(&made.key) {
            Some(key) => Secret::Password { key, made: made.clone(), create: ask.create },
            None => return invalid("The key made from the password is 64 hex digits"),
        },
        (None, None, true) => Secret::Plain,
        (None, None, false) => return invalid("No key. To keep the journals unencrypted, say plain outright"),
        _ => return invalid("One of a key, a password, or plain"),
    };
    if let Some(zone) = &ask.time_zone
        && !zone_known(zone)
    {
        return invalid(&format!("No time zone named {zone} here"));
    }
    let digest: Option<[u8; 32]> = match &secret {
        Secret::Plain => None,
        Secret::Key(key) | Secret::Password { key, .. } => Some(Sha256::digest(key).into()),
    };

    if let Err(refusal) = admitted(&gate, ask.meter.as_ref(), &ask.store.prefix).await {
        return refusal;
    }
    let _turn = gate.turn.lock().await;
    // Wrong keys are held to so many a minute, from everyone together (on
    // a hosted pod, from those who brought its session's ticket); a
    // device of the open pod, known by its token, isn't held back by
    // others' (on a locked pod a key is wrong only once the keyring is
    // read, which takes the bucket's credentials).
    let open = matches!(&*gate.state.read().unwrap(), Lock::Open(_));
    let known = open && ask.token.as_deref().is_some_and(|token| !token.is_empty() && devices::find(&gate.data, token).ok().flatten().is_some());
    if !known && let Err(wait) = gate.doors.wrong_keys.check() {
        return too_many(wait, "Too many wrong keys just now: wait a minute and try again");
    }
    match &*gate.state.read().unwrap() {
        Lock::Locked => {}
        Lock::Spoiled(why) => return server::error(StatusCode::CONFLICT, unlock::REFUSED, &format!("An earlier unlock failed part way ({why}). Start the pod again")),
        Lock::Open(opened) if opened.key != digest => {
            gate.doors.wrong_keys.note();
            // Said as a wrong password where there is a keyring: a device
            // with the replaced one then tries its new one, or is told.
            return match (&opened.ring, &secret) {
                (Some(_), _) => server::error(StatusCode::FORBIDDEN, unlock::WRONG_PASSWORD, "This password doesn't open the pod's key: it is wrong, or it was replaced on another device"),
                _ => server::error(StatusCode::CONFLICT, unlock::OTHER_KEY, "This pod is unlocked with another key"),
            };
        }
        Lock::Open(opened) => {
            gate.take_ticket(&ask);
            (opened.renew)(ask.credentials);
            // todayd's keys are released again at the next run: one replaced in KMS is taken (CRED-7).
            opened.pod.agent.forget_service_keys();
            let journals = opened.pod.journals().iter().map(|j| j.info()).collect();
            let generation = opened.ring.as_ref().map(|(ring, _)| ring.generation);
            let pairing_code = if ask.pair && wants_code(&gate.data, true, ask.token.as_deref()).unwrap_or(false) { pairing::create(&gate.data).ok() } else { None };
            return Json(Unlocked { journals, pairing_code, again: true, memory: unlock::Memory::now(), took_ms: None, generation }).into_response();
        }
    }
    if !empty(&gate.journals) || !empty(&gate.data) {
        return server::error(StatusCode::CONFLICT, unlock::REFUSED, "A locked pod starts on empty folders, and these hold files");
    }
    if let Some(zone) = &ask.time_zone {
        // The time zone is read from the environment at every use
        // (chrono's `Local`), and by the programs the pod starts. Nothing
        // else runs in a locked pod but its listener, which doesn't read it.
        unsafe { std::env::set_var("TZ", zone) };
    }
    gate.take_ticket(&ask);
    let started = std::time::Instant::now();
    let built = {
        let gate = gate.clone();
        server::blocking(move || gate.start(ask, secret)).await
    };
    match built {
        Ok(Started { pod, renew, code: pairing_code, journal, place, ring }) => {
            let pod = Arc::new(pod);
            if let Some(background) = gate.background {
                pod.run_in_background(background);
            }
            let journals: Vec<_> = pod.journals().iter().map(|j| j.info()).collect();
            let took_ms = started.elapsed().as_millis() as u64;
            let generation = ring.as_ref().map(|(ring, _)| ring.generation);
            eprintln!("Unlocked in {took_ms} ms: {} journals", journals.len());
            // What reading the journals back freed, given back (PM-10).
            crate::readings::trim_soon();
            *gate.state.write().unwrap() = Lock::Open(Opened { router: server::router(pod.clone()), pod, key: digest, renew, journal, place, ring });
            Json(Unlocked { journals, pairing_code, again: false, memory: unlock::Memory::now(), took_ms: Some(took_ms), generation }).into_response()
        }
        Err(e) => {
            eprintln!("Not unlocked: {e}");
            if !empty(&gate.journals) || !empty(&gate.data) {
                *gate.state.write().unwrap() = Lock::Spoiled(e.to_string());
            }
            // Said in full: the answer goes to whoever holds the key, over
            // the connection they checked.
            match e.kind() {
                io::ErrorKind::PermissionDenied => {
                    gate.doors.wrong_keys.note();
                    server::error(StatusCode::FORBIDDEN, unlock::WRONG_PASSWORD, &e.to_string())
                }
                io::ErrorKind::NotFound => server::error(StatusCode::NOT_FOUND, unlock::NO_KEYRING, &e.to_string()),
                io::ErrorKind::InvalidData => server::error(StatusCode::CONFLICT, unlock::REFUSED, &e.to_string()),
                io::ErrorKind::InvalidInput => invalid(&e.to_string()),
                _ => server::error(StatusCode::BAD_GATEWAY, "store", &format!("The pod couldn't read what it keeps: {e}")),
            }
        }
    }
}

/// What the pod's keyring is, for a device to make the key from my
/// password before it unlocks: from memory once unlocked, else read with
/// the place and credentials the device brings. Nothing in it is secret,
/// and nothing is changed.
async fn keyring_info(State(gate): State<Arc<Gate>>, Json(ask): Json<unlock::Ask>) -> Response {
    if let Err(refusal) = admitted(&gate, ask.meter.as_ref(), &ask.store.prefix).await {
        return refusal;
    }
    if let Lock::Open(opened) = &*gate.state.read().unwrap() {
        return Json(unlock::Keyring { keyring: opened.ring.as_ref().map(|(ring, _)| ring.info()) }).into_response();
    }
    // Each is a read of a bucket with what the caller brings: so many a minute.
    if let Err(wait) = gate.doors.keyring.take() {
        return too_many(wait, "Too many asks for the keyring just now: wait and try again");
    }
    let read = {
        let gate = gate.clone();
        server::blocking(move || {
            let (objects, _) = (gate.reader.as_ref().unwrap_or(&gate.open))(&ask.store, ask.credentials)?;
            keyring::read(&Scope::new(objects, &ask.store.prefix, None))
        })
        .await
    };
    match read {
        Ok(ring) => Json(unlock::Keyring { keyring: ring.map(|(ring, _)| ring.info()) }).into_response(),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => server::error(StatusCode::CONFLICT, unlock::REFUSED, &e.to_string()),
        Err(e) => server::error(StatusCode::BAD_GATEWAY, "store", &format!("The pod couldn't read its keyring: {e}")),
    }
}

/// A new password, from a paired device of the unlocked pod: the journal
/// key goes into a new keyring under the key made from it, raising the
/// generation, over the one read (none, for a pod of before passwords).
/// When it replaces a password, every other device's access is removed at
/// once, and its files are kept before the answer, so the next sandbox
/// doesn't let them in again.
async fn set_password(State(gate): State<Arc<Gate>>, headers: axum::http::HeaderMap, Json(ask): Json<unlock::SetPassword>) -> Response {
    let made = ask.new;
    let invalid = |message: &str| server::error(StatusCode::BAD_REQUEST, "invalid", message);
    let token = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim).unwrap_or_default().to_owned();
    let Some(key) = key_bytes(&made.key) else { return invalid("The key made from the password is 64 hex digits") };
    if from_hex(&made.salt).is_none_or(|salt| salt.len() < 16) {
        return invalid("The salt is 16 bytes or more, in hex");
    }
    if made.kdf.m_kib < password::KDF.m_kib || made.kdf.t < password::KDF.t || made.kdf.p < 1 {
        return invalid("The key is made with less than the app makes it with");
    }
    let _turn = gate.turn.lock().await;
    let (pod, journal, place, ring) = match &*gate.state.read().unwrap() {
        Lock::Open(opened) => (opened.pod.clone(), opened.journal, opened.place.clone(), opened.ring.clone()),
        _ => return server::error(StatusCode::LOCKED, unlock::LOCKED, "This pod is locked: it waits for its key"),
    };
    let device = match devices::find(&gate.data, &token) {
        Ok(Some(device)) if !token.is_empty() => device,
        _ if devices::was_removed(&gate.data, &token).unwrap_or(false) => return server::removed(),
        _ => return server::unauthorized(),
    };
    let Some(journal) = journal else {
        return server::error(StatusCode::CONFLICT, unlock::REFUSED, "This pod keeps its journals plain: there is no key to keep under a password");
    };
    // Replacing a password takes the current one: a device left open, or
    // taken, isn't enough to take the pod from me.
    if let Some((current, _)) = &ring {
        let wrong = || server::error(StatusCode::FORBIDDEN, unlock::WRONG_PASSWORD, "The current password is wrong");
        match ask.current.as_deref().and_then(key_bytes) {
            Some(key) if current.open(place.prefix(), &key).is_ok() => {}
            _ => return wrong(),
        }
    }
    let written = {
        let (data, prefix) = (gate.data.clone(), place.prefix().to_owned());
        server::blocking(move || {
            let (generation, tag) = match &ring {
                Some((ring, tag)) => (ring.generation + 1, Some(tag.as_str())),
                None => (1, None),
            };
            let new = Ring::make(&prefix, generation, &made.salt, made.kdf, &key, &journal);
            let tag = keyring::write(&place, &new, tag)?;
            // Setting the first one keeps the devices; replacing one is for
            // a device lost.
            let removed = if ring.is_some() { devices::keep_only(&data, &device.name)? } else { 0 };
            Ok::<_, io::Error>((new, tag, removed))
        })
        .await
    };
    match written {
        Ok((ring, tag, removed)) => {
            let generation = ring.generation;
            if let Lock::Open(opened) = &mut *gate.state.write().unwrap() {
                opened.key = Some(Sha256::digest(key).into());
                opened.ring = Some((ring, tag));
            }
            pod.keep_files_now().await;
            eprintln!("A new password: keyring {generation}, {removed} devices removed");
            Json(unlock::Replaced { generation, removed }).into_response()
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => server::error(StatusCode::CONFLICT, unlock::REFUSED, &e.to_string()),
        Err(e) => server::error(StatusCode::BAD_GATEWAY, "store", &format!("The pod couldn't keep its keyring: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_zone_is_a_name_the_system_has() {
        assert!(zone_known("Asia/Seoul"));
        assert!(zone_known("UTC"));
        for wrong in ["", "Asia/Nowhere", "../../etc/passwd", "/etc/localtime", "Asia", "Asia/"] {
            assert!(!zone_known(wrong), "{wrong}");
        }
    }
}
