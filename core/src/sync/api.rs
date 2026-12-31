//! The pod's sync API as JSON, shared by the pod (which answers) and the
//! client (which asks), so the two can't drift apart.
//!
//! A pod keeps several journals (journals epic), each with its own
//! revision counter, named in routes by id: `/api/v1/journals/{id}`. A pod
//! from before the epic also answers to `main` (`ONE_JOURNAL`) for its
//! first journal.
//!
//! - `GET /api/v1/journals`: the pod's journals (`JournalInfo`). `POST`
//!   with a `NewJournal` makes one: `201` with its `JournalInfo`, `409`
//!   (kind `exists`) if the pod has that id.
//! - `POST /api/v1/pairing-codes`: a code for another device to pair with
//!   (`PairingCode`). `POST /api/v1/pair`, with no token: a `Pair` traded
//!   for a token (`Paired`); `403` (kind `bad_code`) for a code that is
//!   wrong, used or too old, `429` after five wrong codes in a minute.
//!
//! A journal's routes:
//!
//! - `GET …/files`: a `Listing`, deleted files included.
//! - `GET …/files/{path}`: the file's bytes, its rev as the ETag.
//! - `PUT …/files/{path}`: new bytes, with `If-Match: "<rev>"` (the
//!   version they were changed from) or `If-None-Match: *` (a new file, or
//!   one the pod has as deleted). `200` with `Stored`, or `412` with
//!   `Moved` if the pod's copy isn't that version, and nothing is written.
//!   Bytes the pod already has are `Stored` whatever the precondition.
//!   `.todayd.json` must keep the journal's id: `409` (kind
//!   `wrong_journal`) otherwise.
//!   With `Todayd-Base: <sha256>` too, the hash of the version at that rev,
//!   a text file the pod has changed since is merged three-way instead
//!   (SYNC-5, `merge.rs`): `Stored` with `merged`, the merged text to be
//!   downloaded, and any conflicts in a new file under `.todayd/conflicts/`.
//!   `412` if the file can't be merged; `412` with kind `base_missing` if
//!   the pod no longer has that version (SYNC-7 thins the history): send
//!   it to `…/bases/{sha256}` and try again.
//! - `PUT …/bases/{sha256}`: a device's copy of the version an upload was
//!   changed from, for the pod to merge from. `204`; `400` if the bytes
//!   don't have that hash.
//! - `DELETE …/files/{path}`: with `If-Match: "<rev>"`, the version this
//!   device last had. `200` with `Stored` (the deletion's rev; a file
//!   already deleted keeps its), or `412` with `Moved`. The pod keeps the
//!   deletion for good, and the content as long as its history does.
//! - `GET …/events`: a WebSocket. The pod sends a `Changed` with its rev
//!   at once and after every change, so a device knows when to sync, and
//!   a `Pushed::Run` for each event of a tool run on the pod (SYNC-6).
//! - `POST …/days/{date}/start`: creates the day from the journal's
//!   template if it has no file, running its tools on the pod (SYNC-6);
//!   answers after the first write. `POST …/days/{date}/pending` runs its
//!   sections left `pending`; `POST …/days/{date}/sections/{id}/refresh`
//!   runs one again (`RunStarted`). For today only; an error the runner
//!   gives (nothing to refresh from) is `400` with its `kind`.
//! - `GET …/secrets`: the journal's tool secrets (`Secrets`). `PUT
//!   …/secrets` with `SecretChange`s saved on the device: the pod keeps
//!   each that is newer than its own, and answers with them all.
//! - `GET …/storage`: where the pod keeps the journal besides itself
//!   (`StorageInfo`; storage epic, STOR-3). `PUT …/storage` with a
//!   `ConnectStorage` connects it to a git repo and answers with the deploy
//!   key to add there; the same repo again changes nothing. `DELETE
//!   …/storage` disconnects it (the repo stays). `POST …/storage/check`
//!   checks the pod can read and push, and has it sync at once. `POST
//!   …/storage/export`, on a pod that only exports (`export_only`), brings
//!   the repo to the journal in one commit and answers when done. A refusal
//!   (an address that isn't a repo's, a check that fails) is `422` with
//!   kind `storage` and a plain reason.
//! - `POST /api/v1/restore` with a `ConnectStorage`: makes the journal kept
//!   in that repo on the pod, with its id (STOR-4), and answers with it
//!   (`Restore`); until the repo takes the pod's key, with the key and why
//!   it can't read the repo yet. Asked again, it tries again with the same
//!   key. A repo holding no journal, or one the pod has, is `422`, kind
//!   `storage`.
//!
//! The pod's agent (docs/epics/done/agent.md, AGT-1), one per pod and shared by
//! its journals:
//!
//! - `GET /api/v1/agent`: its name, backend and cost (`AgentInfo`), never
//!   its key. `PUT` with an `AgentChange` names it, picks its model or saves
//!   its key, and answers with the `AgentInfo`; a name or model it can't
//!   take is `422`, kind `agent`. `POST /api/v1/agent/check` calls the
//!   model once and answers with the `AgentInfo`, its `check` saying how
//!   that went.
//! - The events WebSocket also carries the agent's answers in a journal's
//!   threads as they are written (AGT-3): `Pushed::Answers` with every
//!   answer being written or failed, once it opens and after any it missed,
//!   then a `Pushed::Answer` for each change. `POST
//!   JOURNALS/{journal}/days/{date}/AGAIN` with an `AskAgain` asks a
//!   failed request again; `…/days/{date}/STOP` with the same stops an
//!   answer under way (`AnswerState::Writing` with `stop`). In a thread
//!   under a note: `NOTES/AGAIN` and `NOTES/STOP`, the note in the body.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::runner::RunEvent;

