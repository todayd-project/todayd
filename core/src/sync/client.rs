//! A device's side of the pod's API (api.rs), over HTTP.

use std::{net::IpAddr, time::Duration};

use reqwest::{StatusCode, Url, header};

use futures_util::StreamExt;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

use super::api::{self, AgentChange, AgentInfo, AskAgain, ConnectStorage, DeviceInfo, JournalInfo, Listing, Moved, NewJournal, Pair, Paired, PairingCode, Pushed, Restore, RunStarted, SecretChange, Secrets, StorageInfo, Stored, UsageReport};
use crate::{
    attest::session::Session,
    journal::{Error, Result},
};

/// What a `put` came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    Stored(u64),
    /// The pod's copy isn't the version the upload was changed from.
    Moved(Option<u64>),
    /// Merged with the pod's copy, which is now this rev.
    Merged(u64),
    /// The pod's copy moved on and it no longer has the base to merge
    /// from: send it (`put_base`) and try again.
    BaseMissing,
}

pub struct Client {
    http: reqwest::Client,
    base: Url,
    token: String,
    /// The pod's journal this client syncs.
    journal: String,
    /// A private pod's session: `http` is the connection it checked, and
    /// the WebSocket asks it for the same check (`events`).
    private: Option<std::sync::Arc<Session>>,
}

/// How long the pod's WebSocket may be silent before it counts as lost:
/// two of the pod's pings, and some.
const SILENT: Duration = Duration::from_secs(75);

/// The pod's WebSocket of changes to one journal (`Client::events`).
pub struct Events(Socket);

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Events {
    /// The journal's rev, sent at once and after every change, or an event
    /// of a run on the pod. `None` when the connection ends; connect again
    /// later.
    /// Nothing for `SILENT` (the pod pings every 30 s) is taken as a
    /// connection lost without a word, as when the network goes.
    pub async fn next(&mut self) -> Option<Pushed> {
        while let Some(message) = tokio::time::timeout(SILENT, self.0.next()).await.ok()? {
            match message.ok()? {
                tungstenite::Message::Text(text) => {
                    if let Ok(pushed) = serde_json::from_str::<Pushed>(text.as_str()) {
                        return Some(pushed);
                    }
                }
                tungstenite::Message::Close(_) => return None,
                // Pings are answered by tungstenite as the stream is read.
                _ => {}
            }
        }
        None
    }
}

