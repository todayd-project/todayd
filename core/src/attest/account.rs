//! An account on the control plane (docs/epics/beta-path.md, PATH-1;
//! docs/epics/beta-accounts.md, ACCT-1): a signing key made from my
//! password, and the asks signed with it. The format is here only: the app
//! signs with `sign`, the control plane checks with `check`.
//!
//! The key is Ed25519. Its seed is Argon2id of the password under a salt of
//! the account's own, with the keyring's settings (`password::KDF`) and
//! nothing weaker, passed through HKDF-SHA256 with a label of its own: so
//! it is never the key that opens the keyring, even under the same salt,
//! and the keyring's key can't be had from it. The app makes the salt when
//! it makes the account; the control plane keeps it and hands it out by the
//! pod's name.
//!
//! An ask is JSON; its exact bytes are signed, after a label that says what
//! they are, and travel as a string beside the signature (`Signed`), so no
//! two programs have to write the same JSON alike. It names the pod, the
//! time and a random value: the control plane takes it within `WINDOW` of
//! its own clock, and each random value once (`Taken`).

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use aws_lc_rs::{
    hkdf,
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use serde::{Deserialize, Serialize};

use super::{from_hex, hex, password};

/// What the seed is made under after Argon2id: no other key of the app's
/// is made with this label.
const SEED_LABEL: &[u8] = b"todayd account signing key v1";
/// Signed before an ask's bytes: a signature over anything else is no ask.
const ASK_LABEL: &[u8] = b"todayd ask v1\n";
/// How far an ask's time may be from the control plane's, either way.
pub const WINDOW: Duration = Duration::from_secs(120);
/// An ask's random value, in bytes.
const NONCE_LEN: usize = 16;
/// The longest ask read: they are a hundred bytes or so.
const ASK_MAX: usize = 4096;

/// What a session ask is called in `Ask::what`.
pub const SESSION: &str = "session";
/// A note shared by a link (docs/epics/share-note.md): a new share made
/// for the account, and one of its shares (`Ask::share`) stopped.
pub const SHARE: &str = "share";
pub const SHARE_STOP: &str = "share-stop";

/// A signing key made from a password. No `Debug`: it signs for me.
pub struct Key {
    pair: Ed25519KeyPair,
}

impl Key {
    /// The key made from `password` under the account's `salt` (hex), with
    /// `kdf` no weaker than the keyring's. Takes 64 MiB and about 80 ms:
    /// call it off the async threads. The password is taken in Unicode's
    /// composed form, as for the keyring (`password::derive`).
    pub fn from_password(password: &str, salt: &str, kdf: password::Kdf) -> Result<Self, String> {
        let made = password::derive(password, salt, kdf)?;
        let stretched = from_hex(&made.key).ok_or("the key made from the password isn't hex")?;
        let mut seed = [0u8; 32];
        hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(&stretched).expand(&[SEED_LABEL], Len32).and_then(|okm| okm.fill(&mut seed)).map_err(|_| "the signing key couldn't be made")?;
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| "the signing key couldn't be made")?;
        Ok(Self { pair })
    }

    /// The public half, in hex: what the control plane keeps.
    pub fn public(&self) -> String {
        hex(self.pair.public_key().as_ref())
    }

    /// `ask` signed, ready to send.
    pub fn sign(&self, ask: &Ask) -> Signed {
        let text = serde_json::to_string(ask).expect("an ask is JSON");
        let signature = hex(self.pair.sign(&labelled(text.as_bytes())).as_ref());
        Signed { ask: text, signature }
    }

    #[cfg(test)]
    fn seed_differs_from(&self, bytes: &[u8]) -> bool {
        // The seed isn't kept by the pair; its public half is made from it,
        // so a key made from `bytes` as a seed must have another one.
        Ed25519KeyPair::from_seed_unchecked(bytes).map_or(true, |other| other.public_key().as_ref() != self.pair.public_key().as_ref())
    }
}

struct Len32;

impl hkdf::KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

fn labelled(bytes: &[u8]) -> Vec<u8> {
    [ASK_LABEL, bytes].concat()
}

/// What an ask says. Read from `Signed::ask` only once checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// What is asked: `SESSION`.
    pub what: String,
    /// The account's pod, which is its name.
    pub pod: String,
    /// Seconds since 1970 by the device's clock.
    pub at: u64,
    /// 16 random bytes in hex, used once.
    pub nonce: String,
    /// For a session: start the sandbox if none runs.
    #[serde(default)]
    pub start: bool,
    /// For a session: a job due, with nobody at the device.
    #[serde(default)]
    pub wake: bool,
    /// For `SHARE_STOP`: the share's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
}

