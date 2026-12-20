//! What one caller, and all of them, may hold of the router
//! (docs/epics/done/beta-public-door.md, DOOR-2): connections open at once and
//! new ones in a minute from one address, connections in all, and the
//! lines its refusals write.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// Whom a limit by address counts: an IPv4 address, or an IPv6 one's /64,
/// which is what one home or one phone is given: an address of its own
/// for each connection costs nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    V4([u8; 4]),
    V6([u8; 8]),
}

impl From<IpAddr> for Caller {
    fn from(address: IpAddr) -> Self {
        match address.to_canonical() {
            IpAddr::V4(v4) => Caller::V4(v4.octets()),
            IpAddr::V6(v6) => Caller::V6(v6.octets()[..8].try_into().unwrap()),
        }
    }
}

struct Seen {
    open: usize,
    /// New connections it may still make: `per_minute` at most, one more
    /// every `60 / per_minute` s.
    tokens: f64,
    at: Instant,
}

pub struct Limits {
    total: usize,
    per_open: usize,
    per_minute: u32,
    open: AtomicUsize,
    seen: Mutex<HashMap<Caller, Seen>>,
    /// Since the last `counts`: the most open in all, the most from one
    /// address, and the connections refused for a limit.
    most_open: AtomicUsize,
    most_from_one: AtomicUsize,
    refused: AtomicUsize,
}

/// What the router holds now and held at most since it was last asked
/// (`Limits::counts`): one line of the log a minute, so that a limit is
/// seen coming and not first in someone's refusal (2026-11-25).
#[derive(Debug, PartialEq, Eq)]
pub struct Counts {
    pub open: usize,
    /// Addresses with a connection open, and the most one of them has.
    pub addresses: usize,
    pub from_one: usize,
    pub most_open: usize,
    pub most_from_one: usize,
    pub refused: usize,
}

impl Counts {
    /// Nothing open and nothing refused since the last line: not worth one.
    pub fn quiet(&self) -> bool {
        self.most_open == 0 && self.refused == 0
    }
}

/// A connection counted: let go when it closes.
pub struct Held {
    limits: Arc<Limits>,
    caller: Option<Caller>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.limits.open.fetch_sub(1, Ordering::Relaxed);
        if let Some(caller) = self.caller {
            let mut seen = self.limits.seen.lock().unwrap();
            if let Some(seen) = seen.get_mut(&caller) {
                seen.open = seen.open.saturating_sub(1);
            }
        }
    }
}

impl Limits {
    /// `per_open` or `per_minute` 0 is no limit by address.
    pub fn new(total: usize, per_open: usize, per_minute: u32) -> Arc<Self> {
        Arc::new(Self { total, per_open, per_minute, open: AtomicUsize::new(0), seen: Mutex::default(), most_open: AtomicUsize::new(0), most_from_one: AtomicUsize::new(0), refused: AtomicUsize::new(0) })
    }

