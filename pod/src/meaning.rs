//! Search by meaning on the pod (docs/epics/done/search-by-meaning.md): the
//! model that embeds, and the work that keeps each journal's vectors in
//! step with its days.
//!
//! The model runs beside the pod, as `llama-server` in a container of its
//! own, and is called through the OpenAI-style `/v1/embeddings` endpoint,
//! which most hosted APIs also take: another model, or a hosted one, is a
//! change of profile and address (the epic, "Swapping the model").

use std::{io, sync::Arc, time::Duration};

use todayd_core::search::embed;
/// The model and its client are the core's, shared with the app, which
/// runs the same model for a local journal.
pub use todayd_core::search::embed::{Embedder, NOT_RUNNING, Server};

use crate::{agent::Agent, server::PodJournal};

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
    embed::catch_up(embedder, &journal.vectors(embedder.profile())?).await
}
