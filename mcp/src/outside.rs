//! What the server reads from beyond the journal's folder, as the pod's
//! agent does: my calendar (`read_calendar`), the markets (`read_markets`)
//! and an image from the web kept for a post (`save_image`). Each goes
//! through the core's own code for it, the code a day's calendar and
//! markets sections fill by and the pod's agent fetches an image by, so
//! none takes an address but `save_image`, and that one only a public one
//! (the core's `fetch`).
//!
//! The rest of the server reads a line and writes a line; these three wait
//! on the network, on a runtime made for the call (`wait`).

use std::sync::{Arc, atomic::AtomicBool};

use serde_json::{Map, Value, json};
use todayd_core::{
    fetch,
    journal::Journal,
    secrets, settings,
    tools::{Context, calendar, stocks},
};

use crate::rpc::Server;

/// Who a site is told asks for an image, as the pod says it.
const USER_AGENT: &str = concat!("todayd/", env!("CARGO_PKG_VERSION"), " (a journal's agent reading a page for its owner)");

/// Runs `work` to its end on a runtime of its own.
fn wait<T>(work: impl Future<Output = T>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| format!("The network couldn't be used: {e}"))?;
    Ok(runtime.block_on(work))
}

/// The events in my calendars on the days `fields` ask for (`from`, `to`),
/// as a day's calendar section lists them. The calendars' secret addresses
/// are this computer's (`Server::secrets`), read here and given to no one:
/// the model names days, never an address.
pub fn calendar(server: &Server, fields: &Map<String, Value>, today: chrono::NaiveDate) -> Result<String, String> {
    let (from, to) = calendar::asked(fields, today)?;
    let Some(urls) = server.secrets.as_deref().and_then(|dir| secrets::get(dir, &calendar::addresses_secret())).filter(|urls| !urls.trim().is_empty()) else {
        return Err("No calendar is set up: its address is added in settings, under the calendar's settings.".into());
    };
    let days = wait(calendar::days(Context::new(None).http(), &urls, from, to))?.map_err(|e| {
        let why = e.to_string();
        // An address is a secret: one that doesn't read as an address is not said back, to the model or its maker.
        if urls.lines().map(str::trim).any(|line| !line.is_empty() && why.contains(line)) { "The calendar couldn't be read: an address saved for it isn't a web address; set it again in settings.".to_owned() } else { format!("The calendar couldn't be read: {why}") }
    })?;
    Ok(calendar::for_agent(&days))
}

/// The latest value and the day's change of the indices of my markets
/// section, or of the symbols `fields` name.
pub fn markets(journal: &Journal, fields: &Map<String, Value>) -> Result<String, String> {
    let symbols = stocks::asked(fields)?;
    // The section's own settings, or the symbols asked for in their place.
    let config = if symbols.is_empty() { settings::tool_config(journal.root(), "stocks") } else { json!({ "symbols": symbols }) };
    wait(stocks::quotes(Context::new(None).http(), &config))?.map_err(|e| format!("The markets couldn't be read: {e}"))
}

/// The address `given` as one an image may be fetched from, or why not: a
/// web address, http or https on the usual ports, and no private or
/// loopback address written out (`fetch::check_url`; a name's addresses
/// are checked as it resolves).
fn address(given: &str) -> Result<fetch::Url, String> {
    let given = given.trim();
    let with_scheme = if given.contains("://") { given.to_owned() } else { format!("https://{given}") };
    let mut url = fetch::Url::parse(&with_scheme).map_err(|_| format!("{given} isn't a web address"))?;
    fetch::check_url(&url, false).map_err(|why| format!("{given} can't be read: {why}"))?;
    url.set_fragment(None);
    Ok(url)
}

/// Saves the picture at the address `given` into `today`'s attachments,
/// and answers with the line that shows it in a post.
pub fn save_image(journal: &Journal, given: &str, today: &str) -> Result<String, String> {
    let url = address(given)?;
    // Never a loopback address: that is for the pod's tests' fake sites.
    let client = fetch::client(Arc::new(AtomicBool::new(false)), USER_AGENT);
    let (bytes, ext) = wait(fetch::image(&client, &url, fetch::MAX_IMAGE, false))??;
    keep(journal, today, &url, ext, &bytes)
}

