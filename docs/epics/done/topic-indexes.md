# Epic: Topic indexes

Status: **done** (2026-11-21, the developer). Was: **built 2026-11-14** (TI-7, the graph, 2026-11-15), every story, covered by tests; to try by hand (`to-try.md`). The design and the decisions behind it: `areas/indexes.md`. Use case: `use-cases.md`, Next, "Find a topic among a hundred".

## Goal

With a hundred topics I reach any of them in a few clicks or taps, without scrolling a long list: the Topics pane shows a few indexes, an index shows its topics and further indexes, and I arrange them as I like. The app enforces no structure beyond the pane being the top index and nothing being out of reach.

What the stories give is the means to arrange. The goal is met only once the topics are filed, which is by hand, one topic at a time, or by asking the agent (TI-5).

## Shape

- A filter at the pane's top narrows it to the titles that match what I type, over every index.
- An index is a markdown file in `topics/`, `kind: index`, whose body is links to topics, notes and other indexes, a row a line.
- The pane draws the top index, `topics/index.md`; a click on an index drills in.
- A file can be in several indexes or none; what the top index doesn't lead to shows in Unsorted.
- Only the links in indexes are stored; where a topic is filed is worked out from them.

## Out of scope

- The agent filing by itself the topics it makes, or proposing a regrouping (Open questions). Filing when I ask is TI-5.
- The router or the agent's search reading the indexes to narrow down (the Karpathy `index.md` use, `epics/done/topics-by-content.md`): they stay flat over all topics.
- Type-to-filter in the →T menu, needed at a hundred topics whatever the pane does.
- A topic picker in the editor (`[[` to insert a link): `use-cases.md`, Backlog.
- Subfolders of `topics/`.
- Dragging a row onto an index's row to file it (`areas/indexes.md`, Decisions).

## Stories

One per journey. All built 2026-11-14; what differs from the story as written is noted under it.

### TI-1 The pane is a file

