//! Search by meaning on the pod (docs/epics/done/search-by-meaning.md, build
//! step 2): the vectors kept in step with the days, through a fake model.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use tempfile::TempDir;
use todayd_core::search::meaning::{DEFAULT_MODEL, Profile, profile};
use todayd_pod::{
    journals,
    meaning::{self, Embedder},
    server,
};

/// A fake model: texts sharing words get alike vectors. Counts what it
/// embeds, and fails while `down`.
struct Fake {
    profile: &'static Profile,
    embedded: AtomicUsize,
    down: std::sync::atomic::AtomicBool,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self { profile: profile(DEFAULT_MODEL).unwrap(), embedded: AtomicUsize::new(0), down: Default::default() })
    }
}

/// Words the fake model takes as the same meaning, as a real one would.
const SAME: &[(&str, &str)] = &[("veterinarian", "vet"), ("dog", "otis"), ("강아지", "otis"), ("병원", "vet")];

fn words_vector(text: &str, dims: usize) -> Vec<f32> {
    let mut v = vec![0f32; dims];
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1) {
        let word = word.to_lowercase();
        let word = SAME.iter().find(|(w, _)| *w == word).map_or(word.as_str(), |(_, same)| same);
        let h = word.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
        v[(h % dims as u64) as usize] += 1.0;
    }
    v
}

#[async_trait]
impl Embedder for Fake {
    fn profile(&self) -> &'static Profile {
        self.profile
    }

    async fn embed(&self, texts: &[String]) -> io::Result<Vec<Vec<f32>>> {
        if self.down.load(Ordering::SeqCst) {
            return Err(io::Error::other("connection refused"));
        }
        self.embedded.fetch_add(texts.len(), Ordering::SeqCst);
        // The prefixes are the same in every text: they would only dilute.
        let bare = |t: &str| t.strip_prefix(self.profile.document_prefix).or_else(|| t.strip_prefix(self.profile.query_prefix)).unwrap_or(t).to_owned();
        Ok(texts.iter().map(|t| words_vector(&bare(t), self.profile.dims)).collect())
    }
}

const DAY: &str = "\
<!-- entry 08:00 -->
otis stayed at the vet again
<!-- reply 08:02 by a1 \"Iris\" -->
I hope Otis feels better soon
<!-- entry 09:00 -->
coffee and code in the morning
";

