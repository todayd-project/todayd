# Indexes

How a large number of notes is organized: index files that link to notes and other indexes, with the Notes pane as the top one. **Designed with the developer and built, 2026-11-14; to try by hand** (`to-try.md`). Stories: `epics/done/topic-indexes.md`. Notes themselves: `areas/notes.md`.

Why: the Notes pane is one flat, ordered list, crowded at 22 notes and no use at 100. The model is Obsidian's maps of content (hub notes that only link, a home note linking the hubs), with two differences: the pane draws the indexes, and the app keeps the links valid.

Since 2026-12-02 (epic `epics/proposals.md`): the pane's top level opens with **Recent**, the notes by what last changed what they know, over the top index's rows (`areas/notes.md`, "Logs the agent proposes"). It is not an index: nothing is filed in it. An index's row no longer has a dot for logs waiting below, and a note's count of them is muted.

## Terms

- **Index**: a markdown file in `notes/` whose body is links, each to a note or another index. Called a hub or a map of content elsewhere.
- **Top index**: the index the Notes pane draws at its first level.
- **Unsorted**: the notes, notes and indexes a walk from the top index doesn't reach. Worked out, never stored.

## The files

- Two kinds of file in `notes/` (`notes/` until one kind of note, 2026-11-28: `areas/notes.md`; read "note" below as "note"), told apart by `kind` in the front matter: none (a note), `index`. `notes/` stays one flat folder: the structure is in the indexes' links alone, so filing a note elsewhere never moves a file or changes a link to it.
- **The top index** is `notes/index.md`, an index like any other under a name no note can take (`free_name` refuses it). It is never a row and never in Unsorted. It is written when its first row is: a new journal has none until its first note. Its page is titled by its file's name, "index", and the header's checklist calls it Top.
- An index's body is read a line at a time. **A row** is a line with a link to a file in `notes/` (`- [Kotor trip](Kotor%20trip.md)`): the line's first such link is the row, and what else the line holds (a list marker, words of mine after the link) is kept. Any other line (a heading, text, a blank line) is mine and kept, and files nothing.
- **The link's form**: `<name>.md`, the file beside it, the name percent-encoded as the agent's page links are: what the app writes and what I'd type. Every index links the same way, so a line can be moved from one to another. It opens in Obsidian and GitHub; in the app, a link's target is read from the folder of the file it is written in (`journalFileOf` is told the folder; today it wants `notes/` in the path). `../notes/<name>.md` is read too.
- The order of an index's rows is the order of its links. This takes the place of `order:` in each note's front matter, which goes.
- A file can be linked from several indexes, from none, and indexes may link each other in a loop. Depth has no limit. Loops are put up with, since a hand edit can always make one; nothing in the app makes one by itself.
- The app enforces one thing: nothing is out of reach. What the top index doesn't lead to shows in Unsorted.

## Unsorted

What a walk from the top index doesn't reach, following each index's rows and passing each file once. It is drawn as a level of its own: an unreached index is one row there and what it links is under it, not beside it. Indexes that only link each other, with no way in, all show. So does an index that links only itself.

Why by the walk and not by "no index links it": two indexes linking each other, neither linked from the top, are each linked by an index and reached from nowhere.

Unsorted's rows are by title, under "Unsorted · N". A note leaves it by being filed (its header's checklist, which lists the top index too). "Add all" beside the heading files every one at the top index's end: for a journal whose notes were never put in order, or a top index deleted.

