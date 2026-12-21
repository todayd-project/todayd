//! How text is split into words for the index (docs/epics/search.md,
//! Design): Latin and digit runs as lowercased words, and Korean as
//! character pairs, a run of Hangul indexed as its overlapping pairs
//! (회의에서 → 회의, 의에, 에서) and a single syllable as itself. No
//! dictionary, so every device splits text the same way.
//!
//! Words are folded, so the same word written differently is one word:
//! accents are dropped (café, cafe), compatibility forms made plain
//! (ＡＢＣ, ﬁ), and Korean written as separate jamo (as some Mac apps
//! paste it) composed into syllables.

use tantivy::tokenizer::{Token, TokenStream, Tokenizer};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Longer runs (a pasted key, a base64 blob) aren't words anyone types.
const LONGEST: usize = 64;

pub(super) fn hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// A conjoining jamo: a syllable written in pieces.
fn jamo(c: char) -> bool {
    ('\u{1100}'..='\u{11FF}').contains(&c)
}

/// A jamo that starts a new syllable (a leading consonant).
fn leading_jamo(c: char) -> bool {
    ('\u{1100}'..='\u{115F}').contains(&c)
}

/// A word in Latin letters or digits as the index has it: lowercased,
/// without accents, compatibility forms made plain.
pub(super) fn fold(word: &str) -> String {
    // Plain letters and digits, most of what is written, have nothing to fold but their case.
    if word.is_ascii() {
        return word.to_ascii_lowercase();
    }
    word.nfkd().filter(|&c| !is_combining_mark(c)).collect::<String>().to_lowercase()
}

/// The words of `text`, with their byte ranges, in order.
pub fn split(text: &str) -> Vec<Token> {
    split_as(text, true)
}

/// The words of `text` as they are written: `split`, but a run of Hangul
/// is one word (회의에서), not its pairs. What the search box suggests
/// (`hints`); nothing is searched by these.
pub(super) fn whole(text: &str) -> Vec<Token> {
    split_as(text, false)
}

fn split_as(text: &str, pairs: bool) -> Vec<Token> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |k: usize| chars.get(k).map_or(text.len(), |&(at, _)| at);
    let mut tokens = Vec::new();
    let mut push = |from: usize, to: usize, word: String| {
        if to - from > LONGEST {
            return;
        }
        tokens.push(Token { offset_from: from, offset_to: to, position: tokens.len(), text: word, position_length: 1 });
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let start = i;
        if hangul(c) || jamo(c) {
            // The run's syllables, each with where it is written.
            let mut syllables: Vec<(usize, usize, String)> = Vec::new();
            while i < chars.len() && (hangul(chars[i].1) || jamo(chars[i].1)) {
                let from = i;
                i += 1;
                if jamo(chars[from].1) && leading_jamo(chars[from].1) {
                    while i < chars.len() && jamo(chars[i].1) && !leading_jamo(chars[i].1) {
                        i += 1;
                    }
                }
                let written = &text[chars[from].0..end_of(i)];
                // A syllable written whole is as it is; one in pieces is put together.
                let syllable = if i == from + 1 && hangul(chars[from].1) { written.to_owned() } else { written.nfc().collect() };
                syllables.push((chars[from].0, end_of(i), syllable));
            }
            if !pairs {
                if let (Some(first), Some(last)) = (syllables.first(), syllables.last()) {
                    push(first.0, last.1, syllables.iter().map(|s| s.2.as_str()).collect());
                }
                continue;
            }
            if let [(from, to, syllable)] = &syllables[..] {
                push(*from, *to, syllable.clone());
            }
            for pair in syllables.windows(2) {
                push(pair[0].0, pair[1].1, format!("{}{}", pair[0].2, pair[1].2));
            }
        } else if c.is_alphanumeric() {
            while i < chars.len() && (chars[i].1.is_alphanumeric() || is_combining_mark(chars[i].1)) && !hangul(chars[i].1) && !jamo(chars[i].1) {
                i += 1;
            }
            let word = &text[chars[start].0..end_of(i)];
            push(chars[start].0, end_of(i), fold(word));
        } else {
            i += 1;
        }
    }
    tokens
}

/// The tokenizer registered with the index for its text field.
#[derive(Clone, Default)]
pub struct Words;

pub struct WordStream {
    tokens: Vec<Token>,
    at: usize,
}

impl WordStream {
    /// A stream of `tokens`, whose positions are their places in it.
    pub(super) fn of(mut tokens: Vec<Token>) -> Self {
        for (i, token) in tokens.iter_mut().enumerate() {
            token.position = i;
        }
        WordStream { tokens, at: usize::MAX }
    }
}

impl Tokenizer for Words {
    type TokenStream<'a> = WordStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> WordStream {
        WordStream { tokens: split(text), at: usize::MAX }
    }
}

impl TokenStream for WordStream {
    fn advance(&mut self) -> bool {
        self.at = self.at.wrapping_add(1);
        self.at < self.tokens.len()
    }

    fn token(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.tokens[self.at]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        split(text).into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn latin_and_digit_runs_are_lowercased_words() {
        assert_eq!(words("Dentist at 3pm, then the S&P 500."), ["dentist", "at", "3pm", "then", "the", "s", "p", "500"]);
        assert_eq!(words("Café ÉTÉ"), ["cafe", "ete"]);
    }

    #[test]
    fn hangul_runs_are_character_pairs() {
        assert_eq!(words("회의에서 search 이야기"), ["회의", "의에", "에서", "search", "이야", "야기"]);
        assert_eq!(words("책 한 권"), ["책", "한", "권"]);
        // A word mixing scripts splits where the script changes.
        assert_eq!(words("tantivy로 KTX를"), ["tantivy", "로", "ktx", "를"]);
    }

    #[test]
    fn whole_words_keep_a_hangul_run_together() {
        let whole = |text: &str| whole(text).into_iter().map(|t| t.text).collect::<Vec<_>>();
        assert_eq!(whole("회의에서 Search 이야기, 책"), ["회의에서", "search", "이야기", "책"]);
        assert_eq!(whole("tantivy로"), ["tantivy", "로"]);
        let pieces: String = "회의록".nfd().collect();
        assert_eq!(whole(&pieces), ["회의록"]);
    }

    #[test]
    fn offsets_point_at_the_written_text() {
        let text = "Ünïcode 회의";
        let written: Vec<&str> = split(text).iter().map(|t| &text[t.offset_from..t.offset_to]).collect();
        assert_eq!(written, ["Ünïcode", "회의"]);
    }

    #[test]
    fn words_written_differently_are_one_word() {
        assert_eq!(words("Café CAFE cafe\u{301} naïve ＡＢＣ ﬁle"), ["cafe", "cafe", "cafe", "naive", "abc", "file"]);
        // Korean in jamo, as some Mac apps paste it, is Korean in syllables.
        let pieces: String = "회의에서".nfd().collect();
        assert_ne!(pieces, "회의에서");
        assert_eq!(words(&pieces), words("회의에서"));
        let t = split(&pieces);
        assert_eq!((t[0].offset_from, t[2].offset_to), (0, pieces.len()));
    }

    #[test]
    fn very_long_runs_are_left_out() {
        let blob = "a".repeat(LONGEST + 1);
        assert_eq!(words(&format!("before {blob} after")), ["before", "after"]);
    }
}
