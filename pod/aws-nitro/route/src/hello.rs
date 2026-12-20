//! The server name in a TLS ClientHello (SNI), read without opening anything.

/// A ClientHello is one or two KB; a TLS record holds at most 16 KB.
pub const HELLO_MAX: usize = 5 + 16 * 1024;

#[derive(Debug, PartialEq)]
pub enum Hello {
    Name(String),
    /// More bytes are needed.
    Incomplete,
    /// Not a ClientHello, or one that names no server.
    Invalid,
}

/// The server name in the start of a TLS connection (RFC 8446, 4.1.2, and
/// RFC 6066, 3). A hello split over several records isn't put together: no
/// client seen sends one.
pub fn server_name(bytes: &[u8]) -> Hello {
    // The record: type 22 (handshake), a version, a length.
    if bytes.len() < 5 {
        return if bytes.first().is_none_or(|b| *b == 22) { Hello::Incomplete } else { Hello::Invalid };
    }
    if bytes[0] != 22 {
        return Hello::Invalid;
    }
    let length = u16::from_be_bytes([bytes[3], bytes[4]]) as usize;
    if length > 16 * 1024 {
        return Hello::Invalid;
    }
    if bytes.len() < 5 + length {
        return Hello::Incomplete;
    }
    name_in(&bytes[5..5 + length]).map_or(Hello::Invalid, Hello::Name)
}

fn name_in(record: &[u8]) -> Option<String> {
    let mut hello = Reader(record);
    // The handshake message: type 1 (ClientHello) and its length.
    if hello.u8()? != 1 {
        return None;
    }
    let length = hello.take(3)?.iter().fold(0usize, |n, b| (n << 8) | *b as usize);
    let mut hello = Reader(hello.take(length)?);
    hello.take(2 + 32)?; // The version and the random.
    let session = hello.u8()? as usize;
    hello.take(session)?;
    let suites = hello.u16()? as usize;
    hello.take(suites)?;
    let compression = hello.u8()? as usize;
    hello.take(compression)?;
    let extensions = hello.u16()? as usize;
    let mut extensions = Reader(hello.take(extensions)?);
    while !extensions.0.is_empty() {
        let (kind, length) = (extensions.u16()?, extensions.u16()? as usize);
        let mut body = Reader(extensions.take(length)?);
        if kind != 0 {
            continue;
        }
        // server_name: a list of names; type 0 is a host name.
        let list = body.u16()? as usize;
        let mut names = Reader(body.take(list)?);
        while !names.0.is_empty() {
            let (kind, length) = (names.u8()?, names.u16()? as usize);
            let name = names.take(length)?;
            if kind == 0 {
                let name = std::str::from_utf8(name).ok()?.to_ascii_lowercase();
                let fine = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
                return fine.then_some(name);
            }
        }
    }
    None
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.0.len() < count {
            return None;
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.take(2)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A ClientHello for `name`, with an extension before and after it.
    pub(crate) fn hello(name: &str) -> Vec<u8> {
        let mut names = vec![0u8];
        names.extend((name.len() as u16).to_be_bytes());
        names.extend(name.as_bytes());
        let mut sni = (names.len() as u16).to_be_bytes().to_vec();
        sni.extend(names);
        let mut extensions = vec![0, 43, 0, 3, 2, 3, 4]; // supported_versions
        extensions.extend([0, 0]);
        extensions.extend((sni.len() as u16).to_be_bytes());
        extensions.extend(sni);
        extensions.extend([0, 16, 0, 0]); // An empty ALPN.
        let mut body = vec![3, 3];
        body.extend([7u8; 32]);
        body.extend([4, 1, 2, 3, 4]); // A session id.
        body.extend([0, 2, 0x13, 0x02]); // One cipher suite.
        body.extend([1, 0]); // No compression.
        body.extend((extensions.len() as u16).to_be_bytes());
        body.extend(extensions);
        let mut message = vec![1, 0];
        message.extend((body.len() as u16).to_be_bytes());
        message.extend(body);
        let mut record = vec![22, 3, 1];
        record.extend((message.len() as u16).to_be_bytes());
        record.extend(message);
        record
    }

    #[test]
    fn reads_the_name_a_client_asks_for() {
        let bytes = hello("Test.pods.example");
        assert_eq!(server_name(&bytes), Hello::Name("test.pods.example".into()));
        // Bytes after the hello's record don't matter.
        let mut more = bytes.clone();
        more.extend([23, 3, 3, 0, 1, 0]);
        assert_eq!(server_name(&more), Hello::Name("test.pods.example".into()));
    }

    #[test]
    fn waits_for_a_whole_hello_and_refuses_what_is_none() {
        let bytes = hello("test.pods.example");
        for cut in [0, 1, 4, 5, 40, bytes.len() - 1] {
            assert_eq!(server_name(&bytes[..cut]), Hello::Incomplete, "{cut}");
        }
        assert_eq!(server_name(b"GET / HTTP/1.1\r\n"), Hello::Invalid);
        assert_eq!(server_name(b"G"), Hello::Invalid);
        // A name that is no host name, and a hello whose lengths lie.
        assert_eq!(server_name(&hello("a b")), Hello::Invalid);
        assert_eq!(server_name(&hello("")), Hello::Invalid);
        let mut lying = bytes.clone();
        lying[8] = 0xff;
        assert_eq!(server_name(&lying), Hello::Invalid);
        // No server name at all: the first extension only.
        let mut none = bytes.clone();
        let at = none.windows(2).rposition(|w| w == [0, 16]).unwrap();
        none[at + 1] = 17;
        let sni = none.windows(4).position(|w| w == [0, 0, 0, 22]).unwrap();
        none[sni + 1] = 99;
        assert_eq!(server_name(&none), Hello::Invalid);
    }
}
