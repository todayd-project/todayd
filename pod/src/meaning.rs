//! Search by meaning on the pod (docs/epics/done/search-by-meaning.md): the
//! model that embeds, and the work that keeps each journal's vectors in
//! step with its days.
//!
//! The model runs beside the pod, as `llama-server` in a container of its
//! own, and is called through the OpenAI-style `/v1/embeddings` endpoint,
//! which most hosted APIs also take: another model, or a hosted one, is a
//! change of profile and address (the epic, "Swapping the model").

use std::{
    io,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use async_trait::async_trait;
use serde::Deserialize;
use todayd_core::search::meaning::{Profile, Vectors, Work};

use crate::{agent::Agent, server::PodJournal};

/// A model that turns texts into vectors.
#[async_trait]
pub trait Embedder: Send + Sync {
    /// The model it runs.
    fn profile(&self) -> &'static Profile;
    /// One vector per text, in order. The texts carry their prefix already.
    async fn embed(&self, texts: &[String]) -> io::Result<Vec<Vec<f32>>>;

    /// `query`'s vector, with the model's query prefix, as a unit vector.
    async fn embed_query(&self, query: &str) -> io::Result<Vec<f32>> {
        let mut v = self.embed(&[format!("{}{query}", self.profile().query_prefix)]).await?.pop().ok_or_else(|| io::Error::other("The model gave no vector"))?;
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            v.iter_mut().for_each(|x| *x /= norm);
        }
        Ok(v)
    }
}

/// A model behind an OpenAI-style `/v1/embeddings` endpoint.
pub struct Server {
    http: reqwest::Client,
    url: String,
    profile: &'static Profile,
    /// In a private pod's sandbox, the file touched before each call: the
    /// init runs the model only while it is wanted
    /// (docs/epics/private-pod-memory.md, PM-2; `TODAYD_EMBED_WAKE`).
    wake: Option<PathBuf>,
}

/// How long a call waits for a model that was asleep to answer `/health`:
/// a cold start is about a second (PM-1), more with its file read from disk.
const WAKE_WAIT: Duration = Duration::from_secs(20);

/// The words for a model that doesn't answer at all (PM-5).
pub const NOT_RUNNING: &str = "the model isn't running";

impl Server {
    /// The model `profile` served at `url` (its base, as `http://embed:8080`).
    pub fn new(url: &str, profile: &'static Profile) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(120)).build().expect("a plain client");
        Self { http, url: url.trim_end_matches('/').to_owned(), profile, wake: None }
    }

    /// The same, woken by touching `file` (a private pod's sandbox).
    pub fn waking(mut self, file: Option<PathBuf>) -> Self {
        self.wake = file;
        self
    }

    /// Says the model is wanted now. A failure only means it isn't woken.
    fn want(&self) {
        if let Some(file) = &self.wake {
            let touched = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(file).and_then(|f| f.set_modified(SystemTime::now()));
            if let Err(e) = touched {
                eprintln!("todayd: can't wake the model ({}): {e}", file.display());
            }
        }
    }

    /// Waits for the model to answer `/health` with a success (llama-server
    /// answers 503 while it loads), up to `WAKE_WAIT`.
    async fn until_up(&self) -> io::Result<()> {
        let began = Instant::now();
        while began.elapsed() < WAKE_WAIT {
            let health = self.http.get(format!("{}/health", self.url)).timeout(Duration::from_secs(2)).send().await;
            if health.is_ok_and(|h| h.status().is_success()) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(io::Error::new(io::ErrorKind::ConnectionRefused, NOT_RUNNING))
    }

    async fn send(&self, body: &serde_json::Value) -> reqwest::Result<reqwest::Response> {
        self.http.post(format!("{}/v1/embeddings", self.url)).header("content-type", "application/json").body(body.to_string()).send().await
    }
}

#[derive(Deserialize)]
struct Answer {
    data: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    index: usize,
    embedding: Vec<f32>,
}

#[async_trait]
impl Embedder for Server {
    fn profile(&self) -> &'static Profile {
        self.profile
    }

