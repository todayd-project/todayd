# Architecture

How the code is organised and the rules that hold everywhere. Each area has its own file in `docs/areas/`, with how it works and the decisions behind it; read the ones the task touches. Update when the structure or rules change, not for every feature.

| Area | File | Code |
|---|---|---|
| Day log: format, entries in the editor | `areas/day-log.md` | `daylog.rs`, `entries.ts` |
| Editor: rendered markdown, styles, menu, spelling | `areas/editor.md` | `markup.ts`, `format.ts`, `ContextMenu.tsx`, `menu.rs` (images), `spelling.*` |
| Attachments: images, and files for the agent kept on the pod | `areas/attachments.md` | `attachments.rs`, `images.ts`; `core/src/uploads.rs`, `pod/src/uploads.rs` and `pod/src/uploads/`, `pod/src/unlinked.rs`, `pod/src/agent/files.rs`, `pod/src/agent/tools/uploads.rs` and `notes.rs`, `core/guides/files.md`, `uploads.ts` |
| Settings and preferences | `areas/settings.md` | `settings.rs`, `prefs.rs`, `Settings.tsx`, `Tools.tsx` (its Tools section), `prefs.ts` |
| Templates, tools and skills: the three concepts, sections, the tools a template names | `areas/templates.md` | `daylog.rs` (sections), `template.rs`, `runner.rs`, `tools/`, `skills.rs`, `core/skills/`, `core/guides/`, `secrets.rs`, `sections.ts` |
| Pod: the self-hosted service, device tokens, its image, the files API | `areas/pod.md` | `pod/` |
| The pod's manifest and invitations: `pod.json` on a device, what a QR code or a pod's file carries | `areas/pod-manifest.md` | `core/src/sync/pods.rs`, `core/src/attest/code.rs` |
| Private pod: a pod hosted for others that the host can't read (AWS Nitro Sandboxes, attestation, the key in the app, S3); the sandbox, the attested connection, the store in S3, the unlock and the desktop app's sessions built | `areas/private-pod.md` (stories: `epics/private-pod-platform.md`, `private-pod-store.md`, `private-pod-sessions.md`) | `core/src/attest/` (the check, the connection, the unlock's message, my password, and a device's session), `src-tauri/src/private.rs` (the app's private pod: its file, the password in the keychain), `src/PrivatePassword.tsx`, `pod/src/nsm.rs`, `pod/src/tls.rs`, `pod/src/locked.rs` (a pod locked until it is handed its key), `pod/src/keyring.rs` (the journal key under my password), `pod/src/activity.rs` (whether the pod is in use, for its host's stop), `pod/src/durable/` (the store in S3: `journal.rs`, `files.rs`, `seal.rs`, `s3.rs`) with `prepare` and `Store::kept` in `pod/src/store.rs`, `pod/aws-nitro/` (`build-image.sh`, `nitro-pod`, `init/`, `route/`, `session/`), `core/src/attest/account.rs` (an account's key from my password, and the signed ask), `pod/src/readings.rs` and `core/src/attest/readings.rs` (`GET /memory`) |
| Storage: the pod keeping a journal in a folder, later a GitHub repo | `areas/storage.md` | `pod/src/storage/`, `keep_in_storage` in `pod/src/server.rs` |
| Search by words: the index, ranking, words and forms, dates, recent searches; a log found by the titles of the notes that link it, and search measured against the notes' logs (`areas/notes.md`, "Links") | `epics/done/search.md` (Design, Decisions; no area file yet) | `core/src/search/`, `src-tauri/src/search.rs`, `Search.tsx`, `searchmarks.ts` |
| Search by meaning: the model on the pod, vectors, mixing with words | `epics/done/search-by-meaning.md` (Design, Decisions) | `core/src/search/meaning.rs`, `pod/src/meaning.rs`, `pod/embed/` |
| A search's answer: the results shown read by the conversation model in one call, links written by code | `epics/search-answers.md`; `areas/agent.md`, "A search's answer" | `pod/src/agent/lookup.rs`, `src-tauri/src/search.rs`, `src/Search.tsx`, `pod/examples/search_answers.rs` |
| Journals and pods in settings: future work, the screen and choices | `areas/journals.md` (stories: `epics/done/pods-and-journals.md`) | not built |
| Android: what differs on the phone, release builds, driving the phone for a check | `areas/android.md` (history: `epics/done/android.md`) | `src-tauri/gen/android/`, `device.ts`, `#[cfg(desktop)]` in `src-tauri/`, `scripts/android-release.sh` |
| Sync between a device and the pod: every case, merging, today on the pod, secrets | `areas/sync.md` (history: `epics/done/pod-sync.md`) | `core/src/sync/` (secrets: `sync/secrets.rs`), `core/src/merge.rs`, `core/src/textdiff.rs`, `src-tauri/src/pod.rs`, `PodSettings` in `Settings.tsx`, `takeIn` in `App.tsx`, `src/conflicts.ts` |
| The week's plan: a page per calendar week, its lists on today, the agent's tools | `areas/plan.md` | `core/src/plans.rs`, `core/src/tools/plan.rs`, `src/plan.ts`, `src/PlanHeader.tsx`, `pod/src/agent/tools/plan.rs` |
| Reminders: the lists, the tab and list view, the agent's skill, posting when due | `areas/reminders.md` (stories: `epics/done/reminders.md`) | `core/src/reminders.rs`, `src/reminders.ts`, `pod/src/agent/tools/reminders.rs`, `pod/src/agent/due.rs` |
| Notes (topics until 2026-11-28, in the code until 2026-11-30): a document per subject, logs added to it, its page and the threads under it | `areas/notes.md` (stories: `epics/done/topics.md`) | `core/src/notes.rs`, `core/src/edits.rs` (a change as operations on a document's parts), `pod/src/agent/notes.rs`, `src/NoteList.tsx`, `openNote` in `App.tsx` |
| Indexes: many notes organized by index files, the pane as the top one, the filter, the agent filing | `areas/indexes.md` (stories: `epics/done/topic-indexes.md`) | `core/src/indexes.rs`, the index methods of `core/src/journal.rs`, `NoteList` and `NoteFiled` in `src/NoteList.tsx`, the graph in `src/NoteGraph.tsx`, `pod/src/agent/tools/indexes.rs` |
| The reader: a long read from the web kept in the journal as an article and read in the app; the judge of which pages, the agent's tools for them | `areas/reader.md` (stories: `epics/reader.md`) | `core/src/articles.rs`, `pod/src/agent/reader.rs`, `pod/src/agent/articles.rs`, `pod/src/agent/tools/articles.rs`, `core/src/tools/to_read.rs`, `src/Reader.tsx`, `src/articles.ts` |
| Sharing a note on the web by a link: the page, the share service on the front, the pod publishing, the rule for the agent | `areas/sharing.md` (stories: `epics/share-note.md`) | `core/src/share.rs`, `pod/src/shares.rs`, `src/NoteShare.tsx` |
| MCP server: Claude Code reading a journal's days and notes, posting to a day, changing notes, searching | `areas/mcp.md` | `mcp/` |
| Prompts: what the model is sent and where each part lives, roles, caching, the rules for writing one | `areas/prompts.md` | `character` in `pod/src/agent/answers.rs`, `memory.rs`, `chat_context` in `notes.rs`, `system_blocks` in `model.rs`, `core/guides/`, tool descriptions in `pod/src/agent/tools/` |
| Agent: how ours works (the pod's agent, its loop, tools, tool guides and skills, answers, the web, posts), and the reference architecture (OpenClaw) | `areas/agent.md` (history: `epics/done/agent.md`) | `pod/src/agent/` (tools in `tools/`, the web in `web.rs`), `core/skills/`, `core/guides/`, `core/src/requests.rs`, `src/answers.ts`, `src/send.ts`, `Agent.tsx` |

## Shape

A Tauri 2 app: a Rust process owns the window and all disk access, and a webview renders a React UI. The UI calls Rust through "commands" (async RPC, JSON in and out). Logic goes in Rust wherever either side could do it.

The Rust is a Cargo workspace (`Cargo.toml` at the repo root, one `target/` and `Cargo.lock` there) with five crates (SYNC-1 and SYNC-2, 2026-10-24; the init with HOST-1, 2026-10-30; the MCP server, 2026-11-15):

- `core/` (`todayd-core`): everything about days, templates, the tools a template names and the skills, shared by the app and, later, the pod. It has no Tauri types: the runner reports runs through a callback (`runner::Emit`, an `Arc<dyn Fn(RunEvent)>`), which the app turns into `section-run` events, and paths that belong to a device (where secrets live) are passed in.
- `src-tauri/` (`todayd`): the desktop and Android app on top of the core (Android: `areas/android.md`; its Gradle project is `src-tauri/gen/android/`). Commands, the window, the menu, spelling, the clipboard, file pickers, links and this computer's preferences.
- `pod/` (`todayd-pod`): the pod, an HTTP server on the core with its command line, `Dockerfile` and `compose.yaml` (`areas/pod.md`).
- `mcp/` (`todayd-mcp`): an MCP server over stdio on the core, which lets Claude Code read a journal's days and notes, add an entry or a reply to a day, change and make notes, and search (`areas/mcp.md`). A new member of the workspace is also named in `pod/Dockerfile` and its `.dockerignore`: Cargo reads every member's manifest when the pod's image is built.
- `pod/aws-nitro/init/` (`todayd-nitro-init`, binary `todayd-init`): PID 1 of the pod's Nitro Sandbox, built into the pod's image, with `todayd-run-python`, which runs the agent's Python as a user of its own in a private pod's sandbox; beside it in `pod/aws-nitro/`, the scripts that set up the EC2 host and run its Nitro Sandboxes (`host-setup.sh`, `nitro-pod`, the units and `rules.nft`; renamed from `pod/vm` and made Nitro-only 2026-11-19, the laptop's KVM microVMs dropped), and (`areas/private-pod.md`) `build-image.sh` (on the host: the initrd and the disk checked by dm-verity of a Nitro Sandbox).
- `pod/aws-nitro/route/` (`todayd-nitro-route`, binary `todayd-route`, a library with a thin `main.rs`): on a private pod's host, passes each TLS connection to the sandbox its name asks for, unopened; as the front (`TODAYD_ROUTE_ROLE=front`), to the host the control plane or a hosts file names; built on the host by `host-setup.sh`.
- The control plane, on the front's instance, is not in this repository: it holds the accounts, places a device's signed session ask on a host with room, and tells the front's router where a pod is.
- `pod/aws-nitro/session/` (`todayd-nitro-session`, binary `todayd-session`, a library with a thin `main.rs`): on a private pod's host, and behind the control plane its part there (`/room`, `/stop/<pod>`, `/delete/<pod>`, its asks only with `TODAYD_SESSION_CONTROL`), starts a pod's sandbox when a device asks for a session, hands out the bucket's credentials, and stops a sandbox that says it is no longer in use (`pod/src/activity.rs`); built on the host by `host-setup.sh`.

```
core/src/
  lib.rs     the module list
  articles.rs an article kept from the web (`areas/reader.md`): its file in `articles/`, the list, an address's key, the addresses never read in the app + unit tests
  attachments.rs images copied into `attachments/<day>/` + unit tests
  daystats.rs  a day's row in the day list with the journal's day summaries off: its counts, or a day with no log's few words, in the page's language
  daylog.rs  the day log format: splits a day's text into free preamble, sections and entries (with their replies) and back; pure text, no I/O
  journal.rs all filesystem access, date parsing and formatting + unit tests
  links.rs   the one link index (epic `links.md`): what a link is (`parse`: a markdown link to a log, a day, a note or the web, outside code), each file's forward links, backlinks read from the same table; in memory beside the `Journal`, caught up from the files' stamps at each question + unit tests
  settings.rs journal settings in `.todayd.json` (day start, template, week start) + unit tests
  template.rs daily templates in `.todayd/templates/`: list, load and check, create + unit tests
  runner.rs  fills sections: creates today from the template, runs each section's tool or skill, emits run events, writes results into day files + unit tests
  secrets.rs secrets (the calendar's addresses) in a `secrets.json` in a folder the caller names, owner-only + unit tests
  plans.rs   the week's plan in `plans/`: a plan's sections, a list or a line changed, and what a change of the plan or of today means for the other + unit tests
  reminders.rs reminder lists in `reminders/`: a reminder's bullet, its place in the list, ticking, and the merge of two versions + unit tests
  memory.rs  the agent's memory files in `memory/` (About me, Memories, Facts): a memory's bullet and source link, the limits, and the merge of two versions + unit tests
  registry.rs the journals this device has opened (`journals.json` in the config folder): id and folder + unit tests
  tools/     the tools a template names (`calendar`, `stocks`, and `plan`, which shows the day's list from the week's plan), their settings, the inputs a section's marker gives them (`inputs.rs`), and `Fill`, the contract a section is filled by (input, sink, errors)
  skills.rs  the agent's tool guides (`core/guides/`) and skills (`core/skills/`, and a journal's own in its `skills/`): the files, which are on, a skill's stand-in on a device + unit tests
  sync/      sync with the pod: which paths sync and scanning (`paths.rs`), the plan per file (`plan.rs`), the HTTP and WebSocket client, the state file keyed by the journal's id (`state.rs`), this device's pods and tokens (`pods.rs`), the live loop and folder watcher (`live.rs`), `run` + unit tests
  merge.rs    three-way merge of a synced text file (a day by sections and entries), and the conflicts files in `.todayd/conflicts/` + unit tests
  search/    search by words: the index of a journal's entries and sections (tantivy, a cache outside the journal), its catch-up with the day files, ranking; `words.rs` splits text into folded words (Korean as character pairs), `query.rs` the query and where it matches (prefix, typos, stems, Korean particles; whole written words), `when.rs` dates said in the query, `found.rs` results with snippets read from the day files and a result located in the editor's text, `recent.rs` this device's recent searches, `meaning.rs` search by meaning: what of a day is embedded (my own writing), the models' profiles, a journal's vectors per model and day (the embedding is the pod's, `pod/src/meaning.rs`) + unit tests
  textdiff.rs the changes between two texts in UTF-16 positions, and the take-in of an open day's file changed on disk (merged as `merge.rs` does) + unit tests
src-tauri/src/
  lib.rs     Tauri commands (thin wrappers over the core), app state, last-journal persistence
  main.rs    entry point, calls lib::run()
  links.rs   which link targets may be opened in the browser (web and mail only) + unit tests
  spelling.rs English spell check with Spellbook; the en_US dictionary is compiled in from `dictionaries/` + unit tests
  prefs.rs   this computer's preferences (text size, theme) in the app config's `state.json`, beside the last journal + unit tests
  menu.rs    the note's right-click menu (native GTK popup); forwards a chosen item to the webview as a `menu` event
  search.rs  the open journal's search index, opened in the background in the app's cache folder; the `search`, `search_locate` and recent-search commands
  pod.rs     the `pod_*` commands: connect the open journal to a pod, sync, disconnect; a live loop and a sync lock per connected journal, open or not (only the open one's events reach the page); a journal's connection (`link`: its key, state, pod and token) from the config folder
src/
  api.ts      typed wrappers for the commands; types mirror the Rust structs by hand
  App.tsx     layout, date header, save logic, today/day-end tracking, settings state
  Welcome.tsx the welcome screen, with no journal open: the ways in (write here, an invitation, a pod in use on another device)
  Settings.tsx settings panel (journal folder, day start, …)
  Help.tsx    help dialog: the markdown and the keyboard shortcuts
  Search.tsx search all days: a page over the main column (`SearchField` opens it from a day, a note, the Articles page), typing suggests the words I'm likely to type next (`search/hints.rs`) and earlier searches and runs no search, its keys (Enter searches and asks for the answer, or opens the row picked with the arrows), the date chip, recent searches, the agent's answer over the results and the way on to today (`epics/search-answers.md`)
  layers.ts  what lies over what, in one place: a page over the page (the graph, the reader), search, a box over the window, then menus and questions; every overlay takes its layer from it
  searchmarks.ts CodeMirror extension that highlights a search result's matches in the opened day and scrolls to it
  DayList.tsx day list: today pinned, earlier days grouped by month; App.tsx shows it beside the note, sliding open (animated width), from the left edge or its button; it hides by itself once the note is used, unless pinned (`pane_pinned`, a preference of the device, the pin by Settings on a wide window)
  Editor.tsx  CodeMirror setup (extensions, theme, highlight style)
  EditBar.tsx  the note's editing tools: above a phone's keyboard, floating on the desktop
  device.ts  what differs on a phone beyond the width (`isPhone`), and `isNarrow`
  entries.ts  CodeMirror extension that draws entry and reply markers as headers and guards them from edits; the thread view
  sections.ts CodeMirror extension that draws template sections as tinted cards, folded after ten lines, hidden ones as pills in a row above them, the log divider
  templates.ts CodeMirror extension for a template open in the editor: marker lines as quiet text, labelled with their tool or skill
  format.ts   text style commands (bold, italic, ...) and their keymap; the menus will call the same commands
  images.ts   CodeMirror extension for image links: styling, click to show or hide the image under the line
  links.ts    finds links in the text: the one the selection touches (for Open Link), Ctrl+click to open
  markup.ts   hides markdown markers outside the lines a selection touches (live-preview look)
  spelling.ts picks the words to check, asks Rust, underlines misspelled ones; corrections for the menu
  prefs.ts    `usePrefs` hook: loads preferences, sets `data-theme` and `--text-size` on <html>, follows the desktop's dark/light
  ContextMenu.tsx  the note's right-click menu, drawn by the page: format icons, links, table, cut/copy/paste
  index.css   Tailwind import and font tokens
  colors.css  every colour: the tokens, dark and light, and the colour sets (Sunrise, Dusk, Slate, Sky, Paper)
```

## Days

A journal is a folder with one file per day in its root, named `YYYY-MM-DD.md`. The UI never sends a path, only a date string; `journal.rs` turns it into a file name. Everything else in the folder (other files, subfolders, hidden entries, symlinks) is ignored.

- "Today" is the journal's day, computed in Rust (`journal::today`): the local calendar date, except that before the journal's day start (an hour, midnight by default) it is still the previous day. The hours are compared on the wall clock, so DST doesn't move the boundary. The UI polls the `today` command every 30 s and on window focus to notice the day ending. `journalDate` in `entries.ts` is its TypeScript copy for the editor's synchronous checks.
- All date text shown in the UI (header title, list label, month heading) is formatted in Rust.
- The day list's preview is the first non-blank line within the first 1 kB of the file.

## File-safety rules (core/src/journal.rs)

The files on disk are the source of truth. These are enforced in Rust and covered by tests; keep them when changing anything.

- File content is read and written verbatim. No newline, whitespace or encoding normalisation.
- Writes go to a hidden temp file (`.name.md.todayd-tmp`) and are renamed into place.
- `write_day` (and `write_template`, through the same `write_note`) takes the mtime the UI last saw (`None`: the file did not exist) and returns `kind: "conflict"` if the file changed, appeared, moved or vanished. `force` skips the check.
- A day without a file reads as an empty note. The file is created by the first save that has content, or, for today only, when today is opened by the user and the journal has an active template (`start_day` in `runner.rs`; changed 2026-10-20 for the daily template). An automatic switch to a new today (the day ending while the app is open) doesn't create it; the next click, key or window focus does. Past days are never created by opening them.
- Today's sections are rearranged from the template (`apply_template` in `runner.rs`) only after I choose "Apply to today" when leaving the template editor, while today isn't open, through `write_day`'s mtime check; entries and the free preamble are kept verbatim.
- A tool's or skill's result is written into a day file only by `runner.rs`, only for a day not open in the editor, after re-reading the file and through `write_day`'s mtime check; for the open day they go through the editor and autosave. On the pod (SYNC-6) nothing is open, so its runner writes every result, under the store's lock. A connected device asks the pod to make today and fill its sections, and does it itself only when the pod can't.
- A date must be exactly `YYYY-MM-DD` and a real calendar date before it becomes a file name; this is what keeps writes inside the journal.
- A day file that is a symlink or not a regular file is neither listed, read nor written.
- Sync (`core/src/sync/`) writes a file only when it downloads the pod's copy, only if the local file is still the copy the plan was made from (hashed again just before writing), atomically, and only at a path the sync rule allows with no symlink on the way. A text file changed on both sides is merged by the pod (SYNC-5) and the merged copy downloaded the same way. A local copy with changes the pod can't merge (`.todayd.json`, attachments, a base the pod no longer has) is first saved to `<config>/sync/backups/<journal-key>/<time>/`. It deletes a file only when the pod deleted it and the local file is still the copy last synced (hashed again just before); a file changed here is kept and sent back. A journal folder with no files deletes nothing on the pod. The sync state and the token live in the app's config folder, never in the journal.
- The open day is never replaced under the editor: what a sync or another editor wrote is taken in as an editor change, merged with unsaved edits (`takeIn` in `App.tsx`, three-way in `textdiff::take_in`), and saved again through `write_day`'s mtime check. Lines both sides changed keep the editor's; the other version waits in `.todayd/conflicts/` and shows in the editor as a diff to accept or reject (`src/conflicts.ts`). Accepting is an ordinary editor change.
- Template files (`.todayd/templates/<name>.md`) are written only by my edits in the template editor (the agent's `propose_template_change` only drafts: its change waits in `.todayd/conflicts/` and reaches the file when I approve it in that editor) (`write_template`, with the same mtime check, and only text that `check_template` passes; "Discard changes" writes back the text as it was opened), by "New template" (`create_template`, never over an existing file), by picking the starter, and in two marker-only edits (2026-10-24): a section without a colour is given one when the template is used for today, and a colour picked on today's bar is saved into it (`template::fill_colors` and `set_color`; only those marker lines change, through `write_note`'s mtime check). A template name must be `[a-z0-9-]+` before it becomes a file name (`template::path`).

## Commands

`pick_journal`, `restore_journal`, `default_journal`, `create_default_journal`, `today`, `list_days`, `read_day`, `write_day`, `add_image_files`, `pick_images`, `paste_image`, `images_exist`, `get_settings`, `set_setting`, `open_link`, `check_spelling`, `suggest_spelling`, `get_prefs`, `set_pref`, plus the template and tool commands (`start_day`, `add_sections`, `refresh_section`, `run_pending`, `set_open_day`, `template_differs`, `apply_template`, `tool_settings`, `set_tool_setting`, `read_template`, `check_template`, `write_template`, `create_template`, `open_templates_folder`, `runnable_names`; see `areas/templates.md`), search's (`search`, `search_meaning`, `search_answer`, `search_words`, `search_locate`, `search_spans`, `search_ready`, `recent_searches`, `record_search`, `forget_search`, `clear_searches`; the index emits `search-ready` when built), the pod's (`pod_device`, `pod_status`, `pod_connect`, `pod_pair`, `pod_journals`, `pod_open_journal`, `pod_pairing_code`, `pod_start`, `pod_sync`, `pod_disconnect`; a device has one pod, `pods::device`, which they all act on; each sync emits `pod-synced`), the storage's (`storage_status`, `storage_connect`, `storage_check`, `storage_disconnect`, and `pod_restore` for a new pod, passed on to the pod; `areas/storage.md`), the reminder lists' (`reminder_lists`, `read_list`, `write_list`, `tidy_list`, `clear_completed_list`, `link_preview`; `areas/reminders.md`), and `take_in`. All except `show_image_menu` (sync: GTK menus are made on the main thread) are `#[tauri::command(async)]` so they run off the UI thread. Errors are `{ kind, message }`; the UI branches on `kind`.

The open journal is `AppState.journal` (a `Mutex<Option<Journal>>`). The last journal path is stored in `~/.config/dev.todayd.app/state.json`, together with the preferences (prefs.rs); every write there changes one key and keeps the rest.

## Dialogs

Yes-or-no questions (refreshing an edited section, applying the template to today, leaving a template with problems) use the app's own dialog (`dialog.tsx`, `ask()`), drawn like the settings panel. The native GTK dialog was used before and dropped on 2026-10-23: it shows its title twice (window title and heading). Pickers (folders, images) stay native, opened from Rust.

A box that must be finished (made, saved or cancelled) is a `Modal` (`dialog.tsx`), over the window: the settings panel and the new-note box. A click outside cancels it, but first asks "Discard …?" (Keep editing / Discard) when something typed would be lost: the modal's own component passes `unsaved`, and forms deeper inside call `useUnsaved(dirty)`. Its Cancel, X and Esc cancel without asking, as they are meant. A field that saves as it loses the focus saves before the modal goes. Rejected: such a box in place in the left pane (the new-note box first): a click on the log hid it with the pane, and it was back, half done, when Notes opened again (the developer, 2026-11-08).

## The app's words (i18n.tsx, core/locales/)

The app's own words are in English or Korean (2027-01-01, the developer: Korean, and where English reads more natural the label stays English). Every text the page shows goes through `t()` in `src/i18n.tsx`:

- **The English text is the key**, as in gettext: `t("Keep my version")`, `t("{n} of {limit} characters", { n, limit })`. The Korean is a line under that key in the one catalog, `core/locales/ko.json`. A text with no line stays English, which is how a word is left alone (Todayd, Pod, Markdown, the keys' names): nothing marks it, it is simply not in the catalog. English has no catalog.
- `tc("Open", "the journal that is open")` is `t()` for a word that means two things in two places: the catalog's key is `text|context`, and English shows the text alone.
- `tr()` is `t()` for a sentence with elements inside (a link, a bold word), so Korean can put them where it wants; `msg()` marks a text in a table whose user calls `t(label)` as it draws. A sentence is one key with placeholders, never fragments glued together: the two languages order their words differently.
- **A Korean line can ask for the particle after a value**: `{name:을/를}`, `{name:이/가}`, `{name:으로/로}`, picked by the value's last sound (`particle`).
- **Dates and numbers** take `locale()`: `ko-KR` in Korean, and in English the locale the call was written with.
- **The language** is the device's preference (`language` in `prefs.rs`: `en`, the default, `ko`, or `system`; `system` is Korean on a device set to Korean and English on any other, read from the web view's `navigator.language`). A device where none has been chosen is asked first, before the welcome screen and the tutorial (`LanguagePick.tsx`, drawn by `main.tsx` in the app's place: "English" and "한국어", the question in both languages; `language_chosen` in `prefs.rs` says whether the file holds a choice). It is read before the first render (`main.tsx`), and a change saves the text and loads the page again, so nothing drawn has to follow a change: a constant and a CodeMirror widget call `t` as a component does.
- **Rust reads the same catalog** (`todayd_core::locale::t`) for the little it words itself: an image's native menu, the page handing it the language in use, and a day's row in counts with its day summaries off (`daystats.rs`, `areas/day-log.md`). A day's title is worded in Rust too (`journal::day_title`, `10월 13일 화요일`): the page tells Rust its language once as it starts (`set_language`, before the app is drawn), since "the same as the computer" is settled in the page.
- **What is not translated**: what is written into the journal's files (section names, templates, the tutorial), what is sent to the agent (its guides are prompts; it answers in the language it is written to), and, so far, errors worded in Rust or on the pod and the pod's shared-note page.
- **Tests** run in English and read the English texts as before. `i18n.test.tsx` holds the catalog to the source: every key is a text some `t`, `tr` or `msg` (or the native menu, or `daystats.rs`) still names, with the same placeholders and edges; `core/src/locale.rs` checks the same file from Rust.

The Korean's voice: 해요체 for sentences, plain noun phrases for buttons and labels ("이번 주 계획", not "계획하기"), worded as a Korean app would say it, not after the English.

Rejected: keys by name (`settings.theme`) with an English catalog beside the Korean one, which is the usual shape with a library: every text would move out of the code that shows it, the tests would read names or load a catalog, and "leave it English" would still need a line. Following a change of language in place (a React context): the editor's widgets and the module's constants are outside React, and a change is rare enough for a reload. A library (i18next, FormatJS): plurals and message formats Korean doesn't need, for a function of twenty lines.

## Line endings

`read_day` reports `lf`, `crlf` or `mixed`. For `crlf` the editor sets CodeMirror's `lineSeparator` so the text is written back with CRLF. `mixed` cannot round-trip through CodeMirror, so those files open read-only.

## Save logic (App.tsx)

- The document lives inside CodeMirror, not React state. Each opened day mounts a new `Editor` (via a changing React `key`), which gives it a fresh undo history.
- Save state (`date`, `mtime`, `dirty`, `conflict`, timer) and the current `today` are in one `useRef` object, because callbacks handed to CodeMirror, timers and window listeners are captured once and must not see stale values.
- `exclusive()` is a promise queue that serialises saves so they cannot interleave.
- The editor shows a day or a daily template ("Edit template", TPL-6): `session.editing` names the open template, `date` is then empty, and `flush()` checks the text (`check_template`) and writes through `write_template` instead of `write_day`. Text with problems is held (`held`, status "Not saved"); leaving or closing the window asks "Keep editing" or "Discard changes", which puts the file back as it was opened. Everything else in the save path is shared.
- `flush()` saves if dirty. Switching days and closing the window flush first. Switching is refused while a save is failing or in conflict, so edits are never dropped silently.
- `session.saved` is the open day's text as on disk at the last load or save. When the file changed on disk (a save finds it changed, a sync received or deleted it, or the window gets focus), `takeIn` reads it and applies the merge of `saved`, the editor's text and the file as one transaction with no user event (so neither stamped nor guarded) and no undo step; with edits left unsaved it saves again. The conflict banner stays for a file that is gone while there are edits.
- When the day ends the open day is left alone and a banner offers the new today; only an untouched, fileless today is swapped for the new one automatically. The same happens when a later day start makes today the previous day again (the banner says so).

## Environment notes

- Toolchains are managed by `mise`: prefix commands with `mise exec --` if `cargo` is not on PATH in a non-interactive shell.
- **On a Mac** (since 2026-12-07; `epics/beta-macos.md`): `brew install mise librsvg`, then `mise trust && mise install` in the repo; Apple's Command Line Tools are enough until a build is signed. The Rust tests are `cargo test --workspace --exclude todayd-nitro-init`: the sandbox's init is Linux system calls and doesn't build. The app's, `core`'s and `mcp`'s tests pass; about 25 of the server programs' fail for what a Mac lacks, not looked into one by one: the router's and the session's connect from `127.0.0.2` and the like (a Mac's loopback has `127.0.0.1` only), `/proc` (the router's open files), `git lfs` not installed (`pod`'s git storage and `kept.rs`), the agent's Python test, and six of `pod/tests/agent.rs`. Those are judged on Linux. The disk doesn't tell capitals apart: no two files in a folder may differ by them only.
- Journals kept inside the repo for development (`My Journal/`, `test-journal/`, `desktop-2/journal/`: a second computer for sync tests, git-ignored) are excluded from Vite's watcher (`vite.config.ts`) and Tailwind's class scan (`index.css`). Without that, every save reloaded the page in `tauri dev`, which shows as a white flash. Add any new in-repo journal folder to both lists.
- The dev server compiles the page as it starts (`server.warmup` in `vite.config.ts`: the entry and `index.css`), not at the window's first request: `tauri dev` starts it before it builds the app, and without the warm-up a cold start's window stayed black 2 to 3.5 s while the page was compiled for the first time (0.3 s with it; a separate server and a crawl of the page's 111 requests, 2026-12-17). A release build has no dev server and never had this wait.
- The first Rust build takes about a minute; `target/` (at the repo root, for the whole workspace) grows to several GB.
- Every dependency is built optimized in debug builds too (`[profile.dev.package."*"]` in `Cargo.toml`): the Rust tests run in about 50 s, not 100, and the first build after `cargo clean` or an upgrade takes a few minutes longer. `cargo test` runs the test binaries one after another, so the whole is the sum: the longest are the pod's agent tests, about 13 s (2026-12-06). Code this fast can make two saves in one millisecond: a test of "the later save wins" waits a moment between them (`pod/tests/sync.rs`).
- To drive the real window for a check on this machine: screenshots with `grim -g`, typing with `wtype`, and clicks through Hyprland's Lua dispatch, for example `hyprctl dispatch 'hl.dsp.cursor.move({ x = 833, y = 153 })'` then `hyprctl dispatch 'hl.dsp.send_shortcut({ mods = "", key = "mouse:272", window = "class:todayd" })'`. Ask before doing this while the developer is using the desktop; synthetic input lands wherever focus is.
- **WebKitGTK crashes seen here, none with a frame of ours:**
  - A segfault in `libwebkit2gtk-4.1.so.0` (+0x17cc385) on the main thread while GTK passed an input event to the webview: three times on 2026-10-25 and -26, after webkit2gtk-4.1 2.54.1, gtk3 3.24.52 and omarchy 4.0.6 arrived in the same minute (2026-10-24). GTK's frames sit in its clipboard and selection code, so the suspect is Omarchy's clipboard history (`wl-paste --watch`, which asks the copying app for its data at each copy); not proven. Untried: `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
  - Closing the window has twice ended with WebKitWebProcess aborting inside Mesa's exit cleanup (`free(): corrupted unsorted chunks`), after the day was saved. Nothing to fix unless it happens while the app is in use.
  - `ELIFECYCLE Command failed with signal SIGTERM` from `pnpm tauri dev` with no core dump is the background task being stopped, not a crash.
- Click positions in WebKitGTK can be checked headlessly: a scratch page bundled with `vite build` (the editor's extensions and theme), loaded in a `WebKit2` 4.1 `WebView` from Python (`gi`) in a `Gtk.OffscreenWindow`, with native clicks sent as `Gdk` button events; it needs `WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 LIBGL_ALWAYS_SOFTWARE=1`. Used on 2026-10-22 to find the section-bar margin bug; not a committed test.
