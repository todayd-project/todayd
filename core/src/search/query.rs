//! What a search asks for, and where it matches in a text.
//!
//! The query is split into words as the index splits text (`words.rs`).
//! Every word must match, however it was written (SRCH-2):
//!
//! - The last word also matches as the start of a word while it is being
//!   typed (`dent` finds `dentist`), unless the query ends in a space.
//! - An English word matches its other forms, the words with the same
//!   Snowball stem (dentist, dentists; study, studies, studied).
//! - A word of five letters or more matches words one edit away (a letter
//!   missing, extra, changed, or two swapped: `dentsit` finds `dentist`),
//!   and one of nine or more two edits away. Not words with digits: 2025
//!   isn't a typo of 2026.
//! - A Korean word loses a trailing particle when two syllables or more
//!   remain (치과에서 → 치과), or when it follows a word in Latin letters
//!   (tantivy로 → tantivy); a one-syllable word matches as the start of the
//!   indexed pairs (책 finds 책을). See docs/epics/search.md, Design.
//!
//! A sentence's small words (`SMALL`: the, to, I, what, was) aren't searched
//! for while it has any other word: a question asked in full ("what was the
//! latest alex morgan essay i wanted to read") is searched by the words
//! that say what it is about (docs/epics/search-answers.md, ASK-3).
//!
//! A phrase that names a time (`when.rs`) is taken out of the words and
//! limits the results to its days, when the query is read with dates.
//!
//! A match is shown as the whole written word around it: the character
//! pair 회의 in 회의에서 marks 회의에서.

use std::{collections::HashMap, ops::Range, sync::LazyLock};

use chrono::{NaiveDate, Weekday};
use rust_stemmers::{Algorithm, Stemmer};
use unicode_normalization::char::is_combining_mark;

use super::{
    when::{self, When},
    words::{self, hangul},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub terms: Vec<Term>,
    /// The days the results must be in, if a time was said.
    pub when: Option<When>,
    /// The words matched so far (`which`).
    seen: Seen,
}

/// For each word a query was matched against, which of the query's words
/// it is (a bit each, the first 64): the results of one search say the
/// same words over and over in their snippets, and a match is a stem and
/// a typo's distance worked out for each of the query's words (2026-12-22:
/// showing twenty notes' sections took 15 ms of a search otherwise done in
/// one). Not part of what a query is: a copy starts with none, and two
/// queries are the same whatever each has seen.
#[derive(Default)]
struct Seen(std::sync::Mutex<HashMap<String, u64>>);

impl Clone for Seen {
    fn clone(&self) -> Self {
        Seen::default()
    }
}

impl PartialEq for Seen {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Seen {}

impl std::fmt::Debug for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Seen")
    }
}

/// A word of the query, as the index has words (lowercased, Korean as
/// pairs), and what else it matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    /// It also matches the words it starts.
    pub prefix: bool,
    /// How many edits away a word may be and still match.
    pub typos: u8,
    /// Its stem, for an English word: the words with the same stem match.
    pub stem: Option<String>,
}

static ENGLISH: LazyLock<Stemmer> = LazyLock::new(|| Stemmer::create(Algorithm::English));

/// A word's English stem: for words of three letters or more, all Latin
/// letters (not Korean, not digits).
pub(super) fn stem(word: &str) -> Option<String> {
    let latin = word.chars().all(|c| c.is_alphabetic() && !hangul(c));
    (latin && word.chars().count() >= 3).then(|| ENGLISH.stem(word).into_owned())
}

/// Korean particles, a longer one before the one it ends with (으로 before
/// 로), so the longer is taken off.
const PARTICLES: [&str; 24] = [
    "에서", "에게", "한테", "까지", "부터", "처럼", "보다", "으로", "이랑", "하고", "로", "을", "를", "이", "가", "은", "는", "의", "에", "와",
    "과", "도", "만", "랑",
];

