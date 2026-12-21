//! What a pod answers without a token, held to so many a minute from
//! everyone together (docs/epics/done/beta-public-door.md, DOOR-3): the
//! attestation document, the keyring before the unlock, wrong keys at the
//! unlock, and wrong pairing codes on the TLS port. And the client, which
//! waits as the pod says and asks once more rather than failing.

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use todayd_core::attest::{connect, meter, unlock};
use todayd_pod::{
    durable::objects::{Memory, Objects},
    limit::DoorLimits,
    locked::{self, Gate},
    server, tls,
};
use tower::ServiceExt;

const KEY: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const OTHER_KEY: &str = "0808080808080808080808080808080808080808080808080808080808080808";
const PASSWORD: &str = "0909090909090909090909090909090909090909090909090909090909090909";
const WRONG_PASSWORD: &str = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
const SALT: &str = "00112233445566778899aabbccddeeff";

struct Sandbox {
    gate: Arc<Gate>,
    router: Router,
    _folders: (TempDir, TempDir),
}

fn boot(objects: &Arc<Memory>, limits: DoorLimits) -> Sandbox {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let open: locked::Open = {
        let objects = objects.clone();
        Box::new(move |_, _| Ok((objects.clone() as Arc<dyn Objects>, Box::new(|_: unlock::Credentials| {}) as locked::Renew)))
    };
    let build: locked::Build = {
        let (journals, data) = (journals.path().to_owned(), data.path().to_owned());
        Box::new(move |durable| server::Pod::kept(journals.clone(), data.clone(), durable))
    };
    let gate = Arc::new(Gate::new(journals.path(), data.path(), open, build, None).with_attester(Arc::new(|_| Ok(b"a document".to_vec()))).with_door_limits(limits));
    Sandbox { router: locked::router(gate.clone()), gate, _folders: (journals, data) }
}

/// A request to `router`: its status, its body, and its `Retry-After`.
async fn send(router: &Router, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value, Option<u64>) {
    let mut request = Request::builder().method(method).uri(path);
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = router.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let retry = response.headers().get(header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned())), retry)
}

fn place() -> Value {
    json!({ "store": { "bucket": "bucket", "region": "here", "prefix": "me" }, "credentials": { "access_key": "first", "secret_key": "secret" } })
}

fn with_key(key: &str, token: Option<&str>) -> Value {
    let mut ask = place();
    ask["key"] = json!(key);
    ask["token"] = json!(token);
    ask
}

fn with_password(key: &str, create: bool) -> Value {
    let mut ask = place();
    ask["password"] = json!({ "key": key, "salt": SALT, "kdf": { "m_kib": 65536, "t": 3, "p": 1 } });
    ask["create"] = json!(create);
    ask
}

fn is_too_many((status, body, retry): &(StatusCode, Value, Option<u64>)) -> bool {
    *status == StatusCode::TOO_MANY_REQUESTS && body["kind"] == json!("too_many") && retry.is_some_and(|s| (1..=60).contains(&s))
}

#[tokio::test]
async fn the_attestation_document_is_given_so_many_times_a_minute_locked_or_not() {
    let limits = DoorLimits { attestation: 3, ..DoorLimits::default() };
    let sandbox = boot(&Arc::new(Memory::new()), limits);
    for _ in 0..3 {
        assert_eq!(send(&sandbox.router, "GET", "/attestation?nonce=00", None).await.0, StatusCode::OK);
    }
    let refused = send(&sandbox.router, "GET", "/attestation?nonce=00", None).await;
    assert!(is_too_many(&refused), "{refused:?}");
    // A pod that isn't locked holds to the same.
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let pod = server::Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap().with_attester(Arc::new(|_| Ok(b"a document".to_vec()))).with_door_limits(limits);
    let router = server::router(Arc::new(pod));
    for _ in 0..3 {
        assert_eq!(send(&router, "GET", "/attestation?nonce=00", None).await.0, StatusCode::OK);
    }
    assert!(is_too_many(&send(&router, "GET", "/attestation?nonce=00", None).await));
}

