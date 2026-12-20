//! A post on X, read the two ways X offers (the developer, 2026-12-20: X's
//! own page began to come back empty, a shell for its scripts, and every
//! shared tweet got "I couldn't read this").
//!
//! 1. oEmbed (`publish.x.com/oembed`): free, no key, no limit by X's word.
//!    It gives the post's author, date and text, but a long post only to
//!    about its first 280 characters, ended with "…".
//! 2. The API (`api.x.com/2/tweets/:id`), only for a post oEmbed cut, and
//!    only with a key: $0.005 a post read, from credits bought at
//!    console.x.com. The key is had as Brave's is (the developer,
//!    2026-12-20): Todayd's on a hosted pod, released when a long post
//!    first needs it and each read counted in credits, or my own (`x.key`
//!    in the agent's secrets), as `key_sources` says. On Todayd's key at
//!    most `READS_A_DAY` a day for a pod, which is one person's
//!    (`Agent::x`); on my own, no limit of the pod's.
//!
//! Without a key, or past the day's limit on Todayd's, or when the API fails, a long
//! post is given as far as oEmbed has it, saying it goes on.
//!
//! Rejected: fxtwitter's API, which gave every post whole for nothing when
//! tried: it isn't X's, and what X closed on 2026-12-19 (its syndication
//! address) it can close there too.

use reqwest::Url;
use serde_json::Value;

use super::web;

/// oEmbed's address.
pub const OEMBED_URL: &str = "https://publish.x.com";
/// The API's address.
pub const API_URL: &str = "https://api.x.com";
/// The provider's name among the keys: its key is `x.key` in the secrets.
pub const X: &str = "x";
/// What a post read through the API costs, in US dollars.
pub const READ_USD: f64 = 0.005;
/// A read's `model` in `usage.jsonl`.
pub const READ_MODEL: &str = "x-post-read";
/// The most posts read through the API in a day on Todayd's key, for one
/// pod (the developer, 2026-12-20): $0.50 a day at the most.
pub const READS_A_DAY: u32 = 100;

/// A post, by its address.
#[derive(Debug, PartialEq, Eq)]
pub struct Post {
    /// Who posted it, as the address has it; none in `/i/status/…`.
    pub user: Option<String>,
    pub id: String,
}

impl Post {
    /// Its address without what was added to it (`?s=09`, `/photo/1`).
    pub fn address(&self) -> String {
        format!("https://x.com/{}/status/{}", self.user.as_deref().unwrap_or("i"), self.id)
    }
}

/// The post `url` is the address of, if it is one: `x.com` or
/// `twitter.com` (a `www.` or `mobile.` before it too), and a path
/// `/<user>/status/<id>`, `/i/status/<id>` or `/i/web/status/<id>`, with
/// or without more after it.
pub fn post(url: &Url) -> Option<Post> {
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("mobile.")).unwrap_or(&host);
    if host != "x.com" && host != "twitter.com" {
        return None;
    }
    let parts: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let at = parts.iter().position(|p| *p == "status" || *p == "statuses")?;
    let id = *parts.get(at + 1)?;
    if id.is_empty() || id.len() > 25 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let user = match &parts[..at] {
        [user] if *user != "i" && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => Some((*user).to_owned()),
        ["i"] | ["i", "web"] => None,
        _ => return None,
    };
    Some(Post { user, id: id.to_owned() })
}

/// A post as oEmbed gives it.
#[derive(Debug, PartialEq, Eq)]
pub struct Embedded {
    /// The author's name, and the handle without its `@`.
    pub author: String,
    pub handle: String,
    /// As X writes it: "December 19, 2026". Empty when it isn't there.
    pub date: String,
    pub text: String,
    /// X gave the beginning only: the text ends with "…" where it stopped.
    pub cut: bool,
}

/// Reads oEmbed's answer: the post is the first paragraph of its `html`,
/// a quote, and the date the last link after it.
pub fn embedded(body: &Value) -> Option<Embedded> {
    let html = body["html"].as_str()?;
    let open = html.find("<p")?;
    let start = open + html[open..].find('>')? + 1;
    let end = start + html[start..].find("</p>")?;
    let inner = &html[start..end];
    let after = &html[end..];
    let date = after.rfind("</a>").and_then(|close| after[..close].rfind('>').map(|open| web::decode(after[open + 1..close].trim()))).unwrap_or_default();
    let handle = body["author_url"].as_str().and_then(|u| u.trim_end_matches('/').rsplit('/').next()).unwrap_or_default().to_owned();
    let text = inner.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n");
    Some(Embedded { author: body["author_name"].as_str().unwrap_or_default().to_owned(), handle, date, text: web::strip_tags(&text).trim().to_owned(), cut: cut(inner) })
}

/// Whether a post's paragraph stops short: its words end with "…", before
/// the links X puts last (the post's pictures or video).
fn cut(inner: &str) -> bool {
    let mut rest = inner.trim_end();
    while rest.ends_with("</a>") {
        let Some(open) = rest.rfind("<a") else { break };
        rest = rest[..open].trim_end();
    }
    rest.ends_with('…')
}

