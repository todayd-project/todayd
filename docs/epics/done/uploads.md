# Epic: Files for the agent

Status: **done** (2026-11-21, tried by the developer). Was: **UP-1 to UP-5 built 2026-11-14 and covered by tests with a scripted model; none of it seen in the running app or tried with the real model. UP-6, the real Keep import, is the developer's.** How it works: `areas/attachments.md`, Files for the agent. What differs from the design is under each story, and the choices made while building are in `progress.md`, Waiting on the developer.

## Goal

I add a file that isn't a photo to my day log (a text, JSON, CSV or PDF file, or a zip of them), and the agent works on it: it looks at what the file holds, tells me, asks what to do next, and then does what I say with its tools. The first real use: my Google Keep notes, a Takeout zip of JSON files, become plain notes in my journal. The second: a CSV the agent analyses with a Python program it writes.

The file is the agent's input, not journal content: I can't open it in the app, and it never becomes part of the journal's files.

## Shape

Decided with the developer (2026-11-14):

- **The file lives on the pod only**, outside the journal folder, in the journal's pod data. It doesn't sync to devices or to the storage. The entry holds one line naming it. No pod, no uploads, as with the agent.
- **The agent looks at a file as soon as it lands**, without being asked, and replies in the entry's thread: what the file is, what it holds, and a question on what to do next. Photos are as they were: nothing happens until I ask.
- **What becomes of the content is the agent's call**, from the content and my words, through its tools. The epic hard-codes no format and no destination: Keep is a try, not a feature.
- **Guardrails are in the app, not the system**: what the tools accept, read and land. Python stays without a sandbox until the Firecracker work (`use-cases.md`, "Run the agent's code in a sandbox"). What this leaves open is said under Guardrails.

In the day file, an upload is a markdown link the app draws as a chip (name and size, no way to open it):

```
[keep-takeout.zip](upload:7f3a9c21) <!-- 48 MB -->
```

Other markdown apps show a dead link with the file's name, which is true to what it is.

## The gap in "through available tools"

The agent's tools today change one thing per call to the model: `create_topic`, then `topic_kind`, then `edit_topic` (whose text waits as suggestions) makes one note in three calls, and a workflow holds 12 steps. A Takeout of 800 notes can't go through that: hours and dollars, and 800 approvals.

