//! Notes shared by a link (docs/epics/share-note.md, SHARE-3 and SHARE-4):
//! the pod's list of what a journal shares, and the page of each written
//! at the control plane, which the web reads it from.
//!
//! A share is made at the control plane by an ask a device signs; the
//! device hands it here (`share`), and the pod keeps it in `FILE` in the
//! journal's pod data: the note, the share's id, the token its page is
//! written with, its link and its description. That file is the pod's own
//! and is what is shared: nothing in the journal's files starts a share.
//! The journal's `share::SHARED_PATH` is written from it, names only, for
//! the app's list and the MCP server.
//!
//! The page follows the note (`follow`): a shared note whose file changed
//! and has been quiet for `At::quiet` is rendered again
//! (`todayd_core::share::page`) and sent, with the pictures the control
//! plane doesn't have yet. A note that is gone stops its share. A
//! description changed, and a share just made, are sent at once: those are
//! presses of mine.
//!
//! The control plane is the one the image names (`TODAYD_CONTROL`), never
//! one a device gave; a pod without one shares nothing.

use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use todayd_core::{
    journal::atomic_write,
    notes, share,
    sync::api::{ShareAsk, ShareList, ShareState, Shared, SharedNote},
};

use crate::{
    server::{PodJournal, blocking},
    store::{Expect, Put},
};

/// The shares of a journal, in its folder of the pod's data.
pub const FILE: &str = "shares.json";

/// Who writes `share::SHARED_PATH`, in the history.
const WRITER: &str = "shares";

/// Where shares are written, and how the page follows the note.
#[derive(Debug, Clone)]
pub struct At {
    /// The control plane, without a slash at its end.
    pub control: String,
    /// How long a shared note is left alone after a change before its page
    /// is written again.
    pub quiet: Duration,
    /// How often the shared notes are looked at.
    pub every: Duration,
}

impl At {
    pub fn new(control: &str) -> Self {
        Self { control: control.trim_end_matches('/').to_owned(), quiet: Duration::from_secs(60), every: Duration::from_secs(15) }
    }
}

/// A pod's `At`, set once it is known (`Pod::with_shares`).
pub type Offered = Arc<OnceLock<At>>;

