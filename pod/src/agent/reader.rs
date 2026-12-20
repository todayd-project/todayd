//! A page as an article to read in the app (epic `reader.md`): its main
//! content as markdown, measured, and judged by code whether it would read
//! well there. No model is asked: a judgement for every link would cost
//! too much, and a wrong one by code costs me a click (the reader opens
//! the browser, a link's menu reads a page here).
//!
//! The main content is found by Mozilla's Readability (Firefox's Reader
//! View rules, `dom_smoothie`), which also writes it as markdown. A page is
//! a stranger's file and the parser may panic or run long, so it is read
//! in a process of its own (`article-text`, as a PDF's text is), and the
//! page's HTML never leaves the pod: a device gets markdown only.
//!
//! The judge asks "would the reader be good?", not "what kind of page is
//! this?": enough prose in real paragraphs, most of the text in them. A
//! tweet, a quote page, a shop, a site's front page, a paywall's teaser and
//! a page that needs scripts all fail it and stay the browser's. Its
//! numbers come from a corpus of my own journal's links
//! (`examples/reader_corpus.rs`).

use std::{
    io::{Read, Write},
    path::Path,
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use todayd_core::articles;

use super::web;

/// The most a reader's process may use, in KB, and how long it may take.
const MEMORY: usize = 1024 * 1024;
const TIME: Duration = Duration::from_secs(15);
/// The most HTML read, and the most its answer may be.
const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_ANSWER: usize = 4 * 1024 * 1024;
/// The most elements of a page the parser looks at.
const MAX_ELEMENTS: usize = 60_000;

/// A paragraph is prose from this many words on: a sentence or two, not a
/// label, a number with its name or a menu's item.
const PROSE_PARAGRAPH: usize = 20;
/// And up to this many: a longer run of words with no break is a chart's
/// description or a table read as a line, not a paragraph.
const LONGEST_PARAGRAPH: usize = 600;
/// The prose a page must have to be read here: three minutes of reading
/// (`articles::WORDS_A_MINUTE`), in at least this many paragraphs. The
/// reader is for long reads only (the developer, 2026-12-05, after a blog
/// post of 186 words was kept: "long read (minimum 3 minutes) only"); a
/// short news item or post is the browser's, whatever the page calls itself.
const MIN_PROSE: usize = 3 * articles::WORDS_A_MINUTE;
const MIN_PARAGRAPHS: usize = 4;
/// The fewest words of prose to a picture: a page with more pictures than
/// that is a log of photos with lines between them, to look at and not to
/// read (the same day: "heavy on photos and less on reading").
const PROSE_A_PICTURE: usize = 25;
/// The share of a page's words that must be in its prose, in per cent: a
/// page of tables, lists and links with a few paragraphs among them isn't
/// one to read.
const MIN_PROSE_SHARE: usize = 40;
/// The most pictures an article keeps.
pub const MAX_PICTURES: usize = 30;

/// A page's main content, with what the judge goes by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extracted {
    pub title: String,
    pub author: String,
    /// The site's name as the page gives it, or its host.
    pub site: String,
    /// The day it says it was published, `YYYY-MM-DD`.
    pub published: Option<String>,
    /// The main content as markdown, without its title; its pictures still
    /// at their web addresses (`pictures`).
    pub markdown: String,
    /// The text's words (`units`).
    pub words: usize,
    /// The words in prose paragraphs, and how many of those there are.
    pub prose: usize,
    pub paragraphs: usize,
    /// The pictures of the article the page has, those past `MAX_PICTURES`
    /// that the markdown leaves out among them.
    #[serde(default)]
    pub pictures: usize,
    /// The figures the page draws itself (`drawn`): charts the copy can't
    /// have.
    #[serde(default)]
    pub drawn: usize,
    /// The page says it is an article: `og:type`, a `NewsArticle` or
    /// `BlogPosting` block, or a date it was published. Not judged by (every
    /// blog says so): shown by the corpus's tool.
    pub labelled: bool,
    /// The page says it isn't free to read: what was fetched may be its
    /// opening only.
    pub paid: bool,
    /// The address the page names as its own (`rel="canonical"`, or
    /// `og:url`), when it is a web address: a link may be written with it
    /// though the page was reached by another.
    #[serde(default)]
    pub canonical: Option<String>,
}

/// Where a page is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Reader,
    /// The browser, and why, in words for me.
    Browser(&'static str),
}

/// Whether `page` would read well in the app.
pub fn judge(page: &Extracted) -> Verdict {
    // A page that says it isn't free often has its whole text all the same
    // (a metered wall), so it is measured as any page, not refused: what
    // was fetched of a real teaser is a paragraph or two.
    if page.prose < MIN_PROSE || page.paragraphs < MIN_PARAGRAPHS {
        return Verdict::Browser(if page.paid { "The page says it isn't free to read, and only its opening was fetched" } else { "The page is a short read, under three minutes" });
    }
    if page.prose < page.pictures * PROSE_A_PICTURE {
        return Verdict::Browser("The page is mostly pictures");
    }
    if page.prose * 100 < page.words * MIN_PROSE_SHARE {
        return Verdict::Browser("The page is mostly lists, tables or links");
    }
    Verdict::Reader
}

