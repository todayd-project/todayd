//! A note as the web page its link shows (docs/epics/share-note.md,
//! SHARE-1): one HTML page and the pictures it shows, made from the note's
//! file alone. Pure: the caller reads the pictures (`load`), and nothing
//! here knows where the page goes.
//!
//! What is on the page, and what never is:
//!
//! - The title, the days it was made and last changed, and the share's
//!   description (which is no part of the note's file).
//! - The document, without its front matter, New and the summary at its
//!   top (`notes::content_of`). HTML written in it is shown as text, and a
//!   comment (`<!-- shown -->`) is left out.
//! - A link to the web or to mail keeps its target; any other (a day, a
//!   log, a note, a heading) keeps its words only. An upload's chip goes,
//!   words and all, and so does a link to a log or a day at the end of
//!   its line, which is that line's source (`without_citations`).
//! - A picture of the journal, read by `load`, its tags taken out
//!   (`without_tags`) and named by its content; an SVG, a picture from an
//!   address, one `load` doesn't give and one past the room are their alt
//!   text.

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd};

use crate::{attachments, links, notes, sync::sha256_hex, uploads};

/// The most a share's description holds, in characters.
pub const DESCRIPTION_MOST: usize = 500;
/// The most a page's HTML is, in bytes: more is no page (`Refused::Long`).
pub const PAGE_MOST: usize = 2 * 1024 * 1024;
/// The most one picture is, and all of a page's together; a picture past
/// either is left out, its alt text in its place.
pub const IMAGE_MOST: usize = 10 * 1024 * 1024;
pub const IMAGES_MOST: usize = 25 * 1024 * 1024;

/// The journal's file that says which notes are shared, by their names
/// (`{"notes": ["Kotor trip"]}`). The pod alone writes it, from its own
/// list, and it syncs: the app's list and the MCP server read it. It
/// starts nothing: what is shared is what the pod's own list holds, and a
/// name written here by another hand shares no note.
pub const SHARED_PATH: &str = ".todayd/shared.json";

/// The notes `bytes` (the file at `SHARED_PATH`) name; none if it isn't
/// that file.
pub fn shared_names(bytes: &[u8]) -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct Shared {
        #[serde(default)]
        notes: Vec<String>,
    }
    serde_json::from_slice::<Shared>(bytes).map(|shared| shared.notes).unwrap_or_default()
}

/// The file at `SHARED_PATH` for `names`, sorted, each once.
pub fn shared_file(names: &[String]) -> Vec<u8> {
    let names: std::collections::BTreeSet<&String> = names.iter().collect();
    let mut out = serde_json::to_vec_pretty(&serde_json::json!({ "notes": names })).expect("names are JSON");
    out.push(b'\n');
    out
}

/// What of note `name`'s file `text` a reader of its page is shown, but
/// for the days: its title and its document (`notes::content_of`). Two
/// versions of a note with the same are the same page: New's rows, the
/// summary and the rest of the front matter change nothing of it.
pub fn shown(name: &str, text: &str) -> (String, String) {
    let meta = notes::meta(text);
    (notes::title_of(name, &meta).to_owned(), notes::content_of(text))
}

/// Whether the journal at `root` says note `name` is shared.
pub fn is_shared(root: &std::path::Path, name: &str) -> bool {
    std::fs::read(root.join(SHARED_PATH)).is_ok_and(|bytes| shared_names(&bytes).iter().any(|n| n == name))
}

/// A picture of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Its name under the page's address: the first 16 hex digits of its
    /// bytes' SHA-256 and its kind's extension (`3f9a….png`), so a
    /// picture that didn't change is not sent again, and no file's name
    /// of mine is in an address.
    pub name: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

/// A note's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub html: String,
    pub images: Vec<Image>,
}

impl Page {
    /// What tells one page from another: its HTML's hash, which names
    /// every picture by its content.
    pub fn hash(&self) -> String {
        sha256_hex(self.html.as_bytes())
    }
}

/// Why a note has no page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// An index is a list of links to notes: nothing to read on the web.
    Index,
    /// The page is over `PAGE_MOST`.
    Long,
    /// The page as rendered still names a private host (`Private`): a
    /// way onto the page that the rules for links and text didn't cover.
    /// Nothing is published rather than the name.
    Private,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Index => write!(f, "An index can't be shared: share the notes it lists"),
            Self::Long => write!(f, "This note is too long to share: its page would be over {} MB", PAGE_MOST / (1024 * 1024)),
            Self::Private => write!(f, "The page would show the address of a pod, which is private: nothing was published"),
        }
    }
}

/// Whether `id` is a share's: 22 letters and digits (`new_id`). Checked
/// before an id is part of a key or an address.
pub fn is_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Whether `name` is a page's picture's (`Image::name`).
pub fn is_image_name(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else { return false };
    hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && matches!(ext, "png" | "jpg" | "gif" | "webp")
}

/// The content type of a page's picture, by its name's ending.
pub fn image_type(name: &str) -> Option<&'static str> {
    if !is_image_name(name) {
        return None;
    }
    Some(match name.rsplit_once('.')?.1 {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        _ => "image/webp",
    })
}

/// `count` letters and digits from the system's random source, each drawn
/// evenly (a byte past the last whole run of 62 is drawn again): 22 are
/// about 131 bits.
pub fn random(count: usize) -> Result<String, String> {
    const LETTERS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut out = String::with_capacity(count);
    let mut bytes = [0u8; 64];
    while out.len() < count {
        getrandom::fill(&mut bytes).map_err(|e| format!("no random bytes: {e}"))?;
        for b in bytes {
            if b < 248 && out.len() < count {
                out.push(LETTERS[(b % 62) as usize] as char);
            }
        }
    }
    Ok(out)
}

/// A new share's id.
pub fn new_id() -> Result<String, String> {
    random(22)
}

/// A description as it is kept: its line ends made `\n`, trimmed. `Err`
/// in words when it is over `DESCRIPTION_MOST`.
pub fn check_description(description: &str) -> Result<String, String> {
    let description = description.replace("\r\n", "\n").replace('\r', "\n");
    let description = description.trim();
    let count = description.chars().count();
    if count > DESCRIPTION_MOST {
        return Err(format!("The description is {count} characters: {DESCRIPTION_MOST} at most"));
    }
    Ok(description.to_owned())
}

/// The hosts a page never names (the developer, 2026-12-19: a note may
/// hold links into my own journal's apps, and the address of my pod is
/// mine alone). A pod's address is `<its name>.<the service's domain>`,
/// the permanent half of an account, so every name under the service's
/// domains is private but the ones a reader is meant to open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Private {
    /// The service's domains, lower case (`todayd.app`): a host under one
    /// is private.
    pub domains: Vec<String>,
    /// The hosts under them that may be named and linked: where shared
    /// notes are read (`share.todayd.app`).
    pub open: Vec<String>,
}

/// What stands where a private address was written.
const HIDDEN: &str = "[private link]";