impl Ask {
    /// A session ask for `pod`, now, with a new random value.
    pub fn session(pod: &str, start: bool, wake: bool) -> Self {
        Self::session_at(pod, start, wake, SystemTime::now())
    }

    /// The same at a time of the caller's: a device told its clock is off
    /// asks again at the control plane's (`Refused::Time`).
    pub fn session_at(pod: &str, start: bool, wake: bool, at: SystemTime) -> Self {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).expect("the OS gives random bytes");
        Self { what: SESSION.into(), pod: pod.into(), at: seconds(at), nonce: hex(&nonce), start, wake, share: None }
    }

    /// An ask for a new share of `pod`'s account (`share`: none), or for
    /// its share `share` to stop, at `at`.
    pub fn share_at(pod: &str, share: Option<&str>, at: SystemTime) -> Self {
        let what = if share.is_some() { SHARE_STOP } else { SHARE };
        Self { what: what.into(), share: share.map(str::to_owned), ..Self::session_at(pod, false, false, at) }
    }
}

/// An ask as sent: its JSON as a string, and the signature of those bytes
/// in hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    pub ask: String,
    pub signature: String,
}

impl Signed {
    /// The pod the ask names, **unchecked**: to find whose public half to
    /// check it with.
    pub fn claimed_pod(&self) -> Option<String> {
        if self.ask.len() > ASK_MAX {
            return None;
        }
        serde_json::from_str::<Ask>(&self.ask).ok().map(|ask| ask.pod)
    }
}

/// Why an ask isn't taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Not an ask, or not signed by the key it is checked with. The control
    /// plane answers this as it answers a name that isn't there.
    Signature,
    /// Signed, but its time is outside the window: the control plane's time
    /// in seconds, for the device to ask again by.
    Time { now: u64 },
    /// Signed, but its random value was taken already.
    Replayed,
}

/// The random values taken within the window, by pod: an ask is taken
/// once. In memory: with two control planes, one ask could be taken once by
/// each within its window (docs/epics/beta-path.md, Chosen for this slice).
#[derive(Default)]
pub struct Taken {
    seen: Mutex<HashMap<(String, String), u64>>,
}

impl Taken {
    /// Marks the value taken; false if it was.
    fn take(&self, pod: &str, nonce: &str, at: u64, now: u64) -> bool {
        let mut seen = self.seen.lock().unwrap();
        // Those out of the window can't be taken again anyway: their time refuses them.
        let oldest = now.saturating_sub(WINDOW.as_secs());
        if seen.len() > 1024 {
            seen.retain(|_, at| *at + 1 >= oldest);
        }
        seen.insert((pod.to_owned(), nonce.to_owned()), at).is_none()
    }

