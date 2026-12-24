# Epic: Reminders on my watch

Status: **done** (2026-11-21, tried by the developer). Was: **built 2026-11-08**, covered by tests on the Rust side, not yet on the phone. Code: `notifications.rs`, `ReminderAlarms.kt`, `Native.kt` (`areas/android.md`). Use case: `use-cases.md`, "Reminders on my watch".

## Goal

At a reminder's time my Pixel Watch buzzes with it, and from my wrist I can mark it done or snooze it, without taking the phone out.

## Shape

- **No watch app.** A Pixel Watch shows the phone's notifications, with their action buttons; a button tapped on the watch runs on the phone (the developer, 2026-11-08: "if the reminder can be accomplished only with the watch notifications that's great"). So the work is on the phone: its reminder notifications (`notifications.rs`, `epics/done/notifications.md`) get Done and Snooze, and the phone carries them out.
- **The phone's own receiver for the buttons.** `tauri-plugin-notification`'s action buttons are `PendingIntent.getActivity`: a tap opens the phone app on the phone's screen, wrong for a tap on the wrist. So the phone schedules its reminder alarms itself, in Kotlin (`AlarmManager` and a receiver that builds the notification with its buttons as broadcasts), from the plan Rust already makes (`notifications::plan`, the record). The plugin stays for the permission and the channel.
- **A button runs Rust without the window.** The buttons' receiver loads the app's library and calls Rust by JNI with the reminder's journal, list, time and words. Rust changes the list as the app does (`Journal::change_list` with `reminders::set_done`/`complete`, or a new time), reconciles the alarms, and syncs that journal with the pod at once, within the receiver's time (`goAsync`). Without a connection the change stays in the file and syncs when the app next opens, as any edit on the phone does. The pod then doesn't post a done reminder on today.

## Out of scope

- A Wear OS app: a list of what's coming, a tile, adding reminders on the watch. Considered first (a Kotlin app reaching the pod through the phone, by its Bluetooth proxy or the Wearable Data Layer) and left for later, if notifications aren't enough.
- The desktop's pop-up: unchanged.
- Keeping the phone's alarms current while the app is closed (a background sync): left in the backlog (the developer, 2026-11-08; `use-cases.md`, "Reminders reach the phone while the app is closed"). Until then the phone's alarms, and so the watch's, are as current as the app's last opening.

## Stories

### WATCH-1 Spike: a phone button tapped on the watch

**Status:** folded into WATCH-2's first try on the phone and the watch (2026-11-08): built straight away, since the parts are known (a broadcast receiver; the library loads from any Android component).

Check that Todayd's reminder notifications show on the watch now (and not muted in the Pixel Watch app). Then a notification with a broadcast button from a bare receiver in the phone app, tapped on the watch with the phone app force-stopped: does the receiver run, can it load the library and call Rust, and how long does a sync with the pod take there.

Done when: each is tried and written down, with what had to change.

### WATCH-2 Done and Snooze on a reminder's notification

**Status:** built 2026-11-08, Rust covered by tests (`notifications::tests`); to try on the Fold and the watch. Also built on the way: a restart or an update sets the alarms again (the reboot left untried in `done/notifications.md`).

The phone's reminder notifications carry Done, Snooze 1 hour and Snooze to tomorrow 9:00 (the developer, 2026-11-08), scheduled by the phone's own Kotlin. Done ticks the reminder (a repeating one moves to its next time); Snooze gives it a new time; either takes the notification away, reconciles the alarms and syncs. A reminder changed or gone meanwhile is left as it is, and the notification goes.

Done when: done and snoozed on the watch, with the phone app closed, show so on the desktop after its next sync; the pod doesn't post a done one; a snoozed one buzzes again at its new time; covered by tests on the Rust side.

## Open questions

None left.
