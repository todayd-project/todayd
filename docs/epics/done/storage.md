# Epic: Keep my journal in the storage I choose

Status: done (2026-10-29), from the use case of the same name (2026-10-28). The first real storage is a private GitHub repo, chosen with the developer the same day. STOR-1 is built, STOR-2 and STOR-3 are done (2026-10-28), STOR-4 is built (2026-10-29); its try by hand, and STOR-1's in Docker with a mounted folder, are set aside at the developer's wish (beyond the MVP while hosted pods keep a persistent disk, so a restore is a disaster path only); how it works is in `areas/storage.md`. Q1, Q6 and Q8 were built as proposed (to confirm); Q2, Q4 and Q7 are settled; Q3 is open.

## Goal

My pod is where my journal is served and edited, but the pod's copy isn't meant to last: a hosted pod's host is disposable (`areas/pod.md`, "Hosted pods"), and even the laptop's Docker volume is one disk. My journal's plain files are kept in a storage I pick, and the pod keeps the two in step once I have stopped writing for a while (30 minutes by default). A pod that is replaced or rebuilt picks my journal up from there. I can read my notes in that storage without todayd.

This epic builds the storage interface and one real backend: **a private GitHub repo**, written to by the pod with a deploy key. Each storage sync is a commit, so I also get the full history of every day on GitHub. Storage that isn't git (Google Drive, S3, Dropbox) comes later through the same interface; a plain folder backend, built first, keeps the interface honest about that.

Use case: `use-cases.md`, Backlog, "Keep my journal in the storage I choose". Earlier decisions this builds on (`decisions.md`): storage and sync are separate concerns; the storage holds plain `.md` files people can read (a git *host* qualifies, see Decisions); storage backends live in the pod only, not in each app.

At the end of the epic:

1. One storage interface in the pod, with two backends: a folder, and a git repo on GitHub (images through Git LFS).
2. A journal on the pod can be connected to one storage; the pod writes it there and takes in changes made there, merging a day changed on both sides as it does for devices.
3. I connect my journal to a GitHub repo from the app's settings, and every device shows when it was last saved there.
4. A new pod, given the repo, starts with the journal that is in it.

## Out of scope

- Google Drive, S3 and S3-compatible services, Dropbox, OneDrive, WebDAV: each a backend of the same interface, when wanted (backlog; how each would map is in the Design, to check the interface against).
- A device syncing with storage without a pod (rejected in `decisions.md`).
- Encrypting the files in storage: plain files I can read are the point.
- Backing up the pod's data folder (device tokens, the history, the plugins' secrets). See Q4.
- More than one storage per journal; moving a journal from one storage to another (disconnect and connect again).
- Forgetting old history in the repo (squashing commits older than some months): the backlog (Decisions, "The repo's history is permanent").
- Making pasted images smaller (they are saved as full-size PNG today, `progress.md`, Known gaps): wanted with any storage, its own use case. Git LFS makes it less urgent here.

## Design (proposed)

### The pod is a client of the storage

The pod already keeps devices in step with three questions per file: did it change here, did it change there, and what was the base (`areas/sync.md`). Towards storage, **the pod plays the device's part**: its journal folder is "here", the storage is "there", and per file it remembers the storage's version it last synced, with the content's hash. The same planning applies, with three differences:

- **Storage can't merge.** When a day changed on both sides, the pod reads the storage's copy, merges three-way on its side (`core/src/merge.rs`), writes the merged day into its journal (devices hear of it as usual) and writes it to the storage. Lines both changed become a conflict in `.todayd/conflicts/`, as for devices.
- **A storage version is opaque.** A git blob id, an S3 ETag, a Dropbox `rev`. `sync::plan` compares the pod's `u64` revs today; it becomes generic over the remote's version (a small refactor of `plan.rs`, its tests kept), so devices and storage share one table of cases.
- **The pod keeps a copy of each markdown file's base** for the storage, as devices do (SYNC-7), in `journals/<id>/storage/bases/`. A git repo could give old versions itself, but most storage can't; keeping bases in one place for every backend is simpler than asking each.

The storage is a third writer: edited by another clone of the repo, GitHub's web editor, or later another app on Drive. Its changes come into the pod's journal like a hand edit on the volume, get a new rev and reach the devices.

### The interface

A trait in `pod/src/storage/` (the engine in `mod.rs`, one module per backend). It works on a whole sync at a time, not file by file, because a git backend must turn one sync into one commit, and other backends lose nothing by it:

```rust
#[async_trait]
pub trait Storage: Send + Sync {
    /// The storage as it is now: each file's version (and hash, when the
    /// storage gives one), plus a token for the whole state (a commit id;
    /// None for storage without one).
    async fn snapshot(&self) -> Result<Snapshot>;
    /// A file's bytes at a version from the snapshot.
    async fn read(&self, path: &str, version: &Version) -> Result<Bytes>;
    /// Puts and deletes, each with the version it expects to replace
    /// (None: must not exist), and a short message. Git: one commit, pushed
    /// only if the branch is still at the snapshot's token. Others: each
    /// file written if it is still at its expected version. Returns the new
    /// versions, and the paths refused because the storage moved on; the
    /// engine takes a new snapshot and plans those again.
    async fn write(&self, batch: Batch) -> Result<Written>;
    fn caps(&self) -> Caps; // whole-batch writes, keeps history, has a change token
}
```

Paths are journal paths (`sync::paths`: days, `.todayd.json`, `.todayd/`, `attachments/`), relative to the journal's root in the storage. Credentials and settings are each backend's own (`storage.json` per journal, below); the engine sees only the trait.

How each backend fills it:

| Backend | Version | `snapshot` | `write` | In this epic |
|---|---|---|---|---|
| Folder | sha256 of the content | walk the folder | each file checked, then written atomically | yes (STOR-1) |
| Git (GitHub) | blob id; for LFS files, the content's sha256 from the pointer | fetch if the remote moved (`ls-remote`), list the branch's tree | one commit on the snapshot's commit, pushed without force | yes (STOR-2) |
| S3 | ETag | `ListObjectsV2` under a prefix | `PUT` with `If-Match` / `If-None-Match` per file | no |
| Google Drive | file id + `md5Checksum` | `files.list`, or `changes.list` from a page token | check just before each upload (no conditional upload) | no |
| Dropbox | `rev` | `list_folder`, `list_folder/continue` from a cursor | upload with `mode: update(rev)` | no |

### The git backend

