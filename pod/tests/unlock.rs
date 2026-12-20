//! A pod that starts locked and is handed its key
//! (docs/epics/private-pod-sessions.md, PP-C0): what it serves before, what
//! an unlock brings back from the object store, and what it refuses. The
//! object store is one in memory, as in `kept.rs`; the attested connection
//! the unlock comes over is `attested.rs`'s matter, and requests here go
//! straight to the router.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use todayd_pod::{
    durable::objects::{Memory, Objects},
    locked::{self, Gate},
    server,
};
use tower::ServiceExt;

const KEY: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const OTHER_KEY: &str = "0808080808080808080808080808080808080808080808080808080808080808";

/// The day the tests write, in this month: a pod packs a past month at its
/// next start, which writes the journal's objects again (the tests broke so
/// when November, their month, ended).
fn day() -> String {
    chrono::Local::now().format("%Y-%m-18").to_string()
}

/// A sandbox's pod: locked, on empty folders that go when it does.
struct Sandbox {
    router: Router,
    gate: Arc<Gate>,
    /// The credentials the object store was opened with, then renewed with.
    credentials: Arc<Mutex<Vec<String>>>,
    journals: TempDir,
    _data: TempDir,
    tickets: todayd_pod::agent::service::Tickets,
}

fn boot(objects: &Arc<Memory>) -> Sandbox {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let credentials = Arc::new(Mutex::new(Vec::new()));
    let open: locked::Open = {
        let (objects, credentials) = (objects.clone(), credentials.clone());
        Box::new(move |place, given| {
            assert_eq!((place.bucket.as_str(), place.prefix.as_str()), ("bucket", "me"));
            credentials.lock().unwrap().push(given.access_key);
            let renewed = credentials.clone();
            Ok((objects.clone() as Arc<dyn Objects>, Box::new(move |given: todayd_core::attest::unlock::Credentials| renewed.lock().unwrap().push(given.access_key)) as locked::Renew))
        })
    };
    let build: locked::Build = {
        let (journals, data) = (journals.path().to_owned(), data.path().to_owned());
        Box::new(move |durable| server::Pod::kept(journals.clone(), data.clone(), durable))
    };
    let tickets = todayd_pod::agent::service::Tickets::default();
    let gate = Arc::new(Gate::new(journals.path(), data.path(), open, build, None).with_attester(Arc::new(|_| Ok(b"a document".to_vec()))).with_tickets(tickets.clone()));
    Sandbox { router: locked::router(gate.clone()), gate, credentials, journals, _data: data, tickets }
}

fn ask(key: Option<&str>, seen: &[(&str, u64)]) -> Value {
    json!({
        "key": key,
        "plain": key.is_none(),
        "store": { "bucket": "bucket", "region": "here", "prefix": "me" },
        "credentials": { "access_key": "first", "secret_key": "secret" },
        "seen": seen.iter().map(|(id, rev)| (id.to_string(), *rev)).collect::<BTreeMap<_, _>>(),
    })
}

impl Sandbox {
    async fn send(&self, method: &str, path: &str, token: Option<&str>, headers: &[(&str, &str)], body: Vec<u8>) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self.router.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned())))
    }

    async fn post(&self, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        self.send("POST", path, token, &[("content-type", "application/json")], body.to_string().into_bytes()).await
    }

    async fn get(&self, path: &str, token: Option<&str>) -> (StatusCode, Value) {
        self.send("GET", path, token, &[], Vec::new()).await
    }

    async fn unlock(&self, body: Value) -> (StatusCode, Value) {
        self.post("/unlock", None, body).await
    }

    /// The sandbox ends as one stopped cleanly: its other files kept.
    async fn stop(self) {
        self.gate.pod().expect("unlocked").keep_files_now().await;
    }
}

/// A first session: unlocked, a device paired, a journal made with one
/// day in it. The device's token, the journal's id and its rev.
async fn first_session(objects: &Arc<Memory>, key: Option<&str>) -> (String, String, u64) {
    first_session_with(objects, ask(key, &[])).await
}