pub const DEVICE: &str = "/api/v1/device";
pub const JOURNALS: &str = "/api/v1/journals";
/// A journal's files, under `JOURNALS/{journal}`.
pub const FILES: &str = "files";
/// A journal's WebSocket of changes, under `JOURNALS/{journal}`.
pub const EVENTS: &str = "events";
/// A journal's days, for the tools run on the pod: `DAYS/{date}/START`,
/// `DAYS/{date}/PENDING`, `DAYS/{date}/sections/{id}/REFRESH`.
pub const DAYS: &str = "days";
pub const START: &str = "start";
pub const PENDING: &str = "pending";
pub const SECTIONS: &str = "sections";
pub const REFRESH: &str = "refresh";
/// A journal's bases sent by devices, `BASES/{sha256}`, under
/// `JOURNALS/{journal}`.
pub const BASES: &str = "bases";
/// Which of a device's hashes the pod never had as a version of the journal:
/// `POST UNSEEN` with `Hashes`, answered with `Hashes`, under
/// `JOURNALS/{id}/`. A base it never had means the pod went back in time, a
/// restore from a snapshot (CLOUD-4).
pub const UNSEEN: &str = "unseen";
/// A journal's tool secrets, under `JOURNALS/{journal}`.
pub const SECRETS: &str = "secrets";
/// `GET ROOM`, answered with `Room`: what the pod's lasting copy takes and
/// may take. `404` on a pod that keeps its journals on its own disks.
pub const ROOM: &str = "/api/v1/room";

/// What a pod's lasting copy takes of its object store, everything
/// counted (its history too), and how much it may.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// Bytes taken; none until the pod has counted them, a little after
    /// its start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    /// Bytes there is room for; none where nobody set a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<u64>,
}

/// From how full the room is warned about, in percent.
pub const ROOM_NEARLY: u64 = 90;

