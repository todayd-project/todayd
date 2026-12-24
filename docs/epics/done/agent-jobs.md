# Epic: Jobs for the agent

Status: **done 2026-11-06**, every story built and tried by the developer the same evening (a weekday market check asked for in a thread, listed as Iris's jobs, run at 22:45 and moved to Monday; a repeat from a reminder's chip; see each story), drafted with the developer from a wish they logged that evening: the agent posting in answer to a request, and telling them when the task is done, once or on a schedule. Use case: `use-cases.md`, "Routine jobs", "Ask the agent to do something later, once or on a schedule". Builds on reminders (`areas/reminders.md`) and their notifications (`epics/done/notifications.md`).

## Goal

In a thread I ask the agent to do something at a later time, once ("after the US market opens, check the S&P and tell me how it looks") or on a schedule ("every weekday at 9, …"). When the time comes, the agent does the work with its skills (the web, search, my calendar) and posts what it found where I'll see it, and my devices tell me it's there. A reminder tells me to do something. A job is the agent doing it for me.

## Out of scope

- Jobs that watch something (my inbox, GitHub, a price crossing a line) and post when it changes: the rest of "Routine jobs" in the backlog. This epic covers jobs that run at set times only.
- Real push or a background sync on the phone (backlog, "Reminders reach the phone while the app is closed"). The phone's notification is a local alarm, as for reminders (below).
- Jobs that act outside the journal (send an email, buy something). A job has the skills a thread has, nothing more.

## Shape

- **A list of jobs in the reminders' format**, in the journal's `jobs/` folder (the developer, 2026-11-06), one file for now: `jobs/Jobs.md`. It syncs and merges as reminder lists do. A job is a bullet with a checkbox, its next time, an optional repeat, the instruction in my words, and a link back to the thread it was asked in:
  ```
  - [ ] 2026-11-06 23:35 Check the S&P 500 after the US open and tell me how it looks ([context](../2026-11-06.md#19:39))
  - [ ] 2026-11-09 09:00 every weekday Summarize the morning's weather ([context](../2026-11-06.md#20:17))
  ```
  Times are the pod's local time, as for reminders. The agent works out "after the market opens" (9:30 ET, in the pod's own time) and says the time it picked in its reply.
