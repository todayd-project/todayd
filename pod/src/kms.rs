//! todayd's keys released by AWS KMS to a sandbox of a good image
//! (docs/epics/beta-credits.md, CRED-1).
//!
//! Each provider's key is kept in the pods' bucket at `service/keys/<provider>`,
//! encrypted under a KMS key of the operator's. The KMS key's policy lets
//! `kms:Decrypt` through only with a sandbox's attestation whose image
//! measurement is one of the trusted images (`kms:RecipientAttestation:PCR0`,
//! the operator's `service-keys.sh`), so the ciphertext and the bucket's
//! credentials are no use outside such a sandbox. In debug mode the image's
//! measurements read as zero (areas/private-pod.md, What it rests on).
//!
//! A release: an RSA key made for it alone, its public half put in an
//! attestation document (nsm.rs); `Decrypt` with that document as the
//! Recipient, so KMS answers with the plaintext encrypted to that key (a
//! CMS EnvelopedData, RFC 5652: the content key by RSAES-OAEP with SHA-256,
//! the content by AES-256-CBC), which only this process can open. The key
//! never passes through a device, a file or a log.

use std::{sync::Arc, time::Duration};

use aws_lc_rs::{
    cipher::{AES_256, DecryptionContext, PaddedBlockDecryptingKey, UnboundCipherKey},
    encoding::AsDer,
    rsa::{KeySize, OAEP_SHA256_MGF1SHA256, OaepPrivateDecryptingKey, PrivateDecryptingKey},
};
use base64::Engine;
use todayd_core::sync::sha256_hex;

use crate::{
    agent::service::{Release, Secret},
    durable::{objects::Objects, s3::Credentials},
    nsm,
};

/// Where each provider's encrypted key is in the pods' bucket.
pub const PREFIX: &str = "service/keys/";

/// The attestation device, or a stand-in in tests.
pub type Attest = Arc<dyn Fn(&nsm::Bound) -> std::io::Result<Vec<u8>> + Send + Sync>;
/// The bucket's credentials as they are now: replaced while the pod runs.
pub type Current = Arc<dyn Fn() -> Credentials + Send + Sync>;

pub struct Kms {
    /// The pods' bucket, where the encrypted keys are.
    pub objects: Arc<dyn Objects>,
    pub region: String,
    pub credentials: Current,
    pub attest: Attest,
    /// Another address than Amazon's (tests: a fake).
    pub endpoint: Option<String>,
}

impl Release for Kms {
    fn release(&self, provider: &str) -> Result<Secret, String> {
        let name = format!("{PREFIX}{provider}");
        let blob = match self.objects.get(&name) {
            Ok(Some(object)) => object.bytes,
            Ok(None) => return Err("todayd has none for this provider yet".into()),
            Err(e) => return Err(format!("it couldn't be read ({e})")),
        };
        let private = PrivateDecryptingKey::generate(KeySize::Rsa2048).map_err(|_| "no RSA key could be made".to_owned())?;
        let public = private.public_key().as_der().map_err(|_| "no RSA key could be made".to_owned())?;
        let bound = nsm::Bound { nonce: None, public_key: Some(public.as_ref().to_vec()), user_data: None };
        let document = (self.attest)(&bound).map_err(|e| format!("the sandbox couldn't attest ({e})"))?;
        let enveloped = self.decrypt(&blob, &document)?;
        let oaep = OaepPrivateDecryptingKey::new(private).map_err(|_| "no RSA key could be made".to_owned())?;
        let plain = open(&oaep, &enveloped)?;
        let text = String::from_utf8(plain).map_err(|_| "KMS released something that isn't text".to_owned())?;
        let key = text.trim();
        if key.is_empty() {
            return Err("KMS released an empty key".into());
        }
        Ok(Secret::new(key.to_owned()))
    }
}