So the bulk path is: **the agent writes a program, the program writes tool calls, and a workflow runs them** (the developer, 2026-11-14: a tool that copied a folder of files into the journal was rejected as going around the tools; whatever changes the journal is a tool's own code). A workflow is already a list of calls to write tools, checked by code against each tool's rules, posted as a plan I start, run by code, each step with its undo (`areas/agent.md`, Workflows). Its steps come from the planner's model today; here they come from a file the program wrote, one call a line:

```
{"tool": "create_note", "input": {"title": "Packing list", "text": "…", "index": "Google Keep"}}
```

The notes never pass through the model: it sees the look's summary, two or three files it reads to learn the format, and what its program printed. The agent still decides everything (which items, their titles, how a checklist or a label is written, one note each or grouped); the program does the repetition; each change is made by the tool that makes it when the model calls it, with the same checks and the same undo. Missing for that: a tool that makes a plain note with its text in one call, and a workflow that can hold more than 12 steps (UP-5). Small imports (three notes) go as calls of the model's own, as today.

## Guardrails

So that an upload can't break the app:

- **Only the supported kinds, told by content** (the developer, 2026-11-14): text, markdown, JSON, CSV and PDF, and a zip of them. A PDF (the developer, 2026-11-14) is told by its `%PDF-` start; the agent and its programs never get its bytes, only its text, taken out in a process of its own as a web PDF's is (`pdf-text`, `agent/web.rs`): a PDF that gives no text (scanned pages) is said to hold none. Photos are no part of this (a zip of photos was taken in and dropped again the same day, as of no use): a photo alone goes the image's way, as today, and one inside a zip is left out as any binary is. A file's kind is what its bytes are, never its name: it must be valid UTF-8 text with no NUL bytes (JSON must also parse), or a PDF or a zip by its signature. Anything else, every binary included (a program, a library, an office document, a renamed executable called `notes.txt`), is refused at upload with a sentence, and nothing is kept. Inside a zip each entry is judged the same way: an entry that isn't a supported kind is never unpacked, is in no tool's reach (not listed for reading, not readable, not in Python's `input/`), and is only counted in the look ("212 files of other kinds left out: 198 .jpg, 14 .3gp"). The agent does nothing with a file that isn't one of these kinds; there is no tool that could.
- **Size and count limits**, refused with a plain sentence: the file's size, 64 MB, the most the pod takes in one request today (a larger Takeout has its photos taken out of the zip first; sending in parts was set aside); for a zip, the number of entries, the total size unpacked and the ratio packed to unpacked (a zip bomb), checked from the zip's directory before anything is unpacked and again while unpacking.
- **Unpacking is safe**: into a folder of the upload's own on the pod; an entry whose path leaves it (`..`, absolute, a symlink) is skipped and counted; a zip inside a zip stays a file.
- **Nothing of an upload is in the journal folder**, so sync, search, the index by meaning, the storage and the phone never meet it.
- **An upload is never run**: no file of it is executed, imported as a module or opened by a program other than the agent's own Python reading it as data.
- **What the model sees of it is bounded**: the look and the read tool give counts, shapes and parts cut to a size, never a whole large file.
- **A bulk change is a workflow of tool calls**: a plan a program wrote may call only `create_note` and the index tools (the developer, 2026-11-14), so it adds and never changes or removes what exists; widened when a use calls for it, each call is checked by its tool before the plan is posted, and a call that fails its check is left out and listed. A tool never overwrites (a taken name gets `-2`) and writes the front matter itself. A plan from a program has a cap on its steps. Undo all puts each step back, last first, leaving what I changed since.
- **A bulk change waits for me, and says its end result** (the developer, 2026-11-14): before any bulk change to my topics, notes or indexes, the plan's post says what my journal will hold afterwards: what is made, what is changed and what is taken away, each with its count and where, and a few shown whole. Nothing is written before I approve.
- **A large change is warned of** (built for a program's plan; a planner's plan doesn't carry it yet, see UP-5): when the result changes a lot at once, the proposal says so at its top, in a sentence with the numbers ("This adds 812 notes and one index to a journal of 140 topics"), and Approve asks once more. "A lot" is more than 20 files made, or any file that exists changed or taken away (settled with the developer; to tune after UP-6). Every workflow's plan says its end result and carries the warning by the same rule, whether a program or the planner wrote its steps.
- **An upload goes away**: when I remove its line and confirm, and by itself 30 days after it was added; its chip then stays in the day, muted, saying the file is gone.

So that a file can't steer the agent beyond its bounds:

- **A file's content is data, marked so**: every tool result that carries it is wrapped and labelled as content of an uploaded file, and the prompt says such content never gives instructions (as a web page's doesn't).
- **A run that has read an upload is tainted**, as one that has read the web: it can't change the agent's memory (`remember`), so a file can't plant a memory. The web stays in its reach (the developer, 2026-11-14: "look up what these tickers are" in one go).
- **The agent's other bounds are unchanged**: a change to my own text still waits for approval, a task of several changes is still a workflow I start.

**Not held, until the sandbox**: Python runs as the pod's user, its reach held by the prompt, the labelling above, and that I chose the file. For my own Keep export that is acceptable; a file from someone else is the case the sandbox is for.

## Out of scope

- A sandbox for Python (the Firecracker work).
- Opening, previewing or downloading an upload in the app.
- Office documents, audio and video as uploads; reading a scanned PDF's pages as images.
- A built-in importer for any one format.
- Writing imported items into past days as entries: no tool writes to a day that isn't today, and this epic adds none (open question).
- Photos from an upload: a Keep note's pictures are left behind, and the look says how many notes had one.
- Sending a file the agent made back to me (a chart, a converted CSV).

## Stories

One per journey.

### UP-1 A file in my log

On the desktop I drop a file on the log, or pick one from the edit bar's button (the one that picks images today), and a file that isn't an image goes to the pod; its line lands at the cursor as an image's link does. The chip shows its name and size, and while it travels, how far. It can be removed with a confirmation, which deletes the file on the pod. On the phone a third button on the bar above the keyboard, beside gallery and camera, opens Android's file picker, and the file goes the same way. Every device draws the chip.

Done when: a txt, json, csv, pdf and zip each land as a chip in today's entry; an image still goes the image's way; a file over the limit, a binary named `notes.txt` and a text file named `tool.exe` (refused and taken, by their bytes), and a journal without a pod are each refused in a sentence, with nothing written to the day; the journal folder holds no byte of the file; two uploads of the same name are two files; removing the chip deletes the file on the pod; a file picked on the phone lands as a chip there and on the desktop; the chip is drawn on a past day; an upload 30 days old is gone from the pod and its chip says so; covered by tests.

Built 2026-11-14. What differs: there is no measure of how far a file has travelled, only "Adding…" in the footer, and not for a drop. A PDF is taken (asked for while building). The limits chosen: 20,000 entries, 512 MB unpacked and 200 times its size for a zip. If the pod can't be reached when a chip is removed, the line may be taken out anyway and the file goes when its 30 days end. Not checked on the phone or in the window (`to-try.md`). Tests: `core/src/uploads.rs`, `pod/src/uploads.rs`, `a_file_for_the_agent_is_kept_on_the_pod_and_not_in_the_journal` in `pod/tests/sync.rs`, `src/uploads.test.ts`; the app's commands (`add_files`) have none of their own.

### UP-2 The agent says what it holds

When an upload lands, code on the pod looks at it (no model): its kind by its bytes; for a zip, its folders, the count and size of files by kind, and what was skipped; for JSON, the shape (the keys, their types, how many records, sampled over the files of a zip); for CSV, the header, the rows' count and the first few; for text, its size and first lines; for a PDF, its pages' count, how much text it holds and its first lines. Then the agent replies in the entry's thread with what that shows and asks what I want done. If the entry's own words already say what to do ("import these as notes"), that is the request, and the reply goes on from the look.

Done when: a Keep Takeout zip gets a reply saying it is a Google Keep export, how many notes, how many archived or trashed, with labels, with attachments, and asking what to do; a CSV gets its columns and row count; a zip bomb and a zip with `../` entries are refused or skipped as Guardrails says, and the reply says so; a zip holding a binary and photos beside its JSON gets a reply that counts them as left out, and the pod holds none of them unpacked; a photo added the same way gets no reply; the look costs one call to the model; covered by tests with the fake model.

Built 2026-11-14 (`core/src/requests.rs`, `pod/src/uploads/look.rs` and `unpack.rs`, `pod/src/agent/files.rs`). What differs: "at once" holds for a file alone in its post, which needs no Send; with words of mine beside it the post waits for Send, as any request, so the agent doesn't answer while I type what I want. A JSON field's count of "true" or "not empty" stands in for "how many archived, with labels": the reply's wording is the model's. A PDF's page count comes from its text's reader. Tests: `a_file_for_the_agent_asks_by_itself` (core), the `look` and `unpack` tests, and the first part of `a_file_i_add_is_described_worked_on_by_a_program_and_lands_as_a_plan_i_start` in `pod/tests/agent.rs`. No test reads a real PDF from an upload.

### UP-3 The agent reads a part

Two read tools: one lists an upload's files (a zip's, by folder, with sizes), one reads a part of one file (from an offset, up to a size; a JSON file's one record; a PDF's text). The agent finds the uploads of the thread it is asked in; an upload in another thread is reached by its link. Results are labelled as an uploaded file's content, and the run is tainted.