async fn first_session_with(objects: &Arc<Memory>, unlock: Value) -> (String, String, u64) {
    let sandbox = boot(objects);
    let (status, unlocked) = sandbox.unlock(unlock).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["journals"], json!([]));
    assert_eq!(unlocked["again"], json!(false));
    // No console in a sandbox: the first device's code comes with the unlock.
    let code = unlocked["pairing_code"].as_str().expect("a code for the first device").to_owned();
    let (status, paired) = sandbox.post("/api/v1/pair", None, json!({ "code": code, "device": "desk" })).await;
    assert_eq!(status, StatusCode::OK, "{paired}");
    let token = paired["token"].as_str().unwrap().to_owned();
    let (status, made) = sandbox.post("/api/v1/journals", Some(&token), json!({ "name": "Mine" })).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id = made["id"].as_str().unwrap().to_owned();
    let (status, stored) = sandbox.send("PUT", &format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token), &[("if-none-match", "*")], b"## 09:00\nA line nobody else reads\n".to_vec()).await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    let rev = stored["rev"].as_u64().unwrap();
    sandbox.stop().await;
    (token, id, rev)
}

#[tokio::test]
async fn a_locked_pod_serves_nothing_but_what_it_is_and_the_unlock() {
    let objects = Arc::new(Memory::new());
    let sandbox = boot(&objects);
    assert_eq!(sandbox.get("/health", None).await.0, StatusCode::OK);
    let (status, document) = sandbox.get("/attestation?nonce=00", None).await;
    assert_eq!((status, document), (StatusCode::OK, json!("a document")));
    for path in ["/api/v1/journals", "/api/v1/device", "/api/v1/agent", "/anything"] {
        let (status, answer) = sandbox.get(path, Some("a-token")).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::LOCKED, &json!("locked")), "{path}");
    }
    let (status, answer) = sandbox.post("/api/v1/pair", None, json!({ "code": "AAAA-AAAA", "device": "desk" })).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::LOCKED, &json!("locked")));
    // Nothing was read or written, in the store or in its folders.
    assert!(objects.names().is_empty());
    assert!(sandbox.gate.pod().is_none());
    assert_eq!(std::fs::read_dir(sandbox.journals.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_pod_unlocked_again_in_a_new_sandbox_has_everything_back() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, Some(KEY)).await;
    // The bucket holds nothing readable: no text, no file's name, no device.
    for name in objects.names() {
        let bytes = objects.raw(&name).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!name.contains(&day()[..7]) && !["nobody else", "Mine", "desk", day().as_str()].iter().any(|plain| text.contains(plain)), "{name}");
    }

    let sandbox = boot(&objects);
    assert_eq!(sandbox.get("/api/v1/journals", Some(&token)).await.0, StatusCode::LOCKED);
    let (status, unlocked) = sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["journals"], json!([{ "id": id, "name": "Mine", "rev": rev }]));
    // Its device is back with it, so no code.
    assert_eq!(unlocked.get("pairing_code"), None);
    assert_eq!(sandbox.get("/api/v1/device", Some(&token)).await, (StatusCode::OK, json!({ "name": "desk" })));
    let (status, day) = sandbox.get(&format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token)).await;
    assert_eq!((status, day), (StatusCode::OK, json!("## 09:00\nA line nobody else reads\n")));
    assert_eq!(sandbox.get("/api/v1/device", Some("another-token")).await.0, StatusCode::UNAUTHORIZED);
}

/// The device that asked goes away while the pod reads its journals back (a
/// phone put down, a computer's lid closed): the unlock is finished all the
/// same, and the next device finds the pod open. It was left locked on
/// folders that held files, and refused every unlock until its idle stop
/// (the hosted pod, 2026-12-13 15:27).
#[tokio::test]
async fn an_unlock_whose_caller_went_away_is_finished_all_the_same() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, Some(KEY)).await;
    let sandbox = boot(&objects);
    // Polled once, which starts the work, and dropped, as a request is whose connection closed.
    assert!(tokio::time::timeout(std::time::Duration::ZERO, sandbox.unlock(ask(Some(KEY), &[(&id, rev)]))).await.is_err(), "the unlock ended at once");
    let (status, unlocked) = sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["journals"], json!([{ "id": id, "name": "Mine", "rev": rev }]));
    assert_eq!(sandbox.get("/api/v1/device", Some(&token)).await, (StatusCode::OK, json!({ "name": "desk" })));
}

#[tokio::test]
async fn an_unlock_needs_a_key_or_plain_said_outright() {
    let objects = Arc::new(Memory::new());
    let sandbox = boot(&objects);
    let mut neither = ask(None, &[]);
    neither["plain"] = json!(false);
    let mut both = ask(Some(KEY), &[]);
    both["plain"] = json!(true);
    let mut zone = ask(Some(KEY), &[]);
    zone["time_zone"] = json!("Asia/Nowhere");
    for wrong in [neither, both, ask(Some("abcd"), &[]), zone] {
        let (status, answer) = sandbox.unlock(wrong).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::BAD_REQUEST, &json!("invalid")), "{answer}");
    }
    // Still locked, and still to be unlocked.
    assert!(sandbox.gate.pod().is_none());
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[])).await.0, StatusCode::OK);
}