impl Kms {
    /// KMS's `Decrypt` with the attestation as the Recipient: the answer's
    /// `CiphertextForRecipient`. On a thread of its own with its own
    /// runtime, as the store's calls are (s3.rs): this is called from any
    /// thread, async ones too.
    fn decrypt(&self, blob: &[u8], document: &[u8]) -> Result<Vec<u8>, String> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let body = serde_json::json!({
            "CiphertextBlob": b64.encode(blob),
            "EncryptionAlgorithm": "SYMMETRIC_DEFAULT",
            "Recipient": { "KeyEncryptionAlgorithm": "RSAES_OAEP_SHA_256", "AttestationDocument": b64.encode(document) },
        })
        .to_string();
        let (url, host) = match &self.endpoint {
            Some(endpoint) => {
                let endpoint = endpoint.trim_end_matches('/').to_owned();
                let host = endpoint.split_once("://").map_or(endpoint.as_str(), |(_, rest)| rest).to_owned();
                (format!("{endpoint}/"), host)
            }
            None => {
                let host = format!("kms.{}.amazonaws.com", self.region);
                (format!("https://{host}/"), host)
            }
        };
        let credentials = (self.credentials)();
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        const TYPE: &str = "application/x-amz-json-1.1";
        const TARGET: &str = "TrentService.Decrypt";
        let authorization = sign_v4(&credentials, &self.region, &host, &[("content-type", TYPE), ("x-amz-target", TARGET)], &stamp, &sha256_hex(body.as_bytes()));
        let token = credentials.session_token.clone();
        let call = async move {
            let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
            let mut request = http.post(url).header("content-type", TYPE).header("x-amz-target", TARGET).header("x-amz-date", &stamp).header("authorization", authorization);
            if let Some(token) = token {
                request = request.header("x-amz-security-token", token);
            }
            let response = request.body(body).send().await.map_err(|e| format!("KMS wasn't reached ({})", e.without_url()))?;
            let status = response.status();
            let text = response.text().await.map_err(|e| format!("KMS's answer was cut off ({})", e.without_url()))?;
            Ok::<_, String>((status, text))
        };
        let (status, text) = std::thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(call))
            .join()
            .map_err(|_| "KMS's call ended badly".to_owned())??;
        let answer: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if !status.is_success() {
            // KMS's error type and message: no secret in either.
            let kind = answer["__type"].as_str().unwrap_or_default().rsplit('#').next().unwrap_or_default();
            let message = answer["message"].as_str().or(answer["Message"].as_str()).unwrap_or_default();
            return Err(format!("KMS refused ({status} {kind}: {message})"));
        }
        let enveloped = answer["CiphertextForRecipient"].as_str().ok_or("KMS answered without the key for this sandbox")?;
        b64.decode(enveloped).map_err(|_| "KMS's answer isn't base64".to_owned())
    }
}

/// Signature Version 4 for KMS's JSON API: the headers given, with the
/// host, the date and the session token.
fn sign_v4(credentials: &Credentials, region: &str, host: &str, headers: &[(&str, &str)], stamp: &str, body_hash: &str) -> String {
    use aws_lc_rs::hmac;
    let day = &stamp[..8];
    let mut all: Vec<(&str, &str)> = headers.to_vec();
    all.extend([("host", host), ("x-amz-date", stamp)]);
    if let Some(token) = &credentials.session_token {
        all.push(("x-amz-security-token", token.as_str()));
    }
    all.sort();
    let signed = all.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(";");
    let canonical: String = all.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let canonical = format!("POST\n/\n\n{canonical}\n{signed}\n{body_hash}");
    let scope = format!("{day}/{region}/kms/aws4_request");
    let to_sign = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}", sha256_hex(canonical.as_bytes()));
    let sign = |key: &[u8], text: &str| hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), text.as_bytes()).as_ref().to_vec();
    let mut key = sign(format!("AWS4{}", credentials.secret_key).as_bytes(), day);
    for part in [region, "kms", "aws4_request"] {
        key = sign(&key, part);
    }
    let signature: String = sign(&key, &to_sign).iter().map(|b| format!("{b:02x}")).collect();
    format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}", credentials.access_key)
}

