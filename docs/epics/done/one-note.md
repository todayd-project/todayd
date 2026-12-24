# Epic: One kind of note

Status: **done, 2026-11-28.** My Journal is converted on the laptop and its pod, and the conversion is deleted (NOTE-6) at the developer's word, before the phone took the new build: what the developer still has to look at is in `to-try.md`.

## Goal

The app has topics and plain notes, two kinds of one thing that I have to choose between and convert. It gets one: a **note**. Every note is what a topic is today: logs can be added to it, it has New, a summary, merges and a chat. The plain note goes, and so does the word "topic", in the app, in what the agent and the MCP server say, and in the journal's folder.

An index stays as it is: a file of links that sorts notes into groups.

## Where the journal stands

My Journal has about 25 topics and about 135 plain notes: 65 mirrors of this repo's docs, the notes brought in from Keep, and short private ones. Sized at ten times that: 1,600 notes.

## Shape

- **One kind of file.** A `.md` file in `notes/` is a note unless its front matter says `kind: index`. `kind: note` is no longer written or read; any other `kind` is a note, as now.
- **What goes:** the Topic | Plain note switch in the new-note box; "Make it a plain note" and "Make it a topic" with the Merge first / Leave them out question; the page's icon in a row and the muted "note" by a title (every note has its colour dot); the agent's `topic_kind`; the `note` flag of `create_topic` (agent and MCP); the `(note)` marks in lists; every refusal that names a plain note (route, add, merge, summary, write-up, chat).
- **The agent's `create_note`** (a note with its title and text in one call, filed in an index) and `create_topic` become one tool.
- **The folder is `notes/`.** `topics/<name>.md` becomes `notes/<name>.md`, with each note's `chat.md` and `memory.md` folder. An index's links (`<name>.md`) and a note's links to days (`../2026-11-08.md`) don't change; a day's links to a note (`topics/<name>.md`) do.
- **The chat.** Every note has the Chat button. A note whose chat is empty already opens with the chat folded, so an old plain note's page looks as it does now until I press it.
- **The words.** Topics tab → Notes; "New topic" → "New note"; the search group, the Tools page, settings, the guides (`core/guides/topics.md`, `files.md`), tool names and descriptions, the agent's replies, the MCP tools (`create_note`, `read_note`, `edit_note`, `list_notes`). The code's own names follow where a model or I read them; the rest is renamed as its file is touched, not in one sweep.

## Gaps this opens

- **The "Add to" list** of a log's menu lists every active note: 25 rows become 160, then 1,600. It needs a filter box, or the notes used lately first.
- **Route now** judges every active note. Past 15 it shortlists by meaning already; not yet looked at with 160.
- **An old plain note's own text read as the app's.** A `>` quote at its top was its own and would read as its summary; a `## New` list of day links was its own and would read as logs waiting. The conversion lists such notes before changing anything.
- **The project-doc mirrors.** A log merged into one is overwritten the next time the script that mirrors them writes it. The script stops writing `kind: note`.
- **"Keep it as a note"** on the send button means a post the agent doesn't answer. It needs another word.
- **A note's history on the pod** is kept by path: after the move a note's History would start again unless the history moves with it (it does: `Store::moved_past`).
- **The scope line of a note I started by hand.** A topic I made and wrote in myself got its line once it held text; now it gets one with its first log, so Route now judges it by its title and headings until then.

## Stories

### NOTE-1 One kind, in the core and the pod

`Meta::note` and what hangs on it go: `as_note`, `as_topic`, `new_note_file`, `Journal::create_note`, `topic_to_note`, `note_to_topic`, the Tauri commands, the pod's checks in `topics.rs`, `summaries.rs`, `answers.rs`, `tools/topics.rs`, `tools/notes.rs`. Summaries as Q1 decides.

Done when: a file with `kind: note` is routed to, merged into and answered in its chat as any other; the plain-note tests are gone and tests cover an old note taking a log, a merge and a chat.

