# Epic: Topics

Status: **done** (2026-11-21, the developer). Was: **being built.** Built 2026-11-07: TOP-9, TOP-1 (without the earlier days), TOP-2 (routing and dots), TOP-3's dismissing, TOP-4 (merge, Undo, nightly), TOP-5 (the chat and its write-up), TOP-6, TOP-7 (search, by words and by meaning) and TOP-8 (the agent's skill); built that evening too: Route now (on-demand routing) and updates to merged logs, merged incrementally (`areas/notes.md`); built 2026-11-07, not yet tried: TOP-10 (a topic's format, merge checks, reshape, changes marked) and TOP-11 (routing accuracy: no filter with few topics, headings, the matched posts, Don't route, a decision log); left: tuning on real use; how it works: `areas/notes.md`. Proposed 2026-11-07, drafted from the developer's write-up that day (My Journal, 2026-11-07, the 09:43 thread) and a conversation after it; changed in use since (one view, a plain chat, Clear: see Decisions). Use cases: `use-cases.md`, "Topics" (it grows "Research: dig deeper on a topic" and the topical half of "Notes and tasks" into one feature).

## Goal

My daily log takes everything: reminders, quick photos, things I learn on X or the web, work notes. Most of it I write and forget, and that's fine. A few subjects stay on my mind for weeks, though (a text editor's plugin system, our Port Alder trip in the spring), and I notice them everywhere: on X, while browsing, in other apps, in conversations. I don't want those notes scattered across days.

A topic is a subject I care about now, described narrowly. Logs that fit it find their way to it on their own, and the agent turns them into one readable markdown document, every point linked back to the log it came from. On the topic's page I talk with the agent to dig deeper, and what we find goes into the document. When the subject is over, I archive the topic.

## Out of scope

- Plain notes I write by hand with no routing were out of scope in the draft; they came in as TOP-12 (2026-11-08), a topic with `kind: note`, in the same folder.
- Routing earlier days continuously. Earlier days are searched once, when a topic is made (TOP-1); after that only today and yesterday are routed (yesterday since the 2026-11-08 review).
- Topics across journals or pods, and sharing a topic with someone.
- A notification when a topic gets something new.
- Tasks as topics.

## Shape

### Files

A journal's topics live in its `topics/` folder, synced and stored like the reminder lists and the memory files. One topic is a markdown document plus a folder beside it with the same name, the "folder note" pattern that Obsidian users know:

```
topics/Port Alder trip.md          the document
topics/Port Alder trip/chat.md     the chat on its page, in the day log's format
topics/Port Alder trip/memory.md   what the agent keeps from earlier chats
```

The document:

```markdown
---
description: Our family trip to Port Alder, May 3 to 8
status: active
color: teal
---

## New

- [Guesthouse near the harbour from a friend](../2026-11-08.md#12:40)

## Where we stay

Two nights in the old town, three by the harbour ([the plan](../2026-11-02.md#21:10)) ...

## Sources

- [Port Alder in spring thread on X](../2026-11-05.md#08:15)
```

- **The front matter** holds the description (what routes logs here), the status (`active` or `archived`) and the topic's colour (from the section colours, picked when it is made, changeable on its page). Obsidian shows it as properties.
- **New** lists the logs routed in and not yet merged, as day links (`core/src/daylinks.rs`). The page shows it at the top; the merge empties it.
- **The body is the agent's.** It organizes the topic under its own headings and links every point to its source log. I can edit it by hand too: the merge keeps what I wrote (TOP-4).
- **Sources** lists every merged log, so the document says where it all came from.

Day files are never touched by topics. The dots on today are worked out from the topic files (a log is in a topic when its link is in New or Sources), so routing and dismissing write only the topic file.

### Routing

