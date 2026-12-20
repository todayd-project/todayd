//! Pairing a new device with a short code (journals epic): the code is made
//! by `todayd-pod pair` or by a paired device ("Pair another device"), and
//! the new device trades it, with the pod's address and a name for itself,
//! for a token of its own (`POST /api/v1/pair`).
//!
//! A code is 8 characters from an alphabet without look-alikes, shown as
//! `K7QM-4TXP`, valid for 10 minutes and good once. Only its SHA-256 is
//! kept, in `pairing.json` in the pod's data folder (owner-only, like the
//! devices). Guessing is slowed by the server (`Tries`): about 40 bits,
//! a few tries a minute, a code gone in 10 minutes.

use std::{
    collections::VecDeque,
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::devices;

pub const FILE_NAME: &str = "pairing.json";
/// How long a code is good for.
pub const VALID_FOR: Duration = Duration::from_secs(10 * 60);
/// No 0/O or 1/I: a code is read off one screen and typed on another.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const LEN: usize = 8;

#[derive(Serialize, Deserialize)]
struct Code {
    sha256: String,
    /// Seconds since the Unix epoch.
    expires: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    codes: Vec<Code>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn read(dir: &Path) -> io::Result<Vec<Code>> {
    match fs::read_to_string(dir.join(FILE_NAME)) {
        Ok(text) => serde_json::from_str::<File>(&text)
            .map(|file| file.codes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{FILE_NAME}: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn write(dir: &Path, codes: Vec<Code>) -> io::Result<()> {
    devices::write_private(dir, FILE_NAME, &serde_json::to_string_pretty(&File { codes })?)
}

/// A code as typed, for comparing: upper case, no dashes or spaces.
fn normal(code: &str) -> String {
    code.chars().filter(|c| !matches!(c, '-' | ' ')).flat_map(char::to_uppercase).collect()
}

/// Makes a new code and returns it as shown, `XXXX-XXXX`.
pub fn create(dir: &Path) -> io::Result<String> {
    create_at(dir, now())
}

fn create_at(dir: &Path, now: u64) -> io::Result<String> {
    let mut bytes = [0u8; LEN];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("No random bytes: {e}")))?;
    // 256 is a multiple of 32, so every character is as likely.
    let code: String = bytes.iter().map(|b| ALPHABET[(*b % 32) as usize] as char).collect();
    let _changing = devices::changing();
    let mut codes: Vec<Code> = read(dir)?.into_iter().filter(|c| c.expires > now).collect();
    codes.push(Code { sha256: devices::hash(&code), expires: now + VALID_FOR.as_secs() });
    write(dir, codes)?;
    Ok(format!("{}-{}", &code[..4], &code[4..]))
}

/// Trades a good code for a token for a device called `name` (with a
/// number if the name is taken); the code is then used up. `None` for a
/// code that is wrong, used or too old.
pub fn redeem(dir: &Path, code: &str, name: &str) -> io::Result<Option<(String, String)>> {
    redeem_at(dir, code, name, now())
}

fn redeem_at(dir: &Path, code: &str, name: &str, now: u64) -> io::Result<Option<(String, String)>> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "A device needs a name on one line"));
    }
    let hashed = devices::hash(&normal(code));
    let _changing = devices::changing();
    let mut codes: Vec<Code> = read(dir)?.into_iter().filter(|c| c.expires > now).collect();
    let Some(at) = codes.iter().position(|c| c.sha256 == hashed) else {
        return Ok(None);
    };
    codes.remove(at);
    write(dir, codes)?;
    devices::add_unique_held(dir, name).map(Some)
}

/// Wrong codes in the last minute, across every caller: after `MAX_WRONG`
/// pairing is refused until the oldest is a minute old.
#[derive(Default)]
pub struct Tries(std::sync::Mutex<VecDeque<Instant>>);

const MAX_WRONG: usize = 5;
const WINDOW: Duration = Duration::from_secs(60);

impl Tries {
    /// Whether a try may go ahead now.
    pub fn allowed(&self) -> bool {
        let mut wrong = self.0.lock().unwrap();
        while wrong.front().is_some_and(|t| t.elapsed() >= WINDOW) {
            wrong.pop_front();
        }
        wrong.len() < MAX_WRONG
    }

    pub fn wrong(&self) {
        self.0.lock().unwrap().push_back(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Devices pairing at once (the stress harness's `new-phone`: a phone
    /// and a desk, each its own code): every code is kept and each device
    /// added, none lost to another's write (PM-14).
    #[test]
    fn devices_pairing_at_once_each_get_their_code_and_token() {
        for _ in 0..20 {
            let dir = TempDir::new().unwrap();
            let paired: Vec<io::Result<Option<(String, String)>>> = std::thread::scope(|threads| {
                let running: Vec<_> = (0..16)
                    .map(|n| {
                        let dir = dir.path();
                        threads.spawn(move || {
                            let code = create(dir)?;
                            redeem(dir, &code, &format!("device {n}"))
                        })
                    })
                    .collect();
                running.into_iter().map(|t| t.join().unwrap()).collect()
            });
            for (n, outcome) in paired.iter().enumerate() {
                assert!(matches!(outcome, Ok(Some(_))), "device {n}: {outcome:?}");
            }
            assert_eq!(devices::list(dir.path()).unwrap().len(), 16);
        }
    }

    #[test]
    fn a_code_is_good_once_for_a_token_and_kept_hashed() {
        let dir = TempDir::new().unwrap();
        let code = create(dir.path()).unwrap();
        assert_eq!((code.len(), &code[4..5]), (9, "-"));
        assert!(code.bytes().filter(|b| *b != b'-').all(|b| ALPHABET.contains(&b)));
        assert!(!fs::read_to_string(dir.path().join(FILE_NAME)).unwrap().contains(&code.replace('-', "")));

        assert_eq!(redeem(dir.path(), "WRONG-CODE", "laptop").unwrap(), None);
        // Typed in lower case and without the dash, it still counts.
        let typed = code.replace('-', "").to_lowercase();
        let (token, name) = redeem(dir.path(), &typed, "laptop").unwrap().unwrap();
        assert_eq!(name, "laptop");
        assert_eq!(devices::find(dir.path(), &token).unwrap().unwrap().name, "laptop");
        assert_eq!(redeem(dir.path(), &code, "laptop").unwrap(), None, "used up");
    }

    #[test]
    fn an_old_code_is_no_good() {
        let dir = TempDir::new().unwrap();
        let code = create_at(dir.path(), 1000).unwrap();
        let too_late = 1000 + VALID_FOR.as_secs();
        assert_eq!(redeem_at(dir.path(), &code, "laptop", too_late).unwrap(), None);
        assert!(redeem_at(dir.path(), &code, "laptop", too_late - 1).unwrap().is_some(), "good until then");
    }

    #[test]
    fn five_wrong_tries_in_a_minute_stop_more() {
        let tries = Tries::default();
        for _ in 0..MAX_WRONG {
            assert!(tries.allowed());
            tries.wrong();
        }
        assert!(!tries.allowed());
    }
}
