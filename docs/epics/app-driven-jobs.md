# Epic: Jobs driven by the app

Status: planned with the developer, 2026-11-21. Built 2026-11-21: every story, by tests (WAKE-6 for Linux only); none yet tried by hand (`to-try.md`). Desktop (Linux first; macOS and Windows with their builds) and Android. iOS is left until its app is built ("iOS, for later").

## Goal

An agent's job on a private pod runs within a few minutes of its time whenever one of my devices is awake, with no app in front, and the phone tells me only when it posted something.

## Why

A private pod's sandbox exists only while a device has handed it the key (`areas/private-pod.md`, "The app drives scheduled work"), so `run_jobs` (`pod/src/agent/jobs.rs`) has nothing to run in at a job's time. Today every job whose time has passed runs at the day's first session, and the phone's alarm says "the answer is in" two minutes after the time with nothing posted (`private-pod-sessions.md`, Q2; the open S&P problem in `progress.md`).

## The shape

**The app wakes the pod; the pod still runs the job** (the developer, 2026-11-21). At a job's time a device opens a session: the host starts the sandbox, the device checks it and hands it the key (about 3 s). The pod does what it does at any start, which is to run what is due, and holds itself while it works. The device's part is seconds.

- **Once only, by the pod**: a job is taken off its list before it runs, so two devices waking at the same minute run it once.
- **"On time" means a device of mine was awake**: an Android phone always; a desktop while it is on. Several minutes off is fine (the developer).
- **The always-on pod** (`areas/pod.md`) is unchanged: it runs jobs by itself and a wake finds nothing due.

Rejected: the agent's loop in the app (`pod/src/agent` in the core, the model key on every device: two devices would both run a job with no pod awake to settle it, a phone can't hold a run of minutes in the background, and Python and the embedding service aren't on a phone). Its one merit, an agent with no pod, is another idea.

## Out of scope

- iOS (below).
- A wake for the night's memory run, subtitles and vectors: they stay caught up at the next session, as now (Q3).
- A started plan's later steps with no device awake.
- Waking a sleeping computer.

## Stories

In this order: WAKE-1 to WAKE-3 are the pod and the core, WAKE-4 to WAKE-6 a device each, WAKE-7 the reminders. Tests before tries by hand: the pod's tests for WAKE-1 and WAKE-2, a pod in its own process for WAKE-3, as the stress harness does.

### WAKE-1 A session opened for a job

Status: built by tests, 2026-11-21; not yet run on the host. As built (say if any should change):