#[tokio::test]
async fn unlocked_once_it_takes_new_credentials_with_its_key_and_refuses_another() {
    let objects = Arc::new(Memory::new());
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[])).await.0, StatusCode::OK);

    let (status, answer) = sandbox.unlock(ask(Some(OTHER_KEY), &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("other_key")));
    let (status, answer) = sandbox.unlock(ask(None, &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("other_key")));

    let mut again = ask(Some(KEY), &[]);
    again["credentials"]["access_key"] = json!("second");
    let (status, answer) = sandbox.unlock(again).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!((&answer["again"], answer.get("pairing_code")), (&json!(true), None));
    // The refused ones changed nothing.
    assert_eq!(*sandbox.credentials.lock().unwrap(), ["first", "second"]);
}

#[tokio::test]
async fn the_sessions_ticket_is_taken_from_an_unlock_with_the_key_and_the_first_kept() {
    let objects = Arc::new(Memory::new());
    let sandbox = boot(&objects);
    let with_ticket = |key: &str, boot: &str| {
        let mut ask = ask(Some(key), &[]);
        ask["meter"] = json!({ "pod": "quiet-otter", "boot": boot, "ticket": "ab".repeat(32) });
        ask
    };
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[])).await.0, StatusCode::OK);
    assert!(sandbox.tickets.lock().unwrap().is_none());
    // Another key's brings nothing in.
    assert_eq!(sandbox.unlock(with_ticket(OTHER_KEY, "b1")).await.0, StatusCode::CONFLICT);
    assert!(sandbox.tickets.lock().unwrap().is_none());
    assert_eq!(sandbox.unlock(with_ticket(KEY, "b1")).await.0, StatusCode::OK);
    assert_eq!(sandbox.unlock(with_ticket(KEY, "b2")).await.0, StatusCode::OK);
    assert_eq!(sandbox.tickets.lock().unwrap().as_ref().map(|t| t.boot.clone()).as_deref(), Some("b1"));
}

#[tokio::test]
async fn an_old_copy_put_back_is_refused_by_the_rev_a_device_saw() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, Some(KEY)).await;
    let old = objects.snapshot();
    // A second session writes more.
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await.0, StatusCode::OK);
    let (status, stored) = sandbox.send("PUT", &format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token), &[("if-match", &format!("\"{rev}\""))], b"## 09:00\nChanged\n".to_vec()).await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    let newer = stored["rev"].as_u64().unwrap();
    assert!(newer > rev);
    sandbox.stop().await;

    // The host puts the first session's bucket back.
    objects.restore(&old);
    let sandbox = boot(&objects);
    let (status, answer) = sandbox.unlock(ask(Some(KEY), &[(&id, newer)])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("old copy"), "{answer}");
    assert_eq!(sandbox.get("/api/v1/journals", Some(&token)).await.0, StatusCode::LOCKED);
    // It read files before it found out, so this sandbox is done with.
    let (status, answer) = sandbox.unlock(ask(Some(KEY), &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("Start the pod again"), "{answer}");

    // Told nothing of what was seen, a pod takes the old copy: the client
    // is what remembers.
    let sandbox = boot(&objects);
    let (status, unlocked) = sandbox.unlock(ask(Some(KEY), &[])).await;
    assert_eq!((status, &unlocked["journals"][0]["rev"]), (StatusCode::OK, &json!(rev)));
}

#[tokio::test]
async fn an_emptied_bucket_or_another_key_is_refused_when_a_journal_was_seen() {
    let objects = Arc::new(Memory::new());
    let (_token, id, rev) = first_session(&objects, Some(KEY)).await;

    // Another key finds nothing under its names: it would be an empty pod.
    let sandbox = boot(&objects);
    let (status, answer) = sandbox.unlock(ask(Some(OTHER_KEY), &[(&id, rev)])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    assert!(sandbox.gate.pod().is_none());

    objects.restore(&BTreeMap::new());
    let sandbox = boot(&objects);
    let (status, answer) = sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains(&id), "{answer}");
}

