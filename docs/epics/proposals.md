# Epic: Logs the agent proposes

Status: **designed with the developer, 2026-12-02 (the day's entries of 07:56 and 09:06 and their thread), and BL-1 to BL-5 built by tests the same day; not yet seen in the app, and the nightly job not yet run against a real model.** How it works: `areas/notes.md`, "Logs the agent proposes"; to try in `to-try.md`. **Overridden in part by `epics/links.md` (2026-12-03)**: a log in New is a proposal, never a fact; search follows links alone; a row's line stays in New; no N mark for a log in New; and the agent's matches are called proposals, not backlinks (LINK-10: this file was `epics/backlinks.md`, "Backlinks the agent proposes"; below, "backlink" is the old name for a proposal kept, kept as written). That epic's "What it overrides" lists each with the story that rewrites it.

## Goal

I write a burst of thoughts in the day log with no schema; the notes are where the refined version lives. Keeping a note up with the days is two jobs. Finding which logs bear on which note can be the agent's. Bringing the note's document up to them stays mine: that is how what I know stays in step with what the note says, and it is slow and takes thought.

Today both jobs wait on me: a log reaches a note only when I press → N, and a log in a note's New reads as a merge I owe (at most 5 wait).

So: each night the agent proposes which of the day's threads belong to which notes, with one line on how. I keep or drop each with a click while the day is fresh. A kept log is a finished thing, a backlink the agent and I can trace; merging it into the document is optional and can be done any time.

## Shape

- **A proposal has two stored states: proposed, then kept.** "Merged" is not a third: it is whether a merge has been given the log, which the note's file already says (New, Sources).
- **Three places.**
  - *The proposals file*: the agent's guesses, for a week. One file of the journal, written by the pod only and synced as `.todayd/memory.json` is. A row joins a thread to a note, with its line and the day it was proposed. The nightly job is its only way in.
  - *The note's `## New`*: logs I kept that no merge has been given. A row comes by keeping a proposal or by → N, which is kept at once: I asked.
  - *The note's `## Sources`*: logs a merge has been given, cited by the document or not.
- **The nightly job never writes a note's file**, and neither does expiry. A note changes when I keep a log, merge or edit.
- **One line a proposal, on how the log bears on the document**: "Adds: how the starter is fed before a bake", "Repeats what Proofing says", "Contradicts the 75% hydration figure". I judge the line, not the thread. It stays on the row once kept, in New and in Sources, in place of the log's first words. The lines of New's rows are the summary of what a merge would bring.
- **Every log in New is one kind of row** (2026-12-03): the agent's and mine look the same, are merged, merged all and taken out the same, and go after a week left alone. With it, a log kept in a note and never merged is no more: merged within the week, or gone from the note.
- **A proposal is answered on its note's page, among the logs kept** (2026-12-02, after the first build answered it in the pane: kept there, the log still waited in the note to be merged or taken out, the same question twice in two places). Merge keeps and merges in one press; "Keep, don't merge" and the X are the other two. Recent only says how many wait and opens the note.
- **Three answers to a proposal.** Keep: the row leaves the proposals file and goes into the note's New with its line. X: the row goes, and the matcher takes it as a wrong match. Nothing: it goes after a week, and the matcher learns nothing from that.
- **Precision over coverage.** A wrong proposal costs me attention every morning; a thread the matcher missed is still found by search, or sent by → N. It proposes few.
- **New is no debt.** No cap, no "full", no reply saying a note is full, no warning colour for a log that has waited. Merge works as it does, offered New's logs, and I can say how.
- **A merge leaves New and Sources as it did.** Planned otherwise, and dropped on reading the code: "a merge moves every log it was given to Sources, cited or not, so a log that only repeats the document doesn't wait in New". A merge already cites every log it is given unless my note says to leave one out, which then stays in New marked left out, mine to ignore or merge anyway; and Sources is the index of what the document links, written again at each merge (`areas/notes.md`, Sources complete; filing every log whatever the merge used was the first build, rejected 2026-11-07). So a log I keep and never merge stays a row in New, with its line: that is the backlink that "just stays".
- **Recent, on top of the Notes pane**: about six notes by last activity, then "more"; the index tree under it as it is. Activity is what changes what the note knows: a proposal for it, a log kept, my edit, a merge, a comment in its thread. Not opening it, the agent's summary, a title or colour, a sync. A row is the title and one muted word on why it is there ("edited today", "merged 30 Nov"); a note with proposals has a dot and a count ("2 to check"), always shows even past six, and unfolds them in place: the thread's first words, the line, keep and X. No mark for logs in New. No "also in" icon: Recent is not an index.

## Not in this epic

- **Proposing a new note** for threads that match none (the developer: too disruptive; turning a thought into a note is mine to decide).
- **Changing or removing the indexes.** Whether the tree is still opened once Recent and search are there is to be seen in use.
- **A nightly merge.**

## Gaps, as settled or left

- **Keep and X need the pod**, which alone writes the proposals file, as Route now and Merge do: without one a proposal shows with no buttons. Not queued while offline.
- **A note archived or deleted, or one that has the log by now** (I pressed →N meanwhile): its rows are dropped at the pod's next look, and not shown meanwhile. A rename changes the title, not the file's name the row holds.
- **No time finer than a day is kept.** Recent goes by the `updated` day, with the file's own time on this device when it was written that day; a proposal and a comment have their minute; a log kept counts by the log's own day, since when it was put in isn't kept. So a week-old proposal I keep today moves its note by the log's day, not today's.
- **A thread that grows after its night** is not proposed again. Left: →N on it brings its update, as before.
- **How few is few**: left to the matcher's prompt as it is ("a clear match on the subject goes in; leave out what only mentions it"), every note of a thread it names proposed. To be judged on My Journal's first nights.
- **Matched against a working set** (2026-12-02): the notes touched in the last 30 days, a hundred at most, for the night and for →N's own pick, so the archives draw no suggestions and cost the model nothing (`areas/notes.md`, "Matched against the working set alone").
- **A day the pod slept through is caught up** at its next start, 7 days back, after the last day matched (2026-12-02). Not woken for: the suggestions come some minutes after the app is opened. A device waking the pod once the day ends, as it does for a job due (`epics/app-driven-jobs.md`), is left until the wait is felt.
- **The card on a note's page is gone** (the developer, 2026-12-02, at the first look: "it's just complex UI"): a row a log, with its line and an X; a click unfolds its thread with a line for how it should go in and Merge under it (`areas/notes.md`, "A row a log"). To try.
- **The old router** is reused for its judgement (`confirm`, the shortlist, the decision log) and left as it was otherwise, still off.

## Stories

### BL-1 The line on a proposal

A log put in a note by → N has one line on how it bears on the document, written by the agent, kept on its row in New and carried to Sources by a merge. The page shows the line as the row, the log's link behind it.

Done when: a log sent to a note by → N shows its line in New; after a merge the row in Sources shows the same line; a row from before, with no line, shows as it does today.

### BL-2 New without the cap

New's cap, the "full" message, the reply in a thread and the warning colour for a log two days old go.

Done when: a sixth log goes into New; no row, count or card says a log has waited too long. (A merge is unchanged: see Shape.)

### BL-3 The nightly proposals

When a day ends, the pod matches its threads to the notes and writes the proposals file, each row with its line. Rows a week old are dropped. A thread kept out of routing, or already in the note's New or Sources, is not proposed.

Done when: after a night, the file lists yesterday's threads that fit a note and no note's file changed; a row is gone after seven days; the file reaches a second device by sync.

### BL-4 Keep and X

A proposal is kept or dropped from where it is shown. Keep writes the row into the note's New with its line; X records a wrong match. Either takes the row out of the proposals file on every device.

Done when: keeping a proposal puts the log in the note's New and the proposal is gone on a second device; an X'd thread is not proposed to that note again.

### BL-5 Recent

The Notes pane opens with Recent over the index tree, on the desktop and the phone, the order worked out in Rust. A note with proposals unfolds them in its row, with BL-4's keep and X.

Done when: a note I edited, one with a log kept and one with a proposal are the first rows, the latest first; opening a note doesn't move it; the morning's proposals are answered without opening a note, and the dot goes with the last one.
