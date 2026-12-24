# Epic: Share a note by a link

Status: designed with the developer and built on 2026-12-19, SHARE-1 to SHARE-6, with tests; nothing of it tried by hand (`docs/to-try.md`); the share service is live at `share.todayd.app` since that day. The hosted pod only. How it works as built: `areas/sharing.md`. One thing was built otherwise than first designed, where the page is kept: see "As built" under Design.

## Goal

A note of mine can be read on the web by whoever has its link, and by nobody else. The page is read-only, shows the note as it is now, and stops when I say so.

## Scope

In: a note (`notes/<name>.md`) of a journal on a hosted pod; its text and images; a description for readers that is only on the page; Share, Copy link and Stop sharing on the note's page; the page following my edits.

Out, for now: a local journal and a self-hosted pod (no Share shown; the same renderer could give them "Export as HTML"); an index; a day or a log; a password or a person's name on a link; an expiry; a count of opens; comments from readers.

## Why it isn't only a converter

The conversion is small: `src-tauri/src/posts.rs` already makes HTML from markdown with pulldown-cmark. The pod can't serve the link (`areas/private-pod.md`): its TLS ends in the sandbox under a key no public CA signed, so no browser connects; the host ends the sandbox after ten idle minutes; its store in S3 is sealed. So a shared note is a copy taken out of the journal on purpose, kept where it is always up under an ordinary certificate: a share service on the front, beside the control plane.

## Design

```
device --signed ask--> control plane: an id and a write token drawn, the share's record written
device --id, token---> pod: the page rendered and sent to the control plane, with the token
browser --GET /n/<id>--> share service: the page
```

**As built, the page is kept by the control plane, not under the pod's prefix in S3** (the lines below say "the pod's own prefix" as first designed). The pod sends the page and its images to the control plane over HTTPS (`PUT /share/<id>/page`, `/share/<id>/i/<name>`), allowed by a token the control plane drew for that one share, and the control plane keeps them. Why: the pod's credentials needed no new reach and the front none into the pods' bucket; Stop is one delete in one place, done before it is answered; and the whole path runs in a test.

- **The link**: `https://share.todayd.app/n/<id>`, the id 22 letters and digits (about 128 bits, the system's random source). It is the whole secret. An image of the page is at `/n/<id>/<file name>`. Not in it: the pod's name (the permanent half of the account), the note's title or file name (shown to whoever sees the link, stale after a rename).
- **Sharing is a device's ask, never a file's content.** The device asks the control plane with an ask signed by the account's key, as a session's is; the control plane draws the id and writes the record. The device then tells the pod, which renders and writes the page. Nothing in the journal's files can start a share.
- **The pod publishes.** It holds the text, every edit reaches it by sync (desktop, phone, an approved suggestion, MCP), and it is awake whenever a device syncs. The page is written plain under the pod's own prefix, which its credentials already cover. The pod's list of what it shares (journal, note, id) is in its sealed data.
- **The page follows the note.** A synced change to a shared note, quiet for a minute, is rendered again and replaces the page. A reader sees the latest at each open or reload.
- **A description for readers**, if I want one: a few plain lines on what the note is about, asked for when I share and changed whenever I like from the note's page. It is on the web page only, never in the note's file: it is kept in the pod's sealed list with the share, so every device of mine reads and changes the same one. Saving it renders the page again at once, with no minute's wait, since it is a press of mine. It is also what a chat app's preview of the link says. Plain text with a limit on its length, shown as text. Only I write it: no tool of the agent's.
- **Stop sharing** deletes the control plane's record first (the link is dead at once), then the pod deletes the page and its row. A note shared again gets a new id. A deleted note and a deleted account stop their shares.
- **The share service** is on the front, beside the control plane. It never wakes a sandbox. An id that never was and one that was stopped answer the same.

### What goes on the page

| In the note | On the page |
|---|---|
| `title` in the front matter | The page's title |
| `created` and `updated` in the front matter | Shown under the title, as days |
| (not in the note) The share's description | Under the title and the days, set apart from the note's text; the page's description for previews |
| The rest of the front matter (`status`, `color`, `kind`, lines of my own) | Left out |
| The document's text | Rendered; HTML written in it is shown as text |
| The summary line (the `>` paragraph) | Left out |
| Links to the web and mail | Kept |
| Links to days, logs and other notes | Their words only |
| Images in the journal | On the page, without their EXIF tags; an SVG refused or redrawn as pixels; under a size cap |
| `upload:` chips, New's rows, the comments (`threads.md`), suggestions not yet approved | Left out |
| The foot line: Sources, Linked from, the comments | Left out. None of it is in the note's file: the first two are read from the link index, the comments are `threads.md` |

### Rules

- **Only my press shares.** No tool of the agent's and none of the MCP server's shares a note or stops a share.
- **In a shared note, a change by the agent or through MCP waits for my approval** as a suggestion: a merge and `move_content` into an empty note too, which write at once elsewhere. Otherwise text the agent read on the web could steer private text onto a public page.
- **A shared note says so plainly**, on its page and on its row in the list. This mark is not a quiet one: forgetting a note is shared is how something private gets published.
- **The front never logs a share's path**, and the page is sent with no-store, noindex, no referrer and a policy that forbids every script.
- **Limits**: a page 2 MB, an image 10 MB, a share's images 25 MB and 200, a description 500 characters, 50 shares an account, and reads by caller.

## Security

What the design accepts, to be written into the promise when built:

- **The link is a bearer secret.** Whoever has it reads and forwards it; chat apps and mail scanners fetch it for previews; it stays in a browser's history. Stop ends later reads only. I can't tell who opened it.
- **An exception to the promise.** A shared note is readable in S3 and on the front: the operator and AWS can read it, and could change what a reader sees. The sandbox's image gains its first path that writes journal text unsealed; a review of the image checks that only an ask through a paired device starts it.
- **The page follows without a press.** My consent was for the note as it was; the two rules above (approval, the plain mark) and the minute's wait are what stand between a slip and the page.
- **Offline, nothing takes effect**: neither Stop sharing nor taking a sentence out, until the device reaches the pod. The app says so.
- **Nothing new**: a stolen device token already reads the whole journal by sync.

## Decisions

By the developer, 2026-12-19, each with what was turned down:

1. **The page is plain.** Rejected: sealed on the device with the key after `#` in the link and opened by a script in the browser. The owner chose to share the note, so the promise matters less for it; plain needs no script and gives previews.
2. **The page follows the note.** Rejected: a copy as it was at the press, with Update and a "changed since" mark.
3. **No expiry**, and Stop sharing.
4. **The summary line is left out.**
   **The days a note was made and last changed are shown** (`created`, `updated`).
5. **Agent and MCP changes to a shared note wait for approval.**
6. **No file of the journal starts a share.** Rejected while designing: a synced `.todayd/shares.json` the pod acts on, which would let anything that writes a journal file publish a note.

## Stories

### SHARE-1 The page from a note

In `core`: a note's text and its images to one HTML page, by the table above, with the page's own style. pulldown-cmark moves to `core`; link schemes as `posts.rs` holds them.

Done when: tests give, for a note with front matter (its title and two days shown, nothing else of it), a summary line, New's rows, raw HTML, a `javascript:` link, links to a day, a log, a note and a web page, an image with EXIF, an SVG, an image linked outside the journal and an `upload:` chip, the page the table says, and the image outside the journal is not on it.

### SHARE-2 The share service

On the front, in the control plane, which is not in this repository: a share is made and stopped by a signed ask, and `GET /n/<id>` and its images are answered.

### SHARE-3 I share a note and stop

The pod's routes for a share and a stop, its sealed list, the page written and deleted; the app's commands; on the note's page Share (with the description's field, which may stay empty), then the mark with Copy link, the description to change and Stop sharing; the mark on the note's row; the phone, with its share sheet for the link. A journal without a hosted pod shows none of it. Offline, both say why they can't.

