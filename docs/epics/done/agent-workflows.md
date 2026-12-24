# Epic: The agent does what I can do in the app

Status: **done** (2026-11-21, the developer). Was: **built 2026-11-09, WF-1 to WF-6 and WF-8, tested against the fake model; not yet tried.** Left: the live evals (WF-1's roles, WF-3's asks, WF-4's planning), WF-1's cost per chat answer before and after, and WF-7, the developer's own split. How it works: `areas/agent.md` (Roles, the tool contract, Workflows) and `areas/notes.md` (Title, Delete, the agent's tools). Drafted the same morning from the developer's conversation (a topic to split in two, "Bugs and ideas", which neither the day's agent nor the topic's chat could do), a review of the skills and topic tools as built, and a review of the draft. Decision: `decisions.md`, "The agent answers from its role; through skills it can do anything I can do in the app". Use case: `use-cases.md`, "Ask the agent to do anything I can do in the app, from the day or a topic".

## Goal

There is one agent (mine is Salai). In my daily log it works in its day role, in a topic's chat in its topic role, and each answers first from its role's scope. When I ask for more, it does it, the way I would by hand: from the day it manages my topics, from a topic's chat it posts on today or sets a reminder. When the task takes several steps, it hands it to its workflow role, which shows me the plan, carries it out, sends me to the page for what only I can approve, and carries on when that is done. Nothing I'd approve by hand lands without my approval because the agent did it.

The first workflow, and the epic's test: "split Bugs and ideas into Wish list, and Known issues".

The architecture should stay simple and grow by adding to it, not by changing it (the developer, 2026-11-09): a new feature brings a skill and its tools, and the roles and the workflow work with it unchanged.

## Where it stands (review, 2026-11-09)