/// One share, as kept.
#[derive(Clone, Serialize, Deserialize)]
pub struct Row {
    pub note: String,
    pub id: String,
    pub token: String,
    pub link: String,
    #[serde(default)]
    pub description: String,
    pub made: u64,
    /// The hash of the page last written (`share::Page::hash`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<u64>,
    /// Why the page as the note is now couldn't be written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

impl Row {
    fn shared(&self) -> Shared {
        Shared { link: self.link.clone(), description: self.description.clone(), published_at: self.published_at, failed: self.failed.clone() }
    }
}

/// What a write of the agent's into a shared note's page is refused with
/// (`Store::put`): the words reach the model as its tool's answer, and me
/// where the press was mine.
pub const WAITS_FOR_ME: &str = "This note is shared on the web, so nothing but my own edits changes what its page shows: draft the change as suggestions for me to approve (edit_note), or ask me to stop sharing the note first";

/// What the agent is told of a shared note with no document yet: a
/// suggestion is a change to text that is there, so there is none to make.
pub const EMPTY_IS_MINE: &str = "This note is shared on the web and has no document yet: its first text is mine to write, as a suggestion is a change to text that is there. Tell me what you would write, or ask me to stop sharing the note first";

/// One change at a time to a journal's list.
static CHANGING: Mutex<()> = Mutex::new(());

/// The journal's shares; none when it has no file, or one that isn't it.
pub fn read(dir: &Path) -> Vec<Row> {
    std::fs::read(dir.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The list with `change` made to it, written; what `change` answered.
fn change<T>(dir: &Path, change: impl FnOnce(&mut Vec<Row>) -> T) -> io::Result<T> {
    let _guard = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows = read(dir);
    let out = change(&mut rows);
    std::fs::create_dir_all(dir)?;
    atomic_write(&dir.join(FILE), &serde_json::to_vec_pretty(&rows).map_err(io::Error::other)?)?;
    Ok(out)
}

/// Whether the journal with pod data in `dir` shares note `name`: what the
/// agent's tools ask before they write a note's document.
pub fn is_shared(dir: &Path, name: &str) -> bool {
    read(dir).iter().any(|row| row.note == name)
}

/// The journal's `share::SHARED_PATH` written from the pod's list; not
/// made for a journal that never shared a note.
fn say_shared(journal: &PodJournal) -> io::Result<()> {
    let names: Vec<String> = read(journal.data_dir()).into_iter().map(|row| row.note).collect();
    let bytes = share::shared_file(&names);
    loop {
        let expect = match journal.store.read(share::SHARED_PATH)? {
            Some((now, _)) if now == bytes => return Ok(()),
            Some((_, rev)) => Expect::Rev(rev),
            None if names.is_empty() => return Ok(()),
            None => Expect::New,
        };
        match journal.store.put(share::SHARED_PATH, &bytes, expect, None, WRITER)? {
            Put::Moved(_) => continue,
            _ => return Ok(()),
        }
    }
}

/// What the control plane said to one of the pod's asks.
enum Said {
    Done(Vec<u8>),
    /// No such share there: it was stopped or taken down.
    Gone,
}

async fn ask(request: reqwest::RequestBuilder, token: &str) -> Result<Said, String> {
    let answer = request.bearer_auth(token).send().await.map_err(|e| format!("the service didn't answer: {}", if e.is_timeout() { "it took too long".to_owned() } else { e.without_url().to_string() }))?;
    let status = answer.status();
    let body = answer.bytes().await.map_err(|_| "the service's answer was cut off".to_owned())?;
    if status.is_success() {
        return Ok(Said::Done(body.to_vec()));
    }
    if status == StatusCode::NOT_FOUND {
        return Ok(Said::Gone);
    }
    let said: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    Err(said["message"].as_str().map(str::to_owned).unwrap_or_else(|| format!("the service answered {status}")))
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())
}

/// What a look at one share came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    /// The page there is the note as it is.
    Same,
    Written,
    /// The share is over: its note is gone, or the control plane has no
    /// such share any more. Its row is removed.
    Gone,
}

/// Row `id` forgotten, and the journal told.
fn forget(journal: &PodJournal, id: &str) -> io::Result<()> {
    change(journal.data_dir(), |rows| rows.retain(|row| row.id != id))?;
    say_shared(journal)
}

/// The page of `row` written at the control plane if it isn't the note as
/// it is now; the row brought up to date.
pub async fn publish(journal: &Arc<PodJournal>, at: &At, row: &Row) -> Result<Sent, String> {
    let said = |e: io::Error| e.to_string();
    let http = http()?;
    let base = format!("{}/share/{}", at.control, row.id);
    let (j, name, description, id) = (journal.clone(), row.note.clone(), row.description.clone(), row.id.clone());
    // No pod's address goes on a page: every name beside the control plane's, but where shared notes are read.
    let private = share::Private::of(&at.control, &row.link);
    let rendered = blocking(move || {
        let Some((bytes, _)) = j.store.read(&notes::path(&name))? else { return Ok(None) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut load = |path: &str| j.store.read(path).ok().flatten().map(|(bytes, _)| bytes);
        Ok(Some(share::page_with(&name, &text, &description, &id, &private, &mut load)))
    })
    .await
    .map_err(said)?;
    let Some(rendered) = rendered else {
        // The note is gone: so is its page.
        ask(http.delete(&base), &row.token).await?;
        blocking({
            let (j, id) = (journal.clone(), row.id.clone());
            move || forget(&j, &id)
        })
        .await
        .map_err(said)?;
        return Ok(Sent::Gone);
    };
    let page = rendered.map_err(|refused| refused.to_string())?;
    let hash = page.hash();
    if row.published.as_deref() == Some(hash.as_str()) {
        return Ok(Sent::Same);
    }
    let has = match ask(http.get(format!("{base}/has")), &row.token).await? {
        Said::Done(body) => serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default(),
        Said::Gone => {
            blocking({
                let (j, id) = (journal.clone(), row.id.clone());
                move || forget(&j, &id)
            })
            .await
            .map_err(said)?;
            return Ok(Sent::Gone);
        }
    };
    let there: Vec<&str> = has["images"].as_array().map(|names| names.iter().filter_map(|n| n.as_str()).collect()).unwrap_or_default();
    for image in page.images.iter().filter(|image| !there.contains(&image.name.as_str())) {
        if let Said::Gone = ask(http.put(format!("{base}/i/{}", image.name)).body(image.bytes.clone()), &row.token).await? {
            return Err("the share went while its pictures were sent".into());
        }
    }
    let body = serde_json::json!({ "html": page.html, "images": page.images.iter().map(|i| &i.name).collect::<Vec<_>>() });
    if let Said::Gone = ask(http.put(format!("{base}/page")).header("content-type", "application/json").body(body.to_string()), &row.token).await? {
        return Err("the share went while its page was sent".into());
    }
    let now = journal.store.clock();
    blocking({
        let (j, id) = (journal.clone(), row.id.clone());
        move || {
            change(j.data_dir(), |rows| {
                if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
                    row.published = Some(hash);
                    row.published_at = Some(now);
                    row.failed = None;
                }
            })
        }
    })
    .await
    .map_err(said)?;
    Ok(Sent::Written)
}

/// `why` kept on row `id`, for the app to show.
fn failed(journal: &PodJournal, id: &str, why: &str) {
    let _ = change(journal.data_dir(), |rows| {
        if let Some(row) = rows.iter_mut().find(|row| row.id == id) {
            row.failed = Some(why.to_owned());
        }
    });
}

/// Keeps each shared note's page up with the note, for as long as the
/// journal is open.
pub async fn follow(journal: Arc<PodJournal>, offered: Offered) {
    // Each share's note as last seen (its rev; none: gone) and since when;
    // and the rev whose page is written.
    let mut seen: HashMap<String, (Option<u64>, Instant)> = HashMap::new();
    let mut sent: HashMap<String, Option<u64>> = HashMap::new();
    loop {
        tokio::time::sleep(offered.get().map_or(Duration::from_secs(15), |at| at.every)).await;
        let Some(at) = offered.get() else { continue };
        let rows = read(journal.data_dir());
        seen.retain(|id, _| rows.iter().any(|row| &row.id == id));
        sent.retain(|id, _| rows.iter().any(|row| &row.id == id));
        for row in rows {
            let (j, path) = (journal.clone(), notes::path(&row.note));
            let Ok(rev) = blocking(move || Ok(j.store.read(&path)?.map(|(_, rev)| rev))).await else { continue };
            let now = Instant::now();
            let since = match seen.get(&row.id) {
                Some((was, since)) if *was == rev => *since,
                _ => {
                    seen.insert(row.id.clone(), (rev, now));
                    now
                }
            };
            if sent.get(&row.id) == Some(&rev) {
                continue;
            }
            // A note that is gone stops at once; one that changed, once quiet.
            if rev.is_some() && since.elapsed() < at.quiet {
                continue;
            }
            match publish(&journal, at, &row).await {
                Ok(_) => {
                    sent.insert(row.id.clone(), rev);
                }
                Err(why) => {
                    eprintln!("A shared note of {} wasn't published: {why}", journal.entry.folder);
                    failed(&journal, &row.id, &why);
                    // Tried again after another quiet while.
                    seen.insert(row.id.clone(), (rev, now));
                }
            }
        }
    }
}

/// An ask refused: the status, and why in words for the person, which
/// the device shows as they are (`api::SHARE_REFUSED`).
pub type Refused = (StatusCode, String);

fn refused(status: StatusCode, why: impl Into<String>) -> Refused {
    (status, why.into())
}

fn io_refused(e: io::Error) -> Refused {
    eprintln!("A share's files: {e}");
    refused(StatusCode::INTERNAL_SERVER_ERROR, "The pod could not read or write its files")
}

fn not_offered() -> Refused {
    refused(StatusCode::NOT_FOUND, "Notes are shared on the web from a hosted pod only")
}

/// What the pod shares of note `name`.
pub fn state(journal: &PodJournal, offered: &Offered, name: &str) -> ShareState {
    ShareState { offered: offered.get().is_some(), shared: read(journal.data_dir()).iter().find(|row| row.note == name).map(Row::shared) }
}

/// Every note the journal shares, the oldest share first.
pub fn list(journal: &PodJournal, offered: &Offered) -> ShareList {
    let mut rows = read(journal.data_dir());
    rows.sort_by_key(|row| row.made);
    ShareList { offered: offered.get().is_some(), shares: rows.iter().map(|row| SharedNote { name: row.note.clone(), title: row.note.clone(), shared: row.shared() }).collect() }
}

/// A share a device had made at the control plane, kept, and its page
/// written now. Refused, the pod keeps nothing of it: the device has the
/// control plane stop it.
pub async fn share(journal: &Arc<PodJournal>, offered: &Offered, asked: ShareAsk) -> Result<ShareState, Refused> {
    let at = offered.get().ok_or_else(not_offered)?;
    let invalid = |why: &str| refused(StatusCode::BAD_REQUEST, why);
    if !notes::is_name(&asked.name) || !share::is_id(&asked.id) || asked.token.is_empty() {
        return Err(invalid("Not a note's share"));
    }
    let description = share::check_description(&asked.description).map_err(|why| refused(StatusCode::BAD_REQUEST, why))?;
    let (j, name) = (journal.clone(), asked.name.clone());
    let text = blocking(move || j.store.read(&notes::path(&name))).await.map_err(io_refused)?;
    let Some((text, _)) = text else { return Err(refused(StatusCode::NOT_FOUND, "The pod has no such note yet: try again once it has synced")) };
    if notes::meta(&String::from_utf8_lossy(&text)).index {
        return Err(refused(StatusCode::CONFLICT, share::Refused::Index.to_string()));
    }
    let row = Row { note: asked.name.clone(), id: asked.id.clone(), token: asked.token, link: asked.link, description, made: journal.store.clock(), published: None, published_at: None, failed: None };
    let added = blocking({
        let (j, row) = (journal.clone(), row.clone());
        move || {
            change(j.data_dir(), |rows| {
                if rows.iter().any(|r| r.note == row.note) {
                    return false;
                }
                rows.push(row);
                true
            })
        }
    })
    .await
    .map_err(io_refused)?;
    if !added {
        return Err(refused(StatusCode::CONFLICT, "This note is shared already"));
    }
    let undo = |journal: Arc<PodJournal>, id: String| async move {
        let _ = blocking(move || forget(&journal, &id)).await;
    };
    match publish(journal, at, &row).await {
        Ok(Sent::Written | Sent::Same) => {}
        Ok(Sent::Gone) => return Err(refused(StatusCode::CONFLICT, "The share was stopped before its page was written")),
        Err(why) => {
            undo(journal.clone(), asked.id.clone()).await;
            return Err(refused(StatusCode::BAD_GATEWAY, format!("The note's page couldn't be written: {why}")));
        }
    }
    let j = journal.clone();
    blocking(move || say_shared(&j)).await.map_err(io_refused)?;
    Ok(state(journal, offered, &asked.name))
}

/// Note `name`'s share described anew, and its page written again now.
pub async fn describe(journal: &Arc<PodJournal>, offered: &Offered, name: &str, description: &str) -> Result<ShareState, Refused> {
    let at = offered.get().ok_or_else(not_offered)?;
    let description = share::check_description(description).map_err(|why| refused(StatusCode::BAD_REQUEST, why))?;
    let row = blocking({
        let (j, name) = (journal.clone(), name.to_owned());
        move || {
            change(j.data_dir(), |rows| {
                rows.iter_mut().find(|row| row.note == name).map(|row| {
                    row.description = description;
                    row.clone()
                })
            })
        }
    })
    .await
    .map_err(io_refused)?;
    let Some(row) = row else { return Err(refused(StatusCode::NOT_FOUND, "This note isn't shared")) };
    if let Err(why) = publish(journal, at, &row).await {
        failed(journal, &row.id, &why);
        return Err(refused(StatusCode::BAD_GATEWAY, format!("The description is kept, but the page couldn't be written with it yet: {why}")));
    }
    Ok(state(journal, offered, name))
}

/// Note `name`'s share stopped: at the control plane first, so the link
/// is dead, then forgotten here. One the control plane no longer has is
/// forgotten too. If the control plane can't be reached the share stays,
/// and the person is told.
pub async fn stop(journal: &Arc<PodJournal>, offered: &Offered, name: &str) -> Result<ShareState, Refused> {
    let at = offered.get().ok_or_else(not_offered)?;
    let Some(row) = read(journal.data_dir()).into_iter().find(|row| row.note == name) else {
        return Ok(state(journal, offered, name));
    };
    let http = http().map_err(|why| refused(StatusCode::INTERNAL_SERVER_ERROR, why))?;
    ask(http.delete(format!("{}/share/{}", at.control, row.id)), &row.token).await.map_err(|why| refused(StatusCode::BAD_GATEWAY, format!("The note is still shared: {why}. Try again")))?;
    let (j, id) = (journal.clone(), row.id.clone());
    blocking(move || forget(&j, &id)).await.map_err(io_refused)?;
    Ok(state(journal, offered, name))
}
