//! What an upload holds, worked out by code and said in words for the
//! model (docs/epics/done/uploads.md, UP-2): counts, shapes and a few samples,
//! never a whole large file. No model is asked here; the agent's reply
//! starts from this text.

use std::{collections::BTreeMap, fmt::Write};

use serde_json::Value;
use todayd_core::uploads::{self as core, Kind, Upload};

use super::{
    Place,
    unpack::{self, Item, PdfText, Unpacked},
};

/// The most JSON files whose shape is read, and the most of each.
const MOST_JSON: usize = 5_000;
const MOST_OF_JSON: usize = 2 << 20;
/// The most of a sample shown.
const SAMPLE: usize = 1_200;
/// The most keys, folders and kinds listed.
const MOST_LISTED: usize = 40;

/// What upload `id` holds, in words for the model. Lays it out first.
pub fn look<'a>(at: impl Into<Place<'a>>, upload: &Upload, pdf: PdfText) -> std::io::Result<String> {
    let at = at.into();
    let _held = unpack::hold(at.dir, &upload.id);
    let unpacked = unpack::unpacked(at, &upload.id, pdf)?;
    let read = |item: &Item, most: usize| unpack::read(at.dir, &upload.id, &unpacked, &item.path, 0, most).map(|(bytes, _)| bytes).unwrap_or_default();
    Ok(describe(upload, &unpacked, &read))
}

/// `look`'s words, from what was laid out and a way to read it.
pub fn describe(upload: &Upload, unpacked: &Unpacked, read: &dyn Fn(&Item, usize) -> Vec<u8>) -> String {
    let mut text = format!("{} ({}): a {} file, {}.\n", upload.name, upload.id, upload.kind.word(), core::size_label(upload.size));
    if upload.kind == Kind::Zip {
        zip(&mut text, unpacked);
    }
    for name in &unpacked.unread_pdfs {
        let _ = writeln!(text, "{name}: a PDF whose text couldn't be read (scanned pages, a password, or damage).");
    }
    let of = |kind: Kind| unpacked.files.iter().filter(move |f| f.kind == kind).collect::<Vec<_>>();
    let json = of(Kind::Json);
    if !json.is_empty() {
        shapes(&mut text, &json, read);
    }
    let alone = upload.kind != Kind::Zip;
    for (kind, most) in [(Kind::Csv, 3), (Kind::Text, 2), (Kind::Pdf, 2)] {
        let files = of(kind);
        for item in files.iter().take(if alone { 1 } else { most }) {
            sample(&mut text, item, read);
        }
    }
    text
}

fn zip(text: &mut String, unpacked: &Unpacked) {
    let mut kinds: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    let mut folders: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &unpacked.files {
        let entry = kinds.entry(item.kind.word()).or_default();
        *entry = (entry.0 + 1, entry.1 + item.size);
        *folders.entry(item.path.rsplit_once('/').map_or("(top)", |(folder, _)| folder)).or_default() += 1;
    }
    if unpacked.files.is_empty() {
        text.push_str("It holds no file of a kind that can be read (text, JSON, CSV, PDF).\n");
    } else {
        let said: Vec<String> = kinds.iter().map(|(kind, (count, size))| format!("{count} {kind} ({})", core::size_label(*size))).collect();
        let _ = writeln!(text, "Files that can be read: {}.", said.join(", "));
        let said: Vec<String> = folders.iter().take(MOST_LISTED).map(|(folder, count)| format!("{folder}/ {count}")).collect();
        let more = if folders.len() > MOST_LISTED { format!(", and {} more folders", folders.len() - MOST_LISTED) } else { String::new() };
        let _ = writeln!(text, "By folder: {}{more}.", said.join(", "));
    }
    if !unpacked.left_out.is_empty() {
        let total: usize = unpacked.left_out.values().sum();
        let mut by: Vec<(&String, &usize)> = unpacked.left_out.iter().collect();
        by.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let said: Vec<String> = by.iter().take(MOST_LISTED).map(|(ending, count)| format!("{count} {ending}")).collect();
        let _ = writeln!(text, "{total} files of other kinds were left out and can't be used (photos, recordings and every other binary): {}.", said.join(", "));
    }
    if unpacked.unsafe_paths > 0 {
        let _ = writeln!(text, "{} entries were skipped: their paths pointed outside the zip.", unpacked.unsafe_paths);
    }
    if unpacked.too_large > 0 {
        let _ = writeln!(text, "{} entries were skipped as too large.", unpacked.too_large);
    }
    if unpacked.cut {
        text.push_str("Unpacking stopped at the limit on a zip's content: the rest wasn't read.\n");
    }
}

