//! A connection to a private pod that is trusted through its attestation,
//! not through a certificate authority (docs/areas/private-pod.md, "The
//! connection").
//!
//! TLS ends inside the sandbox, with a key the sandbox made when it booted
//! and a certificate it signed itself. A certificate from a public
//! authority would prove nothing here: the operator holds the domain. So:
//!
//! 1. The client connects and takes whatever certificate the server shows,
//!    remembering its hash. The handshake itself is checked as always: the
//!    server proves it holds that certificate's key.
//! 2. On that connection it asks for an attestation document with a fresh
//!    random value, and checks it (`verify`). The document must name the
//!    hash of the very certificate the connection is using, so the key is
//!    one that a sandbox of a good image made, and whoever sits between
//!    (the parent, which carries every packet) can't have swapped it.
//! 3. From then on the client accepts that certificate and no other: a
//!    later connection that shows another one fails in its handshake.
//!
//! Nothing but the request for the document is sent before step 2 passes.
//!
//! What sits between carries the first connection too, and may end it
//! itself with a certificate of its own. So that nothing it set up before
//! step 2 is used after it (an independent review, 2026-11-28):
//!
//! - **No redirect is followed.** Sent elsewhere, the request would open a
//!   second connection, to the sandbox, whose document passes, while the
//!   first, ended by whoever sent the redirect, waited to be used again for
//!   the unlock, which carries the key from my password.
//! - **The document must name the certificate of the connection that
//!   carried it** (`fetch`), not of whichever handshake came last.
//! - **The client that asked is thrown away** once the document passes, its
//!   open connections and TLS sessions with it. What comes back from
//!   `connect` is a new one that has only ever known the one certificate.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
};
use sha2::{Digest, Sha256};

use super::{Document, Expected, Refused, hex, verify};

/// A document older than this by its own time is refused. It is made for
/// the request, so this is the two clocks' disagreement, not a wait.
const MAX_AGE: Duration = Duration::from_secs(300);
/// The wait for the document. Everything after it on the same client has
/// the waits of any pod's client (`sync::client`).
const TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// A pod that says it is asked too often (`429`, docs/epics/done/beta-public-door.md,
/// DOOR-3) is asked once more after the wait it gives, at most this.
pub const BUSY_WAIT_MAX: Duration = Duration::from_secs(60);

/// How long to wait before asking again a pod that answered `response`:
/// none unless it said it is asked too often.
pub(crate) fn busy_wait(response: &reqwest::Response) -> Option<Duration> {
    if response.status() != reqwest::StatusCode::TOO_MANY_REQUESTS {
        return None;
    }
    let said = response.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
    Some(Duration::from_secs(said.unwrap_or(5).clamp(1, BUSY_WAIT_MAX.as_secs())))
}

/// What a pod's certificate is named by in its attestation document.
pub fn certificate_hash(der: &[u8]) -> [u8; 32] {
    Sha256::digest(der).into()
}

/// Where a private pod is and what it must be.
#[derive(Debug, Clone)]
pub struct Pod<'a> {
    /// `https://<name>[:port]`; the name is what the parent routes by.
    pub url: &'a str,
    /// Where to connect in place of what the name resolves to.
    pub address: Option<SocketAddr>,
    /// The good images (PCR0) and the devices present at boot (PCR5).
    pub images: &'a [Vec<u8>],
    pub devices: &'a [u8],
}

/// A client that talks to one attested pod, and how the check went.
#[derive(Debug)]
pub struct Attested {
    pub http: reqwest::Client,
    /// The same check for a connection `http` doesn't make (the pod's
    /// WebSocket): this pod's certificate and no other.
    pub tls: Arc<rustls::ClientConfig>,
    /// Where connections go, when it isn't what the name resolves to.
    pub address: Option<SocketAddr>,
    pub document: Document,
    /// Connecting and getting the document, then checking it.
    pub fetched_in: Duration,
    pub checked_in: Duration,
}

