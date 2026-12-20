//! Where a pod's connection goes: a sandbox of this host, from its routes
//! file (a host's router); or the host that runs it, asked of each host on
//! a list (the front's, docs/epics/done/beta-public-door.md, DOOR-4); or the
//! control plane, which placed it (`Control`, docs/epics/beta-path.md,
//! PATH-4).

use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    task::JoinSet,
};

pub type Found<'a> = Pin<Box<dyn Future<Output = Option<String>> + Send + 'a>>;

/// Where to pass a pod's connection, or nowhere: a pod that doesn't exist
/// and one that sleeps are the same `None`.
pub trait Locate: Send + Sync {
    fn address_of<'a>(&'a self, pod: &'a str) -> Found<'a>;
}

/// A host's own sandboxes: a line per running pod, `<pod> <address>:<port>`,
/// written by `nitro-pod` and read again for each connection.
pub struct Routes(pub PathBuf);

impl Locate for Routes {
    fn address_of<'a>(&'a self, pod: &'a str) -> Found<'a> {
        Box::pin(async move {
            // A few lines, read each time: the file changes as pods start and stop.
            let table = tokio::fs::read_to_string(&self.0).await.unwrap_or_default();
            address_in(&table, pod)
        })
    }
}

/// The address a routes file gives for `pod`.
fn address_in(table: &str, pod: &str) -> Option<String> {
    table.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some(pod)).then(|| words.next().map(String::from))?
    })
}

/// The front's hosts, a line each in a file read again for each ask:
/// `<name> <router address:port> <session service address:port>`, `#` for
/// a note. A host is asked whether it runs a pod (`GET /runs/<pod>` on its
/// session service: `204` yes, anything else no); all are asked at once,
/// the first yes is taken, and a host that doesn't answer within the ask's
/// wait counts as no. Answers are kept a while, a yes longer than a no.
pub struct Hosts {
    file: PathBuf,
    ask_wait: Duration,
    kept: Kept,
}

/// Answers kept a while, a yes longer than a no.
struct Kept {
    found_for: Duration,
    not_found_for: Duration,
    answers: Mutex<HashMap<String, (Option<String>, Instant)>>,
}

/// Answers kept at most: past it they are all dropped, so a flood of names
/// can't grow it.
const KEPT_MAX: usize = 4096;

impl Kept {
    fn new(found_for: Duration, not_found_for: Duration) -> Self {
        Self { found_for, not_found_for, answers: Mutex::default() }
    }

    fn get(&self, pod: &str) -> Option<Option<String>> {
        let kept = self.answers.lock().unwrap();
        let (address, until) = kept.get(pod)?;
        (Instant::now() < *until).then(|| address.clone())
    }

    fn keep(&self, pod: &str, address: Option<String>) {
        let for_ = if address.is_some() { self.found_for } else { self.not_found_for };
        if for_.is_zero() {
            return;
        }
        let mut kept = self.answers.lock().unwrap();
        if kept.len() >= KEPT_MAX {
            kept.clear();
        }
        kept.insert(pod.to_string(), (address, Instant::now() + for_));
    }
}

impl Hosts {
    pub fn new(file: PathBuf, ask_wait: Duration, found_for: Duration, not_found_for: Duration) -> Self {
        Self { file, ask_wait, kept: Kept::new(found_for, not_found_for) }
    }
}

/// The control plane, on the front's own loopback: `GET /where/<pod>` is
/// `200` with the router's address of the host that runs the pod, anything
/// else no. One that doesn't answer within the ask's wait is a no for that
/// connection only. Answers kept as the hosts' are.
pub struct Control {
    address: String,
    ask_wait: Duration,
    kept: Kept,
}

impl Control {
    pub fn new(address: String, ask_wait: Duration, found_for: Duration, not_found_for: Duration) -> Self {
        Self { address, ask_wait, kept: Kept::new(found_for, not_found_for) }
    }
}

impl Locate for Control {
    fn address_of<'a>(&'a self, pod: &'a str) -> Found<'a> {
        Box::pin(async move {
            if !is_name(pod) {
                return None;
            }
            if let Some(kept) = self.kept.get(pod) {
                return kept;
            }
            let found = tokio::time::timeout(self.ask_wait, get(&self.address, &format!("/where/{pod}"))).await.ok().flatten().and_then(|(status, body)| {
                let address = body.trim();
                (status == 200 && !address.is_empty() && !address.contains(char::is_whitespace)).then(|| address.to_string())
            });
            self.kept.keep(pod, found.clone());
            found
        })
    }
}