#[tokio::test]
async fn a_pod_unlocked_plain_keeps_its_journals_readable() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, None).await;
    assert!(objects.names().iter().any(|name| name.starts_with(&format!("me/j/{id}/"))), "{:?}", objects.names());
    let sandbox = boot(&objects);
    // A key now would be another pod's: the plain one's journal isn't under it.
    let (status, _) = sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(None, &[(&id, rev)])).await.0, StatusCode::OK);
    assert_eq!(sandbox.get(&format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token)).await.0, StatusCode::OK);
}

/// A file for the agent is in the object store, with its meta, before the
/// device is told it is kept: a sandbox killed right after still has it.
#[tokio::test]
async fn a_file_for_the_agent_outlives_a_sandbox_killed_after_the_answer() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, Some(KEY)).await;
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await.0, StatusCode::OK);
    let (status, upload) = sandbox.send("POST", &format!("/api/v1/journals/{id}/uploads?name=notes.txt"), Some(&token), &[], b"a secret line\n".to_vec()).await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    // Killed: nothing is flushed on the way out.
    drop(sandbox);
    for name in objects.names() {
        assert!(!String::from_utf8_lossy(&objects.raw(&name).unwrap()).contains("a secret line"), "{name}");
    }

    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await.0, StatusCode::OK);
    let (status, listed) = sandbox.get(&format!("/api/v1/journals/{id}/uploads"), Some(&token)).await;
    assert_eq!((status, &listed["uploads"]), (StatusCode::OK, &json!([upload])));
    let journal = sandbox.gate.pod().expect("unlocked").journal(&id).expect("the journal");
    assert_eq!(todayd_pod::uploads::bytes(journal.uploads(), upload["id"].as_str().unwrap()).unwrap(), b"a secret line\n");
    // Deleted, its bytes leave the object store too.
    let objects_before = objects.names().len();
    let (status, _) = sandbox.send("DELETE", &format!("/api/v1/journals/{id}/uploads/{}", upload["id"].as_str().unwrap()), Some(&token), &[], Vec::new()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(objects.names().len(), objects_before - 1);
}

// My password (PP-C4): the device sends a key made from it, which opens the
// journal key in the pod's keyring. The pod never sees the password, so
// these keys stand for ones made from two passwords.
const PASSWORD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const NEW_PASSWORD: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const SALT: &str = "00112233445566778899aabbccddeeff";
const NEW_SALT: &str = "ffeeddccbbaa99887766554433221100";

fn made(key: &str, salt: &str) -> Value {
    json!({ "key": key, "salt": salt, "kdf": { "m_kib": 65536, "t": 3, "p": 1 } })
}

/// An unlock with the key made from a password, having seen `generation`.
fn with_password(key: &str, create: bool, generation: u64, seen: &[(&str, u64)]) -> Value {
    let mut ask = ask(None, seen);
    ask["plain"] = json!(false);
    ask["password"] = made(key, SALT);
    ask["create"] = json!(create);
    ask["generation"] = json!(generation);
    ask
}

/// A new password, with the current one where there is a keyring.
fn set(new: &str, salt: &str, current: Option<&str>) -> Value {
    json!({ "new": made(new, salt), "current": current })
}

fn place() -> Value {
    json!({ "store": { "bucket": "bucket", "region": "here", "prefix": "me" }, "credentials": { "access_key": "first", "secret_key": "secret" } })
}

#[tokio::test]
async fn a_new_pod_keeps_its_journal_key_under_my_password() {
    let objects = Arc::new(Memory::new());
    // Before anything: no keyring, and an unlock not asked to make one
    // finds nothing (a new device with a password, on an emptied bucket).
    let sandbox = boot(&objects);
    assert_eq!(sandbox.post("/keyring", None, place()).await, (StatusCode::OK, json!({ "keyring": null })));
    let (status, answer) = sandbox.unlock(with_password(PASSWORD, false, 0, &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::NOT_FOUND, &json!("no_keyring")));
    assert!(objects.names().is_empty());

    let (token, id, rev) = first_session_with(&objects, with_password(PASSWORD, true, 0, &[])).await;
    let keyring = objects.raw("me/keyring").expect("a keyring at the pod's place");
    let text = String::from_utf8(keyring).unwrap();
    assert!(text.contains(SALT) && !text.contains(PASSWORD), "{text}");

    let sandbox = boot(&objects);
    let (status, info) = sandbox.post("/keyring", None, place()).await;
    assert_eq!((status, info), (StatusCode::OK, json!({ "keyring": { "generation": 1, "salt": SALT, "kdf": { "m_kib": 65536, "t": 3, "p": 1 } } })));
    // A wrong password is said so, and can be tried again: nothing was written.
    let (status, answer) = sandbox.unlock(with_password(NEW_PASSWORD, false, 1, &[(&id, rev)])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("password")), "{answer}");
    // The key itself isn't taken any more, nor plain.
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[])).await.0, StatusCode::FORBIDDEN);
    let (status, unlocked) = sandbox.unlock(with_password(PASSWORD, false, 1, &[(&id, rev)])).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["generation"], json!(1));
    let (status, day) = sandbox.get(&format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token)).await;
    assert_eq!((status, day), (StatusCode::OK, json!("## 09:00\nA line nobody else reads\n")));
    // Asked again once open: from memory.
    assert_eq!(sandbox.post("/keyring", None, place()).await.1["keyring"]["generation"], json!(1));
    // Asked to make one again where there is one: it is opened, not made.
    let (status, again) = sandbox.unlock(with_password(PASSWORD, true, 1, &[])).await;
    assert_eq!((status, &again["again"]), (StatusCode::OK, &json!(true)));
}