/// What is known of one key over the records that have it.
#[derive(Default)]
struct Key {
    present: usize,
    types: BTreeMap<&'static str, usize>,
    /// For a true-or-false key: how often true. Else: how often not empty.
    truthy: usize,
}

/// The JSON files' shape: the keys of their records, how many have each,
/// of which type, and how many are true or not empty; then one record.
fn shapes(text: &mut String, files: &[&Item], read: &dyn Fn(&Item, usize) -> Vec<u8>) {
    let mut keys: BTreeMap<String, Key> = BTreeMap::new();
    let (mut records, mut others, mut read_files) = (0usize, 0usize, 0usize);
    let mut first: Option<String> = None;
    for item in files.iter().take(MOST_JSON) {
        if item.size > MOST_OF_JSON as u64 {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&read(item, MOST_OF_JSON)) else { continue };
        read_files += 1;
        // A file is one record, or a list of them.
        let list = match value {
            Value::Array(list) => list,
            other => vec![other],
        };
        for record in list {
            let Value::Object(fields) = &record else {
                others += 1;
                continue;
            };
            records += 1;
            for (name, value) in fields {
                let key = keys.entry(name.clone()).or_default();
                key.present += 1;
                let (kind, truthy) = match value {
                    Value::Null => ("null", false),
                    Value::Bool(b) => ("true/false", *b),
                    Value::Number(_) => ("number", true),
                    Value::String(s) => ("text", !s.trim().is_empty()),
                    Value::Array(a) => ("list", !a.is_empty()),
                    Value::Object(o) => ("object", !o.is_empty()),
                };
                *key.types.entry(kind).or_default() += 1;
                key.truthy += usize::from(truthy);
            }
            if first.is_none() {
                first = Some(format!("{} holds:\n{}", item.path, cut(&serde_json::to_string_pretty(&record).unwrap_or_default(), SAMPLE)));
            }
        }
    }
    let (files_said, hold) = if files.len() == 1 { ("The JSON file".to_owned(), "holds") } else { (format!("The {} JSON files", files.len()), "hold") };
    let not_all = if read_files < files.len() { format!(" ({read_files} of them read)") } else { String::new() };
    if records == 0 {
        let _ = writeln!(text, "{files_said}{not_all} {hold} no records with named fields ({others} other values).");
    } else {
        let _ = writeln!(text, "{files_said}{not_all} {hold} {records} records. Their fields (in how many records; type; how many true, or not empty):");
        let mut by: Vec<(&String, &Key)> = keys.iter().collect();
        by.sort_by(|a, b| b.1.present.cmp(&a.1.present).then(a.0.cmp(b.0)));
        for (name, key) in by.iter().take(MOST_LISTED) {
            let types: Vec<&str> = key.types.keys().copied().collect();
            let truthy = if key.types.contains_key("true/false") { format!("true in {}", key.truthy) } else { format!("not empty in {}", key.truthy) };
            let _ = writeln!(text, "- {name}: in {}; {}; {truthy}", key.present, types.join(" or "));
        }
        if by.len() > MOST_LISTED {
            let _ = writeln!(text, "- and {} more fields", by.len() - MOST_LISTED);
        }
    }
    if let Some(first) = first {
        let _ = writeln!(text, "One record, {first}");
    }
}

/// The start of a CSV, a text or a PDF's text, with its size in lines.
fn sample(text: &mut String, item: &Item, read: &dyn Fn(&Item, usize) -> Vec<u8>) {
    // Lines are counted over the whole file when it is small enough to read.
    let whole = read(item, 8 << 20);
    let all = String::from_utf8_lossy(&whole);
    let lines = all.lines().count();
    let counted = if (whole.len() as u64) < item.size { format!("more than {lines} lines") } else { format!("{lines} lines") };
    let what = match item.kind {
        Kind::Csv => {
            let header = all.lines().next().unwrap_or_default();
            format!("a CSV of {} rows under its header ({counted}); its columns: {}", lines.saturating_sub(1), cut(header, 400))
        }
        Kind::Pdf => format!("a PDF's text, {} pages, {} of text", item.pages.unwrap_or(0), core::size_label(item.size)),
        _ => format!("text, {counted}, {}", core::size_label(item.size)),
    };
    let shown: Vec<&str> = all.lines().take(if item.kind == Kind::Csv { 6 } else { 15 }).collect();
    let _ = writeln!(text, "{}: {what}. It starts:\n{}", item.path, cut(&shown.join("\n"), SAMPLE));
}

