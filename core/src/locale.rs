//! The app's words in another language, for what Rust words itself (an
//! image's native menu, a day's row in counts: `daystats`). The catalog is the page's (`src/i18n.tsx`), one file
//! for both: `locales/ko.json`, the English text as the key. A text with no
//! line in it stays English, which is how a word that reads better in English
//! is left alone.

use std::{collections::HashMap, sync::OnceLock};

const KO: &str = include_str!("../locales/ko.json");

fn korean() -> &'static HashMap<String, String> {
    static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(KO).expect("locales/ko.json is a map of text to text"))
}

/// `text` in `language` (`ko`; anything else is English): the catalog's line for it, or the text itself.
pub fn t<'a>(language: &str, text: &'a str) -> &'a str {
    if language != "ko" {
        return text;
    }
    korean().get(text).map_or(text, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `{placeholders}` of a line, without a particle asked after one (`{name:을/를}`), sorted.
    fn placeholders(line: &str) -> Vec<String> {
        let mut found: Vec<String> = line.split('{').skip(1).filter_map(|rest| rest.split_once('}')).map(|(inside, _)| inside.split(':').next().unwrap_or("").to_string()).filter(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')).collect();
        found.sort();
        found.dedup();
        found
    }

    #[test]
    fn a_text_without_a_line_stays_english_and_english_is_never_looked_up() {
        assert_eq!(t("ko", "A text no catalog will ever hold"), "A text no catalog will ever hold");
        assert_eq!(t("en", "Open"), "Open");
        assert_eq!(t("ko", "Open"), "열기");
    }

    #[test]
    fn every_line_keeps_its_texts_placeholders_and_says_something() {
        for (text, line) in korean() {
            assert!(!line.trim().is_empty(), "{text:?} has an empty line: leave the text out instead");
            assert_ne!(text, line, "{text:?} is the same in Korean: leave it out");
            assert_eq!(placeholders(text), placeholders(line), "{text:?} and its line name different placeholders");
        }
    }
}