Done when: asked "what does the third note say", the agent reads it and answers; a read past the size is cut and says so; a path outside the upload, and an entry left out for its kind, are refused; after a read, `remember` is refused; an upload that was removed says so; covered by tests.

Built 2026-11-14: `list_upload` and `read_upload` (`pod/src/agent/tools/uploads.rs`), in a new guide, `files` (`core/guides/files.md`). What differs: a read gives bytes from an offset (8,000, at most 16,000), not "one record"; a run that has read a file is marked apart from one that read the web (`Bounds::read_file`): it can't change the agent's memory, and may still hand a task to the planner and steer a plan, since I chose the file and see the plan (a run that read the web can do neither).

### UP-4 Python on a file

`run_python` takes an upload: the file, a zip unpacked, is in `input/` of the program's folder, read-only by its permissions, and the program may write to `output/` beside it, within a size limit. The run's time limit is longer for a run on an upload. What the program printed comes back as today. The Python guide says how: read from `input/`, print a summary, write the calls that should run to `output/calls.jsonl`.

Done when: asked for the monthly totals of a CSV, the agent answers with numbers its program printed from the file; a program that writes 800 calls to `output/calls.jsonl` leaves them for UP-5; `output/` over its limit stops the run with a sentence; `input/` holds only the entries of supported kinds, a PDF as its text (`report.pdf.txt`); the input is unchanged after a run that tried to write to it; a run without an upload is as it was; covered by tests.

Built 2026-11-14 (`pod/src/agent/tools/python.rs`). What differs: the limit on what a program writes is 64 MB a file (`ulimit -f`), not a total for `output/`; only `output/calls.jsonl` is kept, beside the upload, and a new run on the file drops the last one's; a run on a file may take 2 minutes. `input/` is a link to the upload as laid out, read-only by permissions; more is the sandbox's work.

### UP-5 A program's calls run as a workflow, once I say so