    /// A connection just accepted, if there is room for one more in all.
    pub fn take(self: &Arc<Self>) -> Option<Held> {
        match self.open.try_update(Ordering::Relaxed, Ordering::Relaxed, |open| (open < self.total).then_some(open + 1)) {
            Ok(before) => {
                self.most_open.fetch_max(before + 1, Ordering::Relaxed);
                Some(Held { limits: self.clone(), caller: None })
            }
            Err(_) => {
                self.refused.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    /// The counts now, and the most since this was last asked, which
    /// start again from what is open now.
    pub fn counts(&self) -> Counts {
        let open = self.open.load(Ordering::Relaxed);
        let (addresses, from_one) = {
            let seen = self.seen.lock().unwrap();
            (seen.values().filter(|seen| seen.open > 0).count(), seen.values().map(|seen| seen.open).max().unwrap_or(0))
        };
        Counts {
            open,
            addresses,
            from_one,
            most_open: self.most_open.swap(open, Ordering::Relaxed).max(open),
            most_from_one: self.most_from_one.swap(from_one, Ordering::Relaxed).max(from_one),
            refused: self.refused.swap(0, Ordering::Relaxed),
        }
    }

    /// The line `counts` makes, with the limits beside what they hold.
    pub fn said(&self, counts: &Counts) -> String {
        let of = |limit: usize| if limit == 0 { String::new() } else { format!(" of {limit}") };
        format!(
            "open {} from {} address(es), {} from one; at most {}{} in all and {}{} from one since the last line; {} refused for a limit",
            counts.open,
            counts.addresses,
            counts.from_one,
            counts.most_open,
            of(self.total),
            counts.most_from_one,
            of(self.per_open),
            counts.refused,
        )
    }

    /// Counts `held` against its caller, or says which limit it is over.
    pub fn admit(&self, held: &mut Held, caller: IpAddr, now: Instant) -> Result<(), &'static str> {
        let caller = Caller::from(caller);
        let mut seen = self.seen.lock().unwrap();
        let seen = seen.entry(caller).or_insert(Seen { open: 0, tokens: self.per_minute as f64, at: now });
        if self.per_minute > 0 {
            let rate = self.per_minute as f64 / 60.0;
            seen.tokens = (seen.tokens + now.saturating_duration_since(seen.at).as_secs_f64() * rate).min(self.per_minute as f64);
            seen.at = now;
            if seen.tokens < 1.0 {
                self.refused.fetch_add(1, Ordering::Relaxed);
                return Err("too many connections in a minute from its address");
            }
        }
        if self.per_open > 0 && seen.open >= self.per_open {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return Err("too many connections open from its address");
        }
        seen.tokens -= 1.0;
        seen.open += 1;
        self.most_from_one.fetch_max(seen.open, Ordering::Relaxed);
        held.caller = Some(caller);
        Ok(())
    }

    /// Forgets the callers with nothing open whose minute has refilled.
    pub fn prune(&self, now: Instant) {
        let full = Duration::from_secs(60);
        self.seen.lock().unwrap().retain(|_, seen| seen.open > 0 || now.saturating_duration_since(seen.at) < full);
    }

    #[cfg(test)]
    pub fn open(&self) -> usize {
        self.open.load(Ordering::Relaxed)
    }
}

/// The soft limit on this process's open files (`/proc/self/limits`).
pub fn open_files() -> Option<usize> {
    let limits = std::fs::read_to_string("/proc/self/limits").ok()?;
    let line = limits.lines().find(|line| line.starts_with("Max open files"))?;
    line["Max open files".len()..].split_whitespace().next()?.parse().ok()
}

/// Connections in all for `asked`, under the open files `limit`: each
/// connection passed on is two, and a few are kept for the listener, the
/// asks to hosts and the files read.
pub fn total_under(asked: usize, limit: Option<usize>) -> usize {
    const KEPT: usize = 64;
    limit.map_or(asked, |limit| asked.min(limit.saturating_sub(KEPT) / 2)).max(1)
}

/// The refusals' lines: at most `per_minute`, then one saying how many
/// weren't written, so a flood can't fill the disk or hide the rest.
pub struct Log {
    per_minute: u32,
    state: Mutex<(Instant, u32, u32)>,
}

impl Log {
    pub fn new(per_minute: u32) -> Self {
        Self { per_minute, state: Mutex::new((Instant::now(), 0, 0)) }
    }

    pub fn write(&self, line: &str) {
        if let Some(lines) = self.lines(Instant::now(), line) {
            for line in lines {
                eprintln!("{line}");
            }
        }
    }

    /// What to write now for `line`, if anything.
    fn lines(&self, now: Instant, line: &str) -> Option<Vec<String>> {
        let mut state = self.state.lock().unwrap();
        let (since, written, dropped) = &mut *state;
        let mut lines = Vec::new();
        if now.saturating_duration_since(*since) >= Duration::from_secs(60) {
            if *dropped > 0 {
                lines.push(format!("{dropped} more refusals in the last minute weren't written"));
            }
            (*since, *written, *dropped) = (now, 0, 0);
        }
        if *written < self.per_minute {
            *written += 1;
            lines.push(line.to_string());
        } else {
            *dropped += 1;
        }
        (!lines.is_empty()).then_some(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line a minute: what is open, the most since the last, the refusals.
    #[test]
    fn the_counts_say_what_is_open_and_the_most_since_they_were_last_asked() {
        let limits = Limits::new(3, 2, 0);
        let now = Instant::now();
        let (one, other): (IpAddr, IpAddr) = ("192.0.2.1".parse().unwrap(), "192.0.2.2".parse().unwrap());
        assert!(limits.counts().quiet());
        let mut a = limits.take().unwrap();
        limits.admit(&mut a, one, now).unwrap();
        let mut b = limits.take().unwrap();
        limits.admit(&mut b, one, now).unwrap();
        // A third from the same address is over its limit; a fourth in all is over the router's.
        let mut c = limits.take().unwrap();
        assert!(limits.admit(&mut c, one, now).is_err());
        assert!(limits.take().is_none());
        drop(c);
        let mut d = limits.take().unwrap();
        limits.admit(&mut d, other, now).unwrap();
        let counts = limits.counts();
        assert_eq!(counts, Counts { open: 3, addresses: 2, from_one: 2, most_open: 3, most_from_one: 2, refused: 2 });
        assert_eq!(limits.said(&counts), "open 3 from 2 address(es), 2 from one; at most 3 of 3 in all and 2 of 2 from one since the last line; 2 refused for a limit");
        // The most starts again from what is open now, and the refusals from none.
        drop((a, b));
        assert_eq!(limits.counts(), Counts { open: 1, addresses: 1, from_one: 1, most_open: 3, most_from_one: 2, refused: 0 });
        assert_eq!(limits.counts(), Counts { open: 1, addresses: 1, from_one: 1, most_open: 1, most_from_one: 1, refused: 0 });
        drop(d);
        assert!(!limits.counts().quiet());
        assert!(limits.counts().quiet());
    }

    fn at(address: &str) -> IpAddr {
        address.parse().unwrap()
    }

    #[test]
    fn connections_in_all_stop_at_the_limit_and_come_back() {
        let limits = Limits::new(2, 0, 0);
        let (one, two) = (limits.take().unwrap(), limits.take().unwrap());
        assert!(limits.take().is_none());
        drop(one);
        assert!(limits.take().is_some());
        drop(two);
        assert_eq!(limits.open(), 0);
    }

    #[test]
    fn one_address_holds_so_many_at_once() {
        let limits = Limits::new(100, 2, 0);
        let now = Instant::now();
        let mut held: Vec<Held> = (0..3).map(|_| limits.take().unwrap()).collect();
        assert!(limits.admit(&mut held[0], at("203.0.113.9"), now).is_ok());
        assert!(limits.admit(&mut held[1], at("203.0.113.9"), now).is_ok());
        assert_eq!(limits.admit(&mut held[2], at("203.0.113.9"), now), Err("too many connections open from its address"));
        // Another address isn't held back by it.
        let mut mine = limits.take().unwrap();
        assert!(limits.admit(&mut mine, at("198.51.100.7"), now).is_ok());
        // One closes: room for one more.
        held.remove(0);
        assert!(limits.admit(&mut held[1], at("203.0.113.9"), now).is_ok());
    }

    #[test]
    fn one_address_makes_so_many_in_a_minute() {
        let limits = Limits::new(100, 0, 3);
        let now = Instant::now();
        let admit = |address, at_secs| {
            let mut held = limits.take().unwrap();
            limits.admit(&mut held, at(address), now + Duration::from_secs(at_secs))
        };
        for _ in 0..3 {
            assert!(admit("203.0.113.9", 0).is_ok());
        }
        assert_eq!(admit("203.0.113.9", 0), Err("too many connections in a minute from its address"));
        assert!(admit("198.51.100.7", 0).is_ok());
        // One more every 20 s.
        assert!(admit("203.0.113.9", 19).is_err());
        assert!(admit("203.0.113.9", 21).is_ok());
        assert!(admit("203.0.113.9", 21).is_err());
    }

    #[test]
    fn an_ipv6_caller_is_its_64() {
        assert_eq!(Caller::from(at("2001:db8:1:2::1")), Caller::from(at("2001:db8:1:2:ffff::9")));
        assert_ne!(Caller::from(at("2001:db8:1:2::1")), Caller::from(at("2001:db8:1:3::1")));
        assert_eq!(Caller::from(at("::ffff:203.0.113.9")), Caller::from(at("203.0.113.9")));
    }

    #[test]
    fn callers_with_nothing_open_are_forgotten_after_a_minute() {
        let limits = Limits::new(100, 0, 0);
        let now = Instant::now();
        let mut open = limits.take().unwrap();
        limits.admit(&mut open, at("203.0.113.9"), now).unwrap();
        let mut gone = limits.take().unwrap();
        limits.admit(&mut gone, at("198.51.100.7"), now).unwrap();
        drop(gone);
        limits.prune(now + Duration::from_secs(60));
        assert_eq!(limits.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_total_stays_under_the_open_files() {
        assert_eq!(total_under(4096, Some(1024)), 480);
        assert_eq!(total_under(4096, Some(65536)), 4096);
        assert_eq!(total_under(4096, None), 4096);
        assert_eq!(total_under(4096, Some(10)), 1);
        assert!(open_files().is_some_and(|limit| limit > 0));
    }

    #[test]
    fn refusals_are_written_so_many_a_minute() {
        let log = Log::new(2);
        let now = log.state.lock().unwrap().0;
        assert_eq!(log.lines(now, "a"), Some(vec!["a".to_string()]));
        assert_eq!(log.lines(now, "b"), Some(vec!["b".to_string()]));
        assert_eq!(log.lines(now, "c"), None);
        assert_eq!(log.lines(now + Duration::from_secs(1), "d"), None);
        let later = log.lines(now + Duration::from_secs(60), "e").unwrap();
        assert_eq!(later, vec!["2 more refusals in the last minute weren't written".to_string(), "e".to_string()]);
    }
}