impl Private {
    /// The private hosts of a service whose control plane is at `control`
    /// and whose shared notes are read at `link`: every name beside the
    /// control plane's, but the link's own.
    pub fn of(control: &str, link: &str) -> Self {
        // An address by number (a test's, a tailnet's) has no domain of pods beside it.
        let named = host_of(control).filter(|host| host.parse::<std::net::IpAddr>().is_err());
        let domain = named.and_then(|host| host.split_once('.').map(|(_, domain)| domain.to_owned())).filter(|domain| domain.contains('.'));
        Self { domains: domain.into_iter().collect(), open: host_of(link).into_iter().collect() }
    }

    /// Whether `host` (lower case) is one a page never names.
    fn is(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        !self.open.iter().any(|open| open == host) && self.domains.iter().any(|domain| host.strip_suffix(domain.as_str()).is_some_and(|sub| sub.ends_with('.') && sub.len() > 1))
    }

    /// Where `text` names a private host: the bytes of each run of letters
    /// around one (the address it is part of), in order.
    fn found(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        if self.domains.is_empty() {
            return Vec::new();
        }
        // ASCII letters lowered only: every byte keeps its place.
        let lower = text.to_ascii_lowercase();
        let label = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'.';
        // What an address runs to: not a space, a quote or a bracket.
        let ends = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | ',' | ';');
        let mut out: Vec<std::ops::Range<usize>> = Vec::new();
        for domain in &self.domains {
            let mut from = 0;
            while let Some(at) = lower[from..].find(domain.as_str()).map(|i| i + from) {
                from = at + 1;
                let end = at + domain.len();
                // The host this is the end of: the labels before it.
                let start = lower.as_bytes()[..at].iter().rposition(|&b| !label(b)).map_or(0, |i| i + 1);
                let after = lower.as_bytes().get(end).copied();
                // `todayd.application` is another name. A longer one that goes on
                // after a dot (`pod.todayd.app.png`) still says the pod's name: hidden.
                if after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    continue;
                }
                if !self.is(lower[start..end].trim_start_matches('.')) {
                    continue;
                }
                // The whole address around it goes, its path with it: a
                // path names a journal or a note.
                let begin = text[..start].char_indices().rev().find(|(_, c)| ends(*c)).map_or(0, |(i, c)| i + c.len_utf8());
                let stop = text[end..].char_indices().find(|(_, c)| ends(*c)).map_or(text.len(), |(i, _)| end + i);
                match out.last_mut() {
                    Some(last) if begin <= last.end && stop >= last.start => *last = last.start.min(begin)..last.end.max(stop),
                    _ => out.push(begin..stop),
                }
            }
        }
        out.sort_by_key(|range| range.start);
        let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
        for range in out {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }
        merged
    }

    /// `text` with each private address in it written as `HIDDEN`.
    fn hide(&self, text: &str) -> String {
        let found = self.found(text);
        if found.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for range in found {
            out.push_str(&text[at..range.start]);
            out.push_str(HIDDEN);
            at = range.end;
        }
        out.push_str(&text[at..]);
        out
    }
}

/// The host of web address `target`, lower case, without the name and
/// password before it or the port after; `None` when it has none.
fn host_of(target: &str) -> Option<String> {
    let cleaned: String = target.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    let rest = cleaned.split_once(':')?.1.trim_start_matches(['/', '\\']);
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.trim_end_matches('.').to_ascii_lowercase())
}

/// Whether `host` is a place only I can reach, or one that says where my
/// machines are: this computer, a private network's address or name, a
/// tailnet's. A link to one is of no use to a reader and tells them of it.
fn inside(host: &str) -> bool {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64),
            std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.segments()[0] & 0xfe00 == 0xfc00 || v6.segments()[0] & 0xffc0 == 0xfe80,
        };
    }
    !host.contains('.') || [".local", ".localhost", ".internal", ".lan", ".home", ".home.arpa", ".ts.net"].iter().any(|end| host.ends_with(end))
}

/// The page of note `name`, whose file holds `text`, with the share's
/// `description` (may be empty) and its pictures under `<id>/` beside the
/// page. `load` reads a picture by its path from the journal's root
/// (`attachments/2026-11-08/a.png`), `None` when it has none. No host is
/// private but those every page keeps to itself (`inside`): `page_with`
/// for a service's.
pub fn page(name: &str, text: &str, description: &str, id: &str, load: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<Page, Refused> {
    page_with(name, text, description, id, &Private::default(), load)
}

/// `page`, never naming a host of `private`: a link to one is its words
/// alone, and where the address itself is written (in the text, in code,
/// in the title or the description) `[private link]` stands for it. The
/// page as it comes out is read once more for such a name, and is refused
/// whole if one is found (`Refused::Private`).
pub fn page_with(name: &str, text: &str, description: &str, id: &str, private: &Private, load: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<Page, Refused> {
    let meta = notes::meta(text);
    if meta.index {
        return Err(Refused::Index);
    }
    let title = private.hide(notes::title_of(name, &meta));
    let title = title.as_str();
    let description = private.hide(description);
    let description = description.as_str();
    let mut images: Vec<Image> = Vec::new();
    let article = article(&notes::content_of(text), id, private, load, &mut images);

    let mut dates = Vec::new();
    if let Some(day) = meta.created.as_deref().and_then(said_day) {
        dates.push(format!("Created <time datetime=\"{}\">{day}</time>", meta.created.as_deref().unwrap_or_default()));
    }
    if let Some(day) = meta.updated.as_deref().and_then(said_day) {
        dates.push(format!("Updated <time datetime=\"{}\">{day}</time>", meta.updated.as_deref().unwrap_or_default()));
    }
    let description = description.trim();
    let one_line = description.split_whitespace().collect::<Vec<_>>().join(" ");

    let mut html = String::with_capacity(article.len() + STYLE.len() + 1024);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"robots\" content=\"noindex, nofollow\">\n<meta name=\"referrer\" content=\"no-referrer\">\n");
    html.push_str(&format!("<title>{}</title>\n<meta property=\"og:title\" content=\"{}\">\n", escape(title), escape(title)));
    if !one_line.is_empty() {
        html.push_str(&format!("<meta name=\"description\" content=\"{0}\">\n<meta property=\"og:description\" content=\"{0}\">\n", escape(&one_line)));
    }
    html.push_str("<style>");
    html.push_str(STYLE);
    html.push_str("</style>\n</head>\n<body>\n<main>\n<header>\n");
    html.push_str(&format!("<h1>{}</h1>\n", escape(title)));
    if !dates.is_empty() {
        html.push_str(&format!("<p class=\"dates\">{}</p>\n", dates.join(" · ")));
    }
    if !description.is_empty() {
        html.push_str(&format!("<p class=\"about\">{}</p>\n", escape(description).replace('\n', "<br>\n")));
    }
    html.push_str("</header>\n<article>\n");
    html.push_str(&article);
    html.push_str("</article>\n</main>\n</body>\n</html>\n");
    if html.len() > PAGE_MOST {
        return Err(Refused::Long);
    }
    // Read once more, whole: markup, addresses and words alike.
    if !private.found(&html).is_empty() {
        return Err(Refused::Private);
    }
    Ok(Page { html, images })
}

/// What a reader is shown at an address where nothing is shared: one
/// page for a link that was stopped, one mistyped and one that never
/// was, so the answer tells nothing of a note having been there. In the
/// look of a shared note, so it reads as an answer and not as a site
/// that broke (the developer, 2026-12-19).
pub fn nothing_page() -> String {
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"robots\" content=\"noindex, nofollow\">\n<meta name=\"referrer\" content=\"no-referrer\">\n<title>Nothing is shared here</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<main>\n<header>\n<h1>Nothing is shared at this address</h1>\n<p class=\"about\">The link may have been stopped by its owner, or mistyped.</p>\n</header>\n</main>\n</body>\n</html>\n"
    )
}