    /// How many are remembered.
    pub fn len(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Checks `signed` against the account's public half (hex), at `now`: the
/// signature, the time, then the random value, which is marked taken only
/// for an ask that passed the rest.
pub fn check(signed: &Signed, public: &str, now: SystemTime, taken: &Taken) -> Result<Ask, Refused> {
    if signed.ask.len() > ASK_MAX {
        return Err(Refused::Signature);
    }
    let (Some(public), Some(signature)) = (from_hex(public), from_hex(&signed.signature)) else {
        return Err(Refused::Signature);
    };
    UnparsedPublicKey::new(&ED25519, &public).verify(&labelled(signed.ask.as_bytes()), &signature).map_err(|_| Refused::Signature)?;
    let ask: Ask = serde_json::from_str(&signed.ask).map_err(|_| Refused::Signature)?;
    if from_hex(&ask.nonce).is_none_or(|nonce| nonce.len() != NONCE_LEN) {
        return Err(Refused::Signature);
    }
    let now = seconds(now);
    if ask.at.abs_diff(now) > WINDOW.as_secs() {
        return Err(Refused::Time { now });
    }
    if !taken.take(&ask.pod, &ask.nonce, ask.at, now) {
        return Err(Refused::Replayed);
    }
    Ok(ask)
}

/// Whether `public` is an Ed25519 public half in hex.
pub fn is_public(public: &str) -> bool {
    from_hex(public).is_some_and(|bytes| bytes.len() == 32)
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "4kTpXvRbNqWsYdH";

    fn key(salt: &str) -> Key {
        Key::from_password(PASSWORD, salt, password::KDF).unwrap()
    }

    #[test]
    fn the_same_password_and_salt_give_the_same_key_and_another_salt_another() {
        let salt = password::new_salt();
        let one = key(&salt);
        assert_eq!(one.public(), key(&salt).public());
        assert_ne!(one.public(), key(&password::new_salt()).public());
        assert_ne!(one.public(), Key::from_password("7wJnZmEPiQESyqx", &salt, password::KDF).unwrap().public());
        assert_eq!(one.public().len(), 64);
        // Weaker settings than the keyring's are refused.
        assert!(Key::from_password(PASSWORD, &salt, password::Kdf { m_kib: 1024, t: 1, p: 1 }).is_err());
    }

    #[test]
    fn it_isnt_the_keyrings_key_for_the_same_password_and_salt() {
        let salt = password::new_salt();
        let keyring = from_hex(&password::derive(PASSWORD, &salt, password::KDF).unwrap().key).unwrap();
        let account = key(&salt);
        // Neither the keyring's key itself nor a key seeded by it.
        assert_ne!(from_hex(&account.public()).unwrap(), keyring);
        assert!(account.seed_differs_from(&keyring));
    }

    #[test]
    fn a_password_in_either_unicode_form_gives_one_key() {
        let salt = password::new_salt();
        let composed = Key::from_password("Caf\u{e9}Noir2026xyzQ", &salt, password::KDF).unwrap();
        let decomposed = Key::from_password("Cafe\u{301}Noir2026xyzQ", &salt, password::KDF).unwrap();
        assert_eq!(composed.public(), decomposed.public());
    }

    #[test]
    fn a_signed_ask_is_taken_once_and_a_changed_byte_never() {
        let key = key(&password::new_salt());
        let taken = Taken::default();
        let signed = key.sign(&Ask::session("maple-harbor", true, false));
        assert_eq!(signed.claimed_pod().as_deref(), Some("maple-harbor"));
        let ask = check(&signed, &key.public(), SystemTime::now(), &taken).unwrap();
        assert_eq!((ask.what.as_str(), ask.pod.as_str(), ask.start, ask.wake), (SESSION, "maple-harbor", true, false));
        // The same ask again.
        assert_eq!(check(&signed, &key.public(), SystemTime::now(), &taken), Err(Refused::Replayed));
        // A byte changed in the ask, or in the signature.
        let fresh = key.sign(&Ask::session("maple-harbor", true, false));
        let mut changed = fresh.clone();
        changed.ask = changed.ask.replace("maple-harbor", "maple-harbos");
        assert_eq!(check(&changed, &key.public(), SystemTime::now(), &taken), Err(Refused::Signature));
        let mut changed = fresh.clone();
        let last = changed.signature.pop().unwrap();
        changed.signature.push(if last == '0' { '1' } else { '0' });
        assert_eq!(check(&changed, &key.public(), SystemTime::now(), &taken), Err(Refused::Signature));
        // Another account's key, and what isn't hex or isn't an ask.
        let other = self::key(&password::new_salt());
        assert_eq!(check(&fresh, &other.public(), SystemTime::now(), &taken), Err(Refused::Signature));
        assert_eq!(check(&Signed { ask: "{}".into(), signature: "zz".into() }, &key.public(), SystemTime::now(), &taken), Err(Refused::Signature));
        // A refused ask's value wasn't taken: the untouched one still passes.
        assert!(check(&fresh, &key.public(), SystemTime::now(), &taken).is_ok());
    }

    #[test]
    fn an_old_time_is_refused_with_the_control_planes_time() {
        let key = key(&password::new_salt());
        let taken = Taken::default();
        let now = SystemTime::now();
        let old = key.sign(&Ask::session_at("maple-harbor", true, false, now - WINDOW - Duration::from_secs(1)));
        assert_eq!(check(&old, &key.public(), now, &taken), Err(Refused::Time { now: seconds(now) }));
        let ahead = key.sign(&Ask::session_at("maple-harbor", true, false, now + WINDOW + Duration::from_secs(1)));
        assert!(matches!(check(&ahead, &key.public(), now, &taken), Err(Refused::Time { .. })));
        // Within the window either way, taken.
        let late = key.sign(&Ask::session_at("maple-harbor", true, false, now - WINDOW + Duration::from_secs(5)));
        assert!(check(&late, &key.public(), now, &taken).is_ok());
        assert!(taken.len() == 1 && is_public(&key.public()) && !is_public("00"));
    }
}
