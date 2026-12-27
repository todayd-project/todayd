# Sharing a note on the web

A note of a journal on a hosted pod can be read on the web by whoever has its link. Stories and the decisions with the developer: `epics/share-note.md`. Code: `core/src/share.rs` (the page), `pod/src/shares.rs` (the pod's side), the share service in the control plane, `note_share…` in `src-tauri/src/pod.rs`, `src/NoteShare.tsx`.

## The path

```
app      note_share: saves and syncs, asks the control plane (signed by the account's key) -> id, token, link
app      hands them to the pod (notes/share); a pod that refuses: the share is stopped at the control plane
pod      keeps a row in shares.json (its sealed data), renders the page, PUTs it and its images to the control plane with the token
browser  GET https://share…/n/<id> -> the control plane reads the record and the page by key
```

- **The link** is `<share address>/n/<id>`, the id 22 letters and digits from the system's random source. An image is at `/n/<id>/<16 hex>.<ext>`, named by its bytes' hash. Nothing of the account, the pod or the note is in it.
- **The control plane** answers `/n/…` only when the request's `Host` is the share address's (with none set, sharing is not offered and the app shows nothing). It keeps the record, the page and the images under the id's hash, so a listing of keys gives no link. It never wakes a sandbox. An id that never was, one stopped and one malformed answer the same 404: one small page in a shared note's look (`share::nothing_page`), "Nothing is shared at this address", which says nothing of a note having been there.
- **The write token** is drawn with the share and held by the pod alone; the control plane keeps its hash. It allows writing and deleting that one share. A page must be HTML up to 2 MB; an image's name must be its bytes' hash and its bytes must be the kind its name says.
- **The pod** is the publisher: `shares::follow`, a loop per journal, looks every 15 s and sends the page again once a shared note's file has been unchanged for a minute (`At::quiet`); a page the same as the last sent is not sent. A share made, and a description saved, publish at once. A note deleted stops its share at once. The control plane's address is the image's (`TODAYD_CONTROL`), never a device's.
- **Stop**: the pod deletes at the control plane first (the link is dead when Stop answers), then forgets its row. A note shared again gets a new id.
- **`.todayd/shared.json`** in the journal names the shared notes, written by the pod alone and synced. The app's list and the MCP server read it. It starts nothing: the pod's own list is what is shared, and a file written there by anyone shares nothing.

## The page

`share::page` renders a note's file with pulldown-cmark into one HTML page with its own small style and no script.

| Of the note | On the page |
|---|---|
| Title, the days it was made and last changed | Shown |
| The description given with the share | Shown above the document, as plain text; also the page's `description` for a link's preview |
| The document | Shown |
| The summary (`>` lines), New's rows, the rest of the front matter, the foot (comments, sources, linked from) | Not on it |
| A link to the web, `mailto:` | A link; one to the web opens in a tab of its own (`target="_blank"`, which the page's policy allows: `sandbox allow-popups allow-popups-to-escape-sandbox`) |
| A link into the journal (a day, a log, a note, an article, an upload), by a path or by one of the app's own schemes | Its words, no link: the path, which names the file, is never written |
| A link to a log or a day at the end of its line, alone or after other links: the source that line was written from | Not on it, with the comma or the brackets that held it (the developer, 2026-12-23: its words, the log's title, stood after the sentence as text, often repeating it). A web link beside it stays. Kept as words: one inside a sentence, and a line that is nothing but such links (`share::without_citations`) |
| A link to a pod (`<name>.todayd.app`), or to a place of mine: this computer, a private network's address or name (`.local`, `.lan`, `.internal`), a tailnet's (`.ts.net`, `100.64/10`), an address with a name and password | Its words, no link |
| A pod's address written out: in the text, in code, as a link's own words, in a hover text, in the title or the description | `[private link]` in its place, the whole address with its path |
| Raw HTML | Shown as text |
| An image inside the journal: PNG, JPEG, GIF, WebP | Sent, its EXIF and other tags taken out (a JPEG's orientation kept) |
| An SVG, an image outside the journal or over 10 MB | Left out, its alt text in its place |

It is sent with `Cache-Control: no-store`, `X-Robots-Tag: noindex`, `Referrer-Policy: no-referrer`, `nosniff`, and a content policy that allows the page's own images and style and nothing else (`sandbox`, no script, no form, no frame).

## Rules

- **No pod's address is on a page** (the developer, 2026-12-19: a note may hold links into my own journal's apps; the address is the permanent half of the account). `share::Private`: every host under the service's domain (the control plane's address without its first name) is private but the one shared notes are read at, so a link to another shared note stays a link. Three layers in `page_with`: a link to such a host loses its address; the address written out anywhere becomes `[private link]`; and the finished page is read once more, markup and all, and refused whole if a name is still there (`Refused::Private`: nothing is published, and the share's box says why). By tests, each with the pod's real name's shape.

- **Only my press shares or stops.** The app's four commands. No tool of the agent's, none of the MCP server's.
- **Nothing but my own edits changes what a shared note's page shows.** Held in the pod's store: `Store::put`, the write of the agent and the pod's routines, refuses a change to a shared note's title or document; a device's write and my storage's go through `put_mine`. What the page doesn't show (New's rows, the summary, colour, the days) is written as ever. The agent's `edit_note` and `move_content` draft suggestions, which I approve on a device; a merge of its own or a workflow's, the first text of an empty shared note and a retitle are refused in words. The MCP server's `edit_note` and merge refuse. **Merge pressed on the note's page is my own edit** (2026-12-26, the developer's choice): it goes in, and so does its Undo (`MergeHow::mine`, `undo`'s `mine`, both written by `put_mine`), and the page follows once the file has been still for a minute, so an Undo within it is never published.
- **A shared note says so**: "shared" in the accent by its title, and on its row in every list a globe in its colour, in the place of its colour's dot (one mark a row: the developer, 2026-12-19).
- **The front logs no share's path.**
- **Limits**: a page 2 MB; an image 10 MB; a share's images 25 MB and 200; a description 500 characters; 50 shares an account.
- **An account deleted** takes its shares with it. **A share can be taken down by the operator.**

## In the app

The note's ⋯ menu has "Share on the web…" when the journal's pod is hosted and the note isn't shared. It opens a box under the title: one line of what sharing means, the description's field, Share. Shared, the mark by the title opens the same box with the link, Copy link, the description (Save shows once it differs), a line if the page is behind and why, and Stop sharing, which asks once more in place. Offline, each says so and does nothing.

**Everything I share, in settings** (the developer, 2026-12-20: with no expiry, a share forgotten is the likeliest leak). Settings, Journal, has "Shared on the web" under the journal's rows: each shared note of the open journal, the oldest share first, with its link, Copy link and Stop sharing, which asks once more in place; a line when none is shared; nothing at all for a journal whose pod doesn't share. From the pod's own list (`GET notes/shares`, `shares::list`), the titles filled in by the app from the notes' files (`notes_shares`).

**Archived and deleted** (the developer, 2026-12-19). Archiving a shared note asks first, since archived it stays on the web out of sight: "Stop sharing and archive" (the main button), "Archive, keep sharing", Cancel (`beforeArchive`, `choose` in `dialog.tsx`). A note that isn't shared is archived with no question, as before. Deleting a shared note adds one line to its question, "Its shared link will stop working": the pod stops the share when it sees the file gone, at its next look, with no minute's wait. Not asked: the agent archiving a shared note (`set_note`), which leaves the share as it is.

## Decisions

- **The control plane keeps the page**, the pod sending it with a token. Rejected: the pod writing it plain under its own prefix in the pods' bucket, read by the front (the first design). That needed the front to read the pods' bucket and a second place to delete at Stop; this needs neither, and a test runs the whole path.
- **The rule for the agent is in the store, not in each tool.** Rejected: a check in every tool that writes a note. A tool added later would have had to remember it.
- **Archiving asks; it neither stops the share nor keeps it silently.** Rejected: stopping at every archive (it would break the link of a finished note people still read), and no word at all (a share forgotten in the folded Archived list).
- **Refuse what can't be drafted.** A merge of the agent's rewrites the document from logs I haven't read in it; drafting it as suggestions would be a second way to merge. Said in words, with the way out (press Merge on the note's page, or ask in the note's thread). Until 2026-12-26 my own press was refused too.
