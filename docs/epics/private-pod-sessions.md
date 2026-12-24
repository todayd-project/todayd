# Epic: Private sessions, end to end

Status: in progress (created 2026-11-17 with the developer; PP-C0 done, PP-C1 built 2026-11-19 and waiting for its first run from the app; PP-C3 built and deployed; PP-C4, my password, designed 2026-11-19, both slices built by 2026-11-20). Third of three epics for a 0.1 prototype of the private pod (`areas/private-pod.md`); it joins `private-pod-platform.md` and `private-pod-store.md` and starts when both are done.

## Goal

I use the test journal from the desktop and the phone against a pod that exists only while I use it and that the host can't read: the app asks for a session, checks the sandbox, sends my key, and syncs; what I wrote is there in the next session. Then I live with it for a week, to find what the design missed.

## Out of scope

- Key recovery and passing the key at pairing: one device makes the key, and it is copied to the other by hand.
- More than one customer, sign-up, a customer's own model key, the record of prompts for the customer.
- Reproducible builds and the published list of hashes: the hash is pasted in by hand.

## Stories

### PP-C0 A pod starts locked and is handed its key

Status: done (2026-11-18): built, run as a sandbox on the AWS host, and unlocked from this computer by the developer. How it works: `areas/private-pod.md`, "The unlock, as built". Tests: `pod/tests/unlock.rs` (7, against the object store in memory).

**Run on the AWS host** (image `04f6ff967c65`, PCR0 `094ff8e2…`, PCR5 `cec03918…` as before; a sandbox of 768 MiB, confidential, no debug mode): the sandbox boots locked, `todayd-pod unlock` checks its attestation and unlocks it, and it serves. Measured with the journal of three years (1,062 days and 300 notes, 28 MB, put in the bucket under a test prefix through a pod in Docker on the parent, 100 ms a save):

| | |
|---|---|
| The sandbox started, to `/health` | 1.8 to 2.2 s (four boots) |
| The unlock, to the journal served | 0.57, 0.74 and 0.93 s (three sandboxes); 0.17 s with an empty bucket |
| The first unlock after the journal was put there, packing 37 groups | 16.4 s, once (6.0 s on the parent: the store's backlog) |
| Memory left with the journal loaded | 134 to 147 MB of the 688 MB the guest counts; 143 MB a minute later |
| A second unlock with the same key (new credentials) | under 1 ms in the pod |

So a session's cold start is about 2.5 to 3 s before the app's own sync. The unlock in a sandbox is slower than the same start on the parent (0.4 s): its network goes through the parent. **Memory is tight**: with three years of text and the embedding model as it is, about 140 MB are left in 768 MiB, before the agent's Python or an attachment read into memory (Q4; the smaller model is the lever). **Not measured: a search answered** (the pod has no route to search by; it is the agent's tool, and this pod has no model key), and whether the journal's vectors were being made during that minute.

**A first unlock was run on the host**, with the role's credentials, which so stay on the host, and a test key made there; then **the developer ran one from this computer** (2026-11-18, a key of their own, the prefix `mine`): trusted, unlocked in 108 ms on the empty prefix, 208 MB of 688 MB left, a pairing code given.

**Chosen while building; say if any should change:**

