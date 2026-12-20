//! What a mail's attachment holds, for the agent to read
//! (`read_mail_attachment`): a PDF as its text page by page, read by the
//! pod's `pdf-text` in a process of its own as a web page's PDF is; text
//! of any kind (plain, CSV, JSON, HTML, a calendar's invitation, a
//! contact, a message attached); Word, Excel and PowerPoint files as
//! their text; an image as itself. Anything else is named and left.
//!
//! An attachment is as hostile as its mail: anyone can send one. Nothing
//! here runs what it holds. An Office file is a zip whose parts are read
//! through `take` with a cap, so one that unpacks to far more than it
//! weighs stops there.

use std::io::Read as _;

use crate::agent::mail::Attachment;

/// The most of one part of an Office file that is unpacked.
const MAX_PART: u64 = 16 * 1024 * 1024;
/// The most parts of an Office file read (sheets, slides).
const MAX_PARTS: usize = 200;
/// The most an image may weigh to be looked at: the model takes no more.
const MAX_IMAGE: usize = 5 * 1024 * 1024;

/// An attachment, read.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    /// Its text in pages: a PDF's pages, a deck's slides, a workbook's
    /// sheets; one page for anything else.
    Pages { what: &'static str, pages: Vec<String> },
    /// An image the model can look at: its media type and bytes.
    Image { media: &'static str, bytes: Vec<u8> },
    /// Why it can't be read.
    Not(String),
}

/// What `attachment` holds. Blocks (a PDF is read by a process).
pub fn read(attachment: &Attachment, pdf: &dyn Fn(Vec<u8>) -> Result<Vec<String>, String>) -> Read {
    let bytes = &attachment.bytes;
    let name = attachment.name.to_lowercase();
    let ends = |exts: &[&str]| exts.iter().any(|e| name.ends_with(e));
    if bytes.starts_with(b"%PDF-") {
        return match pdf(bytes.clone()) {
            Ok(pages) if pages.iter().all(|p| p.trim().is_empty()) => Read::Not(format!("{} is a PDF with no text in it: scanned pages, which can't be read as text here.", attachment.name)),
            Ok(pages) => Read::Pages { what: "page", pages },
            Err(e) => Read::Not(format!("{} is a PDF that couldn't be read ({e}): it may have a password or be damaged.", attachment.name)),
        };
    }
    if let Some(ext) = crate::agent::web::image_kind(bytes) {
        if bytes.len() > MAX_IMAGE {
            return Read::Not(format!("{} is an image too large to look at (over 5 MB).", attachment.name));
        }
        let media = match ext {
            "jpg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            _ => "image/webp",
        };
        return Read::Image { media, bytes: bytes.clone() };
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return office(attachment);
    }
    if let Some(text) = &attachment.text {
        return Read::Pages { what: "page", pages: vec![text.clone()] };
    }
    // A part sent as `application/octet-stream`, or as `application/json`:
    // text when it is UTF-8 without a NUL.
    if !bytes.contains(&0) && let Ok(text) = std::str::from_utf8(bytes) {
        let text = if ends(&[".html", ".htm"]) { mail_parser::decoders::html::html_to_text(text) } else { text.to_owned() };
        return Read::Pages { what: "page", pages: vec![text] };
    }
    let kind = if attachment.kind.is_empty() { "a file" } else { attachment.kind.as_str() };
    Read::Not(format!("{} is {kind}, which can't be read here: a PDF, text (CSV, JSON, HTML, a calendar invitation, a contact), a Word, Excel or PowerPoint file, an attached message, or an image can.", attachment.name))
}

/// A Word, Excel or PowerPoint file's text, by what its zip holds.
fn office(attachment: &Attachment) -> Read {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(&attachment.bytes[..])) else {
        return Read::Not(format!("{} is a zip that couldn't be opened.", attachment.name));
    };
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(std::borrow::Cow::into_owned)).collect();
    let mut part = |path: &str| -> Option<String> {
        let entry = zip.by_name(path).ok()?;
        let mut text = String::new();
        entry.take(MAX_PART).read_to_string(&mut text).ok()?;
        Some(text)
    };
    if names.iter().any(|n| n == "word/document.xml") {
        let Some(xml) = part("word/document.xml") else { return unreadable(attachment) };
        return Read::Pages { what: "page", pages: vec![runs(&xml, "w:t", &["w:p"], &["w:tab"])] };
    }
    if names.iter().any(|n| n.starts_with("ppt/slides/slide")) {
        let mut slides: Vec<(usize, &String)> = names.iter().filter_map(|n| Some((n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?, n))).collect();
        slides.sort();
        let slides: Vec<String> = slides.iter().take(MAX_PARTS).map(|(_, n)| n.to_string()).collect();
        let pages = slides.iter().map(|n| part(n).map(|xml| runs(&xml, "a:t", &["a:p"], &[])).unwrap_or_default()).collect();
        return Read::Pages { what: "slide", pages };
    }
    if names.iter().any(|n| n == "xl/workbook.xml") {
        let shared: Vec<String> = part("xl/sharedStrings.xml").map(|xml| elements(&xml, "si").iter().map(|si| runs(si, "t", &[], &[])).collect()).unwrap_or_default();
        let titles: Vec<String> = part("xl/workbook.xml").map(|xml| tags(&xml, "sheet").iter().filter_map(|t| attr(t, "name")).collect()).unwrap_or_default();
        let mut sheets: Vec<(usize, &String)> = names.iter().filter_map(|n| Some((n.strip_prefix("xl/worksheets/sheet")?.strip_suffix(".xml")?.parse().ok()?, n))).collect();
        sheets.sort();
        let sheets: Vec<(usize, String)> = sheets.iter().take(MAX_PARTS).map(|(i, n)| (*i, n.to_string())).collect();
        let pages = sheets
            .iter()
            .map(|(i, n)| {
                let title = titles.get(i - 1).cloned().unwrap_or_else(|| format!("Sheet {i}"));
                format!("{}\n{}", unescape(&title), part(n).map(|xml| sheet(&xml, &shared)).unwrap_or_default())
            })
            .collect();
        return Read::Pages { what: "sheet", pages };
    }
    Read::Not(format!("{} is a zip, whose files can't be read here; ask me to add it to my journal, where its text, CSV, JSON and PDF files can be read.", attachment.name))
}