impl Client {
    /// A client for the pod at `address` (`https://…`, or `http://` on a
    /// private network), for the first journal of a pod from before the
    /// journals epic (`main`) until `for_journal` names one. Nothing is sent
    /// yet.
    pub fn new(address: &str, token: &str) -> Result<Self> {
        let base = parse_address(address)?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| Error::new("io", e.to_string()))?;
        Ok(Self { http, base, token: token.trim().to_owned(), journal: api::ONE_JOURNAL.to_owned(), private: None })
    }

    /// A client for a private pod over `http`, a connection that was
    /// checked against the pod's attestation and reaches that sandbox only
    /// (`attest::session`, which makes these).
    pub fn attested(address: &str, token: &str, http: reqwest::Client, session: impl Into<Option<std::sync::Arc<Session>>>) -> Result<Self> {
        Ok(Self { http, base: parse_address(address)?, token: token.trim().to_owned(), journal: api::ONE_JOURNAL.to_owned(), private: session.into() })
    }

    /// The same pod and token, for the journal `id`.
    pub fn for_journal(mut self, id: &str) -> Self {
        id.clone_into(&mut self.journal);
        self
    }

    /// Trades a pairing code for a token for this device, asking to be
    /// known as `device`: the token and the name the pod gave it. Needs no
    /// token; a wrong or old code is `bad_code`.
    pub async fn pair(address: &str, code: &str, device: &str) -> Result<Paired> {
        Self::new(address, "")?.pair_as(code, device).await
    }

    /// `pair`, over this client's connection.
    pub async fn pair_as(&self, code: &str, device: &str) -> Result<Paired> {
        self.pair_with(code, device, None).await
    }

    /// `pair_as`, bringing a hosted pod its session's ticket.
    pub async fn pair_with(&self, code: &str, device: &str, ticket: Option<&str>) -> Result<Paired> {
        let client = self;
        let body = Pair { code: code.trim().to_owned(), device: device.trim().to_owned(), ticket: ticket.map(str::to_owned) };
        let response = client.http.post(client.url(&[api::PAIR], None)).header(header::CONTENT_TYPE, "application/json").body(serde_json::to_vec(&body).expect("serializes")).send().await.map_err(|e| client.lost(e))?;
        match response.status() {
            StatusCode::FORBIDDEN => Err(Error::new(api::BAD_CODE, "That code is wrong or too old: make a new one")),
            StatusCode::TOO_MANY_REQUESTS => Err(Error::new("too_many", "Too many wrong codes: wait a minute and try again")),
            _ => json(checked(response).await?).await,
        }
    }

    /// A code for another device to pair with.
    pub async fn pairing_code(&self) -> Result<PairingCode> {
        json(self.send(self.http.post(self.url(&[api::PAIRING_CODES], None))).await?).await
    }

    /// The pod's journals.
    pub async fn journals(&self) -> Result<Vec<JournalInfo>> {
        json(self.send(self.http.get(self.url(&[api::JOURNALS], None))).await?).await
    }

    /// Makes a journal on the pod: `id` for one born on this device. One
    /// the pod has already is `exists`; a name another journal there has,
    /// `name_taken`.
    pub async fn create_journal(&self, id: Option<&str>, name: &str) -> Result<JournalInfo> {
        let body = NewJournal { id: id.map(str::to_owned), name: name.to_owned() };
        let response = self.http.post(self.url(&[api::JOURNALS], None)).header(header::CONTENT_TYPE, "application/json");
        let response = response.body(serde_json::to_vec(&body).expect("serializes")).bearer_auth(&self.token).send().await;
        let response = response.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if response.status() == StatusCode::CONFLICT {
            let refused = checked(response).await.expect_err("a conflict is refused");
            return Err(if refused.kind == api::NAME_TAKEN { refused } else { Error::new(api::EXISTS, "The pod has this journal already") });
        }
        json(checked(response).await?).await
    }

    /// What the pod has for search by meaning.
    pub async fn vectors(&self) -> Result<api::VectorsInfo> {
        json(self.send(self.http.get(self.url(&[api::JOURNALS, &self.journal, api::VECTORS], None))).await?).await
    }

    /// A day's vectors file.
    pub async fn vectors_day(&self, date: &str) -> Result<Vec<u8>> {
        let response = self.send(self.http.get(self.url(&[api::JOURNALS, &self.journal, api::VECTORS, date], None))).await?;
        Ok(response.bytes().await.map_err(|e| self.lost(e))?.to_vec())
    }

    /// `text` embedded by the pod's model, for a search by meaning; waits
    /// at most `wait`, since the search goes on by words without it.
    pub async fn embed_query(&self, text: &str, wait: Duration) -> Result<api::QueryVector> {
        let body = serde_json::to_vec(&api::QueryText { text: text.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::VECTORS, api::QUERY], None)).timeout(wait);
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// The answer to a search, read by the pod's conversation model from
    /// the results shown (ASK-4); waits at most `wait`, the results
    /// standing without it.
    pub async fn search_answer(&self, ask: &api::SearchAsk, wait: Duration) -> Result<api::SearchAnswer> {
        let body = serde_json::to_vec(ask).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::SEARCH, api::ANSWER], None)).timeout(wait);
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// The agent's name for a new note from the words it starts from (TC-4).
    pub async fn note_check(&self, words: &str) -> Result<api::NoteCheck> {
        let body = serde_json::to_vec(&api::NoteText { words: words.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::CHECK], None)).timeout(Duration::from_secs(60));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Has the agent fold note `name`'s New into its document (TOP-4): a
    /// call to the reasoning model, so a long wait.
    pub async fn note_merge(&self, name: &str) -> Result<api::NoteMerged> {
        self.note_merge_with(name, "").await
    }

    /// `note_merge` with how I want it done, this once (`note`, TOP-10).
    pub async fn note_merge_with(&self, name: &str, note: &str) -> Result<api::NoteMerged> {
        self.note_merge_ask(&api::NoteMergeAsk { name: name.to_owned(), note: note.trim().to_owned(), only: Vec::new(), notes: Default::default() }).await
    }

    /// A merge of some of New's logs, each with how I want it folded in (`ask`).
    pub async fn note_merge_ask(&self, ask: &api::NoteMergeAsk) -> Result<api::NoteMerged> {
        let body = serde_json::to_vec(ask).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::MERGE], None)).timeout(Duration::from_secs(300));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Takes the log at `target` out of note `name`, what was merged from
    /// it too: a model call when it was merged. Whether it was in the note.
    pub async fn note_take_out(&self, name: &str, target: &str) -> Result<bool> {
        let body = serde_json::to_vec(&api::NoteTakeOut { name: name.to_owned(), target: target.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::TAKE_OUT], None)).timeout(Duration::from_secs(300));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Routes the thread of the entry at `target` now: a model call.
    pub async fn note_route(&self, target: &str) -> Result<api::NoteRouted> {
        let body = serde_json::to_vec(&api::NoteRoute { target: target.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::ROUTE], None)).timeout(Duration::from_secs(120));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Keeps the log proposed for `note` from `thread`: the log goes
    /// into the note's New. Whether the proposal was still waiting.
    pub async fn note_keep(&self, note: &str, thread: &str) -> Result<bool> {
        self.note_proposal(api::KEEP, note, thread).await
    }

    /// Drops the log proposed for `note` from `thread`: a wrong match.
    pub async fn note_drop(&self, note: &str, thread: &str) -> Result<bool> {
        self.note_proposal(api::DROP, note, thread).await
    }

    async fn note_proposal(&self, what: &str, note: &str, thread: &str) -> Result<bool> {
        let body = serde_json::to_vec(&api::NoteProposal { note: note.to_owned(), thread: thread.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, what], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// The journal's workflows, for the manager (WF-8).
    pub async fn workflows(&self) -> Result<api::Workflows> {
        let request = self.http.get(self.url(&[api::JOURNALS, &self.journal, api::WORKFLOWS], None)).timeout(Duration::from_secs(30));
        json(self.send(request).await?).await
    }

    /// Keeps `bytes` on the pod as a file for the agent named `name`.
    pub async fn upload(&self, name: &str, bytes: Vec<u8>) -> Result<crate::uploads::Upload> {
        let mut url = self.url(&[api::JOURNALS, &self.journal, api::UPLOADS], None);
        url.query_pairs_mut().append_pair("name", name);
        json(self.send(self.http.post(url).timeout(Duration::from_secs(600)).body(bytes)).await?).await
    }

    /// The files for the agent the pod keeps.
    pub async fn uploads(&self) -> Result<Vec<crate::uploads::Upload>> {
        let request = self.http.get(self.url(&[api::JOURNALS, &self.journal, api::UPLOADS], None)).timeout(Duration::from_secs(30));
        Ok(json::<api::Uploads>(self.send(request).await?).await?.uploads)
    }

    /// Deletes a file for the agent; fine if it was gone already.
    pub async fn delete_upload(&self, id: &str) -> Result<()> {
        let request = self.http.delete(self.url(&[api::JOURNALS, &self.journal, api::UPLOADS, id], None)).timeout(Duration::from_secs(30));
        self.send(request).await.map(|_| ())
    }

    /// Does what a plan's button does (`word`) to workflow `id`: what the
    /// pod says of it.
    pub async fn workflow_act(&self, id: &str, word: &str) -> Result<String> {
        let body = serde_json::to_vec(&api::WorkflowAct { word: word.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::WORKFLOWS, id], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// How the agent would fold each log waiting in note `name`'s New
    /// into it, by the log's target.
    pub async fn note_plans(&self, name: &str) -> Result<api::NotePlans> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::PLANS], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Note `name`'s document as it was, the newest version first.
    pub async fn note_history(&self, name: &str) -> Result<api::NoteHistory> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::HISTORY], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// What changed note `name`'s document, and from where, the newest first.
    pub async fn note_changes(&self, name: &str) -> Result<api::NoteChanges> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::CHANGES], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Note `name`'s document as rev `rev` wrote it.
    pub async fn note_version(&self, name: &str, rev: u64) -> Result<api::NoteVersion> {
        let body = serde_json::to_vec(&api::NoteRev { name: name.to_owned(), rev }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::VERSION], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Whose note `name`'s line is: `agent`, `mine`, or `none`. With
    /// `hand_back`, a line of mine becomes the agent's to keep.
    pub async fn note_line(&self, name: &str, hand_back: bool) -> Result<String> {
        let body = serde_json::to_vec(&api::NoteLine { name: name.to_owned(), hand_back }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::LINE], None)).timeout(Duration::from_secs(30));
        Ok(json::<api::NoteSummary>(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await?.outcome)
    }

    /// One of the pod's asks about a shared note (`api::SHARE` and its
    /// like), with `body`: what the pod shares of the note after it.
    async fn share_post<T: serde::Serialize>(&self, what: &str, body: &T) -> Result<api::ShareState> {
        let body = serde_json::to_vec(body).expect("serializes");
        // Publishing sends the note's pictures: longer than an ask's usual wait.
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, what], None)).timeout(Duration::from_secs(120));
        json::<api::ShareState>(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Hands the pod a share made at the control plane: kept, and its page
    /// written now.
    pub async fn share_note(&self, ask: &api::ShareAsk) -> Result<api::ShareState> {
        self.share_post(api::SHARE, ask).await
    }

    /// Every note the journal shares, the oldest share first.
    pub async fn shares(&self) -> Result<api::ShareList> {
        let request = self.http.get(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::SHARES], None)).timeout(Duration::from_secs(30));
        json(self.send(request).await?).await
    }

    /// What the pod shares of note `name`.
    pub async fn share_state(&self, name: &str) -> Result<api::ShareState> {
        self.share_post(api::SHARE_STATE, &api::NoteName { name: name.to_owned() }).await
    }

    /// Note `name`'s share described anew, its page written again.
    pub async fn share_describe(&self, name: &str, description: &str) -> Result<api::ShareState> {
        self.share_post(api::SHARE_DESCRIBE, &api::ShareDescribe { name: name.to_owned(), description: description.to_owned() }).await
    }

    /// Note `name`'s share stopped.
    pub async fn share_stop(&self, name: &str) -> Result<api::ShareState> {
        self.share_post(api::SHARE_STOP, &api::NoteName { name: name.to_owned() }).await
    }

    /// Has the pod keep the page at `url` as an article, at my asking: its
    /// name, or why it can't be read here.
    pub async fn keep_article(&self, url: &str) -> Result<api::ArticleKept> {
        let body = serde_json::to_vec(&api::ArticleAsk { url: url.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::ARTICLES, api::KEEP], None)).timeout(Duration::from_secs(90));
        json::<api::ArticleKept>(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Has the agent write note `name`'s summary again now: what came of it.
    pub async fn note_summary(&self, name: &str) -> Result<String> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::SUMMARY], None)).timeout(Duration::from_secs(120));
        Ok(json::<api::NoteSummary>(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await?.outcome)
    }

    /// Note `name`'s last merge, if Undo would still put it back.
    pub async fn note_last_merge(&self, name: &str) -> Result<api::NoteLast> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::LAST_MERGE], None)).timeout(Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }

    /// Puts back note `name`'s document from before its last merge.
    pub async fn note_undo(&self, name: &str) -> Result<()> {
        let body = serde_json::to_vec(&api::NoteName { name: name.to_owned() }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::NOTES, api::UNDO], None)).timeout(Duration::from_secs(30));
        self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?;
        Ok(())
    }

    /// The device the token belongs to: checks address and token together.
    pub async fn device(&self) -> Result<String> {
        let response = self.send(self.http.get(self.url(&[api::DEVICE], None))).await?;
        Ok(json::<DeviceInfo>(response).await?.name)
    }

    pub async fn list(&self) -> Result<Listing> {
        json(self.send(self.http.get(self.files(None))).await?).await
    }

    pub async fn get(&self, path: &str) -> Result<Vec<u8>> {
        let response = self.send(self.http.get(self.files(Some(path)))).await?;
        let bytes = response.bytes().await.map_err(|e| self.lost(e))?;
        Ok(bytes.to_vec())
    }

    /// Sends `bytes` as `path`, changed from the pod's version `base`
    /// (`None`: a file new to the pod).
    pub async fn put(&self, path: &str, bytes: Vec<u8>, base: Option<u64>) -> Result<Put> {
        let request = self.http.put(self.files(Some(path))).body(bytes);
        let request = match base {
            Some(rev) => request.header(header::IF_MATCH, format!("\"{rev}\"")),
            None => request.header(header::IF_NONE_MATCH, "*"),
        };
        self.stored(request).await
    }

    /// Sends `bytes` as `path`, changed from the pod's version `base` with
    /// hash `base_sha256`, for the pod to merge if its copy changed too.
    pub async fn put_to_merge(&self, path: &str, bytes: Vec<u8>, base: u64, base_sha256: &str) -> Result<Put> {
        let request = self.http.put(self.files(Some(path))).body(bytes);
        self.stored(request.header(header::IF_MATCH, format!("\"{base}\"")).header(api::BASE, base_sha256)).await
    }

    /// Sends this device's copy of a base the pod no longer has.
    pub async fn put_base(&self, sha256: &str, bytes: Vec<u8>) -> Result<()> {
        let url = self.url(&[api::JOURNALS, &self.journal, api::BASES, sha256], None);
        self.send(self.http.put(url).body(bytes)).await.map(drop)
    }

    /// Which of `hashes` the pod never had as a version of this journal. A
    /// pod from before this route knows of none.
    pub async fn unseen(&self, hashes: Vec<String>) -> Result<Vec<String>> {
        let body = serde_json::to_vec(&api::Hashes { hashes }).expect("serializes");
        let request = self.http.post(self.url(&[api::JOURNALS, &self.journal, api::UNSEEN], None));
        let request = request.header(header::CONTENT_TYPE, "application/json").body(body);
        let response = request.bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        Ok(json::<api::Hashes>(checked(response).await?).await?.hashes)
    }

    /// Deletes `path` on the pod, if its copy is still version `base`.
    pub async fn delete(&self, path: &str, base: u64) -> Result<Put> {
        self.stored(self.http.delete(self.files(Some(path))).header(header::IF_MATCH, format!("\"{base}\""))).await
    }

    /// Asks the pod to create the day `date` from the journal's template,
    /// if it has no file, and run its tools (SYNC-6). Returns once the
    /// pod has written it; sync to get it.
    pub async fn start_day(&self, date: &str) -> Result<()> {
        self.post(&[api::DAYS, date, api::START]).await.map(drop)
    }

    /// Asks the pod to run the day's sections left `pending`.
    pub async fn run_pending(&self, date: &str) -> Result<()> {
        self.post(&[api::DAYS, date, api::PENDING]).await.map(drop)
    }

    /// Asks the pod to run a section's tool again; the pod's run id.
    pub async fn refresh(&self, date: &str, section_id: &str) -> Result<u64> {
        let response = self.post(&[api::DAYS, date, api::SECTIONS, section_id, api::REFRESH]).await?;
        Ok(json::<RunStarted>(response).await?.run_id)
    }

    /// A POST to one of the journal's day routes. Short: the device does
    /// the work itself if the pod is slow (`offline`). The runner's own
    /// refusals keep their kind and words, as the device's would.
    async fn post(&self, route: &[&str]) -> Result<reqwest::Response> {
        let mut parts = vec![api::JOURNALS, &self.journal];
        parts.extend_from_slice(route);
        let request = self.http.post(self.url(&parts, None)).timeout(Duration::from_secs(5));
        let response = request.bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if matches!(response.status(), StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::CONFLICT) {
            let body: serde_json::Value = json(response).await?;
            if let Some(message) = body["message"].as_str() {
                let kind = match body["kind"].as_str() {
                    Some("invalid") => "invalid",
                    Some("not_found") => "not_found",
                    Some("conflict") => "conflict",
                    _ => "pod",
                };
                return Err(Error::new(kind, message));
            }
            return Err(Error::new("pod", "The pod refused the request"));
        }
        checked(response).await
    }

    /// The journal's tool secrets on the pod.
    pub async fn secrets(&self) -> Result<Secrets> {
        json(self.send(self.http.get(self.url(&[api::JOURNALS, &self.journal, api::SECRETS], None))).await?).await
    }

    /// Sends secrets saved on this device; the pod's secrets after.
    pub async fn put_secrets(&self, changes: &[SecretChange]) -> Result<Secrets> {
        let body = serde_json::to_vec(changes).expect("serializes");
        let request = self.http.put(self.url(&[api::JOURNALS, &self.journal, api::SECRETS], None));
        let request = request.header(header::CONTENT_TYPE, "application/json").body(body);
        json(self.send(request).await?).await
    }

    /// The journal's Gmail on the pod (docs/epics/gmail.md).
    pub async fn mail(&self) -> Result<api::MailInfo> {
        json(self.send(self.http.get(self.url(&[api::JOURNALS, &self.journal, api::MAIL], None))).await?).await
    }

    /// Has the pod sign in to Gmail and keep the account; a refusal says
    /// why (kind `mail`). Slow: the pod reaches Google first.
    pub async fn connect_mail(&self, account: &api::ConnectMail) -> Result<api::MailInfo> {
        let body = serde_json::to_vec(account).expect("serializes");
        let request = self.http.put(self.url(&[api::JOURNALS, &self.journal, api::MAIL], None)).header(header::CONTENT_TYPE, "application/json").body(body);
        json(self.send(request.timeout(Duration::from_secs(60))).await?).await
    }

    /// Has the pod forget the account and its password.
    pub async fn disconnect_mail(&self) -> Result<api::MailInfo> {
        json(self.send(self.http.delete(self.url(&[api::JOURNALS, &self.journal, api::MAIL], None))).await?).await
    }

    /// Where the pod keeps the journal besides itself (STOR-3).
    pub async fn storage(&self) -> Result<StorageInfo> {
        json(self.send(self.http.get(self.storage_url(&[]))).await?).await
    }

    /// Connects the journal to the git repo at `url`; the deploy key to add
    /// there is in the answer. Slow: the pod makes a key.
    pub async fn connect_storage(&self, url: &str) -> Result<StorageInfo> {
        let body = serde_json::to_vec(&ConnectStorage { url: url.to_owned(), branch: None }).expect("serializes");
        let request = self.http.put(self.storage_url(&[])).header(header::CONTENT_TYPE, "application/json").body(body);
        json(self.send(request.timeout(Duration::from_secs(30))).await?).await
    }

    /// Checks the pod can read and push to the journal's repo; a refusal
    /// says why, in plain words (kind `storage`). Slow: the pod asks the
    /// repo.
    pub async fn check_storage(&self) -> Result<StorageInfo> {
        json(self.send(self.http.post(self.storage_url(&[api::CHECK])).timeout(Duration::from_secs(60))).await?).await
    }

    /// Has the pod bring the journal's repo to the journal as it is now,
    /// in one commit, and answers when it is done (a pod that only
    /// exports). Slow: the first one sends every attachment.
    pub async fn export_storage(&self) -> Result<StorageInfo> {
        json(self.send(self.http.post(self.storage_url(&[api::EXPORT])).timeout(Duration::from_secs(30 * 60))).await?).await
    }

    /// Makes the journal kept in the git repo at `url` on the pod (STOR-4),
    /// or answers with the key to add there first. A repo holding no
    /// journal, or one the pod has, is refused (kind `storage`). Slow: the
    /// pod asks the repo and copies the journal.
    pub async fn restore(&self, url: &str) -> Result<Restore> {
        let body = serde_json::to_vec(&ConnectStorage { url: url.to_owned(), branch: None }).expect("serializes");
        let request = self.http.post(self.url(&[api::RESTORE], None)).header(header::CONTENT_TYPE, "application/json").body(body);
        json(self.send(request.timeout(Duration::from_secs(300))).await?).await
    }

    /// Stops keeping the journal in its storage; the files there stay.
    pub async fn disconnect_storage(&self) -> Result<StorageInfo> {
        json(self.send(self.http.delete(self.storage_url(&[]))).await?).await
    }

    /// The pod's agent: its name, backend and cost, never its key.
    /// A pod from before the agent epic is `no_agent`.
    pub async fn agent(&self) -> Result<AgentInfo> {
        let response = self.http.get(self.url(&[api::AGENT], None)).bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if response.status() == StatusCode::NOT_FOUND {
            return Err(Error::new("no_agent", "This pod is from before the agent: update it to have one"));
        }
        json(checked(response).await?).await
    }

    /// Names the agent, picks its model or sends its key, which stays on
    /// the pod. A name or model it can't take is refused (kind `agent`).
    pub async fn change_agent(&self, change: &AgentChange) -> Result<AgentInfo> {
        let body = serde_json::to_vec(change).expect("serializes");
        let request = self.http.put(self.url(&[api::AGENT], None)).header(header::CONTENT_TYPE, "application/json").body(body);
        json(self.send(request).await?).await
    }

    /// What the pod's lasting copy takes of its object store and may take
    /// (`api::ROOM`); none on a pod that keeps its journals on its own
    /// disks, or one from before it counted.
    pub async fn room(&self) -> Result<Option<api::Room>> {
        let response = self.http.get(self.url(&[api::ROOM], None)).bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        json(checked(response).await?).await.map(Some)
    }

    /// What the agent's calls cost over the last `days` days, by feature,
    /// journal and item.
    pub async fn agent_usage(&self, days: u32) -> Result<UsageReport> {
        let url = format!("{}?days={days}", self.url(&[api::AGENT, api::USAGE], None));
        json(self.send(self.http.get(url)).await?).await
    }

    /// Has the pod call the agent's model once; how it went is in `check`.
    pub async fn check_agent(&self) -> Result<AgentInfo> {
        json(self.send(self.http.post(self.url(&[api::AGENT, api::CHECK], None)).timeout(Duration::from_secs(150))).await?).await
    }

    /// Asks the agent again in the thread of today's entry at `entry`,
    /// created at `created`, after its answer failed (AGT-3).
    /// `date` is the thread's key: a day, or a note's threads.
    pub async fn ask_again(&self, date: &str, entry: usize, created: &str) -> Result<()> {
        self.thread(date, entry, created, api::AGAIN).await
    }

    /// `POST` of a thread to `what` (`AGAIN`, `STOP`): under its day, or
    /// for a note's thread under `NOTES`, the note named in the body.
    async fn thread(&self, date: &str, entry: usize, created: &str, what: &str) -> Result<()> {
        let note = crate::notes::threads_of(date);
        let body = serde_json::to_vec(&AskAgain { entry, created: created.to_owned(), note: note.map(str::to_owned) }).expect("serializes");
        let route = if note.is_some() { self.url(&[api::JOURNALS, &self.journal, api::NOTES, what], None) } else { self.url(&[api::JOURNALS, &self.journal, api::DAYS, date, what], None) };
        self.send(self.http.post(route).header(header::CONTENT_TYPE, "application/json").body(body)).await.map(drop)
    }

    /// Stops the agent's answer under way in the thread of the entry at
    /// `entry`, created at `created`: nothing of it is written, and its
    /// request waits for Ask again, as before I sent it.
    pub async fn stop_answer(&self, date: &str, entry: usize, created: &str) -> Result<()> {
        self.thread(date, entry, created, api::STOP).await
    }

    fn storage_url(&self, rest: &[&str]) -> Url {
        let mut route = vec![api::JOURNALS, &self.journal, api::STORAGE];
        route.extend_from_slice(rest);
        self.url(&route, None)
    }

    /// Opens the pod's WebSocket of changes to the journal.
    pub async fn events(&self) -> Result<Events> {
        let mut url = self.url(&[api::JOURNALS, &self.journal, api::EVENTS], None);
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).expect("ws and wss are valid schemes");
        let mut request = url.as_str().into_client_request().map_err(|e| Error::new("invalid", e.to_string()))?;
        let auth = format!("Bearer {}", self.token).parse().map_err(|_| Error::new("invalid", "The token has characters a header can't carry"))?;
        request.headers_mut().insert(header::AUTHORIZATION, auth);
        if let Some(session) = &self.private {
            return self.private_events(session, request).await;
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let connect = tokio_tungstenite::connect_async_tls_with_config(request, None, false, Some(phone_tls()?));
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let connect = tokio_tungstenite::connect_async(request);
        Self::opened(tokio::time::timeout(Duration::from_secs(10), connect).await)
    }

    /// The WebSocket of a private pod: to the sandbox the session has
    /// checked, with that sandbox's certificate and no other. Asking the
    /// session first is also what finds a new sandbox after the old one
    /// ended, since this client lives as long as a journal's live loop.
    async fn private_events(&self, session: &Session, request: tungstenite::handshake::client::Request) -> Result<Events> {
        let attested = session.attested().await?;
        let connect = async {
            let stream = match attested.address {
                Some(address) => tokio::net::TcpStream::connect(address).await,
                None => tokio::net::TcpStream::connect((self.base.host_str().unwrap_or_default(), self.base.port_or_known_default().unwrap_or(443))).await,
            }
            .map_err(tungstenite::Error::Io)?;
            let tls = tokio_tungstenite::Connector::Rustls(attested.tls.clone());
            tokio_tungstenite::client_async_tls_with_config(request, stream, None, Some(tls)).await
        };
        let connected = tokio::time::timeout(Duration::from_secs(10), connect).await;
        match &connected {
            Ok(Ok(_)) => {}
            // The token refused: removed when the password was replaced.
            Ok(Err(tungstenite::Error::Http(response))) if response.status() == StatusCode::UNAUTHORIZED => session.token_refused(),
            _ => session.doubt(),
        }
        Self::opened(connected)
    }

    fn opened(connected: std::result::Result<std::result::Result<(Socket, tungstenite::handshake::client::Response), tungstenite::Error>, tokio::time::error::Elapsed>) -> Result<Events> {
        match connected {
            Ok(Ok((stream, _))) => Ok(Events(stream)),
            Ok(Err(tungstenite::Error::Http(response))) if response.status() == StatusCode::UNAUTHORIZED => Err(refused()),
            Ok(Err(e)) => Err(Error::new("offline", format!("Could not reach the pod's live updates: {e}"))),
            Err(_) => Err(Error::new("offline", "The pod's live updates took too long to answer")),
        }
    }

    async fn stored(&self, request: reqwest::RequestBuilder) -> Result<Put> {
        let response = request.bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        if response.status() == StatusCode::PRECONDITION_FAILED {
            let moved = json::<Moved>(response).await?;
            return Ok(if moved.kind == api::BASE_MISSING { Put::BaseMissing } else { Put::Moved(moved.rev) });
        }
        let stored = json::<Stored>(checked(response).await?).await?;
        Ok(if stored.merged { Put::Merged(stored.rev) } else { Put::Stored(stored.rev) })
    }

    /// The journal's files route, or one file's.
    fn files(&self, path: Option<&str>) -> Url {
        self.url(&[api::JOURNALS, &self.journal, api::FILES], path)
    }

    fn url(&self, route: &[&str], path: Option<&str>) -> Url {
        let mut url = self.base.clone();
        {
            // The base has no trailing slash (parse_address), and each part
            // is percent-encoded here.
            let mut segments = url.path_segments_mut().expect("an http(s) URL has a path");
            segments.pop_if_empty();
            for part in route {
                segments.extend(part.trim_start_matches('/').split('/'));
            }
            if let Some(path) = path {
                segments.extend(path.split('/'));
            }
        }
        url
    }

    /// A request that didn't reach the pod. A private pod's sandbox may
    /// have ended: its session asks the host before the next use.
    fn lost(&self, e: reqwest::Error) -> Error {
        if let Some(session) = &self.private {
            session.doubt();
        }
        offline(&self.base, e)
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let response = request.bearer_auth(&self.token).send().await.map_err(|e| self.lost(e))?;
        self.ending(&response);
        checked(response).await
    }

    /// A private pod whose session is ending answers `503`: the next use
    /// asks the host, which has the next sandbox. One that refuses the
    /// token (`401`) removed this device when its password was replaced:
    /// the next use unlocks again, and pairs again with the new password.
    fn ending(&self, response: &reqwest::Response) {
        let Some(session) = &self.private else { return };
        match response.status() {
            StatusCode::SERVICE_UNAVAILABLE => session.doubt(),
            StatusCode::UNAUTHORIZED => session.token_refused(),
            _ => {}
        }
    }

    /// The pod said its session ended (`Pushed::Ended`).
    pub fn ended(&self) {
        if let Some(session) = &self.private {
            session.ended();
        }
    }

    /// Says to the pod that I am at this device (`api::PRESENT`).
    pub async fn present(&self) -> Result<()> {
        self.send(self.http.post(self.url(&[api::PRESENT], None))).await.map(drop)
    }

    /// Wakes the pod for a job due (`api::WAKE`): what it took up, and,
    /// once those runs end or `wait` passes, which posted.
    pub async fn wake(&self, wait: Duration) -> Result<api::Woken> {
        let body = serde_json::to_vec(&api::WakeAsk { wait_secs: wait.as_secs() }).expect("serializes");
        let request = self.http.post(self.url(&[api::WAKE], None)).timeout(wait + Duration::from_secs(30));
        json(self.send(request.header(header::CONTENT_TYPE, "application/json").body(body)).await?).await
    }
}