- **Skills** (`pod/skills/*/SKILL.md`, `agent/skills.rs`): a name, a title, a one-line description and the tools in the front matter; instructions in the body, read with `read_skill`. Each says what to do in its own small task. None says what its feature is beyond that: the topics skill explains a narrow description, but not the document's format, New and Sources, the merge, or which changes wait for my approval.
- **The topic role is walled in**: a topic's chat is offered only earlier days, search, calendar, web, Python and photos (`CHAT_SKILLS` in `agent/answers.rs`). It can't post on today, set a reminder or touch another topic.
- **The day role can't change a topic**: its tools are `list_topics`, `read_topic`, `create_topic` and `add_to_topic`, and the skill tells it to send me to the topic's page for anything else. A document change (`write_up`) exists only in that topic's own chat.
- **What I can do by hand and the agent can't**: change a topic's description, format or nightly merge, archive it, make it a note and back, merge its New, take a log out of New or its points out of the document, reshape it, change its document. Nobody can rename a topic (its name is its file's, with no title apart from it) or delete one in the app (Archive is the nearest).
- **Coherence lives in a few places already**: a merge keeps every link and files Sources (`with_merged`), checks what it changed before it lands, and has Undo; a write-up never touches Sources, and its suggestions are noticed once settled (`settle_write_ups`). But an approved deletion leaves the log's row in Sources (`areas/notes.md`, known gap).

## Out of scope

- Workflows I write and save myself, to run again (a recipe). The workflow role plans each one fresh.
- Workflows on a schedule: a job (`epics/done/agent-jobs.md`) can start one later.
- Workflows across journals or pods.
- Every feature from the start: topics first (the developer's case), with posting, reminders and jobs reached from a topic's chat. Each later feature brings its skill and tools up to the contract here when it is next worked on.
- Several agents (backlog, "People and agents in my journal"): this is one agent in roles.
- The order of the Topics tab, from the agent: rare, and mine.

## Shape

Three pieces, each with one job:

| Piece | Its job | Knows |
|---|---|---|
| **A feature's tools** | do one thing to the feature and keep it coherent | the feature's insides |
| **A feature's skill** | tell Salai what the feature is and what its tools do | the feature, in words |
| **The workflow** | put tool calls in order, wait for me, undo on Cancel | only the tool contract |

### Tools keep their feature coherent

A tool is what Salai calls; some are plain code (`set_topic`), some code with a narrow model call inside for a judgement (`move_content` picks which sections are about "feature ideas", as `merge` writes a document): its own short prompt, no tools, not Salai in conversation. Code does the rest and holds the feature's rules: a topic's New, Sources, merged texts and format stay in step whatever the tool did. So a tool asks for an outcome ("move the feature ideas to Wish list"), not a step of the topic's bookkeeping, and every caller gets the same coherent result: Salai in any role, a workflow, or a button on the page that calls the same code on the pod (as Merge and the nightly merge share `merge`).

Every write tool keeps a contract, in Rust beside its `check` (the `Tool` trait grows):

- **Its item**: what it changes (a topic, a day, a reminder list), so a workflow can tell when something changed under it.
- **Its wait**: whether it lands at once or waits for my approval, and, if it waits, where (a link) and how the pod can tell I'm done (suggestions on an item settled).
- **Its undo**: built from what it read before writing, kept with the result: the call that puts back what it replaced, or, for a change to a document, the reverse change as suggestions.

A test holds every write tool to the contract. A tool that can't be undone says so, and a workflow won't plan it.

### Skills say what the feature is

A feature's skill keeps its front matter, and its body has three short parts:

- **What it is**: the feature as I'd explain it to someone new, with its rules.
- **What I can do**: each of its tools, what outcome it gives, and whether it waits for me.
- **Workflows**: the multi-step tasks people ask for that involve it, a few lines each, as examples for planning.

### Roles

One agent, one name, one memory; its prompt is put together by role:

- **Day role**: a thread on a day. Today's prompt as now.
- **Topic role**: a topic's chat. The chat's context as now (the topic, its document, New, its memory).
- **Workflow role**: a workflow handed over from either. The workflow skill, the plan and where each step stands.

Every role is offered every skill that is on, and its prompt says its scope and to answer from it first. One tool call, however big, stays in the role I asked in, even one that waits for me ("move the Porto logs to Porto", "remove the hotel section from Lisbon"). A tool that acts on "this thread" takes the thread asked in; in a topic's chat, that is the chat's post, and a post on today is an entry on today linked back to it.

### A workflow

1. **Hand-over.** A request that takes more than one write call goes to `start_workflow`, with what I asked in my words. It is offered only in a run answering my request, and refused once the run has read the web (`Bounds::tainted`, as `remember` is), so a page or a log can't start one.
2. **The plan.** The workflow role (the reasoning model, cost `workflow`) reads the skills it needs and what the items hold now, and writes a plan: tool calls with their input, and what each depends on. Code checks it: each tool exists, is on and keeps the contract; each dependency is an earlier step.
3. **Start.** The plan is posted in the thread or chat I asked in, as one post of the agent's, a line a step, those that wait for me marked, with **Start** and **Cancel**. Nothing changes before Start. My word in the thread starts it too ("go ahead"): the role reading my reply calls `run_workflow`, which only starts the plan waiting in that thread. A reply that changes the plan ("keep Phone in issues") has it planned again and posted for Start.
4. **Steps run** in order, each once what it depends on is done, ticked in place in that one post (not a reply a step: the developer's quiet UI). Code runs them, not the model: it calls each tool, keeps its result and undo, and checks before each call that its item hasn't changed under it since the plan read it (the tool's part of the item: a log routed to the topic meanwhile doesn't stop a step that sets its description). If it has, the workflow stops and asks.
5. **A step that waits for me** shows its link with **Done** and **Cancel**. The pod notices by itself when its condition holds (as `settle_write_ups` does) and carries on; Done looks at once and says what is left.
6. **The end**: everything ticked, and a line saying what changed, with links.

The state is `workflows/active.json` in the journal's pod data: what I asked, the plan, each step's result and undo, the thread. A pod restart picks it up. A workflow is finished once every step is done, a step that waits for me done when its suggestions are all settled, approved or rejected (the split ends after its removal is settled and Sources filed); ended by Keep as is or Cancel, it is finished too. A finished workflow's file moves to `workflows/done/`, kept 30 days as the record of what it did (each step, my approvals, its cost), then removed; nothing is undone from it after the end. A paused one, or one waiting for me, keeps its file until I choose. Any number planned; workflows started run side by side while they change different topics. One that would change a topic a started, unfinished workflow changes is blocked until I resolve that one, in its thread or from the workflows' view (WF-8). While one runs, the nightly merge passes its topics by.

**Cancel** undoes the steps done, last first, through their undos, and says what it put back. An undo whose item changed since in a way it can't hold (I typed in a topic the workflow made) is skipped and named with a link; Cancel never deletes something I wrote. A topic the workflow made, unchanged since, is deleted on the pod, its versions kept in the pod's history: the one deletion the agent makes, of its own. 

**Pause** (the developer, 2026-11-09: "stop here" could mean pause or end): any word of mine that stops it ("stop here", "wait", "hold on") pauses it, the safe reading, since a pause loses nothing. The step running finishes (built: a step isn't cut short; dropping a model call mid-step is left for later), nothing more runs, and the post shows **Resume**, **Keep as is** and **Cancel**. Resume (or "go on") carries on from the next step; Keep as is ends it with what is done kept and the rest dropped; Cancel undoes it. A paused workflow waits until I choose, across restarts; Salai mentions it once in its next answer in that thread, not again.

**My word for the rest** (the developer, 2026-11-09): "complete all", "do the rest", "approve everything" approves every step of the plan as shown, those that wait for me included: a step that would wait lands instead, as if I had approved its suggestions on the page, and the post says each was approved by my word in the thread (linked). It covers that plan only: a plan made again after it needs my word again. It is taken only from my reply in the workflow's thread or chat (`approve_rest`, offered like `run_workflow`, never in a run that read the web), and what lands this way is undone by Cancel like any approved step. "Go ahead" alone only starts: steps that wait for me still wait. When my words could be either, Salai asks which, in one line.

**Where I can step in**: before Start, on the plan; at any time with Cancel or a pause; at every step that waits for me, where rejecting is an answer, not a failure; or never again, with my word for the rest. A step itself isn't cut in half: its writes land together, as one call through the store. A step that has started finishes, and Cancel undoes it with the rest; dropping a step's model call mid-way isn't built.

### The split

"Split Bugs and ideas into Wish list, and Known issues", from the day:

1. `set_topic`: title "Known issues", a narrow description. At once.
2. `create_topic`: "Wish list", a narrow description, the old topic's format, no search of earlier days (step 3 brings what is already sorted). At once.
3. `move_content` from Known issues to Wish list, "feature ideas": its model call picks the sections and the logs waiting in New; code moves the logs in New, copies the sections word for word into the empty document with their links, their Sources rows and merged texts, and proposes their removal from Known issues as suggestions. Waits for me: a link to Known issues. When the suggestions are settled, a removal I rejected means that section doesn't move: it is taken back out of Wish list (unless I changed it there meanwhile: then it stays in both, and the end line says so), and Sources are filed by what each document now cites.
4. The end line, with both topics linked.

## Stories

### WF-1 Every role reaches every skill

**Status:** Built 2026-11-09; tested against the fake model. Left: the eval of first answers by role, and the cost per chat answer.

A topic's chat is offered every skill that is on, not only `CHAT_SKILLS`, and each role's prompt says its scope and to answer from it first. From a topic's chat, "add an entry on today saying …" posts on today, linked back to the chat; "remind me tomorrow about this" makes a reminder linked to the chat's post. Every tool offered is in each call's prompt (cached, `request_body`): the chat's cost per answer is measured before and after.

Done when: from a topic's chat, a post on today, a reminder, a job and a new topic each work and link back; the chat still answers questions about its topic from its document first; an eval of a few questions asked in each role shows the first answer kept to the role.

### WF-2 The tool contract, and topic tools that keep a topic coherent

**Status:** Built 2026-11-09; tested against the fake model (`it_splits_a_topic_with_its_tools_and_the_removal_waits_for_me`).

The `Tool` trait gains the contract (item, wait, undo) and its test. The topic tools, each an outcome, each coherent, each as the page does it (what lands at once there lands at once, what waits there waits):

| Tool | Outcome | Lands | Page |
|---|---|---|---|
| `list_topics`, `read_topic` | my topics; a topic's fields, New, document and Sources | read only | |
| `create_topic` | a topic by its title, or a note; earlier days searched or not | at once; undo: deleted if unchanged | New topic |
| `set_topic` | its title, summary (at my asking), colour, archived | at once; undo: the old values | its header |
| `topic_kind` | a note, or a topic again (New merged or left out first) | at once; undo: the other | its header |
| `add_to_topic` | a log, by its link, waiting in New | at once; undo: out again | →T |
| `remove_from_topic` | a log out of a topic: out of New (dismissed for good, or not), or its points out of the document (the take-out) | at once, the take-out with Undo as on the page | X on New, X on Sources |
| `merge_topic` | New merged into the document, with a note | at once with Undo | Merge |
| `edit_topic` | a change to the document I describe: add, reword, move or delete, or a whole new layout | waits for me: suggestions (the whole text on an empty document) | the chat's write-up |
| `move_content` | what is about something, in New and the document, moved to another topic | moved logs and an empty document at once; the removal waits for me, and a removal I reject means that part stays where it was | none: the agent's alone (the developer, 2026-11-09) |

A move files Sources by what each document cites once its removal is settled. Elsewhere a log's row stays in Sources when its points are deleted, by hand or by an approved change: that row is what keeps a merge from citing the log again (found in building, 2026-11-09; the epic's first wording, Sources always exactly what the document cites, would have broken it). Deleting a topic and clearing its chat stay mine: asked to delete one, the agent archives it and says an archived topic is deleted on its page.

New to the app, built in the core (`Journal`) for the page as well: a **title** (`title:` in the front matter, shown in the Topics tab, on the page, in the dots' tooltips, in search and to the agent, the file's name when it has none; the file keeps the name it was made with, so its chat, pod data, links and sync are untouched; the tools find a topic by title or name), and **Delete** on an archived topic's page (to the trash with its chat and memory, after asking).

Done when: each tool does what the page does and its undo puts it back; after any tool, a topic's Sources lists exactly what its document cites and merged; a retitled topic shows its title everywhere on both devices and keeps its file, chat and state; a topic I delete comes back whole from the trash; `move_content` from the day moves the Porto logs and sections from Lisbon to Porto, waits for my approval of the removal, and leaves both topics coherent.

### WF-3 The topics skill covers the whole feature

**Status:** Built 2026-11-09. Left: the live eval of the done-when's asks.

The topics skill in the three parts:

- **What it is**: a topic and a note; its title and file; a good description and why it must be narrow; the format and how it shapes the document; New, its cap of 10, Sources, updates to merged logs; routing, Don't route, and what dismissing does; merges, the nightly merge and Undo; the chat and its memory; archiving, and deleting, which is mine on an archived topic's page; which changes wait for my approval and where.
- **What I can do**: each tool of WF-2 with its outcome and whether it waits for me.
- **Workflows**: split one topic in two, join two, narrow a topic that is full, start one from a thread and its earlier logs, turn a topic into a note when it is settled.

A test fails while a topic tool isn't named in the skill.

Done when: asked in the day, it answers and acts right without sending me to the page: "what is a topic's format?", "why didn't my log go to Lisbon?", "change Lisbon's description to the spring trip only", "make Lisbon's format a plan by day", "rename Bread to Bread 2026", "delete the old Bread topic" (archived, and I'm told where to delete it), "remove the hotel section from Lisbon", "merge Lisbon now", "take this log out of Saved posts", "move the Porto logs from Lisbon to Porto".

### WF-4 The workflow role plans and runs it

**Status:** Built 2026-11-09; tested against the fake model. The plan is posted once the role's reply is in (posted before, it took the reply's place as the thread's answer). The plan is handed in by a tool of the planner's own, `submit_plan` (the developer's first try, 2026-11-09: "the plan couldn't be read" twice; the pod's log showed the planner calling the steps' tools, `set_topic`, `create_topic`, itself, refused, then answering in prose; a JSON answer in text is still read as a fallback, and a step's tool called in planning is refused saying it belongs in the plan). Left: a live eval of planning.

`start_workflow` and `steer_workflow` (start, pause, resume, keep, cancel, check, do the rest) in every role, the workflow skill, the plan and its check, the post with Start and Cancel, the runner, the state file, a restart picking it up. Steps that wait for me come in WF-5; this story's workflows run straight through.

Done when: "retitle Saved posts to Tweets and archive Bread 2025" posts a plan, runs on Start or on "go ahead", is planned again on "keep Bread", ticks each step in the one post, survives a pod restart midway, and stops to ask when a description it was about to change was changed by hand.

### WF-5 It waits for me, and notices

**Status:** Built 2026-11-09; tested against the fake model. Not tried on the phone.

A step that waits for me shows its link with Done and Cancel; the pod notices its condition by itself and carries on; Done looks at once and says what is left.

Done when: in the split, settling the last suggestion on Known issues moves the workflow on within a minute without Done; a section whose removal I rejected is gone from Wish list and stays in Known issues, each Sources exact; Done with suggestions still open says how many are left; both work from the phone.

### WF-6 Cancel, pause, and my word for the rest

**Status:** Built 2026-11-09; tested against the fake model. "Do the rest" approves the suggestions on the pod, as Approve does on the page.

Done when: Cancel after the split's step 2 leaves the journal as before, Wish list deleted (in the pod's history); Cancel after I typed in Wish list leaves it and says so; Cancel after the removal was approved offers the sections back as suggestions; Cancel while `move_content` is still picking writes nothing; "stop here" after step 2 pauses it, and Resume carries on with step 3, Keep as is ends it with both topics as they are; "complete all" before step 3 lands the removal without a wait, the post saying it was approved by my word, and Cancel afterwards offers the sections back as suggestions.

### WF-7 I split my topic

**Status:** First try 2026-11-09 (My Journal, the 10:07 thread): planned and run to the end, but the move took the whole document: the topic was one checklist with no heading, and `move_content` picked by `##` sections, so its one "section" was everything, bugs too, and its removal one suggestion. Fixed: a move picks item by item (`topics::pieces`: a list item or a paragraph, with its heading), each removal a suggestion of its own. Found with it: the topic's Today button lost my place in the thread (now "Back to the thread", `threadBack` in `App.tsx`); the plan's task boxes looked like mine to tick (now plain marks, ✓ ○ ✗); the plan's buttons sat outside the post (now in its indent and bar). Second try the same day (the 10:49 thread, Lisbon and Porto): Salai made the changes itself, call by call, with no plan, and the move failed twice, leaving half a split. Two causes, fixed: the hand-over was only in the skill's words, and the topics skill listed the split as calls to make (now: the role's prompt says to count the changes before any, more than one going to `start_workflow`; the topics skill says to hand its workflows over; and code refuses a second change to a topic in one answer with the workflows skill on, `Bounds::writes`; posts and reminders, which stand alone, aren't counted); and the move's pick ran on the conversation model with 800 tokens, cut off mid-answer (now the reasoning model, 4,000, its JSON read from whatever is around it). Third try, the same thread (11:11): the split done and approved; found with it, and fixed: a second move into a topic with text made a second `## Bookings` (items now go under the heading there, `topics::with_pieces`), a `###` item landed under the wrong `##` (an item keeps its whole heading path), the checklist named the topic's file rather than its title, and the waiting line didn't say what was left (now a count per page, and "Check now" in place of Done, which read as "the workflow is done"). Open, the developer's to decide: a move's additions landing at once with only removals waiting; a reshape as a plan's last step after a move. Decided the same day (the developer): a thread a workflow was planned in is left out of routing and of a new topic's earlier days (`workflows::planned_threads`): a request about my topics, not a log, which had been routed into both topics' New and, in "Busan move", merged as if it were one. Route now and adding by hand still take it. And from the "Busan move" try (test journal, 12:07): a plan that makes a topic adds its logs itself and merges them when I ask for content, as the pod's own search of earlier days only runs after the plan (it ran six seconds after the plan ended, so the checklist I asked for wasn't written until I pressed Merge); the role says only what the plan's steps do. From the November budget try (test journal, 12:28): the planner wrote its table through a merge's note, so it landed without my approval, with a coffee too many (₩16,500 for ₩11,000: the model copied the amounts into Python, one twice). Now in the skills (prompt only; a note can rightly be long, so no code check): a merge's note says how to merge, never content to add, which goes through `edit_topic`; a figure from my logs comes with the lines it counted, each linked; and Python reads the amounts from the lines pasted word for word, drops a line seen twice by its link, and prints what it counted per category. The judgement of what counts (a quote, a deposit) stays the model's, shown for me to check. To do: the Bugs and ideas split again, once the topics are put back. From the developer's 15:46 try (test journal, the marathon rename): a merge step that changed a point it had linked left that change waiting for me, but the runner went on (a merge lands at once), the next step ran into it, and approving it then read as the topic changed under the workflow, which paused for good. Now a step waits for me whenever it leaves new changes of the agent's for my approval on its topics, whatever its tool declares, and carries on once they're settled.

The developer's own split, on My Journal, from the day.

Done when: "Bugs and ideas" becomes "Known issues" and "Wish list", every point and log in one of them, none lost, each Sources exact; new logs route to the right one; the developer approves the flow.

### WF-8 Workflows I can't reach from their thread

**Status:** Built 2026-11-09; tested against the fake model and with Vitest. The developer's first pass by hand the same day (18 checks) found a plan posted under another entry of the same minute and a plan claimed in a thread with none, both fixed; the checks then folded into 10 (below), for a second pass. Changed after the pass, at the developer's word: workflows on different topics run side by side (decision 17), and the indicator counts plans not started.

A workflow is steered from its own thread. One started elsewhere, or in a thread since deleted, stood in the way with no means to see or end it but finding that thread (the developer, 2026-11-09: "Add budget limits and monthly reminder", never started, in the Household budget chat, blocked a rename in another thread, and Salai guessed it was "probably" under the 12:28 request). Letting any thread cancel any workflow would undo changes I can't see.

- **The view** (`src/Workflows.tsx`): every workflow not finished, each with its title, what I asked in my words, its checklist and each step's state, what waits for me linked to its page, a link to the thread or chat it came from or "thread deleted", and the buttons for its state (Start, Resume, Keep as is, Check now, Cancel); those finished in the last 30 days folded under it, read-only. Cancel first says what it will undo, from the steps' undos ("withdraws 2 suggestions waiting on Lisbon, removes 1 reminder from Default Reminders, deletes the topic Porto"), and asks.
- **Opened only by the agent** (the developer: it is for the exception, never the happy path): a link, `[Workflows](todayd:workflows)`, which the agent gives when a workflow elsewhere is in the way (a plan refused or queued, a topic's change refused because a plan's step waits on it) or when I ask what plans are open or how one stands (`list_workflows`). Beside it, one sign (the developer, later the same day): while any workflow isn't finished, planned ones included, an indicator in a day's corner beside Topics and Reminders, filled in the accent, with a count when more than one and a ring when one waits for me or is paused; it opens the view (`indicator`, `useUnfinished`), and goes once each is finished or cancelled.
- **From the pod** (`GET /api/v1/journals/{id}/workflows`, `POST …/workflows/{id}`): the pod builds what the view shows, Cancel's words included; a button's word is left beside the workflow's state and the runner takes it as it takes a plan's post's, so a button in the view and one on the post run the same code, with the post there or not.
- **Blocked on a shared topic**: workflows on different topics run side by side. One that would change a topic a started, unfinished workflow changes (the topics its steps name, and those it makes) is blocked: a new task is planned, found to share a topic, and not kept; a plan's Start or Resume (on its post, by my word, or in the view) doesn't go. The agent says the cause plainly, which plan, which topic both change, where it is, with the link to the view. I resume, keep or cancel the old one first; nothing starts by itself after. A plan not started blocks nothing.
- **Orphaned**: a workflow whose thread, chat or plan's post is gone is marked so; one running or waiting pauses. Nothing is posted; the view is where it is resumed, kept or cancelled. Resumed, its steps run without a thread; a step that needs one stops.

Done when: while a workflow on Lisbon waits for me, another plan on Lisbon is blocked at Start (on its post and in the view) and a new task on Lisbon is planned but not kept, each saying which plan, which topic and where, with the link; a plan on Running meanwhile runs to the end; once the Lisbon one is finished nothing starts by itself, and Start from the view then runs the other (`workflows_on_one_topic_block_each_other_and_on_others_run_side_by_side`); a change to a topic a plan's step waits on is refused with the link; a workflow whose thread is deleted pauses, orphaned, is listed by `list_workflows`, and Cancel from the view, after its preview, puts back what it did (`a_workflow_whose_thread_is_gone_is_paused_and_cancelled_from_the_view`); the view shows and presses as above (`src/workflows.test.tsx`); the preview's words count alike changes together (`undo.rs` tests); the developer tries the look on the desktop and the phone, starting from the Household budget chat's old plan.

## Testing

Every story is tested against the fake model in the pod's tests (`pod/tests/agent.rs`), and the app's parts with Vitest: each tool, its coherence and its undo; the contract's test; the plan's check; the runner across a restart; Cancel. Planning and the roles' first answers get a small eval of real asks (the done-whens' sentences), run live once per story; the developer tries the look and feel.

### Checks by hand: WF-8 and the fixes of 2026-11-09

On the test journal, from today, in order: each check leaves the state the next needs. First the fixtures script (not in this repository), with the desktop app running so it syncs: it puts back **Car** (Insurance, Tyres; New empty), **Balcony garden** (two logs in New, one of which, the split tomatoes, contradicts a linked point) and their logs on 2026-10-19 to -21 (the car's service log, 2026-10-21 10:30, in no topic). Start with no workflow unfinished: cancel any from the view, so the indicator is hidden. Two requests "in one minute" are two entries (Ctrl+Enter or +), not a reply, whose headers show the same time.

| # | Do | Expect |
|---|---|---|
| 1 | `// what plans are open?`; wait 3 minutes. | None open, how many finished in 30 days, the Workflows link. No indicator. The thread gets no "T": a request about workflows isn't routed into a topic. |
| 2 | In one minute, two entries: A `// add a Winter tyres section to Car saying to book the swap a week ahead, and remind me on Nov 25 at 9:00 to book it` and B `// add a Fuel section to Car saying diesel only, and make Car purple`. Don't start them. | Each plan under its own request, none under the other (finding 1). The indicator shows, without the ring: "2 unfinished workflows: 2 not started". `// what plans are open?` says each "not started: it blocks nothing". |
| 3 | Press Start on A and on B within a few seconds. Then, on the one blocked, say "go ahead" in its thread, and press its Start in the view. | Exactly one runs (say A): its section waits for you on Car, its reminder after it, once you settle the section (a waiting step holds the rest); the indicator gets its ring. The other is blocked each time, never both running, never neither: "the plan "…" also changes Car and isn't finished (waiting, in [its thread])", with the Workflows link; nothing of it lands on Car; the view's error says the same. |
| 4 | Three new threads, one minute apart: C `// add the service log to Car and set its colour to teal` (several changes); D `// rename Car to Car costs` (one change); E the blocked plan's words again, word for word. | C: no plan posted; Salai says it is blocked, naming the running plan, Car and where it is, with the link. D: refused, Car having a change waiting, a step of the running plan, named with where it is and the link. E: blocked the same way as C, naming the running plan as the cause, never "a plan is waiting in this thread" (finding 2). |
| 5 | In one minute, two entries: `// what's the tyre swap ticket number?` and F `// merge Balcony garden and rename it to Balcony garden 2026`. Start F. | The answer (ticket 1182) under the question, F's plan under F. F runs while the Car plan waits: workflows on different topics run side by side; the indicator's count goes up. |
| 6 | Watch F's merge (the 15:46 fix). | If the merge rewrote the tomato point, step 1 waits, "1 change to approve or reject on Balcony garden", step 2 not run; approve it on the page and F carries on and finishes, with no "changed since the plan read it". If it left the point alone, F runs straight through. If it left a log out, step 2 stops on it, saying so. |
| 7 | Approve the running Car plan's section on Car's page. | It finishes within a minute; the view lists it under Finished; the indicator's count drops. The blocked plan's Start now runs it. |
| 8 | Thread G: `// start a topic Car service for the service log, add a line to Car pointing to it, and remind me Dec 1 to book the service`. Start it; once it waits, press Cancel in the view, read the question and Keep it; then Cancel again and confirm. | The question lists: withdrawing the suggestion on Car, removing 1 reminder from Default Reminders, taking the log out of Car service's New, deleting the topic Car service. Kept, nothing changes. Confirmed: Car service gone, the reminder gone, nothing waiting on Car. |
| 9 | Orphans. Thread H: `// add a Winter section to Balcony garden: bring the rosemary in, and remind me Nov 30`; start it, and once it waits, delete H's entry. Then in Car's chat: `add a Next service section saying early December, and remind me Dec 1`; start it, and once it waits, Clear the chat. | Each, in the view: "Thread deleted" (or "Cleared from Car's chat") under its title, paused, with Resume, End here, Undo all; `// what plans are open?` says orphaned. Undo all from the view puts back its reminder and its suggestion. |
| 10 | Links: in the view, a thread, a chat and a topic's waits; a `[Workflows]` link in a thread and in a chat reply. Then the phone, after a release with these builds. | Each opens its place and closes the view; a `[Workflows]` link opens the view, from a thread and from a chat. On the phone, the indicator beside Topics and Reminders, and a tap on it or on a link, the same. |

## Build order

WF-2 and WF-3 first (they help in single requests on their own), then WF-1, WF-4, WF-5, WF-6, and WF-7 to finish.

## Decisions made in drafting

1. **Three pieces: tools keep a feature coherent, skills describe it, the workflow orders tools** (2026-11-09, the developer: a topic is a coherent container, and should answer the workflow's asks itself; the architecture simple, maintainable and extensible). A tool asks for an outcome, and the feature's code holds its rules; the workflow knows only the tool contract, so a new feature needs no change to it. Rejected: fine-grained tools a workflow combines into a feature's operations (the first draft's `remove_from_new`, `move_sections` and a step to tidy Sources): every plan had to get the topic's bookkeeping right, and nothing kept a topic whole.
2. **Plan, then Start** (the developer, 2026-11-09). The plan is posted for me to start or cancel before anything changes; Start is the button or my word in the thread. Rejected: running at once and relying on Cancel.
3. **The runner is code; the model plans, and judges inside tools.** Code orders the steps, checks them, keeps the state and undoes. Rejected: the model running the workflow turn by turn (it can skip a check or lose its place across a restart).
4. **Undo kept per call, from what it replaced.** Rejected: snapshots of every item a workflow touches (putting one back drops what was routed or typed meanwhile).
5. **A document change is undone as suggestions.** Same review as the change; what changed since stays.
6. **Content moves word for word, item by item.** `move_content`'s model call picks the items that move (each list item or paragraph, with its heading; first by `##` sections, which moved a one-list document whole); code copies and removes them with their links, a suggestion per item. Rejected: the model redrafting both documents (a rewording or a lost link lands in the new, empty document without review).
7. **A tool lands as the page does.** The agent gets no approval the page doesn't ask of me, and no shortcut past one it does.
8. **A topic is renamed by a `title:` field; its file keeps its name** (the developer, 2026-11-09). Rejected: renaming the file, which sync sees as a deletion and a new file (an unsynced edit elsewhere brings the old topic back beside the new: `areas/sync.md`, a change outlives a deletion), and which must carry the chat, suggestions and pod data and breaks links to it. The cost: outside the app, a file's name can differ from its title.
9. **The agent archives; I delete** (the developer, 2026-11-09). Delete is on an archived topic's page only, and no tool deletes a topic but a workflow's undo of one it made. Rejected: a `delete_topic` tool confirmed in the thread.
10. **Title and Delete built in the core**, for the page and the agent alike.
11. **`move_content` is the agent's alone** (the developer, 2026-11-09): no "Move to topic…" on a topic's page.
12. **A rejected removal means it doesn't move.** Rejecting a section's removal from the source takes it back out of the destination, as it was the agent's own copy, unchanged. Rejected: the section kept in both (a duplicate I'd have to clean up, when rejecting said it belongs where it was).
13. **A stopping word pauses; ending is a choice after.** Rejected: "stop" ending it with what is done kept (one word read two ways, and the wrong reading loses the rest of the plan).
14. **My word can approve the rest of a plan, waits included.** The approval is mine, given in the thread instead of on the page, for steps I saw in the plan. Rejected: a word that only skips Done (I asked for the rest to happen, not to click less).
15. **A topic changes only once it's settled** (the developer, 2026-11-09, after the day's tries: "pending merges create not only complex implementation but also confusion"). Its content (`edit_topic`, `move_content` at both ends, `reshape_topic`, a merged log's take-out, becoming a note) and the rules its merges follow (title, description, format) change only with nothing waiting in New and no change of the agent's waiting for my approval (`tools::topics::unsettled`); otherwise the tool says why. A log goes into New or out, New merges, and the colour, nightly merge and archiving change, at any time. A plan merges first, as a step I see, with Undo. So `move_content` moves the document's items only, its handling of logs in New gone. Rejected: allowing a title, description or format change with logs waiting (they change how New is judged and written), and moving logs in New with a move (the source of the day's confusions).
16. **A plan not started blocks nothing; one started at a time** (since narrowed to one per topic, 17) (the developer, 2026-11-09: blocked by an old plan, never started, in a topic's chat, and Salai guessed it was "probably" in another thread). Any number may be planned (`workflows/active/<id>.json`); one may be started. A request while one runs, or a Start pressed on another, is refused saying where the running one is, linked (`workflows::where_is`), and that it is managed only there. Found with it: a workflow's id was its second, so two plans in the same second shared a file and one vanished; now to the millisecond, with a count if taken. Built since as WF-8 (decisions 17 to 19).
17. **Workflows on different topics run side by side; on a shared topic, the later is blocked until the earlier is resolved** (the developer, 2026-11-09, after the budget plan stood in the way of an unrelated marathon one). The cause is said plainly with the link to the view; nothing starts by itself once the old one is resolved. Rejected: one started at a time per journal (decision 16's first form), which blocked unrelated plans; and queueing a blocked plan to start by itself (built and removed the same day), which left the old workflow unresolved and ran a plan read before the one ahead changed its topics.
18. **The workflows' view is opened only by the agent's link** (the developer, 2026-11-09: it is for the exception where a workflow is in the way, not the happy path, and for a status check I ask for). Rejected: a muted line on today ("1 plan waiting on you"), shown whenever a plan waited for Start, so on the happy path too; and a section beside Reminders in the left pane. Added later the same day (the developer): an indicator beside Topics and Reminders while any workflow isn't finished, a plan only posted too (first built for started ones only; the developer, after the checks: on until each is finished or cancelled).
19. **The view reads the pod, not the journal** (the developer, 2026-11-09). Its data and its buttons are the pod's (`GET`/`POST …/workflows`), and a button's word goes to the runner as a post's does. Rejected: a summary file the pod writes into the journal, which would sync and read offline, but only the pod can act on a workflow, and it would be one more file the pod writes into my journal.
20. **The buttons say what they do: Resume, End here, Undo all** (the developer's second pass, 2026-11-09: Keep as is and Cancel didn't say one ends keeping what's done and the other rolls back). A plan not started keeps Cancel, having nothing to undo. Undo all asks first, listing what it puts back. Rejected: "Stop here" for End here (the developer's first pick), since in a thread "stop here" pauses (decision 13), and one phrase would mean two things.

## Open questions

1. **When to hand over.** "More than one write call" is the rule drafted; tune from use.
2. **The plan's post** on the desktop and phone: an agent's post with buttons, as Send and Just a note are. Settled when WF-4 is built, with the developer.
3. **A workflow across midnight.** Its post is on the day it started; ticked after midnight, the pod changes a past day's post (its own). Settled with "Past days refinement" (`use-cases.md`), or the post moves to today with a link back.
4. **Which features next**, after topics: reminders and jobs (the Lisbon bookings: reminders, a price-watch job and the bookings marked in the topic, from its chat), or the day (moving entries between days, once "Past days refinement" settles what a past day allows).
