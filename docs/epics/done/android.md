# Epic: The Android app

Status: done (2026-11-04). Started 2026-11-02. The app is in daily use on the phone, installed as a signed release. Left out at the developer's wish (2026-11-04): the simple model's journal and pod screens and the QR code, which went to `../simple-journals.md`; the phone keeps today's settings until that epic is built. How the app works on Android, release builds and driving the phone: `areas/android.md`.

## Goal

Todayd on my Android phone: I open it and land on today, reading it, one touch away from typing, and what I write is on my laptop within seconds. It is a Tauri 2 build of this app (`decisions.md`), with a layout for a phone, its own copy of my journal, and the cloud pod keeping it in step (`done/cloud-pod.md`).

At the end of the epic:

1. An app I install from an APK opens on today and works with no connection.
2. Typing is as good as in any notes app on the phone, in English and in Korean.
3. My Journal is on the phone, paired with my pod, and in step with my laptop.
4. I can read earlier days, search them, and add photos.

## Out of scope

- Sharing from other apps to today, and the platform/app split: roadmap item 10. Offline writing is not left for it: the phone keeps its own copy and syncs as the desktop does.
- Notifications and reminders.
- iOS, and the Play Store.
- Writing templates, connecting storage, and pod administration on the phone: these stay on the desktop.
- Changes to sync itself. If the phone needs one, it is raised here first.

## What is known from the code (2026-11-02)