/// A text's length in words, as a reader counts them: a word of a language
/// written with spaces is one, and Korean, Chinese and Japanese text counts
/// by its characters, two and a half to a word (they read at about that
/// rate, and Korean's words between spaces are each several of English's).
pub fn units(text: &str) -> usize {
    let mut tenths = 0usize;
    for word in text.split_whitespace() {
        let dense = word.chars().filter(|c| is_dense(*c)).count();
        if dense > 0 {
            tenths += dense * 4;
        } else if word.chars().any(char::is_alphanumeric) {
            tenths += 10;
        }
    }
    tenths / 10
}

/// Hangul, kana and Han characters.
fn is_dense(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7A3}')
}

static LINKED_IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\s*(!\[[^\]]*\]\([^)]*\))\s*\]\([^)]*\)").unwrap());
static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"!\[([^\]]*)\]\(\s*([^)\s]*)(?:\s+"[^"]*")?\s*\)"#).unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\[([^\]]*)\]\(\s*([^)\s]*)(?:\s+"[^"]*")?\s*\)"#).unwrap());
static AUTOLINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(([a-zA-Z][a-zA-Z0-9+.-]*):[^>\s]*)>").unwrap());
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s").unwrap());

/// The pictures in an article's markdown: each one's words and address.
pub fn pictures(markdown: &str) -> Vec<(String, String)> {
    IMAGE.captures_iter(markdown).map(|c| (c[1].to_owned(), c[2].to_owned())).collect()
}

/// `markdown` with each picture's address given by `to` (its words and its
/// address now) and `after` written after its link, or the picture taken
/// out where `to` gives none; a line left empty by it goes too.
pub fn with_pictures(markdown: &str, after: &str, mut to: impl FnMut(&str, &str) -> Option<String>) -> String {
    let mut out = String::with_capacity(markdown.len());
    for line in markdown.split_inclusive('\n') {
        let had = IMAGE.is_match(line);
        let changed = IMAGE.replace_all(line, |c: &regex::Captures| match to(&c[1], &c[2]) {
            Some(address) => format!("![{}]({address}){after}", &c[1]),
            None => String::new(),
        });
        if had && changed.trim().is_empty() {
            continue;
        }
        out.push_str(&changed);
    }
    tidy(&out)
}

/// At most one empty line in a row, no spaces at a line's end, none at the
/// text's start or end.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut empty = true;
    for line in text.lines() {
        // A zero-width space alone is a blank line some editors write.
        let line = line.trim_end().trim_end_matches('\u{200b}').trim_end();
        if line.trim_matches(|c: char| c.is_whitespace() || c == '\u{200b}' || c == '\u{a0}').is_empty() {
            if !empty {
                out.push('\n');
            }
            empty = true;
        } else {
            out.push_str(line);
            out.push('\n');
            empty = false;
        }
    }
    out.trim_end().to_owned()
}

/// A line's text as it is read: no picture, a link as its words, no marks
/// of emphasis or of a heading.
fn plain(line: &str) -> String {
    let line = IMAGE.replace_all(line, "");
    let line = LINK.replace_all(&line, "$1");
    line.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '#' | '>' | '\\')).collect()
}

/// How far after an element's start a link is still taken for its own, in
/// bytes of HTML: a long footnote with its way back at its end.
const OWN_LINK_WITHIN: usize = 8000;

