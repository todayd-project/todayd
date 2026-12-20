//! The photos guide's tool: looks at an image I added to a day (the
//! developer, 2026-11-05: "agent can't open and read photos. they should
//! when asked"). The model is given the image itself, as an image block in
//! the tool's result.
//!
//! The path is the link's, as the day has it
//! (`attachments/2026-11-05/IMG_1.jpg`), and is checked word by word: the
//! attachments folder, a day's folder named by a real date up to today, and
//! one file name with an image's extension; nothing else reaches the store.
//! Read only, through the journal's store, like the days.

use std::io;

use base64::Engine;
use chrono::NaiveDate;
use serde_json::{Value, json};
use todayd_core::attachments;

use super::{Lands, Bounds, Checked, Tool, day_words, fields, object, text};
use crate::server::PodJournal;

/// The most an image may weigh: the model takes no more (Anthropic's 5 MB).
const MAX_BYTES: usize = 5 * 1024 * 1024;

pub struct ViewImage;

#[derive(Debug, PartialEq, Eq)]
pub struct ImageCall {
    /// `attachments/<date>/<name>`, checked.
    path: String,
    name: String,
    date: NaiveDate,
    today: NaiveDate,
    media: &'static str,
}

/// The media type the model takes for a file name's extension; `None` for
/// any other (an SVG is text, not a picture to it).
fn media_type(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

impl Tool for ViewImage {
    fn name(&self) -> &'static str {
        "view_image"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Looks at a photo or image I added to my journal, given its path as the day's markdown links it (attachments/YYYY-MM-DD/name.jpg). You see the image itself. Read only."
    }

    fn input(&self) -> Value {
        object(json!({ "path": { "type": "string", "description": "The image's path as in its link: attachments/YYYY-MM-DD/name.jpg" } }), &["path"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let path = text(fields(input, &["path"], self.name())?, "path").ok_or("view_image takes the image's path")?;
        // A link may be percent-encoded (spaces as %20).
        let path = attachments::percent_decode(path).unwrap_or_else(|| path.to_owned());
        let refuse = || format!("{path} isn't an image in the journal: the path is attachments/YYYY-MM-DD/name, as the image's link has it");
        let parts: Vec<&str> = path.split('/').collect();
        let [folder, date, name] = parts.as_slice() else { return Err(refuse()) };
        if *folder != attachments::FOLDER || name.is_empty() || name.starts_with('.') || name.contains('\\') || name.contains('\0') {
            return Err(refuse());
        }
        let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok().filter(|d| d.format("%Y-%m-%d").to_string() == *date).ok_or_else(refuse)?;
        if date > bounds.today {
            return Err(refuse());
        }
        let media = media_type(name).ok_or_else(|| format!("{name} isn't a photo you can look at: only JPEG, PNG, GIF and WebP images"))?;
        Ok(Box::new(ImageCall { path: format!("{}/{}/{name}", attachments::FOLDER, date.format("%Y-%m-%d")), name: (*name).to_owned(), date, today: bounds.today, media }))
    }
}

impl ImageCall {
    fn bytes(&self, journal: &PodJournal) -> io::Result<Result<Vec<u8>, String>> {
        Ok(match journal.store.read(&self.path)? {
            None => Err(format!("There is no image {} in the journal.", self.path)),
            Some((bytes, _)) if bytes.len() > MAX_BYTES => Err(format!("{} is too large to look at (over 5 MB).", self.name)),
            Some((bytes, _)) => Ok(bytes),
        })
    }
}

impl Checked for ImageCall {
    fn label(&self) -> String {
        format!("looked at a photo from {}", day_words(self.date, self.today))
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        Ok(match self.bytes(journal)? {
            Ok(_) => format!("{} is an image.", self.name),
            Err(why) => why,
        })
    }

    fn run_content(&self, journal: &PodJournal) -> io::Result<Result<Value, String>> {
        Ok(self.bytes(journal)?.and_then(|bytes| {
            // Small, whatever the file weighs (`for_model` says why).
            let (bytes, media) = crate::agent::images::for_model(bytes, self.media)?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            Ok(json!([
                { "type": "image", "source": { "type": "base64", "media_type": media, "data": data } },
                { "type": "text", "text": format!("{} ({})", self.name, self.path) },
            ]))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tools::tests::bounds;

    #[test]
    fn only_an_image_in_a_days_attachments_up_to_today() {
        let b = bounds(&["photos"]);
        let ok = |path: &str| ViewImage.check(&json!({ "path": path }), &b).map(|_| ());
        assert!(ok("attachments/2026-11-05/IMG_1.jpg").is_ok());
        assert!(ok("attachments/2026-11-01/shot%201.PNG").is_ok());
        for bad in [
            "../agent/secrets.json",
            "attachments/../agent/secrets.json",
            "attachments/2026-11-05/../../x.jpg",
            "/etc/passwd.jpg",
            "attachments/2026-11-06/later.jpg",
            "attachments/2026-1-5/x.jpg",
            "attachments/2026-11-05/x/y.jpg",
            "attachments/2026-11-05/.hidden.jpg",
            "2026-11-05.md",
            "attachments/2026-11-05/drawing.svg",
            "attachments/2026-11-05/notes.txt",
        ] {
            assert!(ok(bad).is_err(), "{bad}");
        }
        assert!(ViewImage.check(&json!({ "path": "attachments/2026-11-05/a.jpg", "more": 1 }), &b).is_err());
    }
}
