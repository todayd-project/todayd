//! Articles kept (epic `reader.md`): a page fetched, read as an article
//! (`reader.rs`) and written into the journal as `articles/<title>.md`
//! (`todayd_core::articles`), its pictures in today's attachments.
//!
//! Kept as it lands, for a web address I post or share on today, when the
//! judge says it would read well in the app: so the essay I shared at night
//! is on my phone by the morning, and waits in the list to read. For any
//! other link (a source under an answer) a device asks (`keep`, `asked`),
//! and the page is kept whatever the judge says, if it has text at all:
//! "Read here" in a link's menu.
//!
//! No model is part of this. It needs no key and none of the agent's
//! settings but its way to the web, which reads public addresses only
//! (`web.rs`).
//!
//! An article is a stranger's writing in my journal. Nothing here gives it
//! to the model; the agent reads one through `tools/articles.rs`, under the
//! web's rule.

use std::{collections::HashMap, io, sync::Arc, time::Duration};

use chrono::NaiveDateTime;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use todayd_core::{articles, daylinks, daylog::DayLog, journal, requests, settings};

use super::{
    reader::{self, Verdict},
    tools, web,
};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// Who wrote an article's file, in the store's history.
const WRITER: &str = "reader";
/// How long a post's addresses are left alone after they last changed, as
/// a link's summary waits (`links.rs`): an address being typed isn't
/// fetched half-written. Not for a share, which the app marks sent.
const QUIET: chrono::TimeDelta = chrono::TimeDelta::seconds(15);
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// The addresses looked at today, kept or not, so each is fetched once.
const STATE: &str = "articles-looked.json";
/// Pictures fetched at a time, and how long all of them may take.
const PICTURES_AT_ONCE: usize = 4;
const PICTURES_TIME: Duration = Duration::from_secs(40);
/// A picture's shorter side, at least: smaller is an icon or a spacer.
const MIN_SIDE: u32 = 200;
/// The fewest figures lost for a page to be the web's to read.
const MIN_LOST: usize = 3;

/// Whether a kept page reads better on the web than its copy: at least
/// `MIN_LOST` of its figures aren't in the copy (`lost`: charts the page
/// draws itself and pictures that couldn't be fetched), and they are more
/// than the pictures `kept`. Its link then opens the page, and the copy
/// stays to search and for the day the page is gone (the developer,
/// 2026-12-09: "it can open the web directly rather than the converted &
/// saved article if the heuristics determine the article can't match the
/// web's reading experience").
pub fn better_on_web(lost: usize, kept: usize) -> bool {
    lost >= MIN_LOST && lost > kept
}

/// The words a page I asked for must have to be kept.
const MIN_ASKED: usize = 40;

/// Held while a page is kept (`keep`).
static KEEPING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why a page wasn't kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Never read here, by its address alone.
    Never,
    /// It couldn't be fetched or read, and why.
    Unread(String),
    /// It was read, and is the browser's: why.
    Browser(&'static str),
}

impl Refused {
    /// In words for me.
    pub fn words(&self) -> String {
        match self {
            Refused::Never => "This page isn't one to read here".into(),
            Refused::Unread(why) => why.clone(),
            Refused::Browser(why) => (*why).to_owned(),
        }
    }
}

