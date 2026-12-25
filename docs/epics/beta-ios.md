# Epic: The iOS app

Status: planned with the developer, 2026-11-22, the order and Q1 agreed 2026-12-25; nothing built. Beta epic I, wave 1 for IOS-1 to IOS-5, wave 2 for the rest (`progress.md`, The beta). Needs `beta-macos.md` first, an iPhone to test on, and `beta-accounts.md` for the sign-in.

## Goal

The phone app on an iPhone: what the Android app does, as far as iOS allows it.

## What is there

The Android app (`areas/android.md`), the same Tauri 2 build with Kotlin where the platform is needed. Each Kotlin piece needs a Swift one: the insets and keyboard (`MainActivity.kt`), the secrets (`PodSecrets.kt`), the code scanner, the reminders' alarms and their buttons, a job's wake, what another app shares.

**Read in the code, 2026-12-25; nothing compiled for iOS yet:**

- **"Not Android" was taken for a computer** in places, changed 2026-12-25: `isPhone` (`device.ts`), the device's name (`hostname`, `pod.rs`), the prompts log's sync (`taken_here`, `sync/paths.rs`).
- **Journals are kept by their full paths** (`registry.rs`, the last journal, a notification's `Target`). iOS can move an app's folder at an update, and they would look gone: the app follows its folder at the start (`follow_home` in `lib.rs` and `registry.rs`, built by tests 2026-12-25). Left for IOS-4: a notification set before the move names the old path.
- **The keyboard is seen by the window's size** (`followWindow`, `Editor.tsx`), which an iOS webview is reported not to change: a word from Swift instead.
- **Long presses come as `contextmenu`** (`postmenu.ts`), which iOS doesn't send, and there is no back button: every screen needs a way back that shows.
- **The Keychain is a stub on iOS** (`private.rs`). Its items must be readable on a locked phone (after its first unlock), for a reminder's buttons to sync.
- **An ordinary pod's WebSocket** needs Apple's certificate check, as Android's has its own (`phone_tls`, `sync/client.rs`; written 2026-12-25, to compile with Xcode).

The order: IOS-0, 1, 2, 3, a TestFlight build for the developer alone, 4, then testers (IOS-5) and wave 2. Rust and the editor are checked by tests; by hand, the typing's feel, the camera and the buttons on a locked phone.

## Out of scope

- The iPad's layout beyond what width already gives.
- The Apple Watch beyond what it shows of the phone's notifications.

## Stories

Wave 1:

### IOS-0 The Mac is set up for it

Status: started 2026-12-25: `gen/apple` made, for iOS 16.4 and later (the oldest webview Tailwind 4 takes); a debug build opens on the welcome page in the simulators of an iPhone 17e and a 17 Pro Max (iOS 26.5). Xcode 27.3 and a development certificate since the same day. Needs CocoaPods from Homebrew: without it `ios init` stops.

Xcode with its iOS platform, Rust's iOS targets, an Apple development certificate, and `gen/apple` made by `pnpm tauri ios init` and committed, as Android's is.

Done when: the empty project builds and opens in the simulator.

### IOS-1 It builds, and I can read and write a day

Status: works in the simulator and on an iPhone 16e, 2026-12-25; Korean at a person's speed to try

**As built, 2026-12-25** (`src-tauri/src/ios.rs`, UIKit called from Rust; no code of ours in `gen/apple`). The page is pinned between the safe area and the keyboard's top, so its window changes size with the keyboard as on Android and the editor's own watch of it holds; the room around it has the page's colour, and the status bar and keyboard follow the app's theme (`set_bars`). A swipe from the left edge goes back as Android's button does; a touch held on a post's header opens its menu (`postmenu.ts`). An iPhone stays upright (`UISupportedInterfaceOrientations`; the developer, 2026-12-25): on its side the keyboard left 99 points for the page; an iPad turns. Tried on an iPhone 16e (iOS 27.2.1) the same day: typing by its keys, the held touch, the swipe, settings, and an update that kept the journal. Tried in an iPhone 17e and an iPhone Air (iOS 27.3) by a UI test's taps: an entry typed and kept; Korean on Apple's own keyboard, key by key, composed right through an autosave (한글이); and the app installed over itself, which gave it a new folder, opened on its journal. Only by editor tests: the swipe and the held touch

**Other sizes, 2026-12-25**, in simulators by a UI test's taps through typing, every settings page, a made-up pod joined and a journal brought from it: an iPhone SE and a 13 mini (iOS 26.5), an 18 Pro Max, an iPhone Duo and an iPad (iOS 27.3). What they showed: on iOS 26 the keyboard's guide stays 68 points up after the keyboard goes, so the page's foot is at the safe area's edge except while there is a keyboard (`follow_keyboard`); iOS also slides the page up for a line touched low on it, as if the keyboard lay over it, so the page is put back each time (`holdPlace`, `device.ts`; seen on the iPhone 16e with a day of many posts); and CodeMirror puts back its own cursor as a tap focuses it, before it hears where the tap was, so the first tap on a page tells it at the click (`tapcursor.ts`); the room under and beside the page takes settings' colour while settings fills the page (`set_foot`; a Duo keeps its clock beside the page); a settings button is a finger's size by the device and not by the window's width. Not tried: iOS 16.4 to 18. An iPad is still called a phone in the app's words.

The layout clear of the notch, the home bar and the keyboard; reading first, a touch to edit; new entries with Korean typed (the marker and composition, as on Android). Korean is tried first, on a real iPhone: the biggest unknown.

Done when: a day is written on an iPhone in English and Korean, and the editor behaves as on the Fold; the journal is still there after an update of the app.

### IOS-2 The private pod from an iPhone

Status: started 2026-12-25: a code scanned (`src-tauri/src/scan.rs`: AVFoundation from Rust, a full screen with Cancel, the camera asked for once) and the secrets in the Keychain, this phone's alone (`private.rs`, `keychain`). To try with a pod; the sync as the app leaves and comes back, and a change of network, which Android tells (`network_changed`), are to do

The account's key made from the password (`beta-accounts.md`, ACCT-1), the password in the Keychain, a device's code scanned, a session, a sync when the app comes to the front and when it leaves.

Done when: an entry written on the iPhone shows on a computer, and back.

### IOS-3 Photos

Status: to do

From the library and the camera, into the attachments. The picker is the webview's; the camera needs its permission's words, and HEIC photos a check.

Done when: a photo taken in the app shows on another device.

### IOS-4 Reminders as notifications

Status: to do

A notification at a reminder's time, with Done, 1 hour and Tomorrow 9:00, the journal changed with the app closed. Rust makes the plan as on Android, Swift carries it out.

iOS runs none of our code as a notification shows, so a repeating reminder has several of its times scheduled ahead, within the limit (Q2). **A reminder's entry on its day** (agreed 2026-12-25): Android writes it at the alarm; an iPhone adds the ones missed when the app is next opened, which relaxes the 15 minutes a device keeps to now (`app-driven-jobs.md`, WAKE-7).

Done when: each button, pressed on a locked phone, shows in the list on another device.

### IOS-5 To the first testers

Status: to do

A build on TestFlight (`beta-distribution.md`, SHIP-1).

Done when: an invitee installs it from their invitation.

**Releases** (`scripts/ios-release.sh`, 2026-12-25; nothing sent yet): `build` makes the commit checked out and looks it over, `check` has Apple look it over, `upload` sends it after a typed yes. `build --try` signs for the team's own phones and can't be sent. The version is the workspace's; the build is the number of commits, since `tauri ios build --build-number` appends to the version and makes four parts where Apple takes three.

- **Once, by the account's holder**: the app made in App Store Connect with the bundle ID `dev.todayd.app`; an App Store Connect API key (Users and Access, Integrations; the App Manager role), its file at `~/.appstoreconnect/private_keys/AuthKey_<ID>.p8`; and `APPLE_DEVELOPMENT_TEAM`, `APPLE_API_KEY` and `APPLE_API_ISSUER` in `~/.config/todayd/ios/release.env`. None of it goes in the repository.
- **The privacy manifest** (`gen/apple/todayd_iOS/PrivacyInfo.xcprivacy`) says why the app uses what Apple asks a reason for: the dates and sizes of files, in its own folder and of a file picked to attach. That is all a release uses (`nm -u` on its program); a debug build names more, which a release leaves out. Look again when a dependency is added.
- **Open**: the encryption question App Store Connect asks of each build (the app seals a journal by itself), and the store's privacy answers. TestFlight isn't for children under 13.

Wave 2:

### IOS-6 Shared from another app

Status: to do

A share extension: a link, text, an image or a file for the agent becomes an entry on today.

Done when: what the Fold takes from a share, the iPhone takes.

### IOS-7 A job at its time

Status: to do

Android starts a service from an exact alarm; iOS has nothing like it. Agreed 2026-12-25: a notification at the job's time, whose tap wakes the pod. Until this is built, a job runs when the app is next opened and says it is late.

Done when: a tap on a job's notification runs the job, and its post shows on today.

## Open questions

- **Q1 Work with the app closed**: settled for now, 2026-12-25 (IOS-7). Running a job with no tap needs a push from a server of ours that knows each job's time, which is more of what the operator sees: left for later.
- **Q2 How many notifications can wait**: iOS holds 64 for an app, which is what `MOST` in `notifications.rs` keeps to, soonest first. Left: how many times ahead a repeating one takes of them.
- **Q3 Backups**: what iCloud's backup takes of the app's journals and secrets, after what Android's brought back (`areas/android.md`).
- **Q4 The journals' place**: the app's own storage as on Android, or shown in Files.
