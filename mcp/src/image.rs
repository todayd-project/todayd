//! An image of the journal, given to the model as an image: the photos and
//! screenshots that entries link to (`attachments/<day>/<name>`).

use base64::Engine;
use image::{GenericImageView, ImageFormat, imageops::FilterType};
use serde_json::{Value, json};
use todayd_core::{attachments, journal::Journal};

/// The longest edge sent: the model sees no more than this (a larger
/// image is scaled down on its side anyway), and fewer pixels are fewer
/// tokens of the conversation.
const LONGEST: u32 = 1568;

/// The most bytes sent as they are; a larger image is made again as a
/// JPEG. Under the clients' 5 MB once base64 has added its third.
const MOST_BYTES: usize = 3_500_000;

/// The content of the tool's answer: the image, and a line naming it.
pub fn read(journal: &Journal, link: &str) -> Result<Value, String> {
    let link = link.trim();
    // A link as the day writes it, `%20` for a space, or already plain.
    let path = attachments::percent_decode(link).unwrap_or_else(|| link.to_owned());
    let (bytes, content_type) = journal.image(&path).map_err(|e| match e.kind {
        "not_found" => format!("No image at {path}."),
        _ => format!("{path}: {}", e.message),
    })?;
    if content_type == "image/svg+xml" {
        // Text already, and not an image the model takes.
        let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not readable SVG."))?;
        return Ok(json!([{ "type": "text", "text": format!("{path} is an SVG drawing, as written:\n{text}") }]));
    }
    let (bytes, content_type, note) = fitted(bytes, content_type).map_err(|e| format!("{path}: {e}"))?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(json!([
        { "type": "text", "text": format!("{path}{note}") },
        { "type": "image", "data": data, "mimeType": content_type },
    ]))
}

/// The image as it is when it is small enough, else scaled to `LONGEST`
/// and made a JPEG; with a few words on what was done to it.
fn fitted(bytes: Vec<u8>, content_type: &'static str) -> Result<(Vec<u8>, &'static str, String), String> {
    let decoded = image::load_from_memory(&bytes).map_err(|e| format!("not an image that can be read ({e})"))?;
    let (width, height) = decoded.dimensions();
    if width.max(height) <= LONGEST && bytes.len() <= MOST_BYTES {
        return Ok((bytes, content_type, format!(" ({width}×{height})")));
    }
    let scaled = if width.max(height) > LONGEST { decoded.resize(LONGEST, LONGEST, FilterType::Lanczos3) } else { decoded };
    let mut out = std::io::Cursor::new(Vec::new());
    scaled.to_rgb8().write_to(&mut out, ImageFormat::Jpeg).map_err(|e| format!("could not be scaled ({e})"))?;
    let (w, h) = scaled.dimensions();
    Ok((out.into_inner(), "image/jpeg", format!(" ({width}×{height}, sent at {w}×{h})")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(width, height).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn put(journal: &Journal, path: &str, bytes: &[u8]) {
        let path = journal.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_small_image_is_sent_as_it_is_found_by_its_link() {
        let (_dir, journal) = journal();
        let bytes = png(40, 30);
        put(&journal, "attachments/2026-11-22/my photo.png", &bytes);
        let content = read(&journal, "attachments/2026-11-22/my%20photo.png").unwrap();
        assert_eq!(content[0]["text"], "attachments/2026-11-22/my photo.png (40×30)");
        assert_eq!(content[1]["mimeType"], "image/png");
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap(), bytes);
    }

    #[test]
    fn a_large_image_is_scaled_down_as_a_jpeg() {
        let (_dir, journal) = journal();
        put(&journal, "attachments/2026-11-22/wide.png", &png(3000, 1500));
        let content = read(&journal, "attachments/2026-11-22/wide.png").unwrap();
        assert_eq!(content[0]["text"], "attachments/2026-11-22/wide.png (3000×1500, sent at 1568×784)");
        assert_eq!(content[1]["mimeType"], "image/jpeg");
        let sent = base64::engine::general_purpose::STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&sent).unwrap().dimensions(), (1568, 784));
    }

    #[test]
    fn what_is_not_an_image_of_the_journal_is_refused() {
        let (dir, journal) = journal();
        put(&journal, "notes.md", b"text");
        fs::write(dir.path().parent().unwrap().join("outside.png"), png(2, 2)).ok();
        for link in ["attachments/2026-11-22/none.png", "notes.md", "../outside.png", "/etc/passwd", ""] {
            assert!(read(&journal, link).is_err(), "{link}");
        }
    }
}
