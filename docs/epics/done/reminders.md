# Epic: Reminders

Status: **done 2026-11-06.** Drafted with the developer that morning (their design), built the same day, REM-6 added after trying REM-2. How it works: `areas/reminders.md`. Left for later (`use-cases.md`, Reminders): lists made and renamed in the app, a link to a reply; the checks left untried are below.

## Goal

I ask the agent, from any entry, to remind me of it, and it does: the reminder sits in a list of reminders I can open beside my days, says what and when, and links back to the entry it came from. At its time it shows up on today, so it reaches me where I already look. I can add, change, snooze, cancel and tick reminders myself, or ask the agent to.

Use cases: `use-cases.md`, "Reminders". Device notifications are a later epic (backlog: "Notifications on my devices").

## Out of scope

- Notifications on the desktop, in the app or by push: their own epic, later. This epic's "at its time" is a post on today and a count on the tab.
- Repeating reminders ("every Monday").
- Making, renaming and deleting reminder lists from the app (personal, work, family). The left pane lists every list file there is, so a file made by hand shows up; making them in the app comes later.
- Other tabs (notes), which the tabs leave room for ("Notes and tasks").

## Shape

- **A reminder list is a markdown file** in the journal's `reminders/` folder, one file per list; the journal starts with one, `reminders/Default Reminders.md` (named so at the developer's wish, 2026-11-06; first built as `Reminders.md`, then `Default.md`). It syncs with my days and reads well in other apps (Obsidian, GitHub).
- **A reminder is one bullet**: a checkbox, the time, what to remember, and, when the agent wrote it from an entry, a link back:
  ```
  - [ ] 2026-11-07 09:00 Call the plumber about the leak ([context](../2026-11-06.md#09:12))
  - [x] 2026-11-05 18:00 Pick up the dry cleaning
  ```
  The time is local, `YYYY-MM-DD HH:MM`, so I can type it by hand. A reminder I write myself has no link. The link is a day link (`core/src/daylinks.rs`) with `../` before it, as the file is one folder down.
- **The file keeps its order**: open reminders by time, then the completed ones. Whoever writes a reminder (the app, the agent) puts it in its place; ticking one moves it among the completed. Those are changes I asked for, so they don't break the rule that the app never rewrites what I didn't ask it to.
- **Merged line by line.** A list can change on the pod (the agent) and on a device (me) at once, so it merges as a day does, each bullet a unit, not as other files, where the pod's copy wins.
- **Its time comes on the pod.** A routine on the pod, like the subtitles', watches every list's open reminders. When one comes due, the agent posts a short entry on today ("Reminder: call the plumber about the leak", with the link) once, and the pod keeps a note that it has. The reminder stays open, counted on the tab, until I tick, snooze or cancel it.
- **The agent's skill** *Reminders* (`reminders`, on by default): tools to add, change (snooze, a new time or words), cancel and tick a reminder, under the same rules as the other tools (today's requests only, our own code, every list in `reminders/` and nothing else).

## Stories

### REM-1 Tabs in the left pane: Days and Reminders

**Status:** Built 2026-11-06. Not tried on the phone.

At the bottom of the left pane, two tabs: **Days** (the day list as now) and **Reminders** (the reminder lists). Days is chosen when the app starts and whenever the left pane is opened again. Reminders shows a count of the reminders that are due and still open, hidden when there are none.

Done when: the tabs switch the left pane between the day list and the lists of reminders, on the desktop and the phone (at the bottom of its day list); Days comes back on a start and on reopening the pane; the count follows the lists as they change, synced edits included.

### REM-2 Open a list of reminders and edit it

**Status:** Built 2026-11-06. Syncing between the desktop and the phone not tried (needs the pod redeployed).

Picking a list in the left pane opens it in the main view, where a day would be, as an editor like the day's: I type a reminder, change its time or words, delete it (cancel), or tick it. Ticking moves it into **Completed**, a folded group at the end, with **Clear completed** (asks first, then deletes them from the file). A due reminder stands out; a time the app can't read is shown as such.

Done when: the default list is there in a new journal and an existing one; a reminder typed by hand with a time is kept in its place by time; ticking and unticking move it; Clear completed asks and removes only the completed ones; the list syncs between the desktop and the phone, merging edits made on both.

### REM-3 See where a reminder came from

