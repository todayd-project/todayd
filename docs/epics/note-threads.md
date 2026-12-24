# Epic: Threads on a note

Status: **NT-1, NT-2, NT-3 and NT-6 built by tests, 2026-11-30; the pod `my-pod` on this build and My Journal converted on the laptop the same day (12 chats to threads, 10 memories to the trash); the phone not yet on it. The developer's first look found the thread starting most of a screen under the document (fixed: the flow layout's rules lost to the editor's theme). NT-4 and NT-5 built by tests the same afternoon. After a look at it the developer cut the design to one thread a note, folded when the note opens: NT-3's several threads, NT-5's list and NT-6 were taken out again the same day (by tests, not yet seen).** How it works: `areas/notes.md`, Threads.

## Goal

A note's page has a chat beside its document: bubbles, a message box, Clear. It is the one place in the app that works differently from Today, and it leaves me a decision each time I come back: clear the chat or keep it. The developer, 2026-11-30: "the chat window triggers me mental burden whether the chat history should be cleared or kept"; "the chat interface on the note page adds one diverging UX".

The chat goes. A note has **threads**, as a log on Today has one. The note stays the refined artifact; a thread that changed it stays whole and can be found again from the version it made.

## Shape

- **The page is one column, read like a long log with its replies.** The document, then under it the last thread, in the day log's own look: the rail, the posts' headers, "Reply…", Ctrl+Enter. No side pane, no Chat button, no bubbles, no message box.
- **A thread is not a chat.** What I write in it is mine and stays as written: a note on what I changed, a finding, what to check next. The agent answers only a post that asks it, by `//`, the trigger word or Ask, as on Today. A thread can have no agent in it.
- **One thread a note, folded** (the developer, 2026-11-30, after seeing several threads a note built: "the multiple threads per note is wrong. We should have just one thread", "folded like we do for Today view's threads"). The note is the entry, every post under it a reply. When the note opens, the replies of the last 24 hours are shown and the earlier ones are one line, "10 earlier comments"; with none that recent the thread is one line, "12 comments · Ada 14:02", which a click unfolds. The posts are drawn flat, the first as the others. A part of the note is pointed at with a link to its section, not with a thread of its own. At first: several threads, each with its time, the last one open and the earlier ones in a list, a new one started by "New thread…".
- **Nothing to clear.** A run gets the note and its own thread, not the other threads, so an old thread costs nothing. Clear, the nudge to clear and the note's `memory.md` go.
- **A thread and the version it made point at each other.** Where the agent's change from a thread landed, the thread has a line ("Changed the note · 12:43") that opens History at the document before it. A version in History names its thread and opens it. A change I type by hand carries no thread: History says "by me" and its time.
- **One file a note**, `notes/<name>/threads.md`, in the day log's format: an entry is a thread, its replies the thread's posts. The document's file holds no thread (rejected: reply markers in the note's own file, as a day has them; the note is what is exported, merged into and read by the agent).
- **The document and the threads are two editors stacked in one scrolling page**, so they read as one.
- **The agent's run in a note's thread is a day thread's**, with the note as its context. It changes the note with `edit_note`; `write_up` and the chat's own prompt and role go.

## Gaps this opens

