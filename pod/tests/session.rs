//! One real session, without the cloud (docs/epics/private-pod-sessions.md,
//! PP-C1): a device asks the host for a session, connects to the sandbox
//! over the sandbox's own TLS, unlocks it, pairs, and syncs; the sandbox
//! ends, and a new one has everything back. The host is a stand-in for
//! `todayd-session`, the object store is one in memory, and the one thing
//! left out is the check of the attestation document, which no computer
//! but a sandbox can pass (`attested.rs` and the core's tests hold it to
//! documents recorded from a real one).

use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use todayd_core::{
    attest::{
        names::Names,
        password,
        session::{self, Config, FixedKey, Keychain, Secrets, Session},
    },
    sync::{
        self,
        api::{AgentChange, Pushed},
        pods,
        state::{self, State},
    },
};
use todayd_pod::{
    activity::Activity,
    durable::objects::{Memory, Objects},
    locked::{self, Gate},
    server, tls,
};

const KEY: &str = "0707070707070707070707070707070707070707070707070707070707070707";

/// A sandbox's pod: locked, on empty folders, behind TLS of its own.
struct Sandbox {
    gate: Arc<Gate>,
    port: u16,
    serving: axum_server::Handle<std::net::SocketAddr>,
    /// The credentials it was unlocked with, then given.
    credentials: Arc<Mutex<Vec<String>>>,
    /// Whether it is in use, and its plain port, which only the host reaches.
    activity: Arc<Activity>,
    plain: String,
    _folders: (TempDir, TempDir),
}

fn boot(objects: &Arc<Memory>) -> Sandbox {
    boot_with(objects, None)
}