/// The page's own style: one column of text, the reader's light or dark.
const STYLE: &str = "
:root{color-scheme:light dark;--text:#1f2328;--muted:#656d76;--line:#d8dee4;--back:#ffffff;--soft:#f6f8fa;--link:#0b57d0}
@media (prefers-color-scheme:dark){:root{--text:#e6e6e6;--muted:#9aa0a6;--line:#3a3f45;--back:#17181a;--soft:#222427;--link:#8ab4f8}}
*{box-sizing:border-box}
body{margin:0;background:var(--back);color:var(--text);font:17px/1.65 system-ui,-apple-system,'Segoe UI',Roboto,'Noto Sans','Noto Sans KR',sans-serif;-webkit-text-size-adjust:100%}
main{max-width:44rem;margin:0 auto;padding:3rem 1.25rem 5rem}
header{margin-bottom:2rem;padding-bottom:1.25rem;border-bottom:1px solid var(--line)}
h1{font-size:2rem;line-height:1.25;margin:0 0 .5rem}
h2{font-size:1.4rem;margin:2.2rem 0 .6rem}h3{font-size:1.15rem;margin:1.8rem 0 .5rem}h4,h5,h6{font-size:1rem;margin:1.5rem 0 .4rem}
article h1{font-size:1.7rem;margin:2.4rem 0 .7rem}
.dates{color:var(--muted);font-size:.85rem;margin:0}
.about{color:var(--muted);margin:1rem 0 0}
p,ul,ol,blockquote,pre,table{margin:0 0 1rem}
a{color:var(--link)}
img{max-width:100%;height:auto;border-radius:6px}
blockquote{margin-left:0;padding:0 0 0 1rem;border-left:3px solid var(--line);color:var(--muted)}
code{font:.88em ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;background:var(--soft);padding:.12em .35em;border-radius:4px}
pre{background:var(--soft);padding:.9rem 1rem;border-radius:6px;overflow-x:auto}pre code{background:none;padding:0}
table{border-collapse:collapse;display:block;overflow-x:auto;max-width:100%}
th,td{border:1px solid var(--line);padding:.35rem .7rem;text-align:left}th{background:var(--soft)}
hr{border:0;border-top:1px solid var(--line);margin:2rem 0}
ul,ol{padding-left:1.5rem}li>input[type=checkbox]{margin:0 .45rem 0 -1.3rem}
li:has(>input[type=checkbox]){list-style:none}
";

/// `2026-11-03` as a reader is told it: `Nov 3, 2026`.
fn said_day(day: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok().map(|d| d.format("%b %-d, %Y").to_string())
}

/// `text` with what HTML reads as markup written out, for an element's
/// text and for an attribute in double quotes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The scheme of `target` as a browser reads it (it drops spaces and
/// control characters and takes any case), lowercased; `None` without one.
fn scheme(target: &str) -> Option<String> {
    let cleaned: String = target.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    let end = cleaned.find([':', '/', '?', '#'])?;
    (cleaned[end..].starts_with(':')).then(|| cleaned[..end].to_ascii_lowercase())
}

/// Whether a link keeps `target` on the page: mail, and the web where a
/// reader can go and I haven't said where my own things are. Not a path
/// into the journal (a day, a log, a note, an article: its name is in
/// it), not the app's own schemes, not a pod's address or any of
/// `private`, not this computer or a private network (`inside`), and not
/// an address with a name and password in it.
fn kept_link(target: &str, private: &Private) -> bool {
    match scheme(target).as_deref() {
        Some("mailto") => private.found(target).is_empty(),
        Some("http" | "https") => host_of(target).is_some_and(|host| !private.is(&host) && !inside(&host)) && !target.split(['/', '?', '#']).nth(2).is_some_and(|authority| authority.contains('@')) && private.found(target).is_empty(),
        _ => false,
    }
}

/// A picture's link `target`, written in a note (`notes/`), as its path
/// from the journal's root, `%20` decoded; `None` for an address, and for
/// a path that would leave the journal.
fn from_root(target: &str) -> Option<String> {
    if scheme(target).is_some() || target.trim_start().starts_with("//") || target.starts_with('/') {
        return None;
    }
    let target = target.split(['?', '#']).next().unwrap_or_default();
    let decoded = attachments::percent_decode(target)?;
    // As the editor reads it (`fromRoot` in src/images.ts): one that climbs
    // is from the note's folder, one that doesn't is from the root.
    let mut parts: Vec<&str> = if decoded.starts_with("../") { vec![notes::FOLDER] } else { Vec::new() };
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    if parts.is_empty() || decoded.contains('\\') || decoded.contains('\0') {
        return None;
    }
    Some(parts.join("/"))
}

/// The document's markdown as the page's HTML, its pictures added to
/// `images`.
fn article(markdown: &str, id: &str, private: &Private, load: &mut dyn FnMut(&str) -> Option<Vec<u8>>, images: &mut Vec<Image>) -> String {
    // A link's or a picture's words are kept while its target is dropped
    // (`*_bare`); an upload's chip is skipped whole (`skipping`); a
    // comment may run over several events (`in_comment`).
    let (mut link_bare, mut image_bare, mut skipping, mut in_comment) = (false, false, false, false);
    // The words of each link to a log or a day, as a range of `events`.
    let (mut cite_from, mut cites): (Option<usize>, Vec<std::ops::Range<usize>>) = (None, Vec::new());
    let mut room = IMAGES_MOST;
    let mut events: Vec<Event> = Vec::new();
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        if skipping {
            if matches!(event, Event::End(TagEnd::Link)) {
                skipping = false;
            }
            continue;
        }
        match event {
            Event::Html(raw) | Event::InlineHtml(raw) => {
                let mut rest: &str = &raw;
                let mut shown = String::new();
                // Comments out, whatever is around them kept as text.
                loop {
                    if in_comment {
                        match rest.find("-->") {
                            Some(end) => {
                                rest = &rest[end + 3..];
                                in_comment = false;
                            }
                            None => break,
                        }
                    } else {
                        match rest.find("<!--") {
                            Some(start) => {
                                shown.push_str(&rest[..start]);
                                rest = &rest[start + 4..];
                                in_comment = true;
                            }
                            None => {
                                shown.push_str(rest);
                                break;
                            }
                        }
                    }
                }
                if !shown.trim().is_empty() {
                    events.push(Event::Text(CowStr::from(private.hide(&shown))));
                }
            }
            Event::Start(Tag::Link { ref dest_url, .. }) if dest_url.trim_start().to_ascii_lowercase().starts_with(uploads::SCHEME) => skipping = true,
            Event::Start(Tag::Link { ref dest_url, .. }) if !kept_link(dest_url, private) => {
                link_bare = true;
                cite_from = matches!(links::kind_of(notes::FOLDER, dest_url), Some(links::Kind::Log | links::Kind::Day)).then_some(events.len());
            }
            // A kept link's hover text is words of mine as any other.
            Event::Start(Tag::Link { link_type, dest_url, title, id: label }) => events.push(Event::Start(Tag::Link { link_type, dest_url, title: CowStr::from(private.hide(&title)), id: label })),
            // The address written out, as words or as code, where it isn't a link.
            Event::Text(words) => events.push(Event::Text(CowStr::from(private.hide(&words)))),
            Event::Code(words) => events.push(Event::Code(CowStr::from(private.hide(&words)))),
            Event::End(TagEnd::Link) if link_bare => {
                link_bare = false;
                if let Some(from) = cite_from.take().filter(|from| *from < events.len()) {
                    cites.push(from..events.len());
                }
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id: label }) => {
                let found = from_root(&dest_url).and_then(|path| load(&path)).filter(|bytes| bytes.len() <= IMAGE_MOST).and_then(|bytes| without_tags(&bytes));
                match found {
                    Some((bytes, ext, content_type)) if bytes.len() <= room || images.iter().any(|i| i.name == image_name(&bytes, ext)) => {
                        let name = image_name(&bytes, ext);
                        if !images.iter().any(|i| i.name == name) {
                            room -= bytes.len();
                            images.push(Image { name: name.clone(), content_type, bytes });
                        }
                        events.push(Event::Start(Tag::Image { link_type, dest_url: CowStr::from(format!("{id}/{name}")), title: CowStr::from(private.hide(&title)), id: label }));
                    }
                    _ => image_bare = true,
                }
            }
            Event::End(TagEnd::Image) if image_bare => image_bare = false,
            other => events.push(other),
        }
    }
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, without_citations(events, &cites).into_iter());
    // A link to the web opens in a tab of its own, the note staying where
    // it is (the developer, 2026-12-19); mail stays a mail link. Only the
    // renderer writes `<a href="http`: the same letters in my text, in code
    // or in raw HTML come out escaped.
    out.replace("<a href=\"http", "<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"http")
}

/// Whether `event` is part of a line's text, not what ends the line.
fn inline(event: &Event) -> bool {
    match event {
        Event::Text(_) | Event::Code(_) | Event::TaskListMarker(_) => true,
        Event::Start(tag) => matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }),
        Event::End(tag) => matches!(tag, TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image),
        _ => false,
    }
}

