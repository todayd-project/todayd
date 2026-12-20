//! The caller's address as a load balancer gives it: the PROXY protocol,
//! version 2 (haproxy.org's proxy-protocol.txt, 2.2), a binary header sent
//! before the connection's own bytes. AWS's Network Load Balancer sends it
//! when its target group says so (docs/epics/done/beta-public-door.md, DOOR-2, Q3).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const SIGNATURE: &[u8; 12] = b"\r\n\r\n\0\r\nQUIT\n";
/// The addresses and AWS's few extensions fit well under this; a header
/// that says it is longer is refused rather than waited for.
const LONGEST: usize = 16 + 1024;

#[derive(Debug, PartialEq)]
pub enum Proxied {
    /// The header, `len` bytes, and the caller's address in it: `None` for a
    /// connection the load balancer makes itself (a health check, `LOCAL`),
    /// or one that names no address, whose caller is the socket's.
    Header { caller: Option<IpAddr>, len: usize },
    /// More bytes are needed.
    Incomplete,
    /// Not a header of version 2.
    Invalid,
}

/// The PROXY v2 header at the start of `bytes`.
pub fn header(bytes: &[u8]) -> Proxied {
    let seen = bytes.len().min(SIGNATURE.len());
    if bytes[..seen] != SIGNATURE[..seen] {
        return Proxied::Invalid;
    }
    if bytes.len() < 16 {
        return Proxied::Incomplete;
    }
    let (version, command, family) = (bytes[12] >> 4, bytes[12] & 0x0f, bytes[13]);
    if version != 2 || command > 1 {
        return Proxied::Invalid;
    }
    let len = 16 + u16::from_be_bytes([bytes[14], bytes[15]]) as usize;
    if len > LONGEST {
        return Proxied::Invalid;
    }
    if bytes.len() < len {
        return Proxied::Incomplete;
    }
    let addresses = &bytes[16..len];
    let caller = match (command, family >> 4) {
        // LOCAL: the load balancer's own connection.
        (0, _) => None,
        // TCP or UDP over IPv4: source, destination, then the ports.
        (_, 1) if addresses.len() >= 12 => Some(IpAddr::V4(Ipv4Addr::new(addresses[0], addresses[1], addresses[2], addresses[3]))),
        (_, 2) if addresses.len() >= 36 => Some(IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(&addresses[..16]).unwrap()))),
        // UNSPEC: the socket's address stands (the protocol says so).
        (_, 0) => None,
        _ => return Proxied::Invalid,
    };
    Proxied::Header { caller, len }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A header as a load balancer sends it for a caller at `from`, with an
    /// AWS extension after the addresses (its VPC endpoint's id).
    pub(crate) fn header_for(from: IpAddr) -> Vec<u8> {
        let mut addresses = Vec::new();
        let family = match from {
            IpAddr::V4(v4) => {
                addresses.extend(v4.octets());
                addresses.extend([10, 0, 0, 1]);
                0x11
            }
            IpAddr::V6(v6) => {
                addresses.extend(v6.octets());
                addresses.extend(Ipv6Addr::LOCALHOST.octets());
                0x21
            }
        };
        addresses.extend(50000u16.to_be_bytes());
        addresses.extend(443u16.to_be_bytes());
        addresses.extend([0xea, 0, 4, 1, b'v', b'p', b'c']);
        let mut bytes = SIGNATURE.to_vec();
        bytes.extend([0x21, family]);
        bytes.extend((addresses.len() as u16).to_be_bytes());
        bytes.extend(addresses);
        bytes
    }

    #[test]
    fn reads_the_callers_address() {
        let v4: IpAddr = "203.0.113.9".parse().unwrap();
        let bytes = header_for(v4);
        assert_eq!(header(&bytes), Proxied::Header { caller: Some(v4), len: bytes.len() });
        let v6: IpAddr = "2001:db8::7".parse().unwrap();
        let mut more = header_for(v6);
        let len = more.len();
        more.extend([22, 3, 1]); // The ClientHello after it.
        assert_eq!(header(&more), Proxied::Header { caller: Some(v6), len });
    }

    #[test]
    fn a_health_check_has_no_caller() {
        let mut local = SIGNATURE.to_vec();
        local.extend([0x20, 0x00, 0, 0]);
        assert_eq!(header(&local), Proxied::Header { caller: None, len: 16 });
    }

    #[test]
    fn waits_for_a_whole_header_and_refuses_what_is_none() {
        let bytes = header_for("203.0.113.9".parse().unwrap());
        for cut in [0, 1, 11, 12, 15, 16, bytes.len() - 1] {
            assert_eq!(header(&bytes[..cut]), Proxied::Incomplete, "{cut}");
        }
        // A ClientHello with no header before it, version 1's text, another version.
        assert_eq!(header(&[22, 3, 1, 0, 200]), Proxied::Invalid);
        assert_eq!(header(b"PROXY TCP4 203.0.113.9 10.0.0.1 50000 443\r\n"), Proxied::Invalid);
        let mut v3 = bytes.clone();
        v3[12] = 0x31;
        assert_eq!(header(&v3), Proxied::Invalid);
        let mut long = bytes.clone();
        long[14] = 0xff;
        assert_eq!(header(&long), Proxied::Invalid);
    }
}
