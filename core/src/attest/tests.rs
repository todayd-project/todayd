//! Against documents recorded on 2026-11-18 from the AWS host (`recorded/`),
//! each asked of a confidential sandbox of image `50c50ac59903` over
//! `/attestation`: two boots with the nonce `0102030405060708`, one with no
//! nonce, and one in debug mode; and one from image `73d30eb91a38`, asked
//! over the pod's own TLS, with its certificate's hash in it.

use sha2::{Digest, Sha256};

use super::*;

const PCR0: &str = "e85b13e715e2ce8491786fdc041fe2837c9b31c59991ef6ad9809fb63f1244c8a99cabddadf115c2d4de2a22c97b98de";
const NONCE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

fn recorded(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/src/attest/recorded/{name}.cbor", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// What the recorded sandboxes are held against, and a moment after the
/// first document was made.
struct Case {
    images: Vec<Vec<u8>>,
    devices: Vec<u8>,
    now: SystemTime,
}

impl Case {
    fn new() -> Self {
        let document = read(&recorded("boot1")).unwrap();
        Case { images: vec![from_hex(PCR0).unwrap()], devices: document.pcr(5).to_vec(), now: document.time + Duration::from_secs(2) }
    }

    fn expected(&self) -> Expected<'_> {
        Expected { images: &self.images, devices: &self.devices, nonce: &NONCE, public_key: None, max_age: Duration::from_secs(300) }
    }

    fn verify(&self, name: &str) -> Result<Document, Refused> {
        verify(&recorded(name), &self.expected(), self.now)
    }
}

#[test]
#[ignore = "prints what the recorded documents say: cargo test -p todayd-core attest::tests::show -- --ignored --nocapture"]
fn show() {
    for name in ["boot1", "boot2", "no-nonce", "debug", "with-key"] {
        let parts = parts(&recorded(name)).unwrap();
        let d = &parts.document;
        println!("{name}: {} at {} ms", d.module_id, d.time.duration_since(UNIX_EPOCH).unwrap().as_millis());
        for (index, value) in d.pcrs.iter().filter(|(_, value)| value.iter().any(|b| *b != 0)) {
            println!("  PCR{index} {}", hex(value));
        }
        println!("  nonce {:?} key {:?} data {:?}", d.nonce.as_deref().map(hex), d.public_key.as_deref().map(hex), d.user_data.as_deref().map(hex));
        println!("  certificate {} bytes, {} between it and the root", parts.certificate.len(), parts.intermediates.len());
        println!("  signed by AWS: {:?}", signed_by_aws(&parts, d.time + Duration::from_secs(1)));
    }
}

#[test]
fn the_root_built_in_is_the_one_aws_publishes() {
    // The fingerprint on AWS's page, "Verifying the root of trust".
    assert_eq!(hex(&Sha256::digest(ROOT)), "641a0321a3e244efe456463195d606317ed7cdcc3c1756e09893f3c68f79bb5b");
}

#[test]
fn a_sandbox_of_a_good_image_is_trusted_at_every_boot() {
    let case = Case::new();
    let first = case.verify("boot1").unwrap();
    assert!(first.module_id.starts_with("i-"));
    assert_eq!(hex(first.pcr(0)), PCR0);
    assert_eq!(first.nonce.as_deref(), Some(&NONCE[..]));
    // Another boot of the same image: another sandbox, the same measurements.
    let second = case.verify("boot2").unwrap();
    assert_ne!(second.module_id, first.module_id);
    assert_eq!((second.pcr(0), second.pcr(5)), (first.pcr(0), first.pcr(5)));
    // One of several good images.
    let mut more = Case::new();
    more.images.insert(0, vec![7; 48]);
    assert!(more.verify("boot1").is_ok());
}

#[test]
fn another_image_or_another_device_is_refused() {
    let mut case = Case::new();
    case.images = vec![vec![7; 48]];
    assert_eq!(case.verify("boot1"), Err(Refused::Image(PCR0.into())));
    case.images.clear();
    assert!(matches!(case.verify("boot1"), Err(Refused::Image(_))));

    let mut case = Case::new();
    let devices = hex(&case.devices);
    case.devices = vec![7; 48];
    assert_eq!(case.verify("boot1"), Err(Refused::Devices(devices)));
}

#[test]
fn a_sandbox_in_debug_mode_is_refused() {
    let case = Case::new();
    let document = read(&recorded("debug")).unwrap();
    assert!(document.debug_mode());
    // Its signature is good, and the instance it runs on is still named.
    assert!(document.pcr(4).iter().any(|b| *b != 0));
    let now = document.time + Duration::from_secs(2);
    assert_eq!(verify(&recorded("debug"), &case.expected(), now), Err(Refused::DebugMode));
    // Even by a client told that zeros are a good image.
    let zeros = Case { images: vec![vec![0; 48]], devices: document.pcr(5).to_vec(), now };
    assert_eq!(zeros.verify("debug"), Err(Refused::DebugMode));
}

#[test]
fn a_document_made_for_another_connection_is_refused() {
    let case = Case::new();
    let other = Expected { nonce: &[9, 9], ..case.expected() };
    assert_eq!(verify(&recorded("boot1"), &other, case.now), Err(Refused::Nonce));
    // A document with no nonce, and a client that sent none.
    assert_eq!(case.verify("no-nonce"), Err(Refused::Nonce));
    let none = Expected { nonce: &[], ..case.expected() };
    assert_eq!(verify(&recorded("no-nonce"), &none, case.now + Duration::from_secs(10)), Err(Refused::Nonce));
}

