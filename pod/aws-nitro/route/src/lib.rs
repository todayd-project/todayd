//! On a private pod's host: the one port the apps reach
//! (docs/areas/private-pod.md, "The connection").
//!
//! A sandbox ends its own TLS, with a key the host never sees. This program
//! reads only the first message of each connection, the TLS ClientHello,
//! which is sent in the clear and names the server the client wants (SNI).
//! The first label of that name is a pod (`test.pods.example` is `test`);
//! the connection is then passed, byte for byte, to that pod's sandbox. It
//! holds no key and opens nothing: all it learns is who connects, when, and
//! how much is sent.
//!
//!   todayd-route <listen address> <routes file>
//!   TODAYD_ROUTE_ROLE=front todayd-route <listen address> <hosts file>
//!   TODAYD_ROUTE_ROLE=front TODAYD_ROUTE_CONTROL=<address> todayd-route <listen address>
//!
//! A host's router (the default role): the routes file has a line per
//! running pod, `<pod> <address>:<port>`, written by `nitro-pod` and read
//! again for each connection. With `TODAYD_ROUTE_FRONT` naming the front's
//! addresses, it takes connections from those only.
//!
//! The front (docs/epics/done/beta-public-door.md, DOOR-4): on an instance of
//! its own between the load balancer and the hosts, with no sandboxes. For
//! each connection it asks the hosts on its list which one runs the pod
//! (`locate::Hosts`) and passes the bytes, the ClientHello included, to
//! that host's router, which reads the same name. It doesn't pass the
//! caller's address on: the limits by address are the front's, and the
//! hosts' logs then don't hold who connects. With `TODAYD_ROUTE_CONTROL`
//! naming the control plane's loopback address, the front asks it instead
//! (`locate::Control`, docs/epics/beta-path.md, PATH-4), and has no list.
//!
//! With `TODAYD_ROUTE_HEALTH` naming an address, either role also listens
//! there for a load balancer's checks: a connection taken and closed, so
//! the checks aren't hellos refused and logged on 443.
//!
//! Open to the internet (docs/epics/done/beta-public-door.md, DOOR-2), it holds
//! each caller to limits, and refuses a name it has no route for, a pod
//! that doesn't exist or one asleep, the same way as a hello with no name:
//! closed with nothing sent, `TODAYD_ROUTE_REFUSE_AFTER_MS` after the hello.
//! Every limit is a setting in the environment (`Settings::from_env`).

pub mod hello;
pub mod limits;
pub mod locate;
pub mod proxy;

use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use hello::{HELLO_MAX, Hello, server_name};
use limits::{Held, Limits, Log};
pub use locate::{Control, Hosts, Locate, Routes};
use proxy::Proxied;

/// What the router holds callers to, from the environment, each with its
/// default (docs/epics/done/beta-public-door.md, DOOR-2, "say if any should change").
#[derive(Clone, Debug)]
pub struct Settings {
    /// `TODAYD_ROUTE_HELLO_WAIT_S` (10): from the connection to its whole
    /// ClientHello, the load balancer's header included.
    pub hello_wait: Duration,
    /// `TODAYD_ROUTE_REFUSE_AFTER_MS` (2000): a connection refused for its
    /// name is closed this long after its hello, whatever the reason, so
    /// the time a lookup took says nothing.
    pub refuse_after: Duration,
    /// `TODAYD_ROUTE_QUIET_S` (180): a passed connection is closed once its
    /// caller has sent nothing for this long; 0 never closes one. An app's
    /// live updates answer the pod's ping every 30 s and a request waits
    /// 120 s at most, so only a connection left open, or one whose caller
    /// is gone, is that quiet. Without it such connections stayed counted
    /// against their address until the sandbox ended (2026-11-25: a phone
    /// was refused for 25 minutes at 32 open).
    pub quiet: Duration,
    /// `TODAYD_ROUTE_PER_ADDRESS_OPEN` (128): connections open at once from
    /// one address (an IPv6 one's /64); 0 is no limit. An address is a
    /// carrier's or a home's, shared by everyone behind it, each app
    /// holding four to eight: 32 until 2026-11-25.
    pub per_address_open: usize,
    /// `TODAYD_ROUTE_PER_ADDRESS_MINUTE` (120): new connections from one
    /// address in a minute, as a bucket that refills evenly; 0 is no limit.
    pub per_address_minute: u32,
    /// `TODAYD_ROUTE_CONNECTIONS` (4096): connections in all, held under
    /// the process's open files whatever it says (`limits::total_under`).
    pub connections: usize,
    /// `TODAYD_ROUTE_PROXY=v2`: a load balancer is in front and gives each
    /// caller's address by the PROXY protocol, version 2; a connection
    /// without its header is refused. Off by default.
    pub proxy: bool,
    /// `TODAYD_ROUTE_LOG_MINUTE` (60): refusals written in a minute.
    pub log_minute: u32,
    /// `TODAYD_ROUTE_CONNECT_WAIT_MS` (2000): to connect to where a pod is.
    pub connect_wait: Duration,
    /// `TODAYD_ROUTE_ROLE`: `host` (the default) or `front`.
    pub role: Role,
    /// `TODAYD_ROUTE_FRONT`, a host's: the front's addresses, separated by
    /// commas; connections from anywhere else are refused. None by default:
    /// any caller, as on the tailnet.
    pub front: Vec<IpAddr>,
    /// `TODAYD_ROUTE_ASK_WAIT_MS` (1000), the front's: for a host to say
    /// whether it runs a pod. Below `refuse_after`, so a host that doesn't
    /// answer doesn't change when a refusal comes.
    pub ask_wait: Duration,
    /// `TODAYD_ROUTE_FOUND_FOR_MS` (5000), the front's: a host's yes is
    /// kept this long.
    pub found_for: Duration,
    /// `TODAYD_ROUTE_NOT_FOUND_FOR_MS` (1000), the front's: a no from them
    /// all is kept this long; short, since a session's ask starts a pod
    /// just before the app connects to it.
    pub not_found_for: Duration,
    /// `TODAYD_ROUTE_CONTROL`, the front's: the control plane's loopback
    /// address (`127.0.0.1:7541`), asked where a pod is in place of the
    /// hosts file. None by default: the hosts file.
    pub control: Option<String>,
    /// `TODAYD_ROUTE_HEALTH`: an address to take a load balancer's health
    /// checks on, either role. None by default.
    pub health: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Front,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hello_wait: Duration::from_secs(10),
            refuse_after: Duration::from_millis(2000),
            quiet: Duration::from_secs(180),
            per_address_open: 128,
            per_address_minute: 120,
            connections: 4096,
            proxy: false,
            log_minute: 60,
            connect_wait: Duration::from_millis(2000),
            role: Role::Host,
            front: Vec::new(),
            ask_wait: Duration::from_millis(1000),
            found_for: Duration::from_millis(5000),
            not_found_for: Duration::from_millis(1000),
            control: None,
            health: None,
        }
    }
}