/// `events` without the sources cited at the end of a line. A note's
/// point ends with a link to the log it was written from, its words that
/// log's title (`…breakfast at the hotel. [Breakfast](../2026-11-08.md#07:30)`):
/// with its target dropped the title stood after the sentence as words
/// of it, often the sentence's own (found 2026-12-23). So a link to a log
/// or a day (`cites`, each one's words as a range of `events`) goes whole
/// where nothing but links, commas and brackets is between it and the end
/// of its line; a link to the web among them stays. One in a sentence
/// keeps its words, and so does a line that is nothing but such links (a
/// list of days is what that line says).
fn without_citations<'a>(events: Vec<Event<'a>>, cites: &[std::ops::Range<usize>]) -> Vec<Event<'a>> {
    if cites.is_empty() {
        return events;
    }
    // What may stand between two links and after the last, and what may
    // stand before the first: a bracket or a full stop there closes the
    // sentence before, and is its own.
    let between = |text: &str| text.chars().all(|c| c.is_whitespace() || [',', ';', '·', '(', ')', '.'].contains(&c));
    let before = |c: char| c.is_whitespace() || [',', ';', '·', '('].contains(&c);
    let mut dropped = vec![false; events.len()];
    let mut changed: Vec<Option<String>> = vec![None; events.len()];
    let mut added: Vec<String> = vec![String::new(); events.len() + 1];
    let mut start = 0;
    while start < events.len() {
        if !inline(&events[start]) {
            start += 1;
            continue;
        }
        let end = (start..events.len()).find(|&i| !inline(&events[i])).unwrap_or(events.len());
        // Back from the line's end over links and what is between them.
        let (mut at, mut first, mut cited, mut kept, mut closed, mut stopped) = (end, end, false, Vec::new(), false, false);
        while at > start {
            if let Some(cite) = cites.iter().find(|c| c.end == at && c.start >= start) {
                (at, first, cited) = (cite.start, cite.start, true);
            } else if matches!(events[at - 1], Event::End(TagEnd::Link)) {
                let Some(from) = (start..at).rev().find(|&i| matches!(events[i], Event::Start(Tag::Link { .. }))) else { break };
                kept.push(from..at);
                (at, first) = (from, from);
            } else if let Event::Text(text) = &events[at - 1] && between(text) {
                // What follows the last link: no link is found yet.
                if first == end {
                    closed |= text.contains(')');
                    stopped |= text.contains('.');
                }
                at -= 1;
            } else {
                break;
            }
        }
        let line = start..end;
        start = end;
        if !cited {
            continue;
        }
        kept.reverse();
        // The words before the first link lose the comma or the bracket that led to it.
        let (mut head, mut opened, mut trimmed) = (first, false, Vec::new());
        while head > line.start {
            let Event::Text(text) = &events[head - 1] else { break };
            let rest = text.trim_end_matches(before);
            opened |= text[rest.len()..].contains('(');
            trimmed.push((head - 1, rest.to_owned()));
            if !rest.is_empty() {
                break;
            }
            head -= 1;
        }
        // A line of nothing but its links stays as it is.
        let said = |i: usize| !matches!(events[i], Event::TaskListMarker(_)) && !trimmed.iter().any(|(at, rest)| *at == i && rest.is_empty());
        if !(line.start..first).any(said) {
            continue;
        }
        for (at, rest) in trimmed {
            match rest.is_empty() {
                true => dropped[at] = true,
                false => changed[at] = Some(rest),
            }
        }
        for i in first..line.end {
            dropped[i] = !kept.iter().any(|link| link.contains(&i));
        }
        let wrapped = opened && closed && !kept.is_empty();
        for (n, link) in kept.iter().enumerate() {
            added[link.start].push_str(match (n, wrapped) {
                (0, true) => " (",
                (0, false) => " ",
                _ => ", ",
            });
        }
        if wrapped {
            added[line.end].push(')');
        }
        // A full stop after the links was the sentence's, when it had none.
        let ended = (line.start..first).rev().find(|&i| !dropped[i]).is_some_and(|i| match (&changed[i], &events[i]) {
            (Some(text), _) => text.ends_with(['.', '!', '?', '。']),
            (None, Event::Text(text)) => text.ends_with(['.', '!', '?', '。']),
            _ => false,
        });
        if stopped && (!kept.is_empty() || !ended) {
            added[line.end].push('.');
        }
    }
    let mut out = Vec::with_capacity(events.len());
    for (i, event) in events.into_iter().enumerate() {
        if !added[i].is_empty() {
            out.push(Event::Text(CowStr::from(std::mem::take(&mut added[i]))));
        }
        match changed[i].take() {
            Some(text) => out.push(Event::Text(CowStr::from(text))),
            None if dropped[i] => {}
            None => out.push(event),
        }
    }
    if let Some(last) = added.pop().filter(|last| !last.is_empty()) {
        out.push(Event::Text(CowStr::from(last)));
    }
    out
}

