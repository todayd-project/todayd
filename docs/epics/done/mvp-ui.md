# Epic: MVP desktop UI

Status: done (2026-10-17; started 2026-10-15). Deferred: MVP-1's missing-folder handling, see `progress.md`, "Known gaps".

## Goal

A working desktop app I can use every day: today's log, where I keep adding entries and can edit earlier ones, and a list of past days' notes. Everything is stored in plain markdown files. The UI stays as simple as possible.

When this epic is done, I can:

- open the app and keep adding log entries to today's page all day,
- edit any earlier entry,
- see the day's log move into the list of past days when the day ends,
- open and edit past days,
- get around the app from the keyboard.

Use cases covered (`use-cases.md`): Write about today, Look back at earlier days, Log as I go, Fix an earlier entry, Close the day; partly Choose when a day ends.

## Out of scope

Search, the agent (answers, subtitle, opening entry, reports), reminders, phone and HTTP capture, attachments, sync and the pod, handling outside edits that break the entry format, and deleting days. (Deleting an entry came in with MVP-6 on 2026-10-17: emptying its text removes it.) The day log format should leave room for these, but none of them is built here.

## Stories

Status values: done, partly done, to do.

### MVP-1 Choose my journal folder

Status: done, except missing-folder handling, deferred on 2026-10-17 as an edge case (picking, reopening and the My Journal default work)

I pick a folder for my day logs once, and the app reopens it on every launch.

Done when:

