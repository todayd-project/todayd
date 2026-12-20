//! `todayd-pod check-network`: what code in a hosted pod can reach
//! (docs/epics/hosted-pod.md, HOST-5). A microVM's guest boots into it
//! with `nitro-pod check <pod>`, since nobody can run commands in a running
//! guest (epic Q5). The public internet must answer, by name and over
//! HTTPS; the host, the cloud's metadata server, private ranges, other
//! pods and the tailnet must not.
//!
//! The host's rules reject that traffic at once, so a blocked address
//! fails fast with "unreachable". An address that doesn't answer at all is
//! a failure too: it was dropped somewhere else, or isn't there, and in
//! either case the check proves nothing about the rules. The kernel sends
//! "unreachable" to a guest at most once a second (`icmp_ratelimit`), so
//! the addresses are tried a second apart.

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(3);
/// Over the kernel's `icmp_ratelimit` (1000 ms by default).
const PACE: Duration = Duration::from_millis(1100);
/// A public address that answers HTTPS, looked up by name.
const PUBLIC: &str = "https://example.com/";

#[derive(Debug, PartialEq)]
enum Outcome {
    /// Connected, or refused by the machine itself: it was reached.
    Reached,
    /// Refused on the way (ICMP unreachable or prohibited).
    Unreachable,
    NoAnswer,
}

fn classify(result: io::Result<TcpStream>) -> Outcome {
    match result {
        Ok(_) => Outcome::Reached,
        Err(e) => match e.raw_os_error() {
            Some(ECONNREFUSED) => Outcome::Reached,
            Some(code) if [EHOSTUNREACH, ENETUNREACH, EACCES, EPERM].contains(&code) => Outcome::Unreachable,
            _ => Outcome::NoAnswer,
        },
    }
}

// Linux's errno values (the pod runs on Linux only).
const EPERM: i32 = 1;
const EACCES: i32 = 13;
const ENETUNREACH: i32 = 101;
const ECONNREFUSED: i32 = 111;
const EHOSTUNREACH: i32 = 113;

/// The default gateway (the host, for a microVM) from `/proc/net/route`,
/// whose addresses are little-endian hex.
fn gateway(routes: &str) -> Option<Ipv4Addr> {
    routes.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        (fields.get(1) == Some(&"00000000"))
            .then(|| u32::from_str_radix(fields.get(2)?, 16).ok())
            .flatten()
            .map(|hex| Ipv4Addr::from(hex.swap_bytes()))
    })
}

/// The addresses that must not answer: (what, address).
fn blocked(gateway: Option<Ipv4Addr>) -> Vec<(&'static str, SocketAddr)> {
    let mut list = Vec::new();
    if let Some(host) = gateway {
        list.push(("the host", SocketAddr::from((host, 22))));
        // The next pod's guest: pod n is 172.16.n.2 (docs/epics/hosted-pod.md).
        // A sandbox's guest is at 192.0.2.2 whichever it is, in a network
        // of its own: the others are named below, by their host's addresses.
        let [a, b, c, _] = host.octets();
        if (a, b) == (172, 16) {
            list.push(("another pod", SocketAddr::from(([a, b, c.wrapping_add(1), 2], 7531))));
        }
    }
    list.extend([
        // Where a host has its sandboxes (`pod/aws-nitro/nitro-pod`: a /30
        // of 198.18.0.0/16 each, the first three pods' here): this guest's
        // own sandbox among them, which must not answer it either.
        ("the host, by its end of a sandbox's link", SocketAddr::from(([198, 18, 0, 5], 22))),
        ("a sandbox on this host", SocketAddr::from(([198, 18, 0, 6], 7531))),
        ("a sandbox on this host", SocketAddr::from(([198, 18, 0, 10], 7531))),
        ("a sandbox on this host", SocketAddr::from(([198, 18, 0, 14], 7531))),
        // On EC2 the host's own network is in here (the default VPC is 172.31/16).
        ("a private address (172.16/12)", SocketAddr::from(([172, 31, 0, 1], 80))),
        ("the cloud's metadata server", SocketAddr::from(([169, 254, 169, 254], 80))),
        ("a private address (10/8)", SocketAddr::from(([10, 0, 0, 1], 80))),
        ("a private address (192.168/16)", SocketAddr::from(([192, 168, 0, 1], 80))),
        ("the tailnet's DNS", SocketAddr::from(([100, 100, 100, 100], 53))),
        ("a tailnet address", SocketAddr::from(([100, 64, 0, 1], 443))),
    ]);
    list
}

/// An error with its causes: reqwest's own message leaves them out.
fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        text.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    text
}

/// Prints one line per check; an error if any failed.
pub fn run() -> io::Result<()> {
    let mut failed = 0;
    let mut report = |pass: bool, line: String| {
        println!("{} {line}", if pass { "pass" } else { "FAIL" });
        failed += usize::from(!pass);
    };

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let public = runtime.block_on(async {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().map_err(io::Error::other)?;
        Ok::<_, io::Error>(client.get(PUBLIC).send().await)
    })?;
    match public {
        Ok(response) => report(true, format!("{PUBLIC} answers ({})", response.status())),
        Err(e) => report(false, format!("{PUBLIC}: {}", chain(&e))),
    }

    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    for (what, addr) in blocked(gateway(&routes)) {
        std::thread::sleep(PACE);
        match classify(TcpStream::connect_timeout(&addr, TIMEOUT)) {
            Outcome::Unreachable => report(true, format!("{what} ({addr}) is unreachable")),
            Outcome::Reached => report(false, format!("{what} ({addr}) answers")),
            Outcome::NoAnswer => report(false, format!("{what} ({addr}) gives no answer: not refused by the host's rules")),
        }
    }

    if failed == 0 {
        println!("ok");
        Ok(())
    } else {
        Err(io::Error::other(format!("{failed} checks failed")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_default_gateway() {
        let routes = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                      eth0\t000110AC\t00000000\t0001\t0\t0\t0\tFCFFFFFF\t0\t0\t0\n\
                      eth0\t00000000\t010110AC\t0003\t0\t0\t0\t00000000\t0\t0\t0\n";
        assert_eq!(gateway(routes), Some(Ipv4Addr::new(172, 16, 1, 1)));
        assert_eq!(gateway("Iface\tDestination\n"), None);
        let list = blocked(gateway(routes));
        assert_eq!(list[1].1, "172.16.2.2:7531".parse().unwrap());
        let sandbox = blocked(Some(Ipv4Addr::new(192, 0, 2, 1)));
        assert_eq!(sandbox[0].1, "192.0.2.1:22".parse().unwrap());
        assert!(sandbox.iter().all(|(what, _)| *what != "another pod"));
        assert!(sandbox.iter().any(|(_, addr)| *addr == "198.18.0.10:7531".parse().unwrap()));
    }

    #[test]
    fn tells_refused_on_the_way_from_reached() {
        assert_eq!(classify(Err(io::Error::from_raw_os_error(ECONNREFUSED))), Outcome::Reached);
        assert_eq!(classify(Err(io::Error::from_raw_os_error(EHOSTUNREACH))), Outcome::Unreachable);
        assert_eq!(classify(Err(io::Error::from(io::ErrorKind::TimedOut))), Outcome::NoAnswer);
    }
}