/// A size for people: `535 MB`, `4.9 GB`.
pub fn size_words(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    match bytes {
        b if b >= GB && b % GB == 0 => format!("{} GB", b / GB),
        b if b >= GB => format!("{:.1} GB", b as f64 / GB as f64),
        b if b >= MB => format!("{} MB", b / MB),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

/// A pod's room as the app says it, where both numbers are known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSaid {
    pub used: u64,
    pub room: u64,
    /// `Room::percent`.
    pub percent: u64,
    /// `535 MB of 5 GB`.
    pub words: String,
    /// `nearly` from `ROOM_NEARLY` percent, `full` when nothing more fits.
    pub level: RoomLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomLevel {
    Fine,
    Nearly,
    Full,
}

impl Room {
    /// What the app says of it; none while either number is unknown.
    pub fn said(&self) -> Option<RoomSaid> {
        let (used, room, percent) = (self.used?, self.room?, self.percent()?);
        let level = match percent {
            p if p >= 100 => RoomLevel::Full,
            p if p >= ROOM_NEARLY => RoomLevel::Nearly,
            _ => RoomLevel::Fine,
        };
        // A room a little under a round number (what shared notes take
        // elsewhere is taken off it) is said as the round one.
        Some(RoomSaid { used, room, percent, words: format!("{} of {}", size_words(used), size_words(room).replace(".0 GB", " GB")), level })
    }

    /// How full, in percent rounded down, where both numbers are known;
    /// 100 only when nothing more fits.
    pub fn percent(&self) -> Option<u64> {
        match (self.used, self.room) {
            (Some(used), Some(room)) if room > 0 => Some((used.saturating_mul(100) / room).min(if used >= room { u64::MAX } else { 99 })),
            _ => None,
        }
    }
}
/// A journal's storage, under `JOURNALS/{journal}`; `STORAGE/CHECK`.
pub const STORAGE: &str = "storage";
pub const CHECK: &str = "check";
/// `STORAGE/EXPORT`: brings the repo to the journal, on a pod that only
/// exports (`StorageInfo::export_only`).
pub const EXPORT: &str = "export";
/// The first journal of a pod from before the journals epic.
pub const ONE_JOURNAL: &str = "main";
pub const PAIR: &str = "/api/v1/pair";
pub const PAIRING_CODES: &str = "/api/v1/pairing-codes";
pub const RESTORE: &str = "/api/v1/restore";
/// An app says I am there, on real input, at most once a minute: what
/// keeps a private pod's session (docs/areas/private-pod.md, "A session's
/// end"). `POST`, no body.
pub const PRESENT: &str = "/api/v1/present";
/// A device wakes the pod for a job due (`WakeAsk`, answered `Woken`): not
/// a word of mine, so a session only a wake used ends a minute after its
/// work.
pub const WAKE: &str = "/api/v1/wake";
/// The pod's agent; `AGENT/CHECK`, `AGENT/USAGE?days=N` (`UsageReport`).
pub const AGENT: &str = "/api/v1/agent";
pub const USAGE: &str = "usage";
/// A failed answer asked again, `DAYS/{date}/AGAIN` under `JOURNALS/{journal}`.
pub const AGAIN: &str = "again";
/// An answer under way stopped, `DAYS/{date}/STOP` under `JOURNALS/{journal}`.
pub const STOP: &str = "stop";
/// A journal's vectors for search by meaning, under `JOURNALS/{journal}`:
/// `VECTORS` lists them (`VectorsInfo`), `VECTORS/{date}` is a day's file,
/// `POST VECTORS/QUERY` (`QueryText`) embeds a query (`QueryVector`).
pub const VECTORS: &str = "vectors";
pub const QUERY: &str = "query";

/// A search's answer (docs/epics/search-answers.md, ASK-4), under
/// `JOURNALS/{journal}`: `POST SEARCH/ANSWER` (`SearchAsk`) has the
/// conversation model read the results a device shows and say the answer
/// to what was searched, if they hold it (`SearchAnswer`).
pub const SEARCH: &str = "search";
pub const ANSWER: &str = "answer";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAsk {
    /// What was typed in the search box.
    pub query: String,
    /// The device's day and time, `2026-12-12 Sat 00:41`: what "latest"
    /// and "next week" are counted from.
    pub now: String,
    /// The results the device shows, in their order: no text, the pod
    /// reads each from its own copy of the journal.
    pub shown: Vec<Shown>,
}

/// A result a device shows, by where it is in the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "in", rename_all = "lowercase")]
pub enum Shown {
    /// An entry, a section or the free text of a day, as a search's
    /// result names it (`search::Found`).
    Day { date: String, kind: crate::search::Kind, ordinal: u64 },
    /// A section of a note's document by its line, or the note itself (0).
    Note { note: String, line: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAnswer {
    /// The answer in markdown, its links to the logs and notes it was read
    /// from written by the pod; `None` when the results don't answer.
    pub answer: Option<String>,
}

/// What the pod has for search by meaning.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct VectorsInfo {
    /// Its model's profile id; `None` if it has no model.
    pub model: Option<String>,
    /// Every day has its vectors.
    pub complete: bool,
    /// The days with vectors, each with a tag that changes with its file.
    pub days: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryText {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryVector {
    /// The model that embedded it.
    pub model: String,
    /// A unit vector.
    pub vector: Vec<f32>,
    /// The notes' sections nearest to it (TOP-7): devices don't copy the
    /// notes' vectors. Empty from a pod from before.
    #[serde(default)]
    pub notes: Vec<crate::search::meaning::NoteHit>,
}

/// A journal's notes (docs/epics/done/topics.md), under `JOURNALS/{journal}`:
/// `POST NOTES/CHECK` (`NoteText`) has the agent name a new note from
/// the words it starts from (`NoteCheck`).
pub const NOTES: &str = "notes";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteText {
    /// A log, or a name I typed (TC-4); `description` from an app of before.
    #[serde(alias = "description")]
    pub words: String,
}

/// `POST NOTES/MERGE` (`NoteName`): the agent folds the note's New into
/// its document (`NoteMerged`); `POST NOTES/UNDO` (`NoteName`) puts back
/// the document from before its last merge (TOP-4).
pub const MERGE: &str = "merge";
pub const UNDO: &str = "undo";
/// Whether a note's last merge can still be undone (`NoteLast`).
pub const LAST_MERGE: &str = "last-merge";
/// `POST NOTES/SUMMARY` (`NoteName`): the note's summary written again
/// now, at my asking (`NoteSummary`).
pub const SUMMARY: &str = "summary";
/// `POST NOTES/LINE` (`NoteLine`): whose the note's line is, the
/// agent's or mine (TC-9), as a `NoteSummary`: `agent`, `mine`, or `none`.
pub const LINE: &str = "line";
pub const PLANS: &str = "plans";
/// `POST NOTES/HISTORY` (`NoteName`): the note's document as it was,
/// the last `NoteHistory::days` days (`NoteHistory`); `POST
/// NOTES/VERSION` (`NoteRev`): one of them (`NoteVersion`).
pub const HISTORY: &str = "history";
pub const VERSION: &str = "version";
/// `POST NOTES/CHANGES` (`NoteName`): what changed the note's document,
/// and from where, the newest first (`NoteChanges`; docs/epics/note-threads.md).
pub const CHANGES: &str = "changes";
/// A note shared by a link (docs/epics/share-note.md). `POST NOTES/SHARE`
/// (`ShareAsk`): the share a device had made at the control plane, for the
/// pod to keep and publish now; `POST NOTES/SHARE_DESCRIBE`
/// (`ShareDescribe`): its description changed, the page written again;
/// `POST NOTES/SHARE_STATE` (`NoteName`): what the pod shares of the note;
/// `POST NOTES/SHARE_STOP` (`NoteName`): the share stopped at the control
/// plane and forgotten. Each answers a `ShareState`.
pub const SHARE: &str = "share";
pub const SHARE_DESCRIBE: &str = "share-describe";
pub const SHARE_STATE: &str = "share-state";
pub const SHARE_STOP: &str = "share-stop";
/// `GET NOTES/SHARES`: every note the journal shares (`ShareList`).
pub const SHARES: &str = "shares";
/// The kind of a share's refusal, its words written for the person.
pub const SHARE_REFUSED: &str = "share";
/// `POST NOTES/ROUTE` (`NoteRoute`): one thread routed now, to the
/// notes the agent finds it fits (`NoteRouted`).
pub const ROUTE: &str = "route";

/// `POST NOTES/KEEP` and `POST NOTES/DROP` (`NoteProposal`): a log
/// the agent proposed (`proposals`), kept (the log goes into the note's
/// New with its line) or dropped (a wrong match). Answers whether the
/// proposal was still waiting.
pub const KEEP: &str = "keep";
pub const DROP: &str = "drop";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteProposal {
    /// The note's file name.
    pub note: String,
    /// The log, as a day link: `2026-11-08.md#12:40`.
    pub thread: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRoute {
    /// The thread's entry, as a day link: `2026-11-08.md#12:40`.
    pub target: String,
}

/// `POST NOTES/TAKE-OUT` (`NoteTakeOut`): a log taken out of a note,
/// what was merged from it too; answers whether it was in the note.
pub const TAKE_OUT: &str = "take-out";

/// A journal's workflows (epics/done/agent-workflows.md, WF-8), under
/// `JOURNALS/{journal}`: `GET WORKFLOWS` (`Workflows`) lists those not
/// finished and those finished in the last 30 days; `POST
/// WORKFLOWS/{id}` (`WorkflowAct`) does what a plan's button does, for a
/// workflow whose thread is elsewhere or gone.
pub const WORKFLOWS: &str = "workflows";
/// Files for the agent (docs/epics/done/uploads.md). `POST UPLOADS?name=` with
/// the file's bytes keeps it on the pod (`uploads::Upload`), or refuses it
/// (`UPLOAD_REFUSED`); `GET UPLOADS` lists the ones kept (`Uploads`);
/// `DELETE UPLOADS/{id}` deletes one.
pub const UPLOADS: &str = "uploads";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Uploads {
    pub uploads: Vec<crate::uploads::Upload>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Workflows {
    /// Not finished, oldest first.
    pub active: Vec<WorkflowSummary>,
    /// Finished in the last 30 days, latest first.
    pub done: Vec<WorkflowSummary>,
}

/// One workflow as the manager shows it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowSummary {
    pub id: String,
    pub title: String,
    /// What I asked, in my words.
    pub asked: String,
    /// `planned`, `queued`, `running`, `waiting`, `paused` or `finished`.
    pub status: String,
    /// Its thread or its plan's post is gone.
    pub orphaned: bool,
    /// When orphaned, where it went, said plainly: `Thread deleted`,
    /// `Its thread on Car is gone`; empty otherwise.
    #[serde(default)]
    pub gone: String,
    /// Where it was asked for: words and a link target the app opens
    /// (`2026-11-09.md#12:28`, `notes/Kotor%20trip.md`); `None` when gone.
    pub from: Option<WorkflowLink>,
    pub steps: Vec<WorkflowStep>,
    /// Why it stopped, how it ended, or what it waits behind.
    pub note: String,
    pub made: String,
    pub ended: Option<String>,
    /// The words of the buttons it has now (`wf-start`, `wf-cancel`, …).
    pub actions: Vec<String>,
    /// What Cancel would do, one line per change, built from the steps'
    /// undos (empty: nothing to put back).
    pub undoes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowLink {
    pub label: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowStep {
    pub says: String,
    /// `to_do`, `waits_for_me`, `done`, `failed`, `undone` or `dropped`.
    pub state: String,
    /// Why it failed, for a step that did.
    pub result: String,
    /// For a step waiting for me: each page and how many changes wait there.
    pub waits: Vec<WorkflowWait>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowWait {
    pub title: String,
    /// The note's page: `notes/Kotor%20trip.md`.
    pub target: String,
    pub left: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowAct {
    /// A button's word: `wf-start`, `wf-cancel`, `wf-check`, `wf-resume`, `wf-keep`.
    pub word: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteTakeOut {
    pub name: String,
    pub target: String,
}

/// What routing a thread now did.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NoteRouted {
    /// The notes it was put in, in New.
    pub added: Vec<String>,
    /// The notes whose document links it already (epic links: not one it
    /// only waits in, in New, which is a proposal).
    pub already: Vec<String>,
    /// Of those, the ones it went back to New in as an update: it grew since it was merged.
    pub updated: Vec<String>,
}

/// `POST ARTICLES/KEEP` (`ArticleAsk`): the page at an address kept as an
/// article at my asking, "Read here" (epic `reader.md`): its name, or why
/// it can't be read here (`ArticleKept`). A page I ask for is kept if it
/// has text at all, whatever the judge of my own links would say.
pub const ARTICLES: &str = "articles";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArticleAsk {
    pub url: String,
}

/// The article's name, kept now or before; or `why` not, in words for me.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArticleKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteName {
    pub name: String,
}

/// A share made at the control plane, handed to the pod.
#[derive(Clone, Serialize, Deserialize)]
pub struct ShareAsk {
    pub name: String,
    pub id: String,
    /// What the pod writes the share's page with.
    pub token: String,
    pub link: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareDescribe {
    pub name: String,
    pub description: String,
}

/// What the pod shares of a note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareState {
    /// Whether this pod can share a note at all (it has a control plane).
    pub offered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    pub link: String,
    pub description: String,
    /// When the page was last written, in Unix seconds; none if it never
    /// was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<u64>,
    /// Why the page as the note is now couldn't be written, if it
    /// couldn't: the link shows the page from before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// Every note a journal shares on the web: what I look over to see that
/// nothing is shared that I forgot (the developer, 2026-12-20).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareList {
    /// Whether this pod can share a note at all.
    pub offered: bool,
    /// The oldest share first.
    #[serde(default)]
    pub shares: Vec<SharedNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedNote {
    /// The note's file's name.
    pub name: String,
    /// Its title, where the device that asks has its file; else its name.
    #[serde(default)]
    pub title: String,
    #[serde(flatten)]
    pub shared: Shared,
}

/// A note's document as it was: its earlier versions, the newest first,
/// without the one it has now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NoteHistory {
    pub versions: Vec<NotePast>,
    /// How many days back it goes.
    pub days: u64,
}

/// One earlier version of a note's document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotePast {
    /// The journal's rev that wrote it: what `NoteRev` asks for.
    pub rev: u64,
    /// When it was written, Unix seconds.
    pub at: u64,
    /// The agent wrote it (a merge, an approved change); else I did.
    pub agent: bool,
    /// Where the change it holds was asked for, when the pod knows
    /// (docs/epics/note-threads.md, NT-4): a thread under the note, a
    /// thread on a day, or a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<NoteFrom>,
}

/// Where a change to a note's document came from: `thread` (under the
/// note), `day` (a thread on a day) or `merge`, its first words, and a link
/// the app opens (`notes/Kotor%20trip/threads.md#2026-11-30T12:31`,
/// `2026-11-30.md#12:31`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteFrom {
    pub kind: String,
    pub label: String,
    pub target: String,
}

/// A note's last merge, while Undo would still put it back: for the Undo on
/// the note's page after a merge that wasn't pressed on this device (the
/// agent's `merge_note`, another device's).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NoteLast {
    pub last: Option<NoteLastMerge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteLastMerge {
    /// When it was written, in seconds since 1970.
    pub at: u64,
    /// How many logs went in; `None` for a merge of before this was kept.
    pub merged: Option<usize>,
    /// A merged log's take-out, not a merge.
    #[serde(default)]
    pub took_out: bool,
}

/// What changed a note's document, the newest first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NoteChanges {
    pub changes: Vec<NoteChange>,
}

/// One change that landed in a note's document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteChange {
    /// When it landed, Unix seconds.
    pub at: u64,
    /// `thread`, `day` or `merge` (`NoteFrom`).
    pub kind: String,
    pub label: String,
    pub target: String,
    /// The creation time of the entry it was asked in, as its marker has it.
    pub entry: String,
    /// The note's file's rev before it: History's version from before the
    /// change is the newest up to this.
    pub before: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRev {
    pub name: String,
    pub rev: u64,
}

/// A note's document at an earlier version, as the editor shows a
/// document: without the front matter and New.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteVersion {
    pub document: String,
    /// Its paragraphs the document doesn't have now, as 1-based inclusive
    /// line ranges: what was changed or taken out since.
    pub gone: Vec<(usize, usize)>,
}

/// `POST NOTES/MERGE`: the note, and how I want this merge done, in my
/// words, this once (TOP-10; empty for none).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteMergeAsk {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The logs of New to merge, by target (`2026-11-08.md#12:40`); empty
    /// for all of them (2026-11-12: a log is merged from its own card).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<String>,
    /// How I want one log folded in, by its target, this once.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub notes: std::collections::BTreeMap<String, String>,
}

/// `POST NOTES/PLANS` (`NoteName`): per log waiting in the note's New,
/// by target, the agent's line on how it would fold it in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NotePlans {
    pub plans: std::collections::BTreeMap<String, String>,
    /// Per update waiting there, how many of its thread's posts were
    /// merged before: the card shows those after.
    #[serde(default)]
    pub merged: std::collections::BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteMerged {
    /// How many logs went into the document.
    pub merged: usize,
    /// How many the model left out: they wait in New, marked.
    #[serde(default)]
    pub left_out: usize,
    /// The logs that went in, by target: what "say how" merges again.
    #[serde(default)]
    pub logs: Vec<String>,
}

/// What a summary written at my asking came to: `written`, `suggested`,
/// `unchanged`, `waiting`, `busy` or `empty`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteSummary {
    pub outcome: String,
}

/// `POST NOTES/LINE`: the note; with `hand_back`, its line, mine until
/// now, becomes the agent's to keep, as it stands.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteLine {
    pub name: String,
    #[serde(default)]
    pub hand_back: bool,
}

/// The agent's name for a new note (TC-4).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteCheck {
    /// A short title for it.
    pub title: String,
    /// Empty since topics-by-content (a note has no description to
    /// narrow); kept for an app from before.
    #[serde(default)]
    pub narrower: Vec<String>,
}

/// Error kinds of the journals and pairing routes.
pub const EXISTS: &str = "exists";
pub const WRONG_JOURNAL: &str = "wrong_journal";
/// Another journal on the pod has that name (making one, or renaming).
pub const NAME_TAKEN: &str = "name_taken";
/// A request the pod refused as wrong: for a file, one it doesn't take,
/// such as a reminder list sent to a pod from before reminders.
pub const INVALID: &str = "invalid";
/// A file larger than the pod takes (`413`): a private pod takes 24 MB at
/// most (docs/epics/private-pod-memory.md, PM-4). The message says both sizes.
pub const TOO_LARGE: &str = "too_large";
/// No room left for the file (`507`): the pod's lasting copy is at what
/// its account may keep, or its text at what a sandbox's memory holds
/// (docs/epics/beta-seeded-key.md, LIMIT-5). The message says which.
pub const FULL: &str = "full";
/// A private pod's session is ending: it takes no more requests, and the
/// next session is another sandbox (`503`).
pub const ENDING: &str = "ending";
/// The pod has a model for search by meaning but it can't embed now (not
/// running, killed, or failing: `503`); search by words goes on. A pod
/// with no model at all answers `404` instead.
pub const MODEL: &str = "model";
pub const BAD_CODE: &str = "bad_code";
/// The pod refused the device's token: its access was removed.
pub const UNAUTHORIZED: &str = "unauthorized";
/// The device's access was removed when the pod's password was replaced on
/// another device (401): it comes back by the new code.
pub const REMOVED: &str = "removed";
/// The storage routes' refusals, with a reason for people.
pub const STORAGE_REFUSED: &str = "storage";
/// The error kind when Gmail isn't connected as asked: Google refused the
/// sign-in, or what was given isn't an account; the message says why.
pub const MAIL_REFUSED: &str = "mail";
/// The agent's routes' refusals, with a reason for people.
pub const AGENT_REFUSED: &str = "agent";
/// A file for the agent the pod doesn't take (its kind, its size, a zip over its limits): `422` with the reason.
pub const UPLOAD_REFUSED: &str = "upload";

/// A journal on the pod.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JournalInfo {
    pub id: String,
    pub name: String,
    pub rev: u64,
}