/// For each element of `html` with an `id`, the place in the page its own
/// link goes to: the first `href="#…"` in its tag or after it, before the
/// next element with an `id`. A footnote and its reference are such a pair,
/// each with a link to the other: `<a id="footnote-anchor-1"
/// href="#footnote-1">`, or `<sup id="fnref1"><a href="#fn1">` and `<li
/// id="fn1">… <a href="#fnref1">`.
fn own_links(html: &str) -> std::collections::HashMap<String, String> {
    let mut links = std::collections::HashMap::new();
    let mut last: Option<(String, usize)> = None;
    let mut from = 0;
    while let Some(at) = html[from..].find('<').map(|i| i + from) {
        let end = at + web::tag_end(&html[at..]);
        let tag = &html[at..end];
        from = end;
        if !tag[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        if let Some(id) = web::attribute(tag, "id").filter(|id| !id.is_empty()) {
            last = Some((id, at));
        }
        if let Some(to) = web::attribute(tag, "href").and_then(|h| h.strip_prefix('#').map(str::to_owned)).filter(|to| !to.is_empty())
            && let Some((id, since)) = &last
            && at - since <= OWN_LINK_WITHIN
            && !links.contains_key(id)
        {
            links.insert(id.clone(), to);
        }
    }
    links
}

/// The most words of a passage a link names, and the most characters, as
/// the app's own links to a passage have them (`src/passage.ts`).
const PASSAGE_WORDS: usize = 5;
const PASSAGE_CHARS: usize = 48;

/// What a link to the passage that starts the line `n` of `lines` ends
/// with, as the app writes it (`#:~:text=first%20words`, `src/passage.ts`:
/// letters, digits and `.!'` as they are, the rest as `%XX`). A line of a
/// word or two (a footnote's number by itself) names the lines after it.
/// `None` with no words to name.
fn passage_at(lines: &[&str], n: usize) -> Option<String> {
    let words = |line: &str| -> Vec<String> { plain(&LIST_ITEM.replace(line, "")).split_whitespace().map(str::to_owned).collect() };
    let mut named: Vec<String> = Vec::new();
    for line in lines.iter().skip(n).take(6) {
        named.extend(words(line));
        if named.len() >= PASSAGE_WORDS {
            break;
        }
    }
    // The number alone says nothing of where it is.
    if named.len() < 3 {
        return None;
    }
    let start: String = named[..named.len().min(PASSAGE_WORDS)].join(" ").chars().take(PASSAGE_CHARS).collect();
    let mut held = String::new();
    for c in start.trim().chars() {
        if c.is_alphanumeric() || matches!(c, '.' | '!' | '\'') {
            held.push(c);
        } else {
            let mut bytes = [0; 4];
            for b in c.encode_utf8(&mut bytes).bytes() {
                held.push_str(&format!("%{b:02X}"));
            }
        }
    }
    Some(format!("#:~:text={held}"))
}

/// The readable markdown of what the parser wrote for the page at `at`,
/// titled `title`: a picture that is a link is the picture alone, a link
/// within the page is its words, unless it is one of a pair that link each
/// other (a footnote and its reference, `own`: `own_links` of the page):
/// then it links the passage the other is at, in the app's own form, which
/// opens the copy there (the developer, 2026-12-12: an essay's two
/// footnotes kept as a bare "1" and "2" in the text). An address has no `&amp;`, a picture that
/// isn't one of the article's (a logo, an avatar, a placeholder, one not at
/// a web address) is taken out with the pictures past `MAX_PICTURES`, a link
/// that isn't to a web page or a mail address is its words, and the title
/// isn't said again at the top. With it, how many pictures the article has,
/// those left out for their number counted.
fn clean(markdown: &str, title: &str, at: &Url, own: &std::collections::HashMap<String, String>) -> (String, usize) {
    let text = LINKED_IMAGE.replace_all(markdown, "$1");
    // Where in the page a link goes, if within it: what follows `#`.
    let within = |address: &str| -> Option<String> {
        if let Some(id) = address.strip_prefix('#') {
            return Some(id.to_owned());
        }
        let to = at.join(address).ok()?;
        (to.as_str().split('#').next() == at.as_str().split('#').next()).then(|| to.fragment().unwrap_or_default().to_owned())
    };
    // The line each link within the page is on, by where it goes: an element is found in the text by its own link.
    let lines: Vec<&str> = text.lines().collect();
    let mut line_of: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (n, line) in lines.iter().enumerate() {
        for c in LINK.captures_iter(line) {
            if let Some(id) = within(&c[2].replace("&amp;", "&")).filter(|id| !id.is_empty()) {
                line_of.entry(id).or_insert(n);
            }
        }
    }
    // The passage the element `id` is at: it has a link of its own, to an element whose own link comes back to it.
    let passage_of = |id: &str| -> Option<String> {
        let back = own.get(id)?;
        (own.get(back).map(String::as_str) == Some(id)).then(|| line_of.get(back)).flatten().and_then(|n| passage_at(&lines, *n))
    };
    let page = at.as_str().split('#').next().unwrap_or_default().replace('(', "%28").replace(')', "%29");
    let text = LINK.replace_all(&text, |c: &regex::Captures| {
        let whole = c.get(0).unwrap();
        // An image's own `[alt](src)` is left for the pass below.
        if text[..whole.start()].ends_with('!') {
            return whole.as_str().to_owned();
        }
        let (words, address) = (&c[1], c[2].replace("&amp;", "&"));
        if address.is_empty() {
            return words.to_owned();
        }
        if let Some(id) = within(&address) {
            return match passage_of(&id).filter(|_| !words.trim().is_empty()) {
                Some(passage) => format!("[{}]({page}{passage})", words.trim()),
                None => words.to_owned(),
            };
        }
        // To a web page or a mail address only, and written whole: a link a
        // page made to a file of my journal (`notes/…`, a relative address in
        // a file of mine), to the app itself (`todayd:…`) or to anything else
        // is its words.
        let Some(to) = at.join(&address).ok().filter(|to| matches!(to.scheme(), "http" | "https" | "mailto")) else {
            return words.trim().to_owned();
        };
        if words.trim().is_empty() {
            return String::new();
        }
        format!("[{}]({to})", words.trim())
    });
    // The same for an address in angle brackets.
    let text = AUTOLINK.replace_all(&text, |c: &regex::Captures| if matches!(c[2].to_ascii_lowercase().as_str(), "http" | "https" | "mailto") { c[0].to_owned() } else { c[1].to_owned() });
    let mut kept = 0;
    let text = with_pictures(&text, "", |_, address| {
        let address = address.replace("&amp;", "&");
        let url = at.join(&address).ok().filter(|u| matches!(u.scheme(), "http" | "https") && web::plain_address(u))?;
        kept += 1;
        (kept <= MAX_PICTURES).then(|| url.to_string())
    });
    // The title is the reader's to draw: not twice.
    let said = |line: &str| !title.is_empty() && web::one_line(&plain(line)).eq_ignore_ascii_case(&web::one_line(title));
    let text = match text.split_once('\n') {
        Some((first, rest)) if said(first) => tidy(rest),
        None if said(&text) => String::new(),
        _ => text,
    };
    (text, kept)
}

/// An article's words, the words in its prose paragraphs, and how many of
/// those it has. A paragraph is a block of the markdown, or each item of a
/// list; prose is one of `PROSE_PARAGRAPH` to `LONGEST_PARAGRAPH` words
/// that isn't a heading and isn't mostly links. A table's rows and code
/// aren't counted at all: an essay with a table or a listing in it is
/// still an essay, and a page that is only tables has no prose anyway.
fn measure(markdown: &str) -> (usize, usize, usize) {
    let (mut words, mut prose, mut paragraphs) = (0, 0, 0);
    let mut count = |paragraph: &str| {
        let all = units(&plain(paragraph));
        words += all;
        let linked: usize = LINK.captures_iter(&IMAGE.replace_all(paragraph, "")).map(|c| units(&c[1])).sum();
        if (PROSE_PARAGRAPH..=LONGEST_PARAGRAPH).contains(&all) && linked * 2 < all && !paragraph.trim_start().starts_with('#') {
            prose += all;
            paragraphs += 1;
        }
    };
    let mut fenced = false;
    let mut block: Vec<&str> = Vec::new();
    for line in markdown.lines().chain([""]) {
        let start = line.trim_start();
        if start.starts_with("```") {
            fenced = !fenced;
        }
        let skipped = fenced || start.starts_with("```") || start.starts_with('|');
        if !skipped && !start.is_empty() {
            block.push(line);
            continue;
        }
        if block.iter().filter(|l| LIST_ITEM.is_match(l)).count() > 1 {
            block.iter().for_each(|l| count(l));
        } else if !block.is_empty() {
            count(&block.join("\n"));
        }
        block.clear();
    }
    (words, prose, paragraphs)
}

/// What a `<figure>` holds when the reader can keep it: a picture, or text
/// of its own (a listing, a table, a quote).
const KEPT_IN_A_FIGURE: [&str; 8] = ["<img", "<picture", "<pre", "<code", "<table", "<blockquote", "<video", "<audio"];

/// How many of a page's figures it draws itself, once it runs in a
/// browser: a `<figure>` with none of `KEPT_IN_A_FIGURE` in it, so a
/// canvas, an inline drawing or an empty box a script fills. The pod runs no
/// script, and the copy has the figure's caption with nothing over it (the
/// developer, 2026-12-09: a report kept with its 44 charts missing, each a
/// title and an empty `<div>` in what was fetched). Counted on the whole
/// page, not the article's part of it alone: a site's furniture is seldom
/// a `<figure>`, and one with a picture in it isn't counted.
pub fn drawn(html: &str) -> usize {
    let lower = html.to_ascii_lowercase();
    let mut count = 0;
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("<figure") {
        let after = &rest[at + "<figure".len()..];
        // `<figure>` or `<figure class=…>`, not `<figurexyz>` or `<figcaption>`.
        if !after.starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
            rest = after;
            continue;
        }
        let end = after.find("</figure").unwrap_or(after.len());
        if !KEPT_IN_A_FIGURE.iter().any(|kept| after[..end].contains(kept)) {
            count += 1;
        }
        rest = &after[end..];
    }
    count
}

