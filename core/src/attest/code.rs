//! An invitation to a pod (docs/areas/pod-manifest.md): what the pod is,
//! as a device's `pod.json` says it (sync/pods.rs), and one way to join
//! it. It is what Add a device… shows as a QR code, what the phone's
//! camera takes, and what Load from a file… reads, for every kind of pod:
//!
//! - a pairing code (an ordinary pod's QR code: good once, for a few
//!   minutes);
//! - a device's token (a file made by hand);
//! - my password (a private pod's QR code: the lasting secret, so whoever
//!   has that code holds the journal);
//! - nothing (a private pod's file on a computer whose keychain already
//!   has the password).
//!
//! As text, `todayd-pod:` and the fields as JSON; a file is the JSON alone.
//! Until 2026-11-20 there were two codes, `todayd-code:` (a private pod's
//! file and password) and `todayd-pod:` (an address and a pairing code),
//! and a third shape for the file.

use serde::{Deserialize, Serialize};

use super::session::Config;
use crate::{
    journal::{Error, Result},
    sync::pods::{Access, Description, VERSION},
};

const SCHEME: &str = "todayd-pod:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub version: u32,
    pub pod: Description,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<Join>,
}

/// One way to join: `{"code": "K7QM-4TXP"}`, `{"token": "tdp_…"}` or
/// `{"password": "…"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Join {
    /// A pairing code, as shown: `XXXX-XXXX`.
    Code(String),
    Token(String),
    Password(String),
}

impl Invitation {
    pub fn new(pod: Description, join: Option<Join>) -> Self {
        Self { version: VERSION, pod, join }
    }

    /// The invitation's text, as a QR code carries it.
    pub fn text(&self) -> String {
        format!("{SCHEME}{}", serde_json::to_string(self).expect("strings and lists"))
    }