/// The content of a CMS EnvelopedData for one recipient, opened with
/// `oaep`: its encrypted key by RSAES-OAEP-SHA256, the content by
/// AES-256-CBC with that key.
pub fn open(oaep: &OaepPrivateDecryptingKey, enveloped: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |what: &str| format!("KMS's answer isn't the envelope expected ({what})");
    let (info, _) = ber::read(enveloped).map_err(|e| bad(e))?;
    let top = info.children().map_err(|e| bad(e))?;
    let [kind, content] = top.as_slice() else { return Err(bad("ContentInfo")) };
    if kind.content != ber::ENVELOPED_DATA {
        return Err(bad("not EnvelopedData"));
    }
    let inside = content.children().map_err(|e| bad(e))?;
    let [data] = inside.as_slice() else { return Err(bad("[0]")) };
    let parts = data.children().map_err(|e| bad(e))?;
    // version, [0] originatorInfo if any, recipientInfos, encryptedContentInfo, [1] attributes if any
    let mut rest = parts.iter().skip(1).filter(|p| p.tag != 0xA0 && p.tag != 0xA1);
    let (Some(recipients), Some(encrypted)) = (rest.next(), rest.next()) else { return Err(bad("EnvelopedData")) };
    let recipient = recipients.children().map_err(|e| bad(e))?.into_iter().next().ok_or_else(|| bad("no recipient"))?;
    // KeyTransRecipientInfo: version, rid, keyEncryptionAlgorithm, encryptedKey.
    let fields = recipient.children().map_err(|e| bad(e))?;
    let wrapped = fields.get(3).filter(|f| f.tag == 0x04).ok_or_else(|| bad("encryptedKey"))?.octets().map_err(|e| bad(e))?;
    let algorithm = fields[2].children().map_err(|e| bad(e))?;
    if algorithm.first().is_none_or(|a| a.content != ber::RSAES_OAEP) {
        return Err(bad("not RSAES-OAEP"));
    }
    let mut key = vec![0u8; oaep.min_output_size()];
    let key = oaep.decrypt(&OAEP_SHA256_MGF1SHA256, &wrapped, &mut key, None).map_err(|_| "the key from KMS couldn't be opened with this sandbox's".to_owned())?.to_vec();
    // EncryptedContentInfo: contentType, contentEncryptionAlgorithm, [0] encryptedContent.
    let fields = encrypted.children().map_err(|e| bad(e))?;
    let algorithm = fields.get(1).ok_or_else(|| bad("contentEncryptionAlgorithm"))?.children().map_err(|e| bad(e))?;
    let [oid, iv] = algorithm.as_slice() else { return Err(bad("AES parameters")) };
    if oid.content != ber::AES_256_CBC {
        return Err(bad("not AES-256-CBC"));
    }
    let iv: [u8; 16] = iv.octets().map_err(|e| bad(e))?.try_into().map_err(|_| bad("IV"))?;
    let mut content = fields.get(2).filter(|f| f.tag & 0x1F == 0 && f.tag & 0xC0 == 0x80).ok_or_else(|| bad("encryptedContent"))?.octets().map_err(|e| bad(e))?;
    let aes = UnboundCipherKey::new(&AES_256, &key).map_err(|_| bad("content key"))?;
    let aes = PaddedBlockDecryptingKey::cbc_pkcs7(aes).map_err(|_| bad("content key"))?;
    let plain = aes.decrypt(&mut content, DecryptionContext::Iv128(iv.into())).map_err(|_| "the key from KMS couldn't be opened".to_owned())?;
    Ok(plain.to_vec())
}