/// A sandbox whose pod has its agent, given a key and answered by the
/// model at `model`, with the agent's routines running once unlocked.
fn boot_with(objects: &Arc<Memory>, model: Option<String>) -> Sandbox {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let credentials = Arc::new(Mutex::new(Vec::new()));
    let open: locked::Open = {
        let (objects, credentials) = (objects.clone(), credentials.clone());
        Box::new(move |place, given| {
            assert_eq!((place.bucket.as_str(), place.region.as_str(), place.prefix.as_str()), ("bucket", "here", "me"));
            credentials.lock().unwrap().push(given.access_key);
            let renewed = credentials.clone();
            Ok((objects.clone() as Arc<dyn Objects>, Box::new(move |given: todayd_core::attest::unlock::Credentials| renewed.lock().unwrap().push(given.access_key)) as locked::Renew))
        })
    };
    let activity = Activity::new();
    let build: locked::Build = {
        let (journals, data, activity) = (journals.path().to_owned(), data.path().to_owned(), activity.clone());
        let model = model.clone();
        Box::new(move |durable| {
            let pod = server::Pod::kept(journals.clone(), data.clone(), durable)?.with_activity(activity.clone());
            let Some(model) = &model else { return Ok(pod) };
            let pod = pod.with_anthropic(model);
            let models = Some("claude-opus-5-5".to_owned());
            pod.agent.change(AgentChange { name: Some("Juno".into()), key: Some("sk-ant-test".into()), model: models.clone(), chat_model: models, ..AgentChange::default() })?;
            Ok(pod)
        })
    };
    let background = model.is_some().then_some(server::Background { watch: false, thin: false, storage: None, agent: true, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
    let identity = tls::identity().unwrap();
    let gate = Gate::new(journals.path(), data.path(), open, build, background).with_certificate(identity.certificate_hash).with_attester(Arc::new(|_| Ok(b"a document".to_vec())));
    let gate = Arc::new(gate);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = axum_server::Handle::new();
    let config = axum_server::tls_rustls::RustlsConfig::from_config(identity.config);
    let server = axum_server::tls_rustls::from_tcp_rustls(listener, config).unwrap().handle(serving.clone());
    tokio::spawn(server.serve(locked::router(gate.clone()).into_make_service()));
    let plain = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    plain.set_nonblocking(true).unwrap();
    let plain_address = format!("http://{}", plain.local_addr().unwrap());
    tokio::spawn(axum::serve(tokio::net::TcpListener::from_std(plain).unwrap(), server::plain(activity.clone())).into_future());
    Sandbox { gate, port, serving, credentials, activity, plain: plain_address, _folders: (journals, data) }
}

impl Sandbox {
    /// The sandbox ends: stopped by the host, with its files written as
    /// a pod's end leaves them.
    async fn end(self) {
        self.gate.pod().expect("unlocked").end().await;
        self.serving.shutdown();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    /// What the host learns: `GET /activity`.
    async fn activity(&self) -> Value {
        serde_json::from_str(&reqwest::get(format!("{}/activity", self.plain)).await.unwrap().text().await.unwrap()).unwrap()
    }

    /// The host's stop, with its numbers: the status it is answered.
    async fn stop(&self, numbers: Value) -> u16 {
        let request = reqwest::Client::new().post(format!("{}/stop", self.plain)).header("content-type", "application/json").body(numbers.to_string());
        request.send().await.unwrap().status().as_u16()
    }
}

/// What the host says of the pod's sandbox, and how often it was asked.
#[derive(Clone)]
struct Host {
    said: Arc<Mutex<(String, u16, String)>>,
    asked: Arc<Mutex<Vec<Value>>>,
    /// A sandbox runs; when none does, only an ask that starts one has it.
    running: Arc<AtomicBool>,
    address: String,
}

async fn host(boot: &str, port: u16) -> Host {
    let said = Arc::new(Mutex::new((boot.to_owned(), port, "first".to_owned())));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let running = Arc::new(AtomicBool::new(true));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (says, log, runs) = (said.clone(), asked.clone(), running.clone());
    let session = post(move |Json(ask): Json<Value>| async move {
        let start = ask["start"] != json!(false);
        log.lock().unwrap().push(ask);
        if !start && !runs.load(Ordering::Relaxed) {
            return (axum::http::StatusCode::CONFLICT, Json(json!({ "kind": "asleep", "message": "test isn't running" })));
        }
        let (boot, port, credentials) = says.lock().unwrap().clone();
        (axum::http::StatusCode::OK, Json(json!({ "pod": "test", "boot": boot, "port": port, "store": { "bucket": "bucket", "region": "here" }, "credentials": { "access_key": credentials, "secret_key": "secret", "session_token": "token" } })))
    });
    tokio::spawn(axum::serve(listener, Router::new().route("/session", session)).into_future());
    Host { said, asked, running, address }
}

impl Host {
    fn now_runs(&self, boot: &str, port: u16) {
        let mut said = self.said.lock().unwrap();
        (said.0, said.1) = (boot.to_owned(), port);
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    /// Whether the last ask would start a sandbox.
    fn last_started(&self) -> bool {
        self.asked.lock().unwrap().last().expect("asked")["start"] == json!(true)
    }
}

/// A device: its config folder with the private pod's file, and a journal.
struct Device {
    dir: TempDir,
    journal: TempDir,
    session: Arc<Session>,
}

fn device(host: &Host) -> Device {
    device_with(host, Arc::new(FixedKey(KEY.to_owned())), "desk")
}

fn device_with(host: &Host, keychain: Arc<dyn Keychain>, name: &str) -> Device {
    let dir = TempDir::new().unwrap();
    let access = json!({ "kind": "aws-nitro", "host": host.address, "prefix": "me", "images": ["00"], "devices": "00" });
    let file = json!({ "version": 1, "pod": { "name": "test", "address": "https://test.pods.todayd.example", "access": access } });
    fs::write(dir.path().join("pod.json"), file.to_string()).unwrap();
    let config = Config::read(dir.path()).unwrap().unwrap();
    let session = Session::unchecked(dir.path(), config, keychain, name).unwrap();
    Device { dir, journal: TempDir::new().unwrap(), session }
}

impl Device {
    fn pod(&self) -> pods::Pod {
        pods::list(self.dir.path()).pop().expect("paired")
    }

    fn token(&self) -> String {
        pods::token(self.dir.path(), &self.pod().id).expect("a token")
    }

    /// A sync as the app runs one (`sync_files`): a client from the
    /// session, the state loaded and saved in the config folder.
    async fn sync(&self, journal: &str) -> state::Summary {
        let dir = self.dir.path();
        let mut sync_state = state::load(dir, journal).unwrap_or_else(|| State { pod: self.pod().id, journal_id: Some(journal.to_owned()), ..State::default() });
        let summary = match self.session.client(&self.token()).await {
            Ok(client) => sync::run(self.journal.path(), &client.for_journal(journal), &mut sync_state, &state::backups(dir, journal), &state::bases(dir, journal)).await,
            Err(e) => state::Summary { error: Some(e.message), ..state::Summary::default() },
        };
        state::save(dir, journal, &sync_state).unwrap();
        summary
    }
}

/// The journal's rev as the pod's live updates say it when they open.
async fn rev_said(events: &mut sync::client::Events) -> u64 {
    loop {
        if let Pushed::Changed(changed) = events.next().await.expect("open") {
            return changed.rev;
        }
    }
}

#[tokio::test]
async fn a_session_starts_unlocks_pairs_and_syncs_and_a_new_sandbox_has_it_all_back() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let device = device(&host);

    // The first use: the host is asked, the sandbox unlocked, and since the
    // pod has no devices, this one pairs with the code the unlock gave.
    device.session.attested().await.unwrap();
    assert_eq!(*host.asked.lock().unwrap(), [json!({ "pod": "test", "start": true })]);
    assert_eq!(*first.credentials.lock().unwrap(), ["first"]);
    assert_eq!((device.pod().address.as_str(), device.pod().device.as_str()), ("https://test.pods.todayd.example", "desk"));
    let client = device.session.client(&device.token()).await.unwrap();
    assert_eq!(client.device().await.unwrap(), "desk");
    // Within the half minute the host isn't asked again.
    assert_eq!(host.asked(), 1);

    let journal = client.create_journal(None, "Mine").await.unwrap().id;
    fs::write(device.journal.path().join("2026-11-19.md"), "## 09:00\nA line nobody else reads\n").unwrap();
    let summary = device.sync(&journal).await;
    assert_eq!(summary.error, None);
    let rev = state::load(device.dir.path(), &journal).unwrap().rev;
    assert!(rev > 0);

    // The live updates come over the same checked connection.
    let live = client.for_journal(&journal);
    let mut events = live.events().await.unwrap();
    assert_eq!(rev_said(&mut events).await, rev);

    // What is kept is nothing a host can read.
    for name in objects.names() {
        let text = String::from_utf8_lossy(&objects.raw(&name).unwrap()).into_owned();
        assert!(!["nobody else", "Mine", "desk", "2026-11-19"].iter().any(|plain| text.contains(plain) || name.contains(plain)), "{name}");
    }

    // The session ends: the sandbox is gone, and a request finds nobody.
    first.end().await;
    assert_eq!(live.list().await.unwrap_err().kind, "offline");
    drop(events);

    // The next use: the host has started another sandbox. It is unlocked
    // with the rev this device saw, and has the journal and the device.
    let second = boot(&objects);
    host.now_runs("boot-2", second.port);
    let again = device.session.client(&device.token()).await.unwrap().for_journal(&journal);
    assert_eq!(host.asked(), 2);
    assert_eq!(String::from_utf8(again.get("2026-11-19.md").await.unwrap()).unwrap(), "## 09:00\nA line nobody else reads\n");
    assert_eq!(again.journals().await.unwrap().iter().map(|j| (j.id.clone(), j.rev)).collect::<Vec<_>>(), [(journal.clone(), rev)]);
    // The client a live loop has held since before finds the new sandbox.
    let mut events = live.events().await.unwrap();
    assert_eq!(rev_said(&mut events).await, rev);

    // The role's credentials change: the pod is handed the new ones.
    host.said.lock().unwrap().2 = "second".into();
    device.session.doubt();
    device.session.attested().await.unwrap();
    assert_eq!(*second.credentials.lock().unwrap(), ["first", "second"]);
    device.session.doubt();
    device.session.attested().await.unwrap();
    assert_eq!(*second.credentials.lock().unwrap(), ["first", "second"]);
}

#[tokio::test]
async fn an_old_copy_put_back_is_refused_by_what_the_devices_sync_remembers() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let device = device(&host);
    device.session.attested().await.unwrap();
    let journal = device.session.client(&device.token()).await.unwrap().create_journal(None, "Mine").await.unwrap().id;
    fs::write(device.journal.path().join("2026-11-19.md"), "## 09:00\nFirst\n").unwrap();
    assert_eq!(device.sync(&journal).await.error, None);
    let old = objects.snapshot();
    fs::write(device.journal.path().join("2026-11-19.md"), "## 09:00\nFirst, and more\n").unwrap();
    assert_eq!(device.sync(&journal).await.error, None);
    first.end().await;

    // The host puts the bucket back as it was, and starts a sandbox on it.
    objects.restore(&old);
    let second = boot(&objects);
    host.now_runs("boot-2", second.port);
    device.session.doubt();
    let refused = device.sync(&journal).await.error.expect("refused");
    assert!(refused.contains("wasn't unlocked") && refused.contains("old copy"), "{refused}");
    assert!(second.gate.pod().is_none());
}

const TEN_MINUTES: Duration = Duration::from_secs(600);

#[tokio::test]
async fn a_session_ends_by_the_pods_own_signals_and_the_next_waits_for_me() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let device = device(&host);
    device.session.attested().await.unwrap();
    let client = device.session.client(&device.token()).await.unwrap();
    let journal = client.create_journal(None, "Mine").await.unwrap().id;
    fs::write(device.journal.path().join("2026-11-19.md"), "## 09:00\nBefore lunch\n").unwrap();
    assert_eq!(device.sync(&journal).await.error, None);
    let rev = state::load(device.dir.path(), &journal).unwrap().rev;
    let live = client.for_journal(&journal);
    let mut events = live.events().await.unwrap();
    assert_eq!(rev_said(&mut events).await, rev);

    // An app left open doing nothing: its live updates, and a sync with
    // nothing to send, are no use of the pod.
    first.activity.idle_for(TEN_MINUTES);
    assert_eq!(device.sync(&journal).await.error, None);
    let said = first.activity().await;
    assert!(said["idle"].as_u64().unwrap() >= 600 && said["working"] == json!(false), "{said}");

    // A word of mine between the host's look and its stop calls it off.
    live.present().await.unwrap();
    assert_eq!(first.stop(json!({ "idle": 600 })).await, 409);
    assert!(first.activity().await["idle"].as_u64().unwrap() < 5);

    // Ten idle minutes on, the stop is taken: the app is told the session
    // ended, and the pod takes no more requests.
    first.activity.idle_for(TEN_MINUTES);
    assert_eq!(first.stop(json!({ "idle": 600 })).await, 202);
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(pushed) = events.next().await {
            if matches!(pushed, Pushed::Ended { .. }) {
                return true;
            }
        }
        false
    });
    assert!(ended.await.unwrap(), "the live updates said the session ended");
    live.ended();
    let refused = live.list().await.unwrap_err();
    assert!(refused.message.contains("ending"), "{refused:?}");
    // It ends as main.rs ends it, its files written.
    first.end().await;
    host.running.store(false, Ordering::Relaxed);

    // The app opens no session by itself: the pod is asleep.
    let asleep = device.session.client(&device.token()).await.err().expect("asleep");
    assert!(asleep.kind == "offline" && asleep.message.contains("asleep"), "{asleep:?}");
    assert!(!host.last_started());

    // The next thing I do brings one back, with everything in it: the
    // journal, and this device, paired in the session that ended.
    let second = boot(&objects);
    host.now_runs("boot-2", second.port);
    host.running.store(true, Ordering::Relaxed);
    device.session.present();
    let again = device.session.client(&device.token()).await.unwrap();
    assert!(host.last_started());
    again.present().await.unwrap();
    let again = again.for_journal(&journal);
    assert_eq!(String::from_utf8(again.get("2026-11-19.md").await.unwrap()).unwrap(), "## 09:00\nBefore lunch\n");
    assert!(second.activity().await["mine"].as_u64().unwrap() < 5);
}

