# Epic: One link index

Status: **designed with the developer, 2026-12-03 (the morning's talk after the 07:53 log's findings); being built from 2026-12-03 evening: LINK-10, LINK-1 to LINK-4 done; LINK-5 done, My Journal converted 2026-12-04 after the pod's deploy; LINK-6 to LINK-9 built by tests.** The decision: `decisions.md`, "Links are one schema"; the use case: `use-cases.md`, "See what a note draws on and what uses it".

## Goal

Links between my logs and notes, and between notes, kept by one simple schema. A link is a markdown link written in the file that makes it: from a note or a day, to a log, a note or a web page. The app works the rest out from the files: what a note draws on (its forward links, shown as Sources) and what uses it (its backlinks, shown as Linked from, and on a log as its N marks). Nothing about links is written into a note but the links in its text.

Today only links from notes to logs are kept, in a `## Sources` list the code writes into each note's file, and every part of the app that asks "what is in this note?" reads the note files again its own way (`notes::in_note`, `cited`, `linked_entries`, `sources`; `search/links.rs`, `note_dots`, `recent_notes`, the proposals). Links between notes are kept nowhere.

## Shape

- **The text is the only record.** A link exists once the content has it. A log waiting in a note's New, put there by me (→N) or by the agent, is a proposal, not a link: no row in Sources or Linked from, no N mark, until a merge or an edit writes its link into the document. New stays in the file, as the proposals waiting for me.
- **One parser in core decides what a link is**: a markdown link outside code blocks; its path resolved from the file's folder (`../2026-12-03.md#01:01` in a note, `notes/X.md` in a day); `%20` decoded; a heading's anchor kept; each marked as a log (a day with an entry's time), a day, a note, or the web. The app, the pod and the MCP server all use it.
- **One index per journal**: each file's forward links. Backlinks are never stored apart: they are the same table read from the target's side, so the two can't disagree. Two queries: `forward(file)` and `back(target)`, each by kind.
- **Kept current file by file**: a file that changes is read again and its forward links replaced; at start, files changed since they were last read, by time or rev, are read again and deleted ones dropped; a missing or older index is built anew. In memory, built when the journal opens, unless measuring shows the start slow (at ten times today's data, a few hundred notes and a few thousand days, reading every file's links should take well under a second). On each device and on the pod, from its own copy, as search's index is: never synced, never written into a file.
- **What the index replaces**: `notes::in_note`, `cited`, `linked_entries`, `sources` as readers of "what is in a note", and the file scans of `search/links.rs`, `Journal::note_dots`, `Journal::recent_notes`, the router and the proposals.
- **Shown on a note's page as two folded sections at the document's end**, drawn by the app: Sources (logs, notes, pages, each with the icon a link already has: a notebook, layers, a globe) and Linked from (notes and days). A click opens one; a Sources row of a log keeps its X, which takes the log out.
- **On a day**: a log's N marks are the notes that link it. The →N menu ticks those alone and says nothing of proposals; adding a log already waiting in a note's New leaves it the one row it was.
- **Indexes are notes of links**: an index's rows are its forward links; a note's "In Top · Trips" in the pane is its backlinks from indexes; Unsorted is the active notes no index links; the graph draws the whole index, a note's links to notes too.

## What it overrides of `epics/proposals.md`

This epic continues `epics/proposals.md` (2026-12-02; `epics/backlinks.md` until LINK-10) and wins where they differ (the developer, 2026-12-03: "I don't mind if that override the last night's implementation as long as there is no remaining inconsistencies after rewriting"). Each difference has a story that rewrites the code and the docs:

- **A log in New is a proposal, mine or the agent's, never a fact.** `proposals.md` made a kept log "a finished thing, a backlink the agent and I can trace", with Keep as a state between proposed and merged. Here a log is in a note once its text links it; "kept" is no state (LINK-4).
- **Search follows links alone.** "Search by what my notes hold" (`core/src/search/links.rs`, `<kept_not_merged>`, `in_notes`) counted New as in the note, its rows' lines as a log's words (LINK-3; its quality measured again).
- **A row's line lives in New alone.** BL-1 carried it into Sources by a merge; with Sources drawn from the text, a merged log has the link's words (LINK-5).
- **No N mark for a log in New** (LINK-7).
- **"Backlink" is the link seen from its target**; the agent's matches are proposals (LINK-10).

Left as built: the nightly matching, the working set, the proposals file, the week's sweep of New, Recent (a log put in New still counts as activity on the note: it says how recently I used it, not what it links).

## Not in this epic

- Links between days on a log (a log linked from another day by Copy link): a log's N marks stay notes alone. The index has them, for later.
- Unlinked mentions (a note's title in another file's text without a link), and the `[[` picker (`use-cases.md`, Backlog).
- Rewriting links when a day's entries are merged (a link to the later entry stops matching, as today); the index can find them later.

## Questions, as settled

1. **Search and proposals: decided 2026-12-03, search follows links alone** (the developer: "Proposal is not a fact and should not be included in the search"). Today a log waiting in a note's New is found by the note's name and the agent's search says `in_notes` for it (`core/src/search/links.rs`, from `epics/proposals.md`); New's rows, the agent's unconfirmed matches among them, are proposals, so neither stays. The agent still reads them, marked as proposals, in `read_note` (LINK-2, LINK-3).
2. **"Backlink" names two things: decided 2026-12-03, the agent's matches are proposals** (the developer: this epic overrides `proposals.md`). The code already calls them so (`proposals.rs`, `Proposal`); its comments, a log line, a test's name and the docs say backlinks (LINK-10).
3. **Which web links are sources: decided 2026-12-03, every one** the document has, a map's link in passing listed with the rest (the developer: "both"); nothing judges which counts.
4. **Linked from and indexes: decided 2026-12-03, notes and days alone**: a note's page doesn't list the indexes it is filed in, which the pane already shows ("In Work").
5. **A link to a note's heading: decided 2026-12-03** (`B.md#section`): a link to B, in B's Linked from; its anchor kept, so a click opens the heading.

## Stories

### LINK-1 The link index

`core/src/links.rs`: the parser, the index and its two queries, kept current from file changes and built at a journal's open.

Done when: the parser's tests pass for a link in a code block (none), a log from `notes/` and from a day, a day without a time, a note with `%20`, a heading's anchor, a web page; and a test of random edits, deletions and new files holds, after each, that every file's forward links are a fresh parse of it and that `back` is `forward` turned round.

**Done 2026-12-03.** `core/src/links.rs`: `parse(path, text)`, `Links` (`forward`, `back`, `file`, `files`, `catch_up`), held by `Journal` (`Journal::links`, shared by its copies). Chosen while building: the index is caught up from the files' stamps (time, size, inode) before each question rather than told of each write, so a sync's write, the pod's store and another editor are seen alike; on My Journal (279 files, 1,757 links) a build took 13.5 ms, a catch-up 0.4 ms, `back` of a day 28 µs. A code span (`` `[a](b)` ``) is code too, so the mirrored docs' examples aren't links; an image isn't a link; a reminder list or an attachment is none of the four kinds and is left out; a day linked from a note without `../` (merges wrote them so until 2026-11-19) is read from the root. A note's Sources list is left out of its links until LINK-5 takes it out of the files.

### LINK-2 The agent reads links

The pod's note tools and the MCP server's read the index (`pod/src/agent/tools/notes.rs`, `search.rs`; `mcp/src`):

- `read_note`: `<proposed>` (New's rows, renamed from `<new>` so the model reads them as proposals), `<document>`, `<sources>` (its forward links, each marked as a log, a note or a page, with its words), `<linked_from>` (the notes and days linking it, by title).
- `list_notes`: "(12 logs, linked from 2, changed …)", counted from the index, not from `## Sources` rows.
- `search`: a day's result says `in_notes` for the notes that link it; a note's result adds what links it; `<kept_not_merged>` becomes `<proposed>`.
- `set_note` archiving a note says what links it ("Linked from 3 notes"), so the agent can tell me.
- The notes skill says what Sources, Linked from and a proposal are.

Done when: one journal, a note linking a log, a note and a page, linked from another note, with a log proposed in its New: `read_note` puts each in its place on the pod and through MCP alike, `list_notes` counts them, `search` gives `in_notes` for the linked log and not the proposed one.

**Done 2026-12-03.** `Links::of_note` (`NoteLinks`: Sources, Linked from, `logs`, `linked_from_words`, `tagged`) and `notes::proposed_tagged` in core, so the pod and the MCP server say them alike. Tests: `it_knows_my_notes_starts_one_and_adds_a_thread_when_asked` and `it_searches_my_notes_and_shows_its_tools_at_work` (pod), `a_note_is_read_by_its_title_…_its_proposals_and_links_apart` (MCP). Chosen while building: through MCP the document comes first, as before, and the three parts after a blank line, so `edit_note`'s text stays the document's; a link's target is from the journal's root (`notes/B.md`, `2026-12-03.md#01:01`), as a day writes it; `list_notes` says "linked from N" (notes and days) and "N logs proposed in New"; `set_note` archiving adds "Linked from 3 notes: tell me so"; a note found by search carries `linked_from="…"`.

### LINK-3 Search follows links

Search's words for a log take in the titles of the notes that link it (and no longer a proposal's line, under open question 1), read from the index; search's own index is updated when a log's links change, so a log linked in a note is found by the note's name at the next search.

Done when: a log that never says "sourdough", linked in the note Sourdough, is found by "sourdough" on the device and on the pod; the same log only proposed in Sourdough's New is not; unlinked, it is no longer found by it.

**Done 2026-12-03.** `search::links::Links::from_index`; the search index catches up the link index (the journal's own on the pod and through MCP, `with_link_index`; one of its own in the app) and reads a day again when the notes linking its logs change. Test: `a_log_a_note_links_is_found_by_the_notes_title_and_not_one_only_proposed`. The quality measure asks by the note's title alone (a link has no line). My Journal, 2026-12-03, 85 logs linked by notes: by their own words a log was the first result for its note's title 20% of the time, in the first five 49%, in twenty 61%; with the notes' words 27%, 78%, 96% (2026-12-02, with New counted: 90 logs, 20/44/57% and 28/73/91%).

### LINK-4 The routines and the tools that act on links

`add_to_note`, `remove_from_note`, the router (`look`, `route_now`), the nightly proposals and the summary routine ask the index:

- A log a note links: `add_to_note` and Route now say it is in the document (an update offered if its thread grew); the router and the proposals pass it.
- A log in a note's New: adding it again leaves the one row, nothing said.
- `remove_from_note`: a proposal leaves New; a linked log is taken out of the document, as now.
- The summary routine's "anything to say" goes by the document's links and New.

Done when: each of those cases is a test on the pod.

**Done 2026-12-03.** In core, `notes::cited` and `linked_entries` read through the one parser (`links::parse`, `links::in_text`), so a link in a code span is no citation either; `in_note` is `linked_or_proposed`, named for what it is: what the router, the nightly proposals and `with_new` pass. Route now's `already` is the notes whose document links the log (the menu's "In X already"); a log only in New is judged as before for an update but nothing is said, and the model still sees the note as holding it. `add_to_note` says "in Balcony garden's document already" or "proposed in Balcony garden's New already"; `remove_from_note` takes a log out of the document only if the document links it; the summary routine's corrections and its first line go by New and the document's links. Tests: `route_now_puts_a_thread_in_the_notes_the_agent_finds_or_says_none`, `it_knows_my_notes_starts_one_and_adds_a_thread_when_asked`, `it_splits_a_note_with_its_tools_and_the_removal_waits_for_me`, the summaries' unit tests.

### LINK-5 No Sources in the file

Merge, `edit_note`, `move_content` and a take-out stop writing `## Sources`; a merge's updates come from the note's forward links to logs. One conversion takes `## Sources` out of every note of My Journal and the test journal, keeping a line of mine found under it (as `with_merged` moves one above the list), and the code that kept the list goes: `with_merged`'s Sources part, `with_sources_filed`, `file_sources`, the Sources pruning in `settle_moves`, `split_sources`'s callers, `src/sources.ts`'s widget.

**The conversion writes my notes in My Journal, which I write in while the app runs: stop and ask me before running it on My Journal**, and read each note again right before writing it (the test journal first).

Done when: a merge, an edit from a log's thread, a move and a take-out leave no `## Sources` in the file and the document's links as they were; the conversion run twice changes nothing the second time; `grep -r "## Sources"` finds only tests of the conversion.

**Done 2026-12-04.** `with_merged` writes New and the document only; `with_sources_filed`, the pod's `file_sources`, the Sources upkeep in `settle_moves`, `split_sources`, `sources` and `logs` are gone; the prompts no longer mention the list. The conversion was `core/examples/drop_sources.rs` (`notes::without_sources_list`; each note read again right before it is written; a copy of a doc and an index left alone). There is no test journal on this computer any more, so it ran first on a copy of My Journal's notes: 36 of 230 notes changed, 195 lines taken out (the headings, their blank lines and 87 rows, 2 of them for logs no document line linked), nothing added, no line of mine under a list; run again, nothing. Then on My Journal itself the developer's word (2026-12-03, night: "you can convert, just make sure you test with the test journal before"): the same 36. **Within a minute the hosted pod, on its image from before, filed a Sources list into all 36 again** (its sweep, `file_sources`, writes one into any note that links a log), so My Journal has them still, their rows named by the link's words now. The new code reads such a list as more links of the document (the same targets, so nothing doubles). **Finished 2026-12-04** at the developer's word ("deploy"): the pod deployed, the conversion run on My Journal again, 35 of 230 notes changed, nothing of mine under a list; two and a half minutes later no note had a list again. The example and `notes::without_sources_list` were deleted after. Done when also needs the app's widget gone (LINK-6).

### LINK-6 Sources and Linked from on a note's page

Two folded sections at the document's end, drawn by the app from the index, each hidden when empty: Sources (the icon of its kind, the link's words, the X on a log's row) and Linked from (the note's or day's title). A click opens one, with the way back to the note. The fold kept per section across restarts, as Recent's is.

Done when: a Vitest test renders a note with a linked log, note and page and two notes linking it, folded and unfolded, a click opening each; a note with no links shows neither section.

**Built 2026-12-03, by tests; not yet seen.** `src/NoteLinks.tsx`, the command `note_links` (a day's title formatted in Rust), not on an index (its rows are its links) nor while a new note is first written. **Changed 2026-12-04 at the developer's word** (their screenshot: two folded sections over the comments' line, "three sections vertically is not good"; of two ways shown, a line at the foot or Linked from in the header, they took the line): Sources and Linked from are parts of the note's one foot line, with its comments, "› 2 sources  › linked from 2  › 2 comments · 4d ago"; a part pressed unfolds its list under the line, filled in the text's colour, one at a time, the comments folded, and folded again each time a note opens (the kept folds, `sources_folded` and `linked_from_folded`, went). The thread's editor draws the line while the note has comments (`FootPart` in `entries.ts`), the page without (`NoteFootLine`), ending in "› no comments", which shows the place to write the first. Chosen while building: a chevron on each part rather than dots between them; the X on a log's row right after its words, always shown, muted, none on an archived note's page; a row's icon Lucide's notebook-pen for a log or a day, layers for a note, a globe for the web, as the document marks its links; read again when the note is opened, saved, or a sync or a change touches `notes/`. The old widget, `src/sources.ts` (an X on each row of the file's list), is gone with LINK-5. Tests: `src/notelinks.test.tsx`, the line on the thread in `src/notethreads.test.ts`.

### LINK-7 A log's N marks and the →N menu

`note_dots` and the →N menu's ticks from the index, links alone; a log only in New has no N.

Done when: on a day, a log linked by a note has its N; a log only in a note's New has none and adding it again from →N leaves the one row; merged, the N comes at the next read of the day.

**Done 2026-12-03, by tests.** `Journal::note_dots` reads `back(<day>.md)` from the link index, logs linked from notes that aren't indexes, sorted by the note's title. The →N menu ticks what the dots and Route now's `already` say, so a note the agent just put the log in is said above ("Added to X (Undo)") and not ticked. Tests: `notes_are_made_read_and_written_with_their_front_matter_kept` (core), `src/notemenu.test.tsx`.

### LINK-8 Indexes and the graph from the index

The pane's "In …" and "Also in", Unsorted and the graph from backlinks from index notes; the graph draws a note's links to notes too, in a muted line beside the index's.

Done when: the pane's tests (`noteindexes.test.tsx`) and the graph's pass on the index; a note linking another shows an edge between them in the graph.

**Done 2026-12-03, by tests.** `Journal::pane` takes an index's rows from its links to notes in the link index (every link on a line now, where `indexes::rows` took a line's first), and carries `links`, the notes' links to one another (not an index's, not an archived note's); the graph draws those dashed at half strength beside the rows. Tests: `the_pane_reads_rows_and_note_links_from_the_link_index` (core), `src/notegraph.test.tsx`.

### LINK-9 What a deletion would break

Deleting or archiving a note, in the app or by the agent, says how many notes link it ("Linked from 3 notes"), before I confirm.

Done when: the delete box says so for a linked note and not for one nothing links; the agent's `set_note` result does the same.

**Done 2026-12-03, by tests.** The delete box begins "Linked from 3 notes and 1 day: those links will lead nowhere." (`NoteLinks::said`, `deleteMessage`); `set_note` archiving ends "Linked from 1 note: tell me so." Chosen while building: archiving in the app asks nothing, as before (an archived note still opens from a link, so nothing breaks). Tests: `src/notelinks.test.tsx`, `it_knows_my_notes_starts_one_and_adds_a_thread_when_asked`.

### LINK-10 One name for the agent's matches

"Backlink" for the agent's matches becomes "proposal" through the code and the docs in one sweep: the comments ("epic backlinks"), the pod's log line ("proposing …'s backlinks failed"), the test `a_day_that_ended_has_its_backlinks_proposed_to_keep_or_drop`, the area file's "Backlinks the agent proposes", and `epics/backlinks.md` renamed `epics/proposals.md`, its Status saying what this epic changed of it.
Done when: "backlink" is found only where it means a link seen from its target, and in this epic's history of the name.

**Done 2026-12-03.** The epic file is `epics/proposals.md`, "Logs the agent proposes"; the area file's section the same; the test `a_day_that_ended_has_its_logs_proposed_to_keep_or_drop`. Left as written: the old epic's own text under its Status, which says the name was changed.

### LINK-11 Nothing left that says otherwise

The epic's last story: what the docs and the code say agrees with the Shape.

Done when: no area file, epic or comment calls a log in New in a note, kept, a source or a backlink; `in_note`, `cited`, `linked_entries`, `sources` and `<kept_not_merged>` are gone or are the index's; `areas/notes.md` describes New, Sources, Linked from, search and the N marks as built, in one place each; `to-try.md` holds no line that tries what this epic took out ("does its answer use logs kept and not merged" becomes the proposals read as proposals).

## Order

LINK-1, then LINK-2 to LINK-4 (the read side and the routines: nothing in my files changes), then LINK-5 (the files, converted once), then LINK-6 to LINK-9 (the app's views), then LINK-10 and LINK-11. LINK-10 can come first: it changes no behaviour.