/// `text` cut to at most `most` bytes, at a character, saying so.
fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (cut)", &text[..end])
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::super::{add, tests::zip_of};
    use super::*;

    fn no_pdf(_: Vec<u8>) -> Result<Vec<String>, String> {
        Err("no reader".into())
    }

    #[test]
    fn a_keep_export_is_described_by_its_notes_fields() {
        let dir = TempDir::new().unwrap();
        let note = |title: &str, archived: bool, trashed: bool, labels: &str, attachments: &str| format!("{{\"title\": \"{title}\", \"textContent\": \"text of {title}\", \"isArchived\": {archived}, \"isTrashed\": {trashed}, \"labels\": {labels}, \"attachments\": {attachments}, \"createdTimestampUsec\": 1614850000000000}}");
        let notes = [note("a", false, false, "[{\"name\": \"Home\"}]", "[]"), note("b", true, false, "[]", "[{\"filePath\": \"x.jpg\"}]"), note("c", false, true, "[]", "[]")];
        let zip = zip_of(&[("Takeout/Keep/a.json", notes[0].as_bytes()), ("Takeout/Keep/b.json", notes[1].as_bytes()), ("Takeout/Keep/c.json", notes[2].as_bytes()), ("Takeout/Keep/x.jpg", b"\xff\xd8\xff\xe0"), ("Takeout/Keep/rec.3gp", b"\x00\x00\x00\x18ftyp")]);
        let upload = add(dir.path(), "takeout.zip", &zip).unwrap().unwrap();
        let text = look(dir.path(), &upload, &no_pdf).unwrap();
        assert!(text.contains("Files that can be read: 3 JSON"), "{text}");
        assert!(text.contains("By folder: Takeout/Keep/ 3."), "{text}");
        assert!(text.contains("2 files of other kinds were left out") && text.contains("1 .jpg") && text.contains("1 .3gp"), "{text}");
        assert!(text.contains("The 3 JSON files hold 3 records."), "{text}");
        assert!(text.contains("- isArchived: in 3; true/false; true in 1"), "{text}");
        assert!(text.contains("- isTrashed: in 3; true/false; true in 1"), "{text}");
        assert!(text.contains("- labels: in 3; list; not empty in 1"), "{text}");
        assert!(text.contains("- attachments: in 3; list; not empty in 1"), "{text}");
        assert!(text.contains("One record, Takeout/Keep/a.json holds:") && text.contains("\"title\": \"a\""), "{text}");
        // Bounded, whatever the zip holds.
        assert!(text.len() < 8_000);
    }

    #[test]
    fn a_csv_a_text_and_a_list_of_records_are_described() {
        let dir = TempDir::new().unwrap();
        let csv = add(dir.path(), "spend.csv", b"month,total\njan,10\nfeb,12\n").unwrap().unwrap();
        let text = look(dir.path(), &csv, &no_pdf).unwrap();
        assert!(text.starts_with(&format!("spend.csv ({}): a CSV file, 26 B.", csv.id)), "{text}");
        assert!(text.contains("a CSV of 2 rows under its header (3 lines); its columns: month,total") && text.contains("jan,10"), "{text}");
        let long = "line\n".repeat(5_000);
        let notes = add(dir.path(), "notes.txt", long.as_bytes()).unwrap().unwrap();
        let text = look(dir.path(), &notes, &no_pdf).unwrap();
        assert!(text.contains("text, 5000 lines") && text.len() < 2_000, "{text}");
        let list = add(dir.path(), "all.json", b"[{\"a\": 1, \"done\": true}, {\"a\": 2, \"done\": false}, 7]").unwrap().unwrap();
        let text = look(dir.path(), &list, &no_pdf).unwrap();
        assert!(text.contains("The JSON file holds 2 records."), "{text}");
        assert!(text.contains("- done: in 2; true/false; true in 1"), "{text}");
    }
}