- **The bucket and its prefix come with the unlock, not at the start** (the story said "started with a bucket"): the image and its command line are measured and the same for everyone, so a pod is started with `--locked` (`TODAYD_LOCKED`, set in the sandbox's image) and nothing else of a customer's.
- **The first pairing**: a pod with no devices answers the unlock with a pairing code, over the checked connection. The devices are among the pod's files kept in S3, so the next sandbox has them and gives no code.
- **The time zone** comes as a name and is set as the pod's `TZ` before it reads anything; a name the image doesn't have is refused. A second unlock doesn't change it.
- **An unlock that fails after files were written** (an old copy found out, a journal missing) leaves the pod refusing every unlock: start a new sandbox. One that fails before (a wrong message, no access to the bucket) can be tried again.
- **The last revs seen are the client's to remember**: `--seen <id>=<rev>` and `--seen-file`, which the command reads and then writes with what the pod serves. Without them a pod takes whatever copy it is shown (by test). A journal named there and missing from the copy is refused too, which is also what another key or an emptied bucket looks like.
- The unlock's answer carries the pod's memory (total and available, from the guest's `/proc/meminfo`): a sandbox has no console to say it on.
- A wrong key isn't told apart from a new pod: under another key every name is another name, so the pod finds nothing, and only `seen` says something should be there.

The journey: a sandbox boots with nothing of mine. From this computer a command-line client checks it, as `todayd-pod attest` does, and hands it my key, the bucket's credentials and the last rev my devices saw; the pod reads my journal from S3 and serves it. Stopped and started again, it has it back.

Done when:

- Started as a private pod with a bucket and no key, the pod serves only `/health`, `/attestation` and one route to unlock it; the API answers that it is locked.
- The unlock goes over the attested connection and after the check (`core/src/attest/connect`), from a command of `todayd-pod` for now; the app's side is PP-C1. It carries the key (or "plain", said outright), the bucket's credentials, and each journal's last rev seen, which the store already refuses an older manifest by (`Kept::open`'s `at_least`). The time zone and who the owner is (the first pairing, with no console) come the same way: to settle here.
- The key and the credentials are in memory only; a pod unlocked once refuses a second unlock with another key.
- On the AWS host the credentials are the host's role's, short-lived, read by the parent and handed on: the store's Q3, answered for the prototype.
- Run as a sandbox on the host with the journal of three years: measured, a start to the first day served, a search answered, and the memory held (PP-B1's last numbers).

### PP-C1 One real session

Status: built 2026-11-19 and run from the app the same day (it pairs and syncs; since 2026-11-20 My Journal is on the private pod). How it works: `areas/private-pod.md`, "A session, as built". Three choices made with the developer first: a service on the host starts the sandbox and hands out the credentials; a sandbox ends after ten quiet minutes; the app learns of its pod from a file written by hand.

**Tests**: `pod/tests/session.rs` (2: a device's whole session against a locked pod behind its own TLS, a stand-in for the host and the object store in memory: asked, unlocked, paired, synced, live updates, nothing readable kept, the sandbox ended, a second one unlocked with the rev seen and found by the client a live loop holds, new credentials handed on; and an old copy put back refused by what the device's sync remembers). The one thing they leave out is the check of the document, which only a sandbox passes (a feature of the core, `unattested`, that only the pod's tests turn on). `core` (the file), `pod/aws-nitro/session` (names, the role's credentials). The Rust tests, `pnpm build` and the editor's 544 pass, with the same 9 unhandled errors.

**On the AWS host** (2026-11-19): `host-setup.sh` built and installed `todayd-session` (on `<host>:7540`, the bucket in `/etc/todayd-nitro/session.env`). Asked from the host itself: the sandbox started in 1.8 s; asked again, 16 ms and the same boot; a pod that isn't there, 404; left alone, the sandbox was stopped 10 minutes and 4 seconds after the last ask, and its route taken out.

**The first run is the developer's**, since the key is made in their keychain and the role's credentials pass through the app. Write `~/.config/dev.todayd.app/private-pod.json`:

```json
{
  "host": "http://<host>:7540",
  "pod": "test",
  "prefix": "desktop",
  "images": ["<PCR0 hex>"],
  "devices": "<PCR5 hex>"
}
```

(The image is `47c4342b15f5` since 2026-11-19, with PP-C3: `test` on the host runs it; each new image's PCR0 is written into this file once it exists. Before it, `299ad935372b` (Q1, PCR0 `e7f40f17…`).)

Then start the app (`pnpm tauri dev`) with the test journal open. Within a minute it pairs with the private pod by itself (the terminal says so only if it fails; settings then reads "Paired with https://test.pods.todayd.example … A private pod"). In the test journal's settings: forget the pod for this journal, then put the journal on the pod, which is now the private one. The steps to try are in `to-try.md`.

**Chosen while building; say if any should change:**

- **The app pairs with the private pod by itself** the first time it runs with the file, and that pod is then the one anything new goes to (the newest paired: `pods::newest`), for every journal of this computer. My Journal stays on its own pod; a journal made or put on a pod after that goes to the private one, until the file is taken away and the other pod is paired again.
- **The test journal on two pods**: moved by hand as above, the old pod keeps its copy, and the phone goes on syncing with that one. They part ways until the phone is on the private pod too (PP-C2), or the old pod's copy is deleted.
- **The last revs seen come from the device's sync states**, not a file of their own: a journal this device doesn't follow isn't guarded by this device.
- **The host isn't asked more than once in 30 s** unless a request to the pod failed; **the sign of life is once a minute**, and only while a journal here is on the private pod (or it isn't paired yet).
- **A sandbox found running when the service starts is taken as asked about then**, so one started by hand (`nitro-pod start`) is stopped ten minutes after the service's next restart; one started by hand while it runs is left alone.
- **The key's place**: the Secret Service, as `todayd` / `private-pod-key`; one key for this computer's private pod whatever the file says. No way in the app to show it or to take one from another device: `secret-tool` for now (PP-C2 needs the phone's side).
- **The name `pods.todayd.example`** is built in (`session.rs`); the router's port is 443 unless the host says another.
- **The keychain is read at each unlock**, not kept in the app's memory between them.

**Left of "done when"**: the run itself; S3 holding only ciphertext and the parent's logs no journal text, looked at after it (by test, nothing readable is kept; the service logs addresses, names and times); and the measurement, app opened to first sync done, with a journal the size of the real one (the test prefix is in the bucket under a test key that is on the host, so through the app it needs a copy of My Journal put on the private pod, or the test journal's size taken as it is).

The journey: I open the desktop app. It asks for a session, checks the sandbox it is given, sends my key over the checked connection, and syncs. I write, close the app, and the sandbox is destroyed. I open it again: a new sandbox, and my day is there.

Done when:

- The app's connection to a private pod goes through the core's verifier (PP-A3); nothing is sent before the check passes, the device's token included.
- The app makes a key, keeps it in the OS's keychain, and sends it after the check; the pod keeps it in memory only.
- The pod loads from S3 with that key and syncs as today; after the sandbox is destroyed, a new session has everything.
- S3 holds only ciphertext, and the parent's logs hold no journal text.
- Measured with a journal the size of my real one: app opened to first sync done.

### PP-C3 A session ends by the pod's own signals

Status: designed with the developer and built 2026-11-19, by tests (the pod's activity and stop, a whole session ended and the next brought up by me in `pod/tests/session.rs`, an answer holding the pod in `pod/tests/agent.rs`, the host's rule, the app's input). Deployed on the host 2026-11-19 (image `47c4342b15f5`) and run from the app with the made-up journal Private Trial: it paired and synced, and the host stopped the idle sandbox after 612 s (its log: `stopping, Idle(600)`). Not yet seen: a run holding the pod past ten minutes, a stop refused for new activity, the caps. How it is built and what was chosen while building: `areas/private-pod.md`, "A session's end, as built".

The journey: I ask for a research on the phone and switch to another app; the answer is there when I come back. I leave the desktop app open over lunch; its sandbox is gone after ten minutes, and my first keystroke after lunch brings one back with everything in it.

Done when:

- The pod answers the host's `GET /activity` on its plain port with how long it has been idle and whether it works for me, by the list of signals in the area file; the app no longer asks the host once a minute, and says "the user is here" to the pod on real input, at most once a minute.
- The host stops a pod idle for ten minutes with `POST /stop`; the pod refuses new requests, stops its routines, writes its files to S3, tells the apps the session ended and exits; the host kills it after 30 s if it hasn't. A stop that arrives after new activity is refused and called off.
- The host stops a pod that has claimed work for 30 minutes with nothing from me, and kills one that hasn't answered for a minute.
- An app told the session ended doesn't open another by itself: the next thing I do does.
- By tests: a run in progress holds the pod past ten minutes; an open app doing nothing doesn't; nothing of the pod's files is lost at a stop.

### PP-C4 My password: one secret on all my devices, revocable

Status: designed with the developer 2026-11-19 (below). **Slice 1 built 2026-11-19 by tests** (the pod, the core and the desktop; how it works: `areas/private-pod.md`, "My password, as built"); tried from the app against the host by the developer 2026-11-19 and 20: set over the key and replaced, both working (what is left: `to-try.md`, "My password"). **Slice 2, the phone, built 2026-11-20 by tests** (`areas/private-pod.md`, "My password, as built", the code and the phone): a device with the password shows a code for another, the phone scans it, keeps the password sealed by the Android Keystore, and is in; run on the Fold 2026-11-21: it scanned the private pod's code from the laptop and works with the pod. It takes the place of the phone's key in PP-C2 (Q3).

**Chosen while building slice 2; say if any should change:**

- **The code holds the pod's file, not only the password and the address**: the host, the pod's name, its prefix and the measurements a sandbox is held to (`private-pod.json`), so the phone needs nothing typed or copied. About 330 characters as JSON after `todayd-code:`. A code shown after a new image is pushed carries the new image, and scanning it again is how the phone follows (until the good images ship with the app).
- **No one-time pairing code in it**: a device the pod doesn't know is given one at its unlock already, and pairs there and then, so the password is all it takes.
- **The code is shown at once, not behind the current password** (the developer, 2026-11-20: asked on the desktop, it saves nothing over typing it on the phone). Accepted with it: a device left open shows the password to whoever is at it. "Code for a device…" sits beside "Replace…".
- **Scanned with Google's code scanner** (Play services; its own screen, no camera permission for the app), not the webview's camera or a plugin of Tauri's with a camera view of its own.
- **One private pod per device**: a code of another pod is refused where a file names one; a code of the same pod writes its file again and is taken as a typed password is (kept if the pod takes it).
- **The phone's secrets are files in its config folder, each sealed with AES-GCM under a key of the Android Keystore** (`PodSecrets.kt`), not `EncryptedSharedPreferences` (deprecated). The Keystore's key isn't backed up: a file restored without it is taken as none, and the password entered again.
- **The phone without a private pod shows one muted line, "Scan a private pod's code"**, in settings' Pod section; with one, "Scan its code" (or "Scan the new code" once replaced elsewhere) beside "I have its password". A computer can't take a code: its file is written by hand, as before.
- **For the manager on Android to offer to save**: the save step has the new password as an unseen field of the form, which "I saved it" submits; the name fields are drawn out of sight rather than `hidden`, which a manager skips. Whether the Fold's manager offers to save and fill in the app's webview is the try.
- **The password's key time is in each session's measurement** (`key_ms` in `private-pod-measurements.jsonl`, and in the line the release writes to logcat, `adb logcat -s RustStdoutStderr`).

**Chosen while building slice 1; say if any should change:**

- **The salt is asked for before each unlock** (`POST /keyring` on the locked pod, with the bucket's credentials the device was given): one round trip more per sandbox, rather than a salt kept on the device that a replacement elsewhere makes stale.
- **An unlock may ask for a pairing code** (`pair`), and a device not paired does: the design's recovery, "on a new device I type the password", needs one when the pod still lists my lost devices, and whoever unlocks holds the journal anyway. Slice 2's QR code can carry one the same way.
- **Setting the first password keeps the devices; replacing one removes them.** The conversion of this computer's key is no lost device.
- **A removed device's token is remembered as removed** (its hash, in `devices.json`), so it is told "scan the new code" rather than a bare 401.
- **The key from before passwords is refused once a keyring exists**, though it is the same journal key: the journal key is never to leave the sandbox again.
- **Argon2id at 64 MiB and 3 passes**; a keyring asking for less is refused by the device, a set asking for less by the pod. About 80 ms on this computer; the phone's time is to be measured in slice 2.
- **zxcvbn's top score (4)** is "no pattern a guesser tries early"; its own warning is shown when it has one. One of my own that can't be checked against breaches (offline) isn't taken; the one made here isn't checked there.
- **The secrets the pod refused aren't tried again** until the keychain changes, so a wrong or replaced password doesn't start a sandbox every 10 s.
- **Replacing takes the current password, checked by the pod** (the developer, 2026-11-19, from the first try: a device left open could otherwise take the pod and remove my others). Asked first in settings, before the new one is saved over it in the manager. Setting the first one over a key asks for none.
- **The password is made into the key in NFC**, so é typed as one character or as e and an accent is the same password (the developer, 2026-11-19).
- **Replacing means every other device needs the new password** (the developer, 2026-11-20), whatever the reason for it. A removed device comes back by entering it: its unlock carries its token, the pod gives a code for one it doesn't know, and the device pairs again by itself. Built 2026-11-20, by tests. Rejected: a "Was a device lost?" question keeping the devices on a plain change.
- **The steps' names stay** ("Use it", "I saved it", "Set it" / "Replace"; the developer, 2026-11-20). Proposed and not taken: "Next: fill it back", "Set password" / "Replace password", "Step 2 of 3"; and "Apply" (it reads as a setting that can be changed back).
- **The current password isn't taken as the new one** (found by the developer 2026-11-20: it was, and only removed the other devices): refused on the replace screen and in `Session::set_password`. An earlier one is still taken: a history would need the pod to keep fingerprints of old keys, against the point of deleting them, and Argon2id once per remembered password.
- **A change the pod can't take isn't left half done** (the developer, 2026-11-20): the pod is reached before the form begins; a replacement is saved as a new entry (`todayd: test (new)`) and the old one kept until it is done; a failure that surely changed nothing leaves nothing pending and says so; one sent and not answered says it may or may not be taken, and the next unlock finds out. Rejected: the session finishing a pending change by itself at the next unlock (the intent kept and retried): more to build for a rare case, where the order of the steps and two entries in the manager do.
- **Weighed and dropped (the developer, 2026-11-20): a hint of where the password is saved**, shown when it is needed. It would have to be readable before the unlock, so plain in the keyring for the host to read and change, and the journal's own files (About me, Facts) are locked then too.
- **Tried by the developer 2026-11-19**, the first steps (findings fixed in `a36d696` and after): no symbols in the made password (kept, with a line on why), no Show on my own, Copy not saying Copied, the save step's two buttons (the password now beside a small Copy, one button), the warning made stronger, no current password asked to replace it (now asked and checked by the pod), and the prompts assuming a password manager (now neutral).

The journey: I set up the private pod and get a password, saved in my password manager. My phone scans a QR code from the desktop and is in. I lose the phone: from the desktop I replace the password, the phone is out at once, the desktop and the devices I still trust scan the new code. I lose every device: on a new one I type the password, and everything is there.

**The design** (the developer, 2026-11-19; the alternatives in `areas/private-pod.md`, Decisions):

- **One secret, the password**: what my devices hold (the OS's keychain; the Android Keystore) and what I keep as my recovery copy. No second recovery key.
- **The password unlocks a journal key, not the journal**: a random journal key encrypts everything in S3 (as the key does now) and never leaves the sandbox. The pod keeps it in S3 in a *keyring*, encrypted under a key made from the password, with a generation. So replacing the password never re-encrypts anything.
- **What it looks like**: a random password in the style of Google Password Manager's suggestions: 15 characters of upper- and lower-case letters and digits without look-alikes (`7wJnZmEPiQESyqw`, about 87 bits). Made by the app, or by my password manager. **My own** is taken if it has at least 15 characters, upper case, lower case and digits, no pattern a strength estimator finds (zxcvbn, in the core: words, names, dates, keyboard runs, repeats), and isn't in a known breach (Have I Been Pwned's range check: 5 characters of its hash leave the device).
- **Made into a key on the device**: Argon2id (about 64 MB, half a second on the phone), so the password never leaves the device, the sandbox's memory isn't used, and each offline guess costs much more. The device sends the derived key over the checked connection, as it sends the key today; the keyring's salt comes from the pod before the unlock.
- **The recovery copy is in my password manager** (most people's; the developer, 2026-11-19): at setup and after every replacement, the app puts the password on the clipboard for me to save in my manager, then clears the clipboard and asks me to fill a confirm field from the manager (autofill, or a copy from there): what is filled can only have come from where I saved it. The journal isn't put on the pod (or the replacement isn't done) until then. The fields are marked for autofill as a new password and as a password, under a name I'll find (`todayd: <pod>`), so on Android the manager offers to save and fill by itself (to try in the app's WebView); on the desktop, whose webview has no manager, it is copy and paste. Every few months the app asks me to fill it again: one tap with autofill, and it finds a stale entry after a replacement. **Without a manager**: a printable recovery sheet (the password and its QR code, like 1Password's Emergency Kit), confirmed by typing it from the sheet. The manager is trusted with the password: 1Password, Bitwarden and iCloud Keychain encrypt it end to end, Google Password Manager only with its on-device encryption on; the app says so at setup.
- **A new device**: a device in a session shows a QR code with `todayd-code:`, the password, the pod's address and a one-time pairing code. Scanning it keeps the password and pairs.
- **Replacing it (a lost device)**: from a device in a session. The pod makes the new keyring entry, deletes the old, raises the generation, and **drops every device's access but this one's at once**, a running sandbox included. The others are refused at their next request ("This device's access was removed: scan the new code"). Then the confirm step for the new copy.
- **An old keyring put back** is refused as an old journal is: each device remembers the keyring's generation, as it remembers the revs seen.
- **Recovery**: on a new device with none of mine left, I type the password; the pod opens the keyring and the journal as at any unlock.
- **Converting this computer's key**: the key in the keychain now becomes the journal key, put in a keyring under a new password; the keychain's entry is then the password.

**To build in two slices** (2026-11-19): first the pod, the core and the desktop (the keyring, the password and its checks, Argon2id, the confirm from the password manager, replacing, the old keyring refused, this computer's key converted), tried end to end from the desktop against the host; then the phone (the QR code shown and scanned, the Android Keystore, autofill in the WebView, on the Fold). My Journal moves to the private pod after the second (the developer).

**No re-encryption** (the developer, 2026-11-20): a new password seals the journal key again, and the journal key stays. Rejected: a new journal key and every object in S3 written again at each replacement (talked through 2026-11-19: written to a new place, the keyring switched by one conditional write, the old deleted; about 68 MB today).

Done when:

- The desktop and the phone unlock the private pod with the same password; the phone got it by the QR code.
- A password under the minimum is refused, and says why; a generated one and one from my password manager are taken.
- The journal isn't put on the pod before the recovery copy is confirmed by filling it from my password manager (or typing it from the sheet); on the Fold, the manager offers to save it.
- Replaced from the desktop, the phone is refused at once and is in again after scanning the new code; the old password unlocks nothing.
- A new device with only the password opens the journal.
- An older keyring put in the bucket is refused.
- My Journal's data, kept under the key of PP-C1, opens after the conversion without being re-encrypted.

### PP-C2 A week on the test journal

Status: to do, nothing left before it. PP-C3 is built; the memory is chosen, 1 GiB (2026-11-21: at 768 MiB My Journal's sandbox was down to 51 MB available; the private pod's raised the same day); the phone is on the pod by PP-C4's code. Q1 is built and Q2 is listed (2026-11-19, below). The test journal of this story, Private Trial, was on the pod `test`, destroyed 2026-11-21 (its objects still in the bucket); My Journal itself has been on the private pod since 2026-11-20, so the week can be run on it.

The journey: I use the test journal from the desktop and the phone for a week as I use My Journal, and write down what breaks or surprises.

Done when:

- Both devices in a session at once share one sandbox.
- Reminders, agent jobs, research and model calls have been used as usual; what works, what waits for a device and what is lost is written down (Q2).
- Something went wrong at least once and was found without logging in to the sandbox; how is written down (Q5).
- Measured: what the week cost (Q4).
- The findings are in `areas/private-pod.md`, and each design decision there is marked as held, changed or dropped.

## Open questions

### Q1 The agent's code beside the customer's key

To decide before PP-C2; its direction before PP-A2's numbers are read (2026-11-17), since a second sandbox for code runs would about double a customer's memory. Not new with the private pod: today's pod runs `run_python` with no sandbox beside the plain journal, so the test journal is no worse off in 0.1. The agent runs Python (`run_python`) and reads the web, in the same VM that holds the key and the journal in plain text, with the internet open. Attestation doesn't help: the threat is what the agent reads, not the operator. Today's answer for tool runs (`areas/agent.md`) has to be redone for a sandbox, where a VM inside the VM isn't available. **Decided 2026-11-17 (the developer): the agent's Python runs as a user of its own inside the guest, with no network**, reaching only its run's folder, `input/` (the upload it was handed, read only) and `output/`; not the journal, the pod's data or the pod's process. It fits how `run_python` already works (what a program wants changed it writes as calls in `output/calls.jsonl`, which the pod applies through its own tools); the change in code is `input/`, a symlink into the pod's uploads today, becoming a read-only mount or a copy. The boundary is the guest's kernel. Rejected: a second sandbox without the key (about twice the memory and slots a customer, and a protected channel between the two; it can be added later), and limiting where the guest may connect (the web tools need the open internet, and the limit would be the operator's). What stays: a program's output goes back to the model, which has the web tools; their own bounds are unchanged.

**Built 2026-11-19** (`pod/aws-nitro/init/src/run.rs`, `todayd-run-python`; `areas/private-pod.md`, "The agent's Python, as built"): in a sandbox every `run_python` goes through a small program that is root's with the setuid bit, which runs it as user 1002 in its own network, process and mount namespaces. **Checked in a confidential sandbox on the host** (`sudo nitro-pod check test python` boots the guest into `todayd-pod check-python`; image `299ad935372b`), 17 of 17: the program runs as 1002; can't list or read the journals or the pod's data; doesn't see a file of the pod's in `/tmp`; can't connect to 1.1.1.1 or to a port of the pod's on loopback, and has `lo` alone; sees two processes; reads `input/` and can't write it; writes `output/`, whose `calls.jsonl` the pod reads; can't write its folder elsewhere; a file it left in `/tmp` and a process it left running are gone with it; can't start the runner; its folder is removed, with a folder it had closed to everyone; a plain run takes 20 ms; one stopped at its time limit is ended. The same image boots, is trusted and unlocks the three years in 961 ms with 144 MB left, as before.

Chosen while building; say if any should change:

- **Only a sandbox's image has the runner** (`TODAYD_PYTHON_AS`, set by `build-image.sh`): the pods in Docker run Python as before, as the pod's own user with its network. A pod told of a runner never falls back: a run it can't make fails.
- **`input/` is a read-only bind of the upload as laid out**, not a copy: a copy would be up to 64 MB more of a sandbox's memory.
- **The run's `/tmp` is its own, 16 MB, gone with it**; before, a program could leave files in the pod's.
- **The volumes are the pod's user's alone** (0700; they were 0755): the embedding service never read them.
- A program ended by a signal now reads "failed, with exit code 137" in a sandbox, not "ended by a signal".

### Q2 Jobs that outlast the app

A session ends when the app goes quiet, but a research or an agent's job runs for minutes, and a phone suspends an app in the background. Reminders are safe (the phone's alarms). The same holds for everything the pod does today with no device awake: the night's memory run, the morning's day and its sections, agent jobs, notifications, the saves to storage. To find out in PP-C2: how long a session should outlive the last signal, and what a job cut short leaves behind.

**The list (2026-11-19, read from the code: `PodJournal::start` in `pod/src/server.rs` and each routine's file; none of it tried on a sandbox).** A session lasts while a desktop app is open (its sign of life, once a minute) and ten minutes more; the phone has no side yet. A sandbox's end is a kill, not a stop.

| What the pod does | With no session | So |
|---|---|---|
| A reminder's post on today when due (`due.rs`) | Not posted; the pod notes what it posted, so the next session posts what it missed, at once | Late. The phone's alarm rings on time by itself |
| An agent's job at its time (`jobs.rs`) | Not run. At the next session every job whose time has passed runs once, then a repeating one moves to its first time still to come | Late, and all at once at the day's first session (the S&P at 9:00 runs when I open the app). The phone's alarm for it still rings 2 minutes after its time, with no post: an open problem, worse here |
| A job, an answer or a research running when the session ends | Killed with the sandbox. A job is taken off its list before it runs, so it is lost, not run again; an answer shows as failed at the next session and isn't asked again by itself | Lost. On the desktop only if I close the app within the run; on a phone, whenever the app leaves the front for ten minutes |
| A started plan's steps (`workflows.rs`) | Stops between or within a step; its state is among the pod's files kept in S3 | Not known: whether a plan found "running" at a start goes on by itself. To find out in PP-C2 |
| The night's memory run (`reflect.rs`) | Not run at night; it looks at every day that has ended, so the next session does them, a call a day | Late: About me and Memories are the day before's until a few minutes into the morning's first session |
| A day's subtitle and summary (`subtitles.rs`) | The same: caught up, the latest day first | Late |
| The new day and its sections | Already the app's: a day is made, and its template run, when I come to the window | No change |
| A note's scope line after a change (`summaries.rs`: five quiet minutes), the vectors (`meaning.rs`: 20 s), a link's summary, a merge | Run within the ten minutes a session outlives the app | No change, unless the ten minutes are shortened under five |
| Saves | A journal's save is in S3 before the device is answered. The pod's other files (the agent's state, usage, the vectors) every 5 s: the last 5 s before a kill are lost | Nothing of mine; a job's note of having run could be, if it ends in those seconds |
| The export to GitHub | Only when I press it | No change |
| Thinning the history, hourly | Only in sessions over an hour | To look at with the store: whether the S3 store thins at all |

**Decided 2026-11-19 (the developer), built the same day** (`areas/private-pod.md`, "A session's end, as built"; the story is PP-C3):

- **Jobs running late: later.** Nothing for now; the app-driven jobs redesign takes it up.
- **The pod says whether it is in use**, from what I do through an app and from the work it does for me; the app's sign of life to the host goes. A desktop app left open and untouched loses its sandbox after ten minutes.
- **A graceful stop**: the host asks the pod to stop, the pod ends its work and writes its files, and the host kills it only after 30 s.

### Q3 Every client

Whatever talks to a private pod needs the verifier and the key (how a device gets the key: PP-C4): the desktop app, the Android app, the watch if it talks to the pod itself, and `todayd-mcp` should it ever use a pod. The logic is in the core; each client's networking has to go through it (the webview's own can't).

### Q4 What it costs

Memory is held whole per sandbox, and the embedding model raises the floor. First figures (2026-11-18, from PP-A2; estimates from a pod with no journal that has embedded nothing, to be replaced by measurements):

- A sandbox boots and loads the model in 512 MiB, and takes 546 MiB of the parent's pool (2 MiB more, and 16 MiB for each of its two devices). The model is 319 MB of that (EmbeddingGemma-300M at 8 bits).
- An `m8g.large` (8 GiB, about $80 a month on demand, never stopped) allows 10 sandboxes at most (5 per vCPU): 7 fit in today's pool of 4 GiB, and 10 in a pool of 6 GiB. At the cap, about $8 a month for each session running at once.
- The M family's 4 GiB per vCPU leave about 750 MiB a sandbox at the cap, so a smaller model adds none there. The same model at 4 bits (about 180 MB, not downloaded; its search quality not compared) would count on the C family, 2 GiB per vCPU and about a fifth cheaper: about 3 sandboxes per vCPU at 8 bits, 5 at 4.
- If a session at work needs 768 MiB or 1 GiB, memory is the limit again. So: measure the pod at work with the model as it is first (PP-A2), and only then weigh 4 bits.
- No pool of waiting sandboxes is paid for (PP-A4, put off).
- **At 1 GiB a sandbox** (worked out 2026-11-19 from the rules above, not tried): each takes about 1,060 to 1,075 MiB of the pool, so 3 fit in today's 4 GiB, 5 in 6 GiB and 6 in 6.5 GiB, the most an `m8g.large` allows; at 768 MiB, 7 in 6 GiB. About $13 to $16 a month for each session running at once, for about $11 at 768 MiB. The parent itself uses about 350 MB at rest with no sandbox (read on the host, 2026-11-19: Docker, Tailscale, the router and the session service), more while an image is built there; in the real design it is a host of the data plane with a small agent, so its share is a fixed cost that shrinks on a larger instance (about 58 sandboxes of 1 GiB on 64 GiB). The pool's size is a boot option of the parent's kernel.
- **The model is to be replaced by a smaller one, such as the same at 4 bits** (the developer, 2026-11-18, while sizing the store's memory). Not done: its story is PP-A5 in `private-pod-platform.md`, part of 0.1 and before PP-C2 (the developer, 2026-11-19). It shrinks the model in memory, not the stored vectors, which are already one byte a value (772 bytes a passage, `core/src/search/meaning.rs`); the journal is embedded again once, as a new profile, and the search quality is still to compare. Compared 2026-11-19 (`private-pod-platform.md`, PP-A5): the model stays as it is. At 4 bits it searches the same and takes no less memory, since llama.cpp unpacks it; at 8 bits most of its memory is the file's pages, which the kernel can take back.

### Q5 Running it blind

No login and no debug mode in production. What the pod may log (sizes, timings, ids), and how a fault is found from that.

### Q6 S3 access for a real sandbox

Carried from `private-pod-store.md` (Q3): credentials by attestation or presigned URLs. Fixed credentials are fine for one user; decided before a second.
