# Epic: Threads

Status: done (2026-11-04). Every story built and tried by the developer, on the desktop and the phone.

## Goal

I pick an entry and reply to it, and keep replying, as in a Slack thread. The replies stay with the entry they answer, so a day with several topics keeps each conversation in its place instead of scattering it through the log. A thread is plain markdown in the day's file like everything else, readable in any editor.

Replies are mine for now. The format leaves room for the agent's replies ("Get a quick answer as a reply to my entry" and "Go deeper on one topic in a thread" in `use-cases.md`), which come in their own epic.

## Out of scope

- The agent's replies, and waking it from a thread (`use-cases.md`, "Ask the agent from inside my log").
- Replies to replies: a thread is one level deep, as in Slack.
- Replying on an earlier day. Today shows nothing of an earlier day's thread (Q1), and writing on earlier days is to become an addendum of its own (`use-cases.md`, "Earlier days closed, with addenda"), so threads are on today for now.
- Reactions, mentions, notifications, unread counts.

## Is the current format enough? (2026-11-04)

Mostly, with one addition: a reply marker.

A day's file is a flat list of entries (`areas/day-log.md`): each starts with `<!-- entry HH:MM[ edited ...][ rest] -->` and runs to the next marker. Nothing ties one entry to another. An entry has no id, only its creation time, which isn't unique (two entries in one minute) and changes when entries are merged. So a reply can't point at its entry from elsewhere in the file. It can live inside the entry instead, which needs no id at all.

So a reply is a second kind of marker inside the entry it answers, after the entry's text:

```markdown
<!-- entry 09:12 -->
Should the pod keep a week of history or a month?
<!-- reply 09:40 -->
A week is enough for undo; storage keeps the rest.
<!-- reply 11:05 edited 11:20 via phone -->
Checked the disk: a month costs 40 MB. Going with a month.

<!-- entry 10:30 -->
Lunch with the team.
```

- The same grammar as an entry marker, with `reply` for `entry`: `<!-- reply [YYYY-MM-DD ]HH:MM[ edited [YYYY-MM-DD ]HH:MM][ <rest>] -->`. Times, the dated form, `edited` and `rest` (`via phone`, later `by agent`) mean what they mean for entries.
- A reply belongs to the entry above it. The entry's own text runs to its first reply marker; each reply runs to the next reply or entry marker, the same rule entries follow. Parsing stays lossless.
- Already in place, so nothing new is needed: who wrote it (`rest`), the edit stamp, the dated form for a reply after midnight. Sections show the parser can tell kinds of marker apart.
- Other markdown apps show the replies as text after the entry, in order, the markers hidden like entry markers. An older Todayd reads a reply marker as text of the entry: it shows the comment and keeps it, so nothing is lost.
- Replies are in the order written, so a thread reads top to bottom. The file stays in order of entries; a reply written at 11:05 sits above an entry from 10:30, as above.
- Changes: `parse_marker` and `Entry` in `daylog.rs` (an entry gets its replies), its TypeScript copy in `entries.ts`, `marker_line` and `markerLine` for the new kind. Search indexes reply text with its entry.

## Decisions made in drafting

- **A reply lives inside the entry it answers, not as an entry of its own linked back.** A reply elsewhere would need an id for its entry, and entries have none; adding ids to every marker would rewrite every day. Nested, the thread reads as one in any editor too. Weighed: the reply as a new entry at the end of the log with `re 09:12` in its marker (flat and in time order, but the time isn't unique and merging changes it), and an Obsidian callout (`> [!reply]`, one app's convention).
- **Two modes: the day and a thread** (the developer, 2026-11-04). The day view is as it is: I add to an entry or start a new one. Replies are written only in a thread's view, opened from an entry, where I add to the last reply or start a new reply. In the day view a thread is read, not written. So typing at the end of the log never lands in a reply, and the pause rule stays as it is.
- **Ctrl+Enter still starts a new entry in the day view; in a thread's view the same keys start a new reply,** and the pause works the same way, read from the replies' stamps. Each view has one way to add.