fn unreadable(attachment: &Attachment) -> Read {
    Read::Not(format!("{} couldn't be read: its contents are damaged.", attachment.name))
}

/// The start tags `<name …>` or `<name/>` in `xml`, each without its `<`
/// and `>`.
fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let open = format!("<{name}");
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        if after.starts_with([' ', '>', '/', '\t', '\n', '\r']) {
            let end = after.find('>').map_or(after.len(), |e| e);
            out.push(&rest[at + 1..at + open.len() + end]);
        }
        rest = after;
    }
    out
}

/// The value of attribute `name` in a start tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &tag[at..];
    Some(value[..value.find('"')?].to_owned())
}

/// The contents of each element `<name>…</name>` in `xml`.
fn elements<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        if !after.starts_with([' ', '>', '/', '\t', '\n', '\r']) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        if after[..gt].ends_with('/') {
            out.push("");
            rest = &after[gt + 1..];
            continue;
        }
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

/// The text of `xml`'s `text` elements in order, a line break after each
/// element named in `lines` ends and a tab for each in `tabs`.
fn runs(xml: &str, text: &str, lines: &[&str], tabs: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        let tag_end = rest[at..].find('>').map_or(rest.len(), |e| at + e);
        let tag = &rest[at + 1..tag_end];
        let name = tag.trim_start_matches('/').split([' ', '/', '\t', '\n', '\r']).next().unwrap_or("");
        rest = rest.get(tag_end + 1..).unwrap_or("");
        if tag.starts_with('/') {
            if lines.contains(&name) {
                out.push('\n');
            }
        } else if name == text && !tag.ends_with('/') {
            let end = rest.find(&format!("</{text}>")).unwrap_or(rest.len());
            out.push_str(&unescape(&rest[..end]));
            rest = &rest[end..];
        } else if tabs.contains(&name) {
            out.push('\t');
        }
    }
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    lines.join("\n").trim().to_owned()
}

