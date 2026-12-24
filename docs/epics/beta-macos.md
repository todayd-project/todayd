# Epic: The macOS app

Status: started 2026-12-07 on the developer's Mac (Apple silicon, macOS 26.5): MAC-1 done; MAC-3 and MAC-5 built by tests and MAC-2 read through, all to try by hand (`to-try.md`); the rest to do. Beta epic H, wave 1, the first of the Apple track (`progress.md`, The beta). MAC-6 needs the Apple Developer Program and the whole of Xcode. Before `beta-ios.md`: the same webview engine, account and signing, and far easier to debug.

## Goal

The app on a Mac does what it does on Linux, as a signed build someone can download and open.

## What is there

The same Tauri 2 build. The desktop's code has only ever run on Linux with WebKitGTK; what is Linux's own is listed in `areas/android.md` ("Desktop only in `src-tauri/`") and `architecture.md` (Environment notes).

## Out of scope

- The App Store for the Mac: a signed download is enough for the beta.
- Windows.

## Stories

### MAC-1 It builds and opens my journal

Status: done 2026-12-07: a day written and saved by the developer in a local journal (`~/Journals/local/My Journal`)

A build on the Mac, a local journal opened, the editor's and Rust's tests run there.

Done when: the tests pass on the Mac and a day can be written and saved.

**As built, 2026-12-07.** `pnpm tauri dev` opens the window; `pnpm build` passes, `pnpm test` passes its 776 tests, and the Rust tests of the app, `core` and `mcp` pass. What the Mac found:

- **Two files named alike but for their capitals** can't be told apart by a Mac's disk: `./Clock` read `clock.ts`, `./Articles` read `articles.ts`, so the build and 16 tests failed. `Clock.tsx` is now `ClockFace.tsx` and `Articles.tsx` is `Reader.tsx`. Not to do again: no two files in a folder whose names differ only by capitals.
- **A journal reached through a link wasn't watched** (`core/src/sync/live.rs`, `watch`): a Mac's watcher names a changed file by its real path, so an edit made outside the app to a journal under a linked folder (`/tmp`, `/var`) never synced. Both paths are taken now. Found by `pod/tests/sync.rs`, `a_computers_live_loop_keeps_it_in_step`.
- **The icon was a quarter larger than its neighbours in the Dock** (the developer's screenshot): a Mac's icon is an 824 square in a 1024 canvas, ours filled it. `icons/source/icon-macos.svg` is the Mac's drawing and `scripts/macos-icon.sh` makes `icon.icns` from it; the other platforms keep the full square. The icon is copied into the app when it is compiled, and cargo didn't see a new `icon.icns`: two runs showed the old one; `src-tauri/build.rs` now names the file, so a new one is built in. Seen right in the Dock by the developer the same evening.
- Two tests were Linux's own: one reads `/proc` (kept to Linux), one took a temporary folder's path for its real one (a Mac's `/var` is a link).
- **The server programs' tests don't all pass on a Mac**, and the sandbox's init doesn't build there: `architecture.md`, Environment notes.

### MAC-2 What was Linux's own

Status: read through 2026-12-07, each to try by hand (`to-try.md`, "The Mac app")

Each desktop-only piece checked or given its Mac form: images through `journal://` in the Mac's webview, the right-click menu, the clipboard's images, spelling, the folder picker, the pinch guard.

Done when: each is tried by hand on the Mac and noted here.

**Read in the code, 2026-12-07; none seen yet.** Nothing here is written against GTK but the two lines kept to Linux:

- **The image's right-click menu** (`menu.rs`) is Tauri's own menu, which a Mac draws as its own; the note's menu is the page's.
- **The clipboard's images** (`arboard`), **spelling** (Spellbook, its dictionary in the app) and **the folder picker** (`tauri-plugin-dialog`) are the same code on a Mac.
- **Images through `journal://`**: Linux needed a CORS setting on WebKitGTK for the dev server's page; a Mac's webview needs none. **Seen by the developer 2026-12-07**: an image added as a file shows in a day and in a note (`pnpm tauri dev`; a built app and a copied screenshot not yet).
- **The pinch guard** (`no_pinch_zoom`) is Linux's; a Mac's webview doesn't zoom by a pinch unless told to.
- **Cut, Copy, Paste, Undo, Quit by their keys** come from the app's menu on a Mac, which Tauri makes by default; the right-click menu's Cut, Copy and Paste go by `document.execCommand`, untried in a Mac's webview.

### MAC-3 The keys

Status: built by tests 2026-12-07; to try by hand, and the developer's word on the list

The app's shortcuts are on Ctrl (Ctrl+Enter, Ctrl+L, Ctrl+B). A Mac's are on Cmd, and some Ctrl keys are the system's own in a text field.

Done when: the list of shortcuts on a Mac is decided with the developer and works.

**As built, 2026-12-07.** The keys were already a Mac's: every shortcut is written `Mod-` for CodeMirror, which is Cmd on a Mac, and a link opens by a click with Ctrl or Cmd. Only the app's words said Ctrl. `src/keys.ts`, `keysHere`, words a shortcut for the computer it is on, as a Mac's menus do (`⌘B`, `⇧⌘Enter`): the help dialog, the edit bar's and the right-click menu's labels, the Reply and New entry buttons' hints, the reminders' "Clear completed" question. The list on a Mac, to say if any should change: ⌘Enter a new entry or reply, ⇧⌘Enter a reply to the entry the cursor is in, ⌘B, ⌘I, ⌘K, ⌘V, ⌘Z and ⇧⌘Z (a Mac's redo, where Linux has Ctrl+Y), ⌘F, ⌘click on a link, Esc. A Mac's own Ctrl keys in text (Ctrl+A, Ctrl+E, Ctrl+K to the line's end) are CodeMirror's on a Mac and take none of ours.