/// The pod's address as a URL, or why it isn't one.
pub fn parse_address(address: &str) -> Result<Url> {
    let invalid = || Error::new("invalid", "The address should look like https://pod.example.com");
    let url = Url::parse(address.trim()).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() || url.query().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

/// Whether a token sent to `address` would cross a network unencrypted:
/// plain HTTP to anything but this computer.
pub fn is_insecure(address: &str) -> bool {
    parse_address(address).is_ok_and(|url| {
        let host = url.host_str().unwrap_or_default();
        let loopback = host == "localhost"
            || host.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        url.scheme() == "http" && !loopback
    })
}

/// Refuses plain HTTP to a pod on the open internet, where the token and
/// the notes would cross it unencrypted. Plain HTTP is allowed to this
/// computer and to private networks (Tailscale's 100.64.0.0/10, the home
/// and office ranges, IPv6 unique-local), whose tunnels or walls are the
/// encryption; anything else needs https. A name is looked up, and every
/// address it gives must be private. Checked on each sync, so a name
/// moved to a public address is caught too.
pub async fn check_transport(address: &str) -> Result<()> {
    let url = parse_address(address)?;
    if url.scheme() == "https" {
        return Ok(());
    }
    let host = url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']');
    let private = match host.parse::<IpAddr>() {
        Ok(ip) => is_private(ip),
        Err(_) => match tokio::net::lookup_host((host, url.port_or_known_default().unwrap_or(80))).await {
            Ok(addrs) => {
                let ips: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
                !ips.is_empty() && ips.into_iter().all(is_private)
            }
            Err(e) => return Err(Error::new("offline", format!("Could not look up {host}: {e}"))),
        },
    };
    if private {
        Ok(())
    } else {
        Err(Error::new(
            "invalid",
            format!("{host} is on the open internet, where plain http:// would send your token and notes unencrypted. Use an https:// address."),
        ))
    }
}

