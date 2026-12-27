# Epic: Past days closed, with addenda

Status: **done** (2026-11-21, the developer). Was: built 2026-11-10, every story covered by tests; to try, and PD-4's look for the developer to judge.

## Goal

A past day says what it said then. Its log can't be added to or changed in place, only deleted from. When I want to correct or reflect on a day later, I, or the agent, start its addendum: one more thread at the end of the day, marked as the addendum and drawn apart from the log, where I can keep writing and replying at any time. The agent doesn't answer there.

Chosen for simplicity (the developer, 2026-11-10): one rule, few exceptions.

## The rule

**Text can be edited only on the day it was written.** "The day" is the journal's day (`journal::today`), which ends at the journal's day start (`day_start`, midnight by default), not at midnight on the clock. When today becomes a past day, its text freezes, at the same moment the app switches to the new today. Nothing about freezing is written to the file: it is how the app treats a day that isn't today, so changing the day start later moves the moment and rewrites nothing.

On a past day:

- **Frozen:** entries, replies, sections, the preamble. No new entries or replies.
- **Still allowed:**
  - Deleting a whole entry with its thread (Delete on its header), or a single reply.
  - The markers' small words that aren't log text: done, fold, the agent's `new`; a section's colour and hidden state; an image shown or hidden. The agent's subtitle and summary.
  - Approving or rejecting a sync conflict or a suggestion of the agent's, though it changes frozen text: else it could never be settled.
  - Undo and redo: Ctrl+Z brings back an entry just deleted.
- **Not offered:** an image's trash button (except in the addendum).
- **The addendum's thread:** one per day, open at any time, the one exception to the rule (the developer, 2026-11-10).

**Writing across the day switch.** A post I'm writing when the day ends (an entry or a reply in a thread) stays writable until I leave it: the cursor moves out of it, the note loses the focus, or (on a phone) the keyboard closes. Then it freezes too. Only that one post: no new entries or replies start on the day that passed, and the rest of it is frozen at once. Its edit stamps carry the new date, as an edit after midnight does now. The app already leaves the open day alone when the day ends and offers the new today in a banner, so writing isn't interrupted. While such a post is still open, that banner also says so, in words like "The day has ended. Finish what you're writing; it becomes read-only when you leave it." The line goes once the post freezes; the offer of the new today stays.

**The day ending soon.** On today, from 10 minutes before the day start, a short text by the date label says how long is left, "10 min left", counting down each minute to "1 min left", in a warm colour (amber, a shade for each theme), so I can finish what I'm writing. It goes when the day switches.

The freeze is the app's, not the file's: another editor can still change the markdown, and an edit made offline on the phone before the day passed still merges when it syncs.

## The addendum is a thread

An ordinary entry with its thread (`areas/day-log.md`, threads), marked by the word `addendum` in its marker's rest, as `checked` and `folded` are (the developer, 2026-11-10). Its time is always dated (it is written on a later day). It goes at the end of the file, after the last entry and its thread:

```markdown
<!-- entry 14:30 -->
Decided to drop the cache layer.

<!-- entry 2026-11-12 09:10 addendum -->
Looking back: the cache decision was wrong, brought it back on the 12th.
<!-- reply 2026-11-15 20:01 -->
Same again this week.
```

