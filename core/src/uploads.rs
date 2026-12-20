//! Files for the agent (docs/epics/done/uploads.md): a file that isn't a photo,
//! added to a day, kept on the pod and never in the journal. Here is what
//! the app and the pod share: which kinds are taken, told by a file's
//! bytes, and the line that names an upload in a day.
//!
//! The line is a markdown link the app draws as a chip:
//! `[keep.zip](upload:7f3a9c21) <!-- 48 MB -->`. Its address is the
//! upload's id on the pod; the comment is its size, for the chip.

use serde::{Deserialize, Serialize};

/// The largest file taken: what the pod takes in one request.
pub const MAX_SIZE: usize = 64 << 20;
/// How long the pod keeps an upload.
pub const KEPT_DAYS: u64 = 30;
/// The scheme of an upload's link.
pub const SCHEME: &str = "upload:";

/// What a file is, told by its bytes; its name only tells a CSV from other
/// text, which changes how it is described, not whether it is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Json,
    Csv,
    Pdf,
    Zip,
}

/// What is taken, for a refusal's sentence.
pub const KINDS: &str = "text, JSON, CSV and PDF files, and a zip of them";

impl Kind {
    /// The kind of a file with these bytes, or `None` for one that isn't
    /// taken: anything that isn't a PDF or a zip by its first bytes, or
    /// text in UTF-8 without a NUL. So a program named `notes.txt` is
    /// refused, and text named `tool.exe` is text.
    pub fn of(name: &str, bytes: &[u8]) -> Option<Kind> {
        if bytes.starts_with(b"%PDF-") {
            return Some(Kind::Pdf);
        }
        // A zip's first entry, or an empty zip's end record.
        if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
            return Some(Kind::Zip);
        }
        if bytes.is_empty() || bytes.contains(&0) {
            return None;
        }
        let text = std::str::from_utf8(bytes).ok()?;
        let start = text.trim_start_matches('\u{feff}').trim_start();
        if (start.starts_with('{') || start.starts_with('[')) && serde_json::from_str::<serde::de::IgnoredAny>(start).is_ok() {
            return Some(Kind::Json);
        }
        let lower = name.to_lowercase();
        Some(if lower.ends_with(".csv") || lower.ends_with(".tsv") { Kind::Csv } else { Kind::Text })
    }

    pub fn word(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Json => "JSON",
            Kind::Csv => "CSV",
            Kind::Pdf => "PDF",
            Kind::Zip => "zip",
        }
    }
}

/// An upload as the pod keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    /// Its id on the pod: lowercase hex.
    pub id: String,
    /// The file's name as it was added, made safe for a link.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    pub kind: Kind,
    /// When it was added, Unix seconds.
    pub added: u64,
    /// The link in Gmail of the mail it came from, for an attachment the
    /// agent kept (`read_mail_attachment`): read, it is mail, and holds a
    /// run to what one that read mail may do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_mail: Option<String>,
}

impl Upload {
    /// The line that names it in a day.
    pub fn markdown(&self) -> String {
        format!("[{}]({SCHEME}{}) <!-- {} -->", self.name, self.id, size_label(self.size))
    }
}

/// A file's name as a link's text can carry it: its last path part,
/// without the characters that would end the link or the line.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = last.chars().map(|c| if c.is_control() || matches!(c, '[' | ']' | '(' | ')' | '<' | '>') { '_' } else { c }).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { "file".into() } else { cleaned.chars().take(120).collect() }
}

/// Whether `id` is an upload's id: what keeps an id from being a path.
pub fn is_id(id: &str) -> bool {
    (8..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A size as the chip says it: `812 B`, `14 KB`, `4.2 MB`.
pub fn size_label(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => {
            let tenths = (bytes * 10).div_ceil(1_048_576);
            if tenths >= 100 { format!("{} MB", tenths.div_ceil(10)) } else { format!("{}.{} MB", tenths / 10, tenths % 10) }
        }
    }
}

/// An upload's link found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    pub name: String,
}

/// The uploads `text` links, in order: every `[name](upload:id)`.
pub fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    let mut rest = text;
    let open = format!("]({SCHEME}");
    while let Some(at) = rest.find(&open) {
        let (before, after) = (&rest[..at], &rest[at + open.len()..]);
        rest = after;
        let Some(end) = after.find(')') else { continue };
        let id = &after[..end];
        // The name runs back to the `[` on the same line.
        let line = before.rsplit('\n').next().unwrap_or(before);
        let Some(start) = line.rfind('[') else { continue };
        if is_id(id) {
            found.push(Link { id: id.to_owned(), name: line[start + 1..].to_owned() });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_told_by_the_bytes_not_the_name() {
        assert_eq!(Kind::of("notes.txt", b"hello\n"), Some(Kind::Text));
        assert_eq!(Kind::of("tool.exe", "plain words, 한글".as_bytes()), Some(Kind::Text));
        assert_eq!(Kind::of("data.csv", b"a,b\n1,2\n"), Some(Kind::Csv));
        assert_eq!(Kind::of("anything", b" {\"a\": [1, 2]}\n"), Some(Kind::Json));
        assert_eq!(Kind::of("list.json", b"[1, 2"), Some(Kind::Text), "JSON that doesn't parse is text");
        assert_eq!(Kind::of("paper.txt", b"%PDF-1.7\n\x00\xff"), Some(Kind::Pdf));
        assert_eq!(Kind::of("keep", b"PK\x03\x04\x14\x00"), Some(Kind::Zip));
        // Binaries, whatever they are called.
        assert_eq!(Kind::of("notes.txt", b"\x7fELF\x02\x01\x01\x00"), None);
        assert_eq!(Kind::of("notes.txt", b"MZ\x90\x00\x03"), None);
        assert_eq!(Kind::of("photo.txt", b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(Kind::of("latin.txt", b"caf\xe9"), None, "not UTF-8");
        assert_eq!(Kind::of("nul.txt", b"a\x00b"), None);
        assert_eq!(Kind::of("empty.txt", b""), None);
    }

    #[test]
    fn a_line_names_an_upload_and_is_found_again() {
        let upload = Upload { id: "7f3a9c21".into(), name: "keep-takeout.zip".into(), size: 48 << 20, kind: Kind::Zip, added: 0, from_mail: None };
        assert_eq!(upload.markdown(), "[keep-takeout.zip](upload:7f3a9c21) <!-- 48 MB -->");
        let text = format!("see {} and ![p](attachments/a.png)\n[web](https://x.org) [b.csv](upload:00ff00ff)\n[bad](upload:../x)", upload.markdown());
        assert_eq!(links(&text), [Link { id: "7f3a9c21".into(), name: "keep-takeout.zip".into() }, Link { id: "00ff00ff".into(), name: "b.csv".into() }]);
    }

    #[test]
    fn names_and_sizes_as_a_link_carries_them() {
        assert_eq!(safe_name("/home/me/My [notes] (1).txt"), "My _notes_ _1_.txt");
        assert_eq!(safe_name("C:\\x\\a.csv"), "a.csv");
        assert_eq!(safe_name("  "), "file");
        assert_eq!(size_label(812), "812 B");
        assert_eq!(size_label(13_500), "14 KB");
        assert_eq!(size_label(4_400_000), "4.2 MB");
        assert_eq!(size_label(48 << 20), "48 MB");
        assert!(is_id("7f3a9c21") && !is_id("7F3A9C21") && !is_id("../../etc") && !is_id("abc"));
    }
}