/// What a page's own labels say: that it is an article (`og:type`, or a
/// block of structured data whose type is an article's), and that it isn't
/// free to read.
fn labels(html: &str) -> (bool, bool) {
    let lower = html.to_ascii_lowercase();
    let mut article = false;
    for (at, _) in lower.match_indices("<meta") {
        let tag = &html[at..at + web::tag_end(&html[at..])];
        if web::attribute(tag, "property").or_else(|| web::attribute(tag, "name")).is_some_and(|p| p.eq_ignore_ascii_case("og:type")) && web::attribute(tag, "content").is_some_and(|c| c.trim().eq_ignore_ascii_case("article")) {
            article = true;
        }
    }
    let mut paid = false;
    for (at, _) in lower.match_indices("application/ld+json") {
        let block = &lower[at..];
        let block = &block[..block.find("</script").unwrap_or(block.len())];
        let block: String = block.chars().filter(|c| !c.is_whitespace()).collect();
        for kind in ["article", "newsarticle", "blogposting", "reportagenewsarticle", "opinionnewsarticle", "analysisnewsarticle", "techarticle", "scholarlyarticle"] {
            article |= block.contains(&format!("\"@type\":\"{kind}\"")) || block.contains(&format!("\"@type\":[\"{kind}\""));
        }
        paid |= block.contains("\"isaccessibleforfree\":false") || block.contains("\"isaccessibleforfree\":\"false\"");
    }
    (article, paid)
}