#[tokio::test]
async fn a_new_image_in_the_file_reaches_the_clients_made_before() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let device = device(&host);
    device.session.attested().await.unwrap();
    let client = device.session.client(&device.token()).await.unwrap();
    let journal = client.create_journal(None, "Mine").await.unwrap().id;
    // A journal's live loop holds its client for as long as it runs.
    let live = client.for_journal(&journal);
    let asked = host.asked();

    // `sandbox push`: the same pod, another image, its measurements written
    // into the file while the app runs.
    let mut config = device.session.config();
    config.images = vec!["01".into()];
    device.session.reconfigure(config.clone());
    assert_eq!(device.session.config(), config);

    // The live loop's next connection is made under the new file: the host
    // is asked again and the sandbox checked again, though the boot is the
    // same and the half minute isn't over.
    let mut events = live.events().await.unwrap();
    rev_said(&mut events).await;
    assert_eq!(host.asked(), asked + 1);
    let held = device.session.attested().await.unwrap();
    assert_eq!(host.asked(), asked + 1, "checked once, then held");
    drop(held);
}

/// A device's keychain in memory, promoted as the app's is.
#[derive(Default)]
struct Kept(Mutex<Secrets>);

impl Kept {
    fn with(secrets: Secrets) -> Arc<Self> {
        Arc::new(Self(Mutex::new(secrets)))
    }

