# Epic: The iOS app

Status: planned with the developer, 2026-11-22; nothing built. Beta epic I, wave 1 for IOS-1 to IOS-5, wave 2 for the rest (`progress.md`, The beta). Needs `beta-macos.md` first, an iPhone to test on, and `beta-accounts.md` for the sign-in.

## Goal

The phone app on an iPhone: what the Android app does, as far as iOS allows it.

## What is there

The Android app (`areas/android.md`), the same Tauri 2 build with Kotlin where the platform is needed. Each Kotlin piece needs a Swift one: the insets and keyboard (`MainActivity.kt`), the secrets (`PodSecrets.kt`), the code scanner, the reminders' alarms and their buttons, a job's wake, what another app shares.

## Out of scope

- The iPad's layout beyond what width already gives.
- The Apple Watch beyond what it shows of the phone's notifications.

## Stories

Wave 1:

### IOS-1 It builds, and I can read and write a day

Status: to do

The layout clear of the notch, the home bar and the keyboard; reading first, a touch to edit; new entries with Korean typed (the marker and composition, as on Android).

Done when: a day is written on an iPhone in English and Korean, and the editor behaves as on the Fold.

### IOS-2 The private pod from an iPhone

Status: to do

The account's key made from the password (`beta-accounts.md`, ACCT-1), the password in the Keychain, a device's code scanned, a session, a sync when the app comes to the front and when it leaves.

Done when: an entry written on the iPhone shows on a computer, and back.

### IOS-3 Photos

Status: to do

From the library and the camera, into the attachments.

Done when: a photo taken in the app shows on another device.

### IOS-4 Reminders as notifications

Status: to do

A notification at a reminder's time, with Done, 1 hour and Tomorrow 9:00, the journal changed with the app closed.

Done when: each button, pressed on a locked phone, shows in the list on another device.

### IOS-5 To the first testers

Status: to do

A build on TestFlight (`beta-distribution.md`, SHIP-1).

Done when: an invitee installs it from their invitation.

Wave 2:

### IOS-6 Shared from another app

Status: to do

A share extension: a link, text, an image or a file for the agent becomes an entry on today.

Done when: what the Fold takes from a share, the iPhone takes.

### IOS-7 A job at its time

Status: to do

Android starts a service from an exact alarm. iOS has nothing like it (Q1). Until this is built, a job runs when the app is next opened and says it is late.

Done when: decided with the developer what "on time" means on an iPhone, and that is built.

## Open questions

- **Q1 Work with the app closed.** iOS runs an app in the background when it chooses, or on a push from a server. A push means a server of ours that knows each job's time, which is more of what the operator sees; and an iPhone as someone's only device means their jobs run only when they open the app.
- **Q2 How many notifications can wait**: iOS holds a limited number scheduled for an app. Which reminders are set when there are more.
- **Q3 Backups**: what iCloud's backup takes of the app's journals and secrets, after what Android's brought back (`areas/android.md`).
- **Q4 The journals' place**: the app's own storage as on Android, or shown in Files.