impl Locate for Hosts {
    fn address_of<'a>(&'a self, pod: &'a str) -> Found<'a> {
        Box::pin(async move {
            // Only what can be a pod's name is asked about.
            if !is_name(pod) {
                return None;
            }
            if let Some(kept) = self.kept.get(pod) {
                return kept;
            }
            let list = tokio::fs::read_to_string(&self.file).await.unwrap_or_default();
            let mut asks = JoinSet::new();
            for (router, session) in hosts_in(&list) {
                let (pod, wait) = (pod.to_string(), self.ask_wait);
                asks.spawn(async move { tokio::time::timeout(wait, runs(&session, &pod)).await.is_ok_and(|runs| runs).then_some(router) });
            }
            let mut found = None;
            while let Some(answer) = asks.join_next().await {
                if let Ok(Some(router)) = answer {
                    found = Some(router);
                    break;
                }
            }
            // The others, if any are still out, are dropped with the set.
            self.kept.keep(pod, found.clone());
            found
        })
    }
}

/// A pod's name, as `nitro-pod` holds them to.
fn is_name(pod: &str) -> bool {
    let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (1..=31).contains(&pod.len()) && fine(pod.as_bytes()[0]) && pod.bytes().all(|b| fine(b) || b == b'-')
}

/// Each host's router and session service.
fn hosts_in(list: &str) -> Vec<(String, String)> {
    list.lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (_name, router, session) = (words.next()?, words.next()?, words.next()?);
            Some((router.to_string(), session.to_string()))
        })
        .collect()
}

/// Whether the host's session service at `session` says it runs `pod`.
async fn runs(session: &str, pod: &str) -> bool {
    get(session, &format!("/runs/{pod}")).await.is_some_and(|(status, _)| status == 204)
}