/// English words that say nothing of what a sentence is about: articles,
/// pronouns, prepositions, the verbs that hold a question together and the
/// words that ask it. Not searched for beside any other word. Short on
/// purpose: no word that is also a name or a thing (will, may, us, can).
pub(super) const SMALL: [&str; 52] = [
    "a", "an", "the", "i", "me", "my", "we", "our", "you", "your", "it", "its", "this", "that", "these", "those", "is", "are", "was", "were",
    "be", "been", "am", "do", "does", "did", "have", "has", "had", "of", "to", "in", "on", "at", "for", "with", "from", "by", "about", "as",
    "and", "or", "but", "what", "when", "where", "which", "who", "whose", "why", "how", "s",
];

/// Words that ask, each a word of its own in the query.
const ASKING: [&str; 9] = ["what", "when", "where", "which", "who", "whose", "whom", "why", "how"];
/// Words a question starts with ("is the dentist on friday").
const ASKING_FIRST: [&str; 14] = ["is", "are", "was", "were", "do", "does", "did", "can", "could", "should", "will", "would", "has", "have"];
/// Korean words that ask; a word of the query starts with one (언제야, 어디서, 얼마나).
const ASKING_KO: [&str; 11] = ["언제", "어디", "누구", "뭐", "무엇", "무슨", "어떤", "어떻게", "왜", "몇", "얼마"];
/// From how many words a query is a phrase to answer, not a lookup.
const PHRASE: usize = 3;

