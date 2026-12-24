//! Fetching from the public web for an agent: the checks that hold a
//! request to a public address, and an image fetched under them. The pod's
//! agent reads pages and saves images through these (`pod/src/agent/web.rs`,
//! which has the rest: pages as text, PDFs, the search), and a local
//! journal's server saves an image (`todayd-mcp`'s `save_image`).
//!
//! An address is one a model gave, and a model may have read a hostile
//! page: so it is checked twice. Its host if it is an IP written out
//! (`check_url`), and every address its name resolves to (`PublicOnly`,
//! the client's resolver), so a name that points at a private, loopback or
//! Tailscale address is refused after DNS, and so is any redirect to one.
//! Only http and https on their usual ports, no proxy, a few redirects, a
//! size and a time limit. A pod sits on a tailnet and beside other
//! services; a computer at home sits beside a router and whatever listens
//! on localhost.
//!
//! Reading only: every request is a GET with no body, no cookies (the
//! client keeps none) and no header the model chose.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub use reqwest::Url;
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, CONTENT_TYPE},
};

/// The most an image saved from the web may weigh (as a photo the agent
/// looks at: Anthropic's 5 MB).
pub const MAX_IMAGE: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

/// A client for public pages and images: no proxy, every name resolved to
/// its public addresses only (`PublicOnly`), every redirect checked as the
/// first address was (`check_url`), a few redirects, and a time limit.
/// `loopback`, set, lets loopback addresses through: for tests' fake
/// sites, never a running pod or app.
pub fn client(loopback: Arc<AtomicBool>, user_agent: &str) -> reqwest::Client {
    let redirects = loopback.clone();
    reqwest::Client::builder()
        .no_proxy()
        .dns_resolver(PublicOnly(loopback))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("it redirects too many times");
            }
            match check_url(attempt.url(), redirects.load(Ordering::Relaxed)) {
                Ok(()) => attempt.follow(),
                Err(why) => {
                    let to = attempt.url().to_string();
                    attempt.error(format!("it redirects to {to}: {why}"))
                }
            }
        }))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .user_agent(user_agent)
        .build()
        .expect("the pages' client builds")
}

/// Downloads an image with `client` (one of `client`'s): its bytes and
/// its extension (`jpg`, `png`, `gif`, `webp`), or why not. The same
/// guards as a page's (`check_url`, the resolver, a GET), and only a real
/// image: by its content type and its bytes, up to `most` bytes.
pub async fn image(client: &reqwest::Client, url: &Url, most: usize, loopback: bool) -> Result<(Vec<u8>, &'static str), String> {
    check_url(url, loopback)?;
    let mut response = client.get(url.clone()).header(ACCEPT, "image/jpeg,image/png,image/gif,image/webp").send().await.map_err(|e| format!("The image couldn't be fetched: {}", root(&e)))?;
    if !response.status().is_success() {
        return Err(format!("The image's address answered {}", response.status()));
    }
    let kind = response.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if !kind.starts_with("image/") || kind.starts_with("image/svg") {
        return Err(format!("It isn't a picture but {}", kind.split(';').next().unwrap_or(&kind)));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| format!("The image couldn't be fetched: {}", root(&e)))? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > most {
            return Err(format!("The image is bigger than {} MB", most / 1024 / 1024));
        }
    }
    let ext = image_kind(&bytes).ok_or("It isn't a JPEG, PNG, GIF or WebP picture")?;
    Ok((bytes, ext))
}

/// An image's extension from its first bytes: JPEG, PNG, GIF or WebP.
pub fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// Why a request failed, as its innermost error says.
pub fn root(error: &reqwest::Error) -> String {
    let mut source: &dyn std::error::Error = error;
    while let Some(next) = source.source() {
        source = next;
    }
    if error.is_timeout() { "it took too long".into() } else { source.to_string() }
}

/// An address the pages' client may go to, or why not: http or https on
/// their usual ports, no user or password, and a host that is a name or a
/// public IP (a name's addresses are checked as it resolves).
pub fn check_url(url: &Url, loopback: bool) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http and https pages can be read".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("an address with a user or password can't be read".into());
    }
    if url.port().is_some_and(|p| p != 80 && p != 443) && !loopback {
        return Err("only pages on the usual ports (80, 443) can be read".into());
    }
    let ip = match url.host() {
        None => return Err("the address has no host".into()),
        Some(url::Host::Domain(_)) => return Ok(()),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip),
    };
    if allowed(ip, loopback) { Ok(()) } else { Err(format!("{ip} isn't a public address")) }
}

fn allowed(ip: IpAddr, loopback: bool) -> bool {
    public(ip) || (loopback && ip.is_loopback())
}

