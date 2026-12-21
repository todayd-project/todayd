//! Amazon S3 as the object store: GET, PUT and DELETE of whole objects,
//! signed with Signature Version 4, which S3's conditional writes need
//! (`If-Match`, `If-None-Match`; S3's user guide, "conditional writes").
//! Nothing is found by listing: the manifest and the catalogs name every
//! object. A prefix is listed only to count what it takes (room.rs).
//!
//! The calls are made on a thread of their own with its own small runtime,
//! and waited for: the store is synchronous and is called from threads of
//! any kind, and a start reads its packs together.

use std::{
    io,
    sync::{RwLock, mpsc},
    time::Duration,
};

use aws_lc_rs::hmac;
use axum::body::Bytes;
pub use todayd_core::attest::unlock::Credentials;
use todayd_core::sync::sha256_hex;

use super::{
    objects::{GETS_AT_ONCE, Object, Objects, Put, When, bounded},
    seal::hex,
};

pub struct Config {
    pub bucket: String,
    pub region: String,
    /// Another address than Amazon's (a stand-in), reached with the bucket
    /// in the path.
    pub endpoint: Option<String>,
    pub credentials: Credentials,
}

impl Config {
    /// The bucket's, with the credentials of the environment
    /// (`AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`).
    pub fn from_env(bucket: String, region: String, endpoint: Option<String>) -> io::Result<Self> {
        Ok(Self { bucket, region, endpoint, credentials: credentials_from_env()? })
    }
}

/// The credentials of the environment (`AWS_ACCESS_KEY_ID`,
/// `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`).
pub fn credentials_from_env() -> io::Result<Credentials> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let missing = |name: &str| io::Error::new(io::ErrorKind::InvalidInput, format!("{name} isn't set: the bucket's credentials"));
    Ok(Credentials {
        access_key: var("AWS_ACCESS_KEY_ID").ok_or_else(|| missing("AWS_ACCESS_KEY_ID"))?,
        secret_key: var("AWS_SECRET_ACCESS_KEY").ok_or_else(|| missing("AWS_SECRET_ACCESS_KEY"))?,
        session_token: var("AWS_SESSION_TOKEN"),
    })
}

struct Answer {
    status: u16,
    tag: String,
    bytes: Vec<u8>,
}

struct Job {
    request: reqwest::Request,
    reply: mpsc::Sender<Result<Answer, String>>,
}

pub struct S3 {
    config: Config,
    /// The credentials in use: short-lived ones are replaced while the pod
    /// runs (`renew`).
    credentials: RwLock<Credentials>,
    client: reqwest::Client,
    jobs: tokio::sync::mpsc::UnboundedSender<Job>,
}

const TRIES: usize = 3;

/// A path as S3 signs it: every byte but letters, digits and `-._~/`
/// as `%XX`.
fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A query's value as S3 signs it: `encode`, and `/` too.
fn encode_value(value: &str) -> String {
    encode(value).replace('/', "%2F")
}

/// The text between `<name>` and `</name>`, first in `xml`, with XML's
/// five escapes undone.
fn element<'a>(xml: &'a str, name: &str) -> Option<(String, &'a str)> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    let (text, rest) = rest.split_once(&format!("</{name}>"))?;
    let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    Some((text, rest))
}

/// A page of a listing: each object's name and size handed to `each`, and
/// the token to ask the next page with, if there is one.
fn listed(xml: &str, each: &mut dyn FnMut(&str, u64)) -> io::Result<Option<String>> {
    let unread = || io::Error::new(io::ErrorKind::InvalidData, "S3's listing can't be read");
    let mut rest = xml;
    while let Some((object, after)) = rest.split_once("<Contents>").and_then(|(_, r)| r.split_once("</Contents>")) {
        let (name, _) = element(object, "Key").ok_or_else(unread)?;
        let size = element(object, "Size").and_then(|(size, _)| size.parse().ok()).ok_or_else(unread)?;
        each(&name, size);
        rest = after;
    }
    match element(xml, "IsTruncated").map(|(said, _)| said) {
        Some(said) if said == "true" => Ok(Some(element(xml, "NextContinuationToken").ok_or_else(unread)?.0)),
        Some(_) => Ok(None),
        None => Err(unread()),
    }
}

fn sign(key: &[u8], text: &str) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), text.as_bytes()).as_ref().to_vec()
}