/// Keeps the page at `address` as an article and gives its name; the name
/// of the copy kept already, if there is one. `from`: the post it landed
/// in. `asked`: I asked for this page, so it is kept if it has text at
/// all; else only what isn't `articles::never` and passes the judge.
pub async fn keep(journal: &Arc<PodJournal>, web: &Arc<web::Web>, address: &str, from: Option<String>, asked: bool) -> Result<String, Refused> {
    let url = Url::parse(address.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https")).ok_or(Refused::Never)?;
    if !asked && articles::never(url.as_str()) {
        return Err(Refused::Never);
    }
    // One at a time: my post's link kept as it lands and the agent asked to
    // keep the same page in that post would else each find no copy, and
    // write two.
    let _one = KEEPING.lock().await;
    if let Some(name) = journal.journal.article_for(url.as_str()) {
        return Ok(name);
    }
    let (at, html) = web.html(&url).await.map_err(Refused::Unread)?;
    // A short address that led elsewhere: the page's own may be kept already.
    if let Some(name) = journal.journal.article_for(at.as_str()) {
        return Ok(name);
    }
    let (program, served) = (web.reader(), at.clone());
    let page = tokio::task::spawn_blocking(move || reader::read(&program, html, &served)).await.map_err(|e| Refused::Unread(e.to_string()))?.map_err(Refused::Unread)?;
    if asked {
        if page.words < MIN_ASKED {
            return Err(Refused::Browser("The page has no text to read here"));
        }
    } else if let Verdict::Browser(why) = reader::judge(&page) {
        return Err(Refused::Browser(why));
    }
    let today = journal::today(settings::read(journal.journal.root()).day_start);
    let (markdown, kept, failed) = with_kept_pictures(journal, web, &today, &page.markdown).await;
    let lost = page.drawn + failed;
    let mut address = at.clone();
    address.set_fragment(None);
    let title = if page.title.is_empty() { page.site.clone() } else { page.title.clone() };
    // The page's other addresses: the one asked for when it led here, and the one the page gives as its own.
    let mut also: Vec<String> = Vec::new();
    for other in [Some(url.to_string()), page.canonical.clone()].into_iter().flatten() {
        if articles::key(&other).is_some_and(|k| Some(&k) != articles::key(address.as_str()).as_ref() && !also.iter().any(|a| articles::key(a).as_ref() == Some(&k))) {
            also.push(other);
        }
    }
    let meta = articles::Meta { url: address.to_string(), title: title.clone(), site: page.site.clone(), author: page.author.clone(), published: page.published.clone(), kept: Some(today), read: None, words: page.words, from, paid: page.paid, also, lost, web: better_on_web(lost, kept) };
    let text = articles::file(&meta, &markdown);
    let j = journal.clone();
    tokio::task::spawn_blocking(move || write_new(&j, &articles::name_from(&title), &text)).await.map_err(|e| Refused::Unread(e.to_string()))?.map_err(|e| Refused::Unread(format!("The article couldn't be kept: {e}")))
}

/// Writes `text` as a new article named `name`, or `name 2`, `name 3`… when
/// that is another page's: the name it got.
fn write_new(journal: &PodJournal, name: &str, text: &str) -> io::Result<String> {
    for n in 1..=50 {
        let name = if n == 1 { name.to_owned() } else { format!("{} {n}", name.chars().take(todayd_core::notes::MAX_TITLE - 3).collect::<String>().trim_end()) };
        let path = articles::path(&name);
        if journal.store.read(&path)?.is_some() {
            continue;
        }
        if let Put::Stored(_) = journal.store.put(&path, text.as_bytes(), Expect::New, None, WRITER)? {
            return Ok(name);
        }
    }
    Err(io::Error::other("too many articles with that title"))
}

/// `markdown` with each of its pictures fetched and kept in `today`'s
/// attachments, linked from there (`../attachments/…`, as from a note); a
/// picture that can't be fetched, isn't one, or is too small is taken out.
/// Nothing in an article is loaded from the web when I read it. With it,
/// how many pictures were kept, and how many couldn't be fetched (not the
/// ones too small to be the article's: an icon gone is nothing lost).
async fn with_kept_pictures(journal: &Arc<PodJournal>, web: &Arc<web::Web>, today: &str, markdown: &str) -> (String, usize, usize) {
    use futures_util::StreamExt;
    let mut wanted: Vec<Url> = Vec::new();
    for (_, address) in reader::pictures(markdown) {
        if let Ok(url) = Url::parse(&address)
            && !wanted.contains(&url)
        {
            wanted.push(url);
        }
    }
    let asked = wanted.len();
    let fetch = |url: Url| {
        let (journal, web, today) = (journal.clone(), web.clone(), today.to_owned());
        async move {
            // `None`: it couldn't be fetched or kept. `Some(None)`: too small to be the article's.
            let (bytes, ext) = web.image(&url).await.ok()?;
            let (width, height) = web::image_size(&bytes)?;
            if width.min(height) < MIN_SIDE {
                return Some(None);
            }
            let stem = tools::image_stem(&url);
            let path = tokio::task::spawn_blocking(move || tools::keep_attachment(&journal, &today, &stem, ext, &bytes)).await.ok()?.ok()?;
            Some(Some((url.to_string(), path)))
        }
    };
    // Out of time: none is kept, and each counts as not fetched.
    let fetched: Vec<Option<Option<(String, String)>>> = tokio::time::timeout(PICTURES_TIME, futures_util::stream::iter(wanted).map(fetch).buffer_unordered(PICTURES_AT_ONCE).collect()).await.unwrap_or_else(|_| vec![None; asked]);
    let failed = fetched.iter().filter(|f| f.is_none()).count();
    let kept: HashMap<String, String> = fetched.into_iter().flatten().flatten().collect();
    // Shown, not only named: `<!-- shown -->` draws a picture under its line (src/images.ts).
    let text = reader::with_pictures(markdown, " <!-- shown -->", |_, address| kept.get(address).map(|path| format!("../{}", path.replace(' ', "%20"))));
    (text, kept.len(), failed)
}

/// One page judged at a time: a research reads a dozen at once, and each
/// reader is a process of its own.
static JUDGING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Judges a page a run of the agent just read, in passing and off the
/// run's own path: `html` as served from `at`, asked for as `asked`. One
/// that would read well in the app is remembered in the journal
/// (`articles::READABLE`) by its addresses' keys (the one asked for, the one
/// it was served from, the one it gives as its own), so that a link to it
/// in the answer is marked as an article's on every device, and kept when
/// I open it. Nothing of the page is kept here, and nothing more is
/// fetched: the reader has only what the run read.
pub fn judged(journal: Arc<PodJournal>, web: Arc<web::Web>, asked: Url, at: Url, html: Vec<u8>) {
    if articles::never(at.as_str()) {
        return;
    }
    tokio::spawn(async move {
        let Ok(_one) = JUDGING.acquire().await else { return };
        let (program, served) = (web.reader(), at.clone());
        let Ok(Ok(page)) = tokio::task::spawn_blocking(move || reader::read(&program, html, &served)).await else { return };
        if reader::judge(&page) != Verdict::Reader {
            return;
        }
        let mut keys: Vec<String> = Vec::new();
        for address in [Some(asked.to_string()), Some(at.to_string()), page.canonical].into_iter().flatten() {
            if let Some(key) = articles::key(&address).filter(|k| !keys.contains(k)) {
                keys.push(key);
            }
        }
        let remembered = tokio::task::spawn_blocking(move || remember_readable(&journal, &keys)).await;
        if let Ok(Err(e)) = remembered {
            eprintln!("todayd: a readable page couldn't be remembered: {e}");
        }
    });
}

/// Adds `keys` to the journal's readable pages, if it hasn't them.
fn remember_readable(journal: &PodJournal, keys: &[String]) -> io::Result<()> {
    for _ in 0..5 {
        let before = journal.store.read(articles::READABLE)?;
        let known = before.as_ref().map(|(bytes, _)| articles::Readable::parse(bytes)).unwrap_or_default();
        let Some(now) = known.with(keys) else { return Ok(()) };
        let expect = before.map_or(Expect::New, |(_, rev)| Expect::Rev(rev));
        if let Put::Stored(_) | Put::Merged(_) = journal.store.put(articles::READABLE, &now.to_bytes(), expect, None, WRITER)? {
            return Ok(());
        }
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    date: String,
    /// The addresses looked at today, by their `articles::key`.
    done: Vec<String>,
}

/// A post of mine on today: its entry's creation time, its own, the time
/// it last changed, whether the app marked it sent, and its addresses that
/// may be an article's.
struct Post {
    entry: String,
    key: String,
    changed: String,
    sent: bool,
    addresses: Vec<String>,
}

/// My posts on `log` that have an address to look at: my entries and my
/// replies, the agent's left out, as a reminder's and a job's posts are
/// (they aren't links I posted).
fn posts(log: &DayLog) -> Vec<Post> {
    let mut found = Vec::new();
    let mut add = |entry: &str, key: String, created: &str, edited: Option<&str>, rest: &str, body: &str| {
        if requests::author(rest).is_some() || rest.split_whitespace().any(|w| w == "reminder" || w == "job") {
            return;
        }
        let addresses: Vec<String> = articles::addresses(body).into_iter().filter(|a| !articles::never(a)).collect();
        if !addresses.is_empty() {
            found.push(Post { entry: entry.to_owned(), key, changed: edited.unwrap_or(created).to_owned(), sent: requests::sent(rest), addresses });
        }
    };
    for e in &log.entries {
        add(&e.created, e.created.clone(), &e.created, e.edited.as_deref(), &e.rest, &e.body);
        for (i, r) in e.replies.iter().enumerate() {
            add(&e.created, format!("{} reply {i} {}", e.created, r.created), &r.created, r.edited.as_deref(), &r.rest, &r.body);
        }
    }
    found
}

/// When this pod first saw each post's addresses as they are now, by the
/// post's key. In memory: after a restart they are waited for again.
type Seen = HashMap<String, (Vec<String>, NaiveDateTime)>;

/// Keeps the articles among the addresses I post on today, now and at each
/// change, until the pod stops or the journal is removed.
pub async fn keep_links(web: Arc<web::Web>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    let mut seen = Seen::new();
    loop {
        if let Err(e) = look(&web, &journal, &mut seen).await {
            eprintln!("todayd: keeping articles in {} failed: {e}", journal.id());
        }
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                // A moment for a burst of writes; a share is acted on at once after it.
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}

async fn look(web: &Arc<web::Web>, journal: &Arc<PodJournal>, seen: &mut Seen) -> io::Result<()> {
    let date = journal::today(settings::read(journal.journal.root()).day_start);
    let Some((bytes, _)) = journal.store.read(&format!("{date}.md"))? else { return Ok(()) };
    let log = DayLog::parse(&String::from_utf8_lossy(&bytes));
    let now = chrono::Local::now().naive_local();
    let posts = posts(&log);
    let mut still = Seen::new();
    for post in &posts {
        let since = match seen.remove(&post.key) {
            Some((was, since)) if was == post.addresses => since,
            _ => now,
        };
        still.insert(post.key.clone(), (post.addresses.clone(), since));
    }
    *seen = still;
    let path = journal.data_dir().join(STATE);
    let mut state: State = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if state.date != date {
        state = State { date: date.clone(), done: Vec::new() };
    }
    let at = |time: &str| -> Option<NaiveDateTime> {
        match time.split_once(' ') {
            Some(_) => NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M").ok(),
            None => NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M").ok(),
        }
    };
    for post in posts {
        let quiet = post.sent || (at(&post.changed).is_some_and(|t| now - t >= QUIET) && seen.get(&post.key).is_some_and(|(_, since)| now - *since >= QUIET));
        if !quiet {
            continue;
        }
        for address in post.addresses {
            let Some(key) = articles::key(&address) else { continue };
            if state.done.contains(&key) {
                continue;
            }
            match keep(journal, web, &address, Some(daylinks::entry_target(&date, &post.entry)), false).await {
                Ok(name) => eprintln!("todayd: kept an article, {name}"),
                Err(why) => eprintln!("todayd: no article at {}: {}", Url::parse(&address).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default(), why.words()),
            }
            // Once an address a day, kept or not: a page that isn't an
            // article, or one I deleted, isn't fetched at every look.
            state.done.push(key);
            journal::atomic_write(&path, &serde_json::to_vec(&state).map_err(io::Error::other)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn my_posts_addresses_are_looked_at_and_not_the_agents() {
        let day = "<!-- entry 09:00 -->\nread this https://essays.example/p/an-essay and https://x.com/a/status/1\n<!-- reply 09:01 by a1 \"Ada\" -->\nFound it: [the essay](https://other.example/p/found)\n<!-- reply 09:02 -->\nalso https://news.example/2026/12/04/story.html\n<!-- entry 09:03 reminder due=2026-12-05T09:00 -->\nReminder: https://reminded.example/p/x\n<!-- entry 09:04 by a1 \"Ada\" job -->\n[a page](https://job.example/p/y)\n<!-- entry 09:05 sent -->\nhttps://shared.example/p/z\n";
        let posts = posts(&DayLog::parse(day));
        let found: Vec<(&str, bool, Vec<&str>)> = posts.iter().map(|p| (p.entry.as_str(), p.sent, p.addresses.iter().map(String::as_str).collect())).collect();
        assert_eq!(found, [("09:00", false, vec!["https://essays.example/p/an-essay"]), ("09:00", false, vec!["https://news.example/2026/12/04/story.html"]), ("09:05", true, vec!["https://shared.example/p/z"])]);
    }
}
