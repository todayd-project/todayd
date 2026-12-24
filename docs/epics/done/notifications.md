# Epic: Notifications on the phone

Status: **done 2026-11-06**, tried by the developer on the phone and the desktop. Left for later (`use-cases.md`, "Notifications on my devices"): a background sync on the phone; a reboot with one pending untried. Code: `src-tauri/src/notifications.rs`, `MainActivity.kt` (taps), `openNotificationTap` in `App.tsx`. Use case: `use-cases.md`, "Notifications on my devices", "Get reminded wherever I am", the phone first.

## Goal

At a reminder's time my phone shows a notification, even when the app is closed, and tapping it takes me to what the reminder is about.

## Shape

- **The phone schedules its own notifications** (local, "app-generated"), no push service. The reminder lists already sync to the phone, so the app knows every open reminder's time and hands Android an alarm for each (`tauri-plugin-notification`, which on Android schedules through `AlarmManager` and shows the notification while the app is closed).
- **One reconcile in Rust.** After each sync touching `reminders/`, after a list is changed, at the page's start and when the app goes to the background, Rust works out the open reminders with a time to come (from `reminders::rows`, every list of every journal the phone knows, local ones too: the developer asked for every synced journal, and a phone-only journal's reminders have no other way to reach me) and makes Android's pending set match: cancel what is gone, ticked or moved, schedule what is new. A notification's id comes from the journal, list, time and words, so the same reminder keeps its id.
- **What it shows**: the reminder's words as the title, and the journal's name below (with the list's, when not the default list); Android shows the time. Nothing from the day itself.
- **A tap** opens the app at the reminder's list.
- **The desktop: a pop-up in the app** (NOT-4), only while I'm using it; no system notifications there.

## The limit to accept

The phone syncs only while the app is open (`epics/done/android.md`, Decisions), so its alarms are as current as its last sync:

- A reminder added elsewhere (the agent, the desktop) while the phone app stays closed doesn't notify on the phone until I next open the app.
- A reminder ticked or snoozed elsewhere still notifies at its old time if the phone hasn't synced since. The tap opens the app, which syncs and shows it as done.

The pod's post on today still happens either way (REM-5).

## Stories

### NOT-1 Spike: a scheduled notification that survives a closed app

**Status:** Built 2026-11-06. Seen on the Fold: the release schedules exact alarms (`dumpsys alarm`: `window=0`, `exactAllowReason=policy_permission`) for My Journal's open reminders, and asks for the notification permission. The developer tried it on 2026-11-06 evening: the notification showed and a tap landed on the list ("worked well"). Not yet tried: a reboot with one pending.

Found in building: the plugin's `on_action` misses a tap that starts the app (its event fires before anything listens), so `MainActivity.kt` hands every tapped notification's JSON to Rust (`notification_tapped`), which keeps it for the page (`take_notification_tap`, and a `notification-tap` event when the page is up). A reconcile at the app's setup fails (the plugin's Android half loads with the webview), so the first one is at the page's start. Exact alarms come from `USE_EXACT_ALARM`, granted at install. The small icon is `res/drawable/ic_stat_todayd.xml` (the sunrise in white).

Add `tauri-plugin-notification` for Android only; ask for the notification permission (Android 13+) the first time a reminder is scheduled; schedule one in 2 minutes, force-stop the app, check it shows; tap it with the app killed and check the app gets the tap's data (the plugin's `onAction` on a cold start is the risk: if it misses it, read the intent in `MainActivity.kt`); reboot and check a pending one is still there. Also: exact time or Android's inexact window (exact alarms need `SCHEDULE_EXACT_ALARM` or `USE_EXACT_ALARM` since Android 12).

Done when: each of those is tried on the Fold and written down, with what had to change.

### NOT-2 The phone's alarms follow the lists

**Status:** Built 2026-11-06; the plan is unit-tested (`notifications::tests`). The 64 soonest are scheduled. A notification shown for a reminder no longer open (ticked elsewhere) is taken off the screen at the next reconcile. Fixed 2026-11-07 (the developer: a deleted reminder still notified, a moved one at its old time): the plugin's `pending()` was always empty, as `show` doesn't save what it schedules, so nothing was cancelled; the app now keeps its own record (`Record` in `notifications.rs`).

The reconcile above, in Rust, with unit tests on the plan (which to cancel, which to schedule) given the lists and Android's pending set.

Done when: adding, ticking, snoozing, deleting and clearing reminders, on the phone or synced in, leaves exactly the open future reminders scheduled; a journal removed from the phone takes its alarms with it.

### NOT-3 A tap takes me to it

**Status:** Done 2026-11-06, tried by the developer on the phone. A tap opens the reminder's journal (switching if another is open) and its list: the reminders page, as the desktop's pop-up does (the developer, 2026-11-06; first built to open the linked entry). The entry is one click away there (REM-3).

Done when: a tap with the app closed, in the background and in front opens the reminder's list.

### NOT-4 A pop-up on the desktop while I use the app

**Status:** Built 2026-11-06, at the developer's wish ("a small popup … only when I'm actively using the app … I can ignore the notification or clicking it will move to the reminder view"); covered by `reminderpopup.test.tsx` and `reminders::just_due`'s test. Its look approved by the developer.

A reminder of the open journal coming due while the window has the focus pops up at the window's top right: a bell, its words and time. A click opens its list; the X or 20 s ignored (held while the pointer is on it) puts it away. A reminder that came due within the last hour while the window was away pops up when it gets the focus back. Each reminder (journal, list, time, words) pops up once per run of the app; at most three at once. The page looks every 10 s (`reminders_just_due` in `lib.rs`), so a pop-up can be up to 10 s late.

## Decisions made in drafting

- **The desktop pops up only while in use, in the app** (the developer, 2026-11-06): no system notification there; the post on today and the tab's count stay as they were.

- **Local notifications, with the limit above** (the developer, 2026-11-06: "acceptable for now"). A background sync comes later; real push (ntfy/UnifiedPush or Firebase) is the step after that if needed.
- **On time**: exact alarms (the developer).
- **Every journal on the phone**, not only the open one (the developer).

## Open questions

None left.
