//! The attestation device of a confidential Nitro Sandbox, `/dev/nsm`
//! (docs/areas/private-pod.md, "How trust is built"). The pod asks it for an
//! attestation document: what the hypervisor measured at boot, signed by
//! AWS, with up to three values of the pod's own bound into it. A client
//! checks the document (`todayd_core::attest`) before it trusts the pod.
//!
//! The device takes one ioctl: a request and a room for the answer, both
//! CBOR (the kernel's include/uapi/linux/nsm.h; the messages are those of
//! AWS's `aws-nitro-enclaves-nsm-api`). Outside a confidential sandbox there
//! is no such device.

use std::{fs, io, os::fd::AsRawFd, path::Path};

use ciborium::Value;

const DEVICE: &str = "/dev/nsm";
/// The largest answer the device gives.
const RESPONSE_MAX: usize = 0x3000;
/// The device's limits on what a document can carry.
pub const NONCE_MAX: usize = 512;
pub const USER_DATA_MAX: usize = 512;
pub const PUBLIC_KEY_MAX: usize = 1024;

/// `struct nsm_raw`: where the request is and where the answer goes.
#[repr(C)]
struct Message {
    request: libc::iovec,
    response: libc::iovec,
}

/// `_IOWR(0x0A, 0, struct nsm_raw)`.
fn ioctl_request() -> libc::c_ulong {
    ((3u32 << 30) | ((std::mem::size_of::<Message>() as u32) << 16) | (0x0a << 8)) as libc::c_ulong
}

/// What the pod binds into a document. Each is optional and opaque to AWS.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Bound {
    /// The client's random value, so an old document can't be played back.
    pub nonce: Option<Vec<u8>>,
    pub public_key: Option<Vec<u8>>,
    pub user_data: Option<Vec<u8>>,
}

/// Whether this pod runs where it can be attested.
pub fn available() -> bool {
    Path::new(DEVICE).exists()
}

/// An attestation document (a signed COSE message, as bytes) with `bound` in it.
pub fn attestation(bound: &Bound) -> io::Result<Vec<u8>> {
    let request = request(bound)?;
    let device = fs::OpenOptions::new().read(true).write(true).open(DEVICE)?;
    let mut request = request;
    let mut response = vec![0u8; RESPONSE_MAX];
    let mut message = Message {
        request: libc::iovec { iov_base: request.as_mut_ptr().cast(), iov_len: request.len() },
        response: libc::iovec { iov_base: response.as_mut_ptr().cast(), iov_len: response.len() },
    };
    if unsafe { libc::ioctl(device.as_raw_fd(), ioctl_request() as _, &mut message as *mut Message) } == -1 {
        let e = io::Error::last_os_error();
        return Err(io::Error::new(e.kind(), format!("{DEVICE}: {e}")));
    }
    response.truncate(message.response.iov_len.min(RESPONSE_MAX));
    document(&response)
}

/// `{"Attestation": {"user_data": …, "nonce": …, "public_key": …}}`, an
/// absent value as null.
fn request(bound: &Bound) -> io::Result<Vec<u8>> {
    let field = |name: &str, value: &Option<Vec<u8>>, limit: usize| -> io::Result<(Value, Value)> {
        if value.as_ref().is_some_and(|v| v.len() > limit) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("An attestation's {name} is at most {limit} bytes")));
        }
        Ok((Value::Text(name.into()), value.clone().map_or(Value::Null, Value::Bytes)))
    };
    let fields = vec![
        field("user_data", &bound.user_data, USER_DATA_MAX)?,
        field("nonce", &bound.nonce, NONCE_MAX)?,
        field("public_key", &bound.public_key, PUBLIC_KEY_MAX)?,
    ];
    let request = Value::Map(vec![(Value::Text("Attestation".into()), Value::Map(fields))]);
    let mut bytes = Vec::new();
    ciborium::into_writer(&request, &mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

/// The document out of `{"Attestation": {"document": …}}`; the device's
/// refusal is `{"Error": "<code>"}`.
fn document(response: &[u8]) -> io::Result<Vec<u8>> {
    let value: Value = ciborium::from_reader(response).map_err(|e| io::Error::other(format!("{DEVICE} answered what isn't CBOR: {e}")))?;
    let entry = |value: &Value, name: &str| -> Option<Value> {
        value.as_map()?.iter().find(|(key, _)| key.as_text() == Some(name)).map(|(_, v)| v.clone())
    };
    if let Some(Value::Bytes(document)) = entry(&value, "Attestation").and_then(|a| entry(&a, "document")) {
        return Ok(document);
    }
    match entry(&value, "Error") {
        Some(Value::Text(code)) => Err(io::Error::other(format!("{DEVICE} refused the request: {code}"))),
        _ => Err(io::Error::other(format!("{DEVICE} answered without a document"))),
    }
}

/// Bytes from hex, for a nonce in an address.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_laid_out_as_the_device_reads_it() {
        assert_eq!(std::mem::size_of::<Message>(), 32);
        assert_eq!(ioctl_request(), 0xc020_0a00);
        // As `aws-nitro-enclaves-nsm-api` writes the same request.
        let bytes = request(&Bound { nonce: Some(vec![1, 2, 3]), ..Bound::default() }).unwrap();
        let mut expected = vec![0xa1, 0x6b];
        expected.extend(b"Attestation");
        expected.extend([0xa3, 0x69]);
        expected.extend(b"user_data");
        expected.extend([0xf6, 0x65]);
        expected.extend(b"nonce");
        expected.extend([0x43, 1, 2, 3, 0x6a]);
        expected.extend(b"public_key");
        expected.push(0xf6);
        assert_eq!(bytes, expected);
        assert!(request(&Bound { nonce: Some(vec![0; NONCE_MAX + 1]), ..Bound::default() }).is_err());
    }

    #[test]
    fn reads_a_document_or_the_refusal() {
        let answer = |value: Value| {
            let mut bytes = Vec::new();
            ciborium::into_writer(&value, &mut bytes).unwrap();
            bytes
        };
        let text = |s: &str| Value::Text(s.into());
        let good = answer(Value::Map(vec![(text("Attestation"), Value::Map(vec![(text("document"), Value::Bytes(vec![9, 8]))]))]));
        assert_eq!(document(&good).unwrap(), [9, 8]);
        let refused = answer(Value::Map(vec![(text("Error"), text("InputTooLarge"))]));
        assert!(document(&refused).unwrap_err().to_string().contains("InputTooLarge"));
        assert!(document(&answer(text("Attestation"))).is_err());
        assert!(document(&[0xff, 0x00]).is_err());
    }

    #[test]
    fn reads_hex() {
        assert_eq!(from_hex("00ff10").unwrap(), [0, 255, 16]);
        assert_eq!(from_hex("").unwrap(), Vec::<u8>::new());
        assert!(from_hex("0").is_none());
        assert!(from_hex("zz").is_none());
    }
}