    fn next(&self, password: &str) {
        self.0.lock().unwrap().next = Some(password.to_owned());
    }

    fn now(&self) -> (Option<String>, Option<String>, Option<String>) {
        let secrets = self.0.lock().unwrap();
        (secrets.password.clone(), secrets.next.clone(), secrets.key.clone())
    }
}

impl Keychain for Kept {
    fn read(&self) -> todayd_core::journal::Result<Secrets> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn promote(&self) -> todayd_core::journal::Result<()> {
        let mut secrets = self.0.lock().unwrap();
        let next = secrets.next.take();
        *secrets = Secrets { password: next, next: None, key: None };
        Ok(())
    }

    fn forget_next(&self) -> todayd_core::journal::Result<()> {
        self.0.lock().unwrap().next = None;
        Ok(())
    }
}

const PASSWORD: &str = "4kTpXvRbNqWsYdH";
const NEW_PASSWORD: &str = "Gw7sPdY3nJfT6xM";

/// The device's next request finds another sandbox.
async fn next_sandbox(objects: &Arc<Memory>, host: &Host, boot_id: &str, devices: &[&Device]) -> Sandbox {
    let sandbox = boot(objects);
    host.now_runs(boot_id, sandbox.port);
    for device in devices {
        device.session.present();
        device.session.doubt();
    }
    sandbox
}

