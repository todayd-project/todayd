# Epic: Pod and sync

Status: done (created 2026-10-24; open questions settled the same day; SYNC-1 to SYNC-7 done by 2026-10-25). The first of three epics agreed that day: (1) the pod and sync between devices, (2) the Android app, built with Tauri 2 from this codebase, (3) the apps working together through the pod. The AI agent runs in the pod, so the agent features (the day subtitle, agent plugins) come after these.

## Goal

My days are on every device I write on, as the same plain markdown files, and I never lose what I wrote on one of them. A small service I run myself, my pod, keeps the devices in step. It is also where the AI agent will run later, working on the same files, so the iOS and Android apps can use it too.

How sync works now, every case in one place: `areas/sync.md`. This file keeps the stories, designs and reasons.

Use cases covered (`use-cases.md`, "Next"): Keep my days on all my devices; Write on two devices at once. Related backlog items: Notice edits made elsewhere (needed here for the open day), Choose where my notes live (the pod's own disk only, for now).

## Out of scope

- The Android and iOS apps (epics 2 and 3). This epic is tested with two desktops.
- The AI agent, and any agent skills in the pod.
- Storage plugins (Dropbox, Google Drive, S3): the pod keeps the files on its own disk.
- Several people on one pod.
- Posting to today over HTTP and phone shares, though the pod's API should leave room for them.
- Kubernetes: the pod is a Docker image (see `decisions.md`).

## Stories

One story per user journey. Status values: done, partly done, to do.

### SYNC-1 One core, shared by the app and the pod

Status: done (2026-10-24)

The journey: nothing changes for me. This is the refactor that comes first: the Rust that knows about days, templates and plugins moves out of the Tauri app into a crate the app and the pod both build on.

Done when:

- A Cargo workspace with a core crate (the day log format, the journal's file access, settings, templates, the runner and plugins) and the Tauri app on top of it. Desktop-only parts (window, menu, spelling, this computer's preferences and secrets) stay in the app.
- The core has no Tauri types; what the runner emits goes through a small trait, which the app implements with Tauri events.
- Every test still passes, and the app works as before.
- `architecture.md` shows the new layout and which side each part belongs to.

Built (2026-10-24): a workspace at the repo root with `core/` (`todayd-core`) and `src-tauri/`; the files moved as they were, with only imports changed. Two differences from the plan above:

- What the runner emits goes through a callback (`runner::Emit`, an `Arc<dyn Fn(RunEvent)>`), which it already was, rather than a new trait: it has one method, and the pod can pass its own closure (to send runs over its WebSocket) just as the app does.
- `secrets.rs` is in the core, not the app: the plugins read secrets through it, and the pod holds secrets too (Q3). Where the file lives is still the caller's choice (the app's config folder), so this computer's secrets stay on this computer.

All 103 Rust tests pass, clippy is clean, and the app starts and opens its window as before.

### SYNC-2 Run my pod

Status: done (2026-10-24)

The journey: I start my pod with one Docker Compose command on a machine I own. It keeps a journal folder on a volume, as plain `.md` files I can read without todayd.

Done when:

- A Docker image and a Compose file; the pod's journal and its history live on volumes, apart from each other.
- The pod is a Rust HTTP server on the core crate. It answers a health check, and refuses requests without a valid device token.
- I can make a device token from the pod's command line (pairing in the apps comes in SYNC-3).
- How to run it, and how to reach it safely from outside, is written down.

Built (2026-10-24): `pod/` (`todayd-pod`, axum on the core crate), `pod/Dockerfile` and `pod/compose.yaml`; how it works, how to run it and how to reach it safely are in `areas/pod.md`. The journal and the data folder (devices now, history later) are separate volumes. `GET /health` is open; `/api/` needs a device token, made with `todayd-pod token add <name>` and kept hashed. Checked: 10 tests (tokens, the 401s, a token added while running), and the binary run by hand (health, a token let in and then refused once removed, a clean stop on SIGTERM). The image's build step was checked by building from only the files it copies, with `--locked`. The image was then built and run on this machine by the developer with `pod/start.sh` (healthy, a token made for this computer). Behind the VPN the build first stalled on downloads; it now builds on the host's network (`areas/pod.md`). `pod/start.sh`, `status.sh` and `stop.sh` run it here.