/// A worksheet as rows of cells, a tab between them.
fn sheet(xml: &str, shared: &[String]) -> String {
    let mut rows = Vec::new();
    for row in elements(xml, "row") {
        let mut cells = Vec::new();
        let mut rest = row;
        while let Some(at) = rest.find("<c") {
            let after = &rest[at + 2..];
            if !after.starts_with([' ', '>', '/']) {
                rest = after;
                continue;
            }
            let gt = after.find('>').unwrap_or(after.len());
            let tag = &after[..gt];
            let (body, next) = if tag.ends_with('/') {
                ("", after.get(gt + 1..).unwrap_or(""))
            } else {
                let body = after.get(gt + 1..).unwrap_or("");
                let end = body.find("</c>").unwrap_or(body.len());
                (&body[..end], body.get(end + 4..).unwrap_or(""))
            };
            let value = elements(body, "v").first().map(|v| unescape(v)).unwrap_or_default();
            let cell = match attr(tag, "t").as_deref() {
                Some("s") => value.parse::<usize>().ok().and_then(|i| shared.get(i).cloned()).unwrap_or_default(),
                Some("inlineStr") => runs(body, "t", &[], &[]),
                _ => value,
            };
            cells.push(cell.replace(['\t', '\n'], " "));
            rest = next;
        }
        while cells.last().is_some_and(String::is_empty) {
            cells.pop();
        }
        if !cells.is_empty() {
            rows.push(cells.join("\t"));
        }
    }
    rows.join("\n")
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(end) = after.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..end];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn attached(name: &str, kind: &str, bytes: &[u8], text: Option<&str>) -> Attachment {
        Attachment { name: name.into(), kind: kind.into(), bytes: bytes.to_vec(), text: text.map(str::to_owned) }
    }

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn no_pdf(_: Vec<u8>) -> Result<Vec<String>, String> {
        Err("no reader".into())
    }

    #[test]
    fn a_pdf_is_its_pages_and_one_without_text_says_so() {
        let pdf = attached("papers.pdf", "application/pdf", b"%PDF-1.4 ...", None);
        let two = |_: Vec<u8>| Ok(vec!["Page one".to_owned(), "Page two".to_owned()]);
        assert_eq!(read(&pdf, &two), Read::Pages { what: "page", pages: vec!["Page one".into(), "Page two".into()] });
        let scanned = |_: Vec<u8>| Ok(vec![" ".to_owned(), String::new()]);
        assert!(matches!(read(&pdf, &scanned), Read::Not(why) if why.contains("scanned")));
        assert!(matches!(read(&pdf, &no_pdf), Read::Not(why) if why.contains("password")));
    }

    #[test]
    fn text_of_any_kind_is_read() {
        assert_eq!(read(&attached("a.csv", "text/csv", b"a,b\n1,2\n", Some("a,b\n1,2\n")), &no_pdf), Read::Pages { what: "page", pages: vec!["a,b\n1,2\n".into()] });
        // Sent as bytes of no stated kind: UTF-8 is text, HTML as text.
        assert_eq!(read(&attached("x.json", "application/octet-stream", b"{\"a\": 1}", None), &no_pdf), Read::Pages { what: "page", pages: vec!["{\"a\": 1}".into()] });
        let Read::Pages { pages, .. } = read(&attached("x.html", "application/octet-stream", b"<p>Hello <b>you</b></p>", None), &no_pdf) else { panic!() };
        assert!(pages[0].contains("Hello you") && !pages[0].contains('<'), "{pages:?}");
        assert!(matches!(read(&attached("x.bin", "application/octet-stream", b"\0\x01\x02", None), &no_pdf), Read::Not(why) if why.contains("can't be read here")));
    }

    #[test]
    fn an_image_is_looked_at_up_to_five_mb() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        assert!(matches!(read(&attached("a.png", "image/png", png, None), &no_pdf), Read::Image { media: "image/png", .. }));
        let mut big = png.to_vec();
        big.resize(MAX_IMAGE + 1, 0);
        assert!(matches!(read(&attached("a.png", "image/png", &big, None), &no_pdf), Read::Not(why) if why.contains("too large")));
    }

    #[test]
    fn word_powerpoint_and_excel_are_their_text() {
        let docx = zipped(&[("word/document.xml", "<w:document><w:body><w:p><w:r><w:t>Dear Pat,</w:t></w:r></w:p><w:p><w:r><w:t xml:space=\"preserve\">Due </w:t></w:r><w:r><w:tab/><w:t>Jan 15 &amp; later</w:t></w:r></w:p></w:body></w:document>")]);
        assert_eq!(read(&attached("a.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", &docx, None), &no_pdf), Read::Pages { what: "page", pages: vec!["Dear Pat,\nDue \tJan 15 & later".into()] });
        let pptx = zipped(&[("ppt/slides/slide10.xml", "<p:sld><a:p><a:r><a:t>Ten</a:t></a:r></a:p></p:sld>"), ("ppt/slides/slide2.xml", "<p:sld><a:p><a:r><a:t>Two</a:t></a:r></a:p><a:p><a:r><a:t>More</a:t></a:r></a:p></p:sld>")]);
        assert_eq!(read(&attached("a.pptx", "", &pptx, None), &no_pdf), Read::Pages { what: "slide", pages: vec!["Two\nMore".into(), "Ten".into()] });
        let xlsx = zipped(&[
            ("xl/workbook.xml", "<workbook><sheets><sheet name=\"Budget &amp; plan\" sheetId=\"1\"/></sheets></workbook>"),
            ("xl/sharedStrings.xml", "<sst><si><t>Rent</t></si><si><r><t>Fo</t></r><r><t>od</t></r></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\"><v>1200</v></c></row><row r=\"2\"><c r=\"A2\" t=\"s\"><v>1</v></c><c r=\"B2\"/><c r=\"C2\" t=\"inlineStr\"><is><t>weekly</t></is></c></row></sheetData></worksheet>"),
        ]);
        assert_eq!(read(&attached("a.xlsx", "", &xlsx, None), &no_pdf), Read::Pages { what: "sheet", pages: vec!["Budget & plan\nRent\t1200\nFood\t\tweekly".into()] });
        let other = zipped(&[("notes.txt", "hi")]);
        assert!(matches!(read(&attached("a.zip", "application/zip", &other, None), &no_pdf), Read::Not(why) if why.contains("a zip")));
    }
}