- **A long note puts the thread far under the title.** A count by the title ("3 comments ↓") that jumps there, and shows that an answer landed while I read the top.
- **A suggestion that waits isn't seen** (the developer's screenshot, 2026-11-30: "The updated chart is waiting on … for you to approve", and nothing to approve in view). With the thread under the document, the suggestion is a scroll away from the post that says so; the post should take me to it.
- **The answer loop's rule for a chat** (`requests::unanswered_chat`: every post of mine is a request) is replaced by the day's.
- **What reads `memory.md`** (the chat's prompt only) and what counts a note's chat (the export row's "1 note", sync's `is_note_file`) follow the rename.
- **The phone**: the Chat button's switch between document and chat goes; one scroll, as on the desktop.

## Stories

### NT-1 The thread under the document

The chat pane is replaced by the thread view over the same file, renamed `threads.md`, under the document in one scroll. A post of mine asks the agent only by `//`, the trigger word or Ask. Each existing chat is converted once to one thread and the conversion deleted (the developer is the only user). Clear, the nudge, `memory.md`, `NoteChat.tsx` and `src-tauri/src/chat.rs` go.

Done when: a note's page shows its document and its last thread in one column; a post without `//` gets no answer and one with it does; no bubble, Clear or Chat button is left; My Journal's chats are threads.

**Built by tests, 2026-11-30; My Journal converted the same day.** The page is one scrolling box of two editors in flow (`src/flow.ts`; `Editor`'s `flow` and `threadsOf`), the threads' editor always in a thread's view (`noteThreads` in `entries.ts`). The file is `threads.md` (`notes::threads_key`), asked by the day's rule (`requests::unanswered`). Not as planned: the conversion is a script run once, `scripts/chats-to-threads.py`, not a step at the app's start (the dev app runs on My Journal and takes each build as it compiles, so a start-up step would have converted it half built); and `src-tauri/src/chat.rs` is trimmed to `posts.rs` rather than gone, as a log's card in New draws a thread from it. `is_note_file` keeps the names `chat.md` and `memory.md`, for their deletions in the pod's index; the script was deleted the same day, once My Journal was converted. Run on My Journal 2026-11-30 after the pod took this build: 12 chats made threads, 10 memories to the trash. The phone needs this build before it syncs: a build from before refuses `threads.md`. Tests: `src/notethreads.test.ts`, `src/notedoc.test.tsx`, `a_notes_threads` (core `notes.rs`), `in_a_notes_thread_a_post_of_mine_asks_only_as_on_a_day` (core `requests.rs`), `it_answers_in_a_notes_thread_with_the_document_in_mind_and_only_when_asked` (`pod/tests/agent.rs`).

### NT-2 One run for a day's thread and a note's

A note thread's run is the day role with the note in its context and only its own thread as the conversation. `edit_note` makes its changes; `write_up` and the chat role go (`areas/prompts.md`).

Done when: asked in a note's thread to change the note, the agent's change waits as suggestions as an edit from a day does; the prompt of a run holds no other thread of the note.

**Built by tests, 2026-11-30.** The role is `Note` (the day's words on `//`, later replies and `[no reply]`; the chat's on length), its last system block `note_context`, its conversation the thread alone (`conversation(None, …)`). `write_up`, its prompt, the write-up's settling, Clear, the memory's fold and the clear route are deleted, with their tests. An answer under a note now lists the pages it read, as on a day (the chat had no fold for them). Until 2026-12-07 a mail was drafted in a day's thread only; since then under a note too, the draft kept in the note's comments (`areas/agent.md`, My mail). Tests: `a_change_asked_in_a_notes_thread_waits_as_suggestions_on_the_document`, `from_a_notes_thread_it_posts_on_today_linking_back_and_sets_a_reminder`, `an_image_in_a_notes_thread_is_read_once_and_in_the_conversation` (`pod/tests/agent.rs`); `a_notes_thread_goes_to_the_model_alone_without_the_notes_other_threads` and the roles' test (`answers.rs`).

### NT-3 Several threads

"New thread…" by "Reply…". The folded line of earlier threads, its list, one opened in place. The count by the title.

Done when: a second thread started on a note is the one open the next time; the first is in the list and takes a reply the agent answers.

**Taken out, 2026-11-30: a note has one thread** (above; `areas/notes.md`, One thread a note, folded). The count by the title went too, later that day (the developer: "That's distraction"). Tests: `src/notethreads.test.ts`. As first built: "New thread…" stood under the open thread, where a day's thread has "Back to the day", a row under "Reply…" rather than on its row: "Reply…" isn't there while an empty reply is open or a post waits for Ask, and the way to a new thread should be. The count by the title counts the open thread's posts ("4 posts ↓"). Tests: "a note's several threads" in `src/notethreads.test.ts`.

### NT-4 A thread and its version

A version written by the agent keeps its thread (`versions.jsonl`); the thread's line where the change landed; History names the thread.

Done when: from a thread's "Changed the note" line I reach the document as it was before, and from that version the thread.

**Built by tests, 2026-11-30, not as planned.** The file's versions can't say which thread a change came from: the agent drafts it, and the version that holds it is written by the device I approve it on, as mine. So the pod keeps its own record a note (`pod/src/agent/changes.rs`, `changes.json` in the note's folder of the pod's data, the last 60): a draft from `edit_note` waits there with the thread asked in, the file's rev and the document as it was; once none of the agent's suggestions on the note is left, a document that differs landed and is kept with the rev before and after, and one rejected whole is dropped (`changes::settle`, with the router's looks). For a thread under the note the agent then posts in it, not as new: "Changed the note. [The note before](todayd:history/<name>/<rev>)". The link opens History at the newest version up to that rev (`journalFileOf`, `NoteHistory`'s `before`); a version made by a change that landed says where it came from under its text, and a click opens that thread (`NotePast::from`; `notes/<name>/threads.md#<time>` opens the note's page on that thread, `showNoteThreadAt`). Not covered by a test: `from` on the pod's history (the test journal keeps no version of a file it was started with). Tests: `a_change_asked_in_a_notes_thread_waits_as_suggestions_on_the_document`, `a_change_rejected_whole_is_kept_nowhere` (`pod/tests/agent.rs`); `src/notehistory.test.tsx`; `src/copylink.test.ts`.

### NT-5 What else changed the note

Part of the first build (the developer, 2026-11-30). A merge of logs and a request from a day's thread change a note too. The list of earlier threads holds them as rows that link to their day, so "what changed this note last" is always answered there. A past day is frozen, so a follow-up is a new thread on the note.

Done when: after a merge and after an `edit_note` asked from Today, the note's list has a row for each that opens the day's thread.

**The list taken out, 2026-11-30, with the several threads it was part of; the record stays and History names where a version came from** (the developer chose History alone over a line of its own on the page). As first built: the same record (NT-4) keeps a merge as it lands (its first log's link and words, "and 2 more") and a change asked in a day's thread once approved. The page reads it when a note opens and when its document or suggestions change (`POST …/notes/changes`, `api.noteChanges`), and the line over the open thread lists them with the threads, the latest first: "1 earlier thread · 2 changes from elsewhere"; a merge's row says "merged", a day's "asked on a day", and a thread that changed the note "changed the note". A row from elsewhere opens its day's thread. Gaps: a note with no thread of its own shows no line, so its merges are only in History; changes from before this build aren't in the record; a merge's row is not tested against the pod (only the list's drawing, `src/notethreads.test.ts`).

### NT-6 A thread from a selection

Text selected in the document, then "New thread…": the selection is quoted in the thread's first post. No anchor is kept (an anchor has to survive the agent rewriting the section; a section's own thread waits for a need).

Done when: a thread started from a selection opens with the quote, and the agent asked there speaks of that part.

**Taken out, 2026-11-30** (the developer: "no text selection and thread. Only one note wide thread. People will use the link on the specific section of the note to refer to in the thread"). As first built (`threadQuote`; the selection counts only while the document has the focus, so one left there earlier isn't quoted). Not tried against a model. **A comment on a selection, in the one thread, 2026-12-09** (the developer: the selection as context for a comment, no side view): `areas/notes.md`, The comments.