#[tokio::test]
async fn the_keyring_is_read_so_many_times_a_minute_before_the_unlock_and_from_memory_after() {
    let limits = DoorLimits { keyring: 2, ..DoorLimits::default() };
    let sandbox = boot(&Arc::new(Memory::new()), limits);
    for _ in 0..2 {
        assert_eq!(send(&sandbox.router, "POST", "/keyring", Some(place())).await.0, StatusCode::OK);
    }
    assert!(is_too_many(&send(&sandbox.router, "POST", "/keyring", Some(place())).await));
    // Unlocked, it answers from memory, as often as asked.
    assert_eq!(send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, None))).await.0, StatusCode::OK);
    for _ in 0..5 {
        assert_eq!(send(&sandbox.router, "POST", "/keyring", Some(place())).await.0, StatusCode::OK);
    }
}

#[tokio::test]
async fn wrong_keys_are_held_to_five_a_minute_and_my_paired_device_isnt_held_back() {
    let sandbox = boot(&Arc::new(Memory::new()), DoorLimits::default());
    let (status, unlocked, _) = send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, None))).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let code = unlocked["pairing_code"].as_str().unwrap().to_owned();
    let (status, paired, _) = send(&sandbox.router, "POST", "/api/v1/pair", Some(json!({ "code": code, "device": "desk" }))).await;
    assert_eq!(status, StatusCode::OK, "{paired}");
    let token = paired["token"].as_str().unwrap().to_owned();

    // Five wrong keys from anyone: said so; the sixth isn't tried.
    for _ in 0..5 {
        let (status, answer, _) = send(&sandbox.router, "POST", "/unlock", Some(with_key(OTHER_KEY, None))).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::CONFLICT, &json!("other_key")));
    }
    assert!(is_too_many(&send(&sandbox.router, "POST", "/unlock", Some(with_key(OTHER_KEY, None))).await));
    // Nor is the right one without a device's token: it can't be told from a guess.
    assert!(is_too_many(&send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, None))).await));
    // My paired device, by its token, unlocks with its key as before.
    let (status, again, _) = send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, Some(&token)))).await;
    assert_eq!((status, &again["again"]), (StatusCode::OK, &json!(true)), "{again}");
    // A token that is no device's doesn't count as one.
    assert!(is_too_many(&send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, Some("not-a-token")))).await));
    assert!(sandbox.gate.pod().is_some());
}

#[tokio::test]
async fn wrong_passwords_against_a_locked_pods_keyring_count_too() {
    let objects = Arc::new(Memory::new());
    // A pod with a keyring under my password, then a new sandbox.
    let first = boot(&objects, DoorLimits::default());
    assert_eq!(send(&first.router, "POST", "/unlock", Some(with_password(PASSWORD, true))).await.0, StatusCode::OK);
    let sandbox = boot(&objects, DoorLimits { wrong_keys: 2, ..DoorLimits::default() });
    for _ in 0..2 {
        let (status, answer, _) = send(&sandbox.router, "POST", "/unlock", Some(with_password(WRONG_PASSWORD, false))).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("password")), "{answer}");
    }
    assert!(is_too_many(&send(&sandbox.router, "POST", "/unlock", Some(with_password(PASSWORD, false))).await));
    // What isn't a key tried against the keyring doesn't count: a missing one.
    let other = boot(&Arc::new(Memory::new()), DoorLimits { wrong_keys: 1, ..DoorLimits::default() });
    for _ in 0..3 {
        assert_eq!(send(&other.router, "POST", "/unlock", Some(with_password(WRONG_PASSWORD, false))).await.0, StatusCode::NOT_FOUND);
    }
}

/// The sandbox served as in a sandbox: its own TLS, the locked router.
/// The room the control plane says with my ticket.
const ROOM: u64 = 5 << 30;
const TICKET: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
const ANOTHERS_TICKET: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

/// A hosted pod's sandbox: its control plane made `TICKET` for the place
/// `me` and `ANOTHERS_TICKET` for another account's, and no other. With
/// it, how many times the control plane was asked.
fn boot_hosted(objects: &Arc<Memory>) -> (Sandbox, Arc<AtomicUsize>) {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let tickets: todayd_pod::agent::service::Tickets = Arc::default();
    let open: locked::Open = {
        let objects = objects.clone();
        Box::new(move |_, _| Ok((objects.clone() as Arc<dyn Objects>, Box::new(|_: unlock::Credentials| {}) as locked::Renew)))
    };
    let build: locked::Build = {
        let (journals, data, tickets) = (journals.path().to_owned(), data.path().to_owned(), tickets.clone());
        Box::new(move |durable| Ok(server::Pod::kept(journals.clone(), data.clone(), durable)?.with_session_ticket(tickets.clone())))
    };
    let asked = Arc::new(AtomicUsize::new(0));
    let check: locked::Check = {
        let asked = asked.clone();
        Arc::new(move |ticket: &meter::Ticket| {
            asked.fetch_add(1, Ordering::SeqCst);
            match ticket.ticket.as_str() {
                TICKET => Ok(meter::Checked { prefix: "me".into(), room: Some(ROOM) }),
                ANOTHERS_TICKET => Ok(meter::Checked { prefix: "another".into(), room: None }),
                _ => Err(locked::Unchecked::Refused),
            }
        })
    };
    let gate = Gate::new(journals.path(), data.path(), open, build, None).with_attester(Arc::new(|_| Ok(b"a document".to_vec()))).with_tickets(tickets).with_ticket_check(check);
    let gate = Arc::new(gate);
    (Sandbox { router: locked::router(gate.clone()), gate, _folders: (journals, data) }, asked)
}