fn image_name(bytes: &[u8], ext: &str) -> String {
    format!("{}.{ext}", &sha256_hex(bytes)[..16])
}

/// A picture's bytes without what it says of where and with what it was
/// made, its extension and its content type: a JPEG's EXIF, XMP and
/// comments (the way up it is turned kept, as one tag), a PNG's text and
/// EXIF chunks, a WebP's EXIF and XMP; a GIF as it is. `None` for an SVG
/// (it can hold script), for anything else, and for a file that doesn't
/// read as its kind: what can't be cleaned is not shown.
pub fn without_tags(bytes: &[u8]) -> Option<(Vec<u8>, &'static str, &'static str)> {
    match attachments::image_extension(bytes)? {
        "png" => Some((png_clean(bytes)?, "png", "image/png")),
        "jpg" | "jpeg" => Some((jpeg_clean(bytes)?, "jpg", "image/jpeg")),
        "webp" => Some((webp_clean(bytes)?, "webp", "image/webp")),
        "gif" => Some((bytes.to_vec(), "gif", "image/gif")),
        _ => None,
    }
}

/// A PNG's chunks without its text, EXIF and time.
fn png_clean(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.get(..8)?.to_vec();
    let mut at = 8;
    loop {
        let head = bytes.get(at..at + 8)?;
        let len = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let kind = &head[4..8];
        let end = at.checked_add(12)?.checked_add(len)?;
        let chunk = bytes.get(at..end)?;
        if !matches!(kind, b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"tIME") {
            out.extend_from_slice(chunk);
        }
        at = end;
        if kind == b"IEND" {
            return Some(out);
        }
    }
}

/// The way up a JPEG's EXIF says it is turned (tag 0x0112, 1 to 8).
fn exif_turn(exif: &[u8]) -> Option<u16> {
    let tiff = exif.strip_prefix(b"Exif\0\0")?;
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    };
    let ifd = u32_at(4)? as usize;
    let count = u16_at(ifd)? as usize;
    for n in 0..count.min(256) {
        let entry = ifd + 2 + n * 12;
        if u16_at(entry)? == 0x0112 {
            return u16_at(entry + 8).filter(|turn| (1..=8).contains(turn));
        }
    }
    None
}

