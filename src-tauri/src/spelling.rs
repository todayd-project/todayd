//! Spell checking: English (`en_US`) with Spellbook, a Rust reader for
//! hunspell dictionaries. The dictionary is compiled into the binary
//! (`dictionaries/`, about 550 kB; license in `README_en_US.txt`) and parsed
//! the first time it is needed. No Tauri types.
//!
//! The webview decides which words to check (it skips markdown markers,
//! code, links and words with Hangul); this only answers for words.

use std::sync::OnceLock;

use spellbook::Dictionary;

const AFF: &str = include_str!("../dictionaries/en_US.aff");
const DIC: &str = include_str!("../dictionaries/en_US.dic");

fn dictionary() -> &'static Dictionary {
    static DICTIONARY: OnceLock<Dictionary> = OnceLock::new();
    DICTIONARY.get_or_init(|| Dictionary::new(AFF, DIC).expect("the bundled dictionary parses"))
}

/// For each word, whether it is spelled correctly.
pub fn check(words: &[String]) -> Vec<bool> {
    let dictionary = dictionary();
    words.iter().map(|word| dictionary.check(word)).collect()
}

/// Up to `max` corrections for a word, best first.
pub fn suggest(word: &str, max: usize) -> Vec<String> {
    let mut suggestions = Vec::new();
    dictionary().suggest(word, &mut suggestions);
    suggestions.truncate(max);
    suggestions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn checks_words() {
        assert_eq!(
            check(&words(&["hello", "Today", "don't", "contrl", "editng", "seperate"])),
            [true, true, true, false, false, false]
        );
    }

    #[test]
    fn suggests_corrections() {
        assert_eq!(suggest("recieve", 5).first().map(String::as_str), Some("receive"));
        assert!(suggest("seperate", 5).contains(&"separate".to_string()));
        assert!(suggest("teh", 3).len() <= 3);
    }
}