/// A journal to make on the pod: `id` for one born on a device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewJournal {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairingCode {
    /// As shown: `XXXX-XXXX`.
    pub code: String,
    /// How long it is good for.
    pub minutes: u64,
}

/// A device pairing: the code, and the name it asks to be known by.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pair {
    pub code: String,
    pub device: String,
    /// On a hosted pod, the session's ticket (`attest::meter::Ticket`):
    /// a wrong code with it counts against the owner's devices, not with
    /// strangers' tries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
}

/// The device's token, and the name the pod gave it (a number added if
/// the name was taken).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Paired {
    pub token: String,
    pub device: String,
}

/// One revision counter for the whole journal, raised on every change; a
/// file's rev is the journal's rev at its last change.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Listing {
    pub rev: u64,
    pub files: Vec<FileInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileInfo {
    pub path: String,
    pub rev: u64,
    /// Of the content, hex; of the last content for a deleted file.
    pub sha256: String,
    pub size: u64,
    /// Deleted at `rev`: devices delete their copy too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// The header naming the hash of the version an upload was changed from.
pub const BASE: &str = "todayd-base";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stored {
    pub rev: u64,
    /// Merged with the pod's copy: what was stored isn't what was sent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
}

/// The `412` bodies' kinds: the pod's copy isn't the version named, or it
/// is and the base to merge from is gone.
pub const MOVED: &str = "moved";
pub const BASE_MISSING: &str = "base_missing";

/// The `412` body: the pod's current rev of the file, `None` if it has none.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Moved {
    pub kind: String,
    pub message: String,
    pub rev: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
}