#[derive(Debug)]
pub enum Error {
    /// The pod wasn't reached, or gave no document.
    Unreachable(String),
    Refused(Refused),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable(why) => write!(f, "The pod gave no attestation document: {why}"),
            Error::Refused(refused) => refused.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// What the pod at `url` claims to be, **unchecked**, over a connection
/// that trusts nothing: to learn a new image's measurements.
pub async fn claims(url: &str, address: Option<SocketAddr>) -> Result<Document, Error> {
    let asks = asking(&Arc::new(OneCertificate::new()), url, address)?;
    let (bytes, _, _) = fetch(&asks, url, &nonce()).await?;
    super::read(&bytes).map_err(Error::Refused)
}

/// A connection to whatever answers at `url`, **unchecked**: for tests of
/// what goes over a checked connection, on a computer that is no sandbox
/// and so has no document to show. Not in any build of an app or a pod.
#[cfg(feature = "unattested")]
pub async fn unchecked(url: &str, address: Option<SocketAddr>) -> Result<Attested, Error> {
    let keys = Arc::new(OneCertificate::new());
    let (bytes, shown, fetched_in) = fetch(&asking(&keys, url, address)?, url, &nonce()).await?;
    keys.trust(shown);
    let (http, tls) = pinned(&keys, url, address)?;
    let document = Document { module_id: String::from_utf8_lossy(&bytes).into_owned(), time: SystemTime::now(), pcrs: Default::default(), nonce: None, public_key: None, user_data: None };
    Ok(Attested { http, tls, address, document, fetched_in, checked_in: Duration::ZERO })
}

/// Connects to `pod` and checks what it is. The client that comes back
/// talks to that sandbox only.
pub async fn connect(pod: &Pod<'_>) -> Result<Attested, Error> {
    let keys = Arc::new(OneCertificate::new());
    let nonce = nonce();
    // The client that asks lives no longer than the ask.
    let (bytes, shown, fetched_in) = fetch(&asking(&keys, pod.url, pod.address)?, pod.url, &nonce).await?;
    let started = Instant::now();
    let expected = Expected { images: pod.images, devices: pod.devices, nonce: &nonce, public_key: Some(&shown), max_age: MAX_AGE };
    let document = verify(&bytes, &expected, SystemTime::now()).map_err(Error::Refused)?;
    keys.trust(shown);
    let (http, tls) = pinned(&keys, pod.url, pod.address)?;
    Ok(Attested { http, tls, address: pod.address, document, fetched_in, checked_in: started.elapsed() })
}

fn nonce() -> [u8; 32] {
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).expect("the OS gives random bytes");
    nonce
}