/// The resolver of the pages' client: a name's public addresses, or an
/// error if it has none.
struct PublicOnly(Arc<AtomicBool>);

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let loopback = self.0.load(Ordering::Relaxed);
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let public: Vec<SocketAddr> = found.into_iter().filter(|a| allowed(a.ip(), loopback)).collect();
            if public.is_empty() {
                return Err(format!("{host} isn't at a public address").into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// Whether an address is on the public internet: not loopback, private,
/// link-local, Tailscale's (100.64.0.0/10, fd7a:115c:a1e0::/48), multicast,
/// reserved or for documentation, nor an IPv6 address carrying one of those.
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => public_v4(a),
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return public_v4(v4);
            }
            let s = a.segments();
            // NAT64 and 6to4 carry an IPv4 address.
            if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0; 4] {
                return public_v4(Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7])));
            }
            if s[0] == 0x2002 {
                return public_v4(Ipv4Addr::from((u32::from(s[1]) << 16) | u32::from(s[2])));
            }
            !(a.is_unspecified()
                || a.is_loopback()
                || a.is_multicast()
                || s[..6] == [0; 6]
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] == 0x2001 && s[1] < 0x200)
                || (s[0] == 0x2001 && s[1] == 0xdb8)
                || (s[0] == 0x100 && s[1..4] == [0; 3]))
        }
    }
}

fn public_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    !(o[0] == 0
        || a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_broadcast()
        || a.is_multicast()
        || a.is_documentation()
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] & 0xfe) == 18)
        || o[0] >= 240)
}

/// A name for an image from its address: its file name's stem, made safe
/// for a link and a path.
pub fn image_stem(url: &Url) -> String {
    let last = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() { "web-image".into() } else { stem.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn only_public_addresses() {
        for a in ["1.1.1.1", "93.184.216.34", "2606:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:808:808::1"] {
            assert!(public(ip(a)), "{a}");
        }
        for a in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.101.102.103",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "198.18.0.1",
            "192.0.0.8",
            "240.0.0.1",
            "::1",
            "::",
            "fd7a:115c:a1e0::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:100.100.100.100",
            "64:ff9b::a00:1",
            "2002:a00:1::1",
            "2001:db8::1",
            "::127.0.0.1",
            "2001::1",
            "ff02::1",
        ] {
            assert!(!public(ip(a)), "{a}");
        }
    }

    #[test]
    fn an_address_is_checked_before_any_request() {
        let check = |u: &str| check_url(&Url::parse(u).unwrap(), false);
        assert!(check("https://example.com/a?b=c").is_ok());
        assert!(check("http://example.com:80/").is_ok());
        for u in ["file:///etc/passwd", "ftp://example.com/", "https://user:pw@example.com/", "https://example.com:8443/", "http://127.0.0.1/", "http://2130706433/", "http://[::1]/", "http://100.100.100.100/", "http://169.254.169.254/latest/meta-data/"] {
            assert!(check(u).is_err(), "{u}");
        }
        // Loopback only where a test's fake site says so.
        assert!(check_url(&Url::parse("http://127.0.0.1:8080/").unwrap(), true).is_ok());
    }

    /// An image is asked of no private address: one written out is refused
    /// before any request, and a name that points at this computer once
    /// it resolves. Neither reaches the network.
    #[tokio::test]
    async fn an_image_is_not_fetched_from_a_private_address() {
        let client = client(Arc::new(AtomicBool::new(false)), "todayd-test");
        let (private, named) = (Url::parse("http://192.168.1.1/a.png").unwrap(), Url::parse("http://localhost/a.png").unwrap());
        assert!(image(&client, &private, MAX_IMAGE, false).await.unwrap_err().contains("isn't a public address"));
        let refused = image(&client, &named, MAX_IMAGE, false).await.unwrap_err();
        assert!(refused.contains("isn't at a public address"), "{refused}");
    }

    #[test]
    fn an_image_is_told_by_its_bytes_and_named_from_its_address() {
        assert_eq!((image_kind(b"\xff\xd8\xff\xe0"), image_kind(b"\x89PNG\r\n"), image_kind(b"GIF89a"), image_kind(b"RIFF\0\0\0\0WEBPVP8 "), image_kind(b"<svg>")), (Some("jpg"), Some("png"), Some("gif"), Some("webp"), None));
        let stem = |u: &str| image_stem(&Url::parse(u).unwrap());
        assert_eq!(stem("https://pictures.example/2026/the-loaf.final.jpg?w=800"), "the-loaf-final");
        assert_eq!(stem("https://pictures.example/"), "web-image");
        assert_eq!(stem("https://pictures.example/a/..%2F..%2Fx.png").contains('/'), false);
    }
}