impl Query {
    /// Whether `query` reads as a question or a phrase the agent could
    /// answer from the results, not a word or two looked up: the search
    /// page asks for an answer only then (the developer, 2026-12-12: "Otis",
    /// "Josephine", "travel" each cost a call and a wait for an answer the
    /// results couldn't hold). It asks when it ends in a question mark, has
    /// a word that asks (what, when, how; 언제, 어디), starts as a question
    /// does (is, did, can), or has three words or more, a time's among
    /// them ("loss last week"). A rule of words alone, so it is the same
    /// before any result is in; one more word or a `?` makes any search ask.
    pub fn asks(query: &str) -> bool {
        let marked = query.trim_end().ends_with(['?', '？']);
        let words: Vec<String> = query.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return false;
        }
        if marked || words.len() >= PHRASE {
            return true;
        }
        // Two words, or one: only with a word that asks beside another.
        words.len() > 1 && (words.iter().any(|w| ASKING.contains(&w.as_str()) || ASKING_KO.iter().any(|k| w.starts_with(k))) || ASKING_FIRST.contains(&words[0].as_str()))
    }

    /// The query, with a phrase that names a time (relative to `today`)
    /// read as the days to search in rather than as words.
    pub fn with_dates(text: &str, today: NaiveDate, week_start: Weekday) -> Self {
        let Some(when) = when::find(text, today, week_start) else { return Query::parse(text) };
        let words = Query::parse(&Query::without(text, &when));
        Query { when: Some(when), ..words }
    }

    /// `text` without the phrase of `when`: the words searched.
    pub fn without(text: &str, when: &When) -> String {
        format!("{} {}", &text[..when.phrase.start], &text[when.phrase.end..])
    }

    /// The query's words, all of `text`, with no dates.
    pub fn parse(text: &str) -> Self {
        let mut terms: Vec<Term> = Vec::new();
        for word in text.split_whitespace() {
            for token in words::split(without_particles(word)) {
                let one_syllable = token.text.chars().count() == 1 && token.text.chars().all(hangul);
                terms.push(Term { typos: typos_for(&token.text), prefix: one_syllable, stem: stem(&token.text), text: token.text });
            }
        }
        if !text.ends_with(char::is_whitespace)
            && let Some(last) = terms.last_mut()
        {
            last.prefix = true;
        }
        // Small words alone are what was asked for ("about me", "to do").
        let small = |term: &Term| SMALL.contains(&term.text.as_str());
        if !terms.iter().all(small) {
            terms.retain(|term| !small(term));
        }
        Query { terms, when: None, seen: Seen::default() }
    }

    /// No words and no time: nothing to search for.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.when.is_none()
    }

    /// Which of the query's words each word of `text` is, a bit each (the
    /// first 64; nobody types more), with the word as the text has it:
    /// each different word matched once for as long as the query lives.
    fn which<'t>(&self, text: &'t str) -> impl Iterator<Item = (tantivy::tokenizer::Token, u64)> + use<'_, 't> {
        let terms = &self.terms[..self.terms.len().min(64)];
        let mut seen = self.seen.0.lock().unwrap_or_else(|e| e.into_inner());
        words::split(text).into_iter().map(move |token| {
            let which = match seen.get(&token.text) {
                Some(&which) => which,
                None => {
                    let which = terms.iter().enumerate().filter(|(_, term)| term.matches(&token.text)).fold(0, |all, (i, _)| all | 1 << i);
                    seen.insert(token.text.clone(), which);
                    which
                }
            };
            (token, which)
        })
    }

    /// How many of the query's words `text` has.
    pub(super) fn held(&self, text: &str) -> usize {
        self.which(text).fold(0, |all, (_, which)| all | which).count_ones() as usize
    }

    /// Where the query matches in `text`: byte ranges of whole written
    /// words, in order, not overlapping.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        if self.terms.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<Range<usize>> = Vec::new();
        for (token, which) in self.which(text) {
            if which == 0 {
                continue;
            }
            let word = whole_word(text, token.offset_from..token.offset_to);
            match found.last_mut() {
                Some(last) if word.start <= last.end => last.end = last.end.max(word.end),
                _ => found.push(word),
            }
        }
        found
    }

    /// Where the query's words come closest together in `text`: the
    /// shortest run of its words that holds every query word the text has,
    /// the first of the shortest. `None` if no word matches. What a snippet
    /// shows, and what tells words standing together ("basalt granite", as
    /// typed) from the same words apart (the developer, 2026-12-20: a
    /// section saying both was shown by an earlier line with one of them).
    pub fn nearest(&self, text: &str) -> Option<Near> {
        // Each matching word of the text: its place among the words, its
        // byte, and which of the query's words it matches (the first 64).
        let matched: Vec<(usize, usize, u64)> = self.which(text).enumerate().filter(|(_, (_, which))| *which != 0).map(|(place, (token, which))| (place, token.offset_from, which)).collect();
        self.nearest_of(&matched)
    }

    /// `nearest`, from a text's matching words already found: each one's
    /// place among the text's words, its byte, and which of the query's
    /// words it matches (the first 64).
    pub(super) fn nearest_of(&self, matched: &[(usize, usize, u64)]) -> Option<Near> {
        let terms = &self.terms[..self.terms.len().min(64)];
        let wanted = matched.iter().fold(0, |all, m| all | m.2);
        let mut counts = vec![0usize; terms.len()];
        let count = |counts: &mut [usize], which: u64, add: bool| {
            for (_, n) in counts.iter_mut().enumerate().filter(|(i, _)| which & 1 << i != 0) {
                if add { *n += 1 } else { *n -= 1 }
            }
        };
        let holds = |counts: &[usize]| counts.iter().enumerate().all(|(i, &n)| n > 0 || wanted & 1 << i == 0);
        let mut best: Option<Near> = None;
        let mut left = 0;
        for right in 0..matched.len() {
            count(&mut counts, matched[right].2, true);
            while holds(&counts) {
                let span = matched[right].0 - matched[left].0 + 1;
                if best.as_ref().is_none_or(|b| span < b.span) {
                    best = Some(Near { at: matched[left].1, span, held: wanted.count_ones() as usize });
                }
                count(&mut counts, matched[left].2, false);
                left += 1;
            }
        }
        best
    }

    /// Whether `text` has the query's words next to each other, in any
    /// order: every one of them, two at least, in a run no longer than
    /// they are.
    pub fn together(&self, text: &str) -> bool {
        self.terms.len() > 1 && self.nearest(text).is_some_and(|near| near.held == self.terms.len() && near.span <= self.terms.len())
    }
}

/// Where a query's words come closest together in a text (`Query::nearest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Near {
    /// The byte the run starts at.
    pub at: usize,
    /// How many of the text's words the run is long.
    pub span: usize,
    /// How many of the query's words it holds: those the text has at all.
    pub held: usize,
}