/// The document asked of `url`, the hash of the certificate shown by the
/// connection that answered, and how long it took.
async fn fetch(http: &reqwest::Client, url: &str, nonce: &[u8]) -> Result<(Vec<u8>, [u8; 32], Duration), Error> {
    // Why, in a few words: the innermost cause, which says more than
    // "error sending request", and never the address asked, which ends in
    // 64 digits of nonce (the developer's phone, 2026-11-25).
    let unreachable = |e: reqwest::Error| {
        if e.is_timeout() {
            return Error::Unreachable("it took too long to answer".into());
        }
        let mut cause: &(dyn std::error::Error + 'static) = &e;
        while let Some(inner) = cause.source() {
            cause = inner;
        }
        Error::Unreachable(if std::ptr::addr_eq(cause, &e) { e.without_url().to_string() } else { cause.to_string() })
    };
    let started = Instant::now();
    let ask = || http.get(format!("{}/attestation?nonce={}", url.trim_end_matches('/'), hex(nonce))).timeout(TIMEOUT).send();
    let mut response = ask().await.map_err(unreachable)?;
    // Asked too often (every caller together): once more, after its wait.
    if let Some(wait) = busy_wait(&response) {
        tokio::time::sleep(wait).await;
        response = ask().await.map_err(unreachable)?;
    }
    if !response.status().is_success() {
        return Err(Error::Unreachable(format!("it answered {}", response.status())));
    }
    let shown = response.extensions().get::<reqwest::tls::TlsInfo>().and_then(|tls| tls.peer_certificate()).map(certificate_hash).ok_or_else(|| Error::Unreachable("no certificate was shown".into()))?;
    let bytes = response.bytes().await.map_err(unreachable)?;
    Ok((bytes.to_vec(), shown, started.elapsed()))
}

/// The TLS settings of a connection checked by `keys`, with no session
/// kept from one connection for the next: a session resumed shows no
/// certificate, so one begun before `keys` trusted a certificate would
/// never meet the check.
fn tls(keys: &Arc<OneCertificate>) -> Result<rustls::ClientConfig, Error> {
    let mut tls = rustls::ClientConfig::builder_with_provider(keys.provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::Unreachable(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(keys.clone())
        .with_no_client_auth();
    tls.resumption = rustls::client::Resumption::disabled();
    Ok(tls)
}

/// A client over `tls` for `url`, connecting to `address` if given. It
/// follows no redirect, and says which certificate each answer's
/// connection showed (`fetch`).
fn http(tls: &rustls::ClientConfig, url: &str, address: Option<SocketAddr>) -> Result<reqwest::Client, Error> {
    let bad = |why: String| Error::Unreachable(why);
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(tls.clone())
        .tls_info(true)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .no_proxy();
    if let Some(address) = address {
        let parsed = reqwest::Url::parse(url).map_err(|e| bad(e.to_string()))?;
        let host = parsed.host_str().ok_or_else(|| bad(format!("{url} names no host")))?;
        builder = builder.resolve(host, address);
    }
    builder.build().map_err(|e| bad(e.to_string()))
}

/// The client that asks for the document: it takes any certificate, since
/// `keys` trusts none yet, and is dropped once it has asked.
fn asking(keys: &Arc<OneCertificate>, url: &str, address: Option<SocketAddr>) -> Result<reqwest::Client, Error> {
    http(&tls(keys)?, url, address)
}

/// The client for everything after the check, and its TLS settings for a
/// connection it doesn't make (the WebSocket): made new once `keys` trusts
/// the sandbox's certificate, so it has no connection and no TLS session
/// from before, and every handshake of its own meets that certificate or
/// fails.
fn pinned(keys: &Arc<OneCertificate>, url: &str, address: Option<SocketAddr>) -> Result<(reqwest::Client, Arc<rustls::ClientConfig>), Error> {
    debug_assert!(keys.state.lock().expect("not poisoned").trusted.is_some());
    let tls = tls(keys)?;
    Ok((http(&tls, url, address)?, Arc::new(tls)))
}

/// The certificate check of an attested connection: any certificate until
/// one is trusted, then that one only. Names, dates and authorities mean
/// nothing here; the attestation document is what vouches for the key.
#[derive(Debug)]
struct OneCertificate {
    provider: Arc<CryptoProvider>,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    trusted: Option<[u8; 32]>,
}

impl OneCertificate {
    fn new() -> Self {
        Self { provider: Arc::new(rustls::crypto::aws_lc_rs::default_provider()), state: Mutex::default() }
    }

    fn trust(&self, hash: [u8; 32]) {
        self.state.lock().expect("not poisoned").trusted = Some(hash);
    }
}

impl ServerCertVerifier for OneCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        // Any certificate until one is trusted: which one a connection showed is read off the
        // answer it carried (`fetch`), and nothing is sent on it but the ask for the document.
        match self.state.lock().expect("not poisoned").trusted {
            Some(trusted) if trusted != certificate_hash(end_entity) => Err(rustls::Error::General("not the certificate of the attested pod".into())),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    // That the server holds the certificate's key is checked as in any handshake.
    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(verifier: &OneCertificate, certificate: &[u8]) -> Result<ServerCertVerified, rustls::Error> {
        let name = ServerName::try_from("pod.example").unwrap();
        verifier.verify_server_cert(&CertificateDer::from(certificate), &[], &name, &[], UnixTime::since_unix_epoch(Duration::ZERO))
    }

    #[test]
    fn any_certificate_until_one_is_trusted_then_that_one_only() {
        let verifier = OneCertificate::new();
        assert!(check(&verifier, b"first").is_ok());
        assert!(check(&verifier, b"second").is_ok());
        verifier.trust(certificate_hash(b"second"));
        assert!(check(&verifier, b"second").is_ok());
        assert!(check(&verifier, b"first").is_err());
    }
}
