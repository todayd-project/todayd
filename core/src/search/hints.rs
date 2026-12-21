//! What the search box suggests while I type (docs/epics/search-answers.md,
//! ASK-9): the words I am likely to type next, from what I wrote, not
//! every word of the index that starts so.
//!
//! The index keeps, beside each part's words, the words of it that are
//! mine (the field `mine`): my entries, my replies and the sections no
//! tool fills, without addresses, code and comments, each word whole
//! (Korean too, without its particles). They are never searched, only
//! suggested.
//!
//! A hint is in one of three tiers, the first shown first:
//! 1. a word in the entries that have the words already in the box;
//! 2. a word I searched before (this device's recent searches);
//! 3. any other word of mine that starts as typed.
//!
//! Inside a tier the words go by use: each entry with the word counts,
//! an older one less (`recency`, as the results age), in the first tier
//! only the entries with the box's words. A word written once goes last
//! in its tier (a typo, mostly). Never a word of the box, a small word
//! no search looks for (`query::SMALL`), or a word in more than a fifth
//! of the entries: those say nothing of what I'm after.

use std::collections::{HashMap, HashSet};

use tantivy::{
    DocSet, TERMINATED,
    collector::DocSetCollector,
    query::{BooleanQuery, Occur},
    schema::IndexRecordOption,
    tokenizer::{Token, Tokenizer},
};

use super::{
    Query, SearchIndex, day_number,
    query::{SMALL, without_particles},
    recency, search_error,
    words::{self, WordStream, hangul},
};
use crate::{
    daylog::{Entry, Section},
    journal::Result,
    requests::author,
};

pub(super) const TOKENIZER: &str = "mine";

/// A word in more than one in this many of the entries says nothing of
/// what I'm after (the, 그리고), once it is in `FILLER_LEAST` of them: in
/// a journal of a few entries every word is in a fifth.
const FILLER_SHARE: u64 = 5;
const FILLER_LEAST: u32 = 20;
/// A word with a digit longer than this is an id, not a word (ps5, 2fa
/// and k8s are).
const LONGEST_WITH_DIGIT: usize = 8;

/// What I wrote in an entry: its text and my replies, without the
/// agent's (`by <id>` in the marker).
pub(super) fn entry_said(entry: &Entry) -> String {
    let mut mine = String::new();
    if author(&entry.rest).is_none() {
        mine.push_str(&said(&entry.body));
    }
    for reply in entry.replies.iter().filter(|reply| author(&reply.rest).is_none()) {
        mine.push('\n');
        mine.push_str(&said(&reply.body));
    }
    mine
}

/// What I wrote in a section: nothing in one a tool or a skill fills.
pub(super) fn section_said(section: &Section) -> String {
    if section.fields.runs.is_some() { String::new() } else { said(&section.body) }
}

/// `text` without what isn't words of mine: fenced and inline code,
/// comments, a link's address (its words stay), and any word that is an
/// address (`https://…`, `www.…`, `name@host`).
pub(super) fn said(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in without(text, "<!--", "-->").lines() {
        let start = line.trim_start();
        if start.starts_with("```") || start.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let line = without(&without(line, "`", "`"), "](", ")");
        for word in line.split_whitespace().filter(|word| !word.contains("://") && !word.contains('@') && !word.to_lowercase().starts_with("www.")) {
            out.push_str(word);
            out.push(' ');
        }
        out.push('\n');
    }
    out
}

/// `text` with each run from `open` to the next `close` made a space; an
/// `open` never closed stays as written.
fn without(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        let Some(end) = rest[at + open.len()..].find(close) else { break };
        out.push_str(&rest[..at]);
        out.push(' ');
        rest = &rest[at + open.len() + end + close.len()..];
    }
    out.push_str(rest);
    out
}

/// A written word as a hint, or none if it is no word to suggest: a
/// Korean word without its particles (회의에서: 회의); not a single
/// letter or syllable, a number, an id, or a small word.
fn hint(word: &str) -> Option<&str> {
    let word = if word.chars().all(hangul) { without_particles(word) } else { word };
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let length = word.chars().count();
    let id = digits > 0 && (digits == length || length > LONGEST_WITH_DIGIT);
    (length >= 2 && !id && !SMALL.contains(&word)).then_some(word)
}

/// The hints in `text`, in order.
fn hints_in(text: &str) -> Vec<Token> {
    let mut tokens = words::whole(text);
    tokens.retain_mut(|token| match hint(&token.text) {
        Some(word) => {
            token.text = word.to_owned();
            true
        }
        None => false,
    });
    tokens
}

/// The tokenizer of the field `mine`.
#[derive(Clone, Default)]
pub(super) struct Mine;

impl Tokenizer for Mine {
    type TokenStream<'a> = WordStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> WordStream {
        WordStream::of(hints_in(text))
    }
}

/// How a word did, over the entries it is in.
#[derive(Default)]
struct Use {
    /// The entries with it, each by its age.
    all: f64,
    /// Those of them that have the box's earlier words.
    with: f64,
    entries: u32,
}