impl Settings {
    /// The defaults, with what the environment sets; a value that isn't a
    /// number is an error, not a default taken quietly.
    pub fn from_env() -> Result<Self, String> {
        Self::from(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
    }

    fn from(env: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let number = |name: &str, default: u64| -> Result<u64, String> {
            env(name).map_or(Ok(default), |value| value.trim().parse().map_err(|_| format!("{name}: not a number: {value}")))
        };
        let default = Self::default();
        let proxy = match env("TODAYD_ROUTE_PROXY").as_deref() {
            None | Some("off") => false,
            Some("v2") => true,
            Some(other) => return Err(format!("TODAYD_ROUTE_PROXY: v2 or off, not {other}")),
        };
        let role = match env("TODAYD_ROUTE_ROLE").as_deref() {
            None | Some("host") => Role::Host,
            Some("front") => Role::Front,
            Some(other) => return Err(format!("TODAYD_ROUTE_ROLE: host or front, not {other}")),
        };
        let front = env("TODAYD_ROUTE_FRONT")
            .map(|list| list.split(',').map(str::trim).filter(|a| !a.is_empty()).map(|a| a.parse::<IpAddr>().map(|a| a.to_canonical()).map_err(|_| format!("TODAYD_ROUTE_FRONT: not an address: {a}"))).collect::<Result<Vec<_>, _>>())
            .transpose()?
            .unwrap_or_default();
        if role == Role::Front && !front.is_empty() {
            return Err("TODAYD_ROUTE_FRONT is a host's setting, not the front's".into());
        }
        let control = env("TODAYD_ROUTE_CONTROL");
        if role == Role::Host && control.is_some() {
            return Err("TODAYD_ROUTE_CONTROL is the front's setting, not a host's".into());
        }
        let millis = |name: &str, default: Duration| number(name, default.as_millis() as u64).map(Duration::from_millis);
        Ok(Self {
            role,
            front,
            control,
            health: env("TODAYD_ROUTE_HEALTH"),
            ask_wait: millis("TODAYD_ROUTE_ASK_WAIT_MS", default.ask_wait)?,
            found_for: millis("TODAYD_ROUTE_FOUND_FOR_MS", default.found_for)?,
            not_found_for: millis("TODAYD_ROUTE_NOT_FOUND_FOR_MS", default.not_found_for)?,
            hello_wait: Duration::from_secs(number("TODAYD_ROUTE_HELLO_WAIT_S", default.hello_wait.as_secs())?),
            refuse_after: Duration::from_millis(number("TODAYD_ROUTE_REFUSE_AFTER_MS", default.refuse_after.as_millis() as u64)?),
            quiet: Duration::from_secs(number("TODAYD_ROUTE_QUIET_S", default.quiet.as_secs())?),
            per_address_open: number("TODAYD_ROUTE_PER_ADDRESS_OPEN", default.per_address_open as u64)? as usize,
            per_address_minute: number("TODAYD_ROUTE_PER_ADDRESS_MINUTE", default.per_address_minute as u64)? as u32,
            connections: number("TODAYD_ROUTE_CONNECTIONS", default.connections as u64)? as usize,
            proxy,
            log_minute: number("TODAYD_ROUTE_LOG_MINUTE", default.log_minute as u64)? as u32,
            connect_wait: Duration::from_millis(number("TODAYD_ROUTE_CONNECT_WAIT_MS", default.connect_wait.as_millis() as u64)?),
        })
    }
}

pub struct Router {
    settings: Settings,
    limits: Arc<Limits>,
    log: Log,
    locate: Box<dyn Locate>,
}

/// Why a connection is closed, and from when to wait before closing it:
/// `None` closes it at once.
struct Refusal {
    caller: IpAddr,
    reason: String,
    from: Option<Instant>,
}

impl Refusal {
    fn now(caller: IpAddr, reason: impl Into<String>) -> Self {
        Self { caller, reason: reason.into(), from: None }
    }