/// `GET path` of the plain HTTP service at `address`: its status and body.
/// HTTP/1.0 by hand: one request out, a small answer read to its end.
async fn get(address: &str, path: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect(address).await.ok()?;
    let ask = format!("GET {path} HTTP/1.0\r\nHost: todayd\r\nConnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).await.ok()?;
    let mut answer = Vec::new();
    let mut chunk = [0u8; 512];
    while answer.len() < 4096 {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => answer.extend_from_slice(&chunk[..read]),
        }
    }
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    if !head.starts_with("HTTP/1.") {
        return None;
    }
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some((status, body.to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use tokio::net::TcpListener;

    use super::*;

    /// A host's session service: `204` for the pods it runs, `404` for
    /// others, or no answer at all (`silent`). How often it was asked.
    pub(crate) async fn session(pods: &'static [&'static str], silent: bool) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                let count = count.clone();
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let read = stream.read(&mut request).await.unwrap_or(0);
                    count.fetch_add(1, Ordering::SeqCst);
                    if silent {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        return;
                    }
                    let line = String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_string();
                    let pod = line.split_whitespace().nth(1).and_then(|path| path.strip_prefix("/runs/")).unwrap_or_default().to_string();
                    let status = if pods.contains(&pod.as_str()) { "204 No Content" } else { "404 Not Found" };
                    let _ = stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n").as_bytes()).await;
                });
            }
        });
        (address, asked)
    }

    /// A control plane's loopback: `/where/<pod>` is `200` with the address
    /// in `pods`, `404` for others, or no answer at all (`silent`).
    pub(crate) async fn control_plane(pods: Vec<(&'static str, String)>, silent: bool) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let asked = Arc::new(AtomicUsize::new(0));
        let (count, pods) = (asked.clone(), Arc::new(pods));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                let (count, pods) = (count.clone(), pods.clone());
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let read = stream.read(&mut request).await.unwrap_or(0);
                    count.fetch_add(1, Ordering::SeqCst);
                    if silent {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        return;
                    }
                    let line = String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_string();
                    let pod = line.split_whitespace().nth(1).and_then(|path| path.strip_prefix("/where/")).unwrap_or_default().to_string();
                    let answer = match pods.iter().find(|(name, _)| *name == pod) {
                        Some((_, router)) => format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{router}", router.len()),
                        None => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n".to_string(),
                    };
                    let _ = stream.write_all(answer.as_bytes()).await;
                });
            }
        });
        (address, asked)
    }

    #[tokio::test]
    async fn the_control_plane_is_asked_where_a_pod_is_and_its_answer_kept() {
        let (at, asked) = control_plane(vec![("a", "10.0.1.1:443".into())], false).await;
        let control = Control::new(at, Duration::from_millis(300), Duration::from_secs(60), Duration::ZERO);
        for _ in 0..3 {
            assert_eq!(control.address_of("a").await.as_deref(), Some("10.0.1.1:443"));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert_eq!(control.address_of("b").await, None);
        assert_eq!(control.address_of("-b").await, None);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // One that doesn't answer is a no, after the ask's wait and no longer.
        let (silent, _) = control_plane(vec![], true).await;
        let control = Control::new(silent, Duration::from_millis(300), Duration::ZERO, Duration::ZERO);
        let begun = Instant::now();
        assert_eq!(control.address_of("a").await, None);
        assert!(begun.elapsed() >= Duration::from_millis(300) && begun.elapsed() < Duration::from_millis(500), "{:?}", begun.elapsed());
    }

    fn hosts(list: &str, found_for: Duration) -> (Hosts, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hosts"), list).unwrap();
        (Hosts::new(dir.path().join("hosts"), Duration::from_millis(500), found_for, Duration::ZERO), dir)
    }

    #[tokio::test]
    async fn the_host_that_runs_a_pod_is_found_by_asking_each() {
        let ((one, _), (two, _)) = (session(&["a"], false).await, session(&["b"], false).await);
        let (hosts, _dir) = hosts(&format!("# the front's list\nh1 10.0.1.1:443 {one}\nh2 10.0.1.2:443 {two} # the second\n"), Duration::ZERO);
        assert_eq!(hosts.address_of("a").await.as_deref(), Some("10.0.1.1:443"));
        assert_eq!(hosts.address_of("b").await.as_deref(), Some("10.0.1.2:443"));
        assert_eq!(hosts.address_of("c").await, None);
        // What can't be a pod's name isn't asked about.
        for name in ["", "-a", &"a".repeat(32)] {
            assert_eq!(hosts.address_of(name).await, None);
        }
    }

    #[tokio::test]
    async fn a_host_that_doesnt_answer_doesnt_hold_up_the_others() {
        let ((silent, _), (two, _)) = (session(&[], true).await, session(&["b"], false).await);
        let (hosts, _dir) = hosts(&format!("h1 10.0.1.1:443 {silent}\nh2 10.0.1.2:443 {two}\n"), Duration::ZERO);
        let begun = Instant::now();
        assert_eq!(hosts.address_of("b").await.as_deref(), Some("10.0.1.2:443"));
        assert!(begun.elapsed() < Duration::from_millis(200), "{:?}", begun.elapsed());
        // A pod nobody runs waits for the silent one, but no longer than the ask's wait.
        let begun = Instant::now();
        assert_eq!(hosts.address_of("c").await, None);
        assert!(begun.elapsed() >= Duration::from_millis(500) && begun.elapsed() < Duration::from_millis(800), "{:?}", begun.elapsed());
    }

    #[tokio::test]
    async fn a_hosts_answer_is_kept_a_while() {
        let (one, asked) = session(&["a"], false).await;
        let (hosts, _dir) = hosts(&format!("h1 10.0.1.1:443 {one}\n"), Duration::from_secs(60));
        for _ in 0..3 {
            assert_eq!(hosts.address_of("a").await.as_deref(), Some("10.0.1.1:443"));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // A no isn't kept here (its time is 0).
        hosts.address_of("c").await;
        hosts.address_of("c").await;
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn finds_a_pods_address() {
        let table = "test 192.0.2.2:7532\nother  192.0.2.3:7532\n\n";
        assert_eq!(address_in(table, "test").as_deref(), Some("192.0.2.2:7532"));
        assert_eq!(address_in(table, "other").as_deref(), Some("192.0.2.3:7532"));
        assert_eq!(address_in(table, "tes"), None);
        assert_eq!(address_in("test\n", "test"), None);
    }
}
