//! Encryption of what the pod keeps in the object store, and the names it
//! is kept under (docs/epics/private-pod-store.md, Q1).
//!
//! From the customer's key two keys are made (HKDF-SHA256): one to seal
//! with, one to name with. An object is sealed in chunks of 1 MiB with
//! ChaCha20-Poly1305, under a key of its own made from the sealing key, a
//! random salt and the object's name: so a chunk can't be moved, dropped,
//! or put under another name, and no nonce is ever used twice with a key.
//! The last chunk is marked, so a cut object is refused.
//!
//! `TDS1`, the salt (32 bytes), then each chunk with its 16-byte tag.
//!
//! A name is the HMAC of the plain one, so the store's listing says
//! nothing but counts, sizes and times.

use std::{io, path::Path};

use aws_lc_rs::{aead, hkdf, hmac};

const MAGIC: &[u8; 4] = b"TDS1";
const SALT: usize = 32;
const TAG: usize = 16;
/// The plain bytes of a chunk.
pub const CHUNK: usize = 1 << 20;

pub struct Keys {
    seal: [u8; 32],
    name: hmac::Key,
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn refused(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// The customer's key in a file: 32 bytes, or 64 hex digits (and a line end).
fn master(path: &Path) -> io::Result<[u8; 32]> {
    let bytes = std::fs::read(path)?;
    let wrong = || io::Error::new(io::ErrorKind::InvalidInput, format!("{}: not a key of 32 bytes or 64 hex digits", path.display()));
    match <[u8; 32]>::try_from(bytes.as_slice()) {
        Ok(raw) => Ok(raw),
        Err(_) => {
            let text = std::str::from_utf8(&bytes).map_err(|_| wrong())?.trim();
            from_hex(text).and_then(|b| b.try_into().ok()).ok_or_else(wrong)
        }
    }
}

/// The key in a file as 64 hex digits, as an unlock carries it.
pub fn key_hex(path: &Path) -> io::Result<String> {
    Ok(hex(&master(path)?))
}

impl Keys {
    /// The keys made from the customer's key.
    pub fn new(master: &[u8; 32]) -> Self {
        let made = hkdf::Salt::new(hkdf::HKDF_SHA256, b"todayd store v1").extract(master);
        let fill = |label: &[u8]| {
            let mut out = [0u8; 32];
            made.expand(&[label], Len(32)).and_then(|okm| okm.fill(&mut out)).expect("32 bytes from HKDF");
            out
        };
        Self { seal: fill(b"seal"), name: hmac::Key::new(hmac::HMAC_SHA256, &fill(b"name")) }
    }

    /// The key in a file: 32 bytes, or 64 hex digits (and a line end).
    pub fn read(path: &Path) -> io::Result<Self> {
        Ok(Self::new(&master(path)?))
    }

    /// The name `name` is kept under.
    pub fn hidden(&self, name: &str) -> String {
        hex(hmac::sign(&self.name, name.as_bytes()).as_ref())
    }

    fn object_key(&self, salt: &[u8], name: &str) -> aead::LessSafeKey {
        let okm = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&self.seal);
        let key = okm.expand(&[name.as_bytes()], &aead::CHACHA20_POLY1305).map(aead::UnboundKey::from).expect("a key from HKDF");
        aead::LessSafeKey::new(key)
    }

    /// `plain` sealed as the object `name`.
    pub fn seal(&self, name: &str, plain: &[u8]) -> Vec<u8> {
        let mut salt = [0u8; SALT];
        aws_lc_rs::rand::fill(&mut salt).expect("random bytes");
        let key = self.object_key(&salt, name);
        let chunks = plain.len().div_ceil(CHUNK).max(1);
        let mut out = Vec::with_capacity(MAGIC.len() + SALT + plain.len() + chunks * TAG);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&salt);
        for n in 0..chunks {
            let mut chunk = plain[n * CHUNK..plain.len().min((n + 1) * CHUNK)].to_vec();
            key.seal_in_place_append_tag(nonce(n as u64, n + 1 == chunks), aead::Aad::empty(), &mut chunk).expect("sealing");
            out.extend_from_slice(&chunk);
        }
        out
    }