- On first launch the app offers `~/My Journal` (created if it doesn't exist) or a folder of my choice. Done.
- The chosen folder is reopened on every launch. Done.
- If the open folder goes missing (renamed, moved, deleted, unmounted), the app says so in plain words and offers to choose it again; it never shows a missing folder as empty days or writes into another folder that appeared at the old path.
- Unsaved text stays in the editor until a folder is chosen again, and is then saved there.
- On launch, if the last folder is gone, the welcome screen names the folder it was looking for.

Done so far (2026-10-15):

- The folder of day files is called the journal throughout code and docs (`Journal` in `journal.rs`; commands `pick_journal`, `restore_journal`), replacing "vault". The saved key in `state.json` is now `last_journal`.
- Welcome screen: "Use My Journal" creates or reuses `~/My Journal` (`Journal::create`, commands `default_journal` and `create_default_journal`) and shows its full path; "Choose another folder" opens the native picker.
- Test data lives in `test-journal/` in the repo: four day files in its root, plus edge-case files that must stay ignored.
- Checked in the running app: a journal folder was chosen and the first entry of the day created `2026-10-15.md`.

### MVP-2 Day log format

Status: done (2026-10-15)

The basic markdown format of a day's file: how entries, their times and their metadata are written so the app can show them as entries and the file still reads well without todayd. To be refined in later epics (sources, reminders, agent answers).

Done when:

- The format is written down in `architecture.md`.
- Reading a day's file and writing it back changes nothing the user didn't change.
- A day file written by hand, or without any entry tags, still opens and shows its text instead of failing.

Done so far (2026-10-15):

- Format: one `<!-- entry HH:MM[ edited ...][ rest] -->` comment line per entry, oldest first; text before the first marker is a preamble. Written down in `architecture.md` ("Day log format"); the rejected alternatives are in `decisions.md`.
- `src-tauri/src/daylog.rs` parses a day's text into a preamble and entries, and back. Unit tests cover a byte-for-byte round trip (CRLF, BOM, no final newline, no markers), near-miss lines staying text, and `marker_line` output parsing back.
- Used by the day list preview (to skip marker lines). MVP-3 draws entries with a TypeScript copy of the marker check; MVP-5 (append) and MVP-6 (edit) build on the Rust module. `test-journal/2026-10-14.md` uses the new format.

### MVP-3 Show a day as entries

Status: done (2026-10-15; seen in the running app 2026-10-16: entry headers on today and on Oct 15)

The main view shows a day's file in the day log format (MVP-2) as entries instead of raw text: each entry's text under a quiet header with its times, and no comment syntax in sight. This story is about how a day looks; adding entries (MVP-5) and the edit/save/cancel flow (MVP-6) come later.

Done when:

- Each entry shows a small, muted header with its creation time, plus its edit time and source when the marker has them. The text is the main thing on the page.
- Marker lines (`<!-- entry ... -->`) never appear as raw text in the main view.
- Text before the first marker shows above the entries. A file with no markers looks as it does now.
- Today and past days are drawn the same way.
- Days stay editable as they are now, and saving writes back only what I typed: a marker can't be damaged by accident while editing around it.
- Settles the open question below on rendered markdown versus styled raw text.

Done so far (2026-10-15):

- `src/entries.ts`: marker lines are drawn as muted headers (time, `edited ...`, source) inside the existing editor, for today and past days alike. A guard keeps typing and deleting from breaking a marker (see `architecture.md`, "Showing entries").
- Settled: styled raw markdown, not rendered (`decisions.md`).
- Day list previews skip marker lines.
- Checked with a throwaway Node script against the real module: the TypeScript marker check matches the Rust near-miss cases, and the guard handles Backspace and Delete next to a header, typing at either edge, deleting across entries and select-all-and-delete. There is no frontend test runner, so this is not in the repo.

### MVP-4 Open on today

Status: done (2026-10-16; checked in the running app)

The app always opens on today's log, ready for a new entry.

Done when:

- Launching the app shows today, with the date clearly marked as today. Done.
- The cursor is in the place where I add a new entry. Done: today opens with the cursor at the end of the log, where Ctrl+Enter (MVP-5) starts the next entry.
- Opening the app creates no file for a day with nothing written. Done.

### MVP-5 Add an entry to today

Status: done (2026-10-16; Ctrl+Enter checked in the running app, the 15-minute rule not yet seen starting an entry)

I type an entry and submit it; it appears at the end of today's log with its creation time.

Done when:

- Starting an entry from the keyboard gives it its creation time. (A button was tried and dropped as confusing; keyboard only.)
- The day's file is updated right away, so nothing is lost if the app closes.
- The first entry of the day creates the day's file.

Done so far (2026-10-16):

- Settled: entries oldest first, written in the log itself like a text editor; Enter is a new line. A new entry starts when typing resumes at the end after 15 minutes without text edits, or at any time with Ctrl+Enter (`decisions.md`). A composer box under the log, a manual-only version and a + button were tried and dropped.
- `entries.ts`: `startEntry` (marker after a blank line, cursor under it, reuses an empty last entry, refuses after midnight) and `dayLog` (the pause rule, plus edit stamps for MVP-6). Times come from the webview's clock. Autosave (0.8 s, and on close) writes the file; the first entry creates it. Checked with a throwaway Node script (28 cases with MVP-6), not in the repo. In the running app (2026-10-16): the cursor starts at the end of today's log, and Ctrl+Enter works; the pause rule starting an entry is not yet seen.
- `daylog::append_entry` (with tests) computes an append to a file without the editor; kept for phone and agent captures, not used yet.
- Not handled: pasting after a pause doesn't start an entry; text typed on a day with no entries starts one only if typed on its own line.

### MVP-6 Edit an earlier entry

Status: done (2026-10-17; checked in the running app: editing today's second entry stamped only its marker, `edited 00:11`)

I can change any entry in today's log. Once changed, it shows when it was last updated next to when it was created.

Done when:

- ~~I can open an entry for editing, save it, or cancel without changing it.~~ Replaced (2026-10-16): entries are edited in place, as in a text editor; Ctrl+Z is the way back.
- An edited entry shows both its creation and its last-update time.
- Only that entry's text and update time change in the file.

Done so far (2026-10-16):

- `dayLog` in `entries.ts` stamps `edited HH:MM` into an entry's marker when the user changes its text (not whitespace, undo/redo or programmatic changes). The stamp joins the edit's undo step. Today's last entry is not stamped while still being written (the 15-minute rule). Checked with the throwaway Node script, not in the repo.
- 2026-10-17: the header shows "Edited ..." (capitalised). While an entry is being edited its header keeps the edit time it showed before (none if never edited); the new time appears once the cursor leaves the entry or the editor loses focus. The file is still stamped right away.
- 2026-10-17: an entry whose text is deleted goes entirely, header included, when the cursor moves out of it (any entry, any day; Ctrl+Z restores it). This also removes a new entry started and left empty (MVP-5).

### MVP-7 Browse past days

Status: done (2026-10-16; the list and opening a past day checked in the running app, Ctrl+PageUp/PageDown not yet)

A list of past days that have a log, newest first. Opening one shows its entries in the same way as today, but without adding new entries.

Done when:

- The list shows every past day with a log, grouped so it's easy to scan.
- Opening a past day shows its entries with their times.
- Getting back to today takes one click or one key.

Done so far (2026-10-16):

- Past days show as entries with their times (MVP-3); new entries are not offered on them (Ctrl+Enter and the pause rule are today only).
- The list opens beside the note, sliding open: from a strip along the window's left edge (with a ☰ hint), or with Ctrl+B. The small calendar button was dropped as hard to hit (`decisions.md`). Opening a day from the list keeps the list open for previewing; it closes 3 s after the user starts working in the note.
- Back to today: Esc, or "Back to today" in the header. Ctrl+PageUp/PageDown step to the previous/next day with a log.
- Later: each day's AI summary in the list instead of its first line.

### MVP-8 Edit entries in a past day

Status: done (2026-10-17; checked in the running app: edits to Oct 15 and Oct 16 made after midnight were stamped `edited 2026-10-17 HH:MM`)

Past days stay editable: I can fix an entry in a past day the same way as in today.

Done when:

- Editing an entry in a past day works like MVP-6 and records the update time.
- A past day offers no way to add new entries.

Done so far (2026-10-16): the same stamping as MVP-6, with the date when the edit is on another day (`edited 2026-10-16 23:56`, shown as "edited 23:56, Oct 16"). Ctrl+Enter and the pause rule are today only.

### MVP-9 End of day

Status: done (2026-10-17; checked in the running app: with a 04:00 start at 00:53 on Oct 17, Ctrl+Enter added `<!-- entry 2026-10-17 00:53 -->` to `2026-10-16.md`, and Oct 17's file was untouched)

When the day ends, today's log becomes a past day and a fresh today begins.

Done when:

- At the end of the day the finished log appears in the past days list and a new, empty today is shown.
- If I'm in the middle of writing at that moment, nothing I'm typing is lost or moved without my noticing.
- The day boundary is local midnight by default; whether and how it can be changed is settled in this story.

Settled (2026-10-17): the day start is configurable, as a whole hour (midnight by default), in settings (MVP-11). It is stored in the journal, so later writers (phone, agents) use the same boundary. Changing it applies from then on; no existing file is rewritten or split.

Design:

- "Today" becomes the journal's day: the calendar date of (now − day start). At 01:30 with a 04:00 day start, today is still yesterday's date. Rust computes it (`journal::today` takes the day start); the webview mirrors it where it needs the date synchronously (`entries.ts`: `startEntry`, edit stamps).
- A time on another calendar date than the file's carries that date, for the creation time as for edit stamps: `<!-- entry 2026-10-18 01:30 -->` in `2026-10-17.md`, shown as "01:30, Oct 18". Chosen 2026-10-17 over a rule that times before the day start belong to the next date, which would change the meaning of old files whenever the day start changes (`decisions.md`). The grammar change is in both parsers and `architecture.md`.
- The end of the day is when the journal's day changes, noticed by the existing 30 s poll. What happens then stays as built: the open day stays open, a banner offers the new today, and only an untouched, fileless today is swapped automatically. That covers "nothing I'm typing is lost or moved". Setting a later day start after midnight makes today the previous day again; the same banner says so.

Tasks:

1. Done: Rust `journal::today(day_start)` (`day_of`, tested around the boundary and a month change); the `today` command reads the open journal's day start. Marker grammar takes a dated creation time (`stamp` in `daylog.rs`, tested).
2. Done: `journalDate` and `splitStamp` in `entries.ts`; `startEntry` and `dayLog` take the day start (read through a function, so a change applies to the open editor). Checked with a throwaway Node script.
3. Done (2026-10-17): checked in the running app: with a day start set past the current time, today stays on the earlier date, new entries and edit stamps land in its file, and the banner appears when the boundary passes.

### MVP-10 Keyboard navigation

Status: done (2026-10-17; the shortcut list in settings checked in the running app)

I can use the whole app from the keyboard.

Done when:

- There are shortcuts to: go to today, show or hide the past days list, move to the previous or next day, start a new entry, and edit an entry. Done in code: Esc (today, or close the list), Ctrl+B (list), Ctrl+PageUp/PageDown (previous/next day), Ctrl+Enter (new entry); editing needs no shortcut since entries are edited in place (MVP-6). Alt+arrows were tried for the list and dropped: Omarchy uses them.
- The past days list can be navigated with the arrow keys. Done in code (2026-10-16): Ctrl+B puts the focus on the open day's row, Up/Down move it, Enter opens the day and keeps the focus in the list; the list closes 3 s after the user starts working in the note.
- The shortcuts are discoverable in the app (a help overlay, button tooltips, or similar). Not done: only the left-edge strip's tooltip names Ctrl+B. Settled (2026-10-17): a "Keyboard shortcuts" section in settings (MVP-11), opened directly with Ctrl+/.

Tasks:

1. Done: `SHORTCUTS` in `Settings.tsx`, kept by hand next to the key handlers (a comment on both sides says so).
2. Done: Ctrl+/ opens settings at the shortcuts section (removed from CodeMirror's keymap, where it toggled a comment).

### MVP-11 Settings

Status: done (2026-10-17; panel, gear in the day list and saving `.todayd.json` checked in the running app; a hand edit while the app runs not yet tried)

A settings panel where I change how the app works for my journal, and see what the app can do from the keyboard. Needed by MVP-9 (day start) and MVP-10 (shortcut list).

Done when:

- A gear button in the day list's header (replacing its folder button) and Ctrl+, open settings as a panel over the note; Esc or the button closes it, and the note is as I left it.
- Settings shows the open journal's folder, the day start (MVP-9), and the keyboard shortcuts (MVP-10).
- A change takes effect without a restart (the day start when the panel closes), and is still there after a restart.
- Journal settings live in `.todayd.json` in the journal folder. The file is created only when I change a setting; a journal without it uses the defaults. A hand-edited or broken file never stops the app: unknown keys are kept, and a value it can't read falls back to its default with a note in settings.

Design:

- Rust owns the file: commands `get_settings` and `set_setting` (one key at a time). `set_setting` re-reads the file just before writing, so a hand edit made while the app runs isn't lost, and writes it atomically like a day file. App-level state (the last journal) stays in `state.json` in the config dir.
- `.todayd.json` is a hidden file, so the day list already ignores it.
- The panel is React state in `App.tsx`, not a route or second window. Opening it doesn't save or reload the note; the editor stays mounted underneath.

Tasks:

1. Done: `settings.rs` with 5 tests (missing file, unknown keys and their order kept, bad values, broken file never overwritten, refused keys and values).
2. Done: `Settings.tsx` panel, gear button in the day list's header, Ctrl+, and Esc; settings re-read on window focus and on opening the panel.
3. Checked in the running app (2026-10-17), except a hand edit to `.todayd.json` while the app is open.

Order: MVP-11 tasks 1–2 first (the panel with the folder and shortcuts), then MVP-10, then MVP-9 on top of the settings file.

## Open questions

- ~~When the day ends, and whether that is configurable in this epic (MVP-9).~~ Configurable day start, stored in the journal (MVP-9, MVP-11).
- ~~Which day-start hours to offer.~~ Every whole hour, 00:00 to 23:00 (2026-10-17).
- ~~Whether entries are shown as rendered markdown or as styled raw text in the MVP.~~ Styled raw text (MVP-3).