fn pod_with_journal(embedder: Arc<Fake>) -> (TempDir, TempDir, Arc<server::Pod>, String) {
    let (journals_dir, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let entry = journals::add(journals_dir.path(), data.path(), None, "Journal").unwrap();
    std::fs::write(journals_dir.path().join(&entry.folder).join("2026-11-03.md"), DAY).unwrap();
    let pod = Arc::new(server::Pod::new(journals_dir.path().to_owned(), data.path().to_owned()).unwrap().with_embedder(embedder));
    (journals_dir, data, pod, entry.id)
}

#[tokio::test]
async fn a_journals_days_are_embedded_once_and_found_by_meaning() {
    let fake = Fake::new();
    let (_j, data, pod, id) = pod_with_journal(fake.clone());
    let journal = pod.journal(&id).unwrap();
    assert_eq!(meaning::catch_up(fake.as_ref(), &journal).await.unwrap(), 1);
    // My two entries; not the agent's reply.
    assert_eq!(fake.embedded.load(Ordering::SeqCst), 2);
    let vectors = journal.vectors(fake.profile).unwrap();
    assert!(vectors.complete());
    let query = fake.embed_query("otis vet").await.unwrap();
    let hits = vectors.search(&query, "2026-11-06", None, 10).unwrap();
    assert_eq!(hits.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(), ["08:00"]);
    // Kept in the pod's data, not in the journal.
    assert!(data.path().join("journals").join(&id).join("vectors").is_dir());

    // Nothing changed: nothing embedded again (the query was one more).
    assert_eq!(meaning::catch_up(fake.as_ref(), &journal).await.unwrap(), 0);
    assert_eq!(fake.embedded.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_model_that_is_down_leaves_the_vectors_incomplete_until_it_is_back() {
    let fake = Fake::new();
    fake.down.store(true, Ordering::SeqCst);
    let (_j, _d, pod, id) = pod_with_journal(fake.clone());
    let journal = pod.journal(&id).unwrap();
    assert!(meaning::catch_up(fake.as_ref(), &journal).await.is_err());
    assert!(!journal.vectors(fake.profile).unwrap().complete());
    fake.down.store(false, Ordering::SeqCst);
    assert_eq!(meaning::catch_up(fake.as_ref(), &journal).await.unwrap(), 1);
    assert!(journal.vectors(fake.profile).unwrap().complete());
}

#[tokio::test]
async fn the_pod_embeds_its_journals_in_the_background() {
    let fake = Fake::new();
    let (_j, _d, pod, id) = pod_with_journal(fake.clone());
    pod.run_in_background(server::Background { watch: false, thin: false, storage: None, agent: false, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
    let journal = pod.journal(&id).unwrap();
    for _ in 0..100 {
        if journal.vectors(fake.profile).unwrap().complete() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(journal.vectors(fake.profile).unwrap().counts(), (1, 2));
}

/// `llama-server`'s answer, as the real one gives it (build step 1).
#[tokio::test]
async fn the_server_backend_speaks_the_openai_embeddings_endpoint() {
    use axum::{Json, routing::post};
    let app = axum::Router::new().route(
        "/v1/embeddings",
        post(|Json(body): Json<serde_json::Value>| async move {
            let inputs = body["input"].as_array().unwrap().clone();
            let data: Vec<_> = inputs
                .iter()
                .enumerate()
                .rev()
                .map(|(i, t)| serde_json::json!({ "index": i, "object": "embedding", "embedding": words_vector(t.as_str().unwrap(), 768) }))
                .collect();
            Json(serde_json::json!({ "model": body["model"], "object": "list", "data": data }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let server = meaning::Server::new(&url, profile(DEFAULT_MODEL).unwrap());
    let got = server.embed(&["otis".into(), "coffee".into()]).await.unwrap();
    assert_eq!(got, [words_vector("otis", 768), words_vector("coffee", 768)], "in the order asked, whatever order they came in");
    let query = server.embed_query("otis").await.unwrap();
    assert!((query.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-4);
}

/// A model that has started but is still loading answers 503, as
/// llama-server does, to `/health` and to embeddings: the first call after
/// a sandbox's boot (the service starts with it, PM-17) waits for it
/// rather than failing.
#[tokio::test]
async fn a_model_still_loading_is_waited_for() {
    use axum::{Json, http::StatusCode, response::IntoResponse, routing::{get, post}};
    let loading = Arc::new(AtomicUsize::new(3));
    let busy = || (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({ "error": { "message": "Loading model", "code": 503 } })));
    let app = axum::Router::new()
        .route(
            "/health",
            get({
                let loading = loading.clone();
                move || async move {
                    // Ready after a few looks.
                    if loading.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() { busy().into_response() } else { StatusCode::OK.into_response() }
                }
            }),
        )
        .route(
            "/v1/embeddings",
            post({
                let loading = loading.clone();
                move |Json(body): Json<serde_json::Value>| async move {
                    if loading.load(Ordering::SeqCst) > 0 {
                        return busy().into_response();
                    }
                    let data: Vec<_> = body["input"].as_array().unwrap().iter().enumerate().map(|(i, t)| serde_json::json!({ "index": i, "embedding": words_vector(t.as_str().unwrap(), 768) })).collect();
                    Json(serde_json::json!({ "data": data })).into_response()
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let server = meaning::Server::new(&url, profile(DEFAULT_MODEL).unwrap());
    let got = server.embed(&["otis".into()]).await.unwrap();
    assert_eq!(got, [words_vector("otis", 768)]);
    assert_eq!(loading.load(Ordering::SeqCst), 0);
}

/// The agent's `search_journal` (build step 3): an entry found by its
/// words, and one with none of them found by meaning, marked related;
/// without a model, words only.
#[tokio::test(flavor = "multi_thread")]
async fn the_agents_search_finds_by_words_and_by_meaning() {
    use todayd_pod::agent::{skills, tools::Scope};
    let fake = Fake::new();
    let (_j, _d, pod, id) = pod_with_journal(fake.clone());
    let journal = pod.journal(&id).unwrap();
    meaning::catch_up(fake.as_ref(), &journal).await.unwrap();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
    let search = |words: &'static str| {
        let scope = Scope::new(journal.clone(), today, vec![skills::find("search-notes").unwrap()], None);
        async move {
            let call = scope.check("search_journal", &serde_json::json!({ "words": words })).unwrap();
            scope.run(call).await
        }
    };
    // By its words, and by meaning too: not marked related.
    let (found, error) = search("vet").await;
    assert!(!error && found.contains("what=\"entry at 08:00\"") && !found.contains("related"), "{found}");
    // None of its words, in English or Korean: found by meaning, related,
    // whole with its thread, as a word result is.
    for words in ["dog veterinarian", "강아지 병원"] {
        let (found, _) = search(words).await;
        assert!(found.contains("what=\"entry at 08:00, related: found by meaning, with none of the words\""), "{words}: {found}");
        assert!(found.contains("I hope Otis feels better") && !found.contains("coffee"), "{words}: {found}");
    }
    // Nothing alike: nothing.
    let (found, _) = search("kimchi stew").await;
    assert_eq!(found, "Nothing found.");
    // The model down: words only, no error.
    fake.down.store(true, std::sync::atomic::Ordering::SeqCst);
    let (found, error) = search("dog veterinarian").await;
    assert!(!error && found == "Nothing found.", "{found}");
    let (found, _) = search("vet").await;
    assert!(found.contains("entry at 08:00"), "{found}");
}

/// A device's copy of the vectors (build step 4), over HTTP from a real
/// pod: fetched, only what changed fetched again, a day gone dropped, and
/// a query embedded by the pod and searched on the device.
#[tokio::test]
async fn a_device_copies_the_vectors_and_searches_them_with_the_pods_query() {
    use todayd_core::{search::meaning::mirror, sync::client::Client};
    let fake = Fake::new();
    let (journals_dir, data, pod, id) = pod_with_journal(fake.clone());
    let journal = pod.journal(&id).unwrap();
    let folder = journal.journal.root().to_owned();
    std::fs::write(folder.join("2026-11-02.md"), "<!-- entry 07:00 -->\ncoffee before the subway\n").unwrap();
    meaning::catch_up(fake.as_ref(), &journal).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod.clone())).into_future());
    let token = todayd_pod::devices::add(data.path(), "desk").unwrap();
    let client = Client::new(&address, &token).unwrap().for_journal(&id);

    let (device_journal, cache) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let vectors = mirror(&client, cache.path(), device_journal.path()).await.unwrap().unwrap();
    assert!(vectors.complete());
    assert_eq!(vectors.counts(), (2, 3));
    let query = client.embed_query("dog veterinarian", Duration::from_secs(5)).await.unwrap();
    assert_eq!(query.model, DEFAULT_MODEL);
    let hits = vectors.search(&query.vector, "2026-11-06", None, 10).unwrap();
    assert_eq!(hits.iter().map(|h| (h.date.as_str(), h.label.as_str())).collect::<Vec<_>>(), [("2026-11-03", "08:00")]);

    // One day changes on the pod, another goes.
    std::thread::sleep(Duration::from_millis(5));
    std::fs::write(folder.join("2026-11-03.md"), format!("{DAY}<!-- entry 10:00 -->\na walk with the dog\n")).unwrap();
    std::fs::remove_file(folder.join("2026-11-02.md")).unwrap();
    meaning::catch_up(fake.as_ref(), &journal).await.unwrap();
    let before = vectors.tags();
    let vectors = mirror(&client, cache.path(), device_journal.path()).await.unwrap().unwrap();
    assert_eq!(vectors.counts(), (1, 3));
    assert_ne!(vectors.tags()["2026-11-03"], before["2026-11-03"]);
    assert!(!cache.path().join("embeddinggemma-300m_1/2026-11-02.vec").exists());
    drop(journals_dir);
}

const PET_CARE: &str = "---\ndescription: Looking after our pets\nstatus: active\n---\n\n## Health\n\nOtis's vet visits.\n\n## Food\n\nKibble twice a day.\n";

/// Notes by meaning (TOP-7): the pod embeds a note's sections, answers a
/// device's query with the nearest, and the agent's search finds them,
/// marked related when they have none of the words.
#[tokio::test(flavor = "multi_thread")]
async fn notes_are_found_by_meaning_on_devices_and_by_the_agent() {
    use todayd_core::sync::client::Client;
    use todayd_pod::agent::{skills, tools::Scope};
    let fake = Fake::new();
    let (_j, data, pod, id) = pod_with_journal(fake.clone());
    let journal = pod.journal(&id).unwrap();
    let folder = journal.journal.root().to_owned();
    std::fs::create_dir(folder.join("notes")).unwrap();
    std::fs::write(folder.join("notes/Pet care.md"), PET_CARE).unwrap();
    // The day and the note.
    assert_eq!(meaning::catch_up(fake.as_ref(), &journal).await.unwrap(), 2);
    assert_eq!(meaning::catch_up(fake.as_ref(), &journal).await.unwrap(), 0);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod.clone())).into_future());
    let token = todayd_pod::devices::add(data.path(), "desk").unwrap();
    let client = Client::new(&address, &token).unwrap().for_journal(&id);
    let query = client.embed_query("dog veterinarian", Duration::from_secs(5)).await.unwrap();
    let notes: Vec<(&str, usize, &str)> = query.notes.iter().map(|t| (t.note.as_str(), t.line, t.heading.as_str())).collect();
    assert_eq!(notes, [("Pet care", 1, "Health")]);

    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
    let scope = Scope::new(journal.clone(), today, vec![skills::find("search-notes").unwrap()], None);
    let call = scope.check("search_journal", &serde_json::json!({ "words": "dog veterinarian" })).unwrap();
    let (found, error) = scope.run(call).await;
    assert!(!error && found.contains("<note name=\"Pet care\" what=\"section Health, related: found by meaning, with none of the words\">"), "{found}");
    assert!(found.contains("Otis's vet visits.") && !found.contains("Kibble"), "{found}");
}

/// A pod without a model says so, and the device searches by words only.
#[tokio::test]
async fn a_pod_without_a_model_gives_no_vectors() {
    use todayd_core::{search::meaning::mirror, sync::client::Client};
    let (journals_dir, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let entry = journals::add(journals_dir.path(), data.path(), None, "Journal").unwrap();
    let pod = Arc::new(server::Pod::new(journals_dir.path().to_owned(), data.path().to_owned()).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod)).into_future());
    let token = todayd_pod::devices::add(data.path(), "desk").unwrap();
    let client = Client::new(&address, &token).unwrap().for_journal(&entry.id);
    let (device_journal, cache) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    assert!(mirror(&client, cache.path(), device_journal.path()).await.unwrap().is_none());
    assert!(client.embed_query("otis", Duration::from_secs(5)).await.is_err());
}