**Built by tests, 2026-11-28.** `Meta::note` is gone; `kind: note`, and any kind but `index`, reads as no kind. The app's side went with it, since it read the same field: the box's switch, the menu's two conversions and their question, the page's icon. The agent's `topic_kind` is gone and `create_topic` has no `note`; `create_note` (a file with its text in one call) stays for NOTE-4 to fold in. The scope line by Q1: `summaries::next` writes none until the file has a log in New or Sources. What changed with it and wasn't asked: the agent's `edit_topic` now changes an old plain note's document, which it refused; a file of a mistyped kind (`kind: indx`) is routed to as any note. Tests: `a_note_of_the_old_kind_takes_a_log`, `a_note_of_the_old_kind_is_answered_in_its_chat` (which also holds that no scope line is written into it), `an_index_is_never_routed_to_or_merged` (`pod/tests/agent.rs`); `what_the_routine_does_with_a_topic` (`summaries.rs`); `a_note_of_the_old_kind_and_a_kind_the_app_does_not_know_are_topics` (`journal.rs`); the pane's row and box in `daylist.test.tsx`.

### NOTE-2 The folder moves to `notes/`, once

`topics::FOLDER` is `notes`. A conversion run once on My Journal with sync quiet: on the pod's store the files, their chat and memory folders, their history and what the pod keeps by path (scopes, the decision log, the search's records); in every day file, the links to a note; `kind: note` taken out of each note's front matter. Each device then takes the journal again, or does the same move at its first start. Before it changes anything it lists the notes of "Gaps": a `>` at the top, a `## New` of links.

The conversion is a script or a start-up step with a marker, **deleted once My Journal and the test journals are over**: no build reads `topics/` after that.

Done when: My Journal opens from `notes/` on the laptop and the phone with every note, chat, link and History as before; no file is left in `topics/`; a note's link in a day opens it.

