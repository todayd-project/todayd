# Epic: The private pod's store

Status: in progress (created 2026-11-17 with the developer; designed and PP-B1 built 2026-11-18; PP-B2 built 2026-11-19 and done 2026-11-21; PP-B1 with a list of what is left). Second of three epics for a 0.1 prototype of the private pod (`areas/private-pod.md`). It needs no sandbox and no AWS host, only a bucket: it is built and tested on this computer, alongside `private-pod-platform.md`.

## Goal

The pod keeps everything it must not lose as encrypted objects in S3, under a key it is handed at the start, and has no lasting disk of its own. A pod started from nothing with the key and the bucket has my journal back.

## Out of scope

- Where the key comes from: here it is read from a file. The app sending it is `private-pod-sessions.md`.
- Credentials per customer: one bucket, fixed credentials passed in at the start.
- More than one customer in a bucket.

## Stories

### PP-B1 My journal comes back from S3 alone

Status: partly done (2026-11-18): built, and covered by tests against an object store in memory that can fail, be changed and be put back (`pod/tests/kept.rs`, 18 tests). **Run against S3 the same day by the developer, from this computer: both tests pass** (`pod/tests/kept_s3.rs`: conditional writes as S3 answers them, a journal back from the bucket alone, a second pod refused, nothing readable in the bucket). Its times say nothing of a sandbox: this computer reaches Seoul through a VPN that leaves in another region, 0.41 s a request on an open connection and 1.2 s on a new one (`curl`), so a save confirmed took 1.7 s and a start that also packed a month 4.2 s. Measured from the AWS host the same day (below). Not run in Docker or in a sandbox. How it works: `areas/private-pod.md`, "The store, as built".

To run against the bucket (in Seoul, made 2026-11-18: private, public access blocked, empty; the tests write under `test/<random>/` and delete it):

```
AWS_ACCESS_KEY_ID=… AWS_SECRET_ACCESS_KEY=… TODAYD_TEST_BUCKET=<bucket> \
  cargo test -p todayd-pod --test kept_s3 -- --nocapture
```

And the pod itself: `todayd-pod --journals <dir> --data <dir> serve --store-bucket <bucket> --store-key-file <file>` (`--store-prefix`, `--store-region`, `--store-new plain`; all also as `TODAYD_STORE_…`), with the same two variables.

**Built against the "done when" below:**

- Packs by month with a manifest, the current month apart, encrypted in chunks with authentication: yes.
- Loads the manifest at start, a pack when asked: all text is loaded at start (the design, Q1); attachments, files for the agent and past versions when asked.
- A save confirmed only after S3 has it, a pod killed mid-save: yes, by test (killed before the content, after it, after the index).
- An older manifest or pack, or a changed object, refused: a changed object and an old pack yes, by test, every object in turn. **An old manifest is refused only when the pod is told the last rev a device saw** (`Kept::open`'s `at_least`): the unlock tells it since 2026-11-18 (`private-pod-sessions.md`, PP-C0), and the app has to remember the revs (PP-C1).
- What else the pod writes: its data folder is kept, but for pairing codes, the GitHub storage and each journal's local index and history.
- Tests against a real bucket: yes, run 2026-11-18.
- Measured with a journal the size of mine: with three years of days, from the AWS host, a start and a save (below); a search answered not yet.

**Measured on this computer, the store in memory** (2026-11-18, a release build; so the pod's own work, without S3's time): three years of days at 0.8 MB a month, 26 MB in 1,032 day files, and 300 notes. A start reads 90 objects (the manifest, 36 indexes, 35 packs, and 18 files apart) and has every file in its folder in 71 to 72 ms, the first listing 2 to 3 ms later. The first start after the journal was put there packed 35 groups in 125 ms. A save takes 5 ms of the pod's own, three objects whatever the journal's size (by test). The store holds 54 MB for the 26: each current file is in its pack and apart as a version. Left to measure against S3: the same start, a save confirmed, and a search answered.

**Measured from the AWS host, in the bucket's region** (2026-11-18; a release build in a container on the parent, not in a sandbox; `measure_three_years_in_s3` in `pod/tests/kept_s3.rs`, run there with the host's role): the same three years of days, 27 MB in 1,062 day files, 300 notes and one attachment of 2.4 MB, under a key.

| | |
|---|---|
| A start from nothing, to the first listing | 386 to 403 ms (three starts; 91 objects read together) |
| A save, confirmed | 107 to 119 ms (nine saves) |
| An attachment of 2.4 MB read when asked for | 43 to 58 ms |
| A past version read | 16 to 24 ms |
| The first start after the journal was put there, packing 36 groups | 6.0 s, once |