    /// An invitation scanned, or read from a file (the JSON alone); why
    /// it can't be used if it can't. What it must be is checked here, so
    /// one that can't be taken changes nothing.
    pub fn parse(text: &str) -> Result<Self> {
        let bad = |why: &str| Error::new("invalid", format!("That isn't a pod's code: {why}"));
        let text = text.trim();
        let json = match text.strip_prefix(SCHEME) {
            Some(json) => json,
            None if text.starts_with('{') => text,
            None => return Err(bad("it doesn't start with todayd-pod:")),
        };
        let invitation: Self = serde_json::from_str(json).map_err(|e| bad(&e.to_string()))?;
        if invitation.version != VERSION {
            return Err(bad(&format!("it is of format {}, and this app knows format {VERSION}: update the app", invitation.version)));
        }
        let pod = invitation.pod.checked().map_err(|why| bad(&why))?;
        match (&pod.access, &invitation.join) {
            (_, Some(Join::Code(secret) | Join::Token(secret) | Join::Password(secret))) if secret.trim().is_empty() => return Err(bad("its way to join is empty")),
            (Access::Direct, Some(Join::Code(_) | Join::Token(_))) => {}
            (Access::Direct, _) => return Err(bad("it has no pairing code or token")),
            (Access::AwsNitro { .. }, Some(Join::Password(_)) | None) => {
                Config::of(&pod).expect("a private pod").map_err(|why| bad(&why))?;
            }
            (Access::AwsNitro { .. }, _) => return Err(bad("a private pod is joined with its password")),
        }
        Ok(Self { pod, ..invitation })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nitro() -> Description {
        Description {
            name: "test".into(),
            address: "https://test.pods.todayd.example".into(),
            access: Access::AwsNitro { host: "http://100.64.100.103:7540".into(), control: None, prefix: "desktop".into(), images: vec!["ab".repeat(48)], devices: "cd".repeat(48) },
        }
    }

    #[test]
    fn an_invitation_reads_back_as_it_was_made_for_both_kinds_of_pod() {
        let private = Invitation::new(nitro(), Some(Join::Password("4kTpXvRbNqWsYdH".into())));
        let text = private.text();
        assert!(text.starts_with(r#"todayd-pod:{"version":1,"pod":{"name":"test","address":"https://test.pods.todayd.example","access":{"kind":"aws-nitro","#), "{text}");
        assert!(text.ends_with(r#""join":{"password":"4kTpXvRbNqWsYdH"}}"#), "{text}");
        assert_eq!(Invitation::parse(&text).unwrap(), private);
        // A scanner may add a line's end.
        assert_eq!(Invitation::parse(&format!("{text}\n")).unwrap(), private);
        // Short enough for a QR code a phone reads off a screen: a few hundred bytes.
        assert!(text.len() < 600, "{}", text.len());

        let ordinary = Invitation::new(Description::direct("https://home.tail.ts.net/"), Some(Join::Code("K7QM-4TXP".into())));
        assert_eq!(
            ordinary.text(),
            r#"todayd-pod:{"version":1,"pod":{"name":"home.tail.ts.net","address":"https://home.tail.ts.net","access":{"kind":"direct"}},"join":{"code":"K7QM-4TXP"}}"#
        );
        assert_eq!(Invitation::parse(&ordinary.text()).unwrap(), ordinary);

        // A file is the JSON alone: a token for an ordinary pod; a private
        // pod's with no way to join, for a computer that has its password.
        let by_token = Invitation::new(Description::direct("https://home.tail.ts.net"), Some(Join::Token("tdp_1".into())));
        assert_eq!(Invitation::parse(&serde_json::to_string_pretty(&by_token).unwrap()).unwrap(), by_token);
        let described = Invitation::new(nitro(), None);
        assert_eq!(Invitation::parse(&serde_json::to_string(&described).unwrap()).unwrap(), described);
    }

    /// A hosted pod (docs/epics/beta-path.md, PATH-7): a control plane in
    /// the host's place, its address a real name. The phone's code and a
    /// computer's file, real measurements' length (PCR0 and PCR5, 96 hex).
    #[test]
    fn a_hosted_pods_invitation_is_taken_and_fits_a_code() {
        let hosted = Description {
            name: "amber-otter".into(),
            address: "https://amber-otter.todayd.app".into(),
            access: Access::AwsNitro { host: String::new(), control: Some("https://api.todayd.app".into()), prefix: "pods/amber-otter".into(), images: vec!["ab".repeat(48)], devices: "cd".repeat(48) },
        };
        let code = Invitation::new(hosted.clone(), Some(Join::Password("4kTpXvRbNqWsYdH".into())));
        let text = code.text();
        assert_eq!(Invitation::parse(&text).unwrap(), code);
        assert!(text.len() < 600, "{}", text.len());
        // What a device makes of it asks the control plane, and no host.
        let config = Config::of(&Invitation::parse(&text).unwrap().pod).unwrap().unwrap();
        assert!(config.control.is_some() && config.host.is_empty(), "{config:?}");
        // A file with no way to join, for a computer that has its password.
        let file = Invitation::new(hosted.clone(), None);
        assert_eq!(Invitation::parse(&serde_json::to_string_pretty(&file).unwrap()).unwrap(), file);
        // Refused: both a host and a control plane. (A control plane over
        // plain HTTP on the internet is refused when it is asked, as a
        // pod's address is: `session::check_transport`.)
        let Access::AwsNitro { prefix, images, devices, .. } = hosted.access.clone() else { unreachable!() };
        let both = Description { access: Access::AwsNitro { host: "http://100.64.0.7:7540".into(), control: Some("https://api.todayd.app".into()), prefix, images, devices }, ..hosted };
        assert!(Invitation::parse(&Invitation::new(both, None).text()).is_err());
    }

    #[test]
    fn what_isnt_an_invitation_is_refused_and_says_why() {
        let refused = |invitation: &Invitation| Invitation::parse(&invitation.text()).unwrap_err().message;
        assert!(Invitation::parse("https://example.com").unwrap_err().message.contains("todayd-pod:"));
        assert!(Invitation::parse("todayd-pod:{").is_err());
        let good = Invitation::new(nitro(), Some(Join::Password("4kTpXvRbNqWsYdH".into())));
        assert!(refused(&Invitation { version: 2, ..good.clone() }).contains("update the app"));
        assert!(refused(&Invitation { join: Some(Join::Password(String::new())), ..good.clone() }).contains("empty"));
        assert!(refused(&Invitation { join: Some(Join::Code("K7QM-4TXP".into())), ..good.clone() }).contains("password"));
        let named = |name: &str| Description { name: name.into(), address: format!("https://{name}.pods.todayd.example"), ..nitro() };
        assert!(refused(&Invitation { pod: named("Test/.."), ..good.clone() }).contains("name"));
        assert!(refused(&Invitation { pod: Description { address: "https://elsewhere.example".into(), ..nitro() }, ..good.clone() }).contains("address"));
        let with = |access: Access| Invitation { pod: Description { access, ..nitro() }, ..good.clone() };
        let Access::AwsNitro { host, prefix, images, devices, .. } = nitro().access else { unreachable!() };
        assert!(refused(&with(Access::AwsNitro { host: "100.64.100.103:7540".into(), control: None, prefix: prefix.clone(), images: images.clone(), devices: devices.clone() })).contains("host"));
        assert!(refused(&with(Access::AwsNitro { host, control: None, prefix, images: vec!["zz".into()], devices })).contains("measurements"));
        // An ordinary pod needs a pairing code or a token.
        let ordinary = Description::direct("https://home.tail.ts.net");
        assert!(refused(&Invitation::new(ordinary.clone(), None)).contains("pairing code"));
        assert!(refused(&Invitation::new(ordinary, Some(Join::Password("x".into())))).contains("pairing code"));
    }
}