    fn after(caller: IpAddr, reason: impl Into<String>, from: Instant) -> Self {
        Self { caller, reason: reason.into(), from: Some(from) }
    }
}

impl Router {
    pub fn new(settings: Settings, locate: Box<dyn Locate>) -> Arc<Self> {
        let total = limits::total_under(settings.connections, limits::open_files());
        let limits = Limits::new(total, settings.per_address_open, settings.per_address_minute);
        Arc::new(Self { log: Log::new(settings.log_minute), settings, limits, locate })
    }

    /// The limits in force, for the first line of the log.
    pub fn said(&self) -> String {
        let s = &self.settings;
        format!(
            "{} connections at most; from one address {} at once and {} a minute; a ClientHello within {} s; a name refused after {} ms; {}; {}",
            limits::total_under(s.connections, limits::open_files()),
            s.per_address_open,
            s.per_address_minute,
            s.hello_wait.as_secs(),
            s.refuse_after.as_millis(),
            if s.quiet.is_zero() { "a quiet connection kept".to_string() } else { format!("a connection closed once its caller is quiet {} s", s.quiet.as_secs()) },
            match (s.proxy, s.front.is_empty()) {
                (true, _) => "callers from the PROXY v2 header".to_string(),
                (false, true) => "callers from the socket".to_string(),
                (false, false) => format!("only from the front, {}", s.front.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
            },
        )
    }

    /// Reads a connection's start, finds its pod and passes it on, or
    /// refuses it. Once passed on, a connection lasts as long as its two
    /// ends keep it and its caller isn't quiet for too long (`pass`).
    async fn connection(self: Arc<Self>, mut client: TcpStream, peer: SocketAddr, mut held: Held) {
        let mut caller = peer.ip();
        let opened = tokio::time::timeout(self.settings.hello_wait, self.opening(&mut client, &mut caller, &mut held)).await;
        let (hello, name) = match opened {
            Ok(Ok(Some(opened))) => opened,
            // The caller left.
            Ok(Ok(None)) => return,
            Ok(Err(refusal)) => return self.refuse(client, refusal).await,
            Err(_) => return self.refuse(client, Refusal::now(caller, format!("no ClientHello in {} s", self.settings.hello_wait.as_secs()))).await,
        };
        let hello_at = Instant::now();
        let pod = name.split('.').next().unwrap_or_default().to_string();
        let Some(address) = self.locate.address_of(&pod).await else {
            return self.refuse(client, Refusal::after(caller, format!("no pod for {name}"), hello_at)).await;
        };
        let mut upstream = match tokio::time::timeout(self.settings.connect_wait, TcpStream::connect(&address)).await {
            Ok(Ok(upstream)) => upstream,
            Ok(Err(e)) => return self.refuse(client, Refusal::after(caller, format!("{pod} at {address}: {e}"), hello_at)).await,
            Err(_) => return self.refuse(client, Refusal::after(caller, format!("{pod} at {address}: no answer"), hello_at)).await,
        };
        if let Err(e) = upstream.write_all(&hello).await {
            return self.refuse(client, Refusal::after(caller, format!("{pod} at {address}: {e}"), hello_at)).await;
        }
        // Says who and where to, never what: there is nothing else to say.
        match self.settings.role {
            Role::Host => eprintln!("{caller} to {pod}"),
            Role::Front => eprintln!("{caller} to {pod} at {address}"),
        }
        if pass(&mut client, &mut upstream, self.settings.quiet).await {
            self.log.write(&format!("{caller}: closed, quiet for {} s", self.settings.quiet.as_secs()));
        }
        drop(held);
    }

    /// The caller (from the load balancer's header when there is one), the
    /// limits by address, and the ClientHello with its name; `None` if the
    /// caller left first.
    async fn opening(&self, client: &mut TcpStream, caller: &mut IpAddr, held: &mut Held) -> Result<Option<(Vec<u8>, String)>, Refusal> {
        // A host behind the front takes the front's connections only.
        if !self.settings.front.is_empty() && !self.settings.front.contains(&caller.to_canonical()) {
            return Err(Refusal::now(*caller, "not from the front"));
        }
        let mut bytes = Vec::new();
        if self.settings.proxy {
            loop {
                match proxy::header(&bytes) {
                    Proxied::Header { caller: given, len } => {
                        if let Some(given) = given {
                            *caller = given;
                        }
                        bytes.drain(..len);
                        break;
                    }
                    Proxied::Incomplete => {}
                    Proxied::Invalid => return Err(Refusal::now(*caller, "no PROXY v2 header")),
                }
                if !read_more(client, &mut bytes).await {
                    return Ok(None);
                }
            }
        }
        // Behind the front, every caller is the front: the limits by address are its.
        if self.settings.front.is_empty() || self.settings.proxy {
            self.limits.admit(held, *caller, Instant::now()).map_err(|reason| Refusal::now(*caller, reason))?;
        }
        loop {
            match server_name(&bytes) {
                Hello::Name(name) => return Ok(Some((bytes, name))),
                Hello::Incomplete if bytes.len() < HELLO_MAX => {}
                _ => return Err(Refusal::after(*caller, "not a TLS ClientHello with a server name", Instant::now())),
            }
            if !read_more(client, &mut bytes).await {
                return Ok(None);
            }
        }
    }

    /// Closes a refused connection, after the wait when it has one: by a
    /// reset, whatever was left unread, so every refusal ends the same way.
    async fn refuse(&self, client: TcpStream, refusal: Refusal) {
        if let Some(from) = refusal.from {
            tokio::time::sleep_until((from + self.settings.refuse_after).into()).await;
        }
        close(client);
        self.log.write(&format!("{}: refused, {}", refusal.caller, refusal.reason));
    }
}

/// Passes bytes both ways between a caller and where its pod is, until
/// both directions have ended, or until the caller has sent nothing for
/// `quiet` (0: never), which is then true: the connection is closed with
/// nothing more sent, as a server closes one it kept open for the next
/// request. Only the caller's bytes count: the pod's pings to a caller
/// that is gone would otherwise keep its connection.
async fn pass(client: &mut TcpStream, upstream: &mut TcpStream, quiet: Duration) -> bool {
    if quiet.is_zero() {
        let _ = tokio::io::copy_bidirectional(client, upstream).await;
        return false;
    }
    let heard = std::sync::Mutex::new(Instant::now());
    let (mut from_caller, mut to_caller) = client.split();
    let (mut from_pod, mut to_pod) = upstream.split();
    let up = async {
        let mut chunk = vec![0u8; 16 * 1024];
        loop {
            match from_caller.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    *heard.lock().unwrap() = Instant::now();
                    if to_pod.write_all(&chunk[..read]).await.is_err() {
                        break;
                    }
                }
            }
        }
        // The caller is done sending: the pod is told, and may still answer.
        let _ = to_pod.shutdown().await;
    };
    let down = async {
        let _ = tokio::io::copy(&mut from_pod, &mut to_caller).await;
        let _ = to_caller.shutdown().await;
    };
    let gone_quiet = async {
        loop {
            let until = *heard.lock().unwrap() + quiet;
            if Instant::now() >= until {
                return;
            }
            tokio::time::sleep_until(until.into()).await;
        }
    };
    tokio::select! {
        _ = async { tokio::join!(up, down) } => false,
        _ = gone_quiet => true,
    }
}