fn with_ticket(mut ask: Value, ticket: &str) -> Value {
    ask["meter"] = json!({ "pod": "me", "boot": "b1", "ticket": ticket });
    ask
}

/// A hosted pod answers an unlock, and an ask for its keyring, only with
/// the ticket of its session: a stranger with no account can't unlock a
/// fresh sandbox with a store of their own, in any of the three ways, and
/// their tries use up none of the wrong keys the owner's devices share.
#[tokio::test]
async fn a_hosted_pod_is_unlocked_only_with_its_sessions_ticket() {
    let (sandbox, asked) = boot_hosted(&Arc::new(Memory::new()));
    let no_ticket = |answer: &(StatusCode, Value, Option<u64>)| answer.0 == StatusCode::FORBIDDEN && answer.1["kind"] == json!(unlock::NO_TICKET);
    let mut plain = place();
    plain["plain"] = json!(true);
    // With no ticket, with one nobody made, and with another account's.
    for ask in [with_key(KEY, None), with_password(PASSWORD, true), plain.clone()] {
        assert!(no_ticket(&send(&sandbox.router, "POST", "/unlock", Some(ask.clone())).await));
        assert!(no_ticket(&send(&sandbox.router, "POST", "/unlock", Some(with_ticket(ask.clone(), OTHER_KEY))).await));
        assert!(no_ticket(&send(&sandbox.router, "POST", "/unlock", Some(with_ticket(ask, ANOTHERS_TICKET))).await));
    }
    assert!(no_ticket(&send(&sandbox.router, "POST", "/keyring", Some(place())).await));
    assert!(sandbox.gate.pod().is_none(), "still locked");

    // Mine: the control plane is asked, the place is mine, and the pod opens.
    let before = asked.load(Ordering::SeqCst);
    let (status, keyring, _) = send(&sandbox.router, "POST", "/keyring", Some(with_ticket(place(), TICKET))).await;
    assert_eq!((status, &keyring["keyring"]), (StatusCode::OK, &Value::Null), "{keyring}");
    // The device says a room of its own: the pod's is what the control plane said with the ticket.
    let mut mine = with_ticket(with_password(PASSWORD, true), TICKET);
    mine["store"]["room"] = json!(900u64 << 30);
    let (status, unlocked, _) = send(&sandbox.router, "POST", "/unlock", Some(mine)).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(sandbox.gate.pod().unwrap().room().unwrap().room, Some(ROOM));
    assert_eq!(asked.load(Ordering::SeqCst), before + 1, "asked once: every ticket after is held to the one taken");

    // A stranger's wrong keys, any number of them, are refused for the
    // ticket and count for nothing; so is another account's ticket now.
    for _ in 0..12 {
        assert!(no_ticket(&send(&sandbox.router, "POST", "/unlock", Some(with_password(WRONG_PASSWORD, false))).await));
        assert!(no_ticket(&send(&sandbox.router, "POST", "/unlock", Some(with_ticket(with_password(WRONG_PASSWORD, false), ANOTHERS_TICKET))).await));
    }
    assert_eq!(asked.load(Ordering::SeqCst), before + 1);
    // My new device, with no token yet, isn't held back by them.
    let (status, again, _) = send(&sandbox.router, "POST", "/unlock", Some(with_ticket(with_password(PASSWORD, false), TICKET))).await;
    assert_eq!((status, &again["again"]), (StatusCode::OK, &json!(true)), "{again}");
    // With the ticket, wrong keys are still held to five a minute.
    for _ in 0..5 {
        let (status, answer, _) = send(&sandbox.router, "POST", "/unlock", Some(with_ticket(with_password(WRONG_PASSWORD, false), TICKET))).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("password")));
    }
    assert!(is_too_many(&send(&sandbox.router, "POST", "/unlock", Some(with_ticket(with_password(WRONG_PASSWORD, false), TICKET))).await));
}