/// This computer, or a private network's address.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_private(IpAddr::V4(v4));
            }
            let first = ip.segments()[0];
            ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// TLS for the WebSocket with the phone's own certificate check (Android's
/// is set up by the app when it starts; iOS's needs nothing).
#[cfg(any(target_os = "android", target_os = "ios"))]
fn phone_tls() -> Result<tokio_tungstenite::Connector> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let tls = |e: rustls::Error| Error::new("io", e.to_string());
    let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(tls)?
        .with_platform_verifier()
        .map_err(tls)?
        .with_no_client_auth();
    Ok(tokio_tungstenite::Connector::Rustls(std::sync::Arc::new(config)))
}

fn offline(base: &Url, e: reqwest::Error) -> Error {
    let reason = if e.is_timeout() { "it took too long to answer".to_owned() } else { root_cause(&e) };
    Error::new("offline", format!("Could not reach the pod at {}: {reason}", base.as_str().trim_end_matches('/')))
}

/// The innermost error's text: reqwest's own is only "error sending request".
fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut inner = e;
    while let Some(source) = inner.source() {
        inner = source;
    }
    inner.to_string()
}

/// The response if it is a success, else an error from its body.
async fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.bytes().await.ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if status == StatusCode::UNAUTHORIZED {
        if let Some(body) = body.as_ref().filter(|body| body["kind"] == api::REMOVED) {
            return Err(Error::new(api::REMOVED, body["message"].as_str().unwrap_or("This device's access was removed")));
        }
        return Err(refused());
    }
    let message = body.as_ref().and_then(|body| body["message"].as_str().map(str::to_owned)).unwrap_or_else(|| status.to_string());
    // A taken name, a storage or an agent's change refused, is told as the
    // pod words it, for people to act on. So is a file the pod doesn't
    // take, is too large for or has no room for: the sync holds that file
    // by its kind and goes on with the rest (`sync::run`).
    for kind in [api::NAME_TAKEN, api::INVALID, api::TOO_LARGE, api::FULL, api::STORAGE_REFUSED, api::MAIL_REFUSED, api::AGENT_REFUSED, api::UPLOAD_REFUSED, api::SHARE_REFUSED] {
        if body.as_ref().is_some_and(|body| body["kind"] == kind) {
            return Err(Error::new(kind, message));
        }
    }
    Err(Error::new("pod", format!("The pod answered: {message}")))
}

