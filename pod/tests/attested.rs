//! A private pod's connection, end to end on this computer: TLS that ends
//! in the pod, and a client that checks the pod's attestation before it
//! trusts it (docs/areas/private-pod.md, "The connection"). No test runs in
//! a sandbox, so the pod's attestation device is a stand-in that gives a
//! document recorded from a real one, which is also what a host would have
//! to play back to pass for a sandbox. The check passing for real is tried
//! on the AWS host (`todayd-pod attest`).

use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use todayd_core::attest::{self, Refused, connect};
use todayd_pod::{nsm, server, tls};

fn recorded() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../core/src/attest/recorded/boot1.cbor")).unwrap()
}

/// A pod serving its API over TLS of its own, whose attestation device
/// gives the recorded document whatever it is asked to bind. Returns its
/// address and what the device was asked.
async fn start() -> (String, Arc<Mutex<Vec<nsm::Bound>>>, [u8; 32], TempDir, TempDir) {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let identity = tls::identity().unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let pod = server::Pod::new(journals.path().to_owned(), data.path().to_owned())
        .unwrap()
        .with_certificate(identity.certificate_hash)
        .with_attester(Arc::new(move |bound| {
            log.lock().unwrap().push(bound.clone());
            Ok(recorded())
        }));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let config = axum_server::tls_rustls::RustlsConfig::from_config(identity.config);
    let server = axum_server::tls_rustls::from_tcp_rustls(listener, config).unwrap();
    tokio::spawn(server.serve(server::router(Arc::new(pod)).into_make_service()));
    (format!("https://test.pods.example:{}", address.port()), asked, identity.certificate_hash, journals, data)
}

#[tokio::test]
async fn a_pod_asks_its_device_for_the_callers_nonce_and_its_own_certificate() {
    let (url, asked, certificate_hash, _journals, _data) = start().await;
    let address = Some(format!("127.0.0.1:{}", url.rsplit(':').next().unwrap()).parse().unwrap());
    // Unchecked, a client reads whatever is given over the pod's own TLS.
    let claims = connect::claims(&url, address).await.unwrap();
    assert_eq!(claims, attest::read(&recorded()).unwrap());
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].nonce.as_ref().map(Vec::len), Some(32));
    assert_eq!(asked[0].public_key.as_deref(), Some(&certificate_hash[..]));
}

#[tokio::test]
async fn a_real_sandboxs_document_played_back_by_another_server_is_refused() {
    let (url, _asked, _hash, _journals, _data) = start().await;
    let address = Some(format!("127.0.0.1:{}", url.rsplit(':').next().unwrap()).parse().unwrap());
    let document = attest::read(&recorded()).unwrap();
    let (images, devices) = (vec![document.pcr(0).to_vec()], document.pcr(5).to_vec());
    let pod = connect::Pod { url: &url, address, images: &images, devices: &devices };
    // The image and the devices are right and AWS signed it: it was made
    // for another connection, at another time, and names no key of this one.
    match connect::connect(&pod).await {
        Err(connect::Error::Refused(Refused::Nonce)) => {}
        other => panic!("{other:?}"),
    }
}

/// What carries the connection ends it itself, with a certificate of its
/// own, and sends the ask on to the sandbox with a redirect: followed, the
/// sandbox's own document would pass on a second connection while the
/// first, to the one between, stayed open for the unlock that comes next
/// and carries the key from my password (an independent review,
/// 2026-11-28). No redirect is followed: the sandbox is never asked, and
/// nothing is trusted.
#[tokio::test]
async fn a_redirect_from_whoever_is_between_is_not_followed() {
    let (url, asked, _hash, _journals, _data) = start().await;
    let between = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let to = url.clone();
        let router = axum::Router::new().fallback(move |uri: axum::http::Uri| {
            let to = format!("{to}{}", uri.path_and_query().map_or("/", |p| p.as_str()));
            async move { axum::response::Redirect::temporary(&to) }
        });
        let config = axum_server::tls_rustls::RustlsConfig::from_config(tls::identity().unwrap().config);
        tokio::spawn(axum_server::tls_rustls::from_tcp_rustls(listener, config).unwrap().serve(router.into_make_service()));
        port
    };
    let document = attest::read(&recorded()).unwrap();
    let (images, devices) = (vec![document.pcr(0).to_vec()], document.pcr(5).to_vec());
    let there = format!("https://test.pods.example:{between}");
    let pod = connect::Pod { url: &there, address: Some(format!("127.0.0.1:{between}").parse().unwrap()), images: &images, devices: &devices };
    match connect::connect(&pod).await {
        Err(connect::Error::Unreachable(why)) => assert!(why.contains("307"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(asked.lock().unwrap().is_empty(), "the sandbox was asked through the redirect");
    assert!(connect::claims(&there, pod.address).await.is_err());
}
