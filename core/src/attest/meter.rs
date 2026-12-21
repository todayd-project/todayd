//! A sandbox's meter of Todayd's credits (docs/epics/beta-credits.md,
//! CRED-3): how a pod on Todayd's keys draws credits from the control plane
//! and says what it spent, in a way the person, whose device carries the
//! session, can't forge.
//!
//! - **The ticket.** The control plane answers a session with a ticket for
//!   that start of the pod's sandbox (`Ticket`: the pod, its `boot`, and a
//!   value only the control plane can make for them). The device hands it
//!   to the sandbox in the unlock. A person can read their own ticket, which
//!   is harmless: they can't have another pod's, since a session is asked
//!   with the account's signature.
//! - **The meter's key.** The sandbox makes an Ed25519 key that never leaves
//!   its memory and asks for an attestation document with its public half
//!   as `public_key`, the ticket as the nonce, and the pod and boot as
//!   `user_data` (`bound`). The control plane opens the meter only on such a
//!   document of a good image, not in debug mode (`Open`): from then on, only
//!   that key speaks for that start of the pod.
//! - **Reports.** Every draw and every report is one message (`Report`),
//!   signed by the meter's key, numbered, and carrying the totals spent
//!   since the meter opened rather than what changed: one played back or
//!   come late is behind the last and changes nothing.
//!
//! Credits are counted in the sandbox from the providers' own usage, at the
//! catalog's prices (catalog.rs); the control plane learns credits and
//! dollars per model per report, nothing per feature, item or call.

use std::collections::BTreeMap;

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use super::{from_hex, hex};

/// What a block is: drawn at once, or the balance if less (the developer,
/// 2026-11-27: $0.50, 5 credits).
pub const BLOCK: f64 = 5.0;
/// The grant on joining (the developer: $10, once), for a code that says
/// no other: 100 credits.
pub const JOINING: f64 = 100.0;

/// Signed before a report's bytes: a signature over anything else is none.
const REPORT_LABEL: &[u8] = b"todayd meter report v1\n";
/// Bound into the meter's document before the pod and its boot.
const BOUND_LABEL: &str = "todayd meter v1";
/// The longest report read: a few hundred bytes with five models.
pub const REPORT_MAX: usize = 8 * 1024;
/// The longest document read when a meter opens.
pub const DOCUMENT_MAX: usize = 64 * 1024;

/// A start of a pod's sandbox, and the control plane's ticket for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub pod: String,
    /// Names this start of the sandbox, as the host does (`Granted::boot`).
    pub boot: String,
    /// 32 bytes in hex: the document's nonce.
    pub ticket: String,
}

/// Where a sandbox asks the control plane whether a ticket is one it made
/// (`Checked`), before it takes an unlock from whoever brought it.
pub const CHECK_PATH: &str = "/ticket";

/// A ticket the control plane made, for an account in use: the account's
/// place in the bucket, which the sandbox holds the unlock's store to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub prefix: String,
    /// How many bytes the account may keep there (LIMIT-5), which the
    /// sandbox holds itself to: said here, by the control plane itself, so
    /// that it doesn't hang on which device unlocks or on what one says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<u64>,
}

/// What the meter's document carries as `user_data`: which pod and start it
/// speaks for.
pub fn bound(pod: &str, boot: &str) -> Vec<u8> {
    format!("{BOUND_LABEL}\n{pod}\n{boot}").into_bytes()
}

/// A meter opened: the sandbox's attestation document, in hex, for the
/// ticket's pod and boot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Open {
    pub pod: String,
    pub boot: String,
    pub document: String,
}

/// What one model took, in all since the meter opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub credits: f64,
    /// At the provider's list price, so what it cost me stays right when the
    /// markup changes.
    pub usd: f64,
}

/// A report, and a draw when `draw` is on. Its totals are since the meter
/// opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub pod: String,
    pub boot: String,
    /// From 1, one more each time: one not past the last is refused.
    pub seq: u64,
    /// Credits spent in all, searches with them.
    pub spent: f64,
    /// At list price, in all.
    pub usd: f64,
    /// By model, and `search` for the web's searches.
    #[serde(default)]
    pub models: BTreeMap<String, Spent>,
    /// Another block asked for.
    #[serde(default)]
    pub draw: bool,
    /// The session's last: the meter closes, and what wasn't spent of what
    /// was drawn goes back.
    #[serde(default)]
    pub last: bool,
}

/// A report as sent: its exact bytes, and the meter key's signature over
/// them after `REPORT_LABEL`, in hex.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signed {
    pub report: String,
    pub signature: String,
}

/// The control plane's answer to an open, a draw or a report.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// Drawn in all by this meter: what the sandbox may spend to.
    pub drawn: f64,
    /// The account's credits left, all its meters' spending taken off.
    pub balance: f64,
    /// What the account was granted in all: settings say when less than a
    /// tenth of it is left (CRED-4).
    #[serde(default)]
    pub granted: f64,
}

/// The meter's key: made in the sandbox, never written anywhere.
pub struct Key {
    pair: Ed25519KeyPair,
}

impl Key {
    pub fn new() -> Result<Self, String> {
        let pair = Ed25519KeyPair::generate().map_err(|_| "no key for the meter could be made".to_owned())?;
        Ok(Self { pair })
    }

    /// The public half, as the document carries it: 32 bytes.
    pub fn public(&self) -> Vec<u8> {
        self.pair.public_key().as_ref().to_vec()
    }

    pub fn sign(&self, report: &Report) -> Signed {
        let text = serde_json::to_string(report).expect("a report is JSON");
        Signed { signature: hex(self.pair.sign(&labelled(text.as_bytes())).as_ref()), report: text }
    }
}

fn labelled(bytes: &[u8]) -> Vec<u8> {
    [REPORT_LABEL, bytes].concat()
}

/// The report in `signed`, if `public` (the meter's, 32 bytes) signed it
/// and it is one.
pub fn check(signed: &Signed, public: &[u8]) -> Option<Report> {
    if signed.report.len() > REPORT_MAX {
        return None;
    }
    let signature = from_hex(&signed.signature)?;
    UnparsedPublicKey::new(&ED25519, public).verify(&labelled(signed.report.as_bytes()), &signature).ok()?;
    let report: Report = serde_json::from_str(&signed.report).ok()?;
    let fine = |n: f64| n.is_finite() && n >= 0.0;
    (fine(report.spent) && fine(report.usd) && report.models.len() <= 32 && report.models.values().all(|s| fine(s.credits) && fine(s.usd))).then_some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report { pod: "quiet-otter".into(), boot: "b1".into(), seq: 1, spent: 12.5, usd: 0.0125, models: [("claude-haiku-5-5".to_owned(), Spent { credits: 12.5, usd: 0.0125 })].into(), draw: true, last: false }
    }

    #[test]
    fn a_report_is_had_only_with_the_meters_signature() {
        let (key, other) = (Key::new().unwrap(), Key::new().unwrap());
        let signed = key.sign(&report());
        assert_eq!(check(&signed, &key.public()), Some(report()));
        assert_eq!(check(&signed, &other.public()), None);
        // Its bytes changed: a lower total.
        let lower = Signed { report: signed.report.replace("12.5", "1.5"), ..signed.clone() };
        assert_eq!(check(&lower, &key.public()), None);
        // Signed, but not a report one can count.
        let negative = key.sign(&Report { spent: -1.0, ..report() });
        assert_eq!(check(&negative, &key.public()), None);
    }

    #[test]
    fn the_bound_names_the_pod_and_its_start() {
        assert_eq!(bound("quiet-otter", "b1"), b"todayd meter v1\nquiet-otter\nb1");
    }
}