/// A JPEG without its EXIF, XMP, comments and every application segment
/// but JFIF's, a colour profile's and Adobe's; a turn other than upright
/// is kept as an EXIF segment holding that tag alone.
fn jpeg_clean(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut kept: Vec<&[u8]> = Vec::new();
    let mut turn = None;
    let mut at = 2;
    let rest = loop {
        // A marker: 0xff, fill bytes allowed before its code.
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let mut code_at = at + 1;
        while *bytes.get(code_at)? == 0xff {
            code_at += 1;
        }
        let code = bytes[code_at];
        // The scan and what follows it are the picture: as they are.
        if code == 0xda {
            break &bytes[at..];
        }
        // Markers that stand alone.
        if code == 0xd9 || (0xd0..=0xd7).contains(&code) || code == 0x01 {
            kept.push(&bytes[at..code_at + 1]);
            at = code_at + 1;
            if code == 0xd9 {
                break &bytes[at..at];
            }
            continue;
        }
        let len = u16::from_be_bytes(bytes.get(code_at + 1..code_at + 3)?.try_into().ok()?) as usize;
        if len < 2 {
            return None;
        }
        let end = code_at + 1 + len;
        let data = bytes.get(code_at + 3..end)?;
        let keep = match code {
            0xe1 => {
                if turn.is_none() {
                    turn = exif_turn(data);
                }
                false
            }
            0xe0 | 0xee => true,
            0xe2 => data.starts_with(b"ICC_PROFILE\0"),
            0xe3..=0xef | 0xfe => false,
            _ => true,
        };
        if keep {
            kept.push(&bytes[at..end]);
        }
        at = end;
    };
    let mut out = vec![0xff, 0xd8];
    let turned = turn.filter(|t| *t != 1).map(|t| {
        let mut segment = vec![0xff, 0xe1, 0x00, 0x22];
        segment.extend_from_slice(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        segment.extend_from_slice(&[0, t as u8, 0, 0, 0, 0, 0, 0]);
        segment
    });
    // JFIF's segment stays first, where readers look for it.
    let mut segments = kept.into_iter().peekable();
    if let Some(first) = segments.peek()
        && first.get(..2) == Some(&[0xff, 0xe0])
    {
        out.extend_from_slice(segments.next().unwrap());
    }
    if let Some(turned) = turned {
        out.extend_from_slice(&turned);
    }
    for segment in segments {
        out.extend_from_slice(segment);
    }
    out.extend_from_slice(rest);
    Some(out)
}

/// A WebP without its EXIF and XMP chunks, its header's flags saying so.
fn webp_clean(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    let mut body: Vec<u8> = b"WEBP".to_vec();
    let mut at = 12;
    while at < bytes.len() {
        let head = bytes.get(at..at + 8)?;
        let kind = &head[..4];
        let len = u32::from_le_bytes(head[4..8].try_into().ok()?) as usize;
        let end = at.checked_add(8)?.checked_add(len)?.checked_add(len & 1)?;
        // The last chunk's padding byte is sometimes missing.
        let chunk = bytes.get(at..end.min(bytes.len()))?;
        if chunk.len() < 8 + len {
            return None;
        }
        if !matches!(kind, b"EXIF" | b"XMP ") {
            let from = body.len();
            body.extend_from_slice(chunk);
            if body.len() & 1 == 1 {
                body.push(0);
            }
            if kind == b"VP8X" && len >= 1 {
                body[from + 8] &= !(0x08 | 0x04);
            }
        }
        at = end;
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "AbCdEfGhIjKlMnOpQrStUv";

    fn png(extra: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0, 0, 0, 0]);
        };
        chunk(b"IHDR", &[0; 13]);
        for (kind, data) in extra {
            chunk(kind, data);
        }
        chunk(b"IDAT", b"pixels");
        chunk(b"IEND", b"");
        out
    }

    fn jpeg(exif: Option<&[u8]>) -> Vec<u8> {
        let mut out = vec![0xff, 0xd8];
        let mut segment = |code: u8, data: &[u8]| {
            out.extend_from_slice(&[0xff, code]);
            out.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(data);
        };
        segment(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        if let Some(exif) = exif {
            segment(0xe1, exif);
        }
        segment(0xfe, b"made at home, 10.0N 020.0E");
        segment(0xdb, &[0; 65]);
        out.extend_from_slice(&[0xff, 0xda, 0x00, 0x02]);
        out.extend_from_slice(b"scan\xff\x00data\xff\xd9");
        out
    }

    /// An EXIF block, little-endian, with a turn and a made-up GPS tag.
    fn exif(turn: u16) -> Vec<u8> {
        let mut out = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0]);
        out.extend_from_slice(&turn.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&[0x25, 0x88, 4, 0, 1, 0, 0, 0, 0x26, 0, 0, 0]);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(b"GPS 10.0000N 020.0000E");
        out
    }

    fn has(bytes: &[u8], needle: &[u8]) -> bool {
        bytes.windows(needle.len()).any(|w| w == needle)
    }

    const NOTE: &str = "---\ntitle: Kotor <trip>\nstatus: active\ncolor: amber\ncreated: 2026-11-03\nupdated: 2026-12-19\nmine: a line of my own\n---\n\n## New\n- [the resort answered](../2026-11-07.md#13:45)\n\n> A week in Kotor in spring, what is booked and what isn't.\n\n## Plan\n\nFly to **TIV**, see [the log](../2026-11-07.md#13:45), [the day](../2026-11-08.md), [Ostia](Ostia%20trip.md) and [the temple](https://example.com/temple?a=1).\n\n<b>bold</b> and <script>alert(1)</script>\n\n[run](javascript:alert(1)) [mail](mailto:kim@example.com)\n\n![the gate](../attachments/2026-11-08/gate.png) <!-- shown -->\n![a drawing](../attachments/2026-11-08/plan.svg)\n![outside](../../outside/secret.png)\n![far](https://evil.example/p.png)\n\n[keep.zip](upload:7f3a9c21) <!-- 48 MB -->\n\n- [ ] book the train\n";

    fn load(path: &str) -> Option<Vec<u8>> {
        match path {
            "attachments/2026-11-08/gate.png" => Some(png(&[(b"tEXt", b"Author\0Kim"), (b"eXIf", b"GPS 10.0000N")])),
            "attachments/2026-11-08/plan.svg" => Some(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec()),
            _ => None,
        }
    }

    #[test]
    fn a_notes_page_holds_what_the_epics_table_says() {
        let mut asked = Vec::new();
        let page = page("Kotor trip", NOTE, "", ID, &mut |path| {
            asked.push(path.to_owned());
            load(path)
        })
        .unwrap();
        let html = &page.html;
        // The title, escaped, and the two days; nothing else of the front matter.
        assert!(html.contains("<title>Kotor &lt;trip&gt;</title>") && html.contains("<h1>Kotor &lt;trip&gt;</h1>"), "{html}");
        assert!(html.contains("Created <time datetime=\"2026-11-03\">Nov 3, 2026</time> · Updated <time datetime=\"2026-12-19\">Dec 19, 2026</time>"), "{html}");
        for gone in ["amber", "a line of my own", "status", "A week in Kotor", "the resort answered", "## New", "keep.zip", "48 MB", "shown", "upload:"] {
            assert!(!html.contains(gone), "{gone}: {html}");
        }
        // The document, HTML in it as text.
        assert!(html.contains("<h2>Plan</h2>") && html.contains("<strong>TIV</strong>"), "{html}");
        assert!(html.contains("&lt;b&gt;bold&lt;/b&gt; and &lt;script&gt;alert(1)&lt;/script&gt;"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        // Links: the web and mail kept, the journal's own as words.
        assert!(html.contains("<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"https://example.com/temple?a=1\">the temple</a>") && html.contains("<a href=\"mailto:kim@example.com\">mail</a>"), "{html}");
        assert!(html.contains("see the log, the day, Ostia and"), "{html}");
        assert!(!html.contains("javascript:") && !html.contains("2026-11-07") && !html.contains("Ostia%20trip"), "{html}");
        // Pictures: the journal's PNG, cleaned and named by its content.
        assert_eq!(page.images.len(), 1);
        let image = &page.images[0];
        assert!(is_image_name(&image.name) && image.content_type == "image/png", "{}", image.name);
        assert!(!has(&image.bytes, b"Kim") && !has(&image.bytes, b"GPS") && has(&image.bytes, b"pixels"));
        assert!(html.contains(&format!("<img src=\"{ID}/{}\" alt=\"the gate\" />", image.name)), "{html}");
        // The SVG, the one outside the journal and the one at an address: alt text.
        assert!(html.contains("a drawing") && html.contains("outside") && html.contains("far"), "{html}");
        assert_eq!(html.matches("<img").count(), 1, "{html}");
        // Nothing outside the journal was asked for.
        assert_eq!(asked, ["attachments/2026-11-08/gate.png", "attachments/2026-11-08/plan.svg"]);
        // A task list stays one.
        assert!(html.contains("type=\"checkbox\""), "{html}");
    }

    #[test]
    fn a_source_cited_at_a_lines_end_is_not_on_the_page() {
        let note = "---\ntitle: Harbour week\n---\n\n## Days\n\n\
            - Morning: breakfast at the inn. [Breakfast](../2026-11-08.md#07:30)\n\
            - **Ten o'clock, the old town:** [The walk settled](../2026-11-09.md#21:10)\n\
            \x20 - Through the north gate.\n\
            - Dinner at the quay (table for six). [The plan](../2026-11-09.md#11:53), [Booked](../2026-11-09.md#13:29)\n\
            - The ferry is cheap. [Fares](https://example.com/fares), [Ferry notes](../2026-11-10.md#09:00)\n\
            - The fort closes early ([Hours](https://example.com/hours), [Fort](../2026-11-10.md)).\n\
            - A map of it. ([Map found](../2026-11-11.md#08:00))\n\
            - As [the first day](../2026-11-08.md) showed, mornings are quiet.\n\
            - Read with [Other harbours](Other%20harbours.md)\n\
            - [The whole of the ninth](../2026-11-09.md)\n\
            - [ ] pack the lamp [Packing](../2026-11-12.md#10:00)\n\n\
            Two lines of one paragraph, the first cited. [First line](../2026-11-12.md#10:05)\n\
            The second is not.\n\n\
            | Day | What |\n|---|---|\n| Sat | the market [Market](../2026-11-13.md#09:00) |\n\n\
            ![the gate](../attachments/2026-11-08/gate.png) <!-- shown --> ([Gate photo](../2026-11-08.md#12:00))\n";
        let html = page("Harbour week", note, "", ID, &mut load).unwrap().html;
        // The words of a source at a line's end are gone, with the comma or the brackets that held them.
        for gone in ["Breakfast", "The walk settled", "The plan", "Booked", "Ferry notes", ">Fort<", "Fort)", "Map found", "Packing", "First line", "Market<", "Gate photo", "()", ", <", ",<", "2026-11"] {
            assert!(!html.contains(gone), "{gone}: {html}");
        }
        for kept in [
            "<li>Morning: breakfast at the inn.</li>",
            "<strong>Ten o'clock, the old town:</strong>\n<ul>",
            "<li>Dinner at the quay (table for six).</li>",
            "The ferry is cheap. <a target=\"_blank\" rel=\"noopener noreferrer\" href=\"https://example.com/fares\">Fares</a></li>",
            "The fort closes early (<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"https://example.com/hours\">Hours</a>).</li>",
            "<li>A map of it.</li>",
            // In a sentence, to a note, and a line of nothing else: the words stay.
            "As the first day showed, mornings are quiet.",
            "Read with Other harbours",
            "<li>The whole of the ninth</li>",
            "pack the lamp</li>",
            "the first cited.\nThe second is not.",
            "<td>the market</td>",
            "alt=\"the gate\" /></p>",
        ] {
            assert!(html.contains(kept), "{kept}: {html}");
        }
    }

    #[test]
    fn the_description_is_on_the_page_and_in_its_preview() {
        let with = page("Kotor trip", NOTE, "For Jun & Mina:\nour <plan>", ID, &mut load).unwrap().html;
        assert!(with.contains("<p class=\"about\">For Jun &amp; Mina:<br>\nour &lt;plan&gt;</p>"), "{with}");
        assert!(with.contains("<meta name=\"description\" content=\"For Jun &amp; Mina: our &lt;plan&gt;\">"), "{with}");
        let without = page("Kotor trip", NOTE, "  ", ID, &mut load).unwrap().html;
        assert!(!without.contains("class=\"about\"") && !without.contains("name=\"description\""), "{without}");
        assert!(check_description(&"가".repeat(DESCRIPTION_MOST)).is_ok());
        assert!(check_description(&"a".repeat(DESCRIPTION_MOST + 1)).is_err());
        assert_eq!(check_description(" a\r\nb \n").unwrap(), "a\nb");
    }

    #[test]
    fn a_note_without_front_matter_has_its_files_name_and_no_days() {
        let html = page("Plain", "Just text.\n", "", ID, &mut load).unwrap().html;
        assert!(html.contains("<h1>Plain</h1>") && !html.contains("class=\"dates\"") && html.contains("<p>Just text.</p>"), "{html}");
    }

    #[test]
    fn an_index_and_a_page_too_long_are_refused() {
        assert_eq!(page("Life", "---\nkind: index\n---\n\n- [A](A.md)\n", "", ID, &mut load), Err(Refused::Index));
        let long = "word ".repeat(PAGE_MOST / 5 + 10);
        assert_eq!(page("Long", &long, "", ID, &mut load), Err(Refused::Long));
    }

    #[test]
    fn a_comment_over_several_lines_is_left_out() {
        let html = page("N", "Before.\n\n<!-- a\nlong\ncomment -->\n\nAfter <!-- x --> this.\n", "", ID, &mut load).unwrap().html;
        assert!(html.contains("Before.") && html.contains("After") && html.contains("this."), "{html}");
        assert!(!html.contains("comment") && !html.contains("long") && !html.contains("&lt;!--"), "{html}");
    }

    #[test]
    fn a_picture_twice_is_sent_once_and_one_past_the_room_is_its_alt_text() {
        let text = "![a](attachments/a.png) ![b](attachments/a.png) ![big](attachments/big.png)\n";
        let page = page("N", text, "", ID, &mut |path| match path {
            "attachments/a.png" => Some(png(&[])),
            "attachments/big.png" => Some(vec![0; IMAGE_MOST + 1]),
            _ => None,
        })
        .unwrap();
        assert_eq!(page.images.len(), 1);
        assert_eq!(page.html.matches("<img").count(), 2, "{}", page.html);
        assert!(page.html.contains("big"), "{}", page.html);
    }

    #[test]
    fn a_pictures_path_stays_in_the_journal() {
        assert_eq!(from_root("../attachments/2026-11-08/shot%201.png").as_deref(), Some("attachments/2026-11-08/shot 1.png"));
        assert_eq!(from_root("attachments/a.png").as_deref(), Some("attachments/a.png"));
        assert_eq!(from_root("./a.png").as_deref(), Some("a.png"));
        assert_eq!(from_root("../notes/pics/a.png").as_deref(), Some("notes/pics/a.png"));
        for out in ["../../a.png", "../../../etc/passwd", "/etc/passwd", "a/../../b.png", "https://x.org/a.png", "//x.org/a.png", "data:image/png;base64,AAAA", "..%2F..%2Fa.png", "file:///a.png"] {
            assert_eq!(from_root(out), None, "{out}");
        }
    }

    #[test]
    fn a_jpeg_loses_its_tags_and_keeps_its_turn() {
        let turned = jpeg(Some(&exif(6)));
        let (clean, ext, kind) = without_tags(&turned).unwrap();
        assert_eq!((ext, kind), ("jpg", "image/jpeg"));
        assert!(!has(&clean, b"GPS") && !has(&clean, b"10.0N"), "tags left");
        assert!(has(&clean, b"JFIF") && has(&clean, b"scan\xff\x00data\xff\xd9"));
        // The turn alone, in a segment of its own, after JFIF's.
        assert_eq!(&clean[2..4], [0xff, 0xe0]);
        let at = clean.windows(2).position(|w| w == [0xff, 0xe1]).expect("an EXIF segment");
        assert_eq!(exif_turn(&clean[at + 4..at + 36]), Some(6));
        // Upright, and with no EXIF at all: none written.
        for plain in [jpeg(Some(&exif(1))), jpeg(None)] {
            let (clean, ..) = without_tags(&plain).unwrap();
            assert!(!has(&clean, &[0xff, 0xe1]) && !has(&clean, b"GPS") && !has(&clean, b"made at home"));
        }
        // Cut short, it is no picture.
        assert_eq!(without_tags(&turned[..40]), None);
    }

    #[test]
    fn a_png_and_a_webp_lose_their_tags() {
        let (clean, ..) = without_tags(&png(&[(b"iTXt", b"XML:com.adobe.xmp\0where"), (b"tIME", &[0; 7]), (b"gAMA", &[0; 4])])).unwrap();
        assert!(!has(&clean, b"adobe") && !has(&clean, b"tIME") && has(&clean, b"gAMA") && has(&clean, b"IEND"));
        assert_eq!(without_tags(&png(&[])[..20]), None);

        let mut body = b"WEBP".to_vec();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            body.extend_from_slice(kind);
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            if data.len() & 1 == 1 {
                body.push(0);
            }
        };
        chunk(b"VP8X", &[0x0c, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        chunk(b"VP8 ", b"picture");
        chunk(b"EXIF", b"GPS 10.0N");
        chunk(b"XMP ", b"<x:xmpmeta/>");
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend_from_slice(&body);
        let (clean, ext, _) = without_tags(&webp).unwrap();
        assert_eq!(ext, "webp");
        assert!(!has(&clean, b"GPS") && !has(&clean, b"xmpmeta") && has(&clean, b"picture"));
        assert_eq!(clean[20], 0, "the header still says EXIF or XMP");
        assert_eq!(u32::from_le_bytes(clean[4..8].try_into().unwrap()) as usize, clean.len() - 8);
    }

    #[test]
    fn the_shared_notes_file_is_read_back_and_anything_else_names_none() {
        let file = shared_file(&["Kotor trip".into(), "A".into(), "Kotor trip".into()]);
        assert_eq!(shared_names(&file), ["A", "Kotor trip"]);
        assert!(shared_names(b"not json").is_empty() && shared_names(b"{}").is_empty() && shared_names(b"[1]").is_empty());
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_shared(dir.path(), "A"));
        std::fs::create_dir(dir.path().join(".todayd")).unwrap();
        std::fs::write(dir.path().join(SHARED_PATH), &file).unwrap();
        assert!(is_shared(dir.path(), "A") && !is_shared(dir.path(), "B"));
    }

    #[test]
    fn ids_and_picture_names_are_told_from_anything_else() {
        let id = new_id().unwrap();
        assert!(is_id(&id) && is_id(ID), "{id}");
        assert_ne!(id, new_id().unwrap());
        for bad in ["", "short", "AbCdEfGhIjKlMnOpQrStUv1", "Xk3vP9aQ2mLr7TbY0cHd5/", "../../accounts/a-b...", "Xk3vP9aQ2mLr7TbY0cHd5."] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(is_image_name("0123456789abcdef.png") && image_type("0123456789abcdef.jpg") == Some("image/jpeg"));
        for bad in ["0123456789abcdef.svg", "0123456789ABCDEF.png", "page", "../x.png", "0123456789abcdef.png.html", "0123456789abcde.png"] {
            assert!(!is_image_name(bad) && image_type(bad).is_none(), "{bad}");
        }
    }

    /// The service as it runs: pods at `<name>.todayd.app`, shared notes read at `share.todayd.app`.
    fn service() -> Private {
        Private::of("https://api.todayd.app", "https://share.todayd.app/n/AbCdEfGhIjKlMnOpQrStUv")
    }

    #[test]
    fn no_pods_address_and_no_place_of_mine_is_on_a_page() {
        let private = service();
        assert_eq!(private, Private { domains: vec!["todayd.app".into()], open: vec!["share.todayd.app".into()] });
        let mut load = |_: &str| None;
        let text = "---\ntitle: Plans at copper-lanterns.todayd.app\n---\n\n\
            A link to [my journal](https://copper-lanterns.todayd.app/journals/j_0123abcd/notes/Money%20plan?x=1#top \"at copper-lanterns.todayd.app\").\n\n\
            Bare: <https://Copper-Lanterns.TODAYD.app/notes/Secret>. Written: https://copper-lanterns.todayd.app:8443/a/b and copper-lanterns.todayd.app.\n\n\
            In code `curl https://copper-lanterns.todayd.app/health` and\n\n```\nssh ec2-user@other-pod.todayd.app\n```\n\n\
            <a href=\"https://copper-lanterns.todayd.app/x\">raw</a>\n\n\
            Kept: [another note](https://share.todayd.app/n/Yk3vP9aQ2mLr7TbY0cHd5w), [the site](https://todayd.app/about), [the web](https://example.com/todayd.app), todayd.app.example.com.\n\n\
            Inside: [router](http://192.168.0.1/admin), [dev](http://localhost:1420/), [nas](http://nas.local/), [host](https://my-host-1.tail1234.ts.net/), [box](http://100.101.102.103:7531/), [keyed](https://me:secret@example.com/), [app](todayd://notes/Money), [file](file:///home/guest/x), [note](Money%20plan.md), [day](../2026-12-01.md#09:00).\n";
        let html = page_with("Plans", text, "See https://copper-lanterns.todayd.app/journals/j_0123abcd first", ID, &private, &mut load).unwrap().html;
        // Neither the host nor what its paths name, anywhere: markup, addresses, words.
        for gone in ["copper-lanterns", "Copper-Lanterns", "other-pod", "j_0123abcd", "Money%20plan", "notes/Secret", "8443", "192.168", "localhost", "nas.local", "ts.net", "100.101", "secret@", "todayd://", "file://", "Money%20plan.md", "2026-12-01.md"] {
            assert!(!html.contains(gone), "{gone} in {html}");
        }
        // The words of a link dropped stay, its address written out is hidden, and what a reader may open is a link.
        for kept in ["my journal", "router", "nas", "another note", "[private link]", "href=\"https://share.todayd.app/n/Yk3vP9aQ2mLr7TbY0cHd5w\"", "href=\"https://todayd.app/about\"", "href=\"https://example.com/todayd.app\"", "todayd.app.example.com", "<title>Plans at [private link]</title>", "See [private link] first"] {
            assert!(html.contains(kept), "{kept} not in {html}");
        }
        assert_eq!(html.matches("<a ").count(), 3, "{html}");

        // With no service named, a pod's address is a web address like any other; my own places still aren't linked.
        let plain = page("N", "[pod](https://copper-lanterns.todayd.app/x) [dev](http://localhost:1420/)\n", "", ID, &mut load).unwrap().html;
        assert!(plain.contains("href=\"https://copper-lanterns.todayd.app/x\"") && !plain.contains("localhost"), "{plain}");
        // A control plane by number names no domain of pods.
        assert_eq!(Private::of("http://127.0.0.1:7542", "http://127.0.0.1:7542/n/x"), Private { domains: vec![], open: vec!["127.0.0.1".into()] });
    }

    #[test]
    fn a_private_name_the_rules_missed_refuses_the_page() {
        // What the last reading is for: a name that reaches the page by a way no rule covers. Here, a picture's
        // name as the page writes it (never so in use: a picture is named by its bytes' hash).
        let private = service();
        assert!(!private.found("<img src=\"x/copper-lanterns.todayd.app.png\">").is_empty());
        assert!(private.found("<a href=\"https://share.todayd.app/n/x\">todayd.app</a> and api-todayd.app.example.org").is_empty());
        assert_eq!(Refused::Private.to_string(), "The page would show the address of a pod, which is private: nothing was published");
    }
}