- **In the app, the jobs show under the Reminders tab as their own list**, "Iris's jobs" (the agent's name), after my reminder lists, its row there only once a job exists (the developer, 2026-11-06). It opens in the same rows view, so I can see, change, tick off or delete a job. Jobs are not counted in the tab's reminder count or the list counts.
- **Asked for in a thread**: a skill `jobs` (on by default) with `add_job`, `list_jobs` and `change_job`, shaped like the reminders' tools. Its instructions: turn the time into a clock time and say it, ask when the time is unclear, keep the instruction in my words.
- **At its time the pod runs the agent** (a routine like `agent/due.rs`): the job's words are the request, and it runs with the conversation of the thread it links to, the skills on and the web if on, its cost kept as `job`. It reads what it needs, and its only write is its answer (the developer, 2026-11-06): no suggested edits or deletions, marks, reminders or new jobs. It posts the answer:
  - as a reply in that thread when the thread is on today (the developer, 2026-11-06: "I like the thread");
  - otherwise (the job asked for on an earlier day, and every run of a repeating job after its first day) as the agent's entry on today, with a context link to the thread, as reminders are posted.
  The post carries `job` in its marker, so the app can show where it came from. A one-time job is ticked after its run. A repeating job's time moves to its next occurrence.
- **Repeating reminders come with it** (the developer, 2026-11-06, with a working UI for them): the repeat words are in the format reminders share, so a reminder can repeat too, set from the time chip in the list.
- **Tag me**: the phone schedules a local notification a little after each job's time (2 minutes), from `jobs/` as it does for reminder lists: "Iris: Check the S&P 500…". A tap opens the app on today, which syncs and shows the answer, or the answer still being written (the developer, 2026-11-06). On the desktop, the job's post pops up like a due reminder while the app is in use.
- **A new reply stands out** (the developer, 2026-11-06: a reply in a thread is easily missed, especially in a folded or done thread). A thread with an agent reply I haven't seen is highlighted until I see it. This applies to every agent reply, not only jobs.

## Stories

### JOB-1 The jobs list

**Status:** Built 2026-11-06 (the list, its file, sync and the app); the pod's half comes with JOB-3 and JOB-4. Tested (core, Vitest). Tried 2026-11-06: the list shows; a job's words were cut in its row and now wrap. In the code the list is named `@jobs` (`reminders::JOBS`), a name no file in `reminders/` can have, so every list command, the rows view and the markdown editor take it as they take a reminder list's name; `reminder_lists` adds it after mine once it holds a job (`Journal::job_list`, counts left at none).

The `jobs/` folder and its file format: the reminders' format, read and ordered by the same core code, plus the repeat words (JOB-2). It syncs (`sync/paths.rs`) and merges job by job. The list shows under the Reminders tab as "<agent name>'s jobs", opening in the rows view and in the markdown editor. It isn't counted in reminder counts, and the desktop's reminder pop-up skips it.

Done when: a job written by hand in `jobs/Jobs.md` shows in the list on both devices, and ticking, changing or deleting it there changes the file. Covered by core and Vitest tests.

### JOB-2 Repeating times

**Status:** Built 2026-11-06, for reminders and (later) jobs alike. Tested (core `reminders::tests`, the pod's `a_repeating_reminder_is_posted_and_moves_to_its_next_time`, `reminderview.test.tsx`); a job's repeat tried live (moved to Monday); a repeat set from a reminder's chip tried by the developer (2026-11-06). The pod needs redeploying for a repeating reminder to move on once posted. `every month` keeps the day it last had: from Jan 31 it goes Feb 28, then Mar 28.

Repeat words after the time: `every day`, `every weekday`, `every <weekday>` (`every monday`), `every week`, `every month`. The core works out the next occurrence after a run (`reminders::next_time` or similar), and the rows view shows the repeat beside the time.

The same words make a reminder repeat: posted at its time, then moved to the next (`agent/due.rs`) rather than staying due. The UI: the time chip's menu in the rows view gets a Repeat choice (never, every day, every weekday, every week on the chip's day, every month), the row shows the repeat beside its time ("Mon 09:00 · every weekday"), and the markdown editor reads the words as typed.

Done when: core tests cover each repeat across month ends, a weekend and a missed run (the pod down over a time: the job runs once, then moves to the next occurrence still to come, never the ones missed); Vitest covers setting and clearing a repeat from the chip; a repeating reminder is tried by the developer on the desktop and the phone.

### JOB-3 Asking for a job

**Status:** Built 2026-11-06: the skill `jobs` (on by default; `pod/skills/jobs/`) and `list_jobs`, `add_job`, `change_job` (`pod/src/agent/tools/jobs.rs`, sharing the reminders' helpers). Tested against the fake model. Tried live 2026-11-06: "every weekday at 10:45 pm" became a job at 22:45, `every weekday`. Two fixes on the way: Anthropic refused more than 20 strict tools, and strict tools made answers wait 25 to 50 s (no tool is strict now). A job's words may be 500 bytes, a reminder's 300.

The skill `jobs` and its tools, writing the list directly as the reminders' tools do (`ThreadScope::mark_acted` checks the request). The reply states the time picked and the repeat.

Done when: "// after the US market opens, check the S&P and tell me how it looks" adds one job at 23:35 (the pod's time) linked to the thread, and "// every weekday at 9 …" adds a repeating one. Tested against the fake model. Tried live once.

### JOB-4 The pod runs a job when it's due

**Status:** Built 2026-11-06 (`pod/src/agent/jobs.rs`, started with the agent's work per journal). Tested: unit tests and two against the fake model (a job in a thread on today, a repeating one from an earlier day). The run gets the thread as a conversation, then the job as my last turn; no thread is given, so only read-only tools are offered (and the subtitle skill is left out). Not streamed: the answer is written once. A job is taken off its list before it runs, so a restart mid-run loses that run rather than repeating it. The app draws a job's post with a small "Job" tag (`isJob`, `src/entries.ts`). A failure's post isn't covered by a test (the fake model doesn't fail on cue). Ran live 2026-11-06 22:45, and moved on to Monday. Its first run answered as a reply in the thread, where an entry had been expected; settled by the developer (2026-11-06): a job's answer stays in its thread (when that thread is on today), repeating or not.

A routine per journal, checking every minute and 2 s after a change: each open job whose time has come and that hasn't run for that time (a note in the journal's pod data, as `reminders-posted.json`) is run through `Agent::ask` with the thread's conversation and the job's words as the request. The answer is written through the store, in the thread or as an entry on today (Shape), marked `job`. Then the job is ticked or moved to its next time, in the same pass. A run that fails posts a short line saying so (with the reason in plain words). A failed one-time job is ticked anyway, so it doesn't run again on every look.

Done when: tests with the fake model cover a one-time job in a thread on today, one from an earlier day, a repeating job moving on, a failure, and the pod restarting mid-run (not run twice).

### JOB-5 Tag me

**Status:** Built 2026-11-06. The phone: `notifications::alarms` adds each open job of every journal, 2 minutes after its time ("<job> / <journal> · the answer to your job is in"); a tap opens today, at the thread when it is on today (`openNotificationTap`). The desktop: `reminders_just_due` also gives the job answers on today not seen yet (`requests::new_job_posts`: `job` and `new` in the marker), posted within the hour, popped up with the job's icon; a click opens the day at its thread. Tested (`notifications::tests`, `requests::tests`); the phone's notification worked for the 22:45 run (the developer, 2026-11-06); the desktop's pop-up not yet seen. A limit found in building: with the phone app open, a sync after the pod ran the job (and ticked or moved it) cancels the alarm before it fires; the answer then shows in the open app instead.

The phone: the reconcile in `notifications.rs` also schedules, for each open job, a notification 2 minutes after its time, with the job's words and the agent's name. A tap opens today. The desktop: a `job` post on today that's new since the window last looked pops up like a due reminder, and a click scrolls to it.

Done when: on the Fold, a job set for a few minutes ahead notifies with the app closed, and the tap shows the answer. On the desktop, the pop-up shows while in use.

### JOB-6 A new reply stands out

**Status:** Built 2026-11-06. The pod writes `new` in the marker of every reply and post of the agent's (`requests::by_new`; reminders' posts have their own look and don't). The app draws an accent dot before the name, and a folded thread's line as "1 new reply of 2 · Iris 23:36" in the accent; `seenNew` (`src/entries.ts`) takes the word out once the post's header has been on screen 1.5 s with the window in view and not hidden by a fold, outside undo. Tested (`threads.test.ts`); tried by the developer 2026-11-06: the new reply stood out.

An agent reply I haven't seen yet is highlighted: an accent dot on its thread's header, and in a folded thread on the folded line ("1 new reply · Iris 23:36" in the accent). The highlight goes once the reply has been on screen for a moment, or when I open or unfold the thread. Seen is shared by my devices (the developer, 2026-11-06): the agent writes its replies with `new` in the marker, and the first device to show one takes the word out (a marker change, outside the undo history), so a reply read on one device is no longer highlighted on the others. The header hides the word.

Done when: Vitest covers a new reply in an open thread, a folded one and a done one, and what clears it. Tried by the developer.

## Build order

JOB-1 and JOB-2 (the format) first, then JOB-3 and JOB-4 (the pod; one redeploy), then JOB-6 and JOB-5 (the apps; one phone release).

## Decisions made in drafting

- **Its own list in the reminders' format** (the developer, 2026-11-06). Rejected: jobs inside my reminder lists (counts and notifications would mix the two), and jobs kept only in the pod's data (nothing to see or cancel in the app).
- **The answer goes in the thread when it's on today** (the developer, 2026-11-06), with a highlight for a new reply so it isn't missed (JOB-6). Rejected: always a new entry on today.
- **A local alarm on the phone a little after the job's time** (the developer, 2026-11-06), accepting that it can fire before a slow run finishes or after a failed one. Rejected: notifying only after the next sync, and waiting for real push.
- **"Seen" across devices, in the reply's marker** (the developer, 2026-11-06). Rejected: kept per device by the app, which leaves the file alone but keeps a reply highlighted on a device after it was read on another.
- **Jobs listed under the Reminders tab as "<agent>'s jobs"** (the developer, 2026-11-06). Rejected: a third tab, and a list in settings.
- **A job writes only its answer** (the developer, 2026-11-06). Rejected: everything a thread run may do.
- **No cost cap for now** (the developer, 2026-11-06).
- **Called "jobs", not "tasks"**: "task" is kept for my own to-dos (backlog, "Keep a task as a note"), and the use cases already say "Routine jobs".

## Open questions

None left.