#[test]
fn an_old_document_or_one_from_the_future_is_refused() {
    let mut case = Case::new();
    case.now += Duration::from_secs(299);
    assert_eq!(case.verify("boot1"), Err(Refused::Age(301)));
    // Ahead of this clock by more than a minute; a few seconds are let be,
    // though the signer's certificate is younger than that.
    case.now -= Duration::from_secs(301 + 90);
    assert_eq!(case.verify("boot1"), Err(Refused::Age(-90)));
    case.now += Duration::from_secs(80);
    assert!(case.verify("boot1").is_ok());
    // The signer's certificate is good for three hours around the document.
    let parts = parts(&recorded("boot1")).unwrap();
    let made = parts.document.time;
    assert_eq!(signed_by_aws(&parts, made), Ok(()));
    for at in [made - Duration::from_secs(60), made + Duration::from_secs(4 * 3600)] {
        assert!(matches!(signed_by_aws(&parts, at), Err(Refused::Certificates(_))), "{:?}", signed_by_aws(&parts, at));
    }
}

#[test]
fn a_document_must_name_the_connections_certificate() {
    let case = Case::new();
    let key = Expected { public_key: Some(&[1; 32]), ..case.expected() };
    assert_eq!(verify(&recorded("boot1"), &key, case.now), Err(Refused::PublicKey));

    // A later image, whose pod serves TLS of its own: asked over that
    // connection, the document names the hash of the certificate it showed.
    let bytes = recorded("with-key");
    let document = read(&bytes).unwrap();
    let certificate = from_hex("d59b25dbc73937c23e6afc0bad4a0fd18b13ab019ebd45d8427ddbdfb00bfa30").unwrap();
    let later = Case { images: vec![document.pcr(0).to_vec()], devices: case.devices.clone(), now: document.time + Duration::from_secs(2) };
    assert_ne!(hex(document.pcr(0)), PCR0);
    let shown = Expected { public_key: Some(&certificate), ..later.expected() };
    assert_eq!(verify(&bytes, &shown, later.now).unwrap().public_key.as_deref(), Some(&certificate[..]));
    // Somebody in between, ending the connection with a certificate of their own.
    let between = Expected { public_key: Some(&[1; 32]), ..later.expected() };
    assert_eq!(verify(&bytes, &between, later.now), Err(Refused::PublicKey));
}

#[test]
fn a_changed_document_is_refused() {
    let case = Case::new();
    let bytes = recorded("boot1");
    // The nonce, changed where it sits in the signed content.
    let at = bytes.windows(8).position(|w| w == NONCE).unwrap();
    let mut changed = bytes.clone();
    changed[at] = 9;
    let nine = Expected { nonce: &[9, 2, 3, 4, 5, 6, 7, 8], ..case.expected() };
    assert_eq!(verify(&changed, &nine, case.now), Err(Refused::Signature));
    // The signature itself: the document's last 96 bytes.
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert_eq!(case.verify_bytes(&changed), Err(Refused::Signature));
    // A measurement.
    let pcr0 = from_hex(PCR0).unwrap();
    let at = bytes.windows(48).position(|w| w == pcr0).unwrap();
    let mut changed = bytes.clone();
    changed[at] ^= 1;
    let mut other = Case::new();
    other.images = vec![changed[at..at + 48].to_vec()];
    assert_eq!(other.verify_bytes(&changed), Err(Refused::Signature));
}

#[test]
fn a_document_signed_by_someone_else_is_refused() {
    let case = Case::new();
    // One sandbox's content under another's certificate and signature:
    // both are AWS's, and they don't go together.
    let (first, second) = (parts(&recorded("boot1")).unwrap(), parts(&recorded("boot2")).unwrap());
    let crossed = Parts { signature: second.signature.clone(), ..first };
    assert_eq!(signed_by_aws(&crossed, case.now), Err(Refused::Signature));
    // A certificate that isn't AWS's at all: the root's place in the bundle
    // is never read, so a signer must chain to the root built in.
    let first = parts(&recorded("boot1")).unwrap();
    let alone = Parts { intermediates: Vec::new(), ..first };
    assert!(matches!(signed_by_aws(&alone, case.now), Err(Refused::Certificates(_))));
}

#[test]
fn what_is_no_document_is_refused() {
    let case = Case::new();
    let bytes = recorded("boot1");
    for bad in [&b""[..], b"hello", &[0x84, 0x40, 0xa0, 0x40, 0x40], &bytes[..bytes.len() - 1], &bytes[1..]] {
        assert!(matches!(case.verify_bytes(bad), Err(Refused::Malformed(_))), "{:?}", case.verify_bytes(bad));
    }
    assert!(matches!(case.verify_bytes(&vec![0; MAX_DOCUMENT + 1]), Err(Refused::Malformed(_))));
}

#[test]
fn a_signature_is_rewritten_as_a_certificates_verifier_reads_it() {
    // r with its high bit set gets a zero in front; s loses its leading zeros.
    let mut raw = vec![0u8; 96];
    raw[0] = 0x80;
    raw[95] = 0x05;
    let der = der_signature(&raw);
    assert_eq!(&der[..5], &[0x30, 54, 0x02, 49, 0x00]);
    assert_eq!(der[5], 0x80);
    assert_eq!(&der[der.len() - 3..], &[0x02, 1, 0x05]);
    // All zeros is still an integer.
    assert_eq!(der_signature(&[0u8; 96]), [0x30, 6, 0x02, 1, 0, 0x02, 1, 0]);
}

#[test]
fn reads_and_writes_hex() {
    assert_eq!(from_hex(" 00ff10\n").unwrap(), [0, 255, 16]);
    assert_eq!(hex(&[0, 255, 16]), "00ff10");
    assert!(from_hex("0").is_none());
    assert!(from_hex("zz").is_none());
}

impl Case {
    fn verify_bytes(&self, bytes: &[u8]) -> Result<Document, Refused> {
        verify(bytes, &self.expected(), self.now)
    }
}