#[tokio::test]
async fn my_password_sets_up_a_new_pod_opens_it_on_another_device_and_a_new_one_removes_that_device() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;

    // Nothing kept yet: no session, and the pod is sent nothing.
    let desk_keys = Kept::with(Secrets::default());
    let desk = device_with(&host, desk_keys.clone(), "desk");
    let error = desk.session.attested().await.err().expect("no secret");
    assert_eq!(error.kind, session::NO_SECRET);
    assert!(objects.names().is_empty());

    // Set up: confirmed, put in the keychain as the next one, then taken.
    desk_keys.next(PASSWORD);
    assert_eq!(desk.session.set_password(PASSWORD, None).await.unwrap(), 1);
    assert_eq!(desk_keys.now(), (Some(PASSWORD.to_owned()), None, None));
    assert_eq!(desk.session.generation(), 1);
    let desk_token = desk.token();
    first.end().await;

    // Another device with only the password: a new sandbox opens for it.
    let second = next_sandbox(&objects, &host, "boot-2", &[&desk]).await;
    let phone_keys = Kept::with(Secrets { password: Some(PASSWORD.to_owned()), ..Secrets::default() });
    let phone = device_with(&host, phone_keys.clone(), "phone");
    // Not paired: the unlock brings a code, and it pairs there and then.
    phone.session.attested().await.unwrap();
    assert_eq!(phone.session.client(&phone.token()).await.unwrap().device().await.unwrap(), "phone");
    assert_eq!(phone.session.generation(), 1);

    // The phone is lost: the desk replaces the password, and the phone is
    // refused at once, in the sandbox that runs.
    // Not without the current password, which the pod checks.
    for current in [None, Some("Xq4tRbX9mKcV2pN")] {
        desk_keys.next(NEW_PASSWORD);
        let refused = desk.session.set_password(NEW_PASSWORD, current).await.unwrap_err();
        assert_eq!(refused.kind, session::WRONG_PASSWORD, "{}", refused.message);
        // Surely not taken: nothing is left pending.
        assert_eq!(desk_keys.now(), (Some(PASSWORD.to_owned()), None, None));
    }
    assert_eq!(phone.session.client(&phone.token()).await.unwrap().device().await.unwrap(), "phone");
    // Nor the current one again.
    desk_keys.next(PASSWORD);
    assert_eq!(desk.session.set_password(PASSWORD, Some(PASSWORD)).await.unwrap_err().kind, "invalid");
    desk_keys.next(NEW_PASSWORD);
    assert_eq!(desk.session.set_password(NEW_PASSWORD, Some(PASSWORD)).await.unwrap(), 2);
    assert_eq!(desk_keys.now(), (Some(NEW_PASSWORD.to_owned()), None, None));
    let refused = phone.session.client(&phone.token()).await.unwrap().device().await.unwrap_err();
    assert_eq!(refused.kind, todayd_core::sync::api::REMOVED, "{}", refused.message);
    // The 401 has the phone unlock again at its next use, in the sandbox
    // that runs: its password is found refused.
    assert!(!phone.session.password_refused());
    assert_eq!(phone.session.attested().await.err().expect("refused").kind, session::WRONG_PASSWORD);
    assert!(phone.session.password_refused());
    second.end().await;

    // In the next sandbox the old password opens nothing, the new one all.
    let _third = next_sandbox(&objects, &host, "boot-3", &[&desk, &phone]).await;
    let error = phone.session.attested().await.err().expect("the old password");
    assert_eq!(error.kind, session::WRONG_PASSWORD, "{}", error.message);
    assert!(phone.session.password_refused());
    assert_eq!(desk.session.client(&desk_token).await.unwrap().device().await.unwrap(), "desk");

    // Every other device needs the new password, and that is all: typed on
    // the phone, it opens the pod, and the phone pairs again by itself.
    let removed = phone.token();
    phone_keys.next(NEW_PASSWORD);
    phone.session.reopen().await;
    phone.session.attested().await.unwrap();
    assert_eq!(phone_keys.now(), (Some(NEW_PASSWORD.to_owned()), None, None));
    assert_ne!(phone.token(), removed);
    assert_eq!(phone.session.client(&phone.token()).await.unwrap().device().await.unwrap(), "phone");
    assert!(!phone.session.password_refused());
}

