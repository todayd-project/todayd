//! A file refused for its size is told so (docs/epics/private-pod-memory.md,
//! PM-11): over a real socket, a device sending a body over a private pod's
//! limit gets the pod's words, not a reset connection, and the pod holds
//! none of the body. One test in this file, so the pod's count of bodies
//! is this test's alone.

use std::sync::Arc;

use tempfile::TempDir;
use todayd_pod::{
    devices,
    durable::{
        Durable, Mode,
        objects::{Memory, Objects},
        seal::Keys,
    },
    journals,
    readings::Source,
    server,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_body_over_a_private_pods_limit_gets_the_words_every_time() {
    let (parent, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let objects: Arc<dyn Objects> = Arc::new(Memory::new());
    let durable = Arc::new(Durable::new(objects, "pod", Some(Keys::new(&[7; 32])), Mode::Encrypted, data.path()).unwrap());
    durable.start().unwrap();
    let pod = Arc::new(server::Pod::kept(parent.path().to_owned(), data.path().to_owned(), durable).unwrap());
    let id = journals::add(parent.path(), data.path(), None, "Journal").unwrap().id;
    let token = devices::add(data.path(), "desktop").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod)).into_future());

    let client = reqwest::Client::new();
    let body = vec![3u8; 32 << 20];
    for n in 0..10 {
        let sent = client
            .put(format!("{address}/api/v1/journals/{id}/files/attachments/2026-11-21/large-{n}.png"))
            .bearer_auth(&token)
            .header("if-none-match", "*")
            .body(body.clone())
            .send()
            .await;
        let answer = sent.unwrap_or_else(|e| panic!("send {n}: {e:?}"));
        assert_eq!(answer.status().as_u16(), 413, "send {n}");
        let bytes = answer.bytes().await.unwrap_or_else(|e| panic!("send {n}: {e:?}"));
        let said: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(said["kind"], "too_large", "send {n}");
        assert_eq!(said["message"], "This file is 32 MB; this pod takes files of 24 MB at most", "send {n}");
    }
    // The bodies refused were never held as the pod's.
    let peak = Source::none().read().pod.bodies_peak_kb;
    assert!(peak <= 1024, "the pod's bodies reached {peak} kB");

    // And the pod goes on taking what fits.
    let fits = client.put(format!("{address}/api/v1/journals/{id}/files/attachments/2026-11-21/small.png")).bearer_auth(&token).header("if-none-match", "*").body(vec![4u8; 1 << 20]).send().await.unwrap();
    assert_eq!(fits.status().as_u16(), 200);
}