### MAC-4 The private pod from a Mac

Status: joined 2026-12-07 by the developer; left: across an update of the app, which needs a signed build (MAC-6)

The password in the Mac's Keychain (and what an update signed anew does to its access), a session, the sign of life.

Done when: My Journal on `nitro-pod` syncs from the Mac across an update of the app.

**As tried, 2026-12-07** (`pnpm tauri dev`, the pod now `my-pod`). The first try was refused, rightly: "The pod runs an image that isn't a known one (PCR0 b62e1419…)", and nothing was sent. The laptop had pushed that image and not yet its `src-tauri/hosted.json`; pushed and pulled here, the join went through. My Journal is in `~/Journals/my-pod/My Journal`, and the pod's password is in the login Keychain (service `todayd`, account `private-pod-password.my-pod`). Not yet seen: a day of use, and whether a build signed anew may still read the Keychain's item (a dev build is unsigned, and macOS ties an item to the program that made it).

### MAC-5 A job's wake

Status: built by tests 2026-12-07, and its launchd calls tried with a throwaway agent; the agent set by the app once the Mac joined the pod (below); a job run by it with the app closed not yet seen

WAKE-6 was built for Linux only (`epics/app-driven-jobs.md`): the Mac needs its own way to run something at a job's time with the app closed.

Done when: a job due while the app is closed on a Mac that is awake runs within a few minutes.

**As built, 2026-12-07** (`src-tauri/src/wake.rs`, `timer` for a Mac). The program is the same, `todayd --wake`; only the system's timer is the Mac's:

- **A launchd agent of mine**, `~/Library/LaunchAgents/dev.todayd.app.wake.plist`: `todayd --wake` at the next job's month, day, hour and minute (`StartCalendarInterval`; launchd has no year), run when the Mac wakes if it slept through the time, and at each login (`RunAtLoad`), which finds a time passed with the Mac off, as systemd's `Persistent` does. Written and loaded only when the time changes; with no job to come or `wake_closed` off, unloaded and deleted.
- **Two names taken in turn** (the second `dev.todayd.app.wake-2`): launchd reads an agent's file only as it is loaded, and unloading an agent ends the program it runs. So the program, started by one name, loads the next time under the other and unloads its own last. Shown on this Mac with a throwaway agent: one that unloaded itself wrote nothing after; a second load of a name is refused, so a name is unloaded before it is loaded; it ran at its load and at its minute.
- **Chosen while building, to change if wrong**: the exact time, not a look every few minutes (one start of the program a job, not 288 a day); `RunAtLoad`, which also starts the program once each time the app sets a new time, where it finds the app running and leaves; the agent names the path the app ran from, so a dev build names `target/debug/todayd`, as on Linux.
- **Set for real, 2026-12-07**: with My Journal on this Mac the running app wrote and loaded `dev.todayd.app.wake.plist` for the next job, 2026-12-08 07:20; launchd has it active, and its run at load ended with 0 (the app held the lock). To see: the job posted with the app closed.
- **Open**: macOS says "Background Items Added" the first time an agent is loaded, under the name of whoever signed the program, and lists it in System Settings, General, Login Items; unsigned, the name is the program's file. With a signed bundle (MAC-6) Apple's way is an agent kept inside the app (`SMAppService`), which the two names would have to fit: to look at then.

### MAC-6 Signed, notarized, updated

Status: to do

A build signed with a Developer ID and notarized, in a form to download; how it updates (`beta-distribution.md`, SHIP-3).

Done when: the download opens on a Mac that has never seen the app, with no warning to click through.

### MAC-7 A week on it

Status: to do

Done when: the developer, or an invitee, has used it for a week and what they found is fixed or listed.

## Open questions

- **Q1 Korean input** in the Mac's webview: the phone needed its own handling of composition (`areas/android.md`, New entries). To try early.
- **Q2 Intel Macs**: one build for both, or Apple silicon only.
- **Q3 The look**: the title bar, the fonts, the app's own right-click menu beside the system's. For the developer's eye.