The Topics pane is drawn from the top index: its rows are the file's links, in the file's order. Reordering in the pane (the handle, Reorder on the phone) rewrites the file. "New topic" in the pane links the topic at the top index's end; a topic made from a log's →T or by the agent isn't linked. What the top index doesn't reach shows under Unsorted, by name, then Archived as today. My journals are converted once: the top index written from the order shown, `order:` taken out of every topic, and the code for `order:` removed (`Meta::order`, `Journal::move_topic`'s numbering, the sort in `Journal::topics`).

Done when: after the conversion My Journal and the test journal show their topics in the order they had, and no topic has `order:`; after a reorder the file holds the rows in the order shown; a new journal's first topic writes the top index; a topic made from a log's →T shows in Unsorted; the top index deleted by hand gives every topic in Unsorted, and filing one writes it again; a top index made on two devices before a sync merges to one file with both devices' rows; covered by tests.

Built. The conversion runs as the pane is first read, in the app, not as a step of mine: `Journal::convert_order`, which is all that still reads `order:` (to delete once both journals are converted). "Add all" beside Unsorted's heading files everything there at the top's end. Tests: `core/src/journal.rs` (the pane, the conversion), `core/src/merge.rs` (two devices), `src/topicindexes.test.tsx`, `src/topicorder.test.tsx`.

### TI-2 An index, and drilling into it

"New index" beside "New topic" makes a `kind: index` file and links it at the end of the index the pane shows. A click on an index's row shows its rows in the pane, with a row back; an index in an index goes a level further, and back follows the way I came. Rows are drawn from the files they link (title, colour, the count waiting in New), an index's with a chevron and the number of topics below it with logs waiting (in the warning colour when one is stale), worked out as the pane is drawn and never written in the index. Unsorted is what a walk from the top index doesn't reach, an unreached index one row with its rows under it. The pod treats an index as a note; `list_topics` and the →T menu leave it out; a `kind` the app doesn't know is no topic.


Done when: three levels down and back up again, on the desktop and the phone; a topic opened from an index leaves the pane on that index; two indexes linking each other don't hang anything, and with no way in from the top both show in Unsorted; a topic with logs waiting two levels down counts on the rows above it at each level, once though two indexes hold it, and no index file changes when the count does; the pod never routes to, merges, summarizes or answers an index, nor a file with `kind: indx`; covered by tests.

Built. Not as planned: no kind in place of `note: bool`; `Journal::topics` leaves indexes out at the source, and any `kind` reads as a note (`areas/indexes.md`, Decisions). Not tried on the phone. Tests: `core/src/indexes.rs`, `src/topicindexes.test.tsx`, `pod/tests/agent.rs` (`an_index_or_an_unknown_kind_is_never_routed_to_or_merged`).

### TI-3 Filing a topic

A topic's header says the indexes it is in and opens a checklist of indexes, the top index among them: ticking adds its link at that index's end, unticking removes it, so a topic can be in several. "New topic" inside an index links the topic there. Out of its last index, a topic shows in Unsorted. An archived topic is reached from the Archived fold, whatever index holds it.

Done when: a topic added to a second index shows in both and its header names both; taken out of both, it is in Unsorted and still opens; a topic in Unsorted ticked into the top index is at its end; an archived topic's rows are gone from every index, it is in Archived, and its rows are back where they were once it is active again; a deleted topic's link is gone from every index, a deleted index's too; covered by tests.

Built: `TopicFiled` on the header's row, always on the desktop and under the fold on a phone. Added after the developer's try: "New index" at the checklist's end, which makes an index at the top with the topic in it. Tests: `core/src/journal.rs`, `src/topicindexes.test.tsx`.

### TI-4 An index edited by hand

An index's row has "Open as a note": the file in the editor, where I reorder, delete and annotate lines, the pane following. A line without a link to a file in `topics/` is no row and is kept as written; the app changes only the lines it adds, moves or removes. The app writes `X.md` and opens it from the note; `../topics/X.md` is read too. While some lines hold a link and give no row, the note says how many. An index with a sync's changes to review is marked in the pane.

Done when: a link broken by hand drops its row and its topic shows in Unsorted; a heading and a line of text in an index survive a reorder in the pane, in place; words after a row's link survive it too; the same topic linked twice is one row; a row typed as `- [X](../topics/X.md)` is drawn; a click on `[X](X.md)` in the note opens the topic; nothing shows above an index with no such lines; an index changed on the same line on two devices is marked, and opens with the change to accept or reject; covered by tests.

Built. The way to an index as a note is a pen icon, not a row's menu: at the end of the list, for the index shown. Deleting an index is on that page, under its fold. Covered in Rust (rows, lines kept, both link forms, the count of lines not shown) and for the short link's click (`src/workflows.test.tsx`); the note's line about lines not shown and the conflict's review in the editor are not tested in the page.

### TI-5 The agent files what I ask

Asked in a thread, the agent puts a link to a topic, a note or an index in an index, and takes one out: it can see the indexes, what each holds and where a topic is filed, and make an index. Each change lands as the header's checklist does, at the index's end, and the reply links the page. Not in a topic's chat, as its other topic tools.

Done when: "put Norvik trip under Travel" links it there and the pane shows it; "make an index Trips under Travel and move the two trips into it" leaves the index made, linked in Travel, and each trip in Trips and out of Travel; a topic already there is said to be, and the file isn't changed; asked where a topic is, it names its indexes; lines of mine in the index are kept; covered by tests with a fake model.

Built: `list_indexes`, `file_in_index`, `create_index`, in the topics guide. Filing isn't counted as a change to my topics, so several in one answer need no workflow. Test: `the_agent_files_topics_in_indexes_when_asked` in `pod/tests/agent.rs`. Not tried with the real model.

### TI-6 A topic by its name

A field at the Topics pane's top. Typing in it shows every topic, note and index whose title holds the words typed, in any case and any order, whatever index holds it; the archived come last, muted; once indexes exist, a row says the ones it is in. Enter or a click opens the first or the clicked row, an index drilling in; Escape or emptying the field puts the pane back where it was. On the phone it is one line with the pane's buttons.

Done when: "nor" leaves Norvik trip and nothing that lacks it; a Korean title is found by part of it; a topic three levels down and one in Unsorted are both found; an archived match is last; nothing matching says so in one muted line; the field emptied, the pane shows the index it showed before; covered by tests.

Built. The field is on one line with the pane's buttons ("+" for New topic, the folder for New index), on the desktop and the phone. A found row stays after its topic opens, so the next can be tried. Test: `src/topicindexes.test.tsx`.

### TI-7 Every topic in one graph

A small button at the left of the pen's line, under the pane's list, opens a graph over the page: the top index in the middle, each index a node, each topic and note a leaf, an edge for each line of an index. What no index links floats loose. A click on a topic opens its page; a click on an index shows it in the pane, the graph staying. The graph is moved, zoomed, and a node dragged; pointing at a node lights it and what it is linked to. A topic with logs waiting has a ring. Nothing is stored. On a phone too: one finger pans, two pinch, the back button closes it.

Done when: a topic in two indexes has two edges; two indexes linking each other draw as a loop and hang nothing; an archived topic and a link to a file that is gone draw nothing; the same journal draws the same picture at each open; a topic filed while the graph is open is taken in, the rest staying; Esc and its × close it; covered by tests.

Built 2026-11-15 (the developer's idea, after Obsidian's graph). Tests: `src/topicgraph.test.tsx`. Not seen in the running app: the forces' strengths and the sizes are first guesses.

### TI-8 A row says where else it is

A row of the pane whose topic, note or index is in another index too has a small icon by its title; a click spells out the other indexes under it, each by the way down from the top, and a click on one shows it in the pane.

Done when: a row in one index has no icon; the line names each other index once, by the shortest way; a click on the icon doesn't open the row; covered by tests.

Built 2026-11-16 (the developer's entry in their topic of issues). Tests: `src/topicindexes.test.tsx`, "where else a row is filed". Not seen in the running app.

## Open questions

Left after the build:

- **The agent filing by itself**: should it name an index for a topic it makes, or propose a regrouping for me to approve?
- **Lines that aren't links.** Do headings in an index show as labels between the pane's rows? A line of text under a link, as a row's second line?
- **A link to something outside `topics/`** (a day, a web page): no row, or a plain row that opens it?
- **The link's words after a rename**: left as written (the pane doesn't read them), or brought up to date when the app next writes that file, for other apps' sake?
- **An index's own look**: a colour, a line saying what it covers (mine; the agent writes none).
- **Dragging a row onto an index** to file it, and from Unsorted into the list.
- **The graph's other edges**: links between topic documents, as Obsidian's graph draws, fainter than an index's.