**The checklist is searched when it is long** (`NoteFiled`'s `query`, `FILED_SEARCH_OVER`; the developer, 2026-12-17, with 33 indexes in a box that shows nine rows): over more than eight indexes it opens with a field at its top, "Find an index", which stays while the list scrolls. What matches every word typed is listed where it is in the tree, under the indexes that lead to it, which are muted (flat at first; the developer the same day: "I want the result index to show the full hierarchy"); Enter files the note in the first match (or takes it out), Esc closes the list. With nothing found, "New index" starts with the words typed as its name. No field over a list the box shows whole, and it isn't focused on a phone, where it would raise the keyboard over the list.

## In the app

- **The pane** draws the top index, then Unsorted, then Archived, folded as today. A click on a note opens its page, as today. A click on an index drills in: the pane's rows become that index's, with a row back at the top. Back follows the way I came, not a parent, since a file may have several. A house at the end of the back row goes straight to the top index from any depth (the developer, 2026-11-16).
- **A row is drawn from the file it links**, not from the link's words: title, colour, the count waiting in New with its age colour and "full". An index's row has a chevron and, when a note below it has logs waiting, a dot, in the warning colour when one of them is stale (the developer, 2026-11-14: a dot, not the number of such notes, which read as a count of logs beside the notes' own; how many is in its tooltip): worked out as the pane is drawn, each note counted once and a loop walked once, never written in the index. The tab's own count stays flat over all notes.
- **Where else a row is** (the developer, 2026-11-16: now that a file has several parents, a row alone doesn't say what else holds it): a row of the index shown whose file is in another index too has a small icon by its title (`AlsoIn`), nothing when it is in this one alone. A click on it opens a line under the row, "Also in Tech › LLMs, Top": every other index holding it, each by the shortest way down from the top (`otherWays`, by `trailTo`; the top index is "Top", an index the top doesn't lead to is named alone). A click on a way shows that index in the pane. One line is open at a time; it closes with a second click, a drag of the row, or the pane showing another index. Not on Unsorted's rows, the archived, or the filter's, which say their indexes already. The ways are one for each parent, not every route: a parent that is itself in two indexes has its own icon on its row. The icon sits inside the row's button, so it is a span acting as a button, its click kept from opening the row. Rejected: a button of its own at the row's end, which is far from the title and puts the counts of logs out of their column.
- **Archived** stays one flat fold at the first level's end, whatever index a note is in: it is the way to an archived note's Unarchive and Delete. An archived note's rows aren't drawn in its indexes; its links stay, so taking it out of the archive puts it back where it was.
- **Making one**: the pane's own "New note" and "New index" link what they make at the end of the index the pane shows. "New note" is a button, "+ Note" in the accent (until 2026-12-25 a muted page with a plus, which the developer found said nothing), at the end of the filter's line; "New index" is a faint folder with a plus on the list's last line, beside the pen (the developer, 2026-11-29: side by side at the top, a bare + and a folder didn't say what each made, and the two looked a pair though an index is made far less often). A note made anywhere else (a log's →N, "Start a note from this…", the agent) lands in Unsorted: where the pane was last left is no choice of mine.
- **Filing**: a note's header says the indexes it is in, with a checklist of indexes to add it to or take it out of, the top index among them. The list is the pane's own shape: the top's indexes in its order, each index's own under it, a step in, so one that sits inside another reads so without a path in its name (the developer, 2026-11-14). "New index" at the list's end takes a name and makes that index at the top of the pane with the note in it (the developer, 2026-11-14: expected from the note's page). Out of its last index, a note is in Unsorted; that is not archiving or deleting it.
- **The filter** (the developer, 2026-11-14): a field at the pane's top. As I type, the rows become every note and index whose title holds those words, whatever index it is in or none, the archived last and muted; a row says the indexes it is in. A click opens it, an index drilling in. Emptied, the pane is where it was. It is for a note whose name I know; the indexes are for looking. Titles only: what a note holds is the search view's.
- **Where the pane is** (the indexes drilled into) is kept while the app runs, across the pane's tabs; a start opens at the top. An index that is gone falls back to the one before it.
- **A click on the Notes tab opens the first note the pane lists** in the index it shows, then under Unsorted at the top; indexes are passed over, and nothing opens where it lists none (`firstNoteShown` in `NoteList.tsx`). Until 2026-11-14 it opened the first note of the journal's files, which the pane stopped following when indexes came (the developer's finding).
- **Reordering** is within the index shown, by the handle (Reorder on the phone), as today; it rewrites that index's lines.
- **By hand**: an index opens as a note in the editor too, the same file in a second view, to reorder, delete or annotate lines. The pane follows the file at each save. The way there is a small pen icon at the end of the list, for the index shown, the top one or any other (the developer, 2026-11-14: one place at every level; first on the back row inside an index). The page says "index" by its title and has no Archive.
- **Deleting an index**: Delete… on its page, on the header's row in plain sight, so the pen and then Delete (the developer, 2026-11-14: first under the page's fold, four steps; a bin on the pane's back row was tried and taken out the same day). It asks first, saying its notes stay; the file goes to the trash as a note's does. Not the top index. On a phone the header's row is under the fold, as for a note.