- **A long thread is cut short in the day view, not folded** (the developer, 2026-11-04). The day view shows a thread's last replies, with the earlier ones as one line that opens the thread view. Folding (whole thread shown or hidden, kept per device, Q3) was rejected: cutting short keeps every thread readable at a glance without a choice to make or state to keep.

## Stories

One story per journey. Status values: done, partly done, to do.

### THR-1 Reply to an entry

Status: done (2026-11-04). Tested (`src/threads.test.ts`, the parser tests in `daylog.rs`), and tried by the developer in My Journal: replying, the thread view, Reply after an entry's text, a click in a reply.

How it came out:

- Reply is Ctrl+Shift+Enter (the entry the cursor is in) or a Reply button that shows, on the desktop, after the text of the entry under the pointer: the end of its own text, or of its thread's last reply (the pointer anywhere on the entry: header, text or replies). Today's entries only; the phone's way is THR-4. It opens the thread's view with a new reply already started, as Ctrl+Enter starts an entry. How it got there, from the developer's tries on 2026-11-04: first at the header's right end on hover (gone before the pointer reached it), then after the time on the header (inconsistent with the one after a thread's last reply), now after the text for every entry, with none on headers.
- The thread's view hides the day before and after the thread (block decorations over the text, which stays as it is) and draws "← Back to the day" under its last reply (above it at first: in a long thread on the phone it had to be scrolled back up to, the developer's finding 2026-11-04). The cursor is kept inside the thread and edits outside it are dropped (`threadGuard` in `entries.ts`).
- In the thread view `startEntry` starts a reply; when entries follow the thread, the new reply goes after the thread's last text and the blank lines before the next entry stay. The pause rule reads the thread's last reply; with no reply yet, text at the thread's end is the first. The "new" header shows only where there is a line under the thread's text: in a thread with entries after it and no blank line, typing on a new line still starts the reply, without the header.
- Undo works as for entries: a reply started by Reply or Ctrl+Enter is two steps (the text, then its marker); one started by the pause is too. An empty reply left behind goes when the cursor leaves it, as an empty entry does.
- Fixed after the developer's try (2026-11-04): the next entry's header showed under the thread in its view. The hidden range after the thread starts where that header does, and the header's decoration won; the hiding now has the highest precedence.
- Back: the bar, Esc (in the note, or from anywhere in the window), a phone's back button (`inThread` in `App.tsx`). The cursor returns to the end of the entry's own text.
- Decided while building: in the day view, the day's last entry having a thread makes text below it a new entry at once (a thread is answered in its view, so the day goes on in a new entry).