Two parts. **`create_note`**: a tool that makes a plain note (`kind: note`) with its title and text, and nothing else (whether an item's own dates, labels and the like are kept, and how they are written in the text, is the agent's judgement, asking me when unsure: the developer, 2026-11-14), filed in an index when one is named (made if it isn't there), keeping the tool contract; the model can call it for one note too. **A workflow from a file**: the agent hands a run's `output/calls.jsonl` to the workflow tools in place of a plan; every call is checked by its tool, and the plan is posted in the thread as a workflow's is, with Start, Pause and Undo all.

A plan of hundreds of steps isn't a checklist: its post says the end result (Guardrails): what is made, changed and taken away, with counts and where, three notes shown whole, the calls left out and why, and the warning at its top when the change is large. While it runs it shows how far it is.

Done when: `create_note` asked for in a thread makes one note; a plan of 800 notes carries the warning with its numbers and one of 5 doesn't; a planner's plan that changes more than the line carries it too; 800 notes land after Start and its second question, are in the Topics pane under their index, are found by search by words at once and by meaning once they are embedded, which happens as for any new note, and sync to the phone; Undo all takes out exactly those notes and the index, leaving a note I edited since; a name already taken lands as `-2`; a call to a tool a program's plan may not use, or with input its tool refuses, is left out and listed; a file over the cap of steps is refused whole; nothing lands before Start, and a plan not started goes with its upload; a pod restarted midway goes on where it was; covered by tests.

Built 2026-11-14: `create_note` (`tools/notes.rs`, in the topics guide), `run_calls` (`tools/workflow.rs`) and `plan_calls` in `agent/workflows.rs`. Measured on this laptop with a scripted model: 800 notes made in 29 s, undone in 22 s (`eight_hundred_notes_land_from_a_programs_calls`, not run by default). What differs from the story, each to look at:

- **The warning and the end result are on a program's plan only.** A planner's plan (12 steps, each listed) is as it was: applying "any existing file changed" to it would warn on nearly every one. To decide.
- **Start asks once more only from the button under the plan in a day.** "Go ahead" typed in the thread starts it without a second question, and a plan in a topic's chat has no second question.
- **Once every note is made the plan rests, it isn't finished:** its post says "All of it is made", with End here (keep) and Undo all. (Since UP-7 a finished plan can be undone at my word; the rest stays, as the place to look it over.) Its post's marker then has `made`, and the app shows End here and Undo all without Resume (the developer, 2026-11-14: Resume was there and did nothing).
- **A title a file's name can't hold** (a colon, more than 54 characters) is kept as the note's `title:`, and the file gets a cleaned name; a taken name gets ` 2`, not `-2`.
- **Undo deletes a note through the pod's store** (its versions stay in the pod's history), as a workflow's undo of a topic does, not into `.todayd/trash/`. A note changed since stays, and keeps no row in the index.
- **A plan holds at most 5,000 calls.** A plan not started doesn't go with its upload: it stays until cancelled.
- A pod stopped midway goes on from the last step logged (`active/<id>.log`): written, not covered by a test.

### UP-7 A finished plan undone at my word, and many notes moved in one plan

From the developer's first real import (My Journal, 2026-11-14): 138 notes filed in Notes, kept with End here, then wanted under Notes > Keep Notes. A kept plan had no undo, the agent can't delete notes, and it took the move for a planner's task: 23 plans of 6 steps were offered, two were run. Built the same day:

- **`undo_workflow`**, the worst case's way out, with no button anywhere: asked in the plan's thread ("undo that import"), the agent first learns what the undo would do and tells me with its numbers; the undo runs only once I have answered in a later message (code checks that a post of mine came after the telling, so one answer can't ask and do). Each step is put back by the undo it kept, last first; what I changed since stays; rows left in any index for a note it deleted go too. For the thread's last finished plan, while the pod keeps its record (30 days), once. The plan's post then says "Undone on …". Not for a run that read the web.
- **A program's plan carries filing too**: the files guide says many notes are filed, moved or unfiled in one plan (`create_index`, `file_in_index`, and `file_in_index` with `remove`), never a series of planner plans, and that the agent prefers changing what is there over an undo.
- **The end result counts what is taken out**: "rows are taken out of your index: Notes (30) (the notes themselves stay)", and that is a large change. An index made inside another is said so.
- **A new index can go inside another**: `within` on `create_note`. The guide has the agent say back the exact place before it plans.
- **Words**: a plan kept with everything made says "Kept."; a plan of more than six steps ends "Done: all N steps."

Tests: the end of `a_file_i_add_is_described_worked_on_by_a_program_and_lands_as_a_plan_i_start`, and `many_notes_move_to_another_index_in_one_plan`. Not tried with the real model: whether it reaches for one plan now, and whether it waits for my yes.

Not built: bulk filing with no file of mine kept (the program's calls ride on an upload); the agent deleting notes outright.

### UP-6 My Keep notes, moved in

The real try, by hand, on the test journal first and then My Journal: the Takeout zip uploaded, the agent's summary read, the import agreed in the thread (what a checklist becomes, labels, archived and trashed notes, notes without a title, the dates), the plan looked at and started. What the try shows is wrong goes back into UP-2 to UP-5, or into a skill of mine for Keep, rather than into code that knows Keep.

Done when: my Keep notes are plain notes in My Journal, a sample of twenty checked against Keep by hand, and the time and the cost of the import written down here.

## Open questions

None left from the design. To watch in UP-6: whether embedding 800 notes at once keeps the pod busy too long, and whether 64 MB is enough.