/// More of a connection's bytes; false once it has closed or failed.
async fn read_more(client: &mut TcpStream, bytes: &mut Vec<u8>) -> bool {
    let mut chunk = [0u8; 4096];
    match client.read(&mut chunk).await {
        Ok(0) | Err(_) => false,
        Ok(read) => {
            bytes.extend_from_slice(&chunk[..read]);
            true
        }
    }
}

fn close(client: TcpStream) {
    let _ = client.set_zero_linger();
}

/// Takes connections until the listener fails for good. A failure to
/// accept (out of open files) is waited out, not the end.
pub async fn serve(listener: TcpListener, router: Arc<Router>) -> io::Result<()> {
    let limits = router.limits.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            limits.prune(Instant::now());
            // A line a minute while anything is or was open, or was refused.
            let counts = limits.counts();
            if !counts.quiet() {
                eprintln!("{}", limits.said(&counts));
            }
        }
    });
    loop {
        let (client, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                router.log.write(&format!("not accepted: {e}"));
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Some(held) = router.limits.take() else {
            close(client);
            router.log.write(&format!("{}: refused, the router is full", peer.ip()));
            continue;
        };
        tokio::spawn(router.clone().connection(client, peer, held));
    }
}

/// A load balancer's health checks: each connection taken and closed,
/// nothing logged. What the checker sends is read to its end first (AWS's
/// load balancer sends a PROXY header on this port too, then closes): a
/// socket closed with bytes unread ends in a reset, which the load
/// balancer counts as a failed check (seen 2026-11-25). At most
/// `HEALTH_READ` bytes and `HEALTH_WAIT` are given to one check.
pub async fn health(listener: TcpListener) -> io::Result<()> {
    loop {
        match listener.accept().await {
            Ok((mut stream, _)) => {
                tokio::spawn(async move {
                    let mut seen = [0u8; HEALTH_READ];
                    let mut left = HEALTH_READ;
                    let _ = tokio::time::timeout(HEALTH_WAIT, async {
                        while left > 0 {
                            match stream.read(&mut seen[..left]).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => left -= n,
                            }
                        }
                    })
                    .await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

const HEALTH_READ: usize = 512;
const HEALTH_WAIT: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use tokio::net::TcpSocket;

    use super::*;
    use crate::{hello::tests::hello, locate::Found, locate::tests::{control_plane, session}, proxy::tests::header_for};

    /// Where each pod is, as a test says.
    struct Table(HashMap<String, String>);

    impl Locate for Table {
        fn address_of<'a>(&'a self, pod: &'a str) -> Found<'a> {
            Box::pin(async move { self.0.get(pod).cloned() })
        }
    }

    fn quick() -> Settings {
        Settings { hello_wait: Duration::from_secs(2), refuse_after: Duration::from_millis(300), ..Settings::default() }
    }

    async fn router(settings: Settings, locate: Box<dyn Locate>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, Router::new(settings, locate)));
        address
    }

    /// A sandbox: answers its `tag` once the hello has come.
    async fn sandbox(tag: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let mut chunk = [0u8; 4096];
                    if stream.read(&mut chunk).await.is_ok_and(|n| n > 0) {
                        let _ = stream.write_all(tag.as_bytes()).await;
                    }
                    let _ = stream.read(&mut chunk).await;
                });
            }
        });
        address
    }

    /// A port where nothing listens: a route left behind by a sandbox that ended.
    async fn nothing() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().to_string()
    }

    /// A connection from `from`: a reset may come before the connect has said it is done.
    async fn try_connect_from(from: &str, to: SocketAddr) -> io::Result<TcpStream> {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(format!("{from}:0").parse().unwrap()).unwrap();
        socket.connect(to).await
    }

    async fn connect_from(from: &str, to: SocketAddr) -> TcpStream {
        try_connect_from(from, to).await.unwrap()
    }

    fn said(e: io::Error) -> String {
        match e.kind() {
            io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe => "reset".into(),
            kind => format!("{kind:?}"),
        }
    }

    /// What came back within `wait`: the sandbox's words, or how the connection ended.
    async fn outcome_within(stream: &mut TcpStream, wait: Duration) -> String {
        let mut answer = [0u8; 64];
        match tokio::time::timeout(wait, stream.read(&mut answer)).await {
            Ok(Ok(0)) => "closed".into(),
            Ok(Ok(read)) => String::from_utf8_lossy(&answer[..read]).into_owned(),
            Ok(Err(e)) => said(e),
            Err(_) => "nothing yet".into(),
        }
    }

    async fn outcome(stream: &mut TcpStream) -> String {
        outcome_within(stream, Duration::from_secs(5)).await
    }

    /// Sends `bytes` and says what came back, and after how long.
    async fn ask(from: &str, to: SocketAddr, bytes: &[u8]) -> (String, Duration) {
        let begun = Instant::now();
        let mut stream = match try_connect_from(from, to).await {
            Ok(stream) => stream,
            Err(e) => return (said(e), begun.elapsed()),
        };
        if let Err(e) = stream.write_all(bytes).await {
            return (said(e), begun.elapsed());
        }
        let outcome = outcome(&mut stream).await;
        (outcome, begun.elapsed())
    }

    fn pods(pods: &[(&str, &str)]) -> Box<dyn Locate> {
        Box::new(Table(pods.iter().map(|(pod, address)| (pod.to_string(), address.to_string())).collect()))
    }

    #[tokio::test]
    async fn passes_a_connection_to_its_pod() {
        let to = router(quick(), pods(&[("mine", &sandbox("mine's sandbox").await)])).await;
        assert_eq!(ask("127.0.0.1", to, &hello("mine.pods.example")).await.0, "mine's sandbox");
    }

    #[tokio::test]
    async fn a_name_that_isnt_a_pod_cant_be_told_from_one_that_sleeps() {
        let settings = quick();
        let wait = settings.refuse_after;
        // `asleep` has a route left behind and no sandbox at it; `nosuch` has none.
        let to = router(settings, pods(&[("asleep", &nothing().await)])).await;
        let mut seen = Vec::new();
        for bytes in [hello("nosuch.pods.example"), hello("asleep.pods.example"), b"GET / HTTP/1.1\r\n\r\n".to_vec()] {
            let (outcome, took) = ask("127.0.0.1", to, &bytes).await;
            assert!(took >= wait && took < wait + Duration::from_millis(200), "{outcome} after {took:?}");
            seen.push(outcome);
        }
        assert_eq!(seen, ["reset"; 3]);
        // A pod found in the routes file of a host (`Routes`) the same.
        let dir = tempfile::tempdir().unwrap();
        let routes = dir.path().join("routes");
        std::fs::write(&routes, format!("asleep {}\n", nothing().await)).unwrap();
        let to = router(quick(), Box::new(Routes(routes))).await;
        for name in ["nosuch.pods.example", "asleep.pods.example"] {
            let (outcome, took) = ask("127.0.0.1", to, &hello(name)).await;
            assert_eq!(outcome, "reset");
            assert!(took >= wait && took < wait + Duration::from_millis(200), "{name} after {took:?}");
        }
    }

    #[tokio::test]
    async fn a_flood_of_half_open_connections_from_one_address_doesnt_keep_mine_out() {
        let settings = Settings { per_address_open: 4, ..quick() };
        let to = router(settings, pods(&[("mine", &sandbox("mine's sandbox").await)])).await;
        // Fifty connections that never send a hello, from one address.
        let mut flood = Vec::new();
        for _ in 0..50 {
            flood.push(try_connect_from("127.0.0.2", to).await);
        }
        // Those over its four are reset at once, the four kept till their wait.
        let mut kept = Vec::new();
        for stream in flood {
            match stream {
                Ok(mut stream) => match outcome_within(&mut stream, Duration::from_millis(300)).await.as_str() {
                    "reset" => {}
                    "nothing yet" => kept.push(stream),
                    other => panic!("{other}"),
                },
                Err(e) => assert_eq!(said(e), "reset"),
            }
        }
        assert_eq!(kept.len(), 4);
        // Mine, from another address, goes through meanwhile.
        let (outcome, took) = ask("127.0.0.3", to, &hello("mine.pods.example")).await;
        assert_eq!(outcome, "mine's sandbox");
        assert!(took < Duration::from_millis(500), "{took:?}");
        // The four kept are closed at the hello's wait.
        for stream in &mut kept {
            assert_eq!(super::tests::outcome(stream).await, "reset");
        }
    }

    #[tokio::test]
    async fn new_connections_from_one_address_are_held_to_so_many_a_minute() {
        let settings = Settings { per_address_minute: 3, ..quick() };
        let to = router(settings, pods(&[("mine", &sandbox("mine's sandbox").await)])).await;
        for _ in 0..3 {
            assert_eq!(ask("127.0.0.2", to, &hello("mine.pods.example")).await.0, "mine's sandbox");
        }
        let (outcome, took) = ask("127.0.0.2", to, &hello("mine.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took < Duration::from_millis(200), "{took:?}");
        assert_eq!(ask("127.0.0.3", to, &hello("mine.pods.example")).await.0, "mine's sandbox");
    }

    #[tokio::test]
    async fn connections_in_all_stop_at_the_limit() {
        let settings = Settings { connections: 3, ..quick() };
        let to = router(settings, pods(&[("mine", &sandbox("mine's sandbox").await)])).await;
        let mut kept = Vec::new();
        for from in ["127.0.0.2", "127.0.0.3", "127.0.0.4"] {
            kept.push(connect_from(from, to).await);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        let (outcome, _) = ask("127.0.0.5", to, &hello("mine.pods.example")).await;
        assert_eq!(outcome, "reset");
        drop(kept.pop());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(ask("127.0.0.5", to, &hello("mine.pods.example")).await.0, "mine's sandbox");
    }

    #[tokio::test]
    async fn behind_a_load_balancer_the_caller_is_its_header() {
        let settings = Settings { proxy: true, per_address_open: 1, ..quick() };
        let to = router(settings, pods(&[("mine", &sandbox("mine's sandbox").await)])).await;
        let with_header = |from: &str, name: &str| {
            let mut bytes = header_for(from.parse().unwrap());
            bytes.extend(hello(name));
            bytes
        };
        // All from the load balancer's one address: each caller held by its own.
        let mut first = connect_from("127.0.0.1", to).await;
        first.write_all(&with_header("203.0.113.9", "mine.pods.example")).await.unwrap();
        assert_eq!(outcome(&mut first).await, "mine's sandbox");
        let (outcome, _) = ask("127.0.0.1", to, &with_header("203.0.113.9", "mine.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert_eq!(ask("127.0.0.1", to, &with_header("198.51.100.7", "mine.pods.example")).await.0, "mine's sandbox");
        // No header: refused at once.
        let (outcome, took) = ask("127.0.0.1", to, &hello("mine.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took < Duration::from_millis(200), "{took:?}");
    }

    /// A host behind the front: its own router, which takes the front's
    /// connections only (the front connects from 127.0.0.1).
    async fn host(its: &[(&str, &str)]) -> SocketAddr {
        router(Settings { front: vec!["127.0.0.1".parse().unwrap()], ..quick() }, pods(its)).await
    }

    /// The front, with `list` as its hosts file.
    async fn front(list: &str) -> (SocketAddr, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hosts"), list).unwrap();
        let settings = Settings { role: Role::Front, ask_wait: Duration::from_millis(150), not_found_for: Duration::ZERO, ..quick() };
        let hosts = Hosts::new(dir.path().join("hosts"), settings.ask_wait, settings.found_for, settings.not_found_for);
        (router(settings, Box::new(hosts)).await, dir)
    }

    #[tokio::test]
    async fn behind_the_front_each_pods_connection_reaches_its_own_host() {
        let one = host(&[("a", &sandbox("a's sandbox").await)]).await;
        let two = host(&[("b", &sandbox("b's sandbox").await)]).await;
        let ((ask_one, _), (ask_two, _)) = (session(&["a"], false).await, session(&["b"], false).await);
        let (to, _dir) = front(&format!("h1 {one} {ask_one}\nh2 {two} {ask_two}\n")).await;
        assert_eq!(ask("127.0.0.2", to, &hello("a.pods.example")).await.0, "a's sandbox");
        assert_eq!(ask("127.0.0.2", to, &hello("b.pods.example")).await.0, "b's sandbox");
        // A pod nobody runs: DOOR-2's one refusal.
        let (outcome, took) = ask("127.0.0.2", to, &hello("c.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took >= Duration::from_millis(300) && took < Duration::from_millis(500), "{took:?}");
    }

    #[tokio::test]
    async fn a_host_takes_connections_from_the_front_only() {
        let one = host(&[("a", &sandbox("a's sandbox").await)]).await;
        let (outcome, took) = ask("127.0.0.2", one, &hello("a.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took < Duration::from_millis(200), "{took:?}");
        assert_eq!(ask("127.0.0.1", one, &hello("a.pods.example")).await.0, "a's sandbox");
    }

    #[tokio::test]
    async fn a_host_that_stops_answering_doesnt_hold_up_the_others_connections() {
        let two = host(&[("b", &sandbox("b's sandbox").await)]).await;
        let ((silent, _), (ask_two, _)) = (session(&[], true).await, session(&["b"], false).await);
        let (to, _dir) = front(&format!("h1 10.255.255.1:443 {silent}\nh2 {two} {ask_two}\n")).await;
        let (outcome, took) = ask("127.0.0.2", to, &hello("b.pods.example")).await;
        assert_eq!(outcome, "b's sandbox");
        assert!(took < Duration::from_millis(100), "{took:?}");
        // A pod nobody runs is refused at the same time as ever.
        let (outcome, took) = ask("127.0.0.2", to, &hello("c.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took >= Duration::from_millis(300) && took < Duration::from_millis(500), "{took:?}");
    }

    #[tokio::test]
    async fn a_second_host_put_on_the_list_gets_its_pods_with_nothing_changed_on_the_first() {
        let one = host(&[("a", &sandbox("a's sandbox").await)]).await;
        let (ask_one, _) = session(&["a"], false).await;
        let first = format!("h1 {one} {ask_one}\n");
        let (to, dir) = front(&first).await;
        assert_eq!(ask("127.0.0.2", to, &hello("a.pods.example")).await.0, "a's sandbox");
        assert_eq!(ask("127.0.0.2", to, &hello("b.pods.example")).await.0, "reset");
        let two = host(&[("b", &sandbox("b's sandbox").await)]).await;
        let (ask_two, _) = session(&["b"], false).await;
        std::fs::write(dir.path().join("hosts"), format!("{first}h2 {two} {ask_two}\n")).unwrap();
        assert_eq!(ask("127.0.0.2", to, &hello("b.pods.example")).await.0, "b's sandbox");
        assert_eq!(ask("127.0.0.2", to, &hello("a.pods.example")).await.0, "a's sandbox");
    }

    /// The front, asking the control plane at `at`.
    async fn front_asking(at: String) -> SocketAddr {
        let settings = Settings { role: Role::Front, ask_wait: Duration::from_millis(150), not_found_for: Duration::ZERO, control: Some(at.clone()), ..quick() };
        let locate = Control::new(at, settings.ask_wait, settings.found_for, settings.not_found_for);
        router(settings, Box::new(locate)).await
    }

    #[tokio::test]
    async fn behind_a_front_that_asks_the_control_plane_each_pod_reaches_its_host() {
        let one = host(&[("a", &sandbox("a's sandbox").await)]).await;
        let two = host(&[("b", &sandbox("b's sandbox").await)]).await;
        let (at, _) = control_plane(vec![("a", one.to_string()), ("b", two.to_string())], false).await;
        let to = front_asking(at).await;
        assert_eq!(ask("127.0.0.2", to, &hello("a.pods.example")).await.0, "a's sandbox");
        assert_eq!(ask("127.0.0.2", to, &hello("b.pods.example")).await.0, "b's sandbox");
        let (outcome, took) = ask("127.0.0.2", to, &hello("c.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took >= Duration::from_millis(300) && took < Duration::from_millis(500), "{took:?}");
    }

    #[tokio::test]
    async fn a_control_plane_that_doesnt_answer_holds_up_nobody_else() {
        let (silent, _) = control_plane(vec![], true).await;
        let stuck = front_asking(silent).await;
        let one = host(&[("a", &sandbox("a's sandbox").await)]).await;
        let (at, _) = control_plane(vec![("a", one.to_string())], false).await;
        let fine = front_asking(at).await;
        // Ten connections waiting on the silent one, all refused at the usual time.
        let waiting: Vec<_> = (0..10).map(|_| tokio::spawn(async move { ask("127.0.0.2", stuck, &hello("a.pods.example")).await })).collect();
        // Meanwhile, through the same kind of front, mine goes through at once.
        let (outcome, took) = ask("127.0.0.3", fine, &hello("a.pods.example")).await;
        assert_eq!(outcome, "a's sandbox");
        assert!(took < Duration::from_millis(100), "{took:?}");
        for waited in waiting {
            let (outcome, took) = waited.await.unwrap();
            assert_eq!(outcome, "reset");
            assert!(took >= Duration::from_millis(300) && took < Duration::from_millis(500), "{took:?}");
        }
        // And one front's other connections aren't held behind a slow ask.
        let (outcome, took) = ask("127.0.0.4", stuck, &hello("b.pods.example")).await;
        assert_eq!(outcome, "reset");
        assert!(took < Duration::from_millis(500), "{took:?}");
    }

    /// A sandbox that keeps a connection and sends a byte every 50 ms, as
    /// the pod pings an app's live updates.
    async fn pinging() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let (mut reading, mut writing) = stream.into_split();
                    tokio::spawn(async move {
                        let mut chunk = [0u8; 4096];
                        while reading.read(&mut chunk).await.is_ok_and(|n| n > 0) {}
                    });
                    while writing.write_all(b".").await.is_ok() {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                });
            }
        });
        address
    }

    /// Reads what comes until the connection ends, for at most `wait`: whether it ended.
    async fn ends_within(stream: &mut TcpStream, wait: Duration) -> bool {
        let mut chunk = [0u8; 4096];
        tokio::time::timeout(wait, async { while stream.read(&mut chunk).await.is_ok_and(|n| n > 0) {} }).await.is_ok()
    }

    /// A phone's connections left open (2026-11-25): each stayed counted
    /// against its address until 32 were, and it was refused.
    #[tokio::test]
    async fn a_connection_whose_caller_is_quiet_is_closed_and_gives_its_place_back() {
        let table = Table(HashMap::from([("a".to_string(), pinging().await)]));
        let settings = Settings { quiet: Duration::from_millis(400), per_address_open: 1, ..quick() };
        let at = router(settings, Box::new(table)).await;
        let (from, hello) = ("127.0.0.9", hello("a.pods.example"));
        let mut left_open = connect_from(from, at).await;
        left_open.write_all(&hello).await.unwrap();
        // While it is open, its address has no place for another.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(ask(from, at, &hello).await.0, "reset");
        // The pod's bytes don't keep it: closed by an end, not a reset, once its caller was quiet.
        let begun = Instant::now();
        assert!(ends_within(&mut left_open, Duration::from_secs(3)).await, "still open");
        assert!(begun.elapsed() >= Duration::from_millis(200), "{:?}", begun.elapsed());
        // Its place is free again.
        let mut next = connect_from(from, at).await;
        next.write_all(&hello).await.unwrap();
        let mut first = [0u8; 1];
        assert_eq!(tokio::time::timeout(Duration::from_secs(2), next.read(&mut first)).await.unwrap().unwrap(), 1);
        // A caller that keeps sending is kept, well past the quiet time.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            next.write_all(b"pong").await.unwrap();
        }
        assert!(!ends_within(&mut next, Duration::from_millis(200)).await, "closed while its caller was sending");
        // And with no quiet time, a quiet one is kept.
        let table = Table(HashMap::from([("a".to_string(), pinging().await)]));
        let at = router(Settings { quiet: Duration::ZERO, ..quick() }, Box::new(table)).await;
        let mut kept = connect_from("127.0.0.10", at).await;
        kept.write_all(&hello).await.unwrap();
        assert!(!ends_within(&mut kept, Duration::from_millis(900)).await);
    }

    #[tokio::test]
    async fn a_health_check_is_taken_and_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(health(listener));
        let mut stream = connect_from("127.0.0.1", at).await;
        assert_eq!(outcome(&mut stream).await, "closed");
    }

    /// The load balancer's own check: a PROXY header, then its end. Bytes
    /// left unread would end it in a reset, a failed check.
    #[tokio::test]
    async fn a_health_check_that_sends_a_header_is_closed_and_not_reset() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(health(listener));
        let mut stream = connect_from("127.0.0.1", at).await;
        stream.write_all(&[0u8; 23]).await.unwrap();
        stream.shutdown().await.unwrap();
        assert_eq!(outcome(&mut stream).await, "closed");
    }

    #[test]
    fn the_control_plane_and_the_health_port_are_settings() {
        let front = Settings::from(|name| match name {
            "TODAYD_ROUTE_ROLE" => Some("front".into()),
            "TODAYD_ROUTE_CONTROL" => Some("127.0.0.1:7541".into()),
            "TODAYD_ROUTE_HEALTH" => Some("0.0.0.0:8080".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!((front.control.as_deref(), front.health.as_deref()), (Some("127.0.0.1:7541"), Some("0.0.0.0:8080")));
        let none = Settings::from(|_| None).unwrap();
        assert_eq!((none.control, none.health), (None, None));
        // A host doesn't ask the control plane.
        assert!(Settings::from(|name| (name == "TODAYD_ROUTE_CONTROL").then(|| "127.0.0.1:7541".into())).is_err());
    }

    #[test]
    fn a_role_and_the_fronts_addresses_are_settings() {
        let host = Settings::from(|name| (name == "TODAYD_ROUTE_FRONT").then(|| "10.0.0.5, ::ffff:10.0.0.6".into())).unwrap();
        assert_eq!((host.role, host.front), (Role::Host, vec!["10.0.0.5".parse::<IpAddr>().unwrap(), "10.0.0.6".parse().unwrap()]));
        let front = Settings::from(|name| (name == "TODAYD_ROUTE_ROLE").then(|| "front".into())).unwrap();
        assert_eq!((front.role, front.ask_wait, front.found_for, front.not_found_for), (Role::Front, Duration::from_millis(1000), Duration::from_secs(5), Duration::from_secs(1)));
        assert!(Settings::from(|name| (name == "TODAYD_ROUTE_ROLE").then(|| "edge".into())).is_err());
        assert!(Settings::from(|name| (name == "TODAYD_ROUTE_FRONT").then(|| "front.example".into())).is_err());
        // A front behind a front isn't a thing.
        assert!(Settings::from(|name| match name {
            "TODAYD_ROUTE_ROLE" => Some("front".into()),
            "TODAYD_ROUTE_FRONT" => Some("10.0.0.5".into()),
            _ => None,
        })
        .is_err());
    }

    #[test]
    fn the_settings_have_defaults_and_refuse_what_isnt_a_number() {
        let none = Settings::from(|_| None).unwrap();
        assert_eq!((none.per_address_open, none.per_address_minute, none.connections, none.proxy), (128, 120, 4096, false));
        let set = Settings::from(|name| match name {
            "TODAYD_ROUTE_PROXY" => Some("v2".into()),
            "TODAYD_ROUTE_REFUSE_AFTER_MS" => Some("1500".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!((set.proxy, set.refuse_after), (true, Duration::from_millis(1500)));
        assert!(Settings::from(|name| (name == "TODAYD_ROUTE_CONNECTIONS").then(|| "many".into())).is_err());
        assert!(Settings::from(|name| (name == "TODAYD_ROUTE_PROXY").then(|| "v1".into())).is_err());
    }
}