- **The wake** is `POST /api/v1/wake` (a device's token, `{"wait_secs": n}`, at most 15 minutes): each journal's job routine looks at once (`jobs::Board`, after the runs it is on), and the answer waits for a look begun after the wake and every run then going to end; it lists, by journal, the jobs taken up and those that posted (`api::Woken`). It isn't a word of mine (`is_mine`).
- **A wake's session**: the pod's activity notes the wake; until a word of mine comes, `/activity` says `"wake": true`, and the host stops it once idle `TODAYD_SESSION_WAKE_QUIET` seconds (60) with no work, by a stop `{"idle": 60, "wake": true}` the pod takes only while the session is still a wake's. A running job holds it as any work does. The unlock of another device isn't a word of mine, so it doesn't make the session ordinary; its first save or "I am here" does.
- **The host's ask** carries `"wake": true` (`start` with it), logged as "started for …'s wake".
- Tests: `activity.rs` (a wake's session), the host's `a_pod_is_stopped_by_its_own_signals`, `jobs.rs` (`a_wake_is_told_what_was_taken_up_and_what_posted`), `pod/tests/agent.rs` (`a_wake_takes_up_the_jobs_due_and_says_which_posted`).

Today a device's session starts a sandbox only within 2 minutes of my input (`core/src/attest/session.rs`), and a sandbox lives ten idle minutes after its work. A wake is neither me nor worth ten minutes of a sandbox.

- A device may start a sandbox because a job is due, with no input of mine; the ask says so.
- A session nobody but a wake has used ends soon after its work ends (a minute, not ten); anything of mine in it makes it an ordinary session. To check against `pod/src/activity.rs` and the host's `watch`: the host knows only "idle" and "working".
- The pod answers a wake with what it took up, so the device knows whether to wait for a post.

Done when: a locked pod opened by a wake runs its due job, has the post in S3, and is stopped by the host within about two minutes of the job's end; a wake with nothing due is stopped as soon.

### WAKE-2 A job late or cut

Status: built by tests, 2026-11-21, with Q1's default. As built:

- **Cut**: a run is noted as begun in `jobs-running.json` (the journal's pod data; its line, the time it runs for, how many times begun) and taken out when it ends. What a start finds there runs again before anything else, once: begun twice, it is let go with a line in the log. The pod's data is kept every 5 s, so a run cut in its first seconds can still be lost.
- **Late**: a repeating job runs for its latest time passed, and not at all more than 12 hours after it; one with no repeat runs however late. A run more than 10 minutes after its time has `_Late: due 09:00, run at 11:32._` (another day: `due Nov 20, 23:35`) first in its post, and the model is told it was due then and runs late.
- Tests: `jobs.rs` (`a_job_runs_for_its_latest_time_…`, `a_late_run_says_when_it_was_due`, `a_run_cut_runs_again_once_and_not_a_third_time`), `pod/tests/agent.rs` (`a_job_cut_runs_again_at_the_next_start`).

- **Cut**: a job is taken off its list before it runs, so a run ended with its sandbox is lost. A run noted as started and not finished runs again once at the next start, and not a third time.
- **Late**: a job run after its time says so in its post (its time, and when it ran); how late is too late is Q1.

Done when: tests in `pod/src/agent/jobs.rs` for a run cut and run again once, a late post's words, and the rule of Q1.

### WAKE-3 The wake, in the core

Status: built by tests, 2026-11-21. As built: `core/src/wake.rs` (`next_due` across journal folders, later than the last wake; `posts`, the first lines of a wake's posts once synced) and `Session::wake` (`core/src/attest/session.rs`: a sandbox started whether or not I am here, checked and unlocked, then `Client::wake`). The sync stays the app's own, as every sync is. Test: `pod/tests/session.rs`, `two_devices_wake_the_pod_at_a_jobs_time_and_it_posts_once` (a pod in-process behind its own TLS, the host a stand-in).

One piece of Rust for every device: across the journals this device knows that are on a pod, the next time a job is due (from `jobs/Jobs.md` as last synced, as `job_alarms` reads it), and `wake`: open the session, unlock, wait for what the pod said it took up (bounded), sync the journal, and say what was posted. A device with no reach of the pod gives up quietly; the job is late, by WAKE-2.

Done when: against a pod in its own process, a wake at a due job's time ends with the post in the device's folder; two wakes at once post once.

### WAKE-4 The desktop app, open

Status: built 2026-11-21; to try by hand (the done-when below). As built: `src-tauri/src/wake.rs`, started with the app on a desktop. Every 30 s it looks at the next job's time across the journals here on the private pod (`pod::on_private_pod`, `wake::next_due`) against the wall's clock, so a time passed while the computer slept is found within 30 s of waking (no listening for the system's resume); a sync that changed the jobs' list looks at once. At a time passed: `private::wake` (5 minutes' wait for the runs), then each of those journals synced. A wake out of reach is logged and let be (the job is late, WAKE-2); one time woken for isn't woken for again until the app restarts. No test of its own: the loop is the core's two calls, tested in WAKE-3.

A timer in Rust (`src-tauri`) for the next due time, set again at each sync of the jobs' list and when the computer comes back from sleep; at its time, WAKE-3's wake. Nothing new on the page: the post arrives as any sync does.

Done when: the app left open and untouched over a job's time has the post within about two minutes; after a sleep over a job's time, within about two minutes of waking.

### WAKE-5 The phone

Status: built 2026-11-21; the debug APK builds, not yet on the Fold (not connected). The Keystore check: the key (`PodSecrets.kt`) has no `setUnlockedDeviceRequired` or user authentication, so the password opens with the phone locked, after its first unlock since boot. As built (`areas/android.md`, Reminders as notifications):

- A job's alarm is at its time and marked `job` in the plan; `ReminderDueReceiver` starts `JobWakeService` (a foreground service of type `dataSync`, a silent "Running a job" line) rather than show anything.
- The service calls `Native.wakeJobs` (`wake_and_show`, `notifications.rs`): the device's pod woken, a private pod's by its session and any other by `POST /api/v1/wake` (an always-on pod has run the job already; the wake waits for it), up to 10 minutes; the journals on that pod synced; then the job posts on today since the alarm's minute, not shown before (`jobs-shown.json`, `new_job_posts`), each a notification on the channel `jobs`: the post's first line as its title (the heading of an entry, the answer in a thread), the next line under it, a tap opening today at it. One wake at a time: jobs at the same minute share it, each post shown once.
- Not chosen by the developer: the shown post's words (title and next line), the 10 minutes' wait, `dataSync` over `shortService` (3 minutes at most, too short for a research).

The job's alarm moves from two minutes after the time to the time itself and, instead of showing, calls Rust with no window, as a reminder's Done button does (`ReminderActionReceiver`, `Native.act`). Rust wakes the pod; the notification shows only when a `job` post landed, with its first line, and a tap opens today on it. A run longer than a receiver is allowed needs a foreground service, which an exact alarm may start. To check first: that the pod's password can be read from the Keystore with the phone locked (`PodSecrets.kt`).

Done when: on the Fold, with the app closed and the screen off, a job posts within about three minutes of its time and its notification shows the post's first line; a job answering `[no reply]` shows nothing. Closes the open problem "The phone notifies of a job that posted nothing".

### WAKE-6 The desktop, with the app closed

Status: built 2026-11-21 for Linux, with Q2's default; to try by hand. macOS built by tests 2026-12-07, a launchd agent (`beta-macos.md`, MAC-5); Windows not built (with its build). As built (`src-tauri/src/wake.rs`):

- **The program** is the app's own binary, `todayd --wake` (`main.rs`, before any window): nothing new to install or ship. It wakes the pod if a job is due (`next_due` after the time last woken for), syncs the journals on the private pod (`sync_files`, as a notification's button on the phone does), and sets the timer to the next job's time. It exits at once if the app runs: the app holds `app.lock` in the config folder (`File::try_lock`), and does the same itself.
- **The timer**: `~/.config/systemd/user/todayd-wake.service` (oneshot, `ExecStart="<the app's path>" --wake`) and `todayd-wake.timer` (`OnCalendar=` the next job's time, `Persistent=true`, enabled), written only when they change, by the app every 30 s and by the program; with no job to come, or the setting off, disabled and removed. A time passed while the computer slept or was off runs once it is back (systemd's own catch-up).
- **Shared**: the time last woken for, `wake.json` in the config folder, so the app and the program don't wake twice for one time.
- **The setting**: `wake_closed` in `state.json`, on by default. **No checkbox since 2026-11-30** (the developer, from a screenshot of settings: "why would anyone want to disable" it?): "Run my jobs on time with the app closed" under Manage pod is gone, and the key in `state.json` still turns it off by hand.

With the window closed nothing of the app runs. Proposed: a timer of the system's that runs a small program with no window (WAKE-3's wake and nothing else): a systemd user timer on Linux, launchd on macOS, the Task Scheduler on Windows. Each of them runs a missed time when the computer wakes, and nothing stays in memory between times.

Done when: with the app closed, a job posts within about two minutes of its time; turned off in settings, the timer is gone.

### WAKE-7 A reminder's post, written by the device that rings

Status: built by tests, 2026-11-21 (below). Its first half was built earlier (2026-11-21): the note of what was posted is the journal's, `.todayd/reminders-posted.json`, not the pod's own, so a new pod no longer posts old reminders again (`areas/reminders.md`).

A reminder's entry on today is written by the pod (`pod/src/agent/due.rs`), so on a private pod it lands at the next session, though the phone rang on time. It needs no model: the device whose alarm rings can write it, with no sandbox started. The posting moves into the core (`post_text`, `to_post` and the note), used by the pod and the devices alike; the note syncs with the journal, so what one posted the others don't. To design: two devices offline at the same minute both post; the merge of the note, and of today, has to leave one entry.

Done when: with no pod reachable, a reminder's entry is on the phone's today at its time; with the phone, the desktop and the pod all awake, it is there once.

**As built** (2026-11-21, the developer: "do what's the most reliable"; by tests, not tried by hand). Code: `core/src/remind.rs`, used by the pod (`pod/src/agent/due.rs`), the desktop (`post_reminders` in `src-tauri/src/wake.rs`) and the phone (`remind` in `notifications.rs`, from `ReminderDueReceiver`).

- **One form for every writer**: no author, the reminder's time in its marker (`<!-- entry 10:51 reminder due=2026-11-21T09:00 -->`), the same words. A reminder is known by its time and words, so a snooze posts again and nothing else does.
- **Before writing**, each looks at today and yesterday for it, and writes nothing if it is there.
- **Two copies** (two writers out of reach of each other) meet at the pod, which takes the later out at its next look: only an exact copy with no reply and not edited.
- **A device** writes only what came due in the last 15 minutes, only into a day already started (a day is made from its template, which stays the app's or the pod's), through the day's mtime check as a sync writes, moves a repeating one on as the pod does, tells the page (`written-here`, taken in as after a sync) and syncs. It never writes the pod's note.
- **The desktop** writes for journals on the private pod, from its 30 s loop; **the phone** at the reminder's alarm, beside its notification.

## iOS, for later

Talked through 2026-11-21, nothing chosen. iOS runs no app's code at a set time. Client-only: run on open; a notification at the job's time whose tap is the wake; a Shortcuts action the user wires to an automation; and every background wake (app refresh, a download with an earliest start date) checking for what is due. Guaranteed within minutes only by a push from the host at times the app registered; the operator sees a device connect at those times anyway. Location and HealthKit wakes only if the app gets a feature of its own that needs them.

## Open questions

Each has a default; say if any should change.

1. **How late is too late** (WAKE-2). Default: a job with no repeat runs however late; a repeating one more than 12 hours late is skipped, and only its latest missed time ever runs (as now).
2. **The desktop with the app closed** (WAKE-6): the system's timer, or the app staying in the tray when its window closes. Default: the timer; the tray costs a process and an icon that isn't there on every Linux desktop.
3. **A wake at night for upkeep** (the memory run, subtitles), while the phone charges. Default: none; each wake is a sandbox started. A reminder's post needs no wake (WAKE-7).
4. **Which device wakes**: every device that knows the journal, the pod settling it. Default: yes; a setting per device ("this device runs my jobs") only if the wakes turn out to cost battery or data.
