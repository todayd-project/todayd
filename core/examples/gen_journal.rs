//! Generates a ten-year journal of day files, for measuring search and
//! other work over a large journal (docs/epics/search.md, "Benchmark").
//!
//! cargo run --release -p todayd-core --example gen_journal -- <empty-dir> [heavy|large|xl] [notes] [articles]
//!
//! - heavy (about 20 MB): template sections and 8 to 25 entries a day, a
//!   pasted article on one day in ten.
//! - large (about 125 MB): also a meeting transcript on most workdays, and
//!   an article on a third of days.
//! - xl (about 330 MB): two transcripts every workday, an article every day.
//!
//! With `notes` and `articles` (numbers; none by default), also that many
//! notes in `notes/` (about 12 KB each in five or six sections, one in
//! twenty an index of the next nineteen, under a top index) and that many
//! articles in `articles/` (about 30 KB each): what search reads beyond
//! the days (`search_speed`).
//!
//! Words are made up, English-like and Korean, drawn with Zipf frequencies
//! from vocabularies of 50,000 and 40,000 words, so the index sees a
//! realistic number of distinct terms; Korean words carry particles and
//! sentences end in verbs. A few real words are planted for queries:
//! dentist, tantivy, renovation, 치과, 회의, 리모델링. The output is the same
//! on every run. The days end on 2026-10-27.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::{Datelike, Days, NaiveDate};
use todayd_core::{
    articles,
    daylog::{SectionFields, marker_line, section_marker_line},
};

/// xorshift64*: deterministic and dependency-free.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() as usize) % (hi - lo + 1)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.range(0, items.len() - 1)]
    }
}

/// Words drawn by rank with probability proportional to 1/rank.
struct Zipf {
    words: Vec<String>,
    cdf: Vec<f64>,
}

impl Zipf {
    fn new(words: Vec<String>) -> Self {
        let mut sum = 0.0;
        let mut cdf: Vec<f64> = (1..=words.len())
            .map(|rank| {
                sum += 1.0 / rank as f64;
                sum
            })
            .collect();
        for c in &mut cdf {
            *c /= sum;
        }
        Zipf { words, cdf }
    }
    fn pick(&self, rng: &mut Rng) -> &str {
        let x = rng.unit();
        &self.words[self.cdf.partition_point(|&c| c < x).min(self.words.len() - 1)]
    }
}

/// Distinct English-like words of one to four syllables.
fn english_vocabulary(rng: &mut Rng, n: usize) -> Vec<String> {
    const ONSETS: &[&str] = &["b", "c", "d", "f", "g", "h", "l", "m", "n", "p", "r", "s", "t", "v", "w", "br", "cl", "st", "tr", "sh", "ch", "th"];
    const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "ea", "ou", "ai", "io"];
    const CODAS: &[&str] = &["", "", "n", "r", "s", "t", "l", "nd", "ng", "ck", "st"];
    let mut seen = std::collections::HashSet::new();
    while seen.len() < n {
        let mut w = String::new();
        for _ in 0..rng.range(1, 4) {
            w.push_str(rng.pick(ONSETS));
            w.push_str(rng.pick(VOWELS));
            w.push_str(rng.pick(CODAS));
        }
        seen.insert(w);
    }
    let mut words: Vec<String> = seen.into_iter().collect();
    words.sort();
    shuffle(rng, &mut words);
    words
}

/// Distinct Korean-like nouns of two to four syllables, from a set of
/// common syllable shapes, so character pairs repeat as in real text.
fn korean_vocabulary(rng: &mut Rng, n: usize) -> Vec<String> {
    // Initial consonants, medial vowels and final consonants as indices into
    // Unicode's Hangul syllable block (U+AC00 + (initial*21 + medial)*28 + final).
    const INITIALS: &[u32] = &[0, 2, 3, 5, 6, 7, 9, 11, 12, 14, 15, 16, 17, 18];
    const MEDIALS: &[u32] = &[0, 4, 8, 13, 18, 20, 1, 5, 2, 6];
    const FINALS: &[u32] = &[0, 0, 0, 4, 21, 8, 16, 1];
    let mut seen = std::collections::HashSet::new();
    while seen.len() < n {
        let mut w = String::new();
        for _ in 0..rng.range(2, 4) {
            let i = INITIALS[rng.range(0, INITIALS.len() - 1)];
            let m = MEDIALS[rng.range(0, MEDIALS.len() - 1)];
            let f = FINALS[rng.range(0, FINALS.len() - 1)];
            w.push(char::from_u32(0xAC00 + (i * 21 + m) * 28 + f).unwrap());
        }
        seen.insert(w);
    }
    let mut words: Vec<String> = seen.into_iter().collect();
    words.sort();
    shuffle(rng, &mut words);
    words
}

