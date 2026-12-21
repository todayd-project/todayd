//! My password for a private pod (docs/epics/private-pod-sessions.md,
//! PP-C4; docs/areas/private-pod.md, "My password, as built"): the one
//! secret my devices hold and I keep a copy of.
//!
//! It never leaves the device. A key is made from it here with Argon2id,
//! under the salt of the pod's *keyring*, and that key is what the device
//! sends over the checked connection. In the pod it opens the journal key,
//! which the keyring keeps sealed under it; the journal key encrypts
//! everything in S3 and never leaves the sandbox. So a new password is a
//! new keyring entry, and nothing else is written again.
//!
//! What a password must be: 15 characters at least, with upper case, lower
//! case and digits, no pattern a guesser tries early (zxcvbn's top score),
//! and not in a known breach (Have I Been Pwned's range check: the first 5
//! hex digits of its SHA-1 leave the device, nothing else). Whoever holds
//! the bucket can guess offline, with nothing to stop them after ten tries,
//! so a password is held to what a password manager makes.

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use unicode_normalization::UnicodeNormalization;

use super::{from_hex, hex};

/// The shortest password taken.
pub const MIN_LEN: usize = 15;
/// The characters of a password made here: letters and digits without the
/// ones read as another (I, l, 1; O, o, 0), 56 of them, so 15 of them are
/// about 87 bits.
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";

/// How a key is made from a password: Argon2id's memory (KiB), passes and
/// lanes. Kept beside the salt in the keyring, so it can be raised later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

/// 64 MiB and three passes: about 80 ms on the developer's computer
/// (2026-11-19); the phone's time is to be measured. Nothing weaker is used, whatever a keyring says: the
/// keyring is in the operator's bucket.
pub const KDF: Kdf = Kdf { m_kib: 64 * 1024, t: 3, p: 1 };

/// What a device knows of the pod's keyring before it unlocks it: what it
/// needs to make the key from the password. Nothing in it is secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    /// Raised at every new password; a device refuses to go back.
    pub generation: u64,
    /// In hex.
    pub salt: String,
    pub kdf: Kdf,
}

/// A key made from my password, as the pod is handed it. No `Debug`: it
/// opens the journal.
#[derive(Clone, Serialize, Deserialize)]
pub struct Made {
    /// 64 hex digits.
    pub key: String,
    /// The salt it was made under, in hex: a new keyring takes it.
    pub salt: String,
    pub kdf: Kdf,
}

/// A new salt, 16 random bytes in hex.
pub fn new_salt() -> String {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("the OS gives random bytes");
    hex(&salt)
}

/// The key made from `password` under `salt` (hex). Takes 64 MiB and
/// about 80 ms here: call it off the async threads.
///
/// The password is taken in Unicode's composed form (NFC) first: a keyboard
/// may give é as one character on one device and as e and an accent on
/// another, and the key is made from the bytes.
pub fn derive(password: &str, salt: &str, kdf: Kdf) -> Result<Made, String> {
    if kdf.m_kib < KDF.m_kib || kdf.t < KDF.t || kdf.p < 1 {
        return Err("The pod's keyring asks for a weaker key than this app makes: it was changed by someone else than this app".into());
    }
    let salt_bytes = from_hex(salt).filter(|s| s.len() >= 16).ok_or("The keyring's salt isn't 16 bytes or more in hex")?;
    let params = argon2::Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).map_err(|e| e.to_string())?;
    let basalt = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; 32];
    let password: String = password.nfc().collect();
    basalt.hash_password_into(password.as_bytes(), &salt_bytes, &mut key).map_err(|e| e.to_string())?;
    Ok(Made { key: hex(&key), salt: salt.to_owned(), kdf })
}

/// Whether two passwords are the same, as keys are made from them (NFC).
pub fn same(a: &str, b: &str) -> bool {
    a.nfc().eq(b.nfc())
}

/// A new password, 15 of `ALPHABET`, with at least one upper-case letter,
/// one lower-case and one digit (`4kTpXvRbNqWsYdH`).
pub fn generate() -> String {
    loop {
        let mut bytes = [0u8; MIN_LEN];
        getrandom::fill(&mut bytes).expect("the OS gives random bytes");
        // 256 isn't a multiple of 56: bytes over the last whole multiple
        // are drawn again, so every character is as likely.
        let limit = 256 - 256 % ALPHABET.len();
        if bytes.iter().any(|&b| b as usize >= limit) {
            continue;
        }
        let password: String = bytes.iter().map(|&b| ALPHABET[b as usize % ALPHABET.len()] as char).collect();
        if classes(&password) {
            return password;
        }
    }
}

fn classes(password: &str) -> bool {
    password.chars().any(|c| c.is_uppercase()) && password.chars().any(|c| c.is_lowercase()) && password.chars().any(|c| c.is_ascii_digit())
}