The journey: on an entry I want to follow up, I choose Reply (a shortcut, or a button on the entry's header). The thread's view opens: the entry at the top, its replies under it, and a new reply with the time where I type. I keep writing, start another reply, and go back to the day, where the entry now shows its thread.

Done when:

- Reply opens the entry's thread view; typing there makes a reply at the end of the thread, with the time from the webview's clock as for entries.
- In the thread view, Ctrl+Enter or a pause starts a new reply, and text continues the last reply otherwise, as entries do in the day view.
- The file reads as in "Is the current format enough?", and both parsers read it back the same; `DayLog::to_text` still gives the file back byte for byte.
- Back (the button, Esc, a phone's back) returns to the day at the entry.
- Undo takes a reply back in one step.

### THR-2 Read a thread

Status: done (2026-11-04; the scroll-out rule tried by the developer). Built with THR-1: reply headers drawn like entry headers, set in with a quiet line at their left, and replies read-only in the day view (an edit into a thread is dropped, unless a selection takes whole threads along). Built after the developer's try (2026-11-04, My Journal): a click or tap in a reply opens the thread view with the cursor where it landed, to go on writing that reply (arrow keys don't open it, so moving through the day by keyboard isn't drawn into threads); and on the desktop, the pointer over an entry shows Reply after its last text, its thread's last reply included (THR-1). A long thread is cut short to its last 3 replies, the earlier ones one line that shows the thread whole in the day view (`cutShort` in `entries.ts`; built 2026-11-04). The line first opened the thread view; after trying it the developer wanted the replies unfolded in place instead. A thread shown whole is cut short again once its earlier replies (the ones that were cut) are out of sight, after scrolling has stopped (400 ms), keeping the text at the top of the view where it is (the developer's findings: the day stayed long; the whole thread was the wrong measure; the fold jumped while scrolling; also at the scroll's top or end was tried and found awkward); kept nowhere. The scrolling part has no automated test (jsdom has no layout). With that, THR-2 is built.

The journey: in the day view an entry with replies shows them under it, set in a little, each with its time. A long thread shows only its last replies, with the earlier ones as one line above them. A click on a thread opens its view to write in.

Done when:

- Reply headers are drawn like entry headers (muted time, `edited`, `via phone`), and the thread is set apart from the entry's text and the next entry.
- Replies can't be edited in the day view; a click on one opens the thread view at it.
- A thread of more than 3 replies shows its last 3 in the day view, with one muted line above them ("5 earlier replies"); a click on it shows the whole thread in the day view, until it is scrolled out of sight. A thread of 3 or fewer shows whole. Display only: the file is unchanged, and nothing is kept.
- The day list's preview and "no log" are unchanged: a reply isn't an entry.

### THR-3 Edit and delete in a thread

Status: done (2026-11-04). The placeholder was seen on the phone (an emptied 19:16 entry in My Journal). Built with THR-1: an edit in a reply stamps that reply; reply markers are guarded and copied as `↳ 09:40`; an emptied reply goes when the cursor leaves it; an entry with replies isn't removed when emptied; Merge isn't offered when any entry but the last has replies. Built after: an emptied entry with replies says "Deleted" in its header, after "Edited" (`HeaderWidget` in `entries.ts`; drawn only), tested in `src/threads.test.ts`. First drawn as a muted italic line where the text was; seen on the phone, the developer found it ugly and chose the header (2026-11-04) over a smaller label line or nothing at all.

The journey: in the thread view I fix a typo in a reply and its header says when; I empty a reply and move on, and it's gone, as with entries. The app never lets one slip of the keyboard break a thread.

Done when:

- An edit in a reply stamps that reply, not its entry; an edit in the entry's text stamps the entry, as now.
- Reply markers are guarded like entry markers: no partial edits, a selection takes a header whole or not at all, copy gives readable text (`↳ 09:40`).
- An emptied reply is removed when the cursor leaves it.
- An entry with replies isn't removed by emptying its text: its marker stays, and the empty text shows a muted placeholder ("Deleted"), drawn by the app and not written to the file (Q4).
- Merge isn't offered when any entry but the last in the selection has replies (Q5).

### THR-4 Threads on the phone

Status: done (2026-11-04). Tried by the developer on the phone (2026-11-04, build from that day): tapping a reply opens the thread view, the edit bar's new-entry button starts a reply there, the back button returns to the day, and they wrote a reply from the phone. Built the same evening, tests pass (`src/phoneentry.test.ts`, `src/editbar.test.tsx`). Tried on the phone by `adb` in the test journal (2026-11-04): a tap on an entry, then Reply, opens its thread with a new reply and the keyboard up, and Reply leaves the bar inside the thread; Reply on an entry with a thread adds a reply at its end; Korean typed with Gboard's own keys stays whole ("한글", not "ㅎㅏㄴ"); back closes the keyboard, then returns to the day. "N earlier replies" unfolds by tap while reading, the keyboard staying closed. Not tried there: a reply started by the pause (it needs the pause to run out), and closing the keyboard on one with nothing written (both in the tests).

- Reply by touch: a Reply button on the edit bar, beside ↵ (new entry), for the entry the cursor is in; on today, outside a thread, and only for an entry with text of its own (`canReplyHere`; the developer's finding, 2026-11-04: Reply on the empty entry just started below the last one gave it a thread and left it "Deleted"; Ctrl+Shift+Enter refuses the same) (`replyHere` in `entries.ts`, also Ctrl+Shift+Enter). So a tap on an entry, then Reply. Chosen over a button after the entry's text, as the desktop's hover shows: on a phone the cursor is usually at that text's end while typing, and a widget beside a composition risks breaking it; the bar is where the thumb is, and stands in for keys already (↵ for Ctrl+Enter).
- A tap in a reply opens its thread however late the browser sets the cursor (2026-11-07, the developer's finding: "sometimes" a tap didn't let them edit the reply). CodeMirror marks a tap's selection as the pointer's only within 50 ms of the touch, so a plain `select` within 600 ms of a touch's end counts as a tap too (`byPointer`, `touchTracker` in `entries.ts`).
- A new reply's marker goes in before the first letter, as a new entry's does (`phoneEntry` now works in a thread's view), and comes out if the keyboard closes with nothing written. A reply started by Reply or ↵ isn't taken back on closing the keyboard, as with ↵ in the day: it goes when the cursor leaves it.

With that, THR-4 is built; left is the developer's own look on the phone.

The journey: on the phone I tap a thread or Reply, and the thread view fills the screen as a day does; I write, and the back button returns to the day.

Done when:

- Reply is reachable by touch (the entry's header, or the edit bar while in an entry), and a new reply's marker goes in before the first letter, as a new entry's does on a phone (`phoneEntry`), so Korean composition stays whole.
- Opening a thread from a reply, and "N earlier replies", work by tap in reading mode, without opening the keyboard.

### THR-5 Threads everywhere else

Status: done (2026-11-04; search into a thread tried by the developer). Search indexes a reply's text with its entry (not its marker), and finds entries after a thread where they are; a result's snippet and highlights include its replies, marker lines left blank (`found.rs`; the developer found search "didn't include replies" because the snippet showed only the entry's own text). Built after:

- A result whose first match is in a reply opens that thread, the cursor at the match; one outside an open thread closes it (`showThreadAt`, from `reveal` in `searchmarks.ts`; `src/search.test.tsx`).
- Merging: a thread changed on both sides merges reply by reply, keyed by created time as entries are, so replies from two devices are all kept in time order, an edit to one reply or to the entry never meets another, a reply deleted on one side goes unless changed on the other, and the blank lines at the thread's end stay there (`merge_thread` in `merge.rs`; its tests, and `replies_to_one_entry_from_two_computers_are_both_kept` in `pod/tests/sync.rs`). Found while writing the tests: merged as one block by lines, an edit to the entry's text on one device and a new reply on the other were a conflict, and replies from two devices came in the pod's order.
- An open thread takes in a change from disk as the day does: a reply from another device shows in it, and it closes if its entry goes (`src/threads.test.ts`).
- `append_reply` in `daylog.rs`, beside `append_entry`.

The journey: search finds what I wrote in a reply and opens its thread; a reply I write on the phone reaches the laptop; nothing about threads surprises the rest of the app.

Done when:

- Search indexes replies with their entry and a result in a reply opens the thread view at it.
- Sync's merge keeps replies written on two devices to the same entry, both in place (the three-way merge is by line; checked with the integration tests).
- A reply written on another device while a thread view is open shows in it, as outside changes reach an open day.
- `append_entry`'s sibling for replies exists in Rust, for later writers (the agent, shares).

## Build order

The format first: both parsers and THR-1, since everything reads it. Then THR-2 so threads are readable, THR-3, and THR-5's search and sync checks. THR-4 last; the Android epic is paused, so it can wait for it.

## Open questions

### Q1 A reply on an earlier day: does today show it?

Settled (the developer, 2026-11-04): today shows nothing. Writing on earlier days is to be closed and replaced by addenda (backlog, `use-cases.md`), so replying on an earlier day is out of this epic.

### Q2 Typing after a thread at the end of today's log

Settled (the developer, 2026-11-04): no problem, since replies are written only in the thread view (Decisions made in drafting). The day view's rule is unchanged.

### Q3 Where a fold is kept (superseded: no folding)

Settled (the developer, 2026-11-04): on this device, like hidden sections (`section_view`), not in the file. Superseded the same day: threads don't fold (Decisions made in drafting).

### Q4 Deleting an entry that has replies

Settled (the developer, 2026-11-04): the entry stays while it has replies, with a placeholder for its empty text (THR-3).

### Q5 Merging entries with threads

Settled (the developer, 2026-11-04): Merge isn't offered when any entry but the last in the selection has replies.

### Q6 How the thread view is made

Settled (the developer, 2026-11-04): the same editor, with everything outside the thread hidden, so saving, sync and conflicts stay as they are. Rejected: a second editor on the thread's text, written back into the day's file, which leaves two copies to keep in step.