/// A post's whole text in the API's answer: a long post's is in
/// `note_tweet`, any other's in `text`.
pub fn whole(body: &Value) -> Option<String> {
    let data = &body["data"];
    let text = data["note_tweet"]["text"].as_str().or_else(|| data["text"].as_str())?;
    Some(web::decode(text).trim().to_owned())
}

/// The post as a page's text for the model. `goes_on`: the text is its
/// beginning only.
pub fn page(post: &Embedded, goes_on: bool) -> web::Page {
    let who = match (post.author.is_empty(), post.handle.is_empty()) {
        (false, false) => format!("{} (@{})", post.author, post.handle),
        (false, true) => post.author.clone(),
        (true, false) => format!("@{}", post.handle),
        (true, true) => "Someone".to_owned(),
    };
    let when = if post.date.is_empty() { String::new() } else { format!(", {}", post.date) };
    let mut text = format!("{who} posted on X{when}:\n\n{}", post.text);
    if goes_on {
        text.push_str("\n\n(the post goes on: only its beginning could be read)");
    }
    web::Page { title: format!("{who} on X"), text, ..web::Page::default() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn at(url: &str) -> Option<Post> {
        post(&Url::parse(url).unwrap())
    }

    #[test]
    fn a_post_is_known_by_its_address() {
        let fan = Some(Post { user: Some("examplefan".into()), id: "1000000000000000001".into() });
        assert_eq!(at("https://x.com/examplefan/status/1000000000000000001?a=hHB&s=09"), fan);
        assert_eq!(at("https://mobile.twitter.com/examplefan/status/1000000000000000001/photo/1"), fan);
        assert_eq!(at("https://www.x.com/i/web/status/20"), Some(Post { user: None, id: "20".into() }));
        assert_eq!(at("https://x.com/i/status/20").unwrap().address(), "https://x.com/i/status/20");
        assert_eq!(fan.unwrap().address(), "https://x.com/examplefan/status/1000000000000000001");
        for not in ["https://x.com/examplefan", "https://x.com/examplefan/status/abc", "https://x.com/a/b/status/1", "https://notx.com/a/status/1", "https://example.com/a/status/1", "https://x.com/home"] {
            assert_eq!(at(not), None, "{not}");
        }
    }

    #[test]
    fn a_short_post_is_read_whole_from_oembed() {
        let body = json!({
            "author_name": "Example Fan",
            "author_url": "https://x.com/examplefan",
            "html": "<blockquote class=\"twitter-tweet\"><p lang=\"en\" dir=\"ltr\">A wall calendar didn&#39;t work for me.<br><br>Works great. <a href=\"https://t.co/aBcDeFgHiJ\">pic.twitter.com/aBcDeFgHiJ</a></p>&mdash; Example Fan (@examplefan) <a href=\"https://x.com/examplefan/status/1000000000000000001?ref_src=twsrc%5Etfw\">December 19, 2026</a></blockquote>\n\n",
        });
        let post = embedded(&body).unwrap();
        assert_eq!(post, Embedded { author: "Example Fan".into(), handle: "examplefan".into(), date: "December 19, 2026".into(), text: "A wall calendar didn't work for me.\n\nWorks great. pic.twitter.com/aBcDeFgHiJ".into(), cut: false });
        let page = page(&post, false);
        assert_eq!(page.title, "Example Fan (@examplefan) on X");
        assert_eq!(page.text, "Example Fan (@examplefan) posted on X, December 19, 2026:\n\nA wall calendar didn't work for me.\n\nWorks great. pic.twitter.com/aBcDeFgHiJ");
    }

    #[test]
    fn a_long_post_is_known_as_cut_by_its_end() {
        let html = |p: &str| json!({ "author_name": "Mark", "author_url": "https://x.com/dev_ab", "html": format!("<blockquote><p lang=\"en\">{p}</p>&mdash; Mark (@dev_ab) <a href=\"https://x.com/dev_ab/status/1\">December 15, 2026</a></blockquote>") });
        // As X cuts one: "…", then the post's picture.
        let post = embedded(&html("forced to go through the vendor&#39;s own MCP… <a href=\"https://t.co/T\">pic.twitter.com/T</a>")).unwrap();
        assert!(post.cut);
        assert!(page(&post, true).text.ends_with("pic.twitter.com/T\n\n(the post goes on: only its beginning could be read)"));
        assert!(embedded(&html("and so on…")).unwrap().cut);
        // "…" in the middle, or three dots, isn't X's cut.
        assert!(!embedded(&html("well… no. <a href=\"https://t.co/T\">pic.twitter.com/T</a>")).unwrap().cut);
        assert!(!embedded(&html("to be continued...")).unwrap().cut);
        assert_eq!(embedded(&json!({ "html": "nothing quoted" })), None);
    }

    #[test]
    fn the_api_gives_a_long_posts_text_in_its_note() {
        assert_eq!(whole(&json!({ "data": { "id": "1", "text": "the beginning… https://t.co/x", "note_tweet": { "text": "the beginning and the end, Q&amp;A\n" } } })).as_deref(), Some("the beginning and the end, Q&A"));
        assert_eq!(whole(&json!({ "data": { "id": "1", "text": "all of it" } })).as_deref(), Some("all of it"));
        assert_eq!(whole(&json!({ "errors": [{ "title": "Not Found Error" }] })), None);
    }
}
