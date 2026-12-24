# Epic: My journals, here and on my pods

Status: done 2026-10-26, for one pod (created 2026-10-24 with the developer, after SYNC-3; its questions settled 2026-10-25, see Decisions; the design agreed the same day, see Design). JRN-4 was not built: it went to the backlog in `use-cases.md` when the epic closed, the developer not sure it is worth it.

## Goal

The app knows what each of my journals is: a folder on this device only, or a copy of a journal kept on one of my pods, the source of truth my devices share. I can have several journals, on one pod or on different ones, see which is which, and switch between them in the app. A new device starts by connecting to a journal I already have.

This is the model of three things and how they relate: the **local journal folder** on a device, the **remote journal** a pod hosts, and the **app installation** that holds the connections (and the tokens) between them.

A journal holds days and, later, notes (2026-10-25, with the developer; see `decisions.md`): days are `YYYY-MM-DD.md` at its root as now, notes are topical pages under a notes folder, and research notes and tasks are kinds of note. A notebook of notes only is a journal whose days are empty, not a second kind of container. Notes are built in their own epics; this epic only keeps the journal's identity, and the check for a folder with "nothing in common", from assuming day files only.

Use cases covered (`use-cases.md`, "Next"): Start a new device from my journal. It replaces SYNC-3's interim model, where any folder could be joined to the pod's one journal and the link was kept by the folder's path (`pod-sync.md`, SYNC-3, "Known gap").

## Out of scope

- Several people on one pod, and sharing a journal with someone else.
- Moving a journal from one pod to another (could follow from JRN-4; not planned).
- Storage plugins (Dropbox, Google Drive, S3), as in the pod-sync epic.

## Stories

One story per user journey. Status values: done, partly done, to do.

### JRN-1 A journal folder is a copy of my remote journal

Status: done (build steps 1 to 3 and 5, tried 2026-10-26)

The journey: a folder I connect becomes a copy of one journal on my pod, and stays that journal's copy. The first time I open Todayd on a new device, it asks whether to connect to my journal on a pod or to start a journal here; connecting makes a folder that follows it. When a pod has no journal yet, connecting my folder makes it the pod's journal.

Done when:

- A remote journal has an identity of its own (a name and an id), and a connected folder knows which remote journal it is a copy of. (Done.)
- Connecting a folder whose content has nothing in common with the remote journal asks first, rather than merging them quietly. (Built: a folder with files and no id is asked first; not yet clicked through.)
- Moving or renaming the folder keeps its connection. (Done: the sync state is keyed by the journal's id.)
- First start offers: connect to a journal on my pod, or start a journal here. Without a reachable pod I can still start here. (Done, tried 2026-10-26.)

### JRN-2 Several journals on my pod

Status: done on the desktop for one pod (build steps 1 and 4, tried 2026-10-26)

The journey: my pod keeps more than one journal (say, personal and work). In the app I see the journals my pod has, open one, and switch between them.

Done when:

- A pod hosts several journals, each with its own files, versions and history.
- The app lists the pod's journals, and I can open any of them on this device (a folder is made for it) and switch between them.
- I can make a new journal on the pod from the app.

### JRN-3 Local and pod journals side by side

Status: done on the desktop (build steps 4 and 5, tried 2026-10-26)

The journey: some of my journals live on this device only, others are copies of journals on a pod. The app shows them together, and for each one whether it is local only or which pod it follows.

Done when:

- One list of my journals in the app, each marked local only or with its pod (and whether it is in step).
- A local-only journal works as today, with no pod at all, and can be connected later (JRN-1).

### JRN-4 Journals on different pods

Status: not built; moved to the backlog when the epic closed (2026-10-26)

The journey: my journals can be on different pods (my home server, a server at work). The app connects to each pod with its own token, and I switch between journals whatever pod they are on.

Done when:

- The app holds several pods (address, token, device name for each) and the journals on each.
- Switching between journals on different pods works like any other switch.

## Decisions

Settled with the developer on 2026-10-25, before the design:

- **Scope.** JRN-1 to JRN-3 now, before the Android epic; JRN-4 once there is a second pod.
- **Pairing.** A new device pairs with a short code (pod-sync Q4), entered with the pod's address on the first-start screen, and gets its own token. A QR code comes with the phone.
- **Identity.** A journal's id and name live in its `.todayd.json`, which syncs, so a moved or copied folder is the same journal; the pod records them too. The id is made where the journal is born: the device for a journal started here, the pod for one created there.
- **Name.** One name per journal, shared by every device; renaming it anywhere renames it everywhere. The folder's name on disk doesn't matter.
- **Connecting a folder.** If the folder and the pod journal both have ids and they differ, connecting is refused: they are different journals. A folder with files and no id shows how many files each side has and offers Join (merged as today) or Cancel. Uploading it as a separate journal was not taken.
- **Existing connections migrate quietly.** The pod gives `main` an id and a name, and each device moves its sync state, merge bases and token from the path-keyed names to the journal's id the first time it opens the folder; nobody reconnects.
- **Tokens.** One per device per pod, reaching every journal on that pod, as now. Sharing is out of scope.
- **Creating journals on a pod** from the app (any paired device), as well as from the pod's command line.
- **Removing.** In the app: disconnect a journal on this device, and forget it here (asking whether to keep the local copy). Deleting a journal on the pod stays on the pod's command line.
- **Background sync.** On the desktop every connected journal keeps syncing, open or not, so switching opens a journal in step and the list can show each one's state. The phone's policy belongs to the Android epic.
- **The UI stays out of the way.** Most people have one journal and rarely switch. With one journal nothing about journals shows in the main view (adding one is in settings). With several, the open journal's name sits in small muted text at the top of the day sidebar, and clicking it opens a short menu of the others, marked local only or with their pod. First start is a screen with two choices: connect to my pod, or start a journal here. Pods are managed in settings. Built plain first and shown to the developer before refining.

## Design

Agreed with the developer on 2026-10-25. The four choices it needed (pod layout, where pairing codes come from, where the app makes folders, when a folder gets an id) are marked "chosen".

### Identity

- `.todayd.json` holds `id` (`j_` and 16 random hex characters) and `name`. Only a journal that is born has an id: one started on a device ("Start a journal here", "New journal") or created on the pod. A folder opened with "Open folder" has none until it is connected or put on a pod (chosen: it can then still Join a pod journal; a local-only folder without an id that is moved drops out of the list until it is opened again).
- The pod refuses an upload of `.todayd.json` whose id differs from its copy's. Renaming is an edit of `name`, which syncs; the pod reads names from its copy, so there is no second record to drift.

### The pod

- One folder per journal (chosen): `TODAYD_JOURNAL` becomes the parent, with a subfolder per journal named from its name at creation (renaming the journal doesn't rename it). The data folder has a registry, `journals.json` (id, folder), and each journal's index, history and secrets under `journals/<id>/`.
- Migration on the first start of the new pod: a parent that holds a journal at its root (day files or `.todayd.json`) has them moved into a subfolder, a rename inside the volume; `journals/main/` moves to `journals/<id>/`. The journal gets an id and the name "Journal", written into its `.todayd.json`, so devices get them by an ordinary sync.
- Routes name a journal by its id: `/api/v1/journals/{id}/…`, since a name changes and need not be unique. `main` stays as an alias for the migrated journal, so an app not yet updated keeps syncing.
- New routes: `GET /api/v1/journals` (id, name, rev for each) and `POST /api/v1/journals` (`{ name }`, or `{ id, name }` for a journal born on a device). New commands: `todayd-pod journal add <name>`, `journal list`, `journal remove <id>` (deleting stays on the command line).

### Pairing

- Codes come from `todayd-pod pair` and from "Pair another device" in a paired app's settings (`POST /api/v1/pairing-codes`, with a token) (chosen); the phone's QR code will come from the second.
- A code is 8 characters from an alphabet without look-alikes (`K7QM-4TXP`), valid for 10 minutes, used once, kept hashed in the data folder. After 5 wrong codes in a minute the pod refuses pairing for a minute.
- The device sends `POST /api/v1/pair` (`{ code, device }`, no token) and gets its token. The device name defaults to the computer's hostname and can be edited; a taken name gets a number. `token add` stays for scripts.

### The app

- A registry in the config folder: `journals.json` (each journal's id, or none, its folder and its pod) and `pods.json` (each pod's address and this device's name there; one pod until JRN-4, but kept as a list). The token is kept per pod (`pod.token.<pod-id>`), as decided (one per device per pod).
- Sync state, bases and backups are keyed by the journal's id (by the folder's path for a journal without one, as now). The first sync that brings a journal's id moves the path-keyed files and the token, quietly.
- A folder opened again is matched to its entry by its id, which follows it when moved. An entry whose folder is gone shows "Folder not found" with Locate.
- A folder the app makes, for a journal started here or one from the pod, goes in `~/Journals/<name>` (chosen), with Change… to pick another place. Existing folders (`~/My Journal`) stay where they are.
- Plugin secrets on the device become per journal, as on the pod: with several journals syncing in the background, per-computer secrets would be overwritten by each journal's sync in turn.

### Connecting a folder (JRN-1)

Settings lists the pod's journals and "New journal on the pod from this folder". Picking a pod journal:

| The folder | Result |
|---|---|
| has the same id | connected |
| has another id | refused: they are different journals |
| has no id and no files | becomes a copy of it |
| has no id and files | the number of files on each side, then Join (merged as now) or Cancel |

"New journal on the pod" keeps the folder's id (or gives it one) and uploads it. A pod with no journal offers only that.

Changed on 2026-10-26, after the developer tried it (Connect on another journal, from a journal made here, only led to the refusal, and Connect beside Open read as two ways to switch): settings' Pod section no longer lists the pod's journals. A journal not connected gets one main button: **Reconnect** when the pod has its id (after a Disconnect), else **Put on the pod**. Only a plain folder (no id) shows a small "Merge into a journal on the pod…" link, which opens the list and the question above (now "Merge" or Cancel). The pod's other journals are opened from "New journal".

### First start

A screen with two choices. "Connect to my pod": the pod's address and a pairing code, then the pod's journals to pick from (or "New journal" when it has none); a folder is made for the one picked. "Start a journal here": a new journal with an id in `~/Journals/My Journal`. With no pod reachable the second still works.

### Several journals (JRN-2, JRN-3)

- Every connected journal has its own live loop and sync lock; `pod-synced` and `pod-link` carry the journal's id, and the page acts on the open journal's.
- The switcher, as decided: with several journals, the open journal's name in small muted text at the top of the day sidebar, opening a short menu of the others, each marked local only or with its pod and whether it is in step. "New journal" (here or on the pod), Disconnect and Forget are in settings.

### A removed token

A `401` stops the syncs to that pod. The switcher and settings say "This computer's access to <pod> was removed", with "Pair again" (a new code). Local files are not touched.

Built 2026-10-26: a sync the pod refused is marked in its summary (`Summary::refused`, kept in the sync state), and the app stops that journal's live loop. Each journal stops on its own first refusal; at the next start or journal open each tries once more, so a token added back on the pod's command line mends it without pairing. Settings shows the message and "Pair again" (the pairing form with the address filled in), which pairs, updates the pod's token here and starts the syncs again (`pod_start`); the switcher says "access removed".

### Build order

1. The pod: registry, layout and migration, routes by id with the `main` alias, list and create, the id guard, pairing. **Built 2026-10-25** (`pod/src/journals.rs`, `pairing.rs`, `server.rs`; the client's `for_journal`, `journals`, `create_journal`, `pair`, `pairing_code`; identity in core `settings.rs`), covered by tests; the app still syncs through `main`. Run in Docker here the same day: the test pod's journal moved into `Journal/` with id and name, its revs and history kept, and both desktops synced through `main`, taking in the new `.todayd.json` without a backup.
2. The app's registry, state keyed by id and its migration, the token per pod. **Built 2026-10-26** (core `sync/state.rs`, `sync/pods.rs`, `registry.rs`; `link` in the app's `pod.rs`) and run on both desktops here: each moved its state, bases and backups to the journal's id and its token to `pods.json`, and syncs by the id route. A race found on the first run (two commands adopting the old connection at once) is fixed with a lock.
3. Connecting a folder and the first start (JRN-1 done). **Built 2026-10-26** (the `pod_pair`, `pod_journals`, `pod_join`, `pod_put_journal`, `pod_create_journal`, `pod_open_journal`, `pod_pairing_code` commands in `pod.rs`; `src/Pairing.tsx`; the welcome screen in `App.tsx`; the Pod section in `Settings.tsx`), tests pass. The developer tried the first start on 2026-10-26 with `pod/desktop-new.sh`, opening "Journal" and making a new journal; the settings flows are not yet clicked through. After the first try, the pick screen became one question ("Which journal do you want on this computer?") and the list, with a new journal behind a small "New journal on the pod…" link: the list beside a prefilled "My Journal" form read as two equal choices. Also added on that day: a Name field in settings, and the day list shows the journal's name. Choices made while building: a `tdp_` token works in the code field (for tokens made with `token add`); Disconnect keeps this computer paired with the pod; a joined folder gets the id from the pod's `.todayd.json` at its first sync (its own settings file goes to a backup, as the Join question says), while "Put on the pod" first replaces the pod's new settings file with the folder's so nothing is backed up; "Open a folder…" stays on the welcome screen as a small link.
4. Background sync of every connected journal, per-journal secrets, the switcher, new journals on the pod (JRN-2, JRN-3). **Built and tried 2026-10-26** (the developer, with both desktops; changes from the try below). Each connected journal this computer has opened gets its own live loop and sync lock when a journal opens (`pod_start`); only the open journal's events reach the page. The plugins' secrets moved to `journals/<key>/secrets.json` in the config folder, copied from the computer's `secrets.json` into every listed journal at the first start (`registry::move_plugin_secrets`), so a new journal starts without them. The switcher is the name at the top of the day list, a button with a menu only when this computer knows several journals (`known_journals`, `open_known_journal`; a folder not found shows "Folder not found", disabled; Locate is left). Settings' Journal section has "New journal": a name, then "Make on the pod" or "Here only" (just "Make" when not paired), and under it the pod's journals with Open. Choices made while building: a pod journal this computer already has opens in its folder rather than in a new one; the menu's "in step" means the live updates are connected and the last sync had no error.
   Changed after the try (2026-10-26): the Pod section's Connect list gave way to Reconnect or Put on the pod (and a Merge link for a plain folder; see "Connecting a folder"); a pod journal opened again opens its folder here (found by each folder's own id: a folder is listed before its first sync brings the id) and a second folder of a journal doesn't sync (`state::belongs`); the time a journal last reached its pod (`State::reached`) shows in settings and the switcher; journal names are unique on a pod (`areas/pod.md`).
5. Disconnect, Forget, a removed token. Forget first. **Forget built 2026-10-26** (`registry::forget`, `forget_journal` in `pod.rs`, a link in settings' Journal section and Forget on a "Folder not found" entry in the switcher; see `areas/sync.md`), tests pass, tried by the developer the same evening ("seems to work"). The developer's choices: the folder is always kept (the question says to use the file manager to delete it), and forgetting the open journal goes to the welcome screen, which lists the journals still known to pick one (the two first-start choices when there are none; changed after the try). Also after the try: opening a pod journal uses a forgotten folder of it in `~/Journals/` instead of making "Name 2". A removed token built the same day (see "A removed token"), tests pass, not yet tried. Agreed with the developer on 2026-10-26 and built the same day: "Forget this pod" in settings (its journals' connections go, their files kept, local only; `pods::forget`, `pod_forget`), and the newest paired pod being the one used (`pods::newest`; pairing again with a pod makes it the newest), so a pod that is gone for good can be replaced (pair the new one, Put on the pod from one device, Reconnect on the others). Each connected journal keeps syncing with its own pod. Step 5 tried by the developer on 2026-10-26 (a removed token and Pair again, Forget this pod, pairing again, Reconnect).
