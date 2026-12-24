# Epic: A journal is local or on a pod

Status: **done** (2026-11-21, the developer). Was: built and tried on the desktop (2026-11-20). Redesigned with the developer that day in three talks (a pod per journal, then one pod per device), every story built by tests (PJ-1 to PJ-10) and tried by hand by the developer the same evening; this computer moved to the private pod with it. Left: a release for the Fold and PJ-7 tried there, then this epic to `epics/done/`; Q4 (words). Deleting a journal from a pod is its own epic, `delete-from-pod.md`.

It takes over `simple-journals.md` (parked 2026-10-26, in git). The screens: `areas/journals.md`; how sync works: `areas/sync.md`.

## Goal

Managing pods and journals needs the developer's own knowledge of how they work. On 2026-11-20 the phone, paired with the cloud pod, scanned the private pod's code and was then paired with both. Settings acts on the newest paired pod without naming it, so "Put on the pod" sent My Journal to the private pod while the desktop's copy stayed on the cloud pod: one journal on two pods, drifting apart. Getting back meant pairing, disconnecting and forgetting in an order only the code explains.

Wanted (the developer, 2026-11-20): the simplest thing that serves nine people in ten in the simplest way and still serves the tenth, simple for the user and simple in the code.

- **The simple use**: one pod, one journal on it, two devices (a desktop and a phone); a switch to another pod now and then.
- **The complex use**: several journals over different pods; trying pods; journals open at once that are on different pods; several devices sharing a journal.

Use cases (`use-cases.md`, Backlog, "My journals"): Manage my journals without knowing how they sync; Journals on different pods.

## One pod per device (decided 2026-11-20, third talk)

The developer, after trying the built screens: "Still the settings is complex and one reason is this multi pods possibilities. In reality, there will be 1 pod per user at any time."

```
device ──> one pod ──> the pod's journals (those on this device)
       ──> local journals
```