impl S3 {
    pub fn new(config: Config) -> io::Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            // No more idle connections kept than gets in flight at once.
            .pool_max_idle_per_host(GETS_AT_ONCE)
            .build().map_err(io::Error::other)?;
        let (jobs, mut waiting) = tokio::sync::mpsc::unbounded_channel::<Job>();
        let runner = client.clone();
        std::thread::Builder::new().name("s3".into()).spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime for S3");
            runtime.block_on(async move {
                while let Some(job) = waiting.recv().await {
                    let client = runner.clone();
                    tokio::spawn(async move {
                        let answer = async {
                            let response = client.execute(job.request).await.map_err(|e| e.to_string())?;
                            let status = response.status().as_u16();
                            let tag = response.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
                            let bytes = response.bytes().await.map_err(|e| e.to_string())?.to_vec();
                            Ok(Answer { status, tag, bytes })
                        };
                        let _ = job.reply.send(answer.await);
                    });
                }
            });
        })?;
        let credentials = RwLock::new(config.credentials.clone());
        Ok(Self { config, credentials, client, jobs })
    }

    /// The credentials in use now.
    pub fn credentials(&self) -> Credentials {
        self.credentials.read().unwrap().clone()
    }

    /// Signs with these credentials from now on.
    pub fn renew(&self, credentials: Credentials) {
        *self.credentials.write().unwrap() = credentials;
    }

    /// The signed request for `name`.
    /// The body is passed on, not copied: a try again sends the same bytes.
    fn request(&self, method: reqwest::Method, name: &str, body: &Bytes, when: &When) -> io::Result<reqwest::Request> {
        self.request_with(method, name, "", body, when)
    }

    /// `request`, with a query: `key=value` pairs in the order of their
    /// keys, each value encoded, as Signature Version 4 signs them. With
    /// an empty `name` it is the bucket's own address.
    fn request_with(&self, method: reqwest::Method, name: &str, query: &str, body: &Bytes, when: &When) -> io::Result<reqwest::Request> {
        let c = &self.config;
        let credentials = self.credentials.read().unwrap().clone();
        let (base, host, path) = match &c.endpoint {
            Some(endpoint) => {
                let endpoint = endpoint.trim_end_matches('/');
                let host = endpoint.split_once("://").map_or(endpoint, |(_, rest)| rest);
                (endpoint.to_owned(), host.to_owned(), encode(&format!("/{}/{name}", c.bucket)))
            }
            None => {
                let host = format!("{}.s3.{}.amazonaws.com", c.bucket, c.region);
                (format!("https://{host}"), host, encode(&format!("/{name}")))
            }
        };
        let now = chrono::Utc::now();
        let (stamp, day) = (now.format("%Y%m%dT%H%M%SZ").to_string(), now.format("%Y%m%d").to_string());
        let body_hash = sha256_hex(body);
        let mut headers = vec![("host", host.clone()), ("x-amz-content-sha256", body_hash.clone()), ("x-amz-date", stamp.clone())];
        if let Some(token) = &credentials.session_token {
            headers.push(("x-amz-security-token", token.clone()));
        }
        let signed: Vec<&str> = headers.iter().map(|(k, _)| *k).collect();
        let signed = signed.join(";");
        let canonical: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
        let canonical = format!("{method}\n{path}\n{query}\n{canonical}\n{signed}\n{body_hash}");
        let scope = format!("{day}/{}/s3/aws4_request", c.region);
        let to_sign = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}", sha256_hex(canonical.as_bytes()));
        let mut key = sign(format!("AWS4{}", credentials.secret_key).as_bytes(), &day);
        for part in [c.region.as_str(), "s3", "aws4_request"] {
            key = sign(&key, part);
        }
        let authorization = format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={}", credentials.access_key, hex(&sign(&key, &to_sign)));
        let asked = if query.is_empty() { String::new() } else { format!("?{query}") };
        let mut request = self.client.request(method, format!("{base}{path}{asked}")).header("authorization", authorization);
        for (k, v) in headers.into_iter().skip(1) {
            request = request.header(k, v);
        }
        request = match when {
            When::Always => request,
            When::Absent => request.header("if-none-match", "*"),
            When::Tag(tag) => request.header("if-match", tag.as_str()),
        };
        request.body(body.clone()).build().map_err(io::Error::other)
    }

    fn send(&self, request: reqwest::Request) -> io::Result<mpsc::Receiver<Result<Answer, String>>> {
        let (reply, answer) = mpsc::channel();
        self.jobs.send(Job { request, reply }).map_err(|_| io::Error::other("The S3 thread is gone"))?;
        Ok(answer)
    }

    /// Asks, again after a failure that may pass (the network, a 5xx).
    fn call(&self, method: reqwest::Method, name: &str, body: &Bytes, when: &When) -> io::Result<Answer> {
        let mut last = String::new();
        for n in 0..TRIES {
            if n > 0 {
                std::thread::sleep(Duration::from_millis(200 << n));
            }
            match self.send(self.request(method.clone(), name, body, when)?)?.recv() {
                Ok(Ok(answer)) if answer.status < 500 => return Ok(answer),
                Ok(Ok(answer)) => last = failure(&answer),
                Ok(Err(e)) => last = e,
                Err(_) => last = "no answer".to_owned(),
            }
        }
        Err(io::Error::other(format!("S3: {last}")))
    }
}

/// What S3 said, without the request: its status and error code.
fn failure(answer: &Answer) -> String {
    let text = String::from_utf8_lossy(&answer.bytes);
    let code = text.split_once("<Code>").and_then(|(_, rest)| rest.split_once("</Code>")).map_or("", |(code, _)| code);
    format!("{} {code}", answer.status)
}

fn read(answer: Answer) -> io::Result<Option<Object>> {
    match answer.status {
        200 => Ok(Some(Object { bytes: answer.bytes, tag: answer.tag })),
        404 => Ok(None),
        _ => Err(io::Error::other(format!("S3: {}", failure(&answer)))),
    }
}