impl Term {
    /// Whether an indexed `word` matches this term, as the index matches
    /// it (`SearchIndex::clause`).
    pub fn matches(&self, word: &str) -> bool {
        word == self.text
            || (self.prefix && word.starts_with(self.text.as_str()))
            || (self.typos > 0 && within(word, &self.text, self.typos as usize))
            || self.stem.as_ref().is_some_and(|own| stem(word).as_ref() == Some(own))
    }
}

fn typos_for(word: &str) -> u8 {
    if !word.chars().all(|c| c.is_alphabetic() && !hangul(c)) {
        return 0;
    }
    match word.chars().count() {
        9.. => 2,
        5.. => 1,
        _ => 0,
    }
}

/// `word` without its trailing Korean particles (two at most: 회의에서는 →
/// 회의), when what remains is two syllables or more, or ends in a letter
/// or digit that isn't Korean.
pub(super) fn without_particles(mut word: &str) -> &str {
    for _ in 0..2 {
        let Some(rest) = PARTICLES.iter().find_map(|p| word.strip_suffix(p)) else { break };
        let syllables = rest.chars().rev().take_while(|&c| hangul(c)).count();
        let after_latin = syllables == 0 && rest.chars().last().is_some_and(char::is_alphanumeric);
        if syllables < 2 && !after_latin {
            break;
        }
        word = rest;
    }
    word
}

/// Whether `a` is at most `edits` away from `b`, counting a letter missing,
/// extra or changed, or two neighbours swapped, as one edit each (the
/// distance the index's automata use).
fn within(a: &str, b: &str, edits: usize) -> bool {
    // Most words are told apart by their lengths alone, before anything is laid out.
    if a.chars().count().abs_diff(b.chars().count()) > edits {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    // Row i % 3 holds the distances between a[..i] and each b[..j]; the
    // two rows before it are kept.
    let mut rows = vec![vec![0usize; b.len() + 1]; 3];
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        let (now, last, before) = (i % 3, (i + 2) % 3, (i + 1) % 3);
        rows[now][0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[last][j] + 1).min(rows[now][j - 1] + 1).min(rows[last][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[before][j - 2] + 1);
            }
            rows[now][j] = d;
        }
        // Every way on from this row and the one before costs more than allowed.
        if rows[now].iter().chain(&rows[last]).all(|&d| d > edits) {
            return false;
        }
    }
    rows[a.len() % 3][b.len()] <= edits
}