- **A device has at most one pod.** Every journal on this device is either on that pod or on this device only. No pod names on journal lines, no choosing a pod, no list of known pods.
- **The pod is the device's, set up once**, in a section of its own above the journal's: the pod, Add a device…, the private pod's password, and what is the pod's (its agent with its keys, Tools). The agent's keys are the pod's already (`pod/src/agent/mod.rs`); settings showed them under a journal, which hid that (the developer's question, 2026-11-20).
- **A journal's actions**: Put on the pod, and Keep on this computer only (Disconnect). With no pod yet, the device section's "Connect to a pod…" comes first.
- **Another pod is done by hand** (the developer: "we disconnect the journals from the existing pod and then put them on a new pod, all by the users"): Disconnect each journal; with none left on it, the device section offers "Use another pod…", which replaces the pod on this device; Put each journal on it. Another device does the same; a journal the new pod has already (same id) merges at its first sync. No "Change pod" in one step, no move question.
- **The rule**: this device's pod is replaced only while no journal of this device is on it; otherwise the section says to disconnect its journals first.
- **The developer's two pods on this computer**: disconnected and reconnected by hand when needed (the developer: "I'll just manually disconnect and reconnect"); no developer tool, no second config folder for the dev build.

Sketch (`areas/journals.md` to follow when built):

```
MY POD     test · private                         Add a device…
  Password   saved as todayd: test                 Replace…
  (the pod's agent and Tools sections)

JOURNAL    [ My Journal ▾ ]
  Name       [ My Journal ]
  Sync       on the pod · synced 12:05             Keep on this computer only…
  GitHub     github.com/… · saved 12:00            Disconnect…
  Remove from this computer…
```

| Journey | Steps |
|---|---|
| Start | Start writing (local), or "I have a pod" |
| Sync a journal | Put on the pod |
| Stop syncing it here | Keep on this computer only |
| Another device | Add a device… on the pod; the new device picks from the pod's journals |
| Another pod | Disconnect each, Use another pod…, Put each on it |

The sections below are the second talk's model (a pod per journal), kept for what still holds: one journal menu, the row shape, Remove, Import, the first start, the rename at a name taken, nothing deleted from a pod.

## The model (second talk, a pod per journal: replaced by the above where they differ)

The developer's words, 2026-11-20:

- A journal is in one of two modes: **local** (no pod) or **with a pod**.
- A device has several journals.

```
device ──has──> journal (a copy, in a folder)
                   │
                   └── on this device only
                       or connected to ──> one pod
```

- **Device to journal, one to many.** The same journal (same id) can be on several devices.
- **Journal to pod, none or one, per device.** The connection is this device's copy's: Disconnect on the laptop leaves the phone connected.
- **Pod to journal, one to many.** Devices connected to the same journal on the same pod share it.
- **Device to pod: no relationship of its own.** A device knows a pod because a journal of its is (or was) connected to it. The token is the key the connection uses; I never manage it.

One action each way, and nothing else about pods:

```
local  ──Connect──>      with pod
local  <──Disconnect──   with pod
```

The engine stores exactly this already: the journal's id in `.todayd.json`, the pod named in each journal's sync state on the device, the pod's address and token in `pods.json`. Only "the newest pod" as a default goes.

A private pod is a pod like any other here; its code and password are how Connect is given it.

## The journeys

### The simple user

1. **Start writing.** First start has one main choice and one quiet one: `Start writing` (My Journal is made on this device, with an id; no pod question) and "I already have a journal on a pod".
2. **"I want it on my phone."** The only reason a simple user meets a pod, so it starts from the journal's line in settings:

   ```
   On    this computer only              Connect to a pod…
   ```

   Connect to a pod… takes the pod's address and a code, or a scan. The device pairs and the journal goes up, in that one step.

   ```
   On    Home pod · synced just now      Add a device…   Disconnect
   ```

   Add a device… shows a code. On the phone: "I already have a journal on a pod", scan, and My Journal opens (a pod with several journals: pick from a list).
3. **Every day.** Nothing. Offline catches up by itself.
4. **One day, a new pod.** On the laptop: Disconnect, then Connect to a pod… with the new one. On the phone: scan the laptop's new Add a device… code; the phone sees it is the same journal, asks once ("My Journal moves from Home pod to New pod on this phone"), and merges what it had. The old pod keeps its last copy until I delete it there.

What the simple user never sees: a list of journals, a list of pods, a pod's name on anything but that one line, and the words merge, reconnect, forget, pair.

### The power user

The same, per journal. Shown only once there is something to choose:

```
MY JOURNALS
  ● My Journal      Home pod
    Work            Office pod
    Scratch         this computer only
  + New journal
  Get a journal from a pod…
```

- The list shows from the second journal on; each line says "this computer only" or its pod.
- New journal makes a local one. Connect offers the pods this device knows before asking for an address.
- Get a journal from a pod… lists a known pod's journals (or takes another pod's address and code) and brings the one picked here.
- Journals on different pods open at once each sync with their own: nothing to set.
- Remove from this computer… takes a journal off the device (not a pod matter; PJ-4).

Every screen is designed for one journal, and the rest shows when a second exists. Limiting the app to one journal was weighed and rejected: it removes only the choosing, makes "I started on the phone, then connected to my desktop's pod" a merge of two unrelated journals, and rules out the developer's own journals.

## Decisions