#[tokio::test]
async fn an_older_keyring_put_back_or_one_gone_is_refused() {
    let objects = Arc::new(Memory::new());
    let (token, _, _) = first_session_with(&objects, with_password(PASSWORD, true, 0, &[])).await;
    let first = objects.raw("me/keyring").unwrap();
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(with_password(PASSWORD, false, 1, &[])).await.0, StatusCode::OK);
    let (status, replaced) = sandbox.post("/api/v1/keyring", Some(&token), set(NEW_PASSWORD, NEW_SALT, Some(PASSWORD))).await;
    assert_eq!((status, &replaced["generation"]), (StatusCode::OK, &json!(2)), "{replaced}");
    sandbox.stop().await;

    // The host puts the first keyring back: the old password would open it,
    // but the device saw generation 2.
    objects.set_raw("me/keyring", first);
    let sandbox = boot(&objects);
    let (status, answer) = sandbox.unlock(with_password(PASSWORD, false, 2, &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("older"));
    // Taken away: refused for a device that saw one, whatever it sends.
    let mut gone = objects.snapshot();
    gone.remove("me/keyring");
    objects.restore(&gone);
    let sandbox = boot(&objects);
    for unlock in [with_password(NEW_PASSWORD, true, 2, &[]), ask(Some(KEY), &[])] {
        let mut unlock = unlock;
        unlock["generation"] = json!(2);
        let (status, answer) = sandbox.unlock(unlock).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("refused")), "{answer}");
    }
}

#[tokio::test]
async fn a_key_of_before_passwords_is_kept_under_one_without_writing_the_journal_again() {
    let objects = Arc::new(Memory::new());
    let (token, id, rev) = first_session(&objects, Some(KEY)).await;
    let before: BTreeMap<String, Vec<u8>> = objects.snapshot();

    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await.0, StatusCode::OK);
    // Only a paired device sets it.
    assert_eq!(sandbox.post("/api/v1/keyring", None, set(PASSWORD, SALT, None)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sandbox.post("/api/v1/keyring", Some("tdp_nobody"), set(PASSWORD, SALT, None)).await.0, StatusCode::UNAUTHORIZED);
    // Over a key, no current password is asked.
    let (status, answer) = sandbox.post("/api/v1/keyring", Some(&token), set(PASSWORD, SALT, None)).await;
    assert_eq!((status, answer), (StatusCode::OK, json!({ "generation": 1, "removed": 0 })));
    sandbox.stop().await;
    // Every object of the journal is as it was: only the keyring is new
    // (and the pod's other files, kept again).
    for (name, bytes) in &before {
        if !name.starts_with("me/pod") {
            assert_eq!(objects.raw(name).as_ref(), Some(bytes), "{name}");
        }
    }

    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(ask(Some(KEY), &[(&id, rev)])).await.0, StatusCode::FORBIDDEN);
    let (status, unlocked) = sandbox.unlock(with_password(PASSWORD, false, 1, &[(&id, rev)])).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let (status, day) = sandbox.get(&format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&token)).await;
    assert_eq!((status, day), (StatusCode::OK, json!("## 09:00\nA line nobody else reads\n")));
}