/// Just enough of BER (X.690) to read KMS's envelope: definite and
/// indefinite lengths, and OCTET STRINGs in parts.
pub(crate) mod ber {
    /// 1.2.840.113549.1.7.3, the content of an OID's element.
    pub const ENVELOPED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x03];
    /// 1.2.840.113549.1.1.7
    pub const RSAES_OAEP: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x07];
    /// 2.16.840.1.101.3.4.1.42
    pub const AES_256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2A];

    /// One element: its tag byte and what is inside it (its elements, if
    /// it is constructed). Tags of more than one byte aren't read.
    pub struct Element<'a> {
        pub tag: u8,
        pub content: &'a [u8],
        /// Of an indefinite length: the content runs to its end-of-contents.
        indefinite: bool,
    }

    impl<'a> Element<'a> {
        fn constructed(&self) -> bool {
            self.tag & 0x20 != 0
        }

        /// The elements inside a constructed one.
        pub fn children(&self) -> Result<Vec<Element<'a>>, &'static str> {
            if !self.constructed() {
                return Err("a primitive element where a constructed one belongs");
            }
            let mut out = Vec::new();
            let mut rest = self.content;
            while !rest.is_empty() {
                if self.indefinite && rest.starts_with(&[0, 0]) {
                    break;
                }
                let (element, used) = read(rest)?;
                out.push(element);
                rest = &rest[used..];
            }
            Ok(out)
        }

        /// An OCTET STRING's bytes, put together if it came in parts.
        pub fn octets(&self) -> Result<Vec<u8>, &'static str> {
            if !self.constructed() {
                return Ok(self.content.to_vec());
            }
            let mut out = Vec::new();
            for part in self.children()? {
                out.extend(part.octets()?);
            }
            Ok(out)
        }
    }

    /// The element at the start of `bytes`, and how many bytes it takes.
    pub fn read(bytes: &[u8]) -> Result<(Element<'_>, usize), &'static str> {
        let short = "an element cut short";
        let &tag = bytes.first().ok_or(short)?;
        if tag & 0x1F == 0x1F {
            return Err("a tag of more than one byte");
        }
        let &first = bytes.get(1).ok_or(short)?;
        if first == 0x80 {
            if tag & 0x20 == 0 {
                return Err("an indefinite length on a primitive element");
            }
            // Its end: the end-of-contents after its elements.
            let mut at = 2;
            loop {
                if bytes.get(at..at + 2).ok_or(short)? == [0, 0] {
                    return Ok((Element { tag, content: &bytes[2..at + 2], indefinite: true }, at + 2));
                }
                at += read(&bytes[at..])?.1;
            }
        }
        let (length, head) = if first < 0x80 {
            (first as usize, 2)
        } else {
            let n = (first & 0x7F) as usize;
            if n > 4 {
                return Err("a length too long");
            }
            let digits = bytes.get(2..2 + n).ok_or(short)?;
            (digits.iter().fold(0usize, |l, &d| (l << 8) | d as usize), 2 + n)
        };
        let content = bytes.get(head..head + length).ok_or(short)?;
        Ok((Element { tag, content, indefinite: false }, head + length))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use aws_lc_rs::{
        cipher::{PaddedBlockEncryptingKey, UnboundCipherKey},
        rsa::{OaepPublicEncryptingKey, PublicEncryptingKey},
    };
    use axum::{Json, Router, http::HeaderMap, routing::post};

    use super::*;
    use crate::durable::objects::{Memory, When};

    fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match content.len() {
            n if n < 0x80 => out.push(n as u8),
            n if n < 0x100 => out.extend([0x81, n as u8]),
            n => out.extend([0x82, (n >> 8) as u8, n as u8]),
        }
        out.extend(content);
        out
    }

    /// An indefinite length, as BER allows.
    fn open_ended(tag: u8, parts: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![tag, 0x80];
        parts.iter().for_each(|p| out.extend(p));
        out.extend([0, 0]);
        out
    }

    /// An EnvelopedData of `plain` for `public` as KMS makes one: in BER,
    /// with indefinite lengths and the content in parts when `ber`.
    fn envelope(public: &[u8], plain: &[u8], ber: bool) -> Vec<u8> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).unwrap();
        let oaep = OaepPublicEncryptingKey::new(PublicEncryptingKey::from_der(public).unwrap()).unwrap();
        let mut wrapped = vec![0u8; oaep.ciphertext_size()];
        let wrapped = oaep.encrypt(&OAEP_SHA256_MGF1SHA256, &key, &mut wrapped, None).unwrap().to_vec();
        let aes = PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
        let mut content = plain.to_vec();
        let DecryptionContext::Iv128(iv) = aes.encrypt(&mut content).unwrap() else { panic!() };
        let iv: &[u8] = iv.as_ref();
        let oid = |o: &[u8]| tlv(0x06, o);
        let seq = |parts: &[Vec<u8>]| if ber { open_ended(0x30, parts) } else { tlv(0x30, &parts.concat()) };
        let oaep_params = seq(&[tlv(0xA0, &seq(&[oid(&[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01])]))]);
        let recipient = seq(&[tlv(0x02, &[2]), tlv(0x80, b"subject key id"), seq(&[oid(ber::RSAES_OAEP), oaep_params]), tlv(0x04, &wrapped)]);
        let encrypted_content = if ber {
            let (a, b) = content.split_at(content.len() / 2);
            open_ended(0xA0, &[tlv(0x04, a), tlv(0x04, b)])
        } else {
            tlv(0x80, &content)
        };
        let data_oid = oid(&[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01]);
        let encrypted = seq(&[data_oid, seq(&[oid(ber::AES_256_CBC), tlv(0x04, iv)]), encrypted_content]);
        let recipients = if ber { open_ended(0x31, &[recipient]) } else { tlv(0x31, &recipient) };
        let data = seq(&[tlv(0x02, &[2]), recipients, encrypted]);
        let wrapped_data = if ber { open_ended(0xA0, &[data]) } else { tlv(0xA0, &data) };
        seq(&[oid(ber::ENVELOPED_DATA), wrapped_data])
    }

    #[test]
    fn an_envelope_opens_in_der_and_in_ber() {
        let private = PrivateDecryptingKey::generate(KeySize::Rsa2048).unwrap();
        let public = private.public_key().as_der().unwrap();
        let private = OaepPrivateDecryptingKey::new(private).unwrap();
        for ber in [false, true] {
            let sealed = envelope(public.as_ref(), b"sk-ant-the-service-key", ber);
            assert_eq!(open(&private, &sealed).unwrap(), b"sk-ant-the-service-key");
        }
        // Another sandbox's key opens nothing.
        let other = OaepPrivateDecryptingKey::new(PrivateDecryptingKey::generate(KeySize::Rsa2048).unwrap()).unwrap();
        let sealed = envelope(public.as_ref(), b"sk-ant-the-service-key", true);
        assert_eq!(open(&other, &sealed).unwrap_err(), "the key from KMS couldn't be opened with this sandbox's");
        assert!(open(&private, b"\x30\x03\x02\x01").unwrap_err().starts_with("KMS's answer isn't the envelope expected"));
    }

    /// A fake KMS: with an attestation that is, here, the public key
    /// itself, it seals the "plaintext" of the blob to it; it keeps each
    /// request's headers and body.
    async fn fake_kms(seen: Arc<Mutex<Vec<(HeaderMap, serde_json::Value)>>>, headers: HeaderMap, body: axum::body::Bytes) -> (axum::http::StatusCode, Json<serde_json::Value>) {
        let b64 = base64::engine::general_purpose::STANDARD;
        // KMS's own JSON type, which axum's `Json` doesn't take.
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        seen.lock().unwrap().push((headers, body.clone()));
        let Some(document) = body["Recipient"]["AttestationDocument"].as_str() else {
            return (axum::http::StatusCode::BAD_REQUEST, Json(serde_json::json!({ "__type": "com.amazonaws.kms#AccessDeniedException", "message": "no attestation" })));
        };
        let public = b64.decode(document).unwrap();
        let plain = b64.decode(body["CiphertextBlob"].as_str().unwrap()).unwrap();
        let plain = String::from_utf8(plain).unwrap().replace("sealed:", "");
        (axum::http::StatusCode::OK, Json(serde_json::json!({ "CiphertextForRecipient": b64.encode(envelope(&public, plain.as_bytes(), true)), "KeyId": "arn:aws:kms:x" })))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_is_released_through_kms_to_this_process_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fake = seen.clone();
        let router = Router::new().route("/", post(move |h, b| fake_kms(fake.clone(), h, b)));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(axum::serve(listener, router).into_future());
        let objects = Arc::new(Memory::default());
        objects.put("service/keys/anthropic", b"sealed:sk-ant-service\n".to_vec(), When::Always).unwrap();
        let kms = Kms {
            objects,
            region: "ap-northeast-2".into(),
            credentials: Arc::new(|| Credentials { access_key: "AKIA".into(), secret_key: "secret".into(), session_token: Some("token".into()) }),
            // The document is the public key: the fake KMS seals to it.
            attest: Arc::new(|bound: &nsm::Bound| Ok(bound.public_key.clone().unwrap())),
            endpoint: Some(endpoint),
        };
        let key = tokio::task::spawn_blocking(move || {
            let key = kms.release("anthropic").map(|k| k.text().to_owned());
            (key, kms.release("google").map(|k| k.text().to_owned()))
        })
        .await
        .unwrap();
        assert_eq!(key.0.unwrap(), "sk-ant-service");
        assert_eq!(key.1.unwrap_err(), "todayd has none for this provider yet");
        let seen = seen.lock().unwrap();
        let (headers, body) = &seen[0];
        assert_eq!(headers["x-amz-target"], "TrentService.Decrypt");
        assert_eq!(headers["x-amz-security-token"], "token");
        assert!(headers["authorization"].to_str().unwrap().starts_with("AWS4-HMAC-SHA256 Credential=AKIA/"));
        assert!(headers["authorization"].to_str().unwrap().contains("/ap-northeast-2/kms/aws4_request"));
        assert_eq!(body["Recipient"]["KeyEncryptionAlgorithm"], "RSAES_OAEP_SHA_256");
    }
}