/// `range` widened to the run of letters and digits around it (with their
/// accents written apart).
fn whole_word(text: &str, range: Range<usize>) -> Range<usize> {
    let in_word = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    let start = text[..range.start].char_indices().rev().take_while(|&(_, c)| in_word(c)).last().map_or(range.start, |(i, _)| i);
    let end = range.end + text[range.end..].char_indices().find(|&(_, c)| !in_word(c)).map_or(text.len() - range.end, |(i, _)| i);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_or_a_phrase_asks_and_a_word_or_two_looked_up_does_not() {
        for lookup in ["", "  ", "Otis", "Josephine", "travel", "dentist", "alex morgan", "kotor trip", "to do", "how", "치과", "코토르 여행", "?"] {
            assert!(!Query::asks(lookup), "{lookup}");
        }
        for asked in [
            "josephine's arrival time",
            "kotor sunday plan",
            "rain or sun this week",
            "loss last week",
            "harbor ostia confirmation number",
            "when josephine",
            "Josephine when",
            "is otis",
            "josephine?",
            "kotor trip ?",
            "치과 언제야",
            "코토르 어디서",
            "비용 얼마？",
            "여권 재발급 신청은 어떻게 해",
            "What time does josephine arrive in seoul?",
        ] {
            assert!(Query::asks(asked), "{asked}");
        }
        // A word that asks, or starts a question, only as a word of its own and beside another.
        assert!(!Query::asks("whenever otis"));
        assert!(!Query::asks("otis is"));
    }

    fn found<'a>(query: &str, text: &'a str) -> Vec<&'a str> {
        Query::parse(query).find(text).into_iter().map(|r| &text[r]).collect()
    }

    fn texts(query: &str) -> Vec<String> {
        texts_of(&Query::parse(query))
    }

    fn texts_of(query: &Query) -> Vec<String> {
        query.terms.iter().map(|t| t.text.clone()).collect()
    }

    #[test]
    fn the_last_word_is_a_prefix_until_a_space() {
        let term = |text: &str, prefix, typos, stem: &str| Term { text: text.into(), prefix, typos, stem: Some(stem.into()) };
        assert_eq!(Query::parse("Dentists fri").terms, [term("dentists", false, 1, "dentist"), term("fri", true, 0, "fri")]);
        assert!(!Query::parse("dentist fri ").terms[1].prefix);
        assert!(Query::parse(" ,. ").is_empty());
    }

    #[test]
    fn a_time_said_is_not_searched_as_words() {
        let today = "2026-10-28".parse().unwrap();
        let query = Query::with_dates("dentist last march", today, Weekday::Mon);
        assert_eq!(texts_of(&query), ["dentist"]);
        assert!(!query.terms[0].prefix);
        let when = query.when.unwrap();
        assert_eq!((when.from.to_string(), when.to.to_string()), ("2026-03-01".into(), "2026-03-31".into()));
        let query = Query::with_dates("last week", today, Weekday::Mon);
        assert!(query.terms.is_empty() && !query.is_empty());
        // Read without dates, the phrase is words.
        assert_eq!(texts_of(&Query::parse("dentist last march")), ["dentist", "last", "march"]);
    }

    #[test]
    fn matches_are_whole_written_words() {
        assert_eq!(found("dent", "The Dentist, then dent removal."), ["Dentist", "dent"]);
        assert_eq!(found("dent ", "The Dentist, then dent removal."), ["dent"]);
        assert_eq!(found("회의", "주간 회의에서 search 이야기"), ["회의에서"]);
        assert_eq!(found("search", "tantivy로 search했다"), ["search했다"]);
        assert_eq!(found("회의실", "회의실 예약"), ["회의실"]);
        assert!(found("", "anything").is_empty());
    }

    #[test]
    fn the_words_are_found_where_they_come_closest_together() {
        let text = "Basalt was the fast one. Later the lab put Granite beside it.\nThen Basalt Granite came out, and Basalt stayed.";
        let near = |query: &str, text: &str| Query::parse(query).nearest(text).map(|n| (n.at, n.span, n.held));
        // Not the first "Basalt": the two side by side, in either order.
        assert_eq!(near("basalt granite ", text), Some((text.find("Basalt Granite").unwrap(), 2, 2)));
        assert_eq!(near("granite basalt ", text), Some((text.find("Basalt Granite").unwrap(), 2, 2)));
        assert!(Query::parse("basalt granite ").together(text));
        // Apart: the shortest run with both, the first of the shortest.
        let apart = "Basalt came first of all. Granite came much later than Basalt did, and Granite stayed.";
        assert_eq!(near("basalt granite ", apart), Some((apart.find("Basalt did").unwrap(), 4, 2)));
        assert!(!Query::parse("basalt granite ").together(apart));
        // One word, or a text with only some of them: the first match of those it has.
        assert_eq!(near("granite ", text), Some((text.find("Granite").unwrap(), 1, 1)));
        assert_eq!(near("basalt marble ", text), Some((0, 1, 1)));
        assert!(!Query::parse("basalt ").together(text) && !Query::parse("basalt marble ").together(text));
        assert_eq!(near("marble ", text), None);
        // Other forms and Korean pairs count as the index matches them.
        assert!(Query::parse("book covers ").together("three books, covered"));
        assert_eq!(near("자동차 ", "자동 세차, 그리고 자동차를 샀다"), Some(("자동 세차, 그리고 ".len(), 2, 2)));
    }

    #[test]
    fn small_typos_match_longer_words() {
        assert_eq!(found("dentsit ", "The dentist, a dentists' meeting, the dentition."), ["dentist"]);
        assert_eq!(found("plumbr ", "Call the plumber"), ["plumber"]);
        assert_eq!(found("appointmnet ", "appointment, appointments"), ["appointment", "appointments"]);
        // Short words and numbers are matched as written.
        assert!(found("cat ", "a car").is_empty());
        assert!(found("2025 ", "in 2026").is_empty());
        assert!(found("dentsit ", "a desk").is_empty());
    }

    #[test]
    fn english_words_match_their_other_forms() {
        assert_eq!(found("book ", "Books, a booking, the book."), ["Books", "booking", "book"]);
        assert_eq!(found("cities ", "one city, two cities"), ["city", "cities"]);
        assert_eq!(found("studied ", "study, studies, student"), ["study", "studies"]);
        assert_eq!(found("box ", "boxes and a box, boxing"), ["boxes", "box", "boxing"]);
        assert_eq!(found("Café ", "the cafe, cafés"), ["cafe", "cafés"]);
        // Not Korean or numbers, nor words under three letters.
        assert_eq!(Query::parse("회의 2025 ox ").terms.iter().map(|t| t.stem.clone()).collect::<Vec<_>>(), [None, None, None]);
    }

    #[test]
    fn the_distance_counts_swaps_as_one_edit() {
        assert!(within("dentist", "dentsit", 1));
        assert!(within("dentist", "dentis", 1));
        assert!(within("dentist", "dentistx", 1));
        assert!(within("dentist", "dantist", 1));
        assert!(!within("dentist", "dantsit", 1));
        assert!(within("dentist", "dantsit", 2));
        assert!(within("café", "cafe", 1));
        assert!(!within("abc", "abcdef", 2));
    }

    #[test]
    fn korean_words_lose_their_particles() {
        assert_eq!(texts("치과에서"), ["치과"]);
        assert_eq!(texts("회의를"), ["회의"]);
        assert_eq!(texts("회의에서는"), ["회의"]);
        assert_eq!(texts("자동차가"), ["자동", "동차"]);
        // Not down to one syllable: 회의 isn't 회 with 의, nor 사과 사 with 과.
        assert_eq!(texts("회의"), ["회의"]);
        assert_eq!(texts("사과"), ["사과"]);
        // After a word in Latin letters, a particle is only a particle.
        assert_eq!(texts("tantivy로 KTX를"), ["tantivy", "ktx"]);
        assert_eq!(found("회의를", "주간 회의에서 search 이야기"), ["회의에서"]);
        assert_eq!(found("치과에서 ", "치과 예약, 치과를 옮겼다"), ["치과", "치과를"]);
    }

    #[test]
    fn a_sentences_small_words_are_not_searched_for() {
        // The developer's search of 2026-12-11: "the", "to" and "I" were marked in every result, and nothing had every word.
        assert_eq!(texts("what was the latest alex morgan essay i wanted to read"), ["latest", "alex", "morgan", "essay", "wanted", "read"]);
        assert_eq!(found("the essay i wanted to read ", "I read the essay to the end"), ["read", "essay"]);
        assert_eq!(texts("Josephine's arrival time"), ["josephine", "arrival", "time"]);
        // Alone they are what I asked for.
        assert_eq!(texts("about me"), ["about", "me"]);
        assert_eq!(texts("to do"), ["to", "do"]);
        assert_eq!(texts("the"), ["the"]);
        // One just typed at the end goes too, and takes the prefix with it: "essay" is a whole word here.
        let typing = Query::parse("essay the");
        assert_eq!(texts_of(&typing), ["essay"]);
        assert!(!typing.terms[0].prefix);
        // Korean has none: its particles are taken off the word.
        assert_eq!(texts("the 회의"), ["회의"]);
    }

    #[test]
    fn a_korean_syllable_is_the_start_of_a_word() {
        let terms = Query::parse("책 dentist ").terms;
        assert!(terms[0].prefix && !terms[1].prefix);
        assert_eq!(found("책 ", "책을 읽었다, 책 한 권"), ["책을", "책"]);
    }
}