/// On a hosted pod a stranger's wrong pairing codes are counted apart from
/// those of callers with the session's ticket: my new device still pairs.
#[tokio::test]
async fn a_strangers_wrong_codes_dont_keep_a_hosted_pods_owner_from_pairing() {
    let (sandbox, _) = boot_hosted(&Arc::new(Memory::new()));
    let (status, unlocked, _) = send(&sandbox.router, "POST", "/unlock", Some(with_ticket(with_password(PASSWORD, true), TICKET))).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let code = unlocked["pairing_code"].as_str().unwrap().to_owned();
    for ticket in [None, Some(ANOTHERS_TICKET), None, None, None] {
        let (status, answer, _) = send(&sandbox.router, "POST", "/api/v1/pair", Some(json!({ "code": "AAAA-AAAA", "device": "x", "ticket": ticket }))).await;
        assert_eq!((status, &answer["kind"]), (StatusCode::FORBIDDEN, &json!("bad_code")));
    }
    // The stranger's sixth isn't tried, right code or not.
    assert_eq!(send(&sandbox.router, "POST", "/api/v1/pair", Some(json!({ "code": code, "device": "x" }))).await.0, StatusCode::TOO_MANY_REQUESTS);
    let (status, paired, _) = send(&sandbox.router, "POST", "/api/v1/pair", Some(json!({ "code": code, "device": "desk", "ticket": TICKET }))).await;
    assert_eq!((status, paired["device"].as_str()), (StatusCode::OK, Some("desk")), "{paired}");
}

async fn serve_tls(router: Router) -> SocketAddr {
    let identity = tls::identity().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let config = axum_server::tls_rustls::RustlsConfig::from_config(identity.config);
    let server = axum_server::tls_rustls::from_tcp_rustls(listener, config).unwrap();
    tokio::spawn(server.serve(router.into_make_service()));
    address
}

const URL: &str = "https://me.pods.example";

#[tokio::test]
async fn wrong_pairing_codes_are_held_to_five_a_minute_on_the_tls_port() {
    let sandbox = boot(&Arc::new(Memory::new()), DoorLimits::default());
    assert_eq!(send(&sandbox.router, "POST", "/unlock", Some(with_key(KEY, None))).await.0, StatusCode::OK);
    let address = serve_tls(sandbox.router.clone()).await;
    let attested = connect::unchecked(URL, Some(address)).await.unwrap();
    let pair = || attested.http.post(format!("{URL}/api/v1/pair")).header("content-type", "application/json").body(json!({ "code": "AAAA-AAAA", "device": "x" }).to_string()).send();
    for _ in 0..5 {
        assert_eq!(pair().await.unwrap().status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(pair().await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_client_waits_as_the_pod_says_and_asks_once_more() {
    // A pod that is asked too often the first time of each.
    let (documents, keyrings) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let busy = || {
        let mut response = (StatusCode::TOO_MANY_REQUESTS, axum::Json(json!({ "kind": "too_many", "message": "wait" }))).into_response();
        response.headers_mut().insert(header::RETRY_AFTER, 1.into());
        response
    };
    let router = Router::new()
        .route(
            "/attestation",
            get({
                let documents = documents.clone();
                move || async move { if documents.fetch_add(1, Ordering::SeqCst) == 0 { busy() } else { b"a document".to_vec().into_response() } }
            }),
        )
        .route(
            "/keyring",
            post({
                let keyrings = keyrings.clone();
                move || async move { if keyrings.fetch_add(1, Ordering::SeqCst) == 0 { busy() } else { axum::Json(json!({ "keyring": null })).into_response() } }
            }),
        );
    let address = serve_tls(router).await;
    let begun = Instant::now();
    let attested = connect::unchecked(URL, Some(address)).await.unwrap();
    assert!(begun.elapsed() >= Duration::from_secs(1), "{:?}", begun.elapsed());
    assert_eq!(documents.load(Ordering::SeqCst), 2);
    let ask: unlock::Ask = serde_json::from_value(place()).unwrap();
    assert_eq!(unlock::keyring(&attested, URL, &ask).await.unwrap(), None);
    assert_eq!(keyrings.load(Ordering::SeqCst), 2);
}