fn shuffle(rng: &mut Rng, v: &mut [String]) {
    for i in (1..v.len()).rev() {
        v.swap(i, (rng.next() as usize) % (i + 1));
    }
}

const PARTICLES: &[&str] = &["을", "를", "이", "가", "은", "는", "에서", "에", "와", "과", "로", "의", "도", "하고", "에게", ""];
const ENDINGS: &[&str] = &[
    "했다.", "했어요.", "있었다.", "하기로 했다.", "봤다.", "갔다.", "정리했다.", "좋았다.", "확인했다.",
    "이야기했다.", "준비해야 한다.", "끝냈다.", "다시 볼 것.", "생각해 봐야겠다.",
];
const NEEDLES_EN: &[&str] = &["dentist", "tantivy", "renovation"];
const NEEDLES_KO: &[&str] = &["치과", "회의", "리모델링"];

#[derive(Clone, Copy, PartialEq)]
enum Profile {
    Heavy,
    Large,
    Xl,
}

struct Gen {
    rng: Rng,
    en: Zipf,
    ko: Zipf,
}

impl Gen {
    fn english_sentence(&mut self, out: &mut String) {
        for i in 0..self.rng.range(5, 18) {
            let w = self.en.pick(&mut self.rng);
            if i == 0 {
                let mut chars = w.chars();
                out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
                out.push_str(chars.as_str());
            } else {
                out.push(' ');
                out.push_str(w);
            }
        }
        out.push_str(". ");
    }

    fn korean_sentence(&mut self, out: &mut String) {
        for _ in 0..self.rng.range(2, 6) {
            // Now and then an English word in a Korean sentence.
            let w = if self.rng.chance(0.1) { self.en.pick(&mut self.rng) } else { self.ko.pick(&mut self.rng) };
            out.push_str(w);
            out.push_str(self.rng.pick(PARTICLES));
            out.push(' ');
        }
        out.push_str(self.rng.pick(ENDINGS));
        out.push(' ');
    }

    fn sentence(&mut self, korean: bool, out: &mut String) {
        if korean {
            self.korean_sentence(out)
        } else {
            self.english_sentence(out)
        }
    }

    fn paragraph(&mut self, korean: bool, sentences: usize, out: &mut String) {
        for _ in 0..sentences {
            self.sentence(korean, out);
        }
        out.push('\n');
    }

    fn needles(&mut self, out: &mut String) {
        if self.rng.chance(0.01) {
            let w = self.rng.pick(NEEDLES_EN);
            write!(out, "Remember the {w} next week. ").unwrap();
        }
        if self.rng.chance(0.01) {
            let w = self.rng.pick(NEEDLES_KO);
            let p = self.rng.pick(&["에서", "를", "은", "에", ""]);
            write!(out, "{w}{p} 다시 잡아야 한다. ").unwrap();
        }
    }

    fn section(&self, out: &mut String, id: &str, runs: &str, color: &str, filled: &str, heading: &str) {
        let fields = SectionFields {
            id: id.into(),
            runs: Some(runs.into()),
            color: Some(color.into()),
            filled: Some(filled.into()),
            ..Default::default()
        };
        writeln!(out, "{}\n## {heading}", section_marker_line(&fields)).unwrap();
    }