#[tokio::test]
async fn a_new_password_removes_every_other_device_and_the_old_one_opens_nothing() {
    let objects = Arc::new(Memory::new());
    let (desk, id, rev) = first_session_with(&objects, with_password(PASSWORD, true, 0, &[])).await;
    let sandbox = boot(&objects);
    assert_eq!(sandbox.unlock(with_password(PASSWORD, false, 1, &[(&id, rev)])).await.0, StatusCode::OK);
    let (_, code) = sandbox.post("/api/v1/pairing-codes", Some(&desk), json!({})).await;
    let (status, phone) = sandbox.post("/api/v1/pair", None, json!({ "code": code["code"], "device": "phone" })).await;
    assert_eq!(status, StatusCode::OK, "{phone}");
    let phone = phone["token"].as_str().unwrap().to_owned();
    assert_eq!(sandbox.get("/api/v1/device", Some(&phone)).await.0, StatusCode::OK);

    // Not without the current password, nor with a wrong one: nothing changes.
    let keyring = objects.raw("me/keyring").unwrap();
    for current in [None, Some(OTHER_KEY)] {
        let (status, answer) = sandbox.post("/api/v1/keyring", Some(&desk), set(NEW_PASSWORD, NEW_SALT, current)).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("password")), "{answer}");
    }
    assert_eq!(objects.raw("me/keyring").unwrap(), keyring);
    assert_eq!(sandbox.get("/api/v1/device", Some(&phone)).await.0, StatusCode::OK);
    let (status, replaced) = sandbox.post("/api/v1/keyring", Some(&desk), set(NEW_PASSWORD, NEW_SALT, Some(PASSWORD))).await;
    assert_eq!((status, replaced), (StatusCode::OK, json!({ "generation": 2, "removed": 1 })));
    // At once, in the running sandbox: the phone is told why.
    let (status, answer) = sandbox.get("/api/v1/journals", Some(&phone)).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::UNAUTHORIZED, &json!("removed")), "{answer}");
    // And the phone's unlock with the old password, as its credentials are renewed.
    let (status, answer) = sandbox.unlock(with_password(PASSWORD, false, 1, &[])).await;
    assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("password")));
    // The desk renews with the new one, and pairs if it must: it needn't.
    let mut renew = with_password(NEW_PASSWORD, false, 2, &[]);
    renew["password"] = made(NEW_PASSWORD, NEW_SALT);
    let mut desk_renews = renew.clone();
    (desk_renews["pair"], desk_renews["token"]) = (json!(true), json!(desk));
    let (status, again) = sandbox.unlock(desk_renews).await;
    assert_eq!((status, &again["again"], again.get("pairing_code")), (StatusCode::OK, &json!(true), None));
    // The phone with the new password comes back: a code for its removed token.
    let mut phone_comes_back = renew.clone();
    (phone_comes_back["pair"], phone_comes_back["token"]) = (json!(true), json!(phone));
    let (status, back) = sandbox.unlock(phone_comes_back).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    let (status, paired) = sandbox.post("/api/v1/pair", None, json!({ "code": back["pairing_code"], "device": "phone" })).await;
    assert_eq!(status, StatusCode::OK, "{paired}");
    let phone_again = paired["token"].as_str().unwrap().to_owned();
    assert_eq!(sandbox.get("/api/v1/device", Some(&phone_again)).await, (StatusCode::OK, json!({ "name": "phone" })));
    assert!(sandbox.gate.pod().is_some());
    // The phone can't set one either.
    assert_eq!(sandbox.post("/api/v1/keyring", Some(&phone), set(PASSWORD, SALT, Some(NEW_PASSWORD))).await.1["kind"], json!("removed"));
    // Kept before the answer: the next sandbox has it, not a stop away.
    drop(sandbox);

    let sandbox = boot(&objects);
    assert_eq!(sandbox.post("/keyring", None, place()).await.1["keyring"]["salt"], json!(NEW_SALT));
    assert_eq!(sandbox.unlock(with_password(PASSWORD, false, 0, &[])).await.0, StatusCode::FORBIDDEN);
    let (status, unlocked) = sandbox.unlock(renew).await;
    assert_eq!((status, &unlocked["generation"]), (StatusCode::OK, &json!(2)), "{unlocked}");
    assert_eq!(sandbox.get("/api/v1/journals", Some(&phone)).await.1["kind"], json!("removed"));
    let (status, day) = sandbox.get(&format!("/api/v1/journals/{id}/files/{}.md", day()), Some(&desk)).await;
    assert_eq!((status, day), (StatusCode::OK, json!("## 09:00\nA line nobody else reads\n")));
}
