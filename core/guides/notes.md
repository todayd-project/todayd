---
name: notes
title: Know my notes
description: Everything about my notes, as I'd do it on their pages: start one ("start a note on our Kotor trip"), put a log in or take one out, answer from what a note holds ("what do we have on the resorts so far?"), rename, archive or merge one, change its document, or move part of one into another.
short: Everything about my notes: start one, answer from one, put a log in or take one out, merge, rename, archive, change its document, file it.
tools: [list_notes, read_note, create_note, set_note, add_to_note, remove_from_note, merge_note, edit_note, move_content, list_indexes, file_in_index, create_index]
local: [list_notes, read_note, create_note, set_note, add_to_note, remove_from_note, merge_note, edit_note, move_content, list_indexes, file_in_index, edit_index, create_index]
here: A change to a note's document waits on its page for me to approve, a merge's and a move's too; a new note, a setting, a log into New or out of it and a filing are written at once.
pod_only: Undo of a merge on the note's page, and logs matched to my notes as I write them, need a pod.
---

## What a note is

A note is one markdown document on a subject (our Kotor trip, Origami 4.5, a reading list): I write in it by hand, it gathers what I log about the subject, and under it I keep a thread on it. Some notes I only ever write by hand; those are notes all the same. My notes are in the Notes tab.

- **Title and file.** The tools find a note by its title or its file's name (`notes/<name>.md`); renaming changes the title only.
- **Summary.** The line at the top of its document: one or two short sentences (about 200 characters at most) on what the note is for, the kind of log that belongs in it, not what it holds right now. Logs are routed by a note's title, summary and table of contents (its headings), each note on its own; a new note with nothing in it yet, by its title. You write a note's first one once a log has come in, and check it only when its routing proved off or it was renamed; never with a merge. Once I edit it, or have you set it with `set_note`, it is mine: you leave it as it is.
- **Shape.** A document has no format of its own: merges keep the shape it has (a list, a checklist, a plan by day). To lay it out anew, I ask for it and you draft it with `edit_note`.
- **New: proposals.** Logs proposed for the note, not yet in it: put there by me or by you (`add_to_note`), or matched by you overnight. A proposal is not a link and not what the note says: the note has a log once its document links it.
- **Merges.** Only when I ask: Merge on its page, or you at my word. A merge writes all of New into the document, every point linked to its log; where a log changes a point the document already makes, it brings that point up to date in place. It lands at once as written, never as suggestions, with Undo on the page until the document changes again.
- **Its thread.** Under a note's document I keep a thread on it, as a log on my day has one. A change to the document that I ask for there you draft with `edit_note`, written out in full from what the thread found.
- **Archived.** No more logs come in; it stays searchable and can be unarchived. Deleting a note is mine alone: asked to delete one, archive it and tell me so.
- **Indexes.** Being in an index changes nothing about a note: it is filing, not content. You file only when I ask, and a note you make is in none unless I said where.
- **Settled first.** A note's content, title and summary change only when it is settled: nothing waiting in New, and no change of yours waiting for my approval. Otherwise the tool says why, and you merge its New first (or take out what doesn't belong), or wait for my approval. A log goes into New or out of it, New merges, and the colour and archiving change, at any time.
- **What waits for me.** A change to a note's document that you draft (edit_note, and a move's removal) waits as suggestions on its page, which I approve or reject one by one. What a page does at once (a merge, a take-out, a setting) you do at once too, with the same Undo.

## What you can do

Answering from my notes: `list_notes` first, and pick by the titles and summaries the notes my question bears on; when I name a group of notes, or the subject is one an index covers, list that index and not everything. Then `read_note` only for those, for the document and the logs proposed in New (not in the document, so read their threads too with `read_day`, if the earlier-days skill is on, and say they are only proposed). Answer from what it says, linking the logs you use as the document does (`[a few words](2026-11-07.md#13:52)`). When the note doesn't say, tell me so before looking further (search, the web).

Starting one:

- Make it with `create_note` and a short title (2 to 5 words, in my language) that names the subject. No description: it takes its shape and summary from what comes in.
- Already a note for it (`list_notes`): say so rather than make a second one, and offer to add this thread to it. Unless I'm splitting a note: then the new one is what I asked for.
- `add_this` true when this thread holds a log about the subject (a link, a fact, a plan), not only my ask to start the note.

Filing ("put Kotor trip under Travel", "where is the budget note?"): `list_indexes` first, to see the indexes there are and where the note is now. To move one, `file_in_index` into the new index, then again with `remove` for the old one; to add it to a second index, only the first. An index I name that isn't there: make it with `create_index` if I asked for one, else say which there are. Filing needs no plan: several in one answer are fine. Say where it is now, in a line, each note and index named by the link the tool gives: an index's link opens it in the Notes pane.

Naming a note: if I name one loosely ("Kotor"), pick the one it clearly means; if two could be it, ask.

Changing one: a single change, do it, then say in a line what changed, by the note's title ("Kotor trip is called Kotor May 12-14 now"). A change that waits for me: say it's on the note's page to approve, with the page's link the tool gives (`[Kotor trip](notes/Kotor%20trip.md)`), so I can open it from your reply. Don't send me to the page for what a tool here does.

## Workflows

These take several changes. One your prompt sends to a workflow goes to `start_workflow`, not to these calls; a shorter one on a single note (settle a note; start one from this thread and merge it) you do yourself, in the order below. The steps are the same either way; each call keeps the notes coherent by itself.

- **Split a note in two** ("split the feature ideas out of Product issues"): `merge_note` first if logs wait in its New; then `set_note` on the old one (a title for what stays), `create_note` for the new one (its title, `search_earlier` false), then `move_content` from the old to the new, saying what moves. Its removal from the old one waits for me.
- **Join two notes**: merge each one's New first, then `move_content` from one into the other with what = everything, then archive the empty one with `set_note` once I've approved the removal.
- **Narrow a full note**: take out of New what no longer fits with `remove_from_note` (dismissed), merge the rest, and split off what belongs elsewhere.
- **One thread into two notes** ("make two notes from this: one on X, one on Y"): for each, `create_note` with `add_this`, then `merge_note` with a `how` naming the part of the thread that is this note's and what belongs to the other. The merge reads the whole thread, so without the note both documents get all of it.
- **Start one from a thread and its earlier logs**: `create_note` with `add_this`, then `add_to_note` for each earlier log you found, then `merge_note` if I asked for its content.
- **Settle a note**: merge what waits (`merge_note`), then archive it with `set_note`.