/// What the events WebSocket sends: the journal's rev now.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Changed {
    pub rev: u64,
}

/// What the events WebSocket sends: the journal's rev, a run's event, or
/// the agent's answers (AGT-3). A device that knows none of them skips it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Pushed {
    Changed(Changed),
    Run { run: RunEvent },
    /// Every answer shown now, in place of those a device has.
    Answers { answers: Vec<ThreadAnswer> },
    Answer { answer: ThreadAnswer },
    /// A private pod's session ended (`{"ended": true}`): the pod stopped,
    /// and the app opens no other until I do something.
    Ended { ended: bool },
}

/// The agent's answer in one thread, as it is written (AGT-3). The thread
/// is today's entry at `entry` (its place among the day's entries) created
/// at `created`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadAnswer {
    pub date: String,
    pub entry: usize,
    pub created: String,
    #[serde(flatten)]
    pub state: AnswerState,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum AnswerState {
    /// Being written: its replies so far (an answer may be several), to go
    /// after the thread's `post` (its entry's text, 0, or its reply
    /// `post - 1`): the one its request ends in, with any follow-up after.
    Writing {
        replies: Vec<String>,
        #[serde(default)]
        post: usize,
        /// What its tools did so far, in words (`read Tue, Oct 4`), AGT-6.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tools: Vec<String>,
        /// Thinking now (before its text or between tools): the latest line
        /// of its thinking's summary, empty until one comes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thinking: Option<String>,
        /// It answers a request of mine, so I can stop it (`…/STOP`); not
        /// what the agent does by itself in a thread (a link's summary).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stop: bool,
    },
    /// Written into the day, which the next sync brings.
    Written,
    /// Nothing to show: it passed, or was superseded, or asked again.
    Ended,
    /// It failed, and nothing was written: why, in plain words. `instead`:
    /// the provider whose key of my own failed, when Todayd's can be used in
    /// its place (docs/epics/beta-credits.md, CRED-5), for "Use Todayd's
    /// instead"; never used by itself.
    Failed {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead: Option<String>,
    },
}

