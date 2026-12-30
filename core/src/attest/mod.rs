//! The check a client makes before it trusts a private pod
//! (docs/areas/private-pod.md, "How trust is built").
//!
//! A pod running as a confidential Nitro Sandbox can ask its hypervisor for
//! an *attestation document*: what was measured when the sandbox booted (the
//! PCRs), signed by AWS, with values of the pod's own bound into it. `verify`
//! takes such a document and says yes only if all of this holds:
//!
//! - it is signed by a certificate that chains to AWS's Nitro root, which is
//!   built in here (the document brings its own copy of the root, which
//!   proves nothing and isn't looked at);
//! - the image that booted is one of the good ones (PCR0: the kernel, its
//!   command line and the initrd, and through the command line the disk);
//! - the devices present at boot are the expected ones (PCR5), so the
//!   operator added none;
//! - the sandbox isn't in debug mode, where the operator can read its
//!   console (the image's PCRs then read as zero);
//! - it carries the random value this client just sent, so it was made for
//!   this connection and isn't an old one played back, and isn't older than
//!   a few minutes by its own time either;
//! - it carries the key the connection is using, when one is expected.
//!
//! The format is AWS's, the same as a Nitro Enclave's: a COSE_Sign1 message
//! (RFC 9052) whose payload is a CBOR map, signed with ECDSA on P-384
//! (<https://docs.aws.amazon.com/enclaves/latest/user/verify-root.html>).
//! Everything in a document is the operator's to send, so it is read as
//! hostile input: nothing in it is believed before the signature is checked.

pub mod account;
pub mod code;
pub mod connect;
pub mod measure;
pub mod meter;
pub mod names;
pub mod password;
pub mod readings;
pub mod session;
pub mod unlock;

use std::{
    collections::BTreeMap,
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ciborium::Value;
use pki_types::{CertificateDer, UnixTime};

/// AWS's root certificate for Nitro attestation ("aws.nitro-enclaves", valid
/// to 2049), as published at
/// <https://aws-nitro-enclaves.amazonaws.com/AWS_NitroEnclaves_Root-G1.zip>.
/// Its SHA-256 fingerprint is `641a0321…8f79bb5b` (a test holds it whole).
const ROOT: &[u8] = include_bytes!("aws-nitro-root-g1.der");

/// A document is a few KB; a larger one isn't read.
const MAX_DOCUMENT: usize = 64 * 1024;
/// How far ahead of this clock a document's time may be.
const CLOCK_SLACK: Duration = Duration::from_secs(60);

/// What a document says, once `verify` has checked it. From `read` alone it
/// is only what somebody claims.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The sandbox's id: the parent instance's, then the sandbox's own.
    pub module_id: String,
    /// When the hypervisor made the document, by its own clock.
    pub time: SystemTime,
    /// The measurements, by index; each 48 bytes (SHA-384).
    pub pcrs: BTreeMap<u8, Vec<u8>>,
    pub nonce: Option<Vec<u8>>,
    pub public_key: Option<Vec<u8>>,
    pub user_data: Option<Vec<u8>>,
}

impl Document {
    pub fn pcr(&self, index: u8) -> &[u8] {
        self.pcrs.get(&index).map_or(&[], Vec::as_slice)
    }

    /// In debug mode the image's measurements read as zero.
    pub fn debug_mode(&self) -> bool {
        self.pcr(0).iter().all(|b| *b == 0)
    }
}

/// What a client holds a document against.
#[derive(Debug, Clone)]
pub struct Expected<'a> {
    /// The good images: PCR0 must be one of them.
    pub images: &'a [Vec<u8>],
    /// PCR5, the devices present at boot.
    pub devices: &'a [u8],
    /// The random value this client sent for this document.
    pub nonce: &'a [u8],
    /// What the document's public key must be, when the connection has one
    /// to bind (the hash of its TLS key).
    pub public_key: Option<&'a [u8]>,
    /// A document older than this by its own time is refused.
    pub max_age: Duration,
}

/// Why a document isn't trusted.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// Not a document at all, or one with a part missing or out of shape.
    Malformed(String),
    /// Its certificates don't chain to AWS's root, or weren't valid when it was made.
    Certificates(String),
    /// The signature isn't the certificate's over this content.
    Signature,
    DebugMode,
    /// PCR0 is none of the good images; what it is, in hex.
    Image(String),
    /// PCR5 isn't the expected devices; what it is, in hex.
    Devices(String),
    Nonce,
    /// Older than allowed, or from the future; its age in seconds (negative
    /// when ahead of this clock).
    Age(i64),
    PublicKey,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Malformed(why) => write!(f, "Not an attestation document: {why}"),
            Refused::Certificates(why) => write!(f, "The document's certificates don't lead to AWS's root: {why}"),
            Refused::Signature => write!(f, "The document's signature is wrong"),
            Refused::DebugMode => write!(f, "The pod runs in debug mode, where its host can read it"),
            Refused::Image(pcr0) => write!(f, "The pod runs an image that isn't a known one (PCR0 {pcr0})"),
            Refused::Devices(pcr5) => write!(f, "The pod has devices it shouldn't (PCR5 {pcr5})"),
            Refused::Nonce => write!(f, "The document wasn't made for this connection"),
            Refused::Age(seconds) => write!(f, "The document's time is {seconds} s from now"),
            Refused::PublicKey => write!(f, "The document names another key than the connection's"),
        }
    }
}

