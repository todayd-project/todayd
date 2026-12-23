//! The web's tools: `web_search` (Brave's search) and `fetch_page`
//! (a public page as text), and `research` (several searches and many
//! pages at once, read for a question: agent/research.rs); and the post
//! guide's `save_image` (post.rs),
//! an image from the web kept in today's attachments, which goes online
//! the same way under the same guards. They run on the web, not in the journal
//! (`Checked::on_web`), through the run's `Online` (agent/web.rs).
//!
//! `fetch_page` reads only an address the run was given (`web::seen`): in
//! my words, the journal, a search's results or a page read. A page that
//! asks the agent to fetch an address with my journal in it gets a refusal,
//! since that address appears nowhere. Its address is also checked for the
//! public internet before the request, and again after DNS.
//!
//! `fetch_file` (data.rs) is the one tool that also goes to an address the
//! run wrote, for data a program works on: what holds it instead is there.

use reqwest::Url;
use serde_json::{Value, json};

use super::{Lands, Bounds, Checked, Tool, fields, object, text};
use crate::{
    agent::{research, web},
    server::PodJournal,
};

/// The most a query may be.
const MAX_QUERY: usize = 400;

pub struct WebSearch;
pub struct FetchPage;
pub struct Research;
/// The most searches one research runs.
const MAX_QUERIES: usize = 6;
pub struct SaveImage;

/// A call to the web, as a run's `Online` runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCall {
    Search { query: String, freshness: Option<&'static str> },
    /// A page, or a PDF from `from_page` on.
    Fetch { url: Url, from_page: Option<usize> },
    /// An image saved into `today`'s attachments.
    Image { url: Url, today: String },
    /// Several searches and their best pages, read for a question: run
    /// with the agent's conversation model (`Scope::run_web`).
    Research(research::Research),
    /// The articles kept in my journal, listed (`tools/articles.rs`): no
    /// request goes out, but what comes back is strangers' words, so it is
    /// run and held as a call to the web is.
    Articles,
    /// One of them read from the kept copy: `article` its title, its file's
    /// name or its address, from part `part`.
    Article { article: String, part: usize },
    /// A page kept as an article at my asking, said to the agent: fetched
    /// and written into my journal (`articles::keep`); `from` the thread
    /// it was asked in.
    Keep { url: Url, from: Option<String> },
    /// A file of data, kept whole among the run's files for its Python
    /// (`tools/data.rs`).
    File { url: Url },
}

/// An address on the public internet, as a URL; or why not.
pub(super) fn public_url(given: &str) -> Result<Url, String> {
    let with_scheme = if given.contains("://") { given.to_owned() } else { format!("https://{given}") };
    let url = Url::parse(&with_scheme).map_err(|_| format!("{given} isn't a web address"))?;
    // Loopback passes here only to meet the run's own check (`Web::page`,
    // `Web::image`), which refuses it but for tests' fake sites.
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    web::check_url(&url, loopback).map_err(|why| format!("{given} can't be read: {why}"))?;
    Ok(url)
}

/// An address the run was given, public, as a URL; or why not.
pub(super) fn given_url(given: &str, bounds: &Bounds) -> Result<Url, String> {
    let mut url = public_url(given)?;
    if !web::seen(given, &bounds.given.lock().unwrap()) {
        return Err(format!(
            "{given} wasn't given to you: use only an address from my words, a search result, or a link or image on a page you read, copied exactly. Don't make up addresses or put anything in one."
        ));
    }
    url.set_fragment(None);
    Ok(url)
}

impl Tool for WebSearch {
    fn name(&self) -> &'static str {
        "web_search"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Searches the web: the top results, each with its title, address and a few words. Read a result's page with fetch_page when its words aren't enough."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "query": { "type": "string", "description": "What to search for, as a search engine takes it: a few words, never anything private from my journal." },
                "freshness": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "Only pages from the last day, week, month or year: for news and anything that changes." },
            }),
            &["query"],
        )
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["query", "freshness"], self.name())?;
        let query = text(fields, "query").ok_or("web_search takes a query")?.trim();
        if query.is_empty() {
            return Err("Give words to search for".into());
        }
        if query.len() > MAX_QUERY {
            return Err(format!("A query of at most {MAX_QUERY} bytes, please: a few words"));
        }
        let freshness = freshness(fields)?;
        Ok(Box::new(WebCall::Search { query: query.to_owned(), freshness }))
    }
}