    async fn embed(&self, texts: &[String]) -> io::Result<Vec<Vec<f32>>> {
        let body = serde_json::json!({ "input": texts, "model": self.profile.id });
        self.want();
        let answer = match self.send(&body).await {
            // Asleep, or not up yet: woken above, it is waited for once.
            Err(e) if e.is_connect() && self.wake.is_some() => {
                self.until_up().await?;
                self.send(&body).await
            }
            answer => answer,
        };
        let refused = |e: reqwest::Error| if e.is_connect() { io::Error::new(io::ErrorKind::ConnectionRefused, NOT_RUNNING) } else { io::Error::other(e) };
        let mut answer = answer.map_err(refused)?;
        // Started but still loading its model: llama-server answers 503
        // until it is ready, as `/health` does. In a sandbox it starts at
        // boot (PM-17), so the first calls after a start meet it; waited
        // for once.
        if answer.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            self.until_up().await?;
            answer = self.send(&body).await.map_err(refused)?;
        }
        let status = answer.status();
        if !status.is_success() {
            let text = answer.text().await.unwrap_or_default();
            return Err(io::Error::other(format!("The model answered {status}: {}", text.chars().take(300).collect::<String>())));
        }
        let bytes = answer.bytes().await.map_err(io::Error::other)?;
        let mut items = serde_json::from_slice::<Answer>(&bytes).map_err(io::Error::other)?.data;
        if items.len() != texts.len() {
            return Err(io::Error::other(format!("The model gave {} vectors for {} texts", items.len(), texts.len())));
        }
        items.sort_by_key(|i| i.index);
        Ok(items.into_iter().map(|i| i.embedding).collect())
    }
}

/// How many texts go to the model in one request.
const BATCH: usize = 8;
/// How long a journal's changes must have stopped before it is embedded,
/// so typing isn't embedded keystroke by keystroke.
const QUIET: Duration = Duration::from_secs(20);
/// How often it looks anyway (a day file edited on the pod's disk by hand).
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long it waits after the model failed (not running yet, restarting).
const AFTER_FAILURE: Duration = Duration::from_secs(60);

/// Keeps the journal's vectors in step with its days while the pod runs:
/// at start, and a little after each change. Does nothing while the pod
/// has no model.
pub async fn keep_vectors(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    let mut failing = false;
    loop {
        let wait = match agent.embedder() {
            None => LOOK_EVERY,
            Some(embedder) => match catch_up(embedder.as_ref(), &journal).await {
                Ok(done) => {
                    if failing || done > 0 {
                        eprintln!("todayd: {} vectors up to date ({done} {} embedded)", journal.id(), if done == 1 { "day or note" } else { "days and notes" });
                    }
                    failing = false;
                    LOOK_EVERY
                }
                Err(e) => {
                    if !failing {
                        eprintln!("todayd: embedding {} failed, trying again every minute: {e}", journal.id());
                    }
                    failing = true;
                    AFTER_FAILURE
                }
            },
        };
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                // Until the changes stop for a while.
                loop {
                    tokio::select! {
                        changed = changes.changed() => if changed.is_err() { return },
                        () = tokio::time::sleep(QUIET) => break,
                    }
                }
            }
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Embeds every day that changed since its vectors were made, newest
/// first, and marks the vectors complete; then every note that changed.
/// Returns how many days and notes changed.
pub async fn catch_up(embedder: &dyn Embedder, journal: &PodJournal) -> io::Result<usize> {
    let vectors = journal.vectors(embedder.profile())?;
    let days = blocking(&vectors, |v| v.changed_days()).await?;
    for date in &days {
        let work = {
            let date = date.clone();
            blocking(&vectors, move |v| v.prepare_day(&date)).await?
        };
        embed(embedder, &vectors, work).await?;
    }
    if !days.is_empty() || !vectors.complete() {
        blocking(&vectors, |v| v.mark_complete()).await?;
    }
    let notes = blocking(&vectors, |v| v.changed_notes()).await?;
    for name in &notes {
        let work = {
            let name = name.clone();
            blocking(&vectors, move |v| v.prepare_note(&name)).await?
        };
        embed(embedder, &vectors, work).await?;
    }
    Ok(days.len() + notes.len())
}

/// Has the model embed what `work` lacks, and keeps it.
async fn embed(embedder: &dyn Embedder, vectors: &Arc<Vectors>, work: Work) -> io::Result<()> {
    let texts = work.missing(embedder.profile());
    let mut embedded = Vec::with_capacity(texts.len());
    for batch in texts.chunks(BATCH) {
        embedded.extend(embedder.embed(batch).await?);
    }
    blocking(vectors, move |v| v.finish(work, embedded)).await
}

/// Runs `f` on the vectors off the async threads: it reads and writes files.
async fn blocking<T: Send + 'static>(vectors: &Arc<Vectors>, f: impl FnOnce(&Vectors) -> todayd_core::journal::Result<T> + Send + 'static) -> io::Result<T> {
    let vectors = vectors.clone();
    tokio::task::spawn_blocking(move || f(&vectors)).await.map_err(io::Error::other)?.map_err(|e| io::Error::other(e.message))
}
