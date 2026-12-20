//! The pod gives back what it frees (docs/epics/private-pod-memory.md,
//! PM-10): a trim of the allocator is asked for once an unlock has read
//! the journals back, and after a request with a body over 1 MB. Counted,
//! not measured: the memory given back is glibc's to say, in a sandbox.
//! One test in this file, so no other test's asks are counted with it.

use std::sync::{Arc, atomic::Ordering};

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
    readings::TRIMS_ASKED,
    server,
};
use tower::ServiceExt;

const KEY: &str = "0707070707070707070707070707070707070707070707070707070707070707";

async fn send(router: &Router, method: &str, path: &str, token: Option<&str>, headers: &[(&str, &str)], body: Vec<u8>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    // As a device sends it: the middleware goes by the stated length.
    request = request.header(header::CONTENT_LENGTH, body.len());
    let response = router.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn post(router: &Router, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
    send(router, "POST", path, token, &[("content-type", "application/json")], body.to_string().into_bytes()).await
}

fn asked() -> u64 {
    TRIMS_ASKED.load(Ordering::SeqCst)
}

#[tokio::test]
async fn a_trim_is_asked_for_after_an_unlock_and_after_a_large_body() {
    let objects = Arc::new(Memory::new());
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let open: locked::Open = {
        let objects = objects.clone();
        Box::new(move |_, _| Ok((objects.clone() as Arc<dyn Objects>, Box::new(|_: todayd_core::attest::unlock::Credentials| {}) as locked::Renew)))
    };
    let build: locked::Build = {
        let (journals, data) = (journals.path().to_owned(), data.path().to_owned());
        Box::new(move |durable| server::Pod::kept(journals.clone(), data.clone(), durable))
    };
    let gate = Arc::new(Gate::new(journals.path(), data.path(), open, build, None).with_attester(Arc::new(|_| Ok(b"a document".to_vec()))));
    let router = locked::router(gate.clone());

    let before = asked();
    let unlock = json!({
        "key": KEY,
        "store": { "bucket": "bucket", "region": "here", "prefix": "me" },
        "credentials": { "access_key": "first", "secret_key": "secret" },
    });
    let (status, unlocked) = post(&router, "/unlock", None, unlock).await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(asked(), before + 1, "a trim once the unlock has read the journals back");

    let code = unlocked["pairing_code"].as_str().unwrap().to_owned();
    let (_, paired) = post(&router, "/api/v1/pair", None, json!({ "code": code, "device": "desk" })).await;
    let token = paired["token"].as_str().unwrap().to_owned();
    let (status, made) = post(&router, "/api/v1/journals", Some(&token), json!({ "name": "Mine" })).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id = made["id"].as_str().unwrap().to_owned();

    // A day of a few bytes: no trim.
    let before = asked();
    let (status, _) = send(&router, "PUT", &format!("/api/v1/journals/{id}/files/2026-11-21.md"), Some(&token), &[("if-none-match", "*")], b"## 09:00\nA line\n".to_vec()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(asked(), before, "no trim after a small body");

    // A photo of 2 MB: a trim once it is answered.
    let (status, stored) = send(&router, "PUT", &format!("/api/v1/journals/{id}/files/attachments/2026-11-21/photo.png"), Some(&token), &[("if-none-match", "*")], vec![1; 2 << 20]).await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(asked(), before + 1, "a trim after a body over 1 MB");
    gate.pod().unwrap().keep_files_now().await;
}