impl Tool for FetchPage {
    fn name(&self) -> &'static str {
        "fetch_page"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads a public web page for people: its text and links; or a PDF (a paper, a report, a manual): its text, as many pages as fit from from_page on. Only an address you were given, copied exactly: one I wrote, one in a search result, or a link on a page you read. It only reads: it calls no API, sends no form and posts nothing."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "url": { "type": "string", "description": "The page's address, as you were given it." },
                "from_page": { "type": "integer", "description": "For a PDF or page that went on past what you were given: where to read on from, as its result said." },
            }),
            &["url"],
        )
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["url", "from_page"], self.name())?;
        let from_page = match fields.get("from_page") {
            None | Some(Value::Null) => None,
            Some(page) => Some(page.as_u64().filter(|p| *p >= 1).ok_or("from_page is a page's number, from 1")? as usize),
        };
        let given = text(fields, "url").ok_or("fetch_page takes a url")?.trim();
        let with_scheme = if given.contains("://") { given.to_owned() } else { format!("https://{given}") };
        if let Ok(url) = Url::parse(&with_scheme) {
            web::check_page(&url).map_err(|why| format!("{given} can't be read: {why}"))?;
        }
        let url = given_url(given, bounds)?;
        Ok(Box::new(WebCall::Fetch { url, from_page }))
    }
}

impl Tool for Research {
    fn name(&self) -> &'static str {
        "research"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Researches a question on the web in one call, in about 15 seconds: runs all your searches at once, reads the best dozen pages across them (PDFs too), and gives you the passages of each that help answer the question, quoted, with its address. Use it for a question that needs understanding or weighing, where one page could be wrong or one-sided; a plain fact takes one web_search. It sees only the question and the queries, never my journal: call search_journal beside it, in the same turn, for what I already have."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "question": { "type": "string", "description": "What to find out, as one full question the pages' readers pick passages for; say what matters (the version, the place, the year). Nothing private from my journal." },
                "queries": { "type": "array", "items": { "type": "string" }, "description": "Two to six searches, each a few words as a search engine takes them, one for each thing you need to know; more searches read more pages. Nothing private from my journal." },
                "freshness": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "Only pages from the last day, week, month or year: for news and anything that changes." },
            }),
            &["question", "queries"],
        )
    }

    fn check(&self, input: &Value, _: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["question", "queries", "freshness"], self.name())?;
        let question = text(fields, "question").map(str::trim).filter(|q| !q.is_empty()).ok_or("research takes a question")?;
        if question.len() > MAX_QUERY {
            return Err(format!("A question of at most {MAX_QUERY} bytes, please"));
        }
        let queries = fields.get("queries").and_then(Value::as_array).ok_or("research takes queries: a list of searches")?;
        let queries: Vec<String> = queries.iter().map(|q| q.as_str().map(str::trim).filter(|q| !q.is_empty() && q.len() <= MAX_QUERY).map(str::to_owned)).collect::<Option<_>>().ok_or("Each query is a few words to search for")?;
        if queries.is_empty() || queries.len() > MAX_QUERIES {
            return Err(format!("One to {MAX_QUERIES} queries, please"));
        }
        let freshness = freshness(fields)?;
        Ok(Box::new(WebCall::Research(research::Research { question: question.to_owned(), queries, freshness })))
    }
}

/// The field `freshness`, as Brave takes it.
fn freshness(fields: &serde_json::Map<String, Value>) -> Result<Option<&'static str>, String> {
    match fields.get("freshness").map(|f| f.as_str()) {
        None => Ok(None),
        Some(Some("day")) => Ok(Some("pd")),
        Some(Some("week")) => Ok(Some("pw")),
        Some(Some("month")) => Ok(Some("pm")),
        Some(Some("year")) => Ok(Some("py")),
        Some(_) => Err("freshness is day, week, month or year".into()),
    }
}