impl std::error::Error for Refused {}

/// A document taken apart, nothing checked: its claims, and what the
/// signature is over and by whom.
struct Parts {
    document: Document,
    /// The COSE protected header, as its bytes.
    protected: Vec<u8>,
    payload: Vec<u8>,
    /// r then s, 48 bytes each.
    signature: Vec<u8>,
    /// The signer's certificate, then the ones between it and the root,
    /// nearest the signer first.
    certificate: Vec<u8>,
    intermediates: Vec<Vec<u8>>,
}

/// What a document claims, **unchecked**: for showing what a sandbox
/// reports (to learn a new image's PCRs), never for trusting one.
pub fn read(bytes: &[u8]) -> Result<Document, Refused> {
    Ok(parts(bytes)?.document)
}

/// The document's content if it can be trusted, held against `expected`;
/// `now` is this device's clock.
pub fn verify(bytes: &[u8], expected: &Expected<'_>, now: SystemTime) -> Result<Document, Refused> {
    let parts = parts(bytes)?;
    // The certificates are held against the document's own time, not this
    // clock: the signer's is made seconds before the document and lasts
    // three hours, so a clock a few seconds behind would find it not yet
    // valid. This clock decides the document's age below, with some slack,
    // which holds the certificates to the same window.
    signed_by_aws(&parts, parts.document.time)?;
    let document = parts.document;

    if document.debug_mode() {
        return Err(Refused::DebugMode);
    }
    if !expected.images.iter().any(|image| image.as_slice() == document.pcr(0)) {
        return Err(Refused::Image(hex(document.pcr(0))));
    }
    if document.pcr(5) != expected.devices {
        return Err(Refused::Devices(hex(document.pcr(5))));
    }
    if expected.nonce.is_empty() || document.nonce.as_deref() != Some(expected.nonce) {
        return Err(Refused::Nonce);
    }
    let age = match now.duration_since(document.time) {
        Ok(age) => age.as_secs() as i64,
        Err(ahead) => -(ahead.duration().as_secs() as i64),
    };
    if age > expected.max_age.as_secs() as i64 || age < -(CLOCK_SLACK.as_secs() as i64) {
        return Err(Refused::Age(age));
    }
    if let Some(key) = expected.public_key {
        if document.public_key.as_deref() != Some(key) {
            return Err(Refused::PublicKey);
        }
    }
    Ok(document)
}

/// The chain from the signer's certificate to AWS's root, valid at `at`,
/// then the signature over the content.
fn signed_by_aws(parts: &Parts, at: SystemTime) -> Result<(), Refused> {
    let algorithm = webpki::aws_lc_rs::ECDSA_P384_SHA384;
    let chain = |e: webpki::Error| Refused::Certificates(format!("{e:?}"));
    let root = CertificateDer::from(ROOT);
    let anchor = webpki::anchor_from_trusted_cert(&root).map_err(chain)?;
    let leaf = CertificateDer::from(parts.certificate.as_slice());
    let signer = webpki::EndEntityCert::try_from(&leaf).map_err(chain)?;
    let intermediates: Vec<CertificateDer<'_>> = parts.intermediates.iter().map(|c| CertificateDer::from(c.as_slice())).collect();
    let time = UnixTime::since_unix_epoch(at.duration_since(UNIX_EPOCH).unwrap_or_default());
    // The certificates name no purpose of their own (no extended key usage).
    signer
        .verify_for_usage(&[algorithm], &[anchor], &intermediates, time, webpki::KeyUsage::server_auth(), None, None)
        .map_err(chain)?;

    // What COSE signs (RFC 9052, 4.4): the protected header and the
    // payload, in a frame of its own.
    let signed = Value::Array(vec![
        Value::Text("Signature1".into()),
        Value::Bytes(parts.protected.clone()),
        Value::Bytes(Vec::new()),
        Value::Bytes(parts.payload.clone()),
    ]);
    let mut message = Vec::new();
    ciborium::into_writer(&signed, &mut message).map_err(|e| Refused::Malformed(e.to_string()))?;
    signer.verify_signature(algorithm, &message, &der_signature(&parts.signature)).map_err(|_| Refused::Signature)
}