The pod routes, as the agent runs there (`agent/topics.rs`, a routine per journal, as subtitles and memories are). As built after TOP-11 and the 2026-11-08 review (the draft's 10-minute wait, shortlist by meaning and conversation model were changed in use; how it works now: `areas/notes.md`, Routing):

1. **A thread on today or yesterday, once it has been quiet for 2 minutes** and has posts not yet judged against some topic, goes to the model; code decides that, no call otherwise. The thread is the unit for context, the post for judging: a reply like "after market open?" means nothing alone. Any thread qualifies, mine or the agent's, but one marked "Don't route this thread".
2. **The reasoning model judges**, one call per thread with every active topic (description and headings; those holding the thread marked): which of the posts to judge belong to which topics. A shortlist by meaning comes back only past 15 topics.
3. **A match adds the thread's link to the topic's New**, through the store with the file's rev, as the agent's other writes are, and the posts that matched are kept for its merge.

A log I dismissed from a topic is never routed to it again: the pod keeps those per journal (`topics-dismissed.json` in its data, as `memory-forgotten.json`). A link I delete from the file by hand counts as dismissed.

Without an agent key, or with the skill off, nothing is routed; topics still open and can be edited by hand.

### The topic page

Opened from the Topics tab or a dot on today. The document and the chat share the page (the developer, 2026-11-07, after a first build with a switch between them: "as I'm talking with the agent I want to see the doc in one view"): on a wide window the document on the left and the chat on the right, each scrolling on its own; on a narrow window and the phone the document above the chat, large, with no fold of its own (the developer, 2026-11-07: "just keep the document large"); "Hide the chat" gives it the whole page.

The Document side, from the top:

- **The title and description**, the description muted (a click changes it), with Archive and "Edit as markdown", as a reminder list's header has.
- **New**: each routed log as a row (its day, its first line, a preview on a click as reminders show their context), with an X to dismiss it, and **Merge** for all of them.
- **The document**, read in the editor, its links opening the logs.

The chat is a plain chat (the developer, 2026-11-07, after a first build typed like the log: "the chat does not need a structure here"): messages one after another, a box at the bottom, Enter to send. Underneath it is `chat.md` in the day log's format, so the pod's answering, the streaming and sync's merge by post all apply. Writing it up is asked in the chat (below); Clear is a button over it.

### Two ways into the document

**Merging New** (Merge, or nightly). The agent reads the document, New and the topic's memory, and writes the document again: New folded in and moved to Sources, the whole kept organized, every point keeping its link. It lands directly (the developer, 2026-11-07), and a line on the page says what changed with **Undo**, which puts back the version from before. **Nightly**, at 04:00, the pod merges each active topic with something in New (the developer), unless the topic has `nightly: off`: "Auto merge:" among the topic's fields (the developer, 2026-11-08: a broad topic, Saved posts, where I pick what gets in; at first always on, with no setting).

**Writing up a chat** (the developer, 2026-11-07). When a conversation has found something, the agent asks in the chat whether to write it up, or I ask it to ("write this up"). It drafts the change to the document, and the change shows in the document beside the chat as a diff to confirm, as the agent's suggested edits on today are (`src/conflicts.ts`). Approved, the change is written, and the agent suggests in the chat that I clear it. Rejected, nothing changes. Either way the chat stays until I clear it (the developer, 2026-11-07: clearing is mine, done when a round of talk is over; a long chat costs more, hence the suggestion). Clear keeps what's worth keeping from the chat (open questions, what I liked or ruled out, dead ends) in `memory.md`, compacted, at most 3,000 characters, then empties the chat. The nightly merge never touches the chat: when a chat goes in is mine to decide, since I may drift off mid-chat and come back later.

Both keep **my own edits**: the agent is given what changed in the document by hand since its last write (the document against the version it wrote, kept per topic in the pod's data with the version before, for Undo), and is told to keep it.

### The left pane

Three tabs at the bottom, each an icon over a small word: **Days, Topics, Reminders** (the developer, 2026-11-07). That is Android's bottom-navigation pattern, and it fits the 256px pane: a row of icons with words beside them doesn't ("Reminders" with its count alone is about 100px at phone size). The header keeps the journal's name, search and settings. The pane opens on Days.

The Topics tab lists the active topics, each with its count of New in the accent, "New topic" above them, and the archived topics folded at the end.

## Stories

The epic is large, so each story is one journey of mine. They're built in this order.

### TOP-0 Spike (skipped)

Skipped (the developer, 2026-11-07): My Journal had too few logs on the sample topics for an offline check to say much. The shortlist's cutoff and the confirming prompt are tuned in TOP-2 on real use instead.

### TOP-1 I start a topic

**Status:** Built 2026-11-07, the earlier days and "Start a topic from this" that evening (`earlier` in `pod/src/agent/topics.rs`, their day on a New row saying they're from before, no mark of their own; `TopicMenu`: the edit bar's Topics button or the right-click menu's Topics…, the box opening with the log's first words, not a description drafted by the agent, which reads it as any other); tested (`daylist.test.tsx`, `topics` in core and the pod). Not yet tried by the developer.

From the Topics tab, "New topic" asks for a description in one line. The agent reads it (one call): a narrow one gets a short title and is made at once; a broad one ("family travel") gets two or three narrower suggestions to pick, or I keep mine. The narrower, the better the routing, so the box's placeholder shows a good one ("Our family trip to Port Alder, May 3 to 8").

Once made, the agent searches my earlier days by meaning for logs that fit, confirms them as routing does, and puts them in New marked "from earlier days" (the developer, 2026-11-07), for me to dismiss the wrong ones before merging.

Also from today: "Start a topic from this" on an entry (its menu, and the right-click menu) opens the same box with a description drafted from the entry, which becomes the topic's first log.

Done when: a topic is made from the tab and from an entry, on the desktop and the phone; a broad description gets suggestions; the earlier logs land in New; the file syncs to the other devices.

### TOP-2 My logs find their topics

**Status:** Built 2026-11-07 (`areas/notes.md`, Routing and Dots); tested against the fake model (`pod/tests/agent.rs`) and in the editor (`entries.test.ts`). Misses found in use, for the tuning: 2026-11-07, a release announcement tweet (16:58, with the agent's summary) and the 11:02 thread on the same project's plugins, both shortlisted by meaning for a topic described as tips and workflows for using it day to day, and turned down by the model, which read the description's angle (tips, workflows) rather than its subject. The prompts (routing and earlier days) now match the subject, New being mine to review. The topic's name on a long press on the phone built that evening (the "T"'s menu, `TopicMenu`; right-click on the desktop). Left: tuning on a week of real use.

The routing above, on the pod. A routed log shows a dot in its topic's colour in its entry's header (on any day, since the dots come from the topic files), on both devices (the developer, 2026-11-07: a dot, as the phone's header is short of room). The topic's name is in the tooltip on the desktop and on a long press on the phone; a click opens the topic at that log.

Done when: a log written about a topic gets its dot within about 3 minutes of its last change, on both devices; after a week of real use the cutoff and prompt are tuned, with the misses and false matches I found written down, and a day's routing costs under $0.05; a log matching two topics shows two dots.

### TOP-3 I correct the router

**Status:** Dismissing from New built 2026-11-07 (`TopicNew`; a dismissed log is never routed back, tested on the pod); "// add this to …" built with TOP-8 (a log added so is never routed back either). Built that evening: taking a log out from its Sources row (an X, `src/sources.ts`) and from its "T"'s menu, both taking it out of New, Sources and the document's links (`topics::without_log`); "Add to topic…" on an entry (`TopicMenu`); a log linked in a topic's file counts as routed there, so one added by hand and taken out stays out (`look` in the pod). Not yet tried by the developer.

On the topic page, the X on a New row, or on a source's link in the document's Sources, takes the log out of the topic: its link leaves the file, its dot leaves the log, and it's never routed there again. A wrong dot on today can also be dismissed from the dot itself (its menu). The other way: "// add this to Port Alder" from a thread, or "Add to topic…" on an entry, puts a log in New by hand.

Done when: a dismissed log stays out after its thread grows and after the nightly merge; one added by hand lands in New.

### TOP-4 The topic reads as one document

**Status:** Built 2026-11-07 (`areas/notes.md`, Merge); tested against the fake model. The merge's writing not yet judged on a real topic. Built 2026-11-08, tested, not yet tried: the nightly merge switched off per topic ("Auto merge:" with the topic's fields), and New capped at 10 logs, past which the router puts nothing in it and the agent posts on today that it is full (the developer: ten logs left waiting say the topic is too broad or not worth it; rejected: merging in batches).

The page above (title, New, document), Merge, the nightly merge and Undo. The document is organized by subject, not by date, and every point links to its source.

Done when: merging the Port Alder topic's New gives a document I'd read instead of the logs, with each point linked; my own edit to the document survives the next merge; Undo puts back the version before; the nightly merge runs once for a topic with New and never touches the chat.

### TOP-5 I dig deeper on the page

**Status:** Built 2026-11-07 (`areas/notes.md`, Chat and Write-up), tested against the fake model. Not yet tried: how well the agent offers and drafts a write-up.

The Chat side of the page. The agent answers there with the document, the topic's memory and its skills (the web above all) in its context; it changes nothing in the document until a write-up is confirmed (above).

Done when: I can ask follow-ups on the topic page on both devices, leave and come back to the chat on the other device, and have it written up, confirming the diff in the document; a rejected write-up leaves the chat as it was; the next chat's answers show the agent remembers what the last one ruled out.

### TOP-6 I archive a topic

**Status:** Built 2026-11-07.

Archive in the page's header sets `status: archived`: nothing more is routed to it, it folds into Archived in the tab, its dots stay on old logs, and it stays searchable. Unarchive puts it back.

Done when: an archived topic gets no new logs and comes back with Unarchive.

### TOP-7 Search finds topics and reminders too

**Status:** Built 2026-11-07, by words and then by meaning (`core/src/search/more.rs`, `meaning.rs`, `src/Search.tsx`; `areas/notes.md`, Search); tested (`more.rs`, `meaning.rs`, `search.test.tsx`, `reminderview.test.tsx`, the agent's search in `pod/tests/agent.rs` and `pod/tests/meaning.rs`). Changed in building: topics and reminders are read at each search, not indexed by words; the topics' vectors stay on the pod (Decisions). Not yet tried by the developer.

The search view groups its results under headers: **Topics**, **Days**, **Reminders**, in that order (a topic is the distilled answer; days are its raw material), each with its first few and "more", a group with no hits not shown. Topic documents are indexed by words and by meaning, a heading's section as one unit; reminders by words. The agent's `search_journal` gets topics too.

Done when: a search for "guesthouse" shows the Port Alder topic's section first, then the days, then a reminder about booking it.

### TOP-8 The agent knows my topics

**Status:** Built 2026-11-07 (`pod/skills/topics/SKILL.md`, `pod/src/agent/tools/topics.rs`); tested against the fake model (`pod/tests/agent.rs`). Not yet tried with the real model.

A skill, `topics`, on by default: `list_topics`, `read_topic` (its document and New), `create_topic` (narrowing first in the conversation, as TOP-1 does), and `add_to_topic` (a thread into a topic's New, TOP-3). So "// start a topic on our Port Alder trip" and "// what do we have on the guesthouses so far?" work from any thread on today.

Done when: the agent makes a topic after narrowing it with me, answers from a topic's document, and adds a thread to a topic when asked.

### TOP-9 The left pane gets a third tab

**Status:** Built 2026-11-07; tested (`daylist.test.tsx`). Not yet tried on the Fold.

The tabs above. The phone's pane might need to grow a little for three columns with a count; tried on the Fold.

Done when: Days, Topics and Reminders switch the pane on both devices, the reminders' count still shows, and the developer approves the look.

### TOP-10 I say what my topic's document looks like

**Status:** Built 2026-11-07, not yet tried (approved that day; the developer: there's no merging rule that suits every topic, and the document has to be one I find useful). Tested against the fake model (`pod/tests/agent.rs`) and in Vitest. Known gap: a topic the agent starts in a thread (TOP-8's `create_topic`) gets no format (the default).

A casual topic and a study or a trip want different documents: "Places to eat" is a plain list of restaurants (name, cuisine, address, its map link), a trip an itinerary, a study topic notes by subject. A topic gets a second field beside its description, its **format**: what its document should look like, in my words, one line in the front matter (`format:`, at most 500 characters, as the description). The description says what belongs (the router reads it); the format says how the document is laid out (the merge, the take-out and the chat's write-up read it), kept apart so a format's words ("addresses, map links") don't pull logs in.

- The merge's prompt splits into rules for every topic (each point linked to its log, incremental, my edits kept, no title, New or Sources) and the topic's format; today's layout rules (by subject, short paragraphs and bullets) are the format used when the field is empty.
- Starting a topic, the Format field holds the default (By subject) and a row of templates (Simple list, Places, Trip plan, Research notes, How-tos, Ideas, Project log, Comparison), a pick filling the field to change before the topic is made. At first the agent suggested a format from the description; the developer, 2026-11-08: not reliable in practice, so the templates took its place.
- Changing the format of a topic with a document offers to reshape it once into the new format, landing with Undo as a merge does; without that, only new merges follow it.
- **A merge is checked before it lands**, by code: every log the document linked before is still linked. A merge that drops one lands as the agent's suggestions to approve, change by change, as a write-up does; the logs it used still move to Sources. A tool call written as text never lands (fixed the same day).
- **What changed since I last read the document is marked**, by this device: it keeps the document as I last saw it, and marks the paragraphs that differ when I open the topic, whoever changed them (a merge, the nightly merge, another device); leaving the topic clears the marks.

Done when: a Foodies topic with a list format merges a restaurant log into one list row with its link, a trip topic without a format merges as today, a format changed on a topic with a document reshapes it on my word, the write-up follows the format too, a merge that drops a linked point waits for me, and a merge's new paragraphs are marked when I next open the topic.

Set aside (2026-11-07, the developer: model-driven feedback loops are hard to trust): learning the format from my edits; merging sooner than nightly; evals of the merge with the real model.

### TOP-11 My logs reach the right topics

**Status:** Built 2026-11-07, not yet tried (approved that day; the developer: routing and merging are what the daily log → topic workflow stands on; the most reliable, high-reward changes first). Tested against the fake model (`pod/tests/agent.rs`: the issues-thread case end to end) and in Vitest.

A miss is silent (I never learn a log belonged) and a wrong match costs a tap in New, so the router leans to including when unsure. Gaps found on the first day's routing (the trip 4 of 4 and the plugin system 2 of 2 after the prompt change; the 15:02 issues thread wrongly in Saved posts):

- **No filter by meaning with few topics.** The shortlist (cosine 0.22 against the description alone, the thread cut at the embedding model's 1,500 characters) dropped a thread before the model saw it, to save a call only. Up to 15 active topics, every one goes to the model, as Route now does; past that the shortlist comes back.
- **The router sees each topic's headings**: the document's `##` headings beside its description, which say what the topic has come to cover ("Flights, Hotels, Weather and packing…"), free and visible to me.
- **The replies that matched.** Code numbers the thread's posts; the model answers with the topics and, for each, the numbers of the posts that belong (`{"topics": [{"name": …, "posts": [7]}]}`); numbers outside the thread, or outside those to judge, are dropped. The pod keeps a hash of each post judged, per topic: a thread that grows has only its new posts judged (the earlier ones sent as context), an edited post is judged again. The posts matched are kept per topic (`merged.json`), the merge given the thread's first post and those, and a merged thread comes back as an update only when a new post matches. A log put in by hand, by Route now or from earlier days keeps the whole thread, as before.
- **"Don't route this thread"** in a log's →T menu: a `notopics` flag on the entry's marker, so the router never looks at it (a catch-all thread like my issues list). In the file, so every device and the pod see it.
- **A topic by source, not subject** (a `links:` rule routing by site, built 2026-11-07 and removed the same night: the developer, "One more field just adds complexity", and its label didn't say what it did). Tweets are routed by the model like any log; the issues-thread case it was for is covered by judging posts and "Don't route this thread".
- **A decision log**: `topics-decisions.jsonl` in the journal's pod data, per judgement: the thread, the posts judged, the topics asked, those matched with their posts and the model's reason, and the topics it turned down that were close, with why. Routing by rule is logged too. It changes nothing by itself: it is for finding misses and judging changes.

Done when: the issues thread no longer lands in Saved posts; a thread about a topic's subject in words its document doesn't have yet is routed; a thread that grows has only its new posts judged; and the decision log shows why each log went where it did, or didn't.

Set aside (2026-11-07, the developer: model-driven feedback loops are hard to trust): a summary per topic written by the model (the headings first); examples from my corrections in the router's prompt (the corrections are in the decision log for measuring); an eval set (the decision log first). The first thing to try if the decision log shows the model judging wrong: routing on the conversation model rather than Haiku (routing cost $0.005 of the day's $2.09 on 2026-11-07).

### Review of routing and merging (2026-11-08)

At the developer's wish ("I'm worried that our current implementation is fragile"), the design and the code were reviewed after the first day's use. Kept: judging a thread post by post, only new posts, every topic shown (those holding the thread marked), on the reasoning model. Changed: the router reads yesterday's threads too, with its state pruned instead of reset at midnight; a thread or a new topic's earlier days that can't be judged is tried twice, then left until it changes; the merge sees only the document above Sources; a log taken out forgets the posts it matched; a merge or take-out may change only the lines of the logs it handles (line check), else it waits for approval or changes nothing; a note for one merge. Rejected for now: a merge that returns edits for code to apply instead of the whole document (more robust, but a redesign: taken up if the line check holds too many merges).

### TOP-12 I keep a plain note among my topics

**Status:** Built 2026-11-08, covered by tests, not yet tried (proposed and approved that day; the developer: "I often want to keep the traditional notes where I am only editing the note"); how it works: `areas/notes.md`, Plain notes.

Sometimes I want a note I write by hand, the classic way: no logs routed in, nothing merged, no format, no agent rewriting it. It lives with my topics, since it's the same kind of thing: a document about one subject that I keep for a while. Routing my logs into topics stays the main use. A plain note is the exception, so its controls stay out of sight until I need them (the memory "quiet UI for rare features").

**In the file.** `kind: note` in the front matter. A file without it is a topic, as now, so no existing file changes. Converting a note back to a topic and then to a note again keeps the fields a note doesn't use (`description`, `format`, `nightly`) in the file, unshown, so nothing I wrote is lost either way.

**What a note leaves out**, all decided by one check, `Meta::is_note` (core), at the places that today read `status`:

- **Routing.** The router, Route now, a new topic's search of earlier days and the shortlist by meaning skip notes (`active_topics` in `pod/src/agent/topics.rs`, which already skips a topic with no description). The →T menu's "Add to …" leaves notes out. The agent's `add_to_topic` refuses one ("… is a plain note: I don't add logs to it").
- **New, Merge, nightly, Reshape, the cap.** None of them apply: the page has no New box. The nightly merge and its post on today pass notes by. A note never counts toward the Topics tab's number.
- **Format and Auto merge.** The fields under the title show only "Plain note" with its switch (below), plus Archive.
- **The chat.** The page is the document alone, full width, like a day (the developer: "only editing the note"). The pod doesn't answer a note's `chat.md`. A chat from the note's time as a topic stays in its folder, untouched, and comes back if the note becomes a topic again.

**What a note keeps:** the editor and its save, search (by words and by meaning: a note is embedded as its name and sections, as a topic is), "what changed since I last read it" (another device's edits), order, colour, Archive, links to days. A note converted from a topic keeps its Sources list as ordinary markdown. Its links still put a "T" on those logs, which is right: the note cites them.

**The title** (the developer, 2026-11-08: a topic already has a title apart from its long description). A note has the same title a topic has, its file name, and nothing replaces the description. In the new-topic box, "Plain note" swaps the description and Format fields for one field, Title. What I type becomes the file name as typed: no agent reading, no narrowing, and an empty title isn't allowed. On the page the title is the header, as on a topic. A note shows no description line. Converting either way keeps the title, so the file is never renamed, and its links, order, `topics-seen` copy and the router's state by name all stay valid.

**Making one** (the developer: "supported at the time a topic is created"). The new-topic box is unchanged by default. Under its fields, a small muted "Plain note, no routing" switches it to a note: one field, "Title", and Create. A second click on it switches back. "Start a topic from this" (→T) doesn't offer it: a log's whole point there is to route.

**Converting** (the developer: "convert … and vice versa"). Among the folded fields under the title:

- **A topic → a note:** "Make it a plain note" (muted, last). If logs wait in New, it asks: "3 logs wait in New. Merge them first, or leave them out?" Merge runs the merge and then converts. "Leave them out" takes New away (the logs stay in their days). With nothing waiting, it converts at once. `kind: note` is written; the router's state isn't touched.
- **A note → a topic:** "Route logs here…" opens the description field, empty, with the box's placeholder ("Our family trip to…") and the Format line at its default. Saving a description writes it, removes `kind`, and writes `nightly: off` if the file has no `nightly` line, as a new topic does. The pod then treats it as a new topic: its earlier days are searched once (`topics-earlier.json` is by name, so a note that was never a topic gets the search). No agent narrowing, since I'm turning my own note into a topic. An empty description cancels.

**The Topics tab.** Notes are listed with the topics, in the same order (`order:`), with no New count. A note keeps its coloured dot and gets a marker at the end of its title (the developer, 2026-11-08): a small muted word, "note", with a "Plain note" tooltip (the developer, 2026-11-08: a word, not an icon). It's the same muted grey as the counts, so it reads as a kind and not a status. It sits where a topic's New count would be, so it doesn't push the title. The topic page's header shows the same marker after the title. Archived notes fold into Archived, marker included.

**The agent.** `list_topics` says which ones are notes, `read_topic` reads a note as it reads a topic (the agent can still answer "what's in my note on …" in a thread), and `create_topic` gains nothing: a note is something I start by hand.

Done when: a note is made from the box with only a title; it gets no logs routed (Route now included), no New box, no chat, no nightly merge; a topic with logs in New becomes a note after Merge or Leave out, and a note becomes a topic once given a description, its earlier days searched; the round trip keeps `description`, `format` and the chat; notes are found by search and tell apart in the tab; notes carry their marker after the title in the tab and on the page; the title survives conversion both ways; the file syncs to the phone and shows the same there.

Rejected: a note as a topic with an empty description (routing already skips those): it's implicit, a cleared description would silently stop routing, and the page couldn't tell "a note" from "a topic I haven't described yet". Rejected: notes in a folder or tab of their own (`notes/`): a second list, second search group and second sync path for what is a topic minus routing, and converting would move the file.

## Build order

The files and the pane (TOP-9, TOP-1 without the earlier days), TOP-4's page without merging, TOP-2 and TOP-3, then merging (TOP-4), the chat (TOP-5), TOP-8, TOP-7 and TOP-6. The core gets a `topics.rs` (reading and writing the files, the dots for a day); sync merges `chat.md` by post, as days are, and the document as text.

## Decisions made in drafting

- **The topics' vectors stay on the pod** (made while building TOP-7's meaning half, 2026-11-07): devices copy the days' vectors, but not the topics'. The pod answers a device's query with the nearest topic sections along with the query's vector, which the device needs from the pod anyway; copying them too would mean a second sync of vectors for a handful of small files. A device finds a section by its heading near the pod's line, since its copy may differ by a sync.

- **Routed logs wait in New** until I merge them or the nightly merge does (the developer, 2026-11-07).
- **Merging New lands directly, with Undo** (the developer): the nightly merge has nobody to approve it, and a reorganized document would be a diff too big to review.
- **A chat's write-up is confirmed as a diff** in the document (the developer): the agent offers it or I ask.
- **Clearing the chat is mine** (the developer, 2026-11-07): a Clear button, the agent's memory kept first; the agent suggests it once the document holds what the chat found. Rejected: clearing on a confirmed write-up (built first; the chat went before I was done).
- **The chat is a plain chat** (the developer, 2026-11-07): bubbles and a box. Rejected: the log's entries and threads (built first: structure the chat doesn't need).
- **The nightly merge is always on**, no setting (the developer).
- **A new topic searches earlier days**, its finds put in New to check (the developer).
- **Topics can be archived** (the developer).
- **Three tabs at the bottom, icon over word** (the developer). Rejected: days and topics stacked in one pane (two scrolling areas, with topics' third mostly empty); tabs in the header row (a long reach on the Fold, the journal moved to the bottom); words only (too tight at 256px).
- **Day files are never written by topics**; a log's topics are read from the topic files. Rejected: a `topics=` word in the entry's marker, which would rewrite my days and merge badly when two devices route.
- **The chat is a file in the day log's format**, typed like the log, as threads are (the developer's rule: no chat composer box), so it syncs between devices and the thread machinery answers it. Rejected: a chat kept only on the pod.
- **Search groups by kind, topics first.**
- **Topics and reminders are read at each search, not indexed** (2026-11-07, in building TOP-7): a handful of small files, matched as the index matches (`Term::matches`) in a few ms. Rejected: documents of their own in the days' index, whose key and catch-up are a day's. Their meaning waits: the pod's vectors are a day's too.
- **A topic's logs are marked by a "T" in its colour** (the developer, Q1; a dot at first, a "T" since 2026-11-07). Rejected: its name cut to fit (no room on the phone). A log in several topics has a "T" for each.
- **The document and the chat in one view** (the developer, 2026-11-07, revised after trying the plan): side by side on a wide window, the document above the chat on the phone, large, the chat folding away. Rejected: a switch between Document and Chat (built first; the document out of sight while talking), and the chat under a long document.

## Open questions

None left.