    /// The plain bytes of `sealed`, if it is the object `name` as this key
    /// sealed it, whole and unchanged.
    pub fn open(&self, name: &str, sealed: &[u8]) -> io::Result<Vec<u8>> {
        let body = sealed.strip_prefix(MAGIC.as_slice()).filter(|b| b.len() >= SALT + TAG).ok_or_else(|| refused("Not a sealed object"))?;
        let (salt, body) = body.split_at(SALT);
        let key = self.object_key(salt, name);
        let chunks = body.len().div_ceil(CHUNK + TAG);
        let mut out = Vec::with_capacity(body.len());
        for (n, chunk) in body.chunks(CHUNK + TAG).enumerate() {
            let mut chunk = chunk.to_vec();
            let plain = key
                .open_in_place(nonce(n as u64, n + 1 == chunks), aead::Aad::empty(), &mut chunk)
                .map_err(|_| refused("A sealed object was changed, cut, or is another's"))?;
            out.extend_from_slice(plain);
        }
        Ok(out)
    }
}

/// The chunk's number, and whether it is the last.
fn nonce(n: u64, last: bool) -> aead::Nonce {
    let mut bytes = [0u8; 12];
    bytes[..8].copy_from_slice(&n.to_be_bytes());
    bytes[11] = last as u8;
    aead::Nonce::assume_unique_for_key(bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(byte: u8) -> Keys {
        Keys::new(&[byte; 32])
    }

    #[test]
    fn what_is_sealed_opens_again_at_every_size() {
        let k = keys(1);
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 2 * CHUNK + 7] {
            let plain: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let sealed = k.seal("a", &plain);
            assert_eq!(sealed.len(), 4 + SALT + len + len.div_ceil(CHUNK).max(1) * TAG);
            assert_eq!(k.open("a", &sealed).unwrap(), plain, "{len} bytes");
        }
    }

    #[test]
    fn the_same_bytes_sealed_twice_differ_and_show_nothing() {
        let k = keys(1);
        let plain = b"Dear diary, nothing happened".repeat(10);
        let (a, b) = (k.seal("a", &plain), k.seal("a", &plain));
        assert_ne!(a, b);
        assert!(!a.windows(5).any(|w| w == b"diary"));
    }

    #[test]
    fn a_changed_cut_or_moved_object_is_refused() {
        let k = keys(1);
        let plain = vec![7u8; 2 * CHUNK + 100];
        let sealed = k.seal("a", &plain);
        // Another name, another key.
        assert!(k.open("b", &sealed).is_err());
        assert!(keys(2).open("a", &sealed).is_err());
        // One bit, anywhere.
        for at in [0, 10, 40, sealed.len() / 2, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert!(k.open("a", &changed).is_err(), "bit at {at}");
        }
        // The last chunk dropped, the first two swapped, a chunk said twice.
        let (head, body) = sealed.split_at(4 + SALT);
        let step = CHUNK + TAG;
        assert!(k.open("a", &sealed[..4 + SALT + 2 * step]).is_err());
        let swapped = [head, &body[step..2 * step], &body[..step], &body[2 * step..]].concat();
        assert!(k.open("a", &swapped).is_err());
        let twice = [head, &body[..step], body].concat();
        assert!(k.open("a", &twice).is_err());
        assert!(k.open("a", b"TDS1").is_err());
        assert!(k.open("a", b"").is_err());
    }

    #[test]
    fn a_hidden_name_is_the_same_each_time_and_says_nothing() {
        let k = keys(1);
        assert_eq!(k.hidden("content/abc"), k.hidden("content/abc"));
        assert_ne!(k.hidden("content/abc"), k.hidden("content/abd"));
        assert_ne!(k.hidden("content/abc"), keys(2).hidden("content/abc"));
        assert_eq!(k.hidden("x").len(), 64);
    }

    #[test]
    fn a_key_is_read_as_bytes_or_hex() {
        let dir = tempfile::TempDir::new().unwrap();
        let (raw, text, bad) = (dir.path().join("raw"), dir.path().join("hex"), dir.path().join("bad"));
        std::fs::write(&raw, [9u8; 32]).unwrap();
        std::fs::write(&text, format!("{}\n", "09".repeat(32))).unwrap();
        std::fs::write(&bad, "secret").unwrap();
        assert_eq!(Keys::read(&raw).unwrap().hidden("x"), Keys::read(&text).unwrap().hidden("x"));
        assert!(Keys::read(&bad).is_err());
    }
}
