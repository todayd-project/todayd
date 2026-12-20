//! Which links in a note the app opens in the browser. No Tauri types.

/// The URL to hand to the browser for a link target from a note, or `None`
/// if it isn't a web or mail link. Only `http`, `https` and `mailto` are
/// opened, so a link in a note can never start a local program or open a
/// file. A bare `www.` address (which markdown shows as a link) gets
/// `https://`.
pub fn web_url(target: &str) -> Option<String> {
    let target = target.trim();
    if target.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = target.to_ascii_lowercase();
    if ["http://", "https://"].iter().any(|s| lower.starts_with(s) && lower.len() > s.len()) {
        return Some(target.to_string());
    }
    if lower.starts_with("mailto:") && target.len() > "mailto:".len() {
        return Some(target.to_string());
    }
    if lower.starts_with("www.") && target.len() > "www.".len() {
        return Some(format!("https://{target}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_web_and_mail_links() {
        assert_eq!(web_url("https://example.com/a?b=c").as_deref(), Some("https://example.com/a?b=c"));
        assert_eq!(web_url("HTTP://Example.com").as_deref(), Some("HTTP://Example.com"));
        assert_eq!(web_url(" mailto:me@example.com ").as_deref(), Some("mailto:me@example.com"));
        assert_eq!(web_url("www.example.com").as_deref(), Some("https://www.example.com"));
    }

    #[test]
    fn refuses_everything_else() {
        for target in [
            "",
            "https://",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "attachments/2026-10-18/a.png",
            "/usr/bin/foo",
            "ftp://example.com",
            "https://example.com/a b",
            "example.com",
        ] {
            assert_eq!(web_url(target), None, "{target}");
        }
    }
}