- **A bare clone in the pod's data**, `journals/<id>/storage/repo.git`, never in the journal's folder (a `.git` there would sync to devices and trip the paths rule). Commits are made without a working tree: a temporary index from the last snapshot's tree, the batch's blobs added, a tree written, a commit made on the snapshot's commit, then a push. A push refused as non-fast-forward means someone else pushed: the engine takes a new snapshot, plans again (merging what both changed) and commits on top. Never a force push.
- **One branch**, `main` by default (settable). A force push made elsewhere needs no special case: the snapshot is compared by file versions, not commit ancestry.
- **Commits**: one per storage sync, never one per file. The message lists the changed files and the devices that changed them ("2026-10-28.md (desktop-2)"); author and committer are `todayd pod <pod@todayd.invalid>`.
- **Images through Git LFS.** The pod adds a `.gitattributes` tracking `attachments/**` with LFS (if the repo doesn't already have one), so the history holds small pointers and the images count against GitHub's LFS quota (10 GiB of storage and 10 GiB of downloads a month on Free) instead of the repo's size (under 1 GB recommended). The pod already names content by sha256, which is LFS's object id. Uploads over 64 MB never reach the pod, which stays under LFS's and GitHub's file limits (100 MB in git, more in LFS).
- **The deploy key.** Connecting makes an ed25519 key pair on the pod, the private half kept in `journals/<id>/storage/` (owner-only, never synced or shown); the app shows the public half to paste into the repo's Settings, Deploy keys, with "Allow write access". A key opens one repo only and doesn't expire. GitHub's SSH host keys are pinned in the image, not learned on first use.
- **Private only.** On connect, and before each push, the pod tries to read the repo without its key (over HTTPS); if that works, the repo is public, and the pod refuses to push and says so.
- **Any git host, GitHub tested.** Plain git over SSH; the public check and LFS's details are written for GitHub. GitLab, Codeberg or a server of one's own are likely to work, untested.

GitHub's limits that matter (checked 2026-10-28, the same on Free): files over 50 MiB warned, over 100 MiB refused (LFS aside); a repo under 1 GB recommended, 5 GB strongly; 6 pushes a minute per repo; 3,000 entries per directory (Q3).

### When it syncs

- **Out to the storage once the journal has been quiet for 30 minutes** after a change (settable per journal: `quiet` in `storage.json`, `--quiet` on `storage connect`), and at least every 2 hours while it keeps changing, so a day of steady writing still gets saved (`max_wait`, `--max-wait`). Nothing changed, no sync and no commit. Also at pod start, and before the pod stops on SIGTERM (bounded by a few seconds, within Docker's stop timeout and the hosted pod's clean stop). So at most 2 hours of writing exist on the pod alone, and a day makes a handful of commits: roughly one per sitting.
- **In from the storage**: a check every 5 minutes (`ls-remote` for git: one small request; the folder is walked), and a full sync when it moved.
- One storage sync at a time per journal, under the store's lock like any change. A failure retries with backoff and never blocks devices; the pod keeps working, and settings say since when the storage is behind.
- The same guards as devices: an empty journal (on the pod or in the storage) deletes nothing on the other side; a file changed meanwhile waits for the next sync; files outside the journal's paths (a `README.md` in a subfolder, `.github/`) are left alone in the storage, and the repo's own `.gitattributes` too.

### Settings and status

- Per journal on the pod, `journals/<id>/storage/storage.json`: the backend and its settings (for git: the remote URL and branch), the sync state (each file's storage version and hash, the last snapshot's token), and when it last synced or failed and why. The deploy key beside it.
- `todayd-pod storage connect <journal> git <url>` (prints the public key), `storage check <journal>` (can it read and push), `storage status <journal>`, `storage disconnect <journal>` (the repo stays, the key is deleted), `storage restore git <url>` (STOR-4).
- The API, for devices: `GET`, `PUT` and `DELETE` on `…/journals/{id}/storage`, and `POST …/storage/check`. A device sends the repo's address; the pod answers with the public key and the status. No credential ever passes through a device.
- In the app, the journal's Pod section: a small "Keep it in a GitHub repo…" link when not connected; once connected, one quiet line, "Kept in github.com/me/journal · saved 10:32", with a short reason when it fails ("GitHub refused the key: check the deploy key has write access").

## Stories

One story per journey. Status values: done, partly done, to do.

### STOR-1 Keep my journal in a folder

Status: built (2026-10-28), by tests and a run of the pod's command line; not yet tried in Docker with a mounted folder. Differences from the design above: the interface is synchronous, the connection and the state are two files, and there is no `caps()` (`areas/storage.md`, Decisions). Left for STOR-2: the device that made each change, for the commit message (the pod's store doesn't record it yet).

The journey: on the pod's command line, I connect a journal to a folder (`todayd-pod storage connect <journal> folder <path>`). The pod copies the journal there. I edit a day in that folder with another editor, and within a few minutes the change is in the app; a day changed on both sides is merged. This is where the engine and the interface are built and tested with no account, and where the interface is shown to fit storage that isn't git.

Done when:

- `Storage`, the engine and the folder backend are in `pod/src/storage/`; `sync::plan` is generic over the remote's version, the device's tests unchanged, with new cases for storage (changed there, changed on both sides and merged, deleted there, an emptied storage, a write refused because the storage moved on).
- A connected journal is copied to the folder; changes go both ways on the schedule above, and before the pod stops on SIGTERM.
- A day changed both on the pod and in the folder is merged; lines both changed become a conflict.
- An unreachable or emptied folder deletes nothing and shows in `storage status` and the pod's log; devices keep syncing.
- `storage status` and `storage disconnect` (the files stay).
- Tests: the plan's cases as unit tests; in `pod/tests/`, a pod with a folder storage, edits on both sides, and a device syncing through it.

### STOR-2 Keep my journal in a private GitHub repo

Status: done (2026-10-28). Tested against repos on disk (LFS included) and against GitHub with the live test (`live_github_repo` in `pod/tests/storage.rs`). GitHub first refused LFS for the account's $0 budget: images LFS refuses now wait with that reason while the days go in, and the developer gave the account a budget. Then the developer connected "My Journal" from the pod in Docker to a private repo of their own (first commit 23:08, 20 files). `storage check` was added to the command line. How it works and how to connect: `areas/storage.md`. Found on the way, for STOR-3: right after `connect`, before the key is added, status reads "Failing since…"; a fresh connection should say it is waiting for the key.

The journey: I make a private repo on GitHub. On the pod's command line I connect my journal to it; the pod prints a key, which I add to the repo as a deploy key with write access. Within minutes the repo has my days as `.md` files and my images through LFS, which GitHub shows like any other file. When I write in the app, a commit follows half an hour after I stop. I edit a day on github.com (or push from a clone on my laptop), and the change shows in the app.

Done when:

- The git backend as designed above, with the git implementation chosen (Q2), on the test journal: days, templates, `.todayd.json` and attachments in the repo, attachments as LFS objects (the repo's size stays small; GitHub's web view shows the images).
- One commit per storage sync, with the files and devices in its message; none when nothing changed.
- A push refused because the repo moved on is merged and pushed again; a force push made elsewhere loses nothing on either side.
- A public repo is refused, at connect and if it becomes public later.
- A wrong or read-only deploy key, or GitHub unreachable, shows in `storage status` with a plain reason, and the pod keeps working.
- Tests: against a bare repo on disk, with a second clone pushing (no network); one live test (`--ignored`, like the market source) against a private repo on GitHub, LFS included.
- How to connect a journal to GitHub is in `areas/pod.md` (or a storage area file: Q8).

### STOR-3 Connect my journal to GitHub from the app

Status: done (2026-10-28): tried again by the developer with a fresh repo after the fixes below, and it worked. Built and checked by tests (the API in `pod/tests/storage.rs`, the settings' states in `src/storage.test.tsx`); tried by the developer the same day: connecting worked; Check waited for the whole first save with nothing shown, so a check now only checks, the save follows in the background, and settings show it running; "Stop…" became "Disconnect…". The status line is asked for when settings open and after each sync with the pod (`pod-synced`), not pushed over the WebSocket. A fresh connection shows the key and Check, not a failure, until its first sync reaches the repo (the CLI's `storage status` too). The pod takes the repo's address as people write it (`me/journal`, `github.com/me/journal`, an https or SSH address).

The journey: in settings, under my journal's Pod section, I pick "Keep it in a GitHub repo…", type the repo's address, and the app shows a key with a Copy button and a link to the repo's deploy key page. I add it there and press Check. From then on settings say where my journal is kept and when it was last saved, on every device.

Done when:

- The pod's storage API (`GET`, `PUT`, `DELETE …/storage`, `POST …/storage/check`) and the app's form and status line, as designed above.
- Check says what is wrong in plain words (no access, read-only key, public repo, no such repo or branch).
- The status line is the same on every device and updates after each storage sync (the pod's WebSocket already says when the journal changed; the status rides on it or is asked for on settings' open).
- Disconnect, with a question saying the repo stays and the key should be removed from GitHub too.
- Tests: the form's states in Vitest; the API in `pod/tests/`.

### STOR-4 Start a new pod from my repo

Status: built (2026-10-29), checked by tests (`storage::restore`'s own; the whole journey through the API in `pod/tests/storage.rs`, with a repo on disk; the app's form in `src/restore.test.tsx`). Not tried by hand: set aside at the developer's wish (2026-10-29), beyond the MVP while hosted pods keep their data on a persistent disk. Differences from the plan: the device keeps no merge base from the old pod (below), and the restore is offered in settings' Pod section too, for a computer that still has the journal.

The journey: my pod is gone (a new hosted pod, a wiped Docker volume). On the new pod I restore from my repo, and the pod makes the journal from it: its id and name from `.todayd.json`, its days, templates and attachments. My devices pair with the new pod and connect to the journal, and what they wrote since the last push merges in.

Done when:

- `todayd-pod storage restore git <url>` makes the journal from the repo, with the same id, and connects it (a new deploy key to add: Q7). From a device: when pairing with a pod that has no journals, "Restore from a GitHub repo…" beside making one (STOR-3's form).
- A device that synced with the old pod syncs with the new one without backing up every file: files the same on both sides are recorded as synced; a day changed on the device since is merged with the device's own base (SYNC-7's `base_missing` path, which already covers a pod with no history). *As built:* merged from an empty day instead (a device connects with a fresh sync state, as for any first connection). The device's base is the old pod's copy, newer than the repo's, so a three-way merge from it would take the repo's older day for the newer one and drop what was written after the last save. From an empty day, entries the same on both sides are kept once and both sides' others kept; an entry edited after the last save shows twice, before and after (`areas/storage.md`, Decisions). Settings and images that differ take the pod's copy, the device's backed up, as before.
- The pod's history starts from the restored files; tokens and pairings are new (Q4).
- Restoring or connecting a repo that holds a different journal's id onto an existing journal is refused, as the pod refuses a `.todayd.json` that changes the id.
- Checked by hand once: the test journal pushed from the Docker pod, restored on a fresh pod (`pod/desktop-new.sh`'s kind of throwaway setup), a desktop reconnected.

## Decisions

Settled with the developer on 2026-10-28.

- **The first storage is a private GitHub repo**, not Google Drive or S3. For a developer it is free, keeps every version, is readable and editable on github.com and in any clone, and a deploy key (one repo, write access, no expiry) avoids OAuth. Rejected for now: Google Drive (an OAuth client whose refresh tokens expire after 7 days while in "Testing"; the `drive.file` scope can't see files other apps add, and full `drive` is a restricted scope; Drive is also what Obsidian users most often leave), S3 (fine, but no history or web view without more setup). Both stay possible through the interface. A GitHub repo isn't for people who aren't developers: they will need one of those.
- **A git host is allowed as storage**, refining `decisions.md` ("The user's storage holds plain `.md` files, not a git repository"). What that decision rejected was a `.git` folder inside a file-sync service (internals shown instead of notes, corruption when two machines sync it). A git host keeps the internals to itself, shows plain files, and a push lands whole or not at all.
- **The interface writes a whole sync at once** (`write(batch)`), rather than one file at a time. A git backend needs one commit per sync; per-file calls would mean a commit per file or a hidden "commit now" call. Object stores take the batch file by file and lose nothing.
- **Images go through Git LFS.** Plain git keeps every image in the history for good (GitHub wants repos under 1 to 5 GB); a separate bucket for attachments would split the journal in two places and hide images from GitHub's view. LFS's catch: freeing its storage has meant deleting the repo (not checked whether that still holds).
- **Out to the storage after 30 quiet minutes, at most 2 hours apart while writing** (was Q5), both settable per journal. Rejected: 5 quiet minutes, which makes many small commits for little gain while the pod holds the working copy anyway.
- **The pod speaks git through the `git` and `git-lfs` commands** (was Q2, settled 2026-10-28): plumbing commands in a bare repo, a deploy key through `GIT_SSH_COMMAND`, GitHub's host keys pinned in a `known_hosts` file. Chosen because git-lfs does LFS whole (`git lfs push --object-id` by the sha256 the pod already names attachments by) and OpenSSH does SSH. Costs about 30–40 MB in the image, and failures read from stderr, each one that matters turned into a plain reason with a test against a bare repo on disk. Rejected: `git2` (libgit2: no LFS, so an LFS client of our own checked only against GitHub; C dependencies; libssh2), `gix` (no push, last known, so the `git` command anyway, and no LFS). Behind the trait, so either can replace the commands later.
- **The repo's history is permanent.** A deleted entry or day stays in the repo's history (the pod's own history is thinned, SYNC-7; git's isn't, short of rewriting it). Said plainly in the setup text; an optional "forget history older than N months" is in the backlog.

## Open questions

Each with a proposal, to settle with the developer.

- **Q1 Is the storage the source of truth or a copy?** Proposal: neither side wins. The pod's journal is the working copy and the storage the lasting one; both are written, changes go both ways and are merged, as between a device and the pod. Storage first (the pod a cache) would make every edit wait on GitHub; pod-to-storage only would lose "edit my notes without Todayd".
- **Q3 The journal's layout and 3,000 entries.** GitHub's web view and API handle up to 3,000 entries per directory; day files sit in the journal's root, one per day, so that is about 8 years, and `attachments/` comes sooner with a few images a day. Proposal: not solved here (it is the journal's layout, not the storage's, and moving to year folders changes every device); written down in `use-cases.md` and revisited well before it matters.
- **Q4 What goes into the storage?** Settled 2026-10-29 as proposed: exactly what devices sync (the journal's paths), nothing from the pod's data folder. Device tokens are made again by pairing; the history restarts (devices keep their own bases, SYNC-7); the plugins' secrets come back from devices, which keep them too (SYNC-6). The plugins' secrets in a repo, even a private one, would be keys in GitHub's hands.
- **Q6 Deletions.** Proposal: a file deleted on the pod is removed in the next commit (git's history keeps it); a file deleted in the repo is deleted on the pod and kept in its history. A file deleted on one side and changed on the other comes back, as for devices.
- **Q7 The deploy key on a new pod.** Settled 2026-10-29 as proposed: a restored pod makes a new key, which means adding it on GitHub again (and removing the old pod's there). That is fine (a restore is rare); offering to show the old key's private half for safekeeping was rejected, since a key copied around is a key that leaks, and the old pod's key is usually gone with it.
- **Q8 Where the docs for storage live.** Proposal: a new area file, `docs/areas/storage.md` (the interface, the engine, each backend, the decisions above once built), since it outlives this epic and the pod's area file is already long.