    fn day(&mut self, profile: Profile, workday: bool) -> String {
        let mut s = String::new();
        // The template's sections, as in the demo template.
        self.section(&mut s, "weekly", "weekly-todo", "green", "07:00", "Weekly todo");
        for _ in 0..self.rng.range(3, 8) {
            let korean = self.rng.chance(0.5);
            s.push_str(if self.rng.chance(0.4) { "- [x] " } else { "- [ ] " });
            self.sentence(korean, &mut s);
            s.push('\n');
        }
        s.push('\n');
        self.section(&mut s, "markets", "stocks", "amber", "07:01", "Markets");
        for name in ["S&P 500", "Nasdaq", "KOSPI"] {
            let (whole, cents, change) = (self.rng.range(2000, 8000), self.rng.range(0, 99), self.rng.range(0, 9));
            writeln!(s, "- **{name}** {whole}.{cents:02} +0.{change}% · close").unwrap();
        }
        s.push('\n');
        self.section(&mut s, "calendar", "calendar", "blue", "07:01", "Today");
        for _ in 0..self.rng.range(1, 6) {
            let korean = self.rng.chance(0.5);
            write!(s, "- {:02}:00 ", self.rng.range(8, 19)).unwrap();
            self.sentence(korean, &mut s);
            s.push('\n');
        }
        s.push('\n');

        let article = match profile {
            Profile::Heavy => self.rng.chance(0.1),
            Profile::Large => self.rng.chance(0.35),
            Profile::Xl => true,
        };
        let transcripts = match profile {
            Profile::Heavy => 0,
            Profile::Large => usize::from(workday && self.rng.chance(0.7)),
            Profile::Xl => 2 * usize::from(workday),
        };
        let mut minute = 7 * 60 + self.rng.range(0, 90);
        for i in 0..self.rng.range(8, 25) {
            minute = (minute + self.rng.range(5, 50)).min(23 * 60 + 59);
            writeln!(s, "{}", marker_line(&format!("{:02}:{:02}", minute / 60, minute % 60), None, "")).unwrap();
            let korean = self.rng.chance(0.5);
            if article && i == 2 {
                // A pasted article: 3 to 10 KB of paragraphs.
                let (start, size) = (s.len(), self.rng.range(3_000, 10_000));
                while s.len() - start < size {
                    let n = self.rng.range(3, 7);
                    self.paragraph(korean, n, &mut s);
                    s.push('\n');
                }
            } else if (transcripts >= 1 && i == 4) || (transcripts == 2 && i == 6) {
                // A meeting transcript: 40 to 70 KB of speaker lines.
                let (start, size) = (s.len(), self.rng.range(40_000, 70_000));
                s.push_str("Meeting transcript\n\n");
                while s.len() - start < size {
                    write!(s, "{}: ", self.rng.pick(&["A", "B", "C", "D"])).unwrap();
                    let n = self.rng.range(1, 4);
                    self.paragraph(korean, n, &mut s);
                }
            } else {
                self.needles(&mut s);
                let n = self.rng.range(1, 4);
                self.paragraph(korean, n, &mut s);
            }
        }
        s
    }
}

impl Gen {
    /// A few words with their first letter large: a title or a heading.
    fn title(&mut self, words: usize) -> String {
        let mut out = String::new();
        for i in 0..words {
            let w = self.en.pick(&mut self.rng).to_owned();
            if i > 0 {
                out.push(' ');
            }
            let mut chars = w.chars();
            out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
            out.push_str(chars.as_str());
        }
        out
    }

    /// Paragraphs up to about `size` bytes.
    fn text(&mut self, size: usize, out: &mut String) {
        let start = out.len();
        while out.len() - start < size {
            let korean = self.rng.chance(0.3);
            self.needles(out);
            let n = self.rng.range(2, 6);
            self.paragraph(korean, n, out);
            out.push('\n');
        }
    }

    /// A note's file: a summary, then five or six sections, last changed on `updated`.
    fn note(&mut self, updated: NaiveDate) -> String {
        let mut s = format!("---\nstatus: {}\nupdated: {updated}\n---\n\n> ", if self.rng.chance(0.1) { "archived" } else { "active" });
        self.english_sentence(&mut s);
        s.push_str("\n\n");
        for _ in 0..self.rng.range(5, 6) {
            let words = self.rng.range(1, 3);
            writeln!(s, "## {}\n", self.title(words)).unwrap();
            let size = self.rng.range(1_000, 3_500);
            self.text(size, &mut s);
        }
        s
    }
}