impl SearchIndex {
    /// The words to suggest for `typed`, the search box's text, the
    /// likeliest first, at most `limit` (the module's words say how they
    /// are picked). The word being typed is the box's last, and may be
    /// none yet (after a space): then only words that go with the earlier
    /// ones. `searched` is this device's recent searches. None for a
    /// first word under two letters (or a Korean syllable), and never a
    /// word already in the box.
    /// Reads the index's words and where they are, no day file.
    pub fn hints(&self, typed: &str, searched: &[String], today: &str, limit: usize) -> Result<Vec<String>> {
        let cut = typed.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(at, c)| at + c.len_utf8());
        let (before, piece) = typed.split_at(cut);
        // The word being typed as the index has words. None for what is more than one word (S&P, well-kn): a hint takes the whole piece's place.
        let start = match &words::whole(piece)[..] {
            [] if piece.is_empty() => String::new(),
            [one] if one.offset_from == 0 && one.offset_to == piece.len() => one.text.clone(),
            _ => return Ok(Vec::new()),
        };
        let earlier = Query::parse(&format!("{before} ")).terms;
        // Two letters say enough to guess from; one Korean syllable does.
        let long_enough = start.chars().count() >= 2 || start.chars().any(hangul);
        if limit == 0 || (earlier.is_empty() && !long_enough) {
            return Ok(Vec::new());
        }
        if self.ready() {
            self.commit()?;
        }
        let today = day_number(today)?;
        let searcher = self.reader.searcher();
        // The entries with the earlier words: for each segment, whether each of its documents is one.
        let mut with: HashMap<u32, Vec<bool>> = HashMap::new();
        if !earlier.is_empty() {
            let clauses = earlier.iter().map(|term| Ok((Occur::Must, self.clause(&searcher, term)?))).collect::<Result<Vec<_>>>()?;
            for address in searcher.search(&BooleanQuery::new(clauses), &DocSetCollector).map_err(search_error)? {
                let segment = with.entry(address.segment_ord).or_insert_with(|| vec![false; searcher.segment_reader(address.segment_ord).max_doc() as usize]);
                segment[address.doc_id as usize] = true;
            }
        }
        // Nothing has the earlier words: the word being typed alone.
        if with.is_empty() && !long_enough {
            return Ok(Vec::new());
        }
        let in_box: HashSet<String> = hints_in(before).into_iter().map(|token| token.text).collect();
        // How many entries each word is in, to leave the filler's long lists unread.
        let mut docs: HashMap<String, u32> = HashMap::new();
        for segment in searcher.segment_readers() {
            let index = segment.inverted_index(self.f.mine).map_err(search_error)?;
            let mut stream = index.terms().range().ge(start.as_bytes()).into_stream()?;
            while stream.advance() && stream.key().starts_with(start.as_bytes()) {
                let Ok(word) = std::str::from_utf8(stream.key()) else { continue };
                if word != start && !in_box.contains(word) {
                    *docs.entry(word.to_owned()).or_default() += stream.value().doc_freq;
                }
            }
        }
        let files = searcher.doc_freq(&tantivy::Term::from_field_u64(self.f.kind, super::Kind::File as u64)).map_err(search_error)?;
        let entries = searcher.num_docs().saturating_sub(files);
        docs.retain(|_, &mut n| n < FILLER_LEAST || n as u64 * FILLER_SHARE <= entries);
        let mut uses: HashMap<String, Use> = HashMap::new();
        for (ord, segment) in searcher.segment_readers().iter().enumerate() {
            let index = segment.inverted_index(self.f.mine).map_err(search_error)?;
            let days = segment.fast_fields().i64("day").expect("the day field is fast").first_or_default_col(today);
            let alive = segment.alive_bitset();
            let with = with.get(&(ord as u32));
            let mut stream = index.terms().range().ge(start.as_bytes()).into_stream()?;
            while stream.advance() && stream.key().starts_with(start.as_bytes()) {
                let Ok(word) = std::str::from_utf8(stream.key()) else { continue };
                if !docs.contains_key(word) {
                    continue;
                }
                let mut postings = index.read_postings_from_terminfo(stream.value(), IndexRecordOption::Basic)?;
                let mut here = Use::default();
                let mut doc = postings.doc();
                while doc != TERMINATED {
                    if alive.is_none_or(|alive| alive.is_alive(doc)) {
                        here.entries += 1;
                        let goes_with = with.is_some_and(|with| with[doc as usize]);
                        // Its use everywhere only ranks a word that starts as typed.
                        if goes_with || long_enough {
                            let weight = recency(today - days.get_val(doc));
                            here.all += weight;
                            if goes_with {
                                here.with += weight;
                            }
                        }
                    }
                    doc = postings.advance();
                }
                if here.entries > 0 {
                    let word = uses.entry(word.to_owned()).or_default();
                    word.all += here.all;
                    word.with += here.with;
                    word.entries += here.entries;
                }
            }
        }
        let searched: HashSet<String> = searched.iter().flat_map(|search| hints_in(search)).map(|token| token.text).collect();
        // Each word with its tier, whether it was written once, and its use there.
        let mut found: Vec<(u8, bool, f64, String)> = uses
            .into_iter()
            .filter_map(|(word, used)| {
                let once = used.entries == 1;
                if used.with > 0.0 {
                    Some((1, once, used.with, word))
                } else if !long_enough {
                    None
                } else if searched.contains(&word) {
                    Some((2, once, used.all, word))
                } else {
                    Some((3, once, used.all, word))
                }
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| b.2.total_cmp(&a.2)).then_with(|| a.3.cmp(&b.3)));
        Ok(found.into_iter().take(limit).map(|(_, _, _, word)| word).collect())
    }
}