/// Why `password` isn't taken, said for me to act on; none if it is,
/// before the breach check (`breached`).
pub fn problems(password: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let length = password.chars().count();
    if length < MIN_LEN {
        problems.push(format!("It has {length} characters: at least {MIN_LEN} are needed"));
    }
    let missing: Vec<&str> = [
        (password.chars().any(|c| c.is_uppercase()), "an upper-case letter"),
        (password.chars().any(|c| c.is_lowercase()), "a lower-case letter"),
        (password.chars().any(|c| c.is_ascii_digit()), "a digit"),
    ]
    .into_iter()
    .filter(|(has, _)| !has)
    .map(|(_, what)| what)
    .collect();
    if !missing.is_empty() {
        problems.push(format!("It needs {}", missing.join(" and ")));
    }
    if password.is_empty() {
        return problems;
    }
    let entropy = zxcvbn::zxcvbn(password, &[]);
    if entropy.score() < zxcvbn::Score::Four {
        let said = entropy.feedback().and_then(|f| f.warning()).map(|w| format!(": {w}")).unwrap_or_default();
        problems.push(format!("It has a pattern a guesser tries early{said}"));
    }
    problems
}

/// Whether `password` is in a known breach, by Have I Been Pwned's range
/// check: only the first 5 hex digits of its SHA-1 are sent, and the
/// answer is padded, so its size says nothing either.
pub async fn breached(password: &str) -> Result<bool, String> {
    let digest = hex(&Sha1::digest(password.as_bytes())).to_uppercase();
    let (prefix, suffix) = digest.split_at(5);
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).user_agent("todayd").build().map_err(|e| e.to_string())?;
    let response = client
        .get(format!("https://api.pwnedpasswords.com/range/{prefix}"))
        .header("Add-Padding", "true")
        .send()
        .await
        .map_err(|e| format!("The check against known breaches couldn't be made: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("The check against known breaches couldn't be made: it answered {}", response.status()));
    }
    let text = response.text().await.map_err(|e| e.to_string())?;
    Ok(in_range(&text, suffix))
}

/// Whether the range's answer lists `suffix` with a count above 0 (the
/// padding's lines have 0).
fn in_range(text: &str, suffix: &str) -> bool {
    text.lines().filter_map(|line| line.trim().split_once(':')).any(|(found, count)| found.eq_ignore_ascii_case(suffix) && count.trim().parse::<u64>().is_ok_and(|n| n > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_password_is_taken() {
        for _ in 0..50 {
            let password = generate();
            assert_eq!(password.len(), MIN_LEN);
            assert!(password.bytes().all(|b| ALPHABET.contains(&b)), "{password}");
            assert!(problems(&password).is_empty(), "{password}: {:?}", problems(&password));
        }
    }

    #[test]
    fn a_weak_one_is_refused_and_says_why() {
        assert!(problems("Short1")[0].contains("6 characters"));
        assert!(problems("alllowercaseletters").iter().any(|p| p.contains("an upper-case letter and a digit")));
        // Long and with every class, but a pattern.
        let pattern = problems("Password12345678");
        assert_eq!(pattern.len(), 1, "{pattern:?}");
        assert!(pattern[0].starts_with("It has a pattern"));
        assert!(!problems("Qwertyuiop123456").is_empty());
        // One from a password manager.
        assert!(problems("4kTpXvRbNqWsYdH").is_empty());
    }

    #[test]
    fn the_key_is_the_same_for_the_same_password_and_salt_only() {
        let salt = new_salt();
        let a = derive("4kTpXvRbNqWsYdH", &salt, KDF).unwrap();
        assert_eq!(a.key, derive("4kTpXvRbNqWsYdH", &salt, KDF).unwrap().key);
        assert_ne!(a.key, derive("7wJnZmEPiQESyqx", &salt, KDF).unwrap().key);
        assert_ne!(a.key, derive("4kTpXvRbNqWsYdH", &new_salt(), KDF).unwrap().key);
        assert_eq!(a.key.len(), 64);
        // A keyring asking for less is refused.
        assert!(derive("4kTpXvRbNqWsYdH", &salt, Kdf { m_kib: 1024, t: 1, p: 1 }).is_err());
        assert!(derive("4kTpXvRbNqWsYdH", "00", KDF).is_err());
    }

    #[test]
    fn an_accent_typed_either_way_makes_the_same_key() {
        let salt = new_salt();
        let composed = "Caf\u{e9}Noir2026xyzQ";
        let decomposed = "Cafe\u{301}Noir2026xyzQ";
        assert_ne!(composed.as_bytes(), decomposed.as_bytes());
        assert_eq!(derive(composed, &salt, KDF).unwrap().key, derive(decomposed, &salt, KDF).unwrap().key);
    }

    #[test]
    fn a_range_answer_is_read() {
        let text = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n00D4F6E8FA6EECAD2A3AA415EEC418D38EC:0\r\n011053FD0102E94D6AE2F8B83D76FAF94F6:13\r\n";
        assert!(in_range(text, "011053FD0102E94D6AE2F8B83D76FAF94F6"));
        assert!(in_range(text, "0018a45c4d1def81644b54ab7f969b88d65"));
        // Padding.
        assert!(!in_range(text, "00D4F6E8FA6EECAD2A3AA415EEC418D38EC"));
        assert!(!in_range(text, "FFFF"));
    }
}
