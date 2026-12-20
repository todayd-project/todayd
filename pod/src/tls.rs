//! TLS that ends in the pod itself, for a pod its host must not read
//! (docs/areas/private-pod.md, "The connection"). The key is made when the
//! pod starts and never leaves its memory; the certificate is signed with
//! that same key and by nobody else. What vouches for it is the sandbox's
//! attestation document, which carries the certificate's hash
//! (`todayd_core::attest::connect`).

use std::{io, sync::Arc};

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// A name for the certificate. No client reads it: the parent routes by
/// the name a client asks for, and the client trusts the key.
const NAME: &str = "pod.todayd";

pub struct Identity {
    pub config: Arc<rustls::ServerConfig>,
    /// The hash a client finds in the attestation document.
    pub certificate_hash: [u8; 32],
}

/// A new key (ECDSA on P-256) and its certificate. The key's random bytes
/// are the kernel's, which gives none before its generator is seeded.
pub fn identity() -> io::Result<Identity> {
    let made = rcgen::generate_simple_self_signed(vec![NAME.to_string()]).map_err(io::Error::other)?;
    let certificate: CertificateDer<'static> = made.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    let certificate_hash = todayd_core::attest::connect::certificate_hash(&certificate);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .map_err(io::Error::other)?;
    // The devices' WebSocket is HTTP/1.1's.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Identity { config: Arc::new(config), certificate_hash })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_start_has_a_key_of_its_own() {
        let (first, second) = (identity().unwrap(), identity().unwrap());
        assert_ne!(first.certificate_hash, second.certificate_hash);
    }
}