/// The address the page gives as its own: its `<link rel="canonical">`, else
/// its `og:url`; a web address, whole.
fn canonical(html: &str, at: &Url) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let whole = |address: String| at.join(address.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some()).map(|u| u.to_string());
    for (found, _) in lower.match_indices("<link") {
        let tag = &html[found..found + web::tag_end(&html[found..])];
        if web::attribute(tag, "rel").is_some_and(|rel| rel.split_whitespace().any(|r| r.eq_ignore_ascii_case("canonical")))
            && let Some(address) = web::attribute(tag, "href").and_then(whole)
        {
            return Some(address);
        }
    }
    for (found, _) in lower.match_indices("<meta") {
        let tag = &html[found..found + web::tag_end(&html[found..])];
        if web::attribute(tag, "property").or_else(|| web::attribute(tag, "name")).is_some_and(|p| p.eq_ignore_ascii_case("og:url"))
            && let Some(address) = web::attribute(tag, "content").and_then(whole)
        {
            return Some(address);
        }
    }
    None
}

/// The page's title without the site's name after it ("… | Oak Papers").
fn without_site(title: &str, site: &str) -> String {
    let title = web::one_line(title);
    if site.is_empty() {
        return title;
    }
    for mark in [" | ", " - ", " – ", " — ", " · "] {
        if let Some((before, after)) = title.rsplit_once(mark)
            && after.trim().eq_ignore_ascii_case(site.trim())
            && !before.trim().is_empty()
        {
            return before.trim().to_owned();
        }
    }
    title
}

/// The main content of the page `html`, served from `at`. In the caller's
/// own process: only `article_from_stdin` and tests call it.
pub fn extract(html: &str, at: &Url) -> Result<Extracted, String> {
    use dom_smoothie::{Config, Readability, TextMode};
    let config = Config { text_mode: TextMode::Markdown, max_elements_to_parse: MAX_ELEMENTS, ..Default::default() };
    let mut reader = Readability::new(html, Some(at.as_str()), Some(config)).map_err(|e| format!("The page couldn't be read: {e}"))?;
    let article = reader.parse().map_err(|e| format!("The page has no article to read: {e}"))?;
    let (labelled, paid) = labels(html);
    let host = at.host_str().unwrap_or_default().trim_start_matches("www.").to_owned();
    let site = article.site_name.as_ref().map(|s| web::one_line(s)).filter(|s| !s.is_empty()).unwrap_or(host);
    let title = without_site(&article.title, &site);
    let author: String = article.byline.as_ref().map(|b| web::one_line(b)).unwrap_or_default().chars().take(80).collect();
    let published = article.published_time.as_ref().and_then(|t| t.get(..10)).filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()).map(str::to_owned);
    let (markdown, pictures) = clean(&article.text_content, &title, at, &own_links(html));
    let (words, prose, paragraphs) = measure(&markdown);
    Ok(Extracted { title, author, site, labelled: labelled || published.is_some(), published, markdown, words, prose, paragraphs, pictures, drawn: drawn(html), paid, canonical: canonical(html, at) })
}

/// The pod's `article-text` command: reads a page's HTML from its input and
/// writes its `Extracted` as JSON. Run only by `read`, as a process of its
/// own.
pub fn article_from_stdin(at: &str) -> std::io::Result<()> {
    let at = Url::parse(at).map_err(|e| std::io::Error::other(e.to_string()))?;
    let mut html = Vec::new();
    std::io::stdin().lock().take(MAX_HTML as u64).read_to_end(&mut html)?;
    let page = extract(&String::from_utf8_lossy(&html), &at).map_err(std::io::Error::other)?;
    std::io::stdout().lock().write_all(&serde_json::to_vec(&page)?)
}