- **The layout has no breakpoints.** No `sm:`, `md:` or `@media` in the components, and the window has a minimum of 600×400. Everything is built for a wide window and a keyboard.
- **The editor does nothing about input methods.** No composition handling in our extensions. `entries.ts` and `sections.ts` draw headers and guard them from edits, and `markup.ts` hides markers around the selection; both change the document's DOM near the cursor. Reports on other editors put Android's composition bugs in exactly that, and Gboard's Korean is a known hard case. CodeMirror 6 itself has no known bug for this that a first look found. This is the epic's biggest unknown, so it is tried first.
- **Desktop-only code in `src-tauri/`:** `menu.rs` (a GTK popup), `arboard` (the clipboard's images), the `webkit2gtk` CORS setting for `journal://` images (`lib.rs`; Android needs its own way to the same result), the folder picker, and `~/Journals` as where journals are made (`lib.rs`, `JOURNALS_FOLDER`).
- **Certificates.** `reqwest`'s rustls brings `rustls-platform-verifier`, which on Android has to be set up from the Java side, and `tokio-tungstenite` uses `rustls-native-certs` (to check on Android). The WebSocket and HTTPS could fail at run time while everything builds. AND-3 checks both against the pod's Tailscale certificate.
- **C code in the core:** `zstd-sys` (tantivy; `done/search.md` left this check to this epic), `ring` and `aws-lc-sys`. They need the NDK's compiler. `notify`'s use on Android is to check.
- **This laptop has no Android tools:** no SDK, NDK, Java or `adb`. Installing them is recorded in the laptop's setup notes.

## Decisions made in drafting

For the developer to overrule:

- **Tailscale is the phone's way to the pod in v0.1** (settled with the developer, 2026-11-02). The Tailscale app stays on, and since Android runs one VPN app at a time, another VPN app is off or on only when wanted; without Tailscale the app works offline and catches up afterwards. A public address was rejected for now. It comes with a proper authentication layer (`use-cases.md`, "Reach my pod without Tailscale").
- **The phone uses the simple journal model; the desktop is fixed later** (settled with the developer, 2026-11-02). A journal is either synced (the pod and each device hold full copies, and the pod numbers versions and merges) or local only. One list of the pod's journals and the phone's, one folder per journal made by the app, one switch per journal, Remove from this phone, one pod section. The sync engine is unchanged, and `simple-journals.md` stays parked for the desktop. Rejected: finishing that epic first (it delays the phone by five stories), and copying the desktop's screens (they are what the epic exists to replace).
  - The list shows every journal on the pod; nothing downloads until I tap one.
  - The switch off stops sync on this phone only; the journal stays on the pod for my other devices.
  - Deleting a journal everywhere stays on the pod's command line.
- **The pod is optional on the phone too.** The first-start screen also offers starting a journal on the phone. Such a journal has no second copy, so Remove warns of that; an export or backup for it is in the backlog.
- **No sync while the app is closed in v0.1** (settled with the developer, 2026-11-02). Live while open, catching up on opening, and one try on leaving. If that try fails, what I wrote stays on the phone and reaches the laptop at the next opening. Rejected: a periodic background job (native code and battery, for a narrower gap) and a foreground service with a permanent notification.
- **The phone is a Pixel 9 Pro Fold with Gboard** (the developer's). AND-1 is tried on it. It has two screens, so the layout follows the window's width, and folding or unfolding must not lose the cursor or what I'm typing.
- **Installed from an APK**, built here and signed with a key of mine: a Play listing is work for an audience v0.1 doesn't have.
- **Journals in the app's private storage**, not shared storage. Android doesn't give apps plain file paths in shared storage, while the core is built on them. The pod and GitHub are how the files reach the outside; the file-safety rules hold unchanged. Seeing the files from a phone's file manager goes to the backlog if it is missed.
- **Spell check is the keyboard's** (`areas/editor.md`), so Spellbook and its dictionary stay out of the Android build.
- **Today is made as on the desktop**: the pod makes it and runs its plugins, and the phone does so itself only if the pod can't be reached. Whether the plugins' network calls and secrets work there is seen in AND-4.

## Stories

One story per journey. Status values: done, partly done, to do.

### AND-1 Type on my phone (the go or no-go)

Status: done (2026-11-02): go. Tried on the Pixel 9 Pro Fold (Android 17, Gboard) in a local journal: English, Korean and both on one line saved whole (all syllables composed, NFC), the entry marker intact and its `edited` stamp right, no errors in the app's log. No fix to the editor was needed. Not seen in the file, and nothing reported by the developer: inserting mid-sentence, swiping, autocorrect, undo. Left for AND-2: a second entry, which needs a way to start one.

The journey: I install a first build on my phone. It opens on today in a local journal, and I write a few entries in English and Korean, with Gboard's suggestions and swiping, around entry headers and section bars. No layout work yet: this story answers whether the plan holds.

Done when:

- The workspace builds for Android, with the desktop-only code behind `cfg`, and the app runs on the phone. The steps to set up the tools are written here.
- Typing, autocorrect, backspace across a header, Korean composition and undo work, or what fails is written down with its cause.
- A go or no-go, with the developer: fix our extensions, change them on the phone, or look again at the decision on Tauri.
- The logic that can be tested runs in Vitest, and how the phone is driven for a check (`adb`, the emulator) is noted.

Steps as they went (2026-11-02):

1. Tools: Java through `mise.toml`, Google's command-line tools in `~/Android/Sdk`, then `sdkmanager --install "platform-tools" "platforms;android-36" "build-tools;37.0.0" "ndk;30.0.16248370"`.
2. `pnpm tauri android init --ci` made `src-tauri/gen/android`.
3. `pnpm tauri android build --debug --apk --target aarch64` makes `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` (350 MB: debug symbols).

The core built for Android as it was, zstd's C code included (`done/search.md`'s check). In the app, `arboard`, `spellbook`, `menu.rs` and the menu's handler are desktop only. On a phone `pick_journal`, `paste_image`, `show_context_menu` and the spelling commands answer with nothing, and journals are made in the app's data folder. To install and start it: `adb install -r <apk>` (if `adb devices` lists nothing while `lsusb` shows the phone in debug mode, `adb kill-server` and look again), then `adb shell monkey -p dev.todayd.app -c android.intent.category.LAUNCHER 1`. To read a journal's file from a debug build: `adb exec-out run-as dev.todayd.app cat '/data/user/0/dev.todayd.app/Journals/<name>/<day>.md'`. The Fold has two displays, so `adb exec-out screencap` needs `-d <id>` (`dumpsys SurfaceFlinger --display-id`). Android stops the app about a second after its first start following an install (`handlePackageUpdate` in the log; this explains the "died right after an install" seen before), so wait about 12 s after `adb install`, and check `dumpsys window | grep mCurrentFocus` shows the app before any `input`: otherwise taps and text go to whatever else is open. A debug build's webview takes Chrome DevTools: `adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>`, then `/json` for its WebSocket, which also reaches `window.__TAURI_INTERNALS__.invoke`.

### AND-2 Today on a phone's screen

Status: done (2026-11-04). Built: the page is kept clear of the system bars and keyboard (`MainActivity.kt`); reading mode; the bar above the keyboard (`EditBar.tsx`); the day list on a tap of a corner button; settings filling a narrow window, without what is desktop only (`device.ts`, `isPhone`: width picks the layout, the device picks what touch needs, since an unfolded Fold is wide and still has no pointer).

Tried on the phone in the test journal, driven by `adb`: opens with no cursor or keyboard; a swipe stays in reading; a tap edits, with the keyboard and bar up; the bar's Entry and Undo keep the keyboard up and write the right file; closing the keyboard goes back to reading; long press selects a word; a checkbox and Hide work by touch without opening the keyboard; the day list stays open and a tap beside it closes it (narrow), or closes a few seconds after a touch in the note, as on the desktop (unfolded); a swipe to the left on it closes it, folded and unfolded; "New journal" shows its form. The earlier "New journal closed the panel" didn't recur; "Open another folder" sat beside it and did close the panel, so a mistaken tap is likely, not proven.

Tried by `adb` on 2026-11-04: unfolding (`cmd device_state state 2`) with the keyboard up keeps the day, the cursor and the text typed, and the layout follows the wide screen; folding closed the keyboard and left the app editing with the bar at the bottom, fixed (a new width compares the window's height with the screen's: `followWindow` in `Editor.tsx`), and seen in the release. A link tapped while editing places the cursor; while reading it opens Chrome. Merge, Bold and the ⋮ menu's Refresh and Hide work by touch. A new entry from the "+" closed with nothing typed left an empty entry in the file, fixed: a marker put in by a button comes out like one put in by the cursor (`phoneEntry`, `phoneentry.test.ts`). Not tried: the bar during Korean composition (`adb` can't type through an input method). Seen: a tap just after an entry's text can land on its Reply and open the thread, for the developer to judge. The back button does what Esc does (settings, search, the day list, an earlier day) and leaves the app from today; tried, except with a question dialog open over today, where it leaves the app. A narrow window shortens the title to "Tuesday, Nov 3". At the developer's wish, the menu button, title and `← Today` share one row on a phone, the title small with the keyboard up, and Refresh and Hide wait behind one ⋮ on each bar (a single dot was tried and turned down). The footer's add-images button is hidden on the phone; the edit bar has gallery and camera buttons instead (AND-6), and its new entry button is `↵`. A Table button inserts a table, as Format → Table does on the desktop (2026-11-04; rows come from Enter in a row, columns from the desktop's menu only). Look and feel is the developer's to judge. On 2026-11-03, at the developer's wish: on a phone the note's text sits 16px from each side, its left edge under the left end of the menu button's lines (the title's right edge too); the day list's top row is taller (56px) with larger search and settings buttons and journal name; and the app is named Todayd (the launcher's label, the window title, messages that name it; folders, the package id and the pod's commit author stay lowercase).

The journey: the app fits my hand. Today fills the screen, the keyboard never covers the line I'm typing, and a small bar above the keyboard holds a new entry and the styles I use. The day list slides in from the side, and settings fill the screen. Section bars and hidden chips can be touched. Long-press selects text as in any app. The desktop looks as it did.

A journal opens in reading mode, with no cursor and the keyboard closed (raised by the developer, 2026-11-03). A touch that isn't a scroll puts me in edit mode at the entry I touched.

Done when:

- The window's width picks the layout; a phone and a narrow desktop window look the same, so most of it can be tested on the laptop.
- The line being typed stays visible as the keyboard opens and closes.
- Folding and unfolding the phone keeps the open day, the cursor and unsaved text, and the layout follows the screen.
- The journal opens in reading mode. Scrolling stays in it, and a touch that isn't a scroll starts editing at the touched entry.
- A new entry and the styles (the desktop's Ctrl+Enter and right-click menu) are reachable by touch.
- Links open, checkboxes tick, and the Merge button works by touch, or merging is left to the desktop.

### AND-3 Connect my phone to my pod

Status: done (2026-11-04), without the simple model's screens and the QR code, which went to `../simple-journals.md` at the developer's wish (2026-11-04). On 2026-11-02: paired with the cloud pod over HTTPS through the old screens, with Android's certificate check (`rustls-platform-verifier`; `MainActivity.kt`, `init_tls` in `lib.rs`; the WebSocket's TLS in `sync/client.rs`). My Journal arrived whole: 36 files, hashes identical to the laptop's. Live sync tried by the developer the same day: fast. Left: the simple model's screens, the words about reaching the pod. Seen: a local "My Journal" on the phone made the pod's arrive as "My Journal 2", the case the simple model is to end. On 2026-11-04, with the release installed fresh: the first-start screen fits the phone (the buttons stacked, no folder path or "Open a folder…"), the pairing form says "This phone" and offers the phone's model as its name; paired with a code from the pod, My Journal (61 files, 18 MB) opened in about 5 to 8 s, its Open button showing "…" meanwhile, so it does block for those seconds (days arriving newest first is in the backlog). The words about reaching the pod: the footer reads "Offline" (2026-11-04); a VPN hint wasn't added.

The journey: with the phone on my tailnet, I start the app, enter the pod's address and a code from "Pair another device" on my laptop (or scan its QR code), and pick My Journal. The days arrive, newest first, and I can write before they have all come. If the pod can't be reached, the app says so in words that point at the VPN.

Done when:

- HTTPS and the WebSocket reach `https://pod.example.ts.net` from the phone, with the certificate verified.
- Pairing works on the phone's first-start screen, which also offers starting a journal on the phone with no pod.
- The simple model (Decisions made in drafting) is what the phone's journal and pod screens show: the list, the switch, Remove from this phone, the pod section.
- A journal of a real size (My Journal, with its images) arrives without blocking the app; how long and how much data it takes is noted.
- The QR code, if it earns its place over typing a short code.

### AND-4 In step with my laptop

Status: done (2026-11-04). Live sync between the phone and the laptop tried by the developer while the app is open (2026-11-02). Going to the background saves at once and tries one sync, and coming back syncs at once (`visibilitychange` in `App.tsx`). Tried on the phone in the test journal, driven by `adb`:

- Typed, left the app and force-stopped it, all within 470 ms (under the 800 ms autosave delay): the line was in the file, and reached the pod at the next opening.
- The same with the kill 1 s after leaving: the line was already on the pod.
- A change on the pod while the app was hidden for 45 s: on the phone within about 1.1 s of coming back, and in the editor.
- Wi-Fi and mobile data off (`svc wifi disable`, `svc data disable`; airplane mode alone left the Wi-Fi on): the line stayed in the file after a kill, the footer read "Saved locally", and it reached the pod once the network was back.

Korean typing, tried with real Gboard key taps (2026-11-03): whole with the edit stamp held back. A marker inserted during composition, by typing under the "new" header, saved the first syllable as `ㅇㅣ미지`; writing it on `compositionstart` didn't help. So on a phone the marker goes in when the cursor lands where a new entry would start (`phoneEntry` in `entries.ts`), and comes out if the keyboard closes with nothing written. Tried with real Gboard taps: the day's first entry and under the "new" header, both whole. Closing with nothing typed is covered by `phoneentry.test.ts` only. If the app is killed with the marker in and nothing written, an empty entry stays.

A conflict on the phone (2026-11-04, the release): the phone offline, the same line changed on it and on the pod; back online, the diff showed as on the desktop. "Use this" took the conflict away and kept the day's line: the conflict's lines end with a line break, and when another entry's header follows, the editor's header guard dropped the change. Not phone-specific; fixed in `accept` (`conflicts.ts`, with a test), and tried again in the release: "Use this" put the phone's line in and it reached the pod. The heading now says "From this phone". The battery (2026-11-04, `dumpsys batterystats` since the last charge, about 2 hours on battery with 7 minutes in front): 10 mAh of 463 mAh discharged, about 2%; most of it counted while the app was cached in the background (its network). Fine for now; a full day wasn't measured. Not checked: Korean composition in progress when leaving (`adb input text` isn't an input method), a merge after days offline (the merge is the desktop's, covered by the core's tests). Seen once: the sync right after the network came back failed with `invalid peer certificate: Revoked`, and the next three passed. Let's Encrypt's certificate itself is in date. Cause unknown (Android's revocation check with the network just back is a guess), so nothing was changed; look into it if it recurs.

The journey: I write on the phone, and it's on my laptop in seconds. Later I open the phone and see what I wrote on the laptop by the time I start reading. In a tunnel I keep writing, and it goes across when the phone is back. Android can stop the app at any moment, and I never lose a line.

Done when:

- While the app is open, sync is live, as on the desktop.
- Going to the background saves at once and tries one sync; being killed after that loses nothing.
- A day changed on both devices merges, also after days offline, and conflicts show as on the desktop.
- Sync's journey is covered by the existing integration tests where the phone adds nothing, and tried by hand where it does (killing the app, airplane mode, the VPN off).
- The battery is looked at after a normal day's use.

### AND-5 Look back and find

Status: done (2026-11-04). Tried on the phone in the test journal: a day opens from the list in reading mode; search fills a narrow window and finds what I wrote; a tap on a result opens its day with the keyboard closed, in place of the results (the corner arrow and the back button return to the results as they were; closing search returns to the day before it). Seen once, not again: a tap on a day in the list went to the note instead. On 2026-11-04 in My Journal: the index, removed and rebuilt, was ready about 0.5 s after the page loaded (21 days, 48 KB); searching a word found the right entries. Found and fixed: the "+" and back-to-top buttons floated over the search results.

The journey: from the day list I open an earlier day, read it and fix a line. Search finds what I wrote, as on the desktop and with the same words.

Done when:

- The day list and the search pane work by touch, one at a time on a phone's width.
- The index is built on the phone in the background from a real journal; its build time and size are noted (`done/search.md` expects up to a minute).
- A result opens its day at the entry, with the keyboard closed.

### AND-6 Photos in my log

Status: done (2026-11-04; how it works in `areas/attachments.md`). Tried on the phone in the test journal, by DevTools with the screen locked: images reach Rust (3 MB in 745 ms) and are refused if they aren't images, and `journal://` loads them with no CORS setting. Tried in desktop Chromium, the same engine: a 2.9 MB photo with an orientation tag became 826 KB, upright, 2048 px, with no tags. The developer's first real photo (My Journal, 2026-11-03): its link and `shown` comment reached the laptop's copy of the day, with the file in `attachments/`. The camera button opened the gallery (found by the developer, 2026-11-04): the app targets SDK 37, and since Android 11 `resolveActivity` finds no camera app unless the manifest declares the `IMAGE_CAPTURE` intent under `<queries>`, so wry's file chooser fell back to the picker. Declared in `AndroidManifest.xml`; tried on the phone by `adb` the same day: the camera opens, and its photo goes into the entry. Also from the developer's use that day: "Adding photo…" while a photo is kept, the link drawn as its name (one line, cut short) with an × to remove it, tried by a real tap. A locked phone pauses the page's timers and `canvas.toBlob`, so a check needs the phone unlocked. HEIC isn't accepted (Pixel's camera writes JPEG).