/// `count` notes in `out`'s `notes/`, and `count` articles in its `articles/`.
fn beyond_days(g: &mut Gen, out: &Path, notes: usize, articles_n: usize, last: NaiveDate) {
    let mut total = 0;
    if notes > 0 {
        fs::create_dir_all(out.join("notes")).unwrap();
        let mut top = String::from("---\nkind: index\n---\n\n");
        // The index the notes being written are filed under, and its rows so far.
        let mut filing: Option<(String, String)> = None;
        let file = |filing: &mut Option<(String, String)>| {
            if let Some((name, rows)) = filing.take() {
                fs::write(out.join(format!("notes/{name}.md")), format!("---\nkind: index\n---\n\n{rows}")).unwrap();
            }
        };
        for n in 0..notes {
            let name = format!("{} {n}", g.title(2));
            if n % 20 == 0 {
                file(&mut filing);
                writeln!(top, "- [{name}]({}.md)", name.replace(' ', "%20")).unwrap();
                filing = Some((name, String::new()));
                continue;
            }
            let ago = g.rng.range(0, 1500) as u64;
            let text = g.note(last - Days::new(ago));
            total += text.len();
            fs::write(out.join(format!("notes/{name}.md")), text).unwrap();
            if let Some((_, rows)) = &mut filing {
                writeln!(rows, "- [{name}]({}.md)", name.replace(' ', "%20")).unwrap();
            }
        }
        file(&mut filing);
        fs::write(out.join("notes/index.md"), top).unwrap();
    }
    if articles_n > 0 {
        fs::create_dir_all(out.join("articles")).unwrap();
        for n in 0..articles_n {
            let title = format!("{} {n}", g.title(4));
            let kept = last - Days::new(g.rng.range(0, 700) as u64);
            let meta = articles::Meta { url: format!("https://articles.example/{n}"), title: title.clone(), site: "Example".into(), kept: Some(kept.to_string()), ..Default::default() };
            let mut body = String::new();
            let size = g.rng.range(15_000, 45_000);
            g.text(size, &mut body);
            total += body.len();
            fs::write(out.join(articles::path(&title)), articles::file(&meta, &body)).unwrap();
        }
    }
    eprintln!("{notes} notes and {articles_n} articles, {:.1} MB", total as f64 / 1e6);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(out), profile) = (args.get(1), args.get(2).map(String::as_str).unwrap_or("large")) else {
        eprintln!("usage: gen_journal <empty-dir> [heavy|large|xl] [notes] [articles]");
        std::process::exit(2);
    };
    let profile = match profile {
        "heavy" => Profile::Heavy,
        "large" => Profile::Large,
        "xl" => Profile::Xl,
        other => {
            eprintln!("unknown profile {other:?}: heavy, large or xl");
            std::process::exit(2);
        }
    };
    let out = Path::new(out);
    // Never write into a folder with anything in it: it could be a journal.
    if out.exists() && fs::read_dir(out).map(|mut d| d.next().is_some()).unwrap_or(true) {
        eprintln!("{} is not an empty folder", out.display());
        std::process::exit(1);
    }
    fs::create_dir_all(out).unwrap();

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let en = english_vocabulary(&mut rng, 50_000);
    let ko = korean_vocabulary(&mut rng, 40_000);
    let mut g = Gen { rng, en: Zipf::new(en), ko: Zipf::new(ko) };
    let last = NaiveDate::from_ymd_opt(2026, 10, 27).unwrap();
    let first = last - Days::new(3652);
    let mut total = 0;
    for day in first.iter_days().take_while(|d| *d <= last) {
        let text = g.day(profile, day.weekday().num_days_from_monday() < 5);
        total += text.len();
        fs::write(out.join(format!("{day}.md")), text).unwrap();
    }
    eprintln!("3653 days, {:.1} MB, in {}", total as f64 / 1e6, out.display());
    let count = |at: usize| args.get(at).and_then(|n| n.parse().ok()).unwrap_or(0);
    beyond_days(&mut g, out, count(3), count(4), last);
}