/// A failed request to ask again (`POST …/days/{date}/AGAIN`), or an
/// answer under way to stop (`…/STOP`): its thread.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AskAgain {
    pub entry: usize,
    pub created: String,
    /// The note whose thread it is, sent to `NOTES/AGAIN` and `NOTES/STOP`:
    /// a note's threads have a path for a key (`notes::threads_key`),
    /// which is no one part of an address. Until 2026-12-07 it went as
    /// the `{date}`, and the pod answered 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The answer to a refresh: the pod's id of the run.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunStarted {
    pub run_id: u64,
}

/// A journal's tool secrets on the pod, by their key in secrets.json.
/// `rev`: the journal's rev after the call.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Secrets {
    pub rev: u64,
    pub secrets: BTreeMap<String, Saved>,
}

/// A secret as last saved, on whichever device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Saved {
    /// `None`: removed.
    pub value: Option<String>,
    /// UTC, RFC 3339 with milliseconds, so the text sorts by time.
    pub saved_at: String,
    /// The device it was saved on.
    pub by: String,
}

/// Content hashes: what a device asks about, or those the pod never had.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hashes {
    pub hashes: Vec<String>,
}

/// A secret saved on a device since its last sync.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecretChange {
    pub key: String,
    pub value: Option<String>,
    pub saved_at: String,
}

/// Where the pod keeps a journal besides itself (`GET …/storage`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageInfo {
    pub connected: bool,
    /// The pod only exports to it, when asked (`POST …/storage/export`):
    /// nothing goes there by itself and nothing comes from it. A pod that
    /// keeps its journals in an object store (private-pod-store, PP-B2).
    /// `reached` is then the last export, and `syncing` one running.
    #[serde(default)]
    pub export_only: bool,
    /// Where, in a few words: `github.com/me/journal`, `the folder /backup`.
    #[serde(default)]
    pub place: String,
    /// A git repo: the pod's deploy key for it, to add there, and the page
    /// to add it on (GitHub only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_page: Option<String>,
    /// When a sync last reached the storage, the pod's local
    /// `YYYY-MM-DD HH:MM`; `None`: not yet (for a git repo, most likely
    /// waiting for its deploy key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<String>,
    /// A check has passed since it was connected: the first sync follows
    /// by itself.
    #[serde(default)]
    pub checked: bool,
    /// A sync with the storage is running now.
    #[serde(default)]
    pub syncing: bool,
    /// Why the last sync failed, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_since: Option<String>,
    /// Files the last sync held back, each as "path: reason".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
    /// Export only: what the journal has that the last export didn't send
    /// (new, changed or deleted since), by kind; `None` before the pod
    /// knows what an export sent (none yet on this connection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// Export only: how far the export running now is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

/// What waits for the next export, in files: days, notes (a note's
/// document and threads count once), images, and the rest (reminder
/// lists, memory, settings).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pending {
    pub days: u64,
    /// `topics` from a pod built before notes had this name (2026-11-30: the app read no status from
    /// one, and the export row was gone with no word).
    #[serde(alias = "topics")]
    pub notes: u64,
    pub images: u64,
    pub other: u64,
}