The journey: from the bar above the keyboard I add a photo from my gallery, or take one, and it goes into the entry I'm writing as on the desktop, and across to my laptop. Images written on the laptop show here when I tap their links.

Done when:

- Android's picker and camera give the app a photo, copied into `attachments/<day>/`.
- Images load in the webview (the `journal://` CORS question above).
- A phone photo's size is dealt with, or it is noted as pressing the backlog's "Pasted images kept small".

### AND-7 Build and update it

Status: done (2026-11-04). `scripts/android-release.sh` builds a signed release (19 MB) and installs it; the key is kept outside the repo, for the developer to back up (`areas/android.md`, "Release builds"). Seen once: right after an `adb install -r`, when Android restarts the app, it opened editing with the keyboard up and a new entry's marker (taken out again when the keyboard closed); a plain restart opened reading. The same as "the note having focus after a reload" seen on 2026-11-03; not looked into. Keep rules for the names Rust calls by JNI were added for R8 (not tried without them); pairing over HTTPS works in the release. A plain icon of our own: a sunrise in the accent on the app's dark grey, also the desktop's. An update installed over the release kept the journals, the pairing and the hidden sections. The debug build was uninstalled once for it (a different key), and the phone paired again as "Pixel 9 Pro Fold"; the uninstall took the stray "My Journal" folders with it. `areas/android.md` covers what differs on Android.