/// Keeps an image's `bytes` in `today`'s attachments, named from its
/// address, beside any file of that name already there.
fn keep(journal: &Journal, today: &str, url: &fetch::Url, ext: &str, bytes: &[u8]) -> Result<String, String> {
    let stem = fetch::image_stem(url);
    let kept = journal.add_named_image(today, &format!("{stem}.{ext}"), bytes).map_err(|e| format!("The image couldn't be kept: {}", e.message))?;
    // `<!-- shown -->` draws the picture itself, not only its name (src/images.ts).
    Ok(format!("Saved. Put this line in your post where the image goes, as it is: ![{stem}]({}) <!-- shown -->", kept.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn server(secrets: bool) -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir(&root).unwrap();
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: None, secrets: secrets.then(|| dir.path().join("secrets")), thread: None, asked: None, changed: Default::default(), outside: Default::default(), meaning: None, python: false };
        (dir, server)
    }

    fn fields(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn today() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap()
    }

    // None of these reaches the network: each is refused before any request.

    #[test]
    fn the_calendar_takes_days_and_needs_the_addresses_saved_in_settings() {
        let (_dir, without) = server(false);
        let ask = |server: &Server, value: Value| calendar(server, &fields(value), today()).unwrap_err();
        assert!(ask(&without, json!({})).contains("takes from"));
        assert!(ask(&without, json!({ "from": "next friday" })).contains("isn't a date"));
        assert!(ask(&without, json!({ "from": "2026-11-09", "to": "2026-11-06" })).contains("from comes after to"));
        assert!(ask(&without, json!({ "from": "2026-11-01", "to": "2026-12-15" })).contains("At most 31 days"));
        assert!(ask(&without, json!({ "from": "2028-01-01" })).contains("within a year"));
        // No folder of secrets named (the server started by hand), or none saved in it.
        assert!(ask(&without, json!({ "from": "2026-11-06" })).contains("No calendar is set up"));
        let (dir, with) = server(true);
        assert!(ask(&with, json!({ "from": "2026-11-06" })).contains("No calendar is set up"));
        // An address saved that is no calendar's is refused by the calendar's own check, unfetched.
        fs::create_dir(dir.path().join("secrets")).unwrap();
        secrets::set(&dir.path().join("secrets"), &calendar::addresses_secret(), "not an address").unwrap();
        let refused = ask(&with, json!({ "from": "2026-11-06" }));
        assert!(refused.starts_with("The calendar couldn't be read: ") && !refused.contains("not an address"), "{refused}");
    }

    #[test]
    fn the_markets_take_symbols_never_an_address() {
        let (_dir, server) = server(false);
        let ask = |value: Value| markets(&server.journal, &fields(value)).unwrap_err();
        assert!(ask(json!({ "symbols": ["https://example.com/x"] })).contains("isn't a symbol"));
        assert!(ask(json!({ "symbols": ["../etc"] })).contains("isn't a symbol"));
        assert!(ask(json!({ "symbols": "^GSPC" })).contains("a list"));
        assert!(ask(json!({ "symbols": vec!["A"; 13] })).contains("At most 12"));
    }

    #[test]
    fn an_image_is_fetched_only_from_a_public_address() {
        let (_dir, server) = server(false);
        let refused = |given: &str| save_image(&server.journal, given, "2026-11-05").unwrap_err();
        for given in ["http://127.0.0.1/a.png", "http://[::1]/a.png", "http://10.0.0.1/a.png", "http://192.168.1.1/a.png", "http://169.254.169.254/latest/meta-data/", "http://100.100.100.100/a.png", "http://2130706433/a.png", "https://example.com:8443/a.png", "https://user:pw@example.com/a.png", "file:///etc/passwd", "ftp://example.com/a.png"] {
            assert!(refused(given).contains("can't be read"), "{given}: {}", refused(given));
        }
        assert!(refused("not an address").contains("isn't a web address"));
        // A name that points at this computer is refused once it resolves.
        let local = refused("http://localhost/a.png");
        assert!(local.contains("isn't at a public address"), "{local}");
        assert_eq!(fs::read_dir(server.journal.root()).unwrap().count(), 0);
    }

    #[test]
    fn an_image_is_kept_in_todays_attachments_beside_one_of_its_name() {
        let (_dir, server) = server(false);
        let url = address("https://pictures.example/2026/the%20loaf.final.PNG?w=800#top").unwrap();
        assert_eq!(url.as_str(), "https://pictures.example/2026/the%20loaf.final.PNG?w=800");
        // The smallest PNG: its signature and header are what tells its kind.
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89";
        let said = keep(&server.journal, "2026-11-05", &url, "png", png).unwrap();
        assert_eq!(said, "Saved. Put this line in your post where the image goes, as it is: ![the-20loaf-final](attachments/2026-11-05/the-20loaf-final.png) <!-- shown -->");
        assert_eq!(fs::read(server.journal.root().join("attachments/2026-11-05/the-20loaf-final.png")).unwrap(), png);
        // The same picture again is the file already there; another of its name goes beside it, and the first is never written over.
        assert_eq!(keep(&server.journal, "2026-11-05", &url, "png", png).unwrap(), said);
        let other = [&png[..], &[0u8][..]].concat();
        assert!(keep(&server.journal, "2026-11-05", &url, "png", &other).unwrap().contains("(attachments/2026-11-05/the-20loaf-final-2.png)"));
        assert_eq!(fs::read(server.journal.root().join("attachments/2026-11-05/the-20loaf-final.png")).unwrap(), png);
        // What isn't an image is not kept, whatever it is called.
        assert!(keep(&server.journal, "2026-11-05", &url, "png", b"<html>").unwrap_err().contains("couldn't be kept"));
    }
}