/// An export's progress: `step` is `checking` (the journal's files against
/// the repo's, `done` of `total`), `images` (sent to Git LFS, `done` of
/// `total`) or `saving` (the commit and push).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Progress {
    pub step: String,
    pub done: u64,
    pub total: u64,
}

/// A journal's Gmail, under `JOURNALS/{journal}` (docs/epics/gmail.md).
pub const MAIL: &str = "mail";

/// The journal's Gmail as its pod has it (`GET …/mail`). The app password
/// is the pod's alone: no answer carries it, and no device keeps it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MailInfo {
    /// An app password is saved: the agent can read this account's mail.
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The label the agent is held to; all mail without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<String>,
}

/// An account to read (`PUT …/mail`). The pod signs in before it keeps
/// anything. Without `password`, the one saved stays, for a change of the
/// label alone.
#[derive(Clone, Serialize, Deserialize)]
pub struct ConnectMail {
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<String>,
}

/// A git repo to keep a journal in (`PUT …/storage`): its address as a
/// person gives it (`github.com/me/journal`, an `https://` or SSH address).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectStorage {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// A restore from a git repo (`POST RESTORE`): the journal made, or the
/// key to add to the repo first.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Restore {
    /// The journal made from the repo, kept in it from now on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal: Option<JournalInfo>,
    /// The repo, in a few words: `github.com/me/journal`.
    #[serde(default)]
    pub place: String,
    /// Until the repo takes it: the pod's deploy key, the page to add it on
    /// (GitHub only), and why the pod can't read the repo yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

/// A provider's key as devices know it: whose, and whether it is saved.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyInfo {
    /// `anthropic` or `google`.
    pub provider: String,
    /// The provider's name for people.
    pub name: String,
    pub has_key: bool,
    /// The key is Todayd's, not mine (docs/epics/beta-credits.md, CRED-1).
    #[serde(default)]
    pub todayds: bool,
}

/// The pod's agent (`GET AGENT`). Its key never leaves the pod: only
/// whether it has one.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentInfo {
    /// Someone named it; until then `name` is the name offered.
    pub named: bool,
    /// Its id in reply markers (`by a1`), fixed when it is named.
    pub id: String,
    pub name: String,
    /// The character I described for it; empty: its name's.
    #[serde(default)]
    pub character: String,
    /// The LLM's provider (`anthropic`) and models: `model` for reasoning
    /// (answers that use tools), `chat_model` for conversation (replies
    /// that need none); the same model unless both are picked.
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub chat_model: String,
    /// In the answer to the change that named it first, on a new pod:
    /// its one journal was given the welcome's lessons, seven jobs on the
    /// next mornings (beta-first-start.md, "The lessons").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lessons: bool,
    /// The models it can be given for reasoning, the one in use among
    /// them; "Recommended" first, labelled with the model it stands for,
    /// which isn't listed again (the developer, 2026-12-01).
    #[serde(default)]
    pub models: Vec<ModelChoice>,
    /// The same for conversation; empty from a pod before 2026-12-01,
    /// whose `models` were for both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat_models: Vec<ModelChoice>,
    /// The decision model, for quick yes/no calls (how hard a research's
    /// answer should think); empty: none, and nothing is decided.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decision_model: String,
    /// A decision model is always used (on Todayd's keys): no None.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decision_required: bool,
    /// The decision models it can be given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decision_models: Vec<ModelChoice>,
    /// Every key its models need is saved.
    pub has_key: bool,
    /// The keys its models need, one per provider, the reasoning model's
    /// first: two when the two models are of different providers. A
    /// decision model's provider comes last; `has_key` doesn't count it
    /// (without its key nothing is decided, and the agent still answers).
    #[serde(default)]
    pub keys: Vec<KeyInfo>,
    /// The web skill's search key (Brave's) is saved on the pod.
    #[serde(default)]
    pub has_search_key: bool,
    /// The search key is Todayd's, not mine.
    #[serde(default)]
    pub search_todayds: bool,
    /// The pod has a key for X's API, Todayd's or mine saved: a long
    /// post on X is read whole with it.
    #[serde(default)]
    pub has_x_key: bool,
    /// X's key is Todayd's, not mine.
    #[serde(default)]
    pub x_todayds: bool,
    /// The pod is offered Todayd's keys (a hosted pod): each provider may
    /// be Todayd's or mine.
    #[serde(default)]
    pub offers_todayds: bool,
    /// What "Recommended" (`recommended` as a model) is now, for each model.
    #[serde(default)]
    pub recommended: Recommended,
    /// The models' costs are said in credits: some of them are on
    /// todayd's keys.
    #[serde(default)]
    pub in_credits: bool,
    /// The last check of the backend, since the model or key last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<AgentCheck>,
    /// In the answer to a change only: the models picked that the change
    /// put back to Recommended, by name, since Todayd's credits don't have
    /// them (a provider moved to Todayd's keys, CRED-5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to_recommended: Vec<String>,
    pub cost: AgentCost,
    /// What of it has a switch: the tools that reach beyond the journal
    /// (the web, Python), and its skills. Everything is on until turned off.
    #[serde(default)]
    pub skills: Vec<SkillInfo>,
}

/// The models "Recommended" stands for now, by their names (docs/epics/
/// beta-credits.md, CRED-2): Todayd's defaults on Todayd's keys, the pod's
/// own otherwise. Empty: none (a decision model, off Todayd's keys).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Recommended {
    pub model: String,
    pub chat_model: String,
    pub decision_model: String,
}

/// One of the agent's skills, for settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub title: String,
    /// When the agent uses it, as its file says.
    pub description: String,
    /// Its switch. A skill that is on may still be unavailable (`needs`).
    pub on: bool,
    /// A group of tools with a switch (the web, Python), not a skill.
    #[serde(default)]
    pub tool: bool,
    /// For a skill: the switched-off tools it can't do without, by their
    /// title ("Search the web"). It isn't offered until they are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    /// For people, with its price: `Claude Opus 5.5 ($4 / $20)`.
    pub label: String,
}