/// COSE carries an ECDSA signature as r then s; a certificate's verifier
/// reads the two as DER integers in a sequence.
fn der_signature(raw: &[u8]) -> Vec<u8> {
    let integer = |bytes: &[u8]| {
        let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len().saturating_sub(1));
        let mut body = bytes[start..].to_vec();
        // DER integers are signed: a leading 1 bit would read as negative.
        if body.first().is_none_or(|b| b & 0x80 != 0) {
            body.insert(0, 0);
        }
        let mut out = vec![0x02, body.len() as u8];
        out.extend(body);
        out
    };
    let (r, s) = raw.split_at(raw.len() / 2);
    let body = [integer(r), integer(s)].concat();
    // Two 49-byte integers at most: 102 bytes, a one-byte length.
    let mut out = vec![0x30, body.len() as u8];
    out.extend(body);
    out
}

fn parts(bytes: &[u8]) -> Result<Parts, Refused> {
    let bad = |why: &str| Refused::Malformed(why.to_string());
    if bytes.len() > MAX_DOCUMENT {
        return Err(bad("too large"));
    }
    let message: Value = ciborium::from_reader(bytes).map_err(|_| bad("not CBOR"))?;
    // A COSE_Sign1, with or without its tag (18).
    let message = match message {
        Value::Tag(18, inner) => *inner,
        other => other,
    };
    let Value::Array(items) = message else { return Err(bad("not a signed message")) };
    let [Value::Bytes(protected), Value::Map(_), Value::Bytes(payload), Value::Bytes(signature)] = items.as_slice() else {
        return Err(bad("not a signed message"));
    };
    // The header must say ES384 (algorithm -35, under label 1): the one the check is made with.
    let header: Value = ciborium::from_reader(protected.as_slice()).map_err(|_| bad("its header isn't CBOR"))?;
    let algorithm = header.as_map().and_then(|m| m.iter().find(|(k, _)| k.as_integer() == Some(1.into()))).and_then(|(_, v)| v.as_integer());
    if algorithm != Some((-35).into()) {
        return Err(bad("signed with another algorithm than ES384"));
    }
    if signature.len() != 96 {
        return Err(bad("its signature isn't 96 bytes"));
    }

    let content: Value = ciborium::from_reader(payload.as_slice()).map_err(|_| bad("its content isn't CBOR"))?;
    let Value::Map(fields) = content else { return Err(bad("its content isn't a map")) };
    let field = |name: &str| fields.iter().find(|(k, _)| k.as_text() == Some(name)).map(|(_, v)| v);
    let optional_bytes = |name: &str, limit: usize| -> Result<Option<Vec<u8>>, Refused> {
        match field(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bytes(b)) if b.len() <= limit => Ok(Some(b.clone())),
            Some(_) => Err(Refused::Malformed(format!("its {name} is out of shape"))),
        }
    };

    let module_id = field("module_id").and_then(Value::as_text).filter(|id| !id.is_empty()).ok_or_else(|| bad("no module id"))?.to_string();
    if field("digest").and_then(Value::as_text) != Some("SHA384") {
        return Err(bad("measured with another digest than SHA384"));
    }
    let milliseconds = field("timestamp").and_then(Value::as_integer).and_then(|t| u64::try_from(t).ok()).filter(|t| *t > 0).ok_or_else(|| bad("no time"))?;
    let time = UNIX_EPOCH + Duration::from_millis(milliseconds);

    let Some(Value::Map(entries)) = field("pcrs") else { return Err(bad("no measurements")) };
    let mut pcrs = BTreeMap::new();
    for (index, value) in entries {
        let index = index.as_integer().and_then(|i| u8::try_from(i).ok()).filter(|i| *i < 32).ok_or_else(|| bad("a measurement's index is out of range"))?;
        let Value::Bytes(value) = value else { return Err(bad("a measurement isn't bytes")) };
        if value.len() != 48 {
            return Err(bad("a measurement isn't 48 bytes"));
        }
        pcrs.insert(index, value.clone());
    }
    if pcrs.is_empty() {
        return Err(bad("no measurements"));
    }

    let Some(Value::Bytes(certificate)) = field("certificate") else { return Err(bad("no certificate")) };
    // The bundle starts at the root, which is ours to supply, and ends next
    // to the signer.
    let Some(Value::Array(bundle)) = field("cabundle") else { return Err(bad("no certificate bundle")) };
    let mut intermediates = Vec::new();
    for entry in bundle.iter().skip(1).rev() {
        let Value::Bytes(der) = entry else { return Err(bad("a certificate of the bundle isn't bytes")) };
        intermediates.push(der.clone());
    }
    if bundle.is_empty() || intermediates.len() > 8 {
        return Err(bad("a certificate bundle of the wrong length"));
    }

    Ok(Parts {
        document: Document {
            module_id,
            time,
            pcrs,
            nonce: optional_bytes("nonce", 512)?,
            public_key: optional_bytes("public_key", 1024)?,
            user_data: optional_bytes("user_data", 512)?,
        },
        protected: protected.clone(),
        payload: payload.clone(),
        signature: signature.clone(),
        certificate: certificate.clone(),
        intermediates,
    })
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Bytes from hex, as a hash is pasted in.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests;