#[tokio::test]
async fn the_key_of_before_passwords_is_kept_under_one_and_a_lost_answer_is_found_again() {
    let objects = Arc::new(Memory::new());
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let keys = Kept::with(Secrets { key: Some(KEY.to_owned()), ..Secrets::default() });
    let desk = device_with(&host, keys.clone(), "desk");
    desk.session.attested().await.unwrap();
    assert_eq!(desk.session.generation(), 0);

    keys.next(PASSWORD);
    // Over a key there is no current password to give.
    assert_eq!(desk.session.set_password(PASSWORD, None).await.unwrap(), 1);
    assert_eq!(keys.now(), (Some(PASSWORD.to_owned()), None, None));
    first.end().await;
    let _second = next_sandbox(&objects, &host, "boot-2", &[&desk]).await;
    assert_eq!(desk.session.client(&desk.token()).await.unwrap().device().await.unwrap(), "desk");

    // A replacement the pod took, whose answer never came: the keychain has
    // the old password and the new one as next. The next unlock finds that
    // the new one opens it, and makes it the password.
    *keys.0.lock().unwrap() = Secrets { password: Some(NEW_PASSWORD.to_owned()), next: Some(PASSWORD.to_owned()), key: None };
    let _third = next_sandbox(&objects, &host, "boot-3", &[&desk]).await;
    desk.session.attested().await.unwrap();
    assert_eq!(keys.now(), (Some(PASSWORD.to_owned()), None, None));
}