/// The main content of the page `html`, served from `at`, read by `reader`'s
/// `article-text` command in a process of its own. Blocks: call it off the
/// runtime's threads.
pub fn read(reader: &Path, html: Vec<u8>, at: &Url) -> Result<Extracted, String> {
    match web::in_a_process(reader, "article-text", Some(at.as_str()), html, MEMORY, TIME, MAX_ANSWER).map_err(|e| format!("The page couldn't be read: {e}"))? {
        None => Err(format!("The page took more than {} seconds to read", TIME.as_secs())),
        Some((false, _)) => Err("The page has no article to read".into()),
        Some((true, answer)) => serde_json::from_slice(&answer).map_err(|_| "The page couldn't be read".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> Url {
        Url::parse("https://www.example.org/p/an-essay").unwrap()
    }

    const PARAGRAPH: &str = "For most of the year, getting better bread needed keeping better flour, and the two rose together across every field that people cared to measure with any care at all.";

    /// A page with a site's furniture around `inside`.
    fn page(head: &str, inside: &str) -> String {
        format!(
            r#"<!doctype html><html><head><title>An Essay on Answers | Example Review</title><meta property="og:site_name" content="Example Review">{head}</head><body>
<nav><a href="/">Home</a> <a href="/about">About</a> <a href="/subscribe">Subscribe</a></nav>
<header><img src="/img/logo.png" alt="Example Review"></header>
<article><h1>An Essay on Answers</h1>{inside}</article>
<aside><h3>Most read</h3><ul><li><a href="/p/one">One more story to read</a></li><li><a href="/p/two">Another story</a></li></ul></aside>
<footer><p>© Example Review. <a href="/terms">Terms</a> <a href="/privacy">Privacy</a></p></footer>
</body></html>"#
        )
    }

    fn essay(paragraphs: usize) -> String {
        (0..paragraphs).map(|i| format!("<p>{PARAGRAPH} ({i})</p>")).collect()
    }

    #[test]
    fn the_figures_a_page_draws_itself_are_counted() {
        // As the report that was kept with no chart: a label, a title and a box a script fills.
        let chart = r#"<figure class="figure" id="fig-1"><span>FIG. II.1</span><h3 class="figureTitle">Tokens by week</h3><div class="figurePending"></div></figure>"#;
        let inside = format!(
            r#"{}{chart}{chart}<figure><canvas aria-label="cover"></canvas></figure><FIGURE><svg viewBox="0 0 10 10"></svg><figcaption>Drawn inline</figcaption></FIGURE>
<figure><img src="https://cdn.example/chart.png" alt="A chart"><figcaption>A picture</figcaption></figure><figure class="highlight"><pre><code>let a = 1;</code></pre></figure><figure><table><tr><td>1</td></tr></table></figure><figure><blockquote>Said.</blockquote></figure>"#,
            essay(20)
        );
        let read = extract(&page("", &inside), &at()).unwrap();
        assert_eq!(read.drawn, 4, "{read:?}");
        assert_eq!(read.pictures, 1);
        // A page with no figure, or an unclosed one, or a tag that only starts alike.
        assert_eq!(drawn("<p>None</p><figcaption>x</figcaption><figures></figures>"), 0);
        assert_eq!(drawn("<figure><div></div>"), 1);
        assert_eq!(extract(&page("", &essay(20)), &at()).unwrap().drawn, 0);
    }

    #[test]
    fn an_essay_is_read_here_with_its_structure_and_none_of_the_site() {
        let inside = format!(
            r##"<p>By <a href="/authors/a">A. Writer</a></p>{}<h2>The second part</h2><p>It has <em>emphasis</em>, a <a href="https://other.example/source?a=1&amp;b=2">link out</a>, and a note<a href="#footnote-1">1</a>.</p>
<blockquote><p>A quoted line of some length, to see that a quote stays a quote.</p></blockquote><ul><li>One point</li><li>Another point</li></ul>
<figure><a href="https://cdn.example/full/chart.png"><img src="https://cdn.example/chart.png?w=1456&amp;q=80" alt="Unanimous MVP votes by decade"></a><figcaption>Votes by decade</figcaption></figure>
<p><img src="/img/avatar-writer.png" alt="A. Writer"></p><p>See <a href="/about">the about page</a>, <a href="todayd:workflows">a trap</a>, <a href="../notes/Private.md">another</a>, <a href="javascript:alert(1)">a script</a> and <a href="mailto:a@example.org">write</a>.</p>{}"##,
            essay(14),
            essay(13)
        );
        let html = page(r#"<meta property="og:type" content="article"><meta property="article:published_time" content="2026-12-04T11:02:13+00:00"><link rel="canonical" href="https://writer.example/p/an-essay">"#, &inside);
        let read = extract(&html, &at()).unwrap();
        assert_eq!((read.title.as_str(), read.site.as_str(), read.published.as_deref()), ("An Essay on Answers", "Example Review", Some("2026-12-04")));
        assert_eq!(read.canonical.as_deref(), Some("https://writer.example/p/an-essay"));
        assert!(read.labelled && !read.paid);
        assert_eq!(judge(&read), Verdict::Reader, "{read:?}");
        let text = &read.markdown;
        assert!(text.contains("## The second part"), "{text}");
        assert!(text.contains("*emphasis*") || text.contains("_emphasis_"), "{text}");
        assert!(text.contains("[link out](https://other.example/source?a=1&b=2)"), "{text}");
        assert!(text.contains("note1.") && !text.contains("#footnote"), "{text}");
        // A link is to the web or a mail address, whole; one into my journal or the app is its words.
        assert!(text.contains("[the about page](https://www.example.org/about)"), "{text}");
        assert!(text.contains("[write](mailto:a@example.org)"), "{text}");
        assert!(text.contains("a trap, ") && text.contains("a script and") && !text.contains("todayd:") && !text.contains("javascript:") && !text.contains("](../notes"), "{text}");
        assert!(text.contains("> A quoted line"), "{text}");
        assert!(text.contains("One point"), "{text}");
        // The picture alone, not a link around it; no avatar.
        assert_eq!(pictures(text), [("Unanimous MVP votes by decade".to_owned(), "https://cdn.example/chart.png?w=1456&q=80".to_owned())], "{text}");
        assert!(!text.contains("full/chart.png"), "{text}");
        // None of the site: its menu, its side list, its foot; and the title once, the reader's.
        for gone in ["Subscribe", "Most read", "Terms", "# An Essay on Answers"] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        assert!(read.paragraphs >= 7 && read.prose >= 190 && read.words >= read.prose, "{read:?}");
    }

    #[test]
    fn a_footnote_and_its_reference_link_each_other_by_their_passages() {
        // As Substack writes them, the number in a block of its own; and as most blogs do, a list with a way back.
        let inside = format!(
            r##"{}<p>A handful said as much of rowing alone.<a class="footnote-anchor" id="footnote-anchor-1" href="#footnote-1" target="_self">1</a></p><p>Something more important we could be doing (see it).<sup id="fnref2"><a href="#fn2">2</a></sup> And a link to <a href="#nowhere">nowhere</a>.</p>{}
<div class="footnote"><a id="footnote-1" href="#footnote-anchor-1" class="footnote-number">1</a><div class="footnote-content"><p>A fair worry: are these rowers just tired of it all?</p></div></div>
<ol><li id="fn2">Rowing is the outdoor equivalent of knitting, one could say. <a href="#fnref2">↩</a></li></ol>"##,
            essay(14),
            essay(13)
        );
        let text = extract(&page("", &inside), &at()).unwrap().markdown;
        let page = at().to_string();
        // The references, to where their notes start.
        // A number in a block of its own is the note's first word: the app reads a passage across lines.
        assert!(text.contains(&format!("rowing alone.[1]({page}#:~:text=1%20A%20fair%20worry%3A%20are)")), "{text}");
        assert!(text.contains(&format!("[2]({page}#:~:text=Rowing%20is%20the%20outdoor%20equivalent)")), "{text}");
        // The notes, back to the paragraphs they are of.
        assert!(text.contains(&format!("[1]({page}#:~:text=A%20handful%20said%20as%20much)")), "{text}");
        assert!(text.contains(&format!("[↩]({page}#:~:text=Something%20more%20important%20we%20could)")), "{text}");
        // A link within the page that is no such pair is its words, as before.
        assert!(text.contains("a link to nowhere.") && !text.contains("](#"), "{text}");
    }

    #[test]
    fn a_page_of_numbers_a_front_page_and_a_short_post_stay_the_browsers() {
        // A quote page: labels and numbers, two sentences.
        let rows: String = (0..30).map(|i| format!("<li>Previous Close {i}.68</li>")).collect();
        let quote = page("", &format!("<p>NYSE - Delayed Quote USD</p><ul>{rows}</ul><p>Trailing total returns as of today, which may include dividends or other distributions of the fund.</p><table><tr><td>YTD</td><td>31.37%</td></tr></table>"));
        // A front page: headlines, each a link.
        let heads: String = (0..40).map(|i| format!(r#"<div class="card"><a href="/p/{i}">A headline about something that happened today, number {i}, and why it matters to readers</a></div>"#)).collect();
        let front = page("", &heads);
        // A post of two lines.
        let post = page("", "<p>Two unprecedented things happened this year.</p><p>Read the essay.</p>");
        for (name, html) in [("quote", quote), ("front", front), ("post", post)] {
            match extract(&html, &at()) {
                Ok(read) => assert!(matches!(judge(&read), Verdict::Browser(_)), "{name}: {read:?}"),
                Err(_) => {}
            }
        }
    }

    #[test]
    fn only_a_long_read_is_read_here_whatever_the_page_calls_itself() {
        // A news item of a minute's reading, which says it is an article: the browser's.
        let head = r#"<script type="application/ld+json">{"@context": "https://schema.org", "@type": "NewsArticle", "headline": "An Essay on Answers"}</script>"#;
        let news = extract(&page(head, &essay(8)), &at()).unwrap();
        assert!(news.labelled && news.prose < MIN_PROSE, "{news:?}");
        assert!(matches!(judge(&news), Verdict::Browser(why) if why.contains("three minutes")), "{news:?}");
        // Three minutes of prose and more, with no label at all: read here.
        let long = extract(&page("", &essay(26)), &at()).unwrap();
        assert!(!long.labelled && long.prose >= MIN_PROSE, "{long:?}");
        assert_eq!(judge(&long), Verdict::Reader, "{long:?}");
    }

    #[test]
    fn a_log_of_photos_with_lines_between_them_stays_the_browsers() {
        // A travel post: two photos, a paragraph, forty times. Long enough, and to look at.
        let photos = |n: usize| (0..n).map(|i| format!(r#"<p><img src="https://cdn.example/photo-{i}.jpg" alt=""></p><p><img src="https://cdn.example/plate-{i}.jpg" alt=""></p><p>{PARAGRAPH} ({i})</p>"#)).collect::<String>();
        let log = extract(&page("", &photos(40)), &at()).unwrap();
        // Every picture is counted, those past the most an article keeps too.
        assert_eq!((log.pictures, pictures(&log.markdown).len()), (80, MAX_PICTURES), "{:?}", log.pictures);
        assert!(log.prose >= MIN_PROSE, "{}", log.prose);
        assert!(matches!(judge(&log), Verdict::Browser(why) if why.contains("pictures")), "{:?}", judge(&log));
        // A guide with a photo every few paragraphs is still one to read.
        let guide = extract(&page("", &format!("{}{}", photos(8), essay(26))), &at()).unwrap();
        assert_eq!(guide.pictures, 16);
        assert_eq!(judge(&guide), Verdict::Reader, "{} {}", guide.prose, guide.pictures);
    }

    #[test]
    fn a_page_that_says_it_isnt_free_is_read_here_only_with_its_whole_text() {
        let head = r#"<script type="application/ld+json">{"@type":"NewsArticle","isAccessibleForFree": false}</script>"#;
        let teaser = extract(&page(head, &essay(6)), &at()).unwrap();
        assert!(teaser.paid);
        assert!(matches!(judge(&teaser), Verdict::Browser(why) if why.contains("free")), "{teaser:?}");
        // A metered wall with the whole text in the page is read here.
        let whole = extract(&page(head, &essay(26)), &at()).unwrap();
        assert!(whole.paid);
        assert_eq!(judge(&whole), Verdict::Reader, "{whole:?}");
    }

    #[test]
    fn an_essay_with_a_table_and_a_listing_is_still_an_essay() {
        let rows: String = (0..60).map(|i| format!("<tr><td>Feature number {i} of the product</td><td>Yes it has it</td><td>From $4 per thousand</td></tr>")).collect();
        let code: String = (0..80).map(|i| format!("let value_{i} = compute(input_{i}, &mut state);\n")).collect();
        let inside = format!("{}<table><thead><tr><th>Feature</th><th>Ours</th><th>Price</th></tr></thead><tbody>{rows}</tbody></table><pre><code>{code}</code></pre>{}", essay(13), essay(13));
        let read = extract(&page("", &inside), &at()).unwrap();
        assert_eq!(judge(&read), Verdict::Reader, "{} {} {}", read.words, read.prose, read.paragraphs);
        assert!(read.markdown.contains("| Feature number 3 of the product |"), "{}", read.markdown);
        // The same table and listing with no essay round them isn't one.
        let bare = format!("<p>Compare the plans.</p><table><tbody>{rows}</tbody></table><pre><code>{code}</code></pre>");
        if let Ok(read) = extract(&page("", &bare), &at()) {
            assert!(matches!(judge(&read), Verdict::Browser(_)), "{read:?}");
        }
    }

    #[test]
    fn korean_is_counted_by_its_characters() {
        assert_eq!(units("one two three, four — five"), 5);
        // 25 Hangul characters: ten words.
        assert_eq!(units("인공지능이 대중문화 전반에서 큰 파장을 불러오고 있는 가운데"), 10);
        let paragraph = "한 지역 도서관이 주말마다 여는 글쓰기 모임에 참가자가 꾸준히 늘면서, 이번 달부터는 평일 저녁에도 같은 모임을 열고 참가 신청을 온라인으로도 받기로 했다고 도서관 측이 밝혔으며, 모임에서 나온 글 가운데 일부는 해마다 작은 책으로 묶어 열람실에 둔다고 덧붙였다.";
        let html = page(r#"<meta property="og:type" content="article">"#, &(0..24).map(|_| format!("<p>{paragraph}</p>")).collect::<String>());
        let read = extract(&html, &at()).unwrap();
        assert_eq!(judge(&read), Verdict::Reader, "{read:?}");
    }

    #[test]
    fn pictures_are_given_new_addresses_or_taken_out() {
        let text = "Before.\n\n![a chart](https://cdn.example/a.png)\n\nBetween ![inline](https://cdn.example/b.png) words.\n\n![gone](https://cdn.example/c.png)\n\nAfter.";
        let out = with_pictures(text, " <!-- shown -->", |_, address| (!address.ends_with("c.png")).then(|| format!("../attachments/2026-12-05/{}", address.rsplit('/').next().unwrap())));
        assert_eq!(out, "Before.\n\n![a chart](../attachments/2026-12-05/a.png) <!-- shown -->\n\nBetween ![inline](../attachments/2026-12-05/b.png) <!-- shown --> words.\n\nAfter.");
    }
}
