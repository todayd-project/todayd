//! A private pod's keyring (docs/areas/private-pod.md, "My password, as
//! built"): the journal key, sealed under a key the device made from my
//! password (core's attest/password.rs).
//!
//! The journal key encrypts everything the pod keeps (durable/seal.rs) and
//! never leaves the sandbox. The keyring is one object, `<prefix>/keyring`,
//! named plainly since nothing can be hidden before it is opened: the
//! generation, the salt and the Argon2id settings, which a device reads to
//! make the key, and the journal key sealed with ChaCha20-Poly1305 under
//! the key from the password. All of the header is in the seal's associated
//! data, so a host that changes the generation, the salt or the place gets
//! a keyring nothing opens. A host that puts an older keyring back is
//! refused by the generation a device remembers (`Unlock::generation`).

use std::io;

use aws_lc_rs::aead;
use serde::{Deserialize, Serialize};
use todayd_core::attest::password::{Info, Kdf};

use crate::durable::{
    Scope,
    objects::{Put, When},
    seal::{from_hex, hex},
};

pub const NAME: &str = "keyring";
const VERSION: u32 = 1;

/// The keyring as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ring {
    pub version: u32,
    pub generation: u64,
    /// In hex, as the device made it.
    pub salt: String,
    pub kdf: Kdf,
    /// 12 bytes, in hex.
    pub nonce: String,
    /// The journal key and its tag, in hex.
    pub sealed: String,
}

impl Ring {
    /// What a device is told before it unlocks.
    pub fn info(&self) -> Info {
        Info { generation: self.generation, salt: self.salt.clone(), kdf: self.kdf }
    }

    /// A keyring of `generation` at the place `prefix`, holding `journal`
    /// under the key made from my password (`password`, under `salt` and
    /// `kdf`).
    pub fn make(prefix: &str, generation: u64, salt: &str, kdf: Kdf, password: &[u8; 32], journal: &[u8; 32]) -> Self {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).expect("the OS gives random bytes");
        let mut ring = Self { version: VERSION, generation, salt: salt.to_owned(), kdf, nonce: hex(&nonce), sealed: String::new() };
        let mut bytes = journal.to_vec();
        key(password).seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(ring.associated(prefix)), &mut bytes).expect("32 bytes seal");
        ring.sealed = hex(&bytes);
        ring
    }

    /// The journal key, if `password` opens it; `PermissionDenied` if not.
    pub fn open(&self, prefix: &str, password: &[u8; 32]) -> io::Result<[u8; 32]> {
        let wrong = || io::Error::new(io::ErrorKind::PermissionDenied, "This password doesn't open the pod's key: it is wrong, or it was replaced on another device");
        let nonce: [u8; 12] = from_hex(&self.nonce).and_then(|n| n.try_into().ok()).ok_or_else(wrong)?;
        let mut bytes = from_hex(&self.sealed).ok_or_else(wrong)?;
        let opened = key(password).open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(self.associated(prefix)), &mut bytes).map_err(|_| wrong())?;
        opened.try_into().map_err(|_| wrong())
    }

    /// The header, bound to the seal.
    fn associated(&self, prefix: &str) -> Vec<u8> {
        format!("todayd keyring v{}|{}|{}|{}|{}|{}|{}", self.version, prefix.trim_matches('/'), self.generation, self.salt, self.kdf.m_kib, self.kdf.t, self.kdf.p).into_bytes()
    }
}

fn key(password: &[u8; 32]) -> aead::LessSafeKey {
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, password).expect("a 32-byte key"))
}

/// The keyring in `place` (a plain scope at the pod's prefix), with the tag
/// to write over it by; none if there is none.
pub fn read(place: &Scope) -> io::Result<Option<(Ring, String)>> {
    let Some(object) = place.get(NAME)? else { return Ok(None) };
    let ring: Ring = serde_json::from_slice(&object.bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("The pod's keyring can't be read: {e}")))?;
    if ring.version != VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("The pod's keyring is of version {}, which this pod doesn't know", ring.version)));
    }
    Ok(Some((ring, object.tag)))
}

/// Writes `ring` over the one read with `tag` (or where there was none);
/// refused if someone wrote it in between.
pub fn write(place: &Scope, ring: &Ring, tag: Option<&str>) -> io::Result<String> {
    let when = match tag {
        Some(tag) => When::Tag(tag.to_owned()),
        None => When::Absent,
    };
    match place.put(NAME, serde_json::to_vec_pretty(ring).map_err(io::Error::other)?, when)? {
        Put::Done(tag) => Ok(tag),
        Put::Refused => Err(io::Error::new(io::ErrorKind::InvalidData, "The pod's keyring was written by someone else meanwhile")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use todayd_core::attest::password::KDF;

    #[test]
    fn the_password_opens_the_journal_key_and_nothing_else_does() {
        let (password, journal) = ([1u8; 32], [2u8; 32]);
        let ring = Ring::make("me", 1, "00112233445566778899aabbccddeeff", KDF, &password, &journal);
        assert_eq!(ring.open("me", &password).unwrap(), journal);
        assert_eq!(ring.open("me", &[3u8; 32]).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        // Its header changed, or at another place: opens nothing.
        assert!(ring.open("you", &password).is_err());
        for changed in [Ring { generation: 2, ..ring.clone() }, Ring { salt: "ff".repeat(16), ..ring.clone() }, Ring { kdf: Kdf { t: 4, ..KDF }, ..ring.clone() }] {
            assert!(changed.open("me", &password).is_err());
        }
        assert!(!ring.sealed.contains(&hex(&journal)));
    }
}