Confirmed by the developer, 2026-11-20. With one pod per device: 1 holds (the device keeps its pod with no journal on it, until "Use another pod…"); 2 and 3 go (a switch is by hand on every device, and a journal can't be on another pod here); 4 to 7 hold.

1. **The pairing stays after the last Disconnect**, quietly, so connecting again is one tap with no new code (it is what `pod_disconnect` does today). The cost: a pod the device knows with no journal on it, and nowhere to forget it. Forgetting it by itself is a few lines if that is wanted instead; for the private pod it would take its file and password too.
2. **A device left on the old pod after a switch keeps syncing with it.** Accepted: it is visible on that device's line, not prevented. Pods don't know each other.
3. **A code scanned for a journal this device has on another pod** switches it: asked once, then Disconnect and Connect in a row, merged by the first sync.
4. **Connect when the pod has another journal of the same name** (the pod refuses a second "My Journal"): both are kept, this one renamed. Merging two unrelated journals isn't built: one of them would have to change its id.
5. **A new journal starts local**, then Connect.
6. **Remove from this device** disconnects first if connected; the folder stays on disk.
7. **Nothing is deleted from a pod by the app.** After a switch the old copy stays; deleting it is the pod's command line, as today.

## What was rejected, and why

So the next session doesn't walk the same path.

| Idea | Why not |
|---|---|
| A device is paired with one pod at a time (this epic's first rule 1) | Rejected in the second talk; **taken in the third** (above): journals on different pods at once were the developer's case only, and settings paid for it on every line |
| A pod per journal (the second talk, built 2026-11-20 as PJ-1 to PJ-5) | A pod name on every line, a choice of pod in Connect, a move question, and the pod's agent shown under a journal; for a case the developer doesn't have ("1 pod per user at any time") |
| "Change pod…", moving every journal at once (proposed in the third talk) | The developer: the user disconnects and puts each journal by hand |
| A throwaway developer tool to swap pods on this computer, or a separate config folder for the dev build | The developer: disconnect and reconnect by hand |
| A Sync switch per journal, on or off (first PJ-2) | "Off but still on the pod" is a copy that quietly goes stale. Offline needs no switch; not wanting it here is Remove; so the switch became the two modes |
| Pods as accounts, with a Pod section to manage (pair, leave, forget) | A second thing to manage beside journals. A pod is a property on a journal's line |
| Move to another pod (first PJ-5), in one step | It is Disconnect then Connect; copying first has a window with two live copies |
| Take off the pod (the pod's copy removed for every device) | Needs a new route on the pod and its equivalent in the private pod's S3 store, to guard a drift the developer accepts (decision 2) |
| Leave this pod, Forget this pod | Leave is Remove from this device for each of its journals; with decision 1 nothing is left to forget |
| The pod's journals not here yet, as rows of the list | A list that depends on reaching every known pod; they show when asked for (Get a journal from a pod…) |
| The pod's id written in `.todayd.json`, so every device follows a move by itself | The thorough guard against drift; kept as the way to go if decision 2 turns out to hurt |
| One journal only | Above, under The power user |
| Remove from this computer… deleting a local journal's folder too, a box not ticked naming its file count (built and reverted, 2026-11-20) | Risky: a local journal's folder is its only copy (the developer). Remove leaves the folder; deleting it is the file manager's |
| Settings' journal menu picking which journal settings shows, the app staying on the open one (the developer, 2026-11-20) | About 15 commands and settings' state would take a journal other than the open one, and the editor's links (template, skills, memories) can't open another's files; judged too complex for what it gives. Picking a journal there switches the app |

## What goes, in words

| Today | After |
|---|---|
| The newest paired pod acted on, unnamed | The pod on the journal's line, or the one I just gave |
| Pairing as a step of its own (a code, a token, a scan) | Part of Connect |
| Put on the pod, Reconnect, connecting a folder to a pod journal with a merge question | Connect: upload or merge, worked out from the journal's id |
| Disconnect, Forget this journal, Forget this pod | Disconnect, and Remove from this device |
| The pod's journals in New journal's list, the switcher, the welcome list | One list of this device's journals; a pod's when asked for |
| A journal made on the pod | Made here, then connected |
| Open a folder…, "Merge into a journal on the pod…" | Import a folder as a new journal (PJ-6) |
| A folder per opening, "Name 2" | One folder per journal (PJ-3) |

Lost, and judged small: a pod's journals always in view; "Forget this pod" as one action for many journals; a journal born on the pod in one step.

## In the code

From reading `src-tauri/src/pod.rs` and the call sites in `Settings.tsx` and `Pairing.tsx` (2026-11-20); the two screens were not read line by line, nor the phone's Kotlin side. A net deletion. Two rules make it simple:

1. **No default pod.** Every call to a pod takes its pod from the open journal's sync state or from an argument. `pods::newest` and `paired_pod` go.
2. **Every journal has an id from birth.** Much of connecting branches only for folders without one.

**Goes:**

- `pod_join` with its `Ask` answer (the file counts, the "other journal" refusal): it exists for a folder with files and no id. Connect is what `pod_put_journal` does already: make the journal on the pod with this id, or find that the pod has it (`exists`) and merge by the first sync. Put on the pod and Reconnect are one path in Rust today; the three choices are the screens'.
- `pod_create_journal` (a journal born on the pod).
- `pod_forget` and "Forget this pod".
- `pod_connect` (a token typed for the open journal): only `api.ts` names it; check that nothing calls it, then delete.
- Sync state keyed by a folder's path: `settle`, `path_key`, `path_token_key`, `pods::adopt`. Old conversions for journals without ids; convert once and delete (the developer is the only user).
- `Pairing.tsx` as a step of its own; in `Settings.tsx` the pod's journal list, join, put and forget (about lines 500 to 940).

**Changes:**

- `pod_pairing_code`, `pod_journals`, `pod_open_journal` and `pod_restore` take their pod: the open journal's, or the one named. `pod_pairing_code`'s comment says "from the open journal's pod" and the code takes the newest: for a journal on an older pod, a device would be handed the wrong pod's code today.
- `pod_pair` is called by Connect and by Get a journal from a pod…, never alone.
- The private pod's scan (`private_pod_take_code`, and the app pairing by itself, PP-C1) becomes one way of giving Connect its pod, and no longer makes the private pod "the one new journals go to". The app reads one `private-pod.json`: one private pod per device stays the limit.
- `forget_journal` becomes Remove from this device (it disconnects already).
- Open a folder… gives the folder an id (rule 2 rests on it).

**New, all small:** the scan that switches a journal's pod (decision 3); the rename at a name taken (decision 4; the pod answers `409`, `name_taken`, today); the first start's two choices; the list hidden with one journal.

**Unchanged:** the sync engine, the merge, live updates, the pod's API (no new route), the private pod's session and password (PP-C4).

## Out of scope

- Changes to sync itself and to the private pod's session and password.
- Deleting a journal on a pod and removing a lost device from the app: the pod's command line (a private pod's devices are in its own settings, PP-C4).
- Two private pods on one device.
- Getting a pod: every journey assumes I have an address and a code. For someone who isn't the developer this is the hard part of the simple use; its own work.
- A journal shared with someone else.

## Stories

One story per user journey. Status values: done, partly done, to do. Numbers kept from the first proposal where the journey is the same.

### PJ-1 Connect a journal to a pod

Status: built 2026-11-20 by tests (`src/connect.test.tsx`, the rename's numbering in `pod.rs`); tried by hand on the desktop 2026-11-20.

Built: `pod_connect` names its pod (an id from `pods.json`, or an address with a code, pairing first), makes the journal on it with the journal's id or finds it there, and connects; a journal without an id is given one. `pods::newest`, `paired_pod`, `pod_paired`, `pod_join`, `pod_put_journal`, `pod_create_journal` and the old `pod_connect` (a token typed) are gone; `pod_journals`, `pod_restore` and `pod_open_journal` take their pod; `pod_pairing_code` is the open journal's pod's. Settings' Journal section has the line "On  this computer only  Connect to a pod…": the pods this device knows, one Connect each, then "Another pod…" for an address and a code. The first start's "Connect to my pod" and New journal's "Get a journal from a pod…" are one component (`GetJournal` in `Pairing.tsx`): pick a known pod or pair, then a journal; an empty pod offers only Restore from a GitHub repo, no journal made on the pod (decision 5). The private pod is a known pod like any other once its code or password has paired this device; it no longer becomes "the one new journals go to" (PP-C1's choice, replaced).

**Chosen while building; say if any should change:**

- **A name the pod has**: ` 2`, ` 3`… after the journal's name, written in `.todayd.json` (so it syncs to my other devices), up to 20 tries.
- **Connect on a journal already on another pod is refused** ("disconnect it first"); on its own pod (its access removed) it pairs again and the syncs go on with their state, without a merge from nothing.
- **No Pod section, and one row shape** (the developer's screenshots of 11:27 and 11:47, and "why do we need a separate POD section", "the pod and github status are crowded"): Name, Pod, Password (a private pod only), GitHub (on a pod, desktop only), each a label, a short value and small quiet links; problems, codes and forms under their row (`areas/journals.md`). "On" became "Pod"; Add a device… and Disconnect… are links, not buttons. Pressing "synced 11:27" syncs now. The paragraph on how sync works and the last sync's counts are gone.
- **A pod's name**: a private pod's own name (`test`), any other its host (`home.tail.ts.net`); the name is cut before the state is; "private" is in the tooltip, with the address and this device's name there.
- **The Journal heading is the menu of journals** (the developer, 2026-11-20: "can we just one dropbox under JOURNAL that switches them"): the switcher's own component, with New journal, Get a journal from a pod… and Import a folder… under a line; picking a journal keeps settings open on it. The list of journals in settings is gone.
- **Add a device… on a private pod shows its QR code** (the pod's file and the password); "Code for a device…" by the password is gone. On another pod, a pairing code.
- Pair again, for a pod that removed this device, is "Enter a code…" and goes through Connect.

The journey: on a local journal's line I press Connect to a pod…, give the pod (a pod this device knows, or an address with a code, or a private pod's scanned code), and the journal is on it: uploaded if the pod hasn't it, merged if it has.

Done when:

- One action replaces pairing, Put on the pod, Reconnect and joining; it never asks me to choose between them.
- Nothing in the app picks a pod I didn't name: `pods::newest` is gone.
- The journal's line names its pod and when it last synced.
- A name the pod has for another journal: this one is renamed and both kept (decision 4).

### PJ-2 Disconnect a journal

Status: built 2026-11-20 by tests, with PJ-1 (Disconnect and Add a device… on the journal's line; Forget this pod gone, `pods::forget` with it); tried by hand on the desktop 2026-11-20.

The journey: on a connected journal's line I press Disconnect; this device stops syncing it and keeps it as a local journal. The pod's copy and my other devices are as they were.

Done when:

- The line reads "this computer only" with Connect to a pod… again, and Connect to the same pod needs no code (decision 1).
- No other action about pods is left in settings: Forget this pod is gone.

### PJ-3 My journals on this device

Status: built 2026-11-20 by tests (`src/journals.test.tsx`, `daylist.test.tsx`); tried by hand on the desktop 2026-11-20.

Built: settings' Journal section has no list with one journal, only "+ New journal", "Get a journal from a pod…" and (desktop) "Import a folder…" as quiet links; from the second journal on, "My journals" lists each with where it is, the same words as the switcher's and the welcome screen's (`journalWhere` in `Pairing.tsx`). The folder's path is gone from settings (the Name field's tooltip has it), and so is "Open another folder". The first start is `Start writing` (My Journal made here), "I already have a journal on a pod" (quiet), and Import a folder… (desktop, quieter). A journal got from a pod that is here already is opened, or moved (PJ-5), never copied to a second folder.

Changed the same day at the developer's word: the list in settings became the Journal heading's menu (under PJ-1).

The journey: with one journal I see no list. From the second on, one list holds this device's journals, each with where it is; I open any, make a new one (local), or get one from a pod. A journal has one folder on this device, which the app makes and finds again.

Done when:

- The switcher, settings and the welcome screen show the same list, and none with a single journal.
- Get a journal from a pod… brings a pod's journal here; one already here is opened, never copied to a second folder.
- First start: `Start writing` and "I already have a journal on a pod".

### PJ-4 Remove a journal from this device

Status: built 2026-11-20 (wording over `forget_journal`, which disconnected already); tried by hand on the desktop 2026-11-20.

"Remove from this computer…" under the journal's line, and "Remove" for a journal whose folder is gone in the switcher. The question says the pod keeps it (connected) or that its folder is its only copy (local), and that the folder stays either way.

The journey: I remove a journal I don't want here. Connected, the pod keeps it and the question says so; local, the question says this is its only copy. The folder stays either way.

Done when:

- One action, Remove from this device, replaces Forget, also for a journal whose folder is gone.

### PJ-5 Another device, and another pod

Status: built 2026-11-20 by tests, and tried on the desktop 2026-11-20; My Journal is on the private pod on this computer (`progress.md`).

Built: Add a device… gives the device's pod's code (PJ-8). The move question and `switch` were built here and went with PJ-8: a switch of pods is by hand on each device. On the phone, the private pod's code is scanned first (its quiet line under Pod), and the private pod is then the phone's pod.

The journey: Add a device… on a connected journal's line shows a code; a new device scans or types it and has the journal. When I switch pods (Disconnect, Connect on one device), each other device scans the new code and its copy moves to the new pod and merges (decision 3).

Done when:

- The code is the journal's own pod's.
- A device that wrote to the journal on the old pod before switching loses nothing: its days merge into the new pod's copy.
- My Journal is on the private pod, on the desktop and the phone (Converting, below).

### PJ-6 Bring in a folder of notes

Status: built 2026-11-20 by tests (`import_folder` in `src-tauri/src/lib.rs`); tried by hand on the desktop 2026-11-20.

Import a folder… (settings, the first start): the folder picked is given an id and its folder's name if it has none, and opened; a second folder of a journal this device has is refused ("a copy of …, which is here already at …: open that one"). The merge into a pod's journal went with PJ-1.

The journey: a folder of markdown days from before or from another app becomes a new journal of mine, which I can then connect like any other.

Done when:

- "Open a folder…" becomes Import a folder (desktop): the folder becomes a journal with an id and a name.
- Merging a folder into an existing journal is gone from the app.

### PJ-8 One pod per device

Status: built 2026-11-20 by tests (`src/connect.test.tsx`, `journals.test.tsx`, `restore.test.tsx`; `pods.rs`'s tests in the core); tried by hand on the desktop 2026-11-20.

Built: `pods.json` holds one pod (`pods::device`); `pods::add` pairs again in place, or replaces the pod and its token only while no journal of this device is on it (`on_pod` otherwise). `pods::keep_one` runs once at the start for a device that knew several: the pod most of its journals are on stays (the last paired on a tie), the journals on the others are on this device only, their files untouched. `pods_known`, `pods::remove` and `Paired` are gone; `pod_device` answers settings; `pod_pair` is Connect to a pod… and Use another pod… (and starts the journals' syncs again after pairing with the same pod); `pod_connect`, `pod_journals`, `pod_restore`, `pod_open_journal` (no `switch`, no `elsewhere`) and `pod_pairing_code` act on the device's pod; the `agent_*` commands ask it whichever journal is open. Settings: a Pod section above the journal's, then Agent and Tools (asked again when the pod changes), then Journal with its Sync row (`DevicePodRows`, `JournalSync` in `Settings.tsx`; `areas/journals.md`). The journal lines say "On the pod" with no name.

**Chosen while building; say if any should change:**

- **A phone that knew two pods** (the open point): the pod most of its journals are on is kept, by itself, at the first start of the release; the journals on the other are on the phone only, to put on the pod by hand. No question asked.
- **Get a journal from the pod… for one here on this device only** puts it on the pod and merges, with no question (the move question went with decision 3; Put on the pod merges without asking too).
- **The Agent and Tools sections come after the Journal section** (first between Pod and Journal, as the sketch had them; moved at the developer's word, 2026-11-20, as they hid the journal). They still hold two things of the journal's: Ask with (the triggers) and the journal's skills. Left there for now.
- **Use another pod… is hidden, not disabled,** while a journal is on the pod; nothing says why (the quiet rule). The core's refusal names the pod and the count, for the phone's private-pod scan and the private pod's own pairing.
- **The private pod's password line under "none"** shows as before (a phone's scan, a private pod's file with no password yet); with a non-private pod it shows only while no journal is on it, since taking another pod's code then would be refused.
- **Plain HTTP** is said on the pod's row, no longer under each journal's.

The journey: the five rows of the table above.

What changes in what is built:

- **Rust**: `pods.json` holds one pod; `pod_connect` takes no pod (the device's, or an address and a code when it has none); `pods_known` goes; a new "use another pod" refused while a journal is on the current one; `pod_open_journal` loses `switch` and `elsewhere`; `pod_journals` and `pod_restore` take no pod; Add a device… is the device's pod's code, not the journal's. The private pod: its file names the device's pod.
- **Settings**: a section for the pod (its row, Add a device…, the password; the Agent and Tools sections under it, as the pod's), then the journal's (menu, Name, Sync, GitHub, Remove). The Pod row of the journal becomes Sync, "on the pod" or "this computer only", with no pod name.
- **Goes**: the known pods in Connect, the pod choice in Get a journal from a pod…, the move question, pod names in the journal menu ("on the pod" or "this computer only").
- **Converting**: settled by hand (2026-11-20): this computer knows only the cloud pod; the private pod's files are set aside (`docs/progress.md`). The phone may still know two pods: its own to settle by hand before PJ-8 runs there, or PJ-8 keeps the pod a journal of the phone is on.

Done when:

- Settings shows the pod once, above the journal, with its agent; no journal line names a pod.
- A journal's only pod actions are Put on the pod and Keep on this computer only.
- Use another pod… is offered only with no journal on the pod.

### PJ-9 The pod's journals ticked on this device

Status: designed 2026-11-20 with the developer (after the 13:17 screenshot: "Remove from this computer" sounds like a big action), built the same afternoon at the developer's go, by tests (`src/connect.test.tsx`; `state::not_on_pod` and `pods::remove` in the core); tried by hand on the desktop 2026-11-20.

Built: `pod_tick`, `pod_untick`, `pod_local_copy`, `pod_leave` and `pod_work` (the `pod-work` event) in `pod.rs`; `pod_disconnect` gone as a command. An untick stops the live loop, closes the journal if it is the open one, syncs once more, and deletes the folder only when `state::not_on_pod` finds nothing the pod lacks (a file that doesn't sync, a hidden one, a symlink, or one changed since); otherwise it opens the journal again, starts its loop and says why, naming up to five files. Settings: the ticks under the Pod heading with "On this computer"; Use another pod… always, its form with "No pod…"; the Sync row's Make a local copy…; Remove only on a local journal; "Get a journal from the pod…" gone from the menu (the first start keeps its list, `pod_open_journal`).

**Chosen while building; say if any should change:**

- **Unticking asks nothing**: it deletes only what the pod has, and ticking brings it back. Use another pod… and No pod… ask once, as designed.
- **A folder holding anything that doesn't sync**: the untick stops with the count and three buttons, Move them out and remove (to `~/Journals/<name> (not on the pod)/`), Delete them too (asked once), Show them… (desktop); what file managers leave and the app's temp files don't count (after the developer's screenshot of 14:31, "there is no actionable message"). A pod journal's Sync row says quietly when files never sync.
- **The open journal unticked**: another journal of this device opens, settings open again on it; the welcome screen only with none left (first built as the welcome screen, which the developer took for the app starting over, 2026-11-20).
- **Use another pod…**: the address and code first, then the question, then the unticks (the open one last), then the pairing; a journal that can't leave stops it there, with the pod as it was.
- **A local copy keeps this device's tool secrets** for the journal (copied with it), and is not opened: it shows in the journal menu, and a line says so.
- **A tick while the pod can't be reached** leaves the journal ticked with an empty folder, said in red; it fills at the next sync.

**The model.** A journal is one of two kinds and stays that kind: **a pod journal**, whose source of truth is the pod and of which this device keeps a synced copy while it is ticked; or **a local journal**, in its folder on this device only. No folder changes kind in place: the half-detached state ("Keep on this computer only", a copy of a pod journal that drifts) is gone.

```
POD  home.tail.ts.net                    Add a device…  Use another pod…
  On this computer
     ☑ My Journal
     ☑ test-journal
     ☐ Work
JOURNAL  [ My Journal ▾ ]
  Name     [ My Journal ]
  Sync     on the pod · synced 13:16              Make a local copy…
  GitHub   …
```

- **Ticks under Pod**: the pod's journals, each ticked or not. Ticking brings a copy here and syncs it (what Get a journal from the pod… did; that goes). Unticking: one last sync; once the pod confirms it has everything, the folder is **deleted** (not trashed: the pod has it, and ticking again brings it back); if the pod can't be reached or something was held back, it stops and names the journal and the files. The open journal unticked: the app switches to another.
- **The journal menu** lists what this device has: the ticked journals and the local ones.
- **Make a local copy…** (a pod journal's Sync row): its files copied to a new folder in `~/Journals`, a **new id**, its name with **" - copy"** after it (first the same name; changed by the developer, 2026-11-20: three "My Journal" in the menu; to carry a journal to another pod, rename the copy back before putting it there); a local journal of its own. The pod journal is untouched (untick it if it isn't wanted here).
- **Put on the pod** (a local journal's Sync row): unchanged; with the id it has (a copy goes up as a new journal; a name the pod has takes " 2").
- **Remove from this computer…**: only for a local journal (its folder is its only copy: the question says so; the folder stays).
- **Use another pod…** is always there, and **removing the pod** is the same without a new one: each is unticking every journal of the old pod (with its last sync and its folder deleted), asked once ("My Journal and test-journal leave this computer: their folders are deleted once the pod has all of them. Your local copies stay."). The rule of PJ-8 (no switch while a journal is on the pod) becomes this.
- **Copy all to this computer…** was built and taken out the same day (the developer: two actions for one idea, confusing): a copy is made journal by journal, Make a local copy….
- **Gone**: Keep on this computer only… (`pod_disconnect` as an action), Get a journal from the pod…, the hiding of Use another pod….

**While it works** (the developer, 2026-11-20): ticking (the whole journal brought here), unticking (the last sync, then the folder deleted), Use another pod… and removing the pod (each old journal in turn) take seconds to tens of seconds. On the journal's own row under Pod: a small spinner in place of the tick and a muted line of what it is doing ("sending the last changes…", "bringing it here…"); on success the line goes and the tick shows the result; on failure the line says why in red and the tick stays as it was. Use another pod… shows its old journals going one by one under the question, then the new pod's line. Closing settings doesn't stop it; opening them again shows where it is. Spinner and words only: no count of files (it would need the sync to report as it goes).

**Asked first, the text first, counted** (the developer, 2026-11-20, after trying it: a tick or an untick is a big change underneath, My Journal took a while to come, and three years would take minutes): a tick asks with the journal's files and size from the pod (`pod_journal_size`), an untick asks too (Use another pod… and No pod… keep their one question); a tick brings the text first, the journal ready then, and the photos after while it is used (download all of them, chosen over photos fetched when viewed, which would leave the folder not the whole journal); files new to this device come six at a time, counted on the row ("bringing it here… n of N files", "photos: n of N"); a photo not here yet reads "Still coming from the pod" in the day. Built the same day (`areas/sync.md`, Files new to this device). Embeddings were never part of it: search by meaning fetches them on its own.

**Carrying journals to another pod**, by hand, three steps: Make a local copy… of each journal to take along, Use another pod…, Put on the pod on each copy. The copies are new journals on the new pod: nothing merges with a copy already there under the old id (My Journal on the private pod, from the phone since 2026-11-20 09:00, would sit beside "My Journal 2"; the phone does the same steps, or one of the two is kept). Accepted by the developer, 2026-11-20.

To settle while building: the first start's "I already have a journal on a pod" (pair, then the ticks); a phone's private pod scanned when a pod is there (the same as Use another pod…); the folder of a journal ticked again after this device had one (gone: a fresh one).

Done when:

- The pod's journals are ticked or not under Pod; unticking deletes the folder only once the pod has all of it.
- A pod journal becomes local only as a copy, with a new id; nothing is ever half detached.
- Use another pod… and removing the pod untick every journal of the old pod, asked once; local journals stay.
- Remove shows only on a local journal.



### PJ-10 Folders by kind

Status: designed with the developer and built 2026-11-20 by tests (`journals_right_in_the_journals_folder_move_into_local_or_their_pods_once` and `a_pods_folder_is_named…` in `src-tauri/src/pod.rs`); run on this computer the same day by the dev app's restart, and tried by hand: on the private pod since, My Journal is in `~/Journals/test/`.

The journey: in the file manager I see which journals are the pod's copies (they come and go with it) and which are my only copy.

```
~/Journals/
  local/            a local journal's folder: its only copy
  home/             the pod's journals: named as settings names the pod, an address cut to its first part (an IP whole), a private pod by its own name
```

- The same on the phone, in the app's own storage.
- A new journal, Start writing and Make a local copy… go in `local/`; a tick and the first start's "I already have a journal on a pod" in the pod's folder.
- **Put on the pod moves the folder** from `local/` into the pod's (the open journal closed and opened again there: `moved_to` in its answer); a folder of mine outside `~/Journals` (Import a folder…) is copied there, the original left as it is.
- An untick that empties the pod's folder takes it away too (after a switch of pods); `local/` stays.
- Converted once at the start (`arrange_folders`): each journal listed right in `~/Journals/` moves into `local/` or its pod's folder; its list entry and the last journal opened follow. Delete once the phone has run it.

Chosen with the developer: folders, not a suffix (`.local`, `@pod`): names stay plain, the kind and the pod are said once by the parent, and a copy and its original never clash. A rename of the journal leaves its folder as it is.

### PJ-7 The same on my phone

Status: built with PJ-1 to PJ-6, by the screens the phone shares ("this phone" in their words; no Import a folder, no export); needs a release on the Fold, and a try.

The journey: on my phone, journals look as on the desktop, with "this phone" in their words. A private pod is had by scanning its code from the desktop.

Done when:

- The phone's settings show the model above, and nothing desktop only (folders, Import a folder).

## Converting what is there

Once, with no code kept for older states. No pod has to be forgotten. Found 2026-11-20 on this computer: every journal has an id and nothing is keyed by path, so the conversions from before the journals epic (`pods::adopt`, `path_token_key`, the address in a journal's sync state) are deleted. A path key isn't only an old conversion, as this epic first said: a journal got from a pod is keyed by its folder's path until its first sync brings its id (`state::settle`), so `key`, `path_key` and `settle` stay. My Journal is on the cloud pod (the desktop) and the private pod (the phone, since 2026-11-20 09:00): on the desktop, Disconnect from the cloud pod and Connect to the private pod, which merges with the phone's copy there; the cloud pod's copy is deleted by hand once the merge is trusted. Journals without an id are given one (rule 2). Folders made as second copies ("Name 2") are left or tidied (Q2).

## Open questions

1. ~~The decisions~~: confirmed 2026-11-20.
2. ~~Existing extra copies~~: left on disk, never listed (the developer, 2026-11-20; none on this computer).
3. ~~The test journal and Private Trial~~: one pod per device; the developer moves them by hand.
4. **Words.** "Pod", "Connect", "this computer only": the right words for someone who isn't the developer?