The journey: one command here builds a signed release and installs it on my phone. A new build keeps my journals and my pairing.

Done when:

- The command exists, and the signing key is kept outside the repo, with where it is backed up noted (losing it means reinstalling).
- The app has an icon of its own on the phone's home screen (the backlog's icon, at least a plain one).
- `architecture.md` and an area file cover what differs on Android.

## Build order

AND-1 first, since it can overturn the epic. Then AND-3 and AND-4, so I use it for real as early as possible, even in a rough layout; AND-2 alongside; AND-5, AND-6 and AND-7 as use shows what is missing. The story order above is the order of the journey. From 2026-11-04, at the developer's wish, the stories' "Not tried" items wait in `progress.md`'s list of things not yet tried, and building goes first.

## Open questions

### Q1 A new entry on the phone

Settled (2026-11-04): both kept. Built as recommended (the bar's `↵`). Since 2026-11-04 a round "+" button at the bottom right also starts one while the keyboard is down (after Keep's "Create a note"; `areas/editor.md`, "The edit bar"), so what is left is the developer's verdict on the two together. There is no Ctrl+Enter. The same pause rule as the desktop (a new entry after 15 minutes), plus a button in the bar above the keyboard. No composer box (`use-cases.md`'s Terms mention a submit button for "elsewhere"; this would replace that with the text-editor feel). A low-level question to settle in AND-2 by trying it.