Done when: in a test of the whole path a device shares a note, the page is read through the front, the device stops, and the page is gone; a description given at the share is on the page and not in the note's file, changed from a second device it is on the page at once, and emptied it is gone from the page; a deleted note's share stops; the developer has looked at the page and the mark.

### SHARE-4 The page follows my edits

The pod renders a shared note again once a synced change has been quiet a minute; an image added or taken out follows; a rename changes the page's title.

Done when: a test syncs an edit and reads the new text through the front after the wait and not before; an edit to a note not shared writes nothing outside the sealed store.

### SHARE-5 The agent and MCP ask first

Every tool that writes a note's document drafts a suggestion when the note is shared; the MCP server's `edit_note` the same.

Done when: a test for each such tool, on a shared note, leaves the file and the page as they were and a suggestion waiting.

As built, the rule is held at one place under every tool: the pod's store refuses a write that isn't mine (the agent's, a routine's) when it would change what a shared note's page shows, its title or its document (`Store::put`, `shares::WAITS_FOR_ME`). So `edit_note` and `move_content` draft suggestions as they did; and three things are refused in words rather than drafted, since nothing could draft them: a merge (it writes the document anew), the agent's first text in a shared note with no document (a suggestion is a change to text that is there), and the agent's change of the title. The MCP server's `edit_note` refuses too: it has no way to draft a suggestion.

### SHARE-6 Said and kept in order

The promise's line; my command to take a share down by its id; an account's deletion removes its shares; `areas/` gains the area's file.

Done when: the docs say it, and the take-down and the deletion are tests.

## Open questions

Answered: the MCP server and the list's marks read `.todayd/shared.json`, a file the pod alone writes that names the shared notes and starts nothing; a description goes with its share at Stop; a description is 500 characters at most (the developer, 2026-12-19).

1. **The wait before an edit is published**: a minute, to be tried.
2. **An archived note**: answered 2026-12-19: the app asks at the archive, stop sharing or keep (`areas/sharing.md`, In the app). Left: the agent archiving a shared note asks nothing and the share stays.
3. **The limits' numbers**, as built above: to be tried.
4. **A page left open**: whether it looks for a newer version by itself. Not at first.
5. **A domain of its own for shares**: when.
6. **The MCP server on a shared note**: it refuses a change. A suggestion drafted instead, as the agent's is?
7. **A suspended account's shares** stay up until taken down by hand. Taken down at the suspension instead?
8. **The link on the phone**: Copy link only; the share sheet isn't built.