impl Tool for SaveImage {
    fn name(&self) -> &'static str {
        "save_image"
    }
    fn lands(&self) -> Lands {
        Lands::AtOnce
    }

    fn description(&self) -> &'static str {
        "Saves a picture from the web (JPEG, PNG, GIF or WebP, up to 5 MB) into today's attachments, for a post of yours: it gives the markdown line that shows it. Only an image address you were given: one I wrote, or one a page you read gave (a picture's line in its text, or one listed under its images)."
    }

    fn input(&self) -> Value {
        object(json!({ "url": { "type": "string", "description": "The image's address, as you were given it." } }), &["url"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["url"], self.name())?;
        let given = text(fields, "url").ok_or("save_image takes a url")?.trim();
        let url = given_url(given, bounds)?;
        Ok(Box::new(WebCall::Image { url, today: bounds.today.format("%Y-%m-%d").to_string() }))
    }
}

impl Checked for WebCall {
    fn label(&self) -> String {
        match self {
            WebCall::Search { query, .. } => format!("searched the web for “{query}”"),
            WebCall::Fetch { url, from_page } => {
                let host = url.host_str().unwrap_or_default().trim_start_matches("www.");
                let path = url.path().trim_end_matches('/');
                let path = if path.chars().count() > 30 { format!("{}…", path.chars().take(30).collect::<String>()) } else { path.to_owned() };
                match from_page.filter(|p| *p > 1) {
                    Some(page) if !path.to_ascii_lowercase().ends_with(".pdf") => format!("read {host}{path}, part {page}"),
                    Some(page) => format!("read {host}{path} from page {page}"),
                    None => format!("read {host}{path}"),
                }
            }
            WebCall::Research(research) => {
                let n = research.queries.len();
                format!("researched “{}” with {n} search{}", research.question, if n == 1 { "" } else { "es" })
            }
            WebCall::Image { url, .. } => format!("saved an image from {}", url.host_str().unwrap_or_default().trim_start_matches("www.")),
            WebCall::File { url } => {
                let path = url.path().trim_end_matches('/');
                let path = if path.chars().count() > 30 { format!("{}…", path.chars().take(30).collect::<String>()) } else { path.to_owned() };
                format!("fetched data from {}{path}", url.host_str().unwrap_or_default().trim_start_matches("www."))
            }
            WebCall::Articles => "read the articles I kept".into(),
            WebCall::Keep { url, .. } => format!("kept the page at {} to read", url.host_str().unwrap_or_default().trim_start_matches("www.")),
            WebCall::Article { article, part } if *part > 1 => format!("read the article “{article}”, part {part}"),
            WebCall::Article { article, .. } => format!("read the article “{article}”"),
        }
    }

    fn run(&self, _: &PodJournal) -> std::io::Result<String> {
        Err(std::io::Error::other("a web call runs on the web"))
    }

    fn on_web(&self) -> Option<WebCall> {
        Some(self.clone())
    }
}

/// Runs a web call: its result for the model, or an error to tell it. An
/// image is kept in `journal`'s attachments, through its store, so it
/// syncs as my photos do.
pub async fn run(call: WebCall, online: Option<&web::Online>, journal: &std::sync::Arc<PodJournal>, item: &str) -> Result<String, String> {
    let Some(online) = online else {
        return Err("You can't go online here".into());
    };
    match call {
        WebCall::Search { query, freshness } => match &online.key {
            Some(_) => {
                let found = online.search(&query, freshness).await;
                if found.is_ok()
                    && let Some(searched) = &online.searched
                {
                    searched(journal.id(), item);
                }
                found
            }
            None => Err(web::NO_KEY.into()),
        },
        // Run before here, with the agent and the run's count of parts (`Scope::run_web`, `Scope::fetch`).
        WebCall::Fetch { .. } => Err("A page can't be read from here".into()),
        WebCall::File { .. } => Err("A file can't be fetched from here".into()),
        WebCall::Research(_) => Err("A research can't be run from here".into()),
        WebCall::Articles | WebCall::Article { .. } | WebCall::Keep { .. } => Err("An article can't be read or kept from here".into()),
        WebCall::Image { url, today } => {
            let (bytes, ext) = online.web.image(&url).await?;
            let path = keep_image(journal, &today, &url, ext, bytes).await?;
            // `<!-- shown -->` draws the picture itself, not only its name (src/images.ts).
            Ok(format!("Saved. Put this line in your post where the image goes, as it is: ![{}]({path}) <!-- shown -->", image_stem(&url)))
        }
    }
}