**My Journal converted, 2026-11-28, on the laptop and its pod `my-pod`; the phone and the MCP server not yet.** The laptop's copy at 11:53, by the dev app rebuilding itself while open, before the pod had the new build: its sync was refused by the old pod and changed nothing there. The pod at the second deploy: the first refused to unlock, because a pod reads its journal back from its store through the path check, which no longer took `topics/` paths; they are taken until the folder is converted (`sync::paths::check`; `a_journal_kept_from_before_comes_back_and_is_converted_for_good`, `pod/tests/kept.rs`), which also answers what wasn't known below: the folder is back before `Journal::open` runs. The sync after, 12:19: 232 files under `notes/`, none under `topics/`, no error; 15 notes took the pod's copy with the laptop's kept as a backup (14 mirrors of these docs, written again by the script, and one note the agent had changed on the pod). Not seen: the pod's own list of the plain notes whose text now reads as the app's (its log can't be read from the host), and a note's History.

**Built by tests, 2026-11-28.** `core/src/onenote.rs`, called from `Journal::open`, so the app, the pod and the MCP server each convert the folder they open, to the same bytes; how it works is in `areas/notes.md`. On the pod the store's scan finds the moved files and `Store::moved_past` lists their versions under `notes/`. Not as planned: no pass over the pod's store by itself (the folder is converted and the store reads it, as it reads any change on its volume), and the pod's own data for a note stays under `topics/<name>/`. Not known, and to find out at the first deploy: whether a pod that keeps its journal in an object store has its folder back before `Journal::open` runs. Tests: `onenote::tests`, `a_note_moved_from_the_old_folder_keeps_its_history` (`store.rs`), `a_journal_from_before_is_served_from_the_new_folder` (`pod/tests/agent.rs`).

### NOTE-3 The app says "note"

The tab, the box (a name only), the rows (a dot each), the header's menu without the conversion, the search group, Tools, settings. The log's button and its marks as Q2 decides. The "Add to" list's filter. "Keep it as a note" reworded.

Done when: the word "topic" is nowhere on the screen; a new note is made with a name alone; the list is usable with 1,600 notes (a test).

**Built by tests, 2026-11-28.** Every string the app shows says note; →N and N on a log; the log's menu lists the eight notes changed last under a box that finds another (`Topic::updated`, `MOST`; test in `topicmenu.test.tsx`, with 40 notes). "Just a note" is "Just a log", an index is "opened as text". Not looked at: the screens themselves, and the menu with 1,600 notes.

### NOTE-4 The agent and the MCP server say "note"

The guides, the tools' names and descriptions, the replies, the MCP tools and the server's instructions. `CLAUDE.md` and the memory of this repo's sessions name the new tools.

Done when: asked "make a note for X" and "add this to my X note", the agent does each with one tool; no prompt, guide or tool description says "topic" or "plain note".

**Built by tests, 2026-11-28; not tried with the real model.** The tools are `list_notes`, `read_note`, `create_note`, `set_note`, `add_to_note`, `remove_from_note`, `merge_note`, `edit_note` (the agent's and the MCP server's); `create_note` is one tool, a title alone or with its text and an index, its title cleaned for a file's name where `create_topic` refused it. The guides, prompts, tool descriptions and replies say note. Left as it was: a tool's input is still named `topic` (`{"topic": "Balcony garden"}`), since a merge's `note` is already my word on how to merge; the guide's name, `topics`, which settings keep; the router's answer, `{"topics": […]}`. A workflow planned before and not finished names the old tools and stops at its next step. The prompts changed in their words only, and none was tried again with a model.

### NOTE-5 Docs and the script

`areas/topics.md` and `areas/topic-indexes.md` renamed `areas/notes.md` and `areas/indexes.md`; `use-cases.md`, `architecture.md`, `mcp.md`, `CLAUDE.md`; the script that mirrors them without `kind: note` and writing to `notes/`.

**Done, 2026-11-28**, in part: the two area files have a new top that says what a note is now, and their paths say `notes/`; their text below still says "topic" and says so. The script reads `notes/`, or `topics/` in a journal not converted, where it still writes `kind: note` for the pod there; a renamed doc's note follows it (`RENAMED`).

### NOTE-6 The conversion deleted

After the developer has used the converted journal on both devices: the conversion and its marker go.

**Done, 2026-11-28**, at the developer's word before the phone had the new build (the release was installed, not yet opened or paired again), after a check of My Journal's files against the copy of 11-25: all 205 notes in `notes/`, no `kind: note` left out of the trash, no link the conversion broke, the chat folders moved; two former plain notes open with a `>` line, now their scope line ("Bread recipes", "Balcony garden"), both lines the agent's in its words; none has a `## New`. Deleted: `core/src/onenote.rs` and its call in `Journal::open`, the `topics/` arm of `sync::paths::check`, `Store::moved_past` and its call in `agent::topics::route`, `RENAMED` and the `topics/` fallback in the script, and their tests. The phone's release of 12:27 was built before the deletion and would have converted its own folder, but was replaced unopened by one of 13:15, built after it: the phone takes its notes from the pod, by the reading below. A build after this one meeting a `topics/` folder, by reading the sync: those files don't pass the check, so its sync never sees them, its record of them meets the pod's deletions and is dropped, and it takes `notes/` from the pod; the folder stays on its disk, unread.

## Decided

- **Q1 Summaries on the old notes** (the developer, 2026-11-28, after asking when a line is rewritten and by which model): a scope line is written once a note has taken its first log, waiting in New or merged; until then it is routed by its title and headings, and a note I only write by hand is never read or changed for it. Asking for one on its page still writes it. Rejected: as a topic worked, a line on every note that holds text, which was about 135 calls to the reasoning model at the conversion, 135 of my files changed, and the private notes read by the model.
- **Q2 The log's button**: `12:40 N N →N`, each N in its note's colour. Rejected: a small page with an arrow and a coloured dot for each note (letters were chosen over dots on 2026-11-07).
- **The folder** (the developer, 2026-11-28: I'm the only user, so a one-time move is acceptable; the code for it goes afterwards): `notes/`. Rejected: keeping `topics/` under an app that says "note" everywhere.
