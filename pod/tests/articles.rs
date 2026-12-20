//! Articles kept by the pod (docs/epics/reader.md): a link to an essay I
//! post on today is fetched from a fake site, read in a process of the
//! pod's own, and written into the journal with its pictures; a short page
//! isn't; a page I ask for is kept whatever its length; and nothing of my
//! day changes.

use std::{fs, sync::Arc, time::Duration};

use axum::{Router, http::Uri, response::IntoResponse};
use tempfile::TempDir;
use todayd_core::{articles, journal, settings, sync::client::Client};
use todayd_pod::{devices, journals, server};

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, router).into_future());
    address
}

const PARAGRAPH: &str = "For most of the year, getting better bread needed keeping better flour, and the two rose together across every field that people cared to measure with any care at all.";

/// A PNG of `side` pixels each way: its header is all the pod reads.
fn png(side: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    bytes.extend(side.to_be_bytes());
    bytes.extend(side.to_be_bytes());
    bytes.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    bytes
}

/// A site: an essay with a chart and a tiny icon, a short page, a page
/// that breaks the reader, and a redirect to the essay.
async fn site() -> String {
    serve(Router::new().fallback(|uri: Uri| async move {
        let html = |body: String| axum::response::Html(body).into_response();
        let essay: String = (0..26).map(|i| format!("<p>{PARAGRAPH} ({i})</p>")).collect();
        match uri.path() {
            "/p/an-essay" => html(format!(
                r#"<html><head><title>An Essay on Answers | Example Review</title><meta property="og:site_name" content="Example Review"><meta property="og:type" content="article"><meta name="author" content="A. Writer"><meta property="article:published_time" content="2026-12-04T11:02:13+00:00"></head><body><nav><a href="/">Home</a></nav><article><h1>An Essay on Answers</h1>{essay}<figure><img src="/img/chart.png" alt="Unanimous votes by decade"><figcaption>Votes by decade</figcaption></figure><p><img src="/img/dot.png" alt="a small mark of the site"></p><p>{PARAGRAPH} <script>alert(1)</script></p></article><footer>© Example</footer></body></html>"#
            )),
            // A report whose charts a script draws: a title and an empty box each, and one picture that is gone.
            "/p/report" => html(format!(
                r#"<html><head><title>The State of Things</title></head><body><article><h1>The State of Things</h1>{essay}{}<p><img src="/img/gone.png" alt="a chart that was moved away"></p></article></body></html>"#,
                (1..=5).map(|i| format!(r#"<figure id="fig-{i}"><span>FIG. {i}</span><h3>Chart {i}</h3><div class="pending"></div></figure>"#)).collect::<String>()
            )),
            "/p/short" => html("<html><head><title>A note</title></head><body><p>Two lines.</p><p>No more.</p></body></html>".to_owned()),
            "/p/medium" => html(format!("<html><head><title>A middling page</title></head><body><article>{}</article></body></html>", (0..3).map(|i| format!("<p>{PARAGRAPH} ({i})</p>")).collect::<String>())),
            "/s/abc" => axum::response::Redirect::temporary("/p/an-essay?utm_source=share").into_response(),
            "/img/chart.png" => ([(axum::http::header::CONTENT_TYPE, "image/png")], png(800)).into_response(),
            "/img/dot.png" => ([(axum::http::header::CONTENT_TYPE, "image/png")], png(24)).into_response(),
            "/file.json" => ([(axum::http::header::CONTENT_TYPE, "application/json")], "{}").into_response(),
            _ => axum::http::StatusCode::NOT_FOUND.into_response(),
        }
    }))
    .await
}

struct Kept {
    pod: Arc<server::Pod>,
    folder: std::path::PathBuf,
    day: std::path::PathBuf,
    today: String,
    client: Client,
    site: String,
    _dirs: (TempDir, TempDir),
}

async fn pod() -> Kept {
    let site = site().await;
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let entry = journals::add(journals.path(), data.path(), None, "Journal").unwrap();
    let folder = journals.path().join(&entry.folder);
    let pod = Arc::new(server::Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap().with_fake_web("http://127.0.0.1:9").with_pdf_reader(std::path::Path::new(env!("CARGO_BIN_EXE_todayd-pod"))));
    pod.run_in_background(server::Background { watch: true, thin: false, storage: None, agent: true, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
    let today = journal::today(settings::read(&folder).day_start);
    let day = folder.join(format!("{today}.md"));
    let client = Client::new(&serve(server::router(pod.clone())).await, &devices::add(data.path(), "desk").unwrap()).unwrap().for_journal(&entry.id);
    Kept { pod, folder, day, today, client, site, _dirs: (journals, data) }
}

/// Waits until `done`, at most 20 s.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never: {what}");
}

fn articles_in(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder.join(articles::FOLDER)).map(|d| d.flatten().filter_map(|f| f.file_name().into_string().ok()).collect()).unwrap_or_default();
    names.sort();
    names
}

#[tokio::test]
async fn an_essay_i_share_is_kept_with_its_pictures_and_a_short_page_is_not() {
    let k = pod().await;
    // A share: marked sent, so looked at at once. A short page beside it,
    // and an address never read here.
    let mine = format!("<!-- entry 09:00 sent -->\n{site}/p/an-essay\n<!-- entry 09:01 sent -->\n{site}/p/short and https://x.com/a/status/1\n", site = k.site);
    fs::write(&k.day, &mine).unwrap();
    until("the essay kept", || articles_in(&k.folder) == ["An Essay on Answers.md"]).await;
    let text = fs::read_to_string(k.folder.join("articles/An Essay on Answers.md")).unwrap();
    let meta = articles::meta(&text);
    assert_eq!(meta.url, format!("{}/p/an-essay", k.site));
    assert_eq!((meta.title.as_str(), meta.site.as_str(), meta.author.as_str()), ("An Essay on Answers", "Example Review", "A. Writer"));
    assert_eq!((meta.published.as_deref(), meta.kept.as_deref(), meta.read.as_deref()), (Some("2026-12-04"), Some(k.today.as_str()), None));
    assert_eq!(meta.from, Some(format!("{}.md#09:00", k.today)));
    assert!(meta.words > 750 && meta.minutes() == 4, "{meta:?}");
    let body = articles::body(&text);
    assert!(body.starts_with(PARAGRAPH), "{body}");
    // The chart is in the journal and linked from there; the icon is gone;
    // nothing is left at a web address, and no script came along.
    let chart = format!("![Unanimous votes by decade](../attachments/{}/chart.png) <!-- shown -->", k.today);
    assert!(body.contains(&chart), "{body}");
    assert!(k.folder.join(format!("attachments/{}/chart.png", k.today)).is_file());
    assert!(!body.contains("dot.png") && !body.contains("](http") && !body.contains("alert"), "{body}");
    assert!(!k.folder.join(format!("attachments/{}/dot.png", k.today)).exists());
    // The short page was looked at and left: once, not at every look.
    until("the short page looked at", || fs::read_to_string(k.pod.journals()[0].data_dir().join("articles-looked.json")).is_ok_and(|s| s.contains("/p/short"))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(articles_in(&k.folder), ["An Essay on Answers.md"]);
    // My day is as I wrote it.
    assert_eq!(fs::read_to_string(&k.day).unwrap(), mine);
    // The same page by another address of it has the copy already.
    assert_eq!(journal::Journal::open(&k.folder).unwrap().article_for(&format!("{}/p/an-essay/?utm_source=x#top", k.site)).as_deref(), Some("An Essay on Answers"));
}

#[tokio::test]
async fn a_page_i_ask_for_is_kept_whatever_its_length_and_once() {
    let k = pod().await;
    // Too short for a link of mine to be kept by itself; asked for, it is.
    let kept = k.client.keep_article(&format!("{}/p/medium", k.site)).await.unwrap();
    assert_eq!(kept.name.as_deref(), Some("A middling page"), "{kept:?}");
    assert!(k.folder.join("articles/A middling page.md").is_file());
    // Asked again, and by a short address that leads to it: the same copy.
    assert_eq!(k.client.keep_article(&format!("{}/p/medium?utm_medium=a", k.site)).await.unwrap().name.as_deref(), Some("A middling page"));
    let essay = k.client.keep_article(&format!("{}/s/abc", k.site)).await.unwrap();
    assert_eq!(essay.name.as_deref(), Some("An Essay on Answers"));
    assert_eq!(k.client.keep_article(&format!("{}/p/an-essay", k.site)).await.unwrap().name.as_deref(), Some("An Essay on Answers"));
    assert_eq!(articles_in(&k.folder), ["A middling page.md", "An Essay on Answers.md"]);
    // The short address that led to the essay is one of its addresses: a link written with it opens the copy.
    let journal = journal::Journal::open(&k.folder).unwrap();
    assert_eq!(journal.article_for(&format!("{}/s/abc", k.site)).as_deref(), Some("An Essay on Answers"));
    assert_eq!(articles::meta(&fs::read_to_string(k.folder.join("articles/An Essay on Answers.md")).unwrap()).also, [format!("{}/s/abc", k.site)]);
    // No text, no page, not a page: each said in words, nothing kept.
    for (path, word) in [("/p/short", "no text"), ("/p/none", "404"), ("/file.json", "isn't a web page")] {
        let refused = k.client.keep_article(&format!("{}{path}", k.site)).await.unwrap();
        assert!(refused.name.is_none() && refused.why.as_deref().is_some_and(|why| why.contains(word)), "{path}: {refused:?}");
    }
    assert_eq!(k.client.keep_article("notes/A.md").await.unwrap().name, None);
    assert_eq!(articles_in(&k.folder).len(), 2);
}

#[tokio::test]
async fn a_page_whose_charts_cant_be_kept_is_kept_as_the_webs_to_read() {
    let k = pod().await;
    let kept = k.client.keep_article(&format!("{}/p/report", k.site)).await.unwrap();
    assert_eq!(kept.name.as_deref(), Some("The State of Things"), "{kept:?}");
    let text = fs::read_to_string(k.folder.join("articles/The State of Things.md")).unwrap();
    let meta = articles::meta(&text);
    // Five charts the page draws itself and a picture that couldn't be fetched; its text is kept all the same.
    assert_eq!((meta.lost, meta.web), (6, true), "{text}");
    assert!(articles::body(&text).starts_with(PARAGRAPH) && text.contains("open: web"), "{text}");
    assert_eq!(journal::Journal::open(&k.folder).unwrap().web_articles(), ["The State of Things"]);
    // The essay keeps its chart, and loses an icon, which is nothing lost: it opens here.
    k.client.keep_article(&format!("{}/p/an-essay", k.site)).await.unwrap();
    let essay = articles::meta(&fs::read_to_string(k.folder.join("articles/An Essay on Answers.md")).unwrap());
    assert_eq!((essay.lost, essay.web), (0, false));
}