**Status:** Built 2026-11-06, for an entry: the agent links the thread's entry, and a link can't point at a reply yet (day links' anchors are entries).

A reminder's link shows the entry it came from **read-only, right below the reminder**: the exact entry or reply. From there, **Open in the day** takes the main view to that day at the entry (as links do since 2026-11-06), with a **back button at the top** that returns to the list where I was.

Done when: the preview shows the right entry, a reply included, and goes when I click the link again or elsewhere; an entry that is gone says so; Open in the day and back work on the desktop and the phone.

### REM-4 Ask the agent to remind me

**Status:** Built 2026-11-06; tested against the fake model.

"// remind me about this tomorrow" in an entry or thread: the agent adds a reminder to the default list, its words summing up what to remember, linked to the entry it is about. It replies in a line saying what and when ("I'll remind you Sat 7 Nov, 09:00: call the plumber about the leak.") and checks the requesting post. Without a time it takes 09:00 and says so in that line, so I can ask to change it. Without a clear day, it asks in the thread, and a reply to its question finishes the job.

Also by asking: snooze ("// remind me again Monday"), change, cancel or tick a reminder, from any thread on today.

Done when: each of these works against the fake model in the pod's tests, writing the list and syncing it; the reminder's link opens the entry; the requesting post is checked; the agent never writes outside `reminders/`.

### REM-5 Reminded on today when it's time

**Status:** Built 2026-11-06; a restart's catch-up is covered by unit tests of the note.

At a reminder's time, a short entry from the agent on today: what to remember and the link to where it came from, through REM-3's preview, or straight to the day from the day log. Posted once per reminder and time; snoozing gives a new time and so a new post. The count on the Reminders tab (REM-1) goes up.

Done when: a reminder coming due posts once, with devices closed; a pod restarted after the time posts what it missed, once; a snoozed reminder posts again at its new time; a reminder ticked before its time posts nothing.

### REM-6 A reminder app's view of a list

**Status:** Built 2026-11-06, at the developer's wish after trying REM-2 ("the current UI feels so manual … I need a basic UI as a reminder app"; the markdown stays for experienced users).

A list opens as a reminder app shows one: a box at the top to add a reminder (its words, and its time from a chip: Later today, This evening, Tomorrow, Next week, or a date and time picked; tomorrow 9:00 without a pick), and the reminders below in groups (Overdue, Today, Tomorrow, Later, No time), each a row with its tick, its words (click to change), its time chip (click to change or snooze), where it came from (REM-3's preview, under the row) and a trash on hover; the completed folded at the end with Clear completed. "Edit as markdown" in the header opens the file in the editor (REM-2), and back.

Done when: adding, ticking, renaming, changing the time and deleting work from the rows and write the file as the markdown view would; a change synced from elsewhere shows; the markdown view is one click away and back.

## Build order

REM-2's file format and merge first (the core and sync), then REM-1 and REM-2 in the app, REM-4 on the pod, REM-3, and REM-5 last.

## Decisions made in drafting

- **A list is a markdown file in `reminders/`** (the developer): readable and editable anywhere, synced like days; groups are more files.
- **The reminder view is an editor** (the developer): reminders typed by hand have no link.
- **Due means a post on today and a count on the tab** until notifications come (the developer, 2026-11-06), so a reminder reaches me without them.
- **No time given means 09:00, said in the reply** (the developer: "so that I can view and ask to fix").
- **The context preview is read-only, below the reminder**, with Open in the day and a back button (the developer); no unfolding the whole thread.
- **Cancel and snooze both ways**: by asking the agent or by editing the list.
- **The view is rows, the file is markdown** (the developer, 2026-11-06, REM-6): a list opens as a reminder app's rows, the markdown editor one click away for those who want it. In the view a time comes only from the chip (no times read from the words); asked of the agent, from the conversation. Grouped by when.

- **A new list is an empty file** (2026-11-06, in building): the file's name is the list's name, as the app, Obsidian and GitHub show it. Tried first with a `# <name>` heading, which showed the name twice in the app.
- **A reminder with no time the app can read** sorts at the end of its group (open or completed); lines under a reminder (an indented note) move with it.

- **Times are in my usual zone**, the pod's local time (its `TZ`, set where the pod is deployed), as for the agent's other times (the developer, Q1). 09:00 is 09:00, whatever the day's start.
- **A time already past when asked is said in the reply**, not posted (the developer, Q2): the agent writes the reminder and tells me its time has passed, so I can give a new one.

## Open questions

None left.

## Checks left untried

Moved from `use-cases.md` (2026-11-08): the pod posting a reminder at its time, the tab's count going up within the hour before; the phone's Ask/Just a note, the open icons, the tab opening the first list; a list edited on the phone and the desktop at once, merged.