## The graph

Every index, note and note as one picture (the developer, 2026-11-15, after Obsidian's graph; TI-7): the top index in the middle, an index a node, a note a leaf, an edge for each row of an index. A file in two indexes has two edges, a loop is a cycle, and what no index links floats loose with no edge: Unsorted, with no heading for it. Archived notes and links to files that are gone draw nothing, as in the pane.

- **The way in** is a small faint button at the left of the pen's line, under the list at the top index only (the developer, 2026-11-15: first at every level, where it read as the graph of the index shown), on the phone too.
- **It lies over the page**, the pane staying beside it, and is always the whole journal, whatever index the pane shows. Esc or its × closes it; so does any page opening. On a phone, where the pane lies over the page, the pane closes as the graph opens and comes back over it when an index is tapped; the back button closes the pane first, then the graph. Nothing lights on a phone (no pointing), and notes are named once zoomed in.
- **A click** on a note or note opens its page, the graph closing; on an index, the pane shows that index (the shortest way down from the top, `trailTo`) and the graph stays.
- **A node's look**: a note in its colour, a note muted, an index larger and always named, the top in the accent; a ring for logs waiting in New, in the warning colour once one is stale; the note open behind it outlined. Notes are named in a small graph (40 nodes or fewer), past that when zoomed in or pointed at.
- **Moving**: a drag on the background pans, the wheel or a two-finger scroll zooms towards the pointer (a touchpad pinch on the desktop was the webview's own and enlarged the whole app, so it is turned off app-wide: `no_pinch_zoom`, and `progress.md`, Open problems), a double click on the background fits it again; on a phone one finger pans and two pinch; a node dragged takes its neighbours along and is let go where the forces put it. Pointing at a node lights it and what it is linked to.
- **Nothing is stored**: no positions, no file. Where a node sits is worked out at each open, from the same start, so the same journal draws the same picture. While it is open, a change to the shape (a note filed, an index made) moves what it must and leaves the rest; a count or a title changing moves nothing.

Built in `src/NoteGraph.tsx`: `graphOf` reads the nodes and edges from what the pane already has (no command of its own), `d3-force` settles them, and React draws SVG, panned and zoomed by its `viewBox`.

- **The layout is in the webview, by `d3-force`**, though logic goes in Rust where either would do. Rejected: placing the nodes in Rust. A dragged node pushes the others every frame, which would be a call to Rust a frame; and a layout worked out once in Rust has no drag. Also rejected: a graph library that draws too (Cytoscape, sigma), far more than a few hundred nodes need; `d3-force` is only the physics.
- **An index pushes harder and sits further off than a leaf** (the developer's screenshot, 2026-11-15: with one strength and one edge length for all, an index of 140 imported notes took half the picture and the indexes under the top lay on each other's names). Edges between two indexes rest at 95, an index to a leaf at 26; an index repels sixteen times as hard as a leaf. Checked on a made-up journal of the same shape, drawn to a file.
- **A click on a node is the pointer pressed and lifted in one place, not `onClick`; the layout drawn is kept outside `useMemo`** (the developer, 2026-11-15: on the desktop no click opened a note and no node could be dragged, and on the phone both worked). The drawing takes hold of the pointer at the press, so a drag goes on past its edge, and a mouse's click then goes to the drawing and not the node; a touch's doesn't. And the dev build's StrictMode works a layout out twice and keeps one: the drag stepped the other. The second is covered by a test; the first is by reading, not seen in the desktop's webview.
- **SVG, not a canvas**: a node is an element, so a click, a tooltip and a test reach it as any button. A canvas matters from some thousands of nodes.
- **Edges are the indexes' rows only.** Links between note documents, which Obsidian's graph draws, are left for later (`epics/done/topic-indexes.md`, Open questions).

## Links, forward and back

Only the forward link is stored: the line in an index. Where a note is filed (its header's "In: Tech, Work") is worked out from the link index in core (`links.rs`, epic `links.md`, LINK-8: an index's rows are its links to notes, every link on a line; until 2026-12-03 each line's first, read from the files at each look), as Obsidian works out backlinks. One stored copy can't fall out of step when I edit a file by hand, another device syncs or the agent writes.

What keeps the forward links good:

| What happens | The links |
|---|---|
| A note is renamed | Nothing: a rename sets `title:` and the file keeps its name (`areas/notes.md`, Title and Delete), and rows are drawn from the file |
| A note is archived | Kept; its rows aren't drawn |
| A note is deleted | Its link is taken out of every index in the same step, so a later note of the same name doesn't turn up where the old one was |
| An index is deleted | Its link is taken out of the indexes holding it; what was only in it is in Unsorted |
| A link to a file that isn't there (a hand edit, a sync) | No row, or a muted one; the file is left as I wrote it |

## When a file is off

There is no invalid index, only lines the pane doesn't draw.

- A link that doesn't read as one, or names a file that isn't there: no row. Its note shows in Unsorted, so a slip moves a note there and never loses it.
- The same file linked twice: one row, at the first. Two devices moving the same row leave this, since a sync keeps both sides' lines.
- When the app changes an index (a reorder, the header's checklist) it changes only the lines it adds, moves or removes. Lines it doesn't read stay where they are.
- A `kind` the app doesn't know (`indx`) is no note: the file is left alone as a note is, by the app and the pod, so a slip in the front matter can't have the pod route to an index or summarize it (`notes::meta`: any `kind` sets `note`). `kind` lost altogether makes a note; nothing can tell.
- The top index missing or unreadable: everything is in Unsorted, by name. It is written again when I next file something in it.
- An index open as a note says, only when it is so, how many lines hold a link and give no row.

## Sync

An index syncs and merges line by line, as any file in `notes/`. The top index also merges without a base (`merge::merges_without_base`), as a reminder list two devices each made: both are taken to have started from a new index, so the front matter isn't doubled (`merge::merge`). Changes to the same line on two devices wait as a conflict, which only the editor shows: the pane marks an index that has changes to review (its pen icon in the warning colour, on its row too), and the mark opens it as a note.

## The pod

An index is a note to the pod: never routed to, merged, summarized or answered, and its links give no dots on a day. The →N menu and search stay flat over all notes, whatever the indexes say; the agent's `list_notes` does too unless it names an index (2026-11-30: then only the notes filed there and under it). An index itself is in none of them: search by words and by meaning leave it out (`search/more.rs`), and the pane's filter is what finds one.

**The agent files when asked** (the developer, 2026-11-14; `pod/src/agent/tools/indexes.rs`, in the notes guide): `list_indexes` (the top, each index and what it holds, Unsorted), `file_in_index` (a link at an index's end, or `remove`), `create_index` (empty, linked in another or at the top). Each lands at once, as the header's checklist does, and keeps its undo. Its result gives the links of what it touched, the index too (the developer's screenshot, 2026-11-14: the notes moved were links in the reply, the index plain words). **A link to an index** (`notes/<name>.md`, in a reply or any text) opens the pane on that index, as a click on its row does, the page staying (`openFileLink` in `App.tsx`). It doesn't file by itself: a note it makes lands in Unsorted unless I said where. **An index is looked up among the indexes only**, and anything by its title before its file's name (`find_index`, `find`; the developer's finding, 2026-11-19): a file keeps its name when its title changes, so the note `Sourdough`, titled "Sourdough Overview", stood in front of the index titled "Sourdough" (its file `Sourdough 2`), and filing in "Sourdough" was refused as naming a note.

## How it is built

- **The text** (`core/src/indexes.rs`, pure): `rows` (a line's first link to a file of `notes/`, each file once), `with_row`, `without_row`, `reordered` (the rows' lines change places among the lines rows are on, so a heading stays put), `unread`, and `pane`: from every file, each index's rows and what waits below it, and Unsorted.
- **The files** (`core/src/journal.rs`): `Journal::pane`, `file_in_index`, `take_out_of_index`, `move_in_index` (places counted among the rows drawn; an archived note's row keeps its own), `create_index`, `delete_index`; `delete_note` unlinks. `Journal::notes` leaves indexes out, so whatever lists notes, in the app or on the pod, never meets one; `free_name` counts their names as taken, and `index` always.
- **The app**: the commands `notes_pane`, `create_index`, `file_in_index`, `move_in_index`, `delete_index` (`src-tauri/src/lib.rs`); the pane in `src/NoteList.tsx` (`NoteList`, `IndexRow`, `NoteFiled` for the header's checklist), given the indexes as Rust reckoned them and keeping only where it is drilled in. A link `X.md` in a file of `notes/` opens the file beside it (`journalFileOf(target, inNotes)` in `src/memory.ts`; a bare date stays a day).
- **The filter** is the page's own: titles are in hand already, so it asks Rust nothing (`titleMatches`). **One line of controls, the same at every level** (the developer's screenshot, 2026-11-14: the filter, "New note" and the back row were three lines alike, each an icon and words, with the icons at the right not in a column): the filter's field, then "+" (New note, in the index shown) and the folder with a plus (New index), and on a phone Reorder. Under it, inside an index, the back row with the pen. The small buttons are one size, so they stand in a column at the right, and a note's dot sits in a slot as wide as an icon, so every title starts in one column.
- **A journal from before** (`Journal::convert_order`, run as the pane is read): with no top index and a note that has `order:`, the top index is written from the order the tab showed and `order:` taken out of every file. It can't run twice: nothing has `order:` after. To delete once My Journal and the test journal have been opened: `convert_order`, `Meta::order`.

## Decisions

- **An index opens in the pane, not as a page in the main area** (the developer, 2026-11-14: the phone). Browsing never replaces the page being read, the rest of an index stays in view beside the note opened from it, and one list in place of another is what a phone does. Rejected: a page whose links I follow, as in Obsidian. It needs almost nothing new, but each level replaces what I was reading, the pane doesn't show where I am, and the app remembers one way back, not a trail.
- **Back links are worked out, not stored.** Rejected: a list of its indexes in each note's front matter, wrong after any hand edit, sync or change by the agent.
- **A kind of its own, `kind: index`.** Rejected: any note that holds links acting as one. The pane has to know whether a click drills in or opens a page, and guessing from the content misreads a short note that is a list of links.
- **A flat folder, the structure in links.** Rejected: subfolders of `notes/`. A file has one folder, so a note couldn't be in two places, and moving it would change its path, which is its name to sync, its chat and every link to it.

From the review, 2026-11-14 (the developer agreed to the name, the link, Unsorted for a note made away from the pane, and no dragging):

- **The top index is `notes/index.md`, a file in `notes/` under a kept name.** Rejected: `index.md` at the journal's root. Its links would be `notes/<name>.md`, the form the app opens today, no name would be taken from notes, and it is where Obsidian has a home note; but every other index is in `notes/` and links differently, so a line moved by hand between the top index and another would break, sync needs a path rule for it, the editor a second way to open it, and it stops being an index like any other. Also rejected: a name no note could have (a leading `.` or `@`), which `notes::is_name` and sync refuse.
- **The short link, `<name>.md`, is what the app writes.** Rejected: `../notes/<name>.md`, out of the folder and back in, which opens in the app with no change to it but reads oddly in a file that is mine to edit.
- **No guard on the `kind` line.** As first designed, it was guarded in the editor as a day's markers are; the editor never shows a note file's front matter, and a guard can't reach a hand edit in another app. An unknown `kind` being no note covers the slip that can be covered.
- **A note made away from the pane lands in Unsorted.** Rejected: the index the pane shows, for every way of making one. The pane may be closed, or left inside an index days ago.
- **No dragging a row onto an index's row, for now.** The reorder drag makes rows give way as it passes, so "onto" and "between" are one gesture, hardest on a phone, and it reaches only the indexes in the list shown. Filing is the header's checklist.
- **An index's count is worked out, not kept** (the developer, 2026-11-14): nothing but links is written in an index.
- **`order:` goes in one step.** My journals are converted once (the top index written from the order shown, `order:` taken out), with no fallback to it; the conversion is the only code left that reads `order:`.
- **The agent's filing stands alone, as a reminder does.** Rejected: counting it as a change to my notes, which sends a second one in an answer to a workflow's plan. Filing three notes isn't a task to approve step by step, and a link in an index changes no note.
- **Indexes are left out where notes are listed, not told apart everywhere.** Rejected: a kind in place of `note: bool` in every reader (about fifty places). `Journal::notes` is the one place the pod and the app list notes from, and an index reads as a note to anything that opens its file by name.

## Not decided

In `epics/done/topic-indexes.md`, Open questions.