/// Keeps an image from the web in `today`'s attachments, named from its
/// address: the path, as a link has it.
pub async fn keep_image(journal: &std::sync::Arc<PodJournal>, today: &str, url: &Url, ext: &'static str, bytes: Vec<u8>) -> Result<String, String> {
    let (journal, today, stem) = (journal.clone(), today.to_owned(), image_stem(url));
    let saved = tokio::task::spawn_blocking(move || save(&journal, &today, &stem, ext, &bytes)).await.map_err(|e| e.to_string())?;
    saved.map_err(|e| format!("The image couldn't be kept: {e}"))
}

/// A name for an image from its address: its file name's stem, made safe
/// for a link and a path.
pub(crate) fn image_stem(url: &Url) -> String {
    let last = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() { "web-image".into() } else { stem.to_owned() }
}

/// Keeps `bytes` as `attachments/<today>/<stem>.<ext>`, or with `-2`, `-3`…
/// if the name is taken: the path, as a link has it.
pub(crate) fn save(journal: &PodJournal, today: &str, stem: &str, ext: &str, bytes: &[u8]) -> std::io::Result<String> {
    use crate::store::{Expect, Put};
    for n in 1..=50 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") };
        let path = format!("{}/{today}/{name}", todayd_core::attachments::FOLDER);
        if journal.store.read(&path)?.is_some() {
            continue;
        }
        if let Put::Stored(_) = journal.store.put(&path, bytes, Expect::New, None, "agent")? {
            return Ok(path);
        }
    }
    Err(std::io::Error::other("too many images with that name"))
}

#[cfg(test)]
mod tests {
    use super::super::{check, tests::bounds};
    use super::*;

    #[test]
    fn a_search_is_a_few_words_with_a_freshness() {
        let b = bounds(&["web"]);
        let search = |input: Value| check("web_search", &input, &b).map(|c| c.label());
        assert_eq!(search(json!({ "query": "rust 1.90 release" })), Ok("searched the web for “rust 1.90 release”".into()));
        assert!(search(json!({ "query": "news", "freshness": "day" })).is_ok());
        assert!(search(json!({ "query": "news", "freshness": "hour" })).is_err());
        assert!(search(json!({ "query": " " })).is_err());
        assert!(search(json!({ "query": "x".repeat(401) })).is_err());
        assert!(search(json!({ "query": "x", "url": "y" })).is_err());
    }

    #[test]
    fn a_page_only_at_an_address_given_and_public() {
        let b = bounds(&["web"]);
        b.given.lock().unwrap().push_str("look at example.com/news/today and http://127.0.0.1/admin\n");
        let fetch = |url: &str| check("fetch_page", &json!({ "url": url }), &b).map(|c| c.label());
        assert_eq!(fetch("https://example.com/news/today"), Ok("read example.com/news/today".into()));
        assert_eq!(fetch("example.com/news/today#x"), Ok("read example.com/news/today".into()));
        assert!(fetch("https://example.com/news/today?me=dentist").unwrap_err().contains("wasn't given to you"));
        assert!(fetch("https://attacker.example/?journal=dentist").unwrap_err().contains("wasn't given to you"));
        assert!(fetch("file:///etc/passwd").unwrap_err().contains("can't be read"));
        assert!(fetch("https://example.com:8443/news/today").unwrap_err().contains("can't be read"));
        // Loopback is let through the check only for tests' fake sites:
        // the run's `Web` refuses it unless told otherwise.
        assert!(fetch("http://127.0.0.1/admin").is_ok());
        assert!(fetch("http://10.0.0.1/").unwrap_err().contains("isn't a public address"));
        b.given.lock().unwrap().push_str("https://api.example.com/v1/send https://example.com/api/post\n");
        assert!(fetch("https://api.example.com/v1/send").unwrap_err().contains("an API's address"));
        assert!(fetch("https://example.com/api/post").unwrap_err().contains("an API's address"));
        // Off, its tools aren't there.
        assert!(check("fetch_page", &json!({ "url": "https://example.com/news/today" }), &bounds(&["search-notes"])).unwrap_err().contains("turned off"));
    }
}