/// A model that answers every call with `answer`, and counts them.
async fn model(answer: &'static str) -> (String, Arc<Mutex<usize>>) {
    let calls = Arc::new(Mutex::new(0));
    let counted = calls.clone();
    let messages = post(move |Json(body): Json<Value>| async move {
        use axum::response::IntoResponse;
        *counted.lock().unwrap() += 1;
        if body["stream"] != json!(true) {
            return Json(json!({ "content": [{ "type": "text", "text": answer }], "stop_reason": "end_turn", "usage": { "input_tokens": 10, "output_tokens": 1 }, "model": "claude-opus-5-5" })).into_response();
        }
        let event = |value: Value| format!("event: {}\ndata: {value}\n\n", value["type"].as_str().unwrap());
        let events = [
            event(json!({ "type": "message_start", "message": { "model": "claude-opus-5-5", "usage": { "input_tokens": 10, "output_tokens": 1 } } })),
            event(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })),
            event(json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": answer } })),
            event(json!({ "type": "content_block_stop", "index": 0 })),
            event(json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } })),
            event(json!({ "type": "message_stop" })),
        ];
        ([(axum::http::header::CONTENT_TYPE, "text/event-stream")], events.concat()).into_response()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, Router::new().route("/v1/messages", messages)).into_future());
    (address, calls)
}

/// Jobs driven by the app (docs/epics/app-driven-jobs.md, WAKE-3): with
/// the pod asleep and nobody at either device, both wake it at a job's
/// time; the host starts a sandbox for the wake, the job runs once, each
/// wake hears what was taken up, and each device has the post by a sync.
#[tokio::test]
async fn two_devices_wake_the_pod_at_a_jobs_time_and_it_posts_once() {
    let objects = Arc::new(Memory::new());
    // The first sandbox has no agent: the job is put there, and not run.
    let first = boot(&objects);
    let host = host("boot-1", first.port).await;
    let desk = device(&host);
    let phone = device_with(&host, Arc::new(FixedKey(KEY.to_owned())), "phone");
    desk.session.attested().await.unwrap();
    let journal = desk.session.client(&desk.token()).await.unwrap().create_journal(None, "Mine").await.unwrap().id;
    let today = todayd_core::journal::today(todayd_core::settings::read(desk.journal.path()).day_start);
    fs::write(desk.journal.path().join(format!("{today}.md")), "<!-- entry 08:00 -->\nMorning\n").unwrap();
    fs::create_dir_all(desk.journal.path().join("jobs")).unwrap();
    let due = (chrono::Local::now().naive_local() - chrono::Duration::minutes(1)).format(todayd_core::reminders::TIME);
    fs::write(desk.journal.path().join(todayd_core::reminders::JOBS_PATH), format!("- [ ] {due} Weather\n")).unwrap();
    assert_eq!(desk.sync(&journal).await.error, None);
    phone.session.attested().await.unwrap();
    assert_eq!(phone.sync(&journal).await.error, None);
    first.end().await;
    host.running.store(false, Ordering::Relaxed);
    // Nobody at either device since.
    desk.session.ended();
    phone.session.ended();

    let (url, calls) = model("Sunny, 21°C.").await;
    let second = boot_with(&objects, Some(url));
    host.now_runs("boot-2", second.port);
    let wait = Duration::from_secs(30);
    let (a, b) = tokio::join!(desk.session.wake(wait), phone.session.wake(wait));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(a.finished && b.finished, "{a:?} {b:?}");
    let asked = host.asked.lock().unwrap().clone();
    assert!(asked.iter().rev().take(2).all(|ask| ask["start"] == json!(true) && ask["wake"] == json!(true)), "{asked:?}");
    let posted: Vec<_> = [&a, &b].iter().flat_map(|w| w.journals.iter()).filter(|j| j.posted == ["Weather"]).collect();
    assert!(!posted.is_empty() && posted.iter().all(|j| j.id == journal), "{a:?} {b:?}");
    assert_eq!(*calls.lock().unwrap(), 1, "run once");
    // The session is a wake's: nothing of mine came.
    assert_eq!(second.activity().await["wake"], json!(true));

    for device in [&desk, &phone] {
        assert_eq!(device.sync(&journal).await.error, None);
        let text = fs::read_to_string(device.journal.path().join(format!("{today}.md"))).unwrap();
        assert_eq!(text.matches("**Weather**").count(), 1, "{text}");
        let posts = todayd_core::wake::posts_since(device.journal.path(), &today, "00:00");
        assert_eq!(posts.iter().map(|p| (p.title.as_str(), p.text.as_str())).collect::<Vec<_>>(), [("Weather", "Sunny, 21°C.")]);
    }
}