So a start adds about 0.4 s to a sandbox's 1.7 s boot, as estimated (0.3 to 0.6 s). A save was 134 to 155 ms with its three objects written one after the other; the content and the index now go together and the manifest after, two waits of about 55 ms: a write to S3 is slow next to a read (about 20 ms). Packing many groups at once writes a manifest for each (6 s for 36); a month's end packs one. Not measured: a search answered, memory held, and the same from inside a sandbox, whose network goes through the parent.

**Built later on 2026-11-18** (attachments and files for the agent; `areas/private-pod.md`, "The store, as built"; by test in `pod/tests/kept.rs`, `pod/tests/unlock.rs` and `uploads/unpack.rs`, against the object store in memory only):

- **The folder holds attachments up to a room**, 32 MB a journal (`ATTACHMENTS_ROOM` in `pod/src/store.rs`). One a device sends stays in the folder once S3 has it; one read from S3 is left there for the next read; over the room, the ones written or read least lately leave the folder, and one larger than the room is never in it. They stay in the index, so leaving is no deletion.
- **The agent's readers of a photo** (`view_image`, an image's reading in `agent/images.rs`) already read through the store, which fetches: nothing to build, and now covered by a test of a whole pod come back from nothing. What was written here before ("read the folder") was wrong.
- **A file for the agent is in S3 before the device is answered**: its bytes as an object of the journal (`upload/<id>`), under the journal's key or plain as the journal is, and never in the folder; its meta, with the bytes' hash, among the pod's other files, flushed before the answer. A start loads the meta, the look and a program's calls, not the bytes (21 MB today, none of it at a start now). The bytes are read from S3 when the agent lays the file out, and checked against the hash.
- **What is laid out has a room**, 64 MB for all of a journal's files together (`LAID_OUT_ROOM` in `pod/src/uploads.rs`): laying one out takes away what the ones looked at least lately had laid out (made again from S3 when next needed), never one a program is running over; a file that holds more to read than the room is refused in a sentence.
- A journal brought to a pod that keeps one has its files' bytes moved to S3 as it is opened.

**Chosen while building these; say if any should change:**

- The two rooms, 32 MB and 64 MB, are guesses against the 140 MB a sandbox had left with three years of text (`private-pod-sessions.md`, PP-C0): constants, for every journal alike, not settings. A pod with disks and no bucket has neither.
- The rooms are per journal, not per pod: two journals open in one sandbox have twice the room.
- A file for the agent is encrypted as its journal is (plain in a plain journal), while its meta is with the pod's other files, encrypted whenever the pod has a key.
- "Looked at least lately" for what is laid out goes by the time of the last look, kept as a file's time; for attachments by a count in memory, so after a start none is in the folder.

**Still not built, against the design (Q1):**

- **An attachment is read whole into memory**, from the folder or from S3, and sent: nothing is streamed. One not in the folder costs a read from S3 each time if it is larger than the room.
- **A large file for the agent may not fit a sandbox's memory** while it is added (its bytes as received and as sealed, twice its size: 128 MB for the largest, 64 MB) or laid out (a zip's bytes beside what is laid out). The rooms bound what stays, not these moments. A scratch disk (Q4) is the way out; not tried in a sandbox.
- Not run against the real bucket or in a sandbox: `kept_s3.rs` has no test of an upload.
- **Logs aren't cut by month** and finished work isn't fetched when asked: all of the pod's other files are loaded at a start. A log that grew is sent as what was added.
- **A content a device sent as a merge base is never deleted** from the store; an index or pack left by a pod killed between the manifest and the delete stays too, and so does a file for the agent whose pod was killed between its bytes and its meta. Nothing lists the bucket to find them.
- **The local `seen` and `versions.jsonl` are a few seconds behind**: after a kill the last versions aren't in a note's History, and a version that was current for under those seconds counts as never seen (a merge from an empty day for a device still holding it).
- The switch in the app, the rewrite tool, and the app remembering each journal's last rev to tell the pod (PP-C1).

**Backlog, left as it is** (the developer, 2026-11-18):

- **Packing many months at one start is slow: 6.0 s for 36** (measured from the AWS host, above), about 160 ms a month, since each month's pack is followed by its own index, a manifest and a delete, one month after the other, before the pod serves. In everyday use one month is packed at a time (a month ended, or a day of a past month edited): about 160 ms at the next start. Many at once needs a lot written across past months in one session, once per journal: an import filed as days, the first sync of an existing journal to a private pod, the rewrite tool. To do when it matters: put the packs and indexes together and write the manifest once (about half a second for the 36, estimated), and perhaps pack after the pod has started serving, since the files are in the folder already.