/// How a check of the backend went.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentCheck {
    /// The pod's local `YYYY-MM-DD HH:MM`.
    pub time: String,
    /// What the agent said, if it answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// Why it didn't, in plain words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The provider whose key of my own failed, when Todayd's can be used
    /// in its place (`AnswerState::Failed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
}

/// What the agent's calls to its model have cost, in US dollars, by the
/// pod's local date.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentCost {
    pub today: f64,
    pub month: f64,
    /// todayd's credits, on a pod that counts them, once the control plane
    /// has said (the first run on Todayd's keys of a session): CRED-4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<CreditsLeft>,
}

/// The account's credits left and what it was granted in all.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct CreditsLeft {
    pub left: f64,
    pub granted: f64,
}

/// What the agent's calls cost over the last `days` days (1: today), by
/// the pod's local date, from its record of every call (`usage.jsonl`):
/// by feature, by journal, and the items that cost the most (a thread, a
/// note, a day, an image). Calls recorded before journals and items were
/// kept (2026-11-08) count under no journal and no item.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageReport {
    pub days: u32,
    /// The first day counted, `YYYY-MM-DD`.
    pub from: String,
    pub calls: u64,
    pub usd: f64,
    /// Of `usd`, what calls stopped or failed midway cost (estimated).
    pub stopped_usd: f64,
    /// What calls on Todayd's keys cost in its credits (CRED-8).
    #[serde(default)]
    pub credits: f64,
    /// Of `usd`, what calls on my own keys cost: the rest is in `credits`.
    #[serde(default)]
    pub own_usd: f64,
    pub features: Vec<UsageRow>,
    pub journals: Vec<UsageRow>,
    /// The items that cost the most, at most 15: "journal · item".
    pub items: Vec<UsageRow>,
}

/// One row of a `UsageReport`, costliest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct UsageRow {
    pub name: String,
    pub calls: u64,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub usd: f64,
    /// Calls stopped or failed midway.
    pub stopped: u64,
    /// In Todayd's credits, the calls on its keys (CRED-8).
    #[serde(default)]
    pub credits: f64,
    /// Of `usd`, the calls on my own keys.
    #[serde(default)]
    pub own_usd: f64,
}

/// A change to the agent (`PUT AGENT`): only what is given changes. An
/// empty key removes it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The character I describe; empty brings back its name's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The conversation model (`AgentInfo::chat_model`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_model: Option<String>,
    /// The decision model (`AgentInfo::decision_model`); empty for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Whose key `key` is (`KeyInfo::provider`); the reasoning model's
    /// provider's when not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_provider: Option<String>,
    /// The web skill's search key; empty removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_key: Option<String>,
    /// My key for X's API (a bearer token); empty removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_key: Option<String>,
    /// Where a provider's key comes from, by provider (`anthropic`,
    /// `google`, `brave`, `x`): `todayd` or `own` (docs/epics/beta-credits.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_sources: Option<std::collections::BTreeMap<String, String>>,
    /// Skills turned on or off, by name; the others stay as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<std::collections::BTreeMap<String, bool>>,
}

/// A device wakes the pod for a job due (`POST /v1/wake`,
/// docs/epics/app-driven-jobs.md, WAKE-1): each journal's jobs are looked
/// at now, and the answer waits up to `wait_secs` for the runs it took up.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct WakeAsk {
    pub wait_secs: u64,
}

/// What a wake found: by journal, the jobs taken up and those of them that
/// posted; `finished` once every run taken up has ended.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Woken {
    pub journals: Vec<WokenJournal>,
    pub finished: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WokenJournal {
    pub id: String,
    /// The jobs taken up, by their words.
    pub taken: Vec<String>,
    /// Of those, the ones that posted (not `[no reply]`).
    pub posted: Vec<String>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rooms_percent_is_100_only_when_nothing_more_fits() {
        use super::Room;
        let of = |used, room| Room { used, room }.percent();
        assert_eq!(of(Some(535), Some(5000)), Some(10));
        assert_eq!(of(Some(4999), Some(5000)), Some(99));
        assert_eq!(of(Some(5000), Some(5000)), Some(100));
        assert_eq!(of(Some(6000), Some(5000)), Some(120));
        assert_eq!((of(None, Some(5000)), of(Some(1), None)), (None, None));
        // As the app says it: fine, nearly full from 90%, full.
        use super::RoomLevel::{Fine, Full, Nearly};
        let said = |used: u64, room: u64| Room { used: Some(used), room: Some(room) }.said().map(|s| (s.words, s.percent, s.level)).unwrap();
        assert_eq!(said(535 << 20, 5 << 30), ("535 MB of 5 GB".into(), 10, Fine));
        assert_eq!(said(9 << 29, (5 << 30) - 23_000), ("4.5 GB of 5 GB".into(), 90, Nearly));
        assert_eq!(said(5 << 30, 5 << 30), ("5 GB of 5 GB".into(), 100, Full));
        assert_eq!(Room { used: None, room: Some(5 << 30) }.said(), None);
    }

    use super::*;

    #[test]
    fn a_storage_answer_from_a_pod_before_the_rename_is_still_read() {
        let old = r#"{"connected":true,"export_only":true,"place":"github.com/me/journal","pending":{"days":3,"topics":1,"images":12,"other":0}}"#;
        let info: StorageInfo = serde_json::from_str(old).unwrap();
        assert_eq!(info.pending, Some(Pending { days: 3, notes: 1, images: 12, other: 0 }));
        let new = r#"{"connected":true,"pending":{"days":0,"notes":2,"images":0,"other":0}}"#;
        assert_eq!(serde_json::from_str::<StorageInfo>(new).unwrap().pending.unwrap().notes, 2);
    }
}
