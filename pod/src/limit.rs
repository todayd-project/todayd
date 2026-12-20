//! Limits on what a pod answers without a token
//! (docs/epics/done/beta-public-door.md, DOOR-3): a pod reached from the
//! internet sees only its router's address, so each limit counts every
//! caller together. They are in the pod, so in the measured image: the
//! operator can't lift them. Each is a setting with a default, in the
//! environment the image gives the pod (`DoorLimits::from_env`); what a router
//! can add by address is its own (`pod/aws-nitro/route`).
//!
//! They slow guessing against a running pod only: whoever holds a copy of
//! the bucket guesses offline, which the password's rules are for.

use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

/// Calls in a span, in all: `max` of them in any `span`.
pub struct Window {
    max: usize,
    span: Duration,
    seen: Mutex<VecDeque<Instant>>,
}

impl Window {
    pub fn new(max: usize, span: Duration) -> Self {
        Self { max, span, seen: Mutex::default() }
    }

    /// One more, counted, or how long until there is room for one.
    pub fn take(&self) -> Result<(), Duration> {
        let mut seen = self.seen.lock().unwrap();
        self.room(&mut seen, Instant::now())?;
        seen.push_back(Instant::now());
        Ok(())
    }

    /// Whether one more may go ahead now, not counted: for what counts
    /// only once it is known to be wrong (`note`).
    pub fn check(&self) -> Result<(), Duration> {
        self.room(&mut self.seen.lock().unwrap(), Instant::now())
    }

    pub fn note(&self) {
        self.seen.lock().unwrap().push_back(Instant::now());
    }

    fn room(&self, seen: &mut VecDeque<Instant>, now: Instant) -> Result<(), Duration> {
        while seen.front().is_some_and(|at| now.saturating_duration_since(*at) >= self.span) {
            seen.pop_front();
        }
        match seen.front() {
            Some(oldest) if seen.len() >= self.max => Err(self.span.saturating_sub(now.saturating_duration_since(*oldest))),
            _ => Ok(()),
        }
    }
}

/// The numbers, a minute each (docs/epics/done/beta-public-door.md, DOOR-3,
/// "say if any should change").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorLimits {
    /// `TODAYD_LIMIT_ATTESTATION_MINUTE` (60): `GET /attestation`, each a
    /// document the hypervisor signs. A device asks once a sandbox.
    pub attestation: usize,
    /// `TODAYD_LIMIT_KEYRING_MINUTE` (30): `POST /keyring` before the
    /// unlock, each a read of the bucket with what the caller brings.
    pub keyring: usize,
    /// `TODAYD_LIMIT_WRONG_KEYS_MINUTE` (5): wrong keys at `POST /unlock`,
    /// as pairing counts wrong codes.
    pub wrong_keys: usize,
}

impl Default for DoorLimits {
    fn default() -> Self {
        Self { attestation: 60, keyring: 30, wrong_keys: 5 }
    }
}

impl DoorLimits {
    /// The defaults, with what the environment sets. A value that isn't a
    /// number, or is 0, is an error: a limit isn't lifted by a typo.
    pub fn from_env() -> Result<Self, String> {
        Self::from(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
    }

    fn from(env: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let number = |name: &str, default: usize| -> Result<usize, String> {
            match env(name) {
                None => Ok(default),
                Some(value) => value.trim().parse().ok().filter(|n| *n > 0).ok_or_else(|| format!("{name}: not a number above 0: {value}")),
            }
        };
        let default = Self::default();
        Ok(Self {
            attestation: number("TODAYD_LIMIT_ATTESTATION_MINUTE", default.attestation)?,
            keyring: number("TODAYD_LIMIT_KEYRING_MINUTE", default.keyring)?,
            wrong_keys: number("TODAYD_LIMIT_WRONG_KEYS_MINUTE", default.wrong_keys)?,
        })
    }
}

/// A pod's windows, one per limit.
pub struct Doors {
    pub attestation: Window,
    pub keyring: Window,
    pub wrong_keys: Window,
}

impl Doors {
    pub fn new(limits: DoorLimits) -> Self {
        let minute = Duration::from_secs(60);
        Self { attestation: Window::new(limits.attestation, minute), keyring: Window::new(limits.keyring, minute), wrong_keys: Window::new(limits.wrong_keys, minute) }
    }
}

impl Default for Doors {
    fn default() -> Self {
        Self::new(DoorLimits::default())
    }
}

/// `429` in the app's error shape, with when to try again.
pub fn too_many(wait: Duration, message: &str) -> Response {
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let mut response = crate::server::error(StatusCode::TOO_MANY_REQUESTS, "too_many", message);
    response.headers_mut().insert(header::RETRY_AFTER, seconds.max(1).into());
    response.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_holds_so_many_and_says_when_there_is_room() {
        let window = Window::new(2, Duration::from_secs(60));
        assert!(window.take().is_ok() && window.take().is_ok());
        let wait = window.take().unwrap_err();
        assert!(wait > Duration::from_secs(59) && wait <= Duration::from_secs(60), "{wait:?}");
        // Room again once the oldest is a span old.
        let now = Instant::now();
        let mut seen = window.seen.lock().unwrap();
        assert!(window.room(&mut seen, now + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn what_counts_once_wrong_is_checked_then_noted() {
        let window = Window::new(1, Duration::from_secs(60));
        assert!(window.check().is_ok() && window.check().is_ok());
        window.note();
        assert!(window.check().is_err());
    }

    #[test]
    fn the_limits_have_defaults_and_refuse_a_typo() {
        assert_eq!(DoorLimits::from(|_| None).unwrap(), DoorLimits::default());
        let set = DoorLimits::from(|name| (name == "TODAYD_LIMIT_KEYRING_MINUTE").then(|| "10".into())).unwrap();
        assert_eq!(set, DoorLimits { keyring: 10, ..DoorLimits::default() });
        assert!(DoorLimits::from(|name| (name == "TODAYD_LIMIT_WRONG_KEYS_MINUTE").then(|| "0".into())).is_err());
        assert!(DoorLimits::from(|name| (name == "TODAYD_LIMIT_ATTESTATION_MINUTE").then(|| "lots".into())).is_err());
    }
}