**Chosen while building; say if any should change:**

- ChaCha20-Poly1305 with a key per object (from the sealing key, a random salt and the object's name), keys by HKDF-SHA256, names by HMAC-SHA256; the library is `aws-lc-rs`, which TLS already brings. S3 is spoken to directly (GET, PUT, DELETE signed by hand, about 200 lines) rather than through AWS's SDK: nothing is listed, and no new crates.
- A plain journal's objects have readable names (`…/j/<id>/pack/2026-09/<hash>`, `content/<sha256>`), to look at while testing.
- The undated group (notes, skills, settings) is packed again once 16 of its files are apart; a closed month at the first start after it has one apart. Packing is done at a start, before serving.
- Folders that hold something else than what is kept are refused at a start ("start it with empty folders"); folders at the kept rev are taken as they are; a journal the pod has and the bucket doesn't is put there with its revs and history.
- The pod's other files are flushed every 5 seconds; a journal's encrypted-or-plain is recorded in `store-modes.json` in the pod's data and flushed before the journal's first object.
- A file under `attachments/` ending `.json` or `.md` counts as text (loaded at start, packed).

The journey: I run the pod in Docker with a key and a bucket. I sync my journal to it, stop it, throw its folders away, and start a new one: my days are there, and the bucket holds nothing readable.

Done when:

- Journal files are kept as packs by month with a manifest, the current month apart, each encrypted in chunks with authentication under the key (`areas/private-pod.md`, The data).
- The pod starts by loading the manifest and loads a pack when something in it is asked for.
- A sync is confirmed only after S3 has the object; a pod killed mid-write loses nothing the device was told is saved (the device sends it again).
- The manifest has a version; a manifest or pack swapped for an older one, or changed, is refused. Covered by tests.
- What else the pod writes today is kept too, or deliberately not: device tokens, the history, the search indexes, the agent's memory and secrets (Q1).
- Covered by Rust tests against a real bucket (and a fake one for the ordinary run of tests).
- Measured with a journal the size of my real one: the time from start to the first day served, and to a search answered.

### PP-B2 My journal is still exported to GitHub

Status: done. Built 2026-11-19, by tests against a repo on disk and the object store in memory (`storage/git.rs`, `pod/tests/kept.rs`, `src/storage.test.tsx`); tried by the developer 2026-11-21 from `nitro-pod`'s sandbox to My Journal's repo on GitHub, and it works. The developer, 2026-11-18: the GitHub storage stays working, for a while at least, as an export only, started by hand from the app; no syncing on a schedule. How it works: `areas/storage.md`, "Export only".

**Built against the "done when" below:**

- Nothing by itself: a journal with a lasting copy has no storage schedule and no sync at a stop, and the pod refuses to make a journal from a repo. Today's pod is as it was (its tests unchanged, and passing).
- One commit that brings the repo to the journal: yes, by test (new and changed written, a deleted day removed, a day edited or made in the repo written over or removed with the edit left in its history, a README left alone, nothing taken into the journal). The app's line has "Export now", says "exporting…" while it runs and when the last one was.
- Plain text said where the repo is connected: in the form and on the line.
- Kept in S3: the connection, the deploy key and its public half, the hosts learned, and how the last export went (`export.json`: when, why it failed, what wasn't sent). Not the clone, the engine's state or its bases. Nothing records what was exported: the repo is compared by git's ids, worked out from the pod's own bytes for text and from the hash and size for an attachment's pointer, so the clone is the last commit without any file's content and an attachment already there is neither read from S3 nor sent.
- Cut short: nothing is kept between exports, so the next starts over; the commit is one push, and LFS is asked what it has before an object is sent (git-lfs's own behaviour, not tested here).

**Chosen while building; say if any should change:**

- The request stays open until the export is done (up to 30 minutes on the app's side) and the pod goes on if the app closes; there is no count of files as it runs.
- An export that finds the journal with no files at all is refused, and the repo left as it is.
- A day changed in the repo is written over without a word in the app; the commit message lists what was written and removed ("Export: 3 files", then the paths).
- Attachments go to LFS 16 MB at a time, and leave the clone as soon as LFS has them: the clone is memory in a sandbox.
- A repo whose `.gitattributes` doesn't send attachments through LFS gets them as plain files, and then every attachment is read from S3 at every export to compare. Ours does; not handled better.
- Each written file is one `git` process: a first export of a few thousand files takes that many, once.
- Settings' storage lines stay off the phone, as before.

**Not built or not known:**

- Against GitHub: the clone asks for the last commit without files (`--depth 1 --filter=blob:none`), which a repo on disk may quietly not honour, so the test doesn't prove it; and SSH out of a sandbox.
- Today's pod on GCP keeps its two-way sync, untouched.


The journey: my journal on a private pod is connected to a GitHub repo as today. I press Export in the app, and the repo then holds my journal as it is now, as plain files; nothing in the repo ever changes my journal.

Done when:

- With the store in S3, nothing goes to the repo by itself and nothing comes from it: no schedule, no merge, no restore from a repo. Today's pod, with no bucket, keeps the storage as it is.
- An export from the app makes one commit that brings the repo's journal files to the pod's: changed and new files written, files I deleted removed, a file changed in the repo written over (its edit stays in the repo's history), other files there left alone. The app shows it running and when the last one was.
- The files in GitHub are plain text, outside the promise, and the app says so where the repo is connected.
- Only the deploy key, the known hosts and the connection are kept in S3 with the pod's other files; the clone is not (78 MB today), and no record of what was exported is needed: an export compares with what the repo holds (an LFS pointer names its content's hash, so an attachment already there isn't fetched or sent again).
- An export cut short by the session's end sends nothing twice when pressed again.

Today's pod on GCP may lose its two-way sync with GitHub for this export, if keeping both makes the design or the code complex (the developer, 2026-11-18). Not needed as planned: the export uses the git backend's commit and LFS code and leaves the engine alone. What the two-way sync gives My Journal today is a copy off the pod within 30 minutes of every change; with the export alone that copy is as old as the last press. To take out when My Journal leaves that pod, or sooner if the two get in each other's way.

### PP-B3 A large file sealed and sent in pieces as it arrives

Status: planned (written 2026-11-21 by `private-pod-memory.md`, PM-4; not built). Today a body is read whole, sealed into a second buffer (`seal` in `pod/src/durable/seal.rs`) and put to S3 in one request: about six copies at once. In the stress run a 64 MB photo raised the pod by 320 MB and ended a 1024 MiB sandbox; a 60 MB file for the agent raised it by 225 MB. Since PM-4, a private pod refuses files over 24 MB. Since PM-13 (2026-11-21), three copies are left of a journal's file on its way in, each its size: the body collected whole, the content held until its save (`Kept::put_content`'s `pending`), and the sealed copy; a 20 MB file costs about 60 MB rather than 130. This story is what takes the three to one piece at a time.

- The body read as a stream, sealed in pieces of 8 MB, each sent as a part of an S3 multipart upload while the next arrives; one piece held at a time.
- The pieces' format (each sealed alone, in order, with the whole file's hash checked at the end) and how a read takes them back.
- Then the limit raised to what a phone's video needs.

Done when: a 64 MB file sent to a 1024 MiB sandbox raises the pod by under 40 MB, and comes back byte for byte.

## Open questions

### Q1 How this sits with the pod's store and storage

Today the pod has a store per journal on its data disk (`store.rs`: a revision counter, an index, a history by content hash; `areas/pod.md`) and a storage it copies the journal to (`areas/storage.md`, Backends). Is S3 a new backend of the storage, with the store rebuilt in memory each session, or a replacement for the store's disk? And which of the pod's other files (`devices.json`, secrets, indexes, agent memory) go into the packs. To be designed before PP-B1 is built.

What there is to keep, measured on the cloud pod for My Journal (2026-11-18): the journal 68 MB, of which the text 0.8 MB (262 files) and the rest attachments; in its data, the history 183 MB (6,477 contents), the GitHub storage's clone 78 MB, uploads 21 MB, workflows 3.1 MB, notes 1.3 MB, `versions.jsonl`, `seen`, the notes' decisions and the vectors about 1 MB each, the search index 0.4 MB, `index.json` 0.1 MB, the rest a few KB each; and 24 MB for the pod as a whole in `data/agent` (the prompts log and usage). About 300 MB without the clone, against about 176 MB free in a sandbox of 768 MiB: the text and the small files fit in memory, the attachments, history and uploads don't. **The prompts log and usage are kept in S3 without encryption for now** (the developer, 2026-11-18), to read while the app is tested: an exception to "the bucket holds nothing readable", for 0.1 only, since the prompts log holds journal text. **These are about a month of use: the design is to hold at ten times them** (the developer, 2026-11-18): about 8 MB of text in 2,600 files, 670 MB of attachments, a history of some 65,000 contents, an index of over 1 MB, and small files that only grow (`seen`, `versions.jsonl`, the notes' decisions, done workflows, vectors) at about 100 MB together.

**Designed 2026-11-18 with the developer; not built.** S3 is the store's disk, not a backend of the storage: the storage carries the journal's paths only, syncs on a schedule as a copy others may edit, and a store rebuilt each session starts its revs and `seen` again, which devices read as a pod gone back in time (a day changed on two devices merged from an empty day, at every session).

- **The pod's code keeps working on files**, in the sandbox's memory folders; a layer under the store makes them last. It is off unless a bucket is given: today's pod is unchanged.
- **In S3**: a small manifest (the journal's rev, and the hash of each index); an index per month and one for the files with no date (notes, skills, templates, settings), each listing its files' path, rev, hash and where the content is; a pack per closed month holding its files' current versions; one object per content otherwise (each save in the current month, a file changed in a closed month until it is packed again, every attachment, upload and past version).
- **A save** puts the content and its month's index, then the manifest, written on the condition that it is still the one this pod read (Q5); only then is the device answered. So a save's cost doesn't grow with the journal.
- **An old copy put back**: the manifest's rev is the journal's, which devices remember; a lower one is refused by the device. Every other object is checked against the hash the manifest leads to.
- **At start** all the current text is loaded (every pack, and the current month's contents), with what every session needs: the vectors, the search index, the agent's state, devices, secrets. Estimated for three years of the developer's use (30 MB of text, 36 packs): 0.3 to 0.6 s more at a start, 30 MB of memory, about 80 MB with the vectors and the search index; to measure with a made-up journal of that size. Old months loaded only when read can come later with nothing in S3 changing.
- **Fetched when asked**: attachments, uploads, past versions; streamed to a device, or kept in a cache folder with a cap when the pod itself reads them (Q4 decides whether that folder is memory or a scratch disk).
- **Written a few seconds behind, and at SIGTERM**: the pod's other files. A sandbox killed loses those seconds of the agent's bookkeeping, never a save a device was told of. Logs that only grow (`versions.jsonl`, `seen`, the notes' decisions, usage, the prompts log) are cut by month, the current one loaded; finished work (done workflows, a note's merge records) is an object each.
- **Not kept**: `pairing.json`; the GitHub storage's clone and bases (PP-B2).
- **In the store's code**: a file in the index and not in the folder is not fetched, not deleted (an attachment today; an old month's text later).
- **Encryption is an option I control** (the developer, 2026-11-18), with its switch in the app if possible (the app's side is PP-C1's; in PP-B1 it is a setting of the pod's start, said outright, so that a missing key is never read as "plain"). Without it the layout is the same and the objects are plain; the promise of `areas/private-pod.md` holds only with it on. It is on by default, and the mode is a journal's, fixed when the journal is first put on the pod (made there, or first synced to it); a tool that rewrites a journal with data into the other mode comes later (the developer, 2026-11-18), and the same rewrite would serve a change of key. The pod's few files that belong to no journal (devices) are encrypted whenever the pod has a key.

### Q2 The pack's format

Raised in the developer's notes: squashfs or tar for the months that no longer change. Mounting S3 through FUSE is out (it fits neither presigned URLs nor edits in place).

### Q3 How a sandbox reaches S3

Two candidates: credentials released to an attested sandbox (KMS accepts a sandbox's attestation document, per the EC2 guide), or short-lived presigned URLs from the control plane. Since the pod encrypts before it uploads, the credentials guard against deleting and overwriting, not reading. The prototype uses fixed credentials; decided in `private-pod-sessions.md`. Since 2026-11-18 the host has a role limited to the bucket (`private-pod-platform.md`, PP-A1), whose credentials the parent can read and a guest can't: the pod reads its own from its environment (`AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`), so for now whoever starts it passes them in.

### Q4 Working space in a session

Memory (bounded by the sandbox's fixed size), or a scratch disk under a throwaway key the sandbox makes at boot. The customer's key itself never leaves memory either way.

### Q5 Two writers

One sandbox per customer is the rule, kept by the control plane. As a backstop the manifest's update can be made conditional: S3 takes `If-Match` with the object's ETag and `If-None-Match` on a write, and a bucket policy can refuse writes without them (checked in S3's user guide, "conditional writes", 2026-11-18).
