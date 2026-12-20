//! A post on X read from a fake X (agent/x.rs): a short one from oEmbed
//! alone, a long one whole from the API with my key, and the day's limits on todayd's keys.

use std::{
    future::IntoFuture,
    sync::{Arc, Mutex},
};

use axum::{Json, Router, http::HeaderMap};
use reqwest::Url;
use serde_json::json;
use tempfile::TempDir;
use todayd_core::sync::api::AgentChange;
use todayd_pod::agent::{Agent, web::{self, Doc}, x};

/// A fake X: oEmbed and the API at one address, keeping what it was asked.
async fn fake_x(asked: Arc<Mutex<Vec<String>>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(move |headers: HeaderMap, uri: axum::http::Uri| {
        use axum::response::IntoResponse;
        let asked = asked.clone();
        async move {
            let key = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("no key").to_owned();
            asked.lock().unwrap().push(format!("{uri} [{key}]"));
            let quote = |p: &str| Json(json!({ "author_name": "Mark", "author_url": "https://x.com/dev_ab", "html": format!("<blockquote class=\"twitter-tweet\"><p lang=\"en\" dir=\"ltr\">{p}</p>&mdash; Mark (@dev_ab) <a href=\"https://x.com/dev_ab/status/1\">December 15, 2026</a></blockquote>") })).into_response();
            let query = uri.query().unwrap_or_default();
            match uri.path() {
                "/oembed" if query.contains("status%2F404") => axum::http::StatusCode::NOT_FOUND.into_response(),
                "/oembed" if query.contains("dev_ab") => quote("What is the vendor thinking? Developers will be forced to go through the vendor&#39;s own MCP… <a href=\"https://t.co/T\">pic.twitter.com/T</a>"),
                "/oembed" => quote("A short post."),
                "/2/tweets/401" => axum::http::StatusCode::UNAUTHORIZED.into_response(),
                path if path.starts_with("/2/tweets/") => Json(json!({ "data": { "id": "1", "text": "What is the vendor thinking?… https://t.co/T", "note_tweet": { "text": "What is the vendor thinking? Developers will be forced to go through the vendor's own MCP servers, and pay for it." } } })).into_response(),
                "/res/v1/web/search" => Json(json!({ "web": { "results": [{ "title": "Naps", "url": "https://example.com/naps", "description": "A few words.", "age": "" }] } })).into_response(),
                _ => axum::http::StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    tokio::spawn(axum::serve(listener, router).into_future());
    address
}

fn text(doc: &Doc) -> &str {
    match doc {
        Doc::Page { page, .. } => &page.text,
        Doc::Pdf { .. } => panic!("a post is a page"),
    }
}

#[tokio::test]
async fn a_post_on_x_is_read_from_oembed_and_a_long_one_from_the_api_with_my_key() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let fake = fake_x(asked.clone()).await;
    let data = TempDir::new().unwrap();
    let agent = Arc::new(Agent::new(data.path(), "http://127.0.0.1:9"));
    agent.web.set_x(&fake);
    let dir = data.path().join("agent");
    let url = |s: &str| Url::parse(s).unwrap();
    let take = |asked: &Mutex<Vec<String>>| std::mem::take(&mut *asked.lock().unwrap());

    // Without a key: a short post whole, a long one by its beginning, saying so.
    assert!(!agent.info().unwrap().has_x_key);
    let short = agent.online().doc(&url("https://x.com/examplefan/status/7?s=09"), "", "").await.unwrap();
    assert_eq!(short.at().as_str(), "https://x.com/examplefan/status/7");
    assert_eq!(text(&short), "Mark (@dev_ab) posted on X, December 15, 2026:\n\nA short post.");
    assert!(short.for_model(1).unwrap().contains("title=\"Mark (@dev_ab) on X\""));
    let long = agent.online().doc(&url("https://twitter.com/dev_ab/status/1"), "", "").await.unwrap();
    assert!(text(&long).ends_with("own MCP… pic.twitter.com/T\n\n(the post goes on: only its beginning could be read)"), "{}", text(&long));
    assert_eq!(take(&asked), ["/oembed?url=https%3A%2F%2Fx.com%2Fexamplefan%2Fstatus%2F7&omit_script=1&dnt=true [no key]", "/oembed?url=https%3A%2F%2Fx.com%2Fdev_ab%2Fstatus%2F1&omit_script=1&dnt=true [no key]"]);
    // The reader and research ask without a run's key: oEmbed alone.
    assert!(text(&agent.web.doc(&url("https://x.com/dev_ab/status/1")).await.unwrap()).contains("the post goes on"));
    // A post that is gone.
    let gone = agent.online().doc(&url("https://x.com/dev_ab/status/404"), "", "").await.err().unwrap();
    assert_eq!(gone, "The post couldn't be read: it is deleted, or not public");
    take(&asked);

    // With my key: the short one still costs nothing; the long one is read
    // whole through the API, counted and its cost kept.
    let info = agent.change(AgentChange { x_key: Some("x-bearer".into()), ..AgentChange::default() }).unwrap();
    assert!(info.has_x_key);
    agent.online().doc(&url("https://x.com/examplefan/status/7"), "", "day.md").await.unwrap();
    let long = agent.online().doc(&url("https://x.com/dev_ab/status/1"), "", "day.md").await.unwrap();
    assert_eq!(text(&long), "Mark (@dev_ab) posted on X, December 15, 2026:\n\nWhat is the vendor thinking? Developers will be forced to go through the vendor's own MCP servers, and pay for it.");
    let seen = take(&asked);
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(seen[2], "/2/tweets/1?tweet.fields=note_tweet [Bearer x-bearer]");
    let usage = std::fs::read_to_string(dir.join("usage.jsonl")).unwrap();
    assert_eq!(usage.lines().count(), 1, "{usage}");
    let line: serde_json::Value = serde_json::from_str(usage.lines().next().unwrap()).unwrap();
    assert_eq!((line["what"].as_str(), line["model"].as_str(), line["usd"].as_f64(), line["item"].as_str()), (Some("post"), Some(x::READ_MODEL), Some(x::READ_USD), Some("day.md")));
    // A key refused: the beginning, and no cost.
    let refused = agent.online().doc(&url("https://x.com/dev_ab/status/401"), "", "day.md").await.unwrap();
    assert!(text(&refused).contains("the post goes on"));
    assert_eq!(std::fs::read_to_string(dir.join("usage.jsonl")).unwrap().lines().count(), 1);
    // My own key is mine to spend: no day's count kept, and none held to.
    assert!(!dir.join("x-reads.json").exists());

    // The key removed: oEmbed alone again.
    assert!(!agent.change(AgentChange { x_key: Some(String::new()), ..AgentChange::default() }).unwrap().has_x_key);
    assert!(agent.online().x.is_none());
}

/// todayd's keys, as KMS would release them.
struct Todayds;

impl todayd_pod::agent::service::Release for Todayds {
    fn release(&self, provider: &str) -> Result<todayd_pod::agent::service::Secret, String> {
        Ok(todayd_pod::agent::service::Secret::new(format!("todayds-{provider}")))
    }
}

/// The developer, 2026-12-20: who is on todayd's credits is held to a
/// day's limit, 100 long posts read on X and 200 searches; on a key of my
/// own there is none.
#[tokio::test]
async fn on_todayds_keys_a_day_has_100_posts_read_on_x_and_200_searches_and_on_my_own_no_limit() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let fake = fake_x(asked.clone()).await;
    let data = TempDir::new().unwrap();
    let agent = Arc::new(Agent::new(data.path(), "http://127.0.0.1:9"));
    agent.web.set_x(&fake);
    agent.web.set_brave(&fake);
    agent.offer_service(Arc::new(Todayds), Arc::new(|| Ok(todayd_core::catalog::Catalog::first())));
    let dir = data.path().join("agent");
    std::fs::create_dir_all(&dir).unwrap();
    let url = |s: &str| Url::parse(s).unwrap();
    let take = |asked: &Mutex<Vec<String>>| std::mem::take(&mut *asked.lock().unwrap());
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let count = |file: &str| serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join(file)).unwrap()).unwrap()["count"].as_u64().unwrap();
    let goes_on = |doc: Doc| text(&doc).contains("the post goes on");
    let long = url("https://x.com/dev_ab/status/1");
    let info = agent.info().unwrap();
    assert!(info.has_x_key && info.x_todayds && info.has_search_key && info.search_todayds);

    // X: a long post is read whole with todayd's key and counted; a short one isn't counted.
    agent.online().doc(&url("https://x.com/examplefan/status/7"), "", "day.md").await.unwrap();
    assert!(!dir.join("x-reads.json").exists());
    assert!(!goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    assert_eq!(take(&asked).last().unwrap(), "/2/tweets/1?tweet.fields=note_tweet [Bearer todayds-x]");
    assert_eq!(count("x-reads.json"), 1);
    // The day's last read, then none: the API isn't asked again today, and the post is given by its beginning.
    std::fs::write(dir.join("x-reads.json"), json!({ "date": today, "count": x::READS_A_DAY - 1 }).to_string()).unwrap();
    assert!(!goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    assert!(goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    assert_eq!(take(&asked).iter().filter(|a| a.starts_with("/2/tweets/")).count(), 1);
    assert_eq!(count("x-reads.json"), u64::from(x::READS_A_DAY));
    // Yesterday's count is no count.
    std::fs::write(dir.join("x-reads.json"), json!({ "date": "2026-01-01", "count": x::READS_A_DAY }).to_string()).unwrap();
    assert!(!goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    assert_eq!(count("x-reads.json"), 1);
    // On my own key the day's limit isn't mine: read whole past it, and not counted.
    std::fs::write(dir.join("x-reads.json"), json!({ "date": today, "count": x::READS_A_DAY }).to_string()).unwrap();
    assert!(goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    let own = |provider: &str| Some([(provider.to_owned(), "own".to_owned())].into_iter().collect());
    agent.change(AgentChange { key_sources: own("x"), x_key: Some("my-x".into()), ..AgentChange::default() }).unwrap();
    take(&asked);
    assert!(!goes_on(agent.online().doc(&long, "", "day.md").await.unwrap()));
    assert_eq!(take(&asked).last().unwrap(), "/2/tweets/1?tweet.fields=note_tweet [Bearer my-x]");
    assert_eq!(count("x-reads.json"), u64::from(x::READS_A_DAY));

    // Searches: the same on Brave's key, 200 a day.
    agent.online().hits("naps", None).await.unwrap();
    assert_eq!(count("searches.json"), 1);
    std::fs::write(dir.join("searches.json"), json!({ "date": today, "count": web::SEARCHES_A_DAY - 1 }).to_string()).unwrap();
    take(&asked);
    agent.online().hits("naps", None).await.unwrap();
    let refused = agent.online().hits("naps", None).await.unwrap_err();
    assert_eq!(refused, web::NO_MORE_SEARCHES);
    assert!(refused.starts_with("Today's 200 web searches on todayd's credits are used"));
    assert_eq!(take(&asked).iter().filter(|a| a.starts_with("/res/v1/web/search")).count(), 1);
    assert_eq!(count("searches.json"), u64::from(web::SEARCHES_A_DAY));
    // My own Brave key: searched past it, not counted.
    agent.change(AgentChange { key_sources: own("brave"), search_key: Some("my-brave".into()), ..AgentChange::default() }).unwrap();
    agent.online().hits("naps", None).await.unwrap();
    assert_eq!(count("searches.json"), u64::from(web::SEARCHES_A_DAY));
}

/// The real X, when `TODAYD_LIVE_X` is set: a short post and a long one
/// (`TODAYD_LIVE_X_SHORT` and `TODAYD_LIVE_X_LONG`, their addresses)
/// from oEmbed; with `TODAYD_LIVE_X_KEY` too, the long one whole through
/// the API (one read, $0.005).
#[tokio::test]
async fn live_a_post_is_read_from_the_real_x() {
    if std::env::var("TODAYD_LIVE_X").is_err() {
        return;
    }
    let data = TempDir::new().unwrap();
    let agent = Arc::new(Agent::new(data.path(), "http://127.0.0.1:9"));
    let key = std::env::var("TODAYD_LIVE_X_KEY").ok();
    if let Some(key) = &key {
        agent.change(AgentChange { x_key: Some(key.clone()), ..AgentChange::default() }).unwrap();
    }
    // The two posts are named by the run: a short one, and one long enough to be cut.
    let post = |name: &str| Url::parse(&std::env::var(name).unwrap_or_else(|_| panic!("{name} names the post to read"))).unwrap();
    let short = agent.online().doc(&post("TODAYD_LIVE_X_SHORT"), "", "").await.unwrap();
    println!("{}\n", text(&short));
    assert!(text(&short).contains(" posted on X, ") && !text(&short).contains("the post goes on"));
    let long = agent.online().doc(&post("TODAYD_LIVE_X_LONG"), "", "").await.unwrap();
    println!("{}", text(&long));
    assert_eq!(text(&long).contains("the post goes on"), key.is_none());
}