### SYNC-3 Connect this computer to my pod

Status: done (2026-10-24)

The journey: in settings I enter my pod's address and a token, and see that it is connected. The first sync joins my journal with the pod's: days only one side has are copied, and a day both have is merged.

Done when:

- Settings has the pod's address and token (the token in `secrets.json`, never in the journal), with the connection's state and the last sync.
- The first sync with an empty pod uploads the whole journal: days, attachments, settings and templates.
- A second computer connected to the same pod gets it all.
- Disconnecting leaves the files on this computer as they are.

#### Design (agreed 2026-10-24)

Drafted with the developer; the three open points are settled under "Decided" below.

The pod's API, per file with versions (Q1):

- `GET /api/v1/files`: every synced file as `{path, rev, sha256, size}`, and the pod's latest `rev`.
- `GET /api/v1/files/{path}`: its bytes, with its `rev` as the ETag.
- `PUT /api/v1/files/{path}`: new bytes, with `If-Match: "<rev>"` (the version this computer started from) or `If-None-Match: *` (a new file). If the pod's copy has moved on: `412` with the pod's current rev, and nothing written (SYNC-5 merges here instead). Bytes the pod already has are a no-op.
- One revision counter for the whole pod, raised on every change; a file's version is the rev of its last change. SYNC-4's "what changed since rev N" then comes almost free.
- Every version's content is kept by its hash in `data/history/`, with an index in `data/index.json`: the base text SYNC-5's three-way merge needs. The journal volume stays plain files.
- The pod rescans its journal before answering a list, so a file changed on the volume by hand gets a new rev (mtime and size are checked first, so unchanged files aren't hashed again).

What syncs (Q5): day files `YYYY-MM-DD.md` in the root, `.todayd.json`, everything under `.todayd/` and `attachments/`. Symlinks, hidden files and the app's temp files are skipped. The pod refuses any other path, and any with `..` or a symlink in it. One rule in the core, used by both sides.

On this computer:

- Sync state outside the journal: `~/.config/dev.todayd.app/sync/<journal-id>.json`, with the pod's address, the last sync's time and summary, and each file's `rev` and hash as last synced (the merge base). The token in `secrets.json`.
- Each sync compares, per file, this computer's copy, the version last synced and the pod's copy (SYNC-3's table, kept as designed; superseded by SYNC-4's deletions and SYNC-5's merge: the current rules are in `areas/sync.md`):

  | Case | Action |
  |---|---|
  | Same content on both sides | record it as synced |
  | Only here | upload |
  | Only on the pod | download |
  | Changed here only, since the last sync | upload |
  | Changed on the pod only | download |
  | On both, different, never synced; or changed on both | the pod's copy wins: downloaded, after this computer's copy is saved to a backup outside the journal (until SYNC-5 merges) |
  | Deleted on either side | not synced yet (built in SYNC-4) |

- A download is written only if the local file is still what the plan expected (re-hashed just before writing), and atomically; a file changed in the meantime waits for the next sync.
- If the open day is downloaded and has no unsaved edits, the editor reloads it. With unsaved edits it counts as changed here, so it isn't downloaded.
- A sync runs on Connect (the first sync), on "Sync now", and when the journal opens. Live sync within seconds is SYNC-4.

Settings, a "Pod" section:

- Not connected: the address (e.g. `https://pod.tailnet.ts.net`) and the token, and Connect, which checks the token with `GET /api/v1/device` before saving anything.
- Connected: "Connected to <address> as <device>", the last sync ("12:40: 3 sent, 5 received"), the files not synced and why; Sync now and Disconnect.
- Disconnect deletes only the sync state and the token; the files stay as they are.

Code: `core/src/sync/` (the path rule, scanning, a pure planning step where most tests go, the HTTP client, the state file), so the Android app gets it too. In the pod, a store module and the routes. The pod becomes a library plus a small binary, so an integration test can run a real pod against the core's client: two journals, the first upload, the second computer getting everything, a conflict left untouched.

Decided (2026-10-24, with the developer):

1. Conflicts before SYNC-5: the pod's copy wins. Leaving both untouched was the other option; the developer chose the simpler rule. So that no text is lost for good, this computer's copy is saved first to `~/.config/dev.todayd.app/sync/backups/<journal-id>/<time>/<path>`, and settings lists what was overwritten and where the copies are.
2. One pod per journal: another journal folder isn't connected until I connect it.
3. A first sync of two journals with content: the same rule as 1 (the pod's copy wins, the local copy backed up).

Built (2026-10-24), as designed above: `core/src/sync/` (the path rule and scan, the plan, the client, the state file, `sync::run`), the pod's store and file routes (`pod/src/store.rs`, `server.rs`; the pod is now a library and a binary), the app's `pod_*` commands (`src-tauri/src/pod.rs`) and the "Pod" section in settings. Checked by 22 new tests, among them `pod/tests/sync.rs`: a real pod on localhost with two journals (the second computer gets everything, changes go both ways, a change on both sides takes the pod's copy and backs this one up, the first sync of two full journals, a wrong token or address), and by running the pod binary with curl. Checked in the running app (2026-10-24) with the pod in Docker: this computer connected, and a second computer (`pod/computer-2.sh`, since renamed `pod/desktop-2.sh`: the app again, with config folders of its own under the git-ignored `computer-2/`, now `desktop-2/`, beside `pod/desktop.sh`) connected as `computer-2` and received all 14 files. A change going across and a change on both sides with its backup are covered by `pod/tests/sync.rs`; not yet clicked through.

Known gap, left for later (2026-10-24, with the developer): the pod's journal has no identity, so any folder can be joined to it, and the connection is kept by the folder's path. Wanted instead: each local journal folder belongs to one remote journal, and a new device's first start offers to connect to it (`use-cases.md`, "Start a new device from my journal"; epic `journals.md`, JRN-1).

### SYNC-4 My days follow me between computers

Status: done (built and checked in the running app, 2026-10-24)

The journey: I write on my desktop, then open my laptop: today's entries are there, and so are yesterday's edits and the images I pasted. If today is open on the laptop, the new entries appear in it without a reload.

Done when:

- A change saved on one device reaches the other within a few seconds while both are online.
- A day open in the editor takes in changes from the pod as an editor change, without losing what I am typing (the same need as an agent writing to an open file).
- Edits made outside Todayd (another editor, a script) are synced too.
- Attachments sync as whole files; deleted days and files are deleted on the other devices, and the pod's history keeps them.

To build in (2026-10-24, so the journals epic, `journals.md`, doesn't redo this work):

- The pod's routes name a journal: `/api/v1/journals/{journal}/…`, with the store's files (index, history) in a folder per journal and a revision counter per journal. One journal for now; JRN-2 adds more without changing the API. SYNC-3's `/api/v1/files` routes move there, and the live connection, "changed since rev N" and deletions are added there, so SYNC-5's merge is built on the final routes.
- The device's background syncer (file watcher, the pod's live connection) belongs to a connection, one journal on one pod, not to "the open journal". Whether journals that aren't open keep syncing (JRN-3 shows each one's state) is then a choice of policy rather than a rewrite; for SYNC-4, only the open journal's connection runs.

Built (2026-10-24):

- Routes: `/api/v1/journals/main/files…` and `/api/v1/journals/main/events` (`core/src/sync/api.rs`); a route naming another journal gets `404`. The pod's index and history moved to `data/journals/main/`; a SYNC-3 pod's data is moved there on start.
- Deletions: the pod keeps a deleted file in its index as deleted, at a new rev (`DELETE …/files/{path}` with `If-Match`, or the file gone from the volume); the history keeps its content. The plan (`core/src/sync/plan.rs`): deleted on one side and unchanged on the other is deleted there; deleted on one side and changed on the other keeps the change (sent again, or downloaded again); deleted on both is forgotten. A local file is deleted only if it is still the copy last synced (hashed again just before), and an attachments folder left empty goes with it. A file that can't be read is held, never taken for deleted. Two guards against a folder that isn't there: a device whose journal folder has no files at all deletes nothing on the pod, and the pod doesn't take an empty journal folder (an unmounted volume) as every file deleted.
- Live sync (`core/src/sync/live.rs`): the connection's loop syncs at start, when the journal folder changes (the `notify` crate; 0.5 s quiet, at most 3 s), when the pod's WebSocket sends a rev higher than the last sync's, and every 5 minutes. The WebSocket reconnects with a growing wait (2 s, growing to at most 10 s, 2026-10-25: 60 s left a returning pod unnoticed for up to a minute). The pod watches its own journal folder too, so a hand edit on the volume reaches devices at once. A device's own uploads advance its remembered rev, so their news brings no extra sync.
- Added 2026-10-25, at the developer's request: with a pod, the footer's save status says whether the open day has synced: "Synced" when its file is as last synced (`day_synced`: size and mtime against the sync state), else "Saved" while the live updates are connected (a sync follows within seconds) and "Saved locally" when they aren't. The live loop reports its WebSocket's state (`live::run`'s `on_link`, the app's `pod-link` event, `online` in `PodStatus`); a WebSocket silent for 75 s (the pod pings every 30 s) counts as lost. A separate "Pod connected / offline" indicator was tried and dropped the same day: the app works offline, so it was a distraction, and the word "pod" stays out of the footer.
- The app (`src-tauri/src/pod.rs`): `pod_start` (called when a journal opens) runs the loop for the open journal and stops any other; Connect starts it, Disconnect stops it. Every sync, live or "Sync now", ends with a `pod-synced` event, from which the page refreshes the day list, the settings and the open day. Settings shows the last sync live and whether changes sync by themselves.
- The open day takes changes in as an editor change (`takeIn` in `App.tsx`, `take_in` in `core/src/textdiff.rs`): a three-way line merge of the text last saved, the editor's text and the file now, applied as the changes from the editor's text, not an undo step and not stamped. Lines changed on one side are merged; lines added next to lines the other side changed (an entry added below the one being typed in) are both kept; lines both sides changed keep both versions, this computer's first (SYNC-5 makes that a diff to accept or reject). The same runs when a save finds the file changed on disk (instead of the conflict banner, which stays for a file that is gone) and when the window gets focus, so edits from another editor show without a pod too.

Checked by tests: plan cases for deletions and the guard, the store's deletions and its empty-folder guard, the take-in merge, and in `pod/tests/sync.rs` deletions both ways, a change outliving a deletion, an emptied folder, the WebSocket's updates (also for a hand edit on the pod's volume) and a computer's live loop picking up the other computer's change and an outside edit by itself. Vitest: a taken-in change is neither stamped nor guarded, nor undone with typing.

Checked in the running app (2026-10-24) with the pod in Docker and both computers (`pod/desktop.sh`, `pod/desktop-2.sh`): an entry typed on one showed in the other's open today by itself, and lines typed into the same entry on both were both kept. Not clicked through, covered by tests: deletions, an outside editor's change, the pod restarting.

Chosen while building (2026-10-24; confirmed by the developer 2026-10-25):

- A sync lists all the journal's files rather than only what changed since rev N (planned above): with a held file or a failed sync, a delta could miss a change, and a listing of a few thousand files is small. The rev is used for the live updates only.
- Outside changes to the open day are merged into it, rather than the conflict banner asking "Reload from disk" or "Keep mine": the banner made a sync while typing a question every time.

### SYNC-5 Write on two devices at once

Status: done (built and checked in the running app, 2026-10-25)

The journey: I edit the same day on two devices before either syncs, or while one is offline. When they sync, both edits are in the day. Nothing I wrote is lost.

Done when:

- Concurrent edits of one file are merged three-way on the pod, from the version both devices started from.
- New entries from both devices are all kept, in time order.
- An edit both devices made to the same lines shows as a diff in the editor, which I accept or reject (Q2); until I do, nothing of either side is lost.
- A device that was offline for days syncs all its changes when it is back.
- Tests cover the merge rules on real day files.

Design (agreed with the developer 2026-10-25): the pod merges (Q1); a day file merges by entries and sections; lines both sides changed wait in a sidecar file under `.todayd/conflicts/`, which syncs like templates, so every device shows the same diff and resolving it anywhere clears it; the day keeps the version that reached the pod first.

Built (2026-10-25):

- The merge (`core/src/merge.rs`): a day file block by block, sections by id (in the pod's order, a new one after the section it follows) and entries by created time and which of that minute's entries they are (a new one before the first entry created after it), then lines within each block; any other markdown file by lines. Lines changed on one side take the change; lines added on both sides at one place are both kept; a deletion meets a change: the change stays; an entry deleted on one side (merged into another, say) goes unless the other side changed it. An entry marker edited on both sides takes the later `edited` stamp; a section marker, the one edited or filled last. Lines changed differently on both sides are a conflict: the pod's lines stay in the text. Adjacent lines changed one each side are no conflict.
- The pod: `PUT` with `If-Match` and `Todayd-Base: <sha256>` merges from that version in its history when its copy moved on, and answers `Stored` with `merged`; conflicts go to `.todayd/conflicts/<time>-<device>.json` (`merge::Conflicts`: file, device, time, and each conflict's block, base, kept and other lines). No base in the history, or a file that isn't markdown: `412`, and the device takes the pod's copy with a backup, as before.
- The device (`plan.rs`, `sync::run`): a markdown file changed on both sides is sent with its base (`Action::Merge`), then the merged copy downloaded if the local file is unchanged meanwhile. A day both have and never synced (both devices made today before a first sync) is merged from an empty base, so its sections come once and both entries stay. Settings counts merges ("2 merged").
- The editor: `take_in` merges the same way, the editor's lines kept where both changed, the disk's version set aside as conflicts (device `disk`). `src/conflicts.ts` draws each conflict where its kept lines are, found from its entry's or section's marker: the kept lines red, the other version green below; under the red lines "In the day now" with "Keep this", over the green "From <device>" with "Use this" ("From this computer" when the green lines are this computer's own). "Use this" is an editor change (stamped, undoable); either takes the conflict out of its file (`resolve_conflict`), which goes with the last one. A conflict whose lines have changed since shows at the top of the day with "Dismiss".

Chosen while building (2026-10-25; confirmed by the developer 2026-10-25):

- One conflicts file per merge, not one per day: two devices never write the same file, except to resolve.
- The pod's history holds the bases; since SYNC-7, a computer also keeps its own copy of each base and sends it when the pod has thinned it.
- Templates and other markdown merge by lines; `.todayd.json` doesn't merge (JSON), and keeps the backup rule.

Checked by tests: the merge rules (`merge.rs`: entries from both in time order, the same minute, different entries edited, one entry edited on both, deletions, sections by id, a day made on both, after midnight, CRLF, conflicts files listed and resolved), the plan, and in `pod/tests/sync.rs` a day changed on both merged, a conflict reaching both computers, `.todayd.json` backed up, and the first sync of two journals with today on both. Vitest (`src/conflicts.test.ts`): placing by marker, the diff drawn, accept (undoable), reject, lines changed since.

Checked in the running app (2026-10-25) with the pod in Docker and both computers: the pod stopped, the same entry's line changed on each and entries added on both, the pod started again: the entries in time order, the conflict shown on both, resolved with its buttons. The labels were changed after the first look: "Keep mine" read as the wrong side on the computer whose change was green, so each version now has its own heading and button ("In the day now" / "Keep this" under the red lines, "From <device>" or "From this computer" / "Use this" over the green). Fixed while checking: the live loop syncs when the pod comes back after a sync that failed, and retries the pod every 10 s at most.

### SYNC-6 Today is created once

Status: done (built and checked in the running app, 2026-10-25)

The journey: I open Todayd on two devices on a new morning. Today has my template's sections once, not twice, and the plugins ran once.

Done when:

- The pod creates each new day from the template and runs its plugins (Q3); a device that can't reach it creates today itself.
- Two devices opening a new day at the same time end up with one set of sections.

To build in (2026-10-24, for `journals.md`): the pod keeps the plugins' secrets per journal (a work and a personal journal want different calendars), and creates each journal's days from that journal's own settings (template, day start, time zone).

Design (agreed with the developer 2026-10-25). SYNC-5's merge already gives a day made on two devices one set of sections (the pod's), so what is left is the plugins running once, on the pod:

- **When.** The pod creates today when a device opens it, not on its own at the day start: no plugins run at midnight unattended (`areas/templates.md`, Decisions), and no files for days nobody opens. Opening today with no file, a connected device asks the pod (`POST …/days/{date}/start`); the pod creates it from the journal's template (one request at a time, so two devices get one day), answers after its first write (0.5 s), and the device syncs it down and opens it. A pod that doesn't answer within a few seconds: the device creates today itself, as without a pod, and the merge sorts it out later.
- **Plugins run on the pod** while it is reachable: the first fill, sections left `pending` (`…/days/{date}/pending`) and Refresh (`…/days/{date}/sections/{id}/refresh`). The pod writes their results into the day; the device gets them by sync. A device that can't reach the pod runs them itself. "Apply to today" and "Add today's sections" stay on the device for now.
- **Streaming.** The pod sends its run events over the WebSocket devices already keep open; a device passes them to its editor as its own `section-run` events, so loading, streamed text, errors and Retry look as they do now.
- **Secrets are synced, the pod's copy the source of truth.** The pod keeps each journal's secrets (in its data, never in the journal); each connected device keeps a copy in its own `secrets.json`, so a day it creates while the pod is away still has its calendar. A device sends a secret only when it was saved on that device since the last sync, with the time it was saved; the pod keeps the later save. Everything else goes one way: the device takes the pod's values. So connecting never pushes a device's old values over the pod's: a value the pod doesn't have goes up, a different one is replaced by the pod's, and settings says so (as SYNC-3 did for files). A secret saved on two devices before either synced: the later save wins, and settings on the other says its value was replaced and by which device. Secrets have their own API (`…/secrets`), not the journal's files, so they stay out of the pod's history. A device not connected keeps its own, as before.

Built (2026-10-25):

- The pod has a runner (`pod/src/server.rs`), the core's, with the journal's folder of the pod's data as its secrets folder. Nothing is open in an editor there, so it writes every result into the day itself, taking the store's lock for each write (`Runner::with_write_lock`), so an upload never lands between its read and its write. Its run ids start at the pod's start time, so they keep growing across restarts.
- Routes (`core/src/sync/api.rs`): `POST …/days/{date}/start`, `…/pending` and `…/sections/{id}/refresh`, for a date within a day of the pod's today (a device a time zone away). The runner's refusals keep their kind ("Nothing to refresh from" is `400` `invalid`), so the device shows them as its own. The WebSocket sends `{"run": <RunEvent>}` beside `{"rev": N}`.
- The app (`src-tauri/src/pod.rs`): `start_day` asks the pod when today has no file, then syncs and opens it; `run_pending` and `refresh_section` go to the pod too. A pod that can't be reached, or fails (anything but a refusal), and the device does it itself; the pod's calls wait 5 s at most. The live loop passes the pod's run events on as `section-run` events, each pod run id given an id from this computer's runner (`RunIds`), so the editor shows them as it shows its own runs.
- Secrets (`core/src/sync/secrets.rs`; the pod's side in `pod/src/secrets.rs`): synced after each sync's files; the declared plugin secrets only (`plugins::config::secret_keys`), never the pod's token. The pod keeps the values in its own `secrets.json` (which the runner reads) and when and where each was saved in `secrets-saved.json`; a change raises the journal's rev, so the other devices sync. Saving a secret in settings marks it unsent and syncs; settings lists secrets replaced by another device's value until they are saved again.
- `demo-stream` is in a release build with the `demo` feature; `pod/start.sh` builds the pod's image with it, for the test journal's template.

Checked by tests: in `pod/tests/sync.rs`, two computers asking for today at once get one day with its sections once, filled on the pod; a run's events reach a computer's WebSocket; refusals keep their kind; the secrets sync (the first device's go up, a second device's own value is replaced and noted, a change goes across, a removal too, the token never). In `merge.rs`: a run's result written by the pod and applied in an editor is kept once. `sync/secrets.rs`: what is sent and taken.

Chosen while building (2026-10-25; confirmed by the developer 2026-10-25):

- "Apply to today" and "Add today's sections" still run their plugins on the device (as the design said, for now).
- When the pod finishes a run for the open day, both the editor (from the run's events) and the pod (in the file) write the result; the merge keeps it once. The editor's own write makes the result show at once rather than after the next sync.
- The plugins' secrets on a computer are per computer, as before, not per journal: syncing one journal's secrets changes them for the computer's other journals too. Per journal comes with the journals epic.
- Checked in the running app (2026-10-25) with the pod in Docker and both computers: today deleted everywhere, then made once on the pod and the same on both, the calendar filled on the pod with the address this computer sent; a refresh on one reached the other by sync; with the pod stopped, today made here, and sent up when the pod was back. Not clicked through, taken as covered by the tests (the developer's call): a secret saved on one computer reaching the other, and the "replaced" note.
- A refresh streams only in the window that started it; the other devices get its result by sync, without "writing…" (their editors draw a run only for a section they know is running). Seen in the running app and kept so (the developer, 2026-10-25); drawing runs started elsewhere would be a small change in `applyRun`.
- A day made while the pod was away, whose sections were interrupted (`pending`), runs them on the pod only once the pod has the day; until then nothing reruns them (the next open of today does).

### SYNC-7 My pod's history doesn't grow without end

Status: done (built, seen on the running pod and confirmed, 2026-10-25)

The journey: my pod keeps the versions I may need for getting old text back and lets the rest go, so its disk use stays in proportion to my journal. A computer I haven't used for months still syncs when I open it again, without losing what I wrote on it.

Why: the pod kept every version of every file whole in `history/<sha256>` and never deleted one (SYNC-3). Today's file is saved at every pause in typing, and each version is the whole day so far, so a busy day could leave a few MB of history and a year a few hundred MB.

Done when (as revised on 2026-10-25 with the design below):

- The pod deletes versions the recovery steps don't keep; content no kept version points to is removed from `history/`.
- A merge still works when the pod has thinned its base, including on a computer away for months, without losing a change made there.
- A day deleted long ago doesn't come back from a computer that was away.
- Tests cover shared content, deleted files, a computer that went away and came back, and a file changed offline across a cleanup.

Design (agreed 2026-10-25, replacing the one of 2026-10-24):

- **The recovery steps** (settled 2026-10-25): each file's current version always; every version for 7 days; the last of each hour up to 30 days; the last of each day after that, for good. A deleted file's deletion stays in the index for good; its content is thinned like any other.
- **Each device keeps its own merge bases.** A copy of every markdown file as last synced, outside the journal; one per file, replaced as the file syncs. When the pod no longer has the base an upload names, it says so, the device sends its copy, and the pod merges as usual.
- **The pod holds nothing back for devices**: no base reports, no expiry, no "away" state.
- Getting an old version back from the app is not part of this story (settled 2026-10-25; `use-cases.md`, "Get back text I lost").

Why the design changed (decided by the developer on 2026-10-25; the decision is in `areas/sync.md`, Decisions): the 2026-10-24 design had each computer report its per-file bases, the pod keep every version from the oldest base an active computer holds, and a computer unseen for 90 days stop counting, shown as away in `token list` and settings. It already had computers keep base copies as the fallback for a computer away longer than that. The copy couldn't be made "when a file is first changed after a sync", as it said: by the time a sync sees the change, the editor has overwritten the base on disk. Made at each sync instead, for every markdown file, the copies cover every case, and the reports, per-file minimum, expiry and away state became redundant. The 2026-10-24 open questions were settled as: a 90-day expiry, reports sent with a sync when changed, and no history browsing. The first two fell away with the change.

Built (2026-10-25):

- The pod (`pod/src/store.rs`): `versions.jsonl` beside the index, a line per version (path, rev, hash, time). A pod from before has its current versions listed on start. `Store::thin` drops versions the steps don't keep (by `keeps`), rewrites the list, then removes content no kept version or current file has. Content listed as no version at all (a history from before SYNC-7, a base a device sent) goes once it is a week old. `server::thin_history` runs it at start and every hour, logging what went. An upload whose base is gone gets `Put::BaseMissing`, answered `412` with kind `base_missing`; `PUT …/bases/{sha256}` takes a device's copy, refused unless the bytes have that hash.
- The device (`core/src/sync/mod.rs`): the copies in `state::bases` (`sync/bases/<journal-id>/<sha256>` in the app's config folder), written when a text file is uploaded, downloaded or merged, and brought in line with the sync state after each sync (`keep_bases`: a missing copy made from the file if it is still as synced, copies no file has removed). On `base_missing`, the merge sends the copy and uploads again; with no copy, it takes the pod's copy and backs this one up, as before. Disconnecting removes the copies.

Checked by tests: in `store.rs`, the steps (a day's last, each hour's last, the current version a year on), content shared by a kept version, a deleted file, content listed as no version, a pod from before SYNC-7, a merge whose base is gone asking for it. In `pod/tests/sync.rs`: a computer keeps one base per text file; a day changed on both merges after the pod lost its base; with no base anywhere, the pod's copy wins with a backup; a day deleted long ago doesn't come back.

Seen on the running pod (2026-10-25), with the image rebuilt by `pod/start.sh`: no error from the thinning at start; `versions.jsonl` started with the 16 files and grew as the app synced; this computer kept one copy per markdown file (12) and none for images or `.todayd.json`. An image and a new entry synced as before.

Chosen while building (2026-10-25; confirmed by the developer 2026-10-25):

- Thinning runs at the pod's start and then every hour.
- Days and hours for the steps are UTC, not the pod's time zone.
- A copy is kept for every markdown file, not only the files changed since their last sync (about the journal's text size per device).
- `token list` and settings are unchanged: nothing in them depends on SYNC-7 now.

## Decisions on the open questions

All settled with the developer on 2026-10-24.

### Q1 How devices and the pod talk

Per file, with versions. A device sends its new text together with the version it started from; the pod merges three-way if its version moved on, keeps the result in its history, and returns the merged text and its new version. The pod tells connected devices about changes over a WebSocket; a device that was offline asks for what changed since its last sync. Each device keeps the last synced version of every file (its merge base) outside the journal folder. Off-the-shelf sync (git between device and pod, a CRDT) was not chosen.

### Q2 When both devices changed the same lines

Shown as a git-style diff that I accept or reject in the editor. This is the same accept/reject the agent's suggested answers will use later ("Review before it touches my notes", backlog), so it is built once, here. Keeping both texts in the day with a mark was the other option. Settled in SYNC-5 (2026-10-25): the day keeps the version the pod had first, and the other device's lines wait in a file under `.todayd/conflicts/` that syncs, drawn in the editor as a diff where they are. Keeping them on the pod only (no offline resolving, no use without a pod) and git-style markers in the day (text written that the user didn't type) were the other options.

### Q3 Who creates today and runs plugins

The pod creates each day and runs plugins, so it holds the secrets plugins need (the calendar's addresses). A device that can't reach the pod creates today itself, and the merge takes the pod's sections in when it reconnects. This settles the daily-template epic's Q8 too. Agent plugins will run in the pod as well.

### Q4 Reaching the pod safely

A bearer token per device, and TLS from the user's own setup (a reverse proxy such as Caddy, or a private network such as Tailscale), written down in SYNC-2. Pairing from the app (a code or QR shown by the pod) comes with the phone apps.

### Q5 What syncs and what stays on a device

Days, attachments, `.todayd.json` and `.todayd/` (templates) sync. This computer's preferences, secrets and sync state don't. Settings that should differ per device, if any turn up, move out of `.todayd.json`.