fn refused() -> Error {
    Error::new(api::UNAUTHORIZED, "The pod refused the token. Make a new one with `todayd-pod token add`.")
}

async fn json<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let bytes = response.bytes().await.map_err(|e| Error::new("offline", e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|_| Error::new("pod", "The pod's answer wasn't what Todayd expected. Is that address a Todayd pod?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert!(parse_address("https://pod.tailnet.ts.net").is_ok());
        assert!(parse_address(" http://127.0.0.1:7531/ ").is_ok());
        for bad in ["pod.example.com", "ftp://pod", "https://", "https://pod?x=1", ""] {
            assert!(parse_address(bad).is_err(), "{bad}");
        }
        assert!(!is_insecure("https://pod.example.com"));
        assert!(!is_insecure("http://127.0.0.1:7531"));
        assert!(!is_insecure("http://localhost:7531"));
        assert!(!is_insecure("http://[::1]:7531"));
        assert!(is_insecure("http://192.168.1.4:7531"));
    }

    #[test]
    fn private_addresses() {
        for ip in ["127.0.0.1", "10.0.0.5", "172.16.3.1", "192.168.1.4", "100.101.102.103", "169.254.1.1", "::1", "fd7a:115c:a1e0::1", "fe80::1", "::ffff:192.168.1.4"] {
            assert!(is_private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "100.63.255.255", "172.32.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(!is_private(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn plain_http_only_to_private_networks() {
        for ok in ["https://pod.example.com", "http://127.0.0.1:7531", "http://localhost:7531", "http://100.90.1.2:7531", "http://[fd7a:115c:a1e0::1]:7531"] {
            assert!(check_transport(ok).await.is_ok(), "{ok}");
        }
        let refused = check_transport("http://203.0.113.9:7531").await.unwrap_err();
        assert_eq!(refused.kind, "invalid");
        assert!(refused.message.contains("https://"));
    }

    /// A pod that answers the one request it gets with `status` and a
    /// refusal of `kind`: its address.
    async fn refusing_pod(status: &'static str, kind: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            // The whole request first: its body is the one byte `x`.
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\nx") {
                let mut piece = [0; 4096];
                match stream.read(&mut piece).await {
                    Ok(read) if read > 0 => asked.extend_from_slice(&piece[..read]),
                    _ => return,
                }
            }
            let body = format!(r#"{{"kind":"{kind}","message":"Not this one"}}"#);
            let answer = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(answer.as_bytes()).await;
        });
        address
    }

    // 2026-12-28: a pod from before week plans refused `plans/…`, and the
    // refusal came back as kind `pod`: the sync stopped at that file instead
    // of holding it and going on.
    #[tokio::test]
    async fn a_file_the_pod_refuses_keeps_the_refusals_kind() {
        for (status, kind) in [("400 Bad Request", api::INVALID), ("413 Payload Too Large", api::TOO_LARGE), ("507 Insufficient Storage", api::FULL)] {
            let client = Client::new(&refusing_pod(status, kind).await, "t").unwrap();
            let refused = client.put("plans/2026-W53.md", b"x".to_vec(), None).await.unwrap_err();
            assert_eq!((refused.kind, refused.message.as_str()), (kind, "Not this one"), "{status}");
        }
    }

    #[test]
    fn paths_are_encoded_part_by_part() {
        let client = Client::new("https://pod.example.com/todayd/", "t").unwrap();
        assert_eq!(client.files(None).as_str(), "https://pod.example.com/todayd/api/v1/journals/main/files");
        let client = client.for_journal("j_0123456789abcdef");
        assert_eq!(client.files(None).as_str(), "https://pod.example.com/todayd/api/v1/journals/j_0123456789abcdef/files");
        assert_eq!(
            client.files(Some("attachments/2026-10-18/my photo#1.png")).as_str(),
            "https://pod.example.com/todayd/api/v1/journals/j_0123456789abcdef/files/attachments/2026-10-18/my%20photo%231.png"
        );
    }
}