- **Format:** nothing new in the grammar, so `parse_marker`, `marker_line`, merging and their TypeScript copies stay as they are. The core gets `Entry::is_addendum` (the word in `rest`) and `DayLog::addendum` (the last entry marked so); the editor `isAddendum`. The header hides the word. An older Todayd shows it as an ordinary entry and keeps it.
- **A thread like any other:** its entry's text and its replies, written in the thread's view; the day view shows it with its last replies, cut short or folded as other threads are. Edit stamps, done, fold and a reply's Delete work as on today.
- **Open at any time:** the freeze doesn't reach it. A new reply starts in it on any day, as on today. The editor's today-only parts work there on a past day: a new reply when I come back, its header with the time, Ctrl+Enter, Reply (Ctrl+Shift+Enter, the phone's edit bar), the phone's new post (`phoneEntry`). They are installed for today only now (`dayLog` with `today`, `replyStarter`'s `isLive`); on a past day they are scoped to the addendum's thread.
- **No agent in it** (the developer, 2026-11-10: it would complicate the design). Trigger words (`//`, its name, Hey) are ignored there: no sparkle, no Send (`sendButtons` stays today-only). The pod looks for requests on today only (`look` in `pod/src/agent/answers.rs`), so it never sees them. Its replies are mine.
- **One per day.** One small icon in the day's header area, by its date label, on past days only (Lucide's `sticky-note`), in two states:
  - The day has no addendum: muted, tooltip "Add to this day" ("Add an addendum" until 2026-12-27, when the app's word for it became "Later": `areas/day-log.md`). A click adds its marker at the end of the file, dated now, with the cursor in its text (in the day view: in its thread's view, writing under the empty entry started a reply, 2026-11-10). Reply opens its thread.
  - The day has one: in the accent, tooltip "Later". A click scrolls to it.
- **Deleted as a thread is:** Delete on its header takes it with its replies; emptied and left with no replies, it goes as an entry does. The icon goes back to "Add to this day".
- It can hold images like any text (drop, paste).
- A day with no entries (text before the first entry only) can have one too, at the end.
- A file with two (merged from two devices, or written by hand) shows both as addenda; nothing rewrites it. The icon scrolls to the last.
- **Search** indexes it as the entry it is, replies and all, so nothing new is needed to find it; a result in it reads "Later" with the day's date.

## The agent's addendum skill

The agent doesn't answer in an addendum, but asked in a thread on today or a topic's chat it can start, change and delete a day's addendum, as a skill of its own (`addendum`, on by default, turned off in settings like the others).

- Tools in `pod/src/agent/tools/`: `set_addendum` (a day before today, the text: starts the addendum in the agent's name, or replaces the text of its entry, stamping `edited`) and `delete_addendum` (a day: the whole thread, my replies in it included). It reads days with the skills it has already.
- They write the day directly, as `set_subtitle` does, not as suggestions, an addendum of mine included (the developer, 2026-11-10). Both land at once (`Lands::AtOnce`). Built without an undo (2026-11-10), as `set_subtitle` is: a workflow doesn't plan them.
- The agent's answer in the thread asked in says what it did, with a link to the day.
- This changes "Keep the agent inside my journal" in `use-cases.md` (it writes only on today): it also writes subtitles and addenda on earlier days.

## Out of scope

- The agent in the addendum's thread: no answers, jobs, link summaries or routing there.
- Topics and memories treat the addendum as text of its day: its thread isn't routed to topics; the overnight learning doesn't read a day again for one (the developer, 2026-11-10: fine).
- Search by date files the addendum under its day: "this week" doesn't find an addendum written this week on an older day.
- Making a past day as a whole look different from today (backlog, "Past days refinement").
- An addendum on today.
- The agent starting addenda on its own (overnight, unasked).
- The addendum's icon in the day list or the date picker.
- What the addendum looks like beyond its header: settled by eye in PD-4.

## Stories

Status values: done, partly done, to do.

### PD-1 A past day's log can't be changed

Status: built 2026-11-10, covered by Vitest (`src/pastday.test.ts`), not yet tried in the app. How it works: `areas/day-log.md`, past days.

Done when: on a past day I can't type, paste or delete inside entries, replies, sections or the preamble; I can delete a whole entry with its thread, or a reply; done, fold, seen, a section's colour, a hidden section, an image's shown state, undo, and approving a conflict or a suggestion still work; a post being written when the day ends stays writable until the cursor leaves it, the note loses the focus or the phone's keyboard closes, and then freezes, the day-ended banner saying so while it is open; tests cover the guard and the switch. Docs: replaces the decision "Past days are not frozen" and narrows "An entry is deleted by emptying it" (on a past day, Delete on the header) in `areas/day-log.md`; "Every section is editable" in `areas/templates.md` holds on today only; "Look back at earlier days" in `use-cases.md` no longer says "fix it like any note".

### PD-2 Today says it is about to end

Status: built 2026-11-10, the count covered by Vitest, not yet seen in the app.

Done when: on today, 10 minutes before the day start, "10 min left" shows by the date label in amber, counts down each minute, and goes at the switch; on the desktop and the phone; tested with a fake clock.

### PD-3 Start and write the addendum's thread

Status: built 2026-11-10, covered by Vitest (`src/pastday.test.ts`) and Rust tests (`daylog.rs`, `requests.rs`), not yet tried in the app.

Done when: `addendum` is read in Rust and TypeScript, with tests; the header icon on a past day starts it (muted, "Add an addendum") or scrolls to it (in the accent, "Addendum"); I can write in its entry and reply in its thread on any later day, with images, a new reply starting as on today (on the desktop and the phone); trigger words there ask nothing; Delete on its header takes the thread and the icon goes back; search finds it, labelled "Addendum"; it syncs and merges as day text.

### PD-4 The addendum looks different from the log

Status: built 2026-11-10, a first look for the developer to judge: a note and "Addendum" in amber in its header; its text in the summary's serif italic on an amber tint with a bar at its left; its replies in the serif italic.

Done when: the addendum's thread is drawn apart from the day's other threads (its header saying "Addendum" with its date, and a style of its own) on the desktop and the phone, and the developer has seen it.

### PD-5 The agent's addendum skill

Status: built 2026-11-10, covered by unit tests (`tools/addendum.rs`) and one against the fake model (`pod/tests/agent.rs`); not yet tried.

Done when: asked in a thread on today or a topic's chat, the agent starts, changes and deletes a past day's addendum with `set_addendum` and `delete_addendum`, and can't for today or a later day; the skill is on by default and turns off in settings; its writes merge with an open editor as other pod writes do; tested against the fake model.

## Open questions

None left (2026-11-10). The addendum's look is settled by eye in PD-4.