/// A computer back from sleep asks for the names before its network is
/// there, and its system keeps the failure for a minute and more: the
/// addresses that proved good are used meanwhile.
#[tokio::test]
async fn a_hosted_pod_is_reached_while_its_names_are_not_found_once_it_was() {
    let sandbox = boot(&Arc::new(Memory::new()));

    // Its control plane, over https at a name only the test's DNS has.
    let made = rcgen::generate_simple_self_signed(["api.todayd.test".to_owned()]).unwrap();
    let root = reqwest::Certificate::from_der(made.cert.der()).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
    // The provider named: built with the app, rustls has two to choose from.
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider())).with_safe_default_protocol_versions().unwrap();
    let tls = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(tls.with_no_client_auth().with_single_cert(vec![made.cert.der().clone()], key).unwrap()));
    let asked = Arc::new(Mutex::new(0));
    let (salt, port, count) = (password::new_salt(), sandbox.port, asked.clone());
    let router = Router::new().route("/salt/test", get(move || async move { Json(json!({ "salt": salt, "kdf": password::KDF })) })).route(
        "/session",
        post(move || async move {
            *count.lock().unwrap() += 1;
            Json(json!({ "boot": "boot-1", "port": port, "store": { "bucket": "bucket", "region": "here" }, "credentials": { "access_key": "first", "secret_key": "secret", "session_token": "token" } }))
        }),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let control = format!("https://api.todayd.test:{}", listener.local_addr().unwrap().port());
    tokio::spawn(axum_server::tls_rustls::from_tcp_rustls(listener, tls).unwrap().serve(router.into_make_service()));

    let failed = Arc::new(Mutex::new(Vec::new()));
    let down = Arc::new(AtomicBool::new(false));
    let names = || {
        let (failed, down) = (failed.clone(), down.clone());
        Names::by(Arc::new(move |name| {
            let found = if down.load(Ordering::Relaxed) {
                failed.lock().unwrap().push(name);
                Err(std::io::Error::other("no such name"))
            } else {
                Ok(vec![std::net::Ipv4Addr::LOCALHOST.into()])
            };
            Box::pin(async move { found })
        }))
    };
    let dir = TempDir::new().unwrap();
    let access = json!({ "kind": "aws-nitro", "host": "", "control": control, "prefix": "me", "images": ["00"], "devices": "00" });
    let file = json!({ "version": 1, "pod": { "name": "test", "address": "https://test.todayd.test", "access": access } });
    fs::write(dir.path().join("pod.json"), file.to_string()).unwrap();
    let session = |names| {
        let kept = Kept::with(Secrets { next: Some(PASSWORD.to_owned()), ..Secrets::default() });
        Session::unchecked_by_name(dir.path(), Config::read(dir.path()).unwrap().unwrap(), kept, "desk", names, root.clone()).unwrap()
    };
    let used = session(names());
    used.attested().await.unwrap();
    let before = *asked.lock().unwrap();

    // Awake, and no name is found: the pod is asked for and reached all the same.
    down.store(true, Ordering::Relaxed);
    used.network_changed();
    used.attested().await.unwrap();
    assert_eq!(*asked.lock().unwrap(), before + 1);
    let looked_up = failed.lock().unwrap().clone();
    assert!(["api.todayd.test", "test.todayd.test"].iter().all(|name| looked_up.iter().any(|asked| asked == name)), "DNS is asked first: {looked_up:?}");

    // One that never reached it has nothing to go by.
    assert_eq!(session(names()).attested().await.err().expect("no address").kind, "offline");
}