impl Objects for S3 {
    fn get(&self, name: &str) -> io::Result<Option<Object>> {
        read(self.call(reqwest::Method::GET, name, &Bytes::new(), &When::Always)?)
    }

    fn get_many(&self, names: &[String]) -> Vec<io::Result<Option<Object>>> {
        // A few at a time (`GETS_AT_ONCE`); one that fails is asked again alone.
        bounded(
            names,
            GETS_AT_ONCE,
            |name| self.request(reqwest::Method::GET, name, &Bytes::new(), &When::Always).and_then(|r| self.send(r)),
            |waiting, name| match waiting.and_then(|w| w.recv().map_err(io::Error::other)) {
                Ok(Ok(answer)) if answer.status < 500 => read(answer),
                _ => self.get(name),
            },
        )
    }

    fn put(&self, name: &str, bytes: Vec<u8>, when: When) -> io::Result<Put> {
        let answer = self.call(reqwest::Method::PUT, name, &Bytes::from(bytes), &when)?;
        match answer.status {
            200 => Ok(Put::Done(answer.tag)),
            // The condition failed, or another write of the same object
            // was under way.
            412 | 409 if when != When::Always => Ok(Put::Refused),
            _ => Err(io::Error::other(format!("S3: {}", failure(&answer)))),
        }
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        let answer = self.call(reqwest::Method::DELETE, name, &Bytes::new(), &When::Always)?;
        match answer.status {
            200 | 204 | 404 => Ok(()),
            _ => Err(io::Error::other(format!("S3: {}", failure(&answer)))),
        }
    }

    /// `ListObjectsV2`, a thousand objects an ask, until S3 says that is all.
    fn list(&self, prefix: &str, each: &mut dyn FnMut(&str, u64)) -> io::Result<()> {
        let mut token: Option<String> = None;
        loop {
            // In the order of the keys, as the signature wants them.
            let mut query = String::new();
            if let Some(token) = &token {
                query.push_str(&format!("continuation-token={}&", encode_value(token)));
            }
            query.push_str(&format!("list-type=2&prefix={}", encode_value(prefix)));
            let mut last = String::new();
            let mut answer = None;
            for n in 0..TRIES {
                if n > 0 {
                    std::thread::sleep(Duration::from_millis(200 << n));
                }
                match self.send(self.request_with(reqwest::Method::GET, "", &query, &Bytes::new(), &When::Always)?)?.recv() {
                    Ok(Ok(a)) if a.status < 500 => {
                        answer = Some(a);
                        break;
                    }
                    Ok(Ok(a)) => last = failure(&a),
                    Ok(Err(e)) => last = e,
                    Err(_) => last = "no answer".to_owned(),
                }
            }
            let answer = answer.ok_or_else(|| io::Error::other(format!("S3, listing: {last}")))?;
            if answer.status != 200 {
                return Err(io::Error::other(format!("S3, listing: {}", failure(&answer))));
            }
            let text = String::from_utf8_lossy(&answer.bytes);
            token = listed(&text, each)?;
            if token.is_none() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_a_listing_is_read_with_its_next_token() {
        let page = "<?xml version=\"1.0\"?><ListBucketResult><Name>b</Name><Prefix>pods/mine/</Prefix><KeyCount>2</KeyCount><IsTruncated>true</IsTruncated>\
<Contents><Key>pods/mine/a&amp;b</Key><LastModified>2026-12-01T00:00:00.000Z</LastModified><ETag>&quot;x&quot;</ETag><Size>12</Size><StorageClass>STANDARD</StorageClass></Contents>\
<Contents><Key>pods/mine/j/c</Key><Size>3000000000</Size></Contents><NextContinuationToken>1a/b+c=</NextContinuationToken></ListBucketResult>";
        let mut found = Vec::new();
        let next = listed(page, &mut |name, size| found.push((name.to_owned(), size))).unwrap();
        assert_eq!(found, [("pods/mine/a&b".to_owned(), 12), ("pods/mine/j/c".to_owned(), 3_000_000_000)]);
        assert_eq!(next.as_deref(), Some("1a/b+c="));
        // The last page, and one with nothing in it.
        let last = "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>k</Key><Size>1</Size></Contents></ListBucketResult>";
        assert_eq!(listed(last, &mut |_, _| ()).unwrap(), None);
        assert_eq!(listed("<ListBucketResult><KeyCount>0</KeyCount><IsTruncated>false</IsTruncated></ListBucketResult>", &mut |_, _| panic!()).unwrap(), None);
        // An answer that is no listing is an error, not an empty prefix.
        assert!(listed("<Error><Code>AccessDenied</Code></Error>", &mut |_, _| ()).is_err());
    }

    #[test]
    fn a_querys_value_is_encoded_as_the_signature_wants() {
        assert_eq!(encode_value("pods/mine/"), "pods%2Fmine%2F");
        assert_eq!(encode_value("1a/b+c="), "1a%2Fb%2Bc%3D");
    }
}
