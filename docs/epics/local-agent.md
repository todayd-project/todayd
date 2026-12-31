# Epic: The agent in a local journal

Status: designed with the developer on 2026-12-23, built on 2026-12-24 on the branch `local-agent` of the open repo (a worktree; the developer: build these in a separate branch), merged into `main` on 2026-12-24 (`4ddc40c`) after the second pass (`test-cases/local-agent.md`) and its first five findings fixed. Built: LOCAL-1 to 10. In the app (run from the worktree, 2026-12-24) the developer's asks in a local journal were answered by Claude Code, one with a web search and a follow-up; the rest is by tests and by runs of the real Claude Code and Codex on a made-up journal, by hand. Devin has not run. Walked in the app the same day, driven by keys and clicks (settings, an ask, a follow-up on the session, a pod-only ask, a new note, a drafted change approved, Stop, Codex, a wrong model's name: `to-try.md` has what is left), which found two faults, both fixed with tests: settings' Agent pane gave the Ask button the pod's agent's name in a local journal (`tookAgent` in `src/App.tsx`); and once the app's program had been replaced while it ran (a build, an update), `current_exe` named a file that is gone, the journal's server didn't start, and Claude Code answered as if the journal were empty (`own_program` in `src-tauri/src/local.rs` finds it again; a run whose server didn't start now fails with `Failure::NoJournal`; Codex doesn't say when its server fails). LOCAL-3 and the Tools half of LOCAL-4 are built too (settings in two groups), for the developer to look at. LOCAL-10 was built once the developer had installed `agy` (2026-12-24): the real Antigravity answered from a made-up journal by hand and one ask in the app. LOCAL-11 (a note's comments) and LOCAL-12 (the day in outline with each run) built the same day. Left: the tries in `to-try.md`.

## Goal

A local journal has an agent with no pod running: on Send, the app starts an agent program I already have on this computer (`claude`, `devin`, `codex`, `agy`) and gives it the journal's tools. The files stay on this computer; nothing syncs. It is for me on my own computers, one with Devin among them.

Why (the developer, 2026-11-25 and 2026-12-23): the model APIs' cost is the barrier to using the app without a pod, and I already pay for these programs.

## Scope

In: a local journal on a computer (Linux, the Mac); what I Send in a thread; Claude Code, Devin and Codex; settings that show which agent answers and what it can do here.

Out, for now: a pod journal (its agent stays the pod's); a phone; anything that runs without my Send (sections the agent fills, jobs, reminders by the agent), but past days' subtitles (LOCAL-21); other users (a product on other people's subscriptions is what the providers' terms aim at, below; since 2026-12-31 the app offers the agent to whoever starts a local journal, LOCAL-22, and the terms are still to be read before a release says so); Todayd's own loop on an API key with no pod.

## The two modes

A journal is a pod journal or a local journal (`areas/journals.md`), and that decides its agent. Nothing is picked per request.

| | Pod journal | Local journal |
|---|---|---|
| Who answers | The pod's agent: Todayd's own loop, on a model's API | A program on this computer, started by the app for one request |
| Runs | Always, with no device on | Only while the app is open, when I Send |
| Tools | Todayd's own, all of them (`pod/src/agent/tools/`) | The journal's, through `todayd-mcp`; the program's own web search; nothing else |
| Devices | Every device of the pod | This computer |
| Model and cost | Picked in settings; counted in credits or dollars | Picked in settings from those the program offers, with the depth of its thought; on my account with it; Todayd shows no cost |
| What leaves the computer | The journal, to the pod; what a request reads, to the model | What a request reads, to the program's provider |

## What the agent can do, by mode

The groups are settings' own (`areas/settings.md`, "The Tools section"). "Both" means a local journal has it in this epic; "Pod only" means it needs a pod, and why.

| Group | What | Mode | In a local journal |
|---|---|---|---|
| Journal | Read today and earlier days, list days | Both | `read_day` |
| Journal | Search by words | Both | `search` |
| Journal | Search by meaning | Both | Once switched on: the app runs the embedding model itself (LOCAL-14) |
| Journal | Answer in the thread I asked in | Both | The app writes the answer |
| Journal | Post an entry, reply in another thread | Both | `add_entry`, `reply` |
| Journal | Look at a photo of mine | Both | `read_image` |
| Journal | Suggest a change or a deletion of my text on a day | Both | `propose_edit`, `propose_delete` (LOCAL-13) |
| Journal | A day's subtitle and summary | Both | Past days, the last 14, by the program picked, while the app is open (LOCAL-21); setting one when I ask is the pod's |
| Journal | An addendum on a past day | Both | `set_addendum`, `delete_addendum` (LOCAL-13) |
| Notes | List, read, start a note; change one, which I approve | Both | `list_notes`, `read_note`, `create_note`, `edit_note` (a draft: LOCAL-5) |
| Notes | Indexes: file a note, start one | Both | `edit_index`, `create_index` |
| Notes | Merge notes, move content between them | Both | `merge_note`, `move_content`, in steps (LOCAL-13) |
| The web | Search and read pages | Both | The program's own search, if it has one and my workplace allows it; no key of Todayd's |
| The web | Research (a dozen pages at once, the pages listed under the answer) | Pod only | Todayd's own tool |
| Articles | Read the articles I kept | Both | `list_articles`, `read_article`; keeping one is the pod's reader |
| Files | Work on a file I add | Pod only | Kept and read on the pod |
| Reminders and jobs | Remind me, do a job later | Pod only | Needs something always running |
| Memory and skills | Remember me when I ask; skills of mine read | Both | `remember`, `read_skill` (LOCAL-13); learning overnight and drafting a skill are the pod's |
| Plan | Read my week's plan; add to it, tick, move or take out a line | Both | `read_week_plan`, `add_to_week_plan`, `change_week_plan` (2026-12-28), written at once |
| Template | Read and draft a change to the daily template | Both | `read_template`, `propose_template_change` (LOCAL-13) |
| Advanced | Python | Both | Once switched on: `run_python` in a sandbox, no network and no files (LOCAL-15); a file I add and data from the web are the pod's |
| Advanced | Workflows | Both | A plan the program writes whole, started by me and run by the app while it is open (LOCAL-16 to LOCAL-20); a plan over a file I add, and "approve all", are the pod's |
| Connections | The calendar and markets sections of a day | Both | Filled by the app's own tools as today, no agent in it |
| Connections | The agent reads my calendar or the markets | Both | `read_calendar`, `read_markets` (LOCAL-13) |
| Connections | Gmail | Pod only | Its secret is kept on a pod |

Not the agent's, and unchanged: a section the template's tools fill, the editor, search in the app.

**This table is data, not prose** (LOCAL-1): each guide in `core/guides/` and each skill says its mode, and settings, the local run's instructions and the tests read that one place.

## Design

```
I press Send in a local journal
  app (Rust): the adapter of the program I picked prepares a folder and a command
    └─ starts the program there: the thread, Todayd's instructions
         └─ the program starts todayd-mcp --journal <folder>, its only tools on the journal
    └─ reads the program's answer and writes it under my post
```

- **The program is the whole agent.** Todayd gives it a request, instructions and tools, and takes its answer. It runs no loop of its own over the program: using one as a model behind another loop is what the terms bar.
- **Todayd never touches a sign-in.** It finds the program on the PATH and runs it as I would. Not found, or not signed in, is said in plain words with what to do; no sign-in screen, no token read or kept.
- **Locked down.** A run is allowed `todayd-mcp`'s tools and the program's web search; its shell and file tools are denied. A page it reads or a link I saved may say anything, and every write to the journal goes through code that knows the files' format.
- **`todayd-mcp` is the journal's tools** (`areas/mcp.md`), the same server Claude Code uses today, started by the program for the run. In a run for the app it drafts a note's change for me to approve, where today it writes it (LOCAL-5).
- **The app writes the answer**, with the marker the pod's answers have, so Send's state and the reply's form are one code path. `todayd-mcp`'s `reply` is for another thread.
- **An adapter per program**, in `core/`: it prepares a working folder of Todayd's own for the journal (never the journal's folder) and the command, and reads the answer. Claude Code takes the tools and the rules as flags; Devin reads them from files in the folder (`.devin/mcp_config.json`, `.devin/config.json`), and needs `--respect-workspace-trust false`.
- **One pick per computer**: the program is this computer's, so the pick is too, shared by its local journals. Off until I pick one.
- **The agent's name** is asked as on a pod, so the triggers (the name, `//`, the sparkle) work as they do there.

### What was found about each program (2026-12-23)

| | Claude Code | Devin | Codex |
|---|---|---|---|
| One request | `claude -p`, streamed JSON | `devin -p` or `--prompt-file`; plain text | `codex exec` |
| Tools given | A flag | Files in the folder, or `devin mcp add` | To read |
| Lock-down | Flags | `allow`/`deny` in `.devin/config.json` | Its sandbox; to read |
| Instructions | A flag | In the prompt (no flag documented) | To read |
| Continue a thread | The run prints its id | `--resume <id>`; how a run's id is learnt isn't documented (`devin list --format json`) | To read |
| Tried | On this laptop: installed | On another computer by the developer: `-p` answers; an MCP server can be added | On this laptop: installed |

Devin at a workplace: an admin can switch MCP off or allow only listed servers, and web search is off by default for an enterprise.

### The terms

As read on 2026-12-23, mostly from secondary pages; to read on each provider's own before anyone but me uses this.

- **Anthropic**: `claude -p` draws from my plan's limits (a change to meter it, announced for 2026-06-15, was paused). Barred without approval: a third party offering claude.ai login or its rate limits in a product.
- **Google**: running the unchanged `agy` headless, also from another program, is reported allowed since 2026-12-01 (the FAQ of November said no); its FAQ as read on 2026-12-24 says so itself ("running the unmodified Antigravity CLI in headless mode (agy -p)…is permitted under our Terms of Service"). Barred: its login or tokens in other tools, `agy` as a model proxy; accounts were closed for that.
- **OpenAI**: Codex on a ChatGPT sign-in is the supported way; nothing found on another app starting it.
- **Devin**: nothing found either way; its docs show `-p` in scripts. At a workplace the account may be the employer's, with its limits and its rules on what goes through it.

So: the unchanged program, installed and signed in by me, on my computer, asked when I ask. The design keeps to that.

## Decisions

- **A whole agent as the backend, for a local journal only** (2026-12-23, the developer). "Copy, don't run" (`areas/agent.md`, 2026-11-05) stands for the pod. Rejected here: the pod's agent run inside the app on an API key (the bill is the barrier); a program used as the model under Todayd's loop (barred, and no program offers it).
- **Each program's own headless mode, not ACP** (chosen with the developer). ACP would be one client for all, with streaming and approvals; but Claude Code and Codex speak it only through a Node adapter, Claude's built on the Agent SDK, which is nearer the barred case than the program itself. Devin speaks it natively (`devin acp`): the way to streaming there, if wanted.
- **The journal through `todayd-mcp`, not the program's file tools**: the files keep their format, and a run needs no file or shell access.
- **The middle model at medium effort until I pick, not the program's own default** (the developer, 2026-12-24): a journal's answers want a model that reasons, at a cost to my account well under the largest; a program's default may be its largest (Claude Code's here) or its fastest (Devin's). Picked by name from what the program offers, since a workplace's Devin has its own list.
- **A local workflow is planned by the program and run by the app** (2026-12-24; the developer's go on the plan as proposed). A pod's workflow leans on what a local journal hasn't: a runner always on, and Todayd's own model to plan and to write a merge when its step comes. Here the program plans inside the run I sent (`start_workflow`, each step a call to a note tool with its whole input, a merge's or a move's text written then), and the app runs the steps itself, with no model, when I press Start, approve a change, or a run ends. Rejected: a step that starts the program again (a run nobody sent, against "Only what I Send"); the server process running the steps (it lasts one run, and Start comes after).
- **Only what I Send** (the developer, 2026-12-23): unattended runs on a subscription are what providers keep narrowing, and they need the app open.

## Stories

### LOCAL-1 What each mode can do, said in one place

Each guide and skill in `core/` says whether it works in both modes or on a pod only, and why in a few words; the core answers "what can the agent do in this journal" from that, for settings (LOCAL-4), for the instructions a local run is given, and for which of `todayd-mcp`'s tools a run is offered. The table above becomes that data.

Status: built 2026-12-23 (`core/src/skills.rs`: `local`, `here` and `pod_only` in each file's frontmatter, `Skill::mode`, `local_tools`; the MCP server's test holds its tools to that list). Finer than the table in two places, said in a file's `pod_only`: the list of days and an image from the web have no tool in `todayd-mcp`.

Done when: a test lists every guide and skill with its mode and fails for one that has none; the tools a local run is offered are exactly those of the "both" rows; `areas/agent.md` says where the modes are kept.

### LOCAL-2 An ask in a local journal is answered

With Claude Code picked, Send on a request in a local journal starts it, and its answer lands under my post as the pod's would. While it runs the thread shows that it does; I can stop it. The program not found, not signed in, over its limit, or ending with nothing, is said in the thread in plain words. Each reply sends its thread again (LOCAL-8 continues a session). The pick is a line in this computer's settings file until LOCAL-4.

Status: built 2026-12-24, by tests; not run in the app (the developer's dev app was running from the main folder). `core/src/local.rs` (the programs, `find`, the command, `run`, the failures' words, the day's change); `src-tauri/src/local.rs` (the commands, the runs under way, the events); `src/App.tsx` (who answers in a journal with no pod; the run started after Send's save). As built:

- The marker is the pod's with the program after it: `<!-- reply 09:52 by a1 "Iris" via claude -->` (assumed while the developer slept, as proposed to them). The request's post is marked `done` in place of `sent`, as the pod leaves it.
- The page is told by the pod's own events (`agent-answers`: writing with what the program does, "Reading a day", "Searching the web"; written; failed with the words; ended on Stop) and the day's change by `written-here`, so the editor has no code of its own for a local journal. Stop and "ask again" are the pod's commands, which turn to the run for a journal with no pod.
- A run that fails or is stopped takes `sent` off the request, so Ask shows again.
- Claude Code's flags: `-p --output-format stream-json --verbose --setting-sources= --strict-mcp-config --disable-slash-commands --no-session-persistence --permission-mode dontAsk --permission-prompts none --tools WebSearch,WebFetch --allowedTools …`, the instructions by `--append-system-prompt`, the request on stdin. `--safe-mode` was tried first and leaves out the `--mcp-config` server too.
- The run's folder is under the app's cache, one per journal. `todayd-mcp` is looked for beside the app's program, then in `~/.local/bin` (LOCAL-6 puts it in the bundle).
- The agent's name is "Iris" until changed. One run a thread at a time; ten minutes at most.
- Not done: the editor's test of Send in a local journal (the editor is given the agent as on a pod, which its tests cover; `App.tsx`'s part has no test); a note's threads; signed-in shown before a run.

Done when: tests with a stand-in program (a script that reads its arguments and calls a tool) show the answer written once with the right marker, the lock-down's arguments, a run stopped, and each failure's words; the editor's tests show Send and the running state in a local journal; I ask a question about an earlier day in a local journal on this laptop and it answers.

### LOCAL-3 Settings in two groups, shown as I have them

Settings' sections are grouped by where the journals are: this computer's local journals, and the pod's. A group shows only while it has a journal, so most people see one flat page; the headings show only with both (settled with the developer, 2026-12-23: "most users will only have one of those 2 groups").

Local journals only:
```
  Journals     … and "Connect to a pod…"
  Day
  Agent
  Tools
  Appearance
```

A pod's journals only:
```
  Pod
  Journals     … and "New journal on this computer…"
  Day
  Agent
  Tools
  Appearance
```

Both:
```
THIS COMPUTER
  Journals
  Day
  Agent
  Tools

THE POD
  Pod
  Journals
  Day
  Agent
  Tools

  Appearance
```

- **Journals**: each group lists its own. This computer's: new, import a folder, rename, put on the pod, remove (today in the Journal heading's menu). The pod's: its journals and their ticks (today in the Pod section).
- **Day** is a journal's (when a day starts, the week's start, the daily template), so a group's Day shows the rule of one of its journals: the only one, or with several, picked at the section's top, the open journal first.
- **Agent and Tools**: the pod's are as today; this computer's are LOCAL-4, and until then say in a line that a local journal's agent is being built.
- **Appearance** is last and outside the groups: the device's, in one place in all three cases.
- **The way to the other kind** is one quiet button in Journals; using it makes the second group show.
- The page no longer changes with the open journal; the open journal only decides which agent answers. The three headings of today ("This journal", "The pod", "This computer") go. On a phone the same groups as tabs, "This phone" for the computer's; a phone's own group has no Agent or Tools.

Status: built 2026-12-24 (`paneGroups`, `DayRules`, `JournalRows` in `src/Settings.tsx`; `settingspanes.test.tsx` has the three cases, Day's pick and the connect button), and looked at in the dev app on a computer with both kinds: the two groups, each pane. Not seen: the two flat cases (by tests only), a phone. As built, and where it differs from the plan:
- The open journal's own rows (Rename…, Put on the pod, Remove…, what it shares on the web) are under the journals of its group, headed "Open" and its name; a group's only journal, open, isn't also listed over them.
- The pod's Pod and Journals are one component still (`DevicePodSection`, which holds what it asked the pod), each pane showing its part.
- Day for a journal that isn't open is read and set by its folder, at once (`settings_at`, `set_setting_at` in `src-tauri/src/pod.rs`, a known journal's folder only); its templates are edited by opening it, said in a line.
- Asking to connect shows the pod's group with Pod alone, its form open, until there is a pod.
- A phone with both groups has a row of the two groups over a group's tabs, Appearance with either (chosen without the developer: eight tabs with two Journals and two Days read badly).
- Left as they were: the pod's Agent holds "Ask with", which is the open journal's and is what a local journal's agent is asked with too, so with local journals only nothing sets it (the defaults hold); the journal's connections (calendar, markets) are under the pod's Tools with a pod, and under this computer's with none.

Done when: the settings' tests show each of the three cases with its sections and headings, Day's pick with two journals in a group, and the second group showing after the button; nothing a section did before is lost (the tests of each section pass where it now is); the developer has looked at the page in each case; `areas/settings.md` says the order.

### LOCAL-4 This computer's Agent and Tools

The Agent section of this computer:

```
AGENT
  Runs on this computer, when you press Send in a local journal.
  Answers with   ( ) Off
                 (•) Claude Code     signed in
                 ( ) Codex           signed in
                 ( ) Devin           not found on this computer
  Name           [ Ada        ]
  Model          [ sonnet     ]
  Effort         [ Medium   ▾ ]
  What it reads from a journal goes to Anthropic, on your account there.
```

- The programs Todayd knows, each with what was found: signed in, not signed in (and the command that signs in), not found. One can be picked only when found.
- **The model**, of the program picked: a text field with suggestions, so a model newer than the build can be typed. The suggestions are what the program offers: asked of the program where it can say (`devin models list --format json`, `agy models`; a workplace's account has its own list), else names kept in Todayd (Claude Code's `sonnet`, `opus`, `haiku`, `fable`, which the program keeps on the newest of each).
- **Until I pick, the middle model** of those offered, by a list of names in order (`PREFERRED` in `core/src/local.rs`: `sonnet`, `helium`, `gemini`, `gpt`; a whole name before a word of one). Where none of them is offered the field is empty, the program answers with its own choice, and a line says "Pick a model: a mid-tier reasoning model is recommended." An emptied field is the program's own choice too.
- **The effort**, for a program that takes one for a run: a menu of its steps, Medium until I change it. Todayd passes it on every run, so my own setting in the program doesn't apply to a journal's answers. Devin has none for `-p` (its docs, 2026-12-24: a key in a session only), so its section shows the model alone.
- Both are kept for each program (`local_agent_models`, `local_agent_efforts` in `state.json`). A name or a step the program refuses is a failed answer in the thread, in the program's words.
- No key, cost or skills: those are the pod agent's.

The Tools section of this computer says what that agent can do, in the groups the pod's has, from LOCAL-1's data: what works, each name opening what it reads, writes and asks me about first; the web's line says the program searches by itself, with no key; then one muted line naming what needs a pod. No switches. With both groups the two Tools sections stand in one list, which is how the modes compare; neither tags its rows.

The words come from Rust (LOCAL-1), not from text in `Tools.tsx`.

Status: the pick is built 2026-12-24, in the layout of today: "Agent on this computer" under the pod's Agent section, on a computer (`src/LocalAgent.tsx`, by tests, not looked at): Off or a program in a select, one not installed greyed with "(not found on this computer)", the name once one is picked, and a line on whose service it is and how to sign in. Signed in or not isn't shown: it isn't known without a run. The Tools half is built the same day (`src/LocalTools.tsx`, `skills::local_abilities` in the core, the words the guides' own `short`, `here` and `pod_only`): the six that work, a name opening its lines, and one muted line naming what needs a pod; the notes guide gained its `here` line (a change waits on the note's page). Signed in or not is still not shown, and the heading is "Agent" now, the pick its own pane. The model and the effort are built the same day, for both programs: Claude Code is given `--model` and `--effort` (one real run with `sonnet` at `medium` answered); Devin `--model`, from its docs: whether `-p` takes it, and the shape of its models' JSON (read whatever its shape, `models_listed`), are untried.

Done when: the settings' tests show the pick with each program's state and the Tools lines from the core's data; a pick is kept for this computer and read by LOCAL-2; the pod's two sections are as before; the developer has looked at both.

Tools relaid 2026-12-24 (the developer: the list of fifteen names was confusing beside the pod's pane): the pod pane's rows and words (`src/LocalTools.tsx`, sharing `BuiltIn` with `Tools.tsx`). Switches first (Search by meaning, Run Python, each a row with its box at the right), then the open journal's Connections, then Built in with the pod's groups (Journal · Template · Notes · Articles · Memory and skills; a group opens Reads / Writes at once / Asks you first, with a note for what of it needs a pod), then one muted line: "Mail, reminders, jobs, files, workflows and research need a pod." The groups' words are written in the page (`LOCAL_BUILT_IN`), as the pod's are; the guides' lines still tell the agent. Connections show under the group the open journal is in: here for a local one even with a pod connected, and not under the pod's Tools then.

### LOCAL-5 A note's change waits for me

In a run for the app, `todayd-mcp` drafts a change to a note beside the file, as the pod's agent does (`.todayd/conflicts/`), and the note's page offers approve or reject. Claude Code in a project of mine, outside the app, writes as today.

Status: built 2026-12-24, by tests and one real run; the note's page not looked at. The app gives a run's server `--drafts <the agent's name>` (`servers` in `core/src/local.rs`), and with it `edit_note` leaves the note and keeps the change as suggestions `by a1` (`merge::drafted`; the paragraph diff, `merge::hunks`, moved from the pod's `agent/notes.rs` into the core, where both use it). Written at once all the same: a new note, an index's rows, a post in the log. They change nothing I wrote. The program is told that its change waits, and says so. After a run the app takes in what the server wrote, a process of its own that tells the app nothing: files newer than the run's start (`local::written_since`), a drafted change with the note it waits on. In the real run Claude Code changed a line of a made-up note: the note was as before, one suggestion waited, and its answer said the change waits on the note's page.

- A second change to the same note in one run is made against the note as it still reads, so a change to words the first one drafted is refused, with that said in the tool's answer.

Done when: tests show a run's `edit_note` leaving the note as it was with a draft waiting, approved and rejected from the app; the same call outside a run writes the note.

### LOCAL-6 `todayd-mcp` comes with the app

The app's bundle holds `todayd-mcp` and a run uses that one, so a computer needs no copy made by hand.

Status: built 2026-12-24 another way than a second file in the bundle: the app's own program is the server when started with `--mcp` (`src-tauri/src/main.rs`; the server is a library now, `todayd_mcp::serve`, which `todayd-mcp` and the app both call), and a run is given that program. Rejected: Tauri's `externalBin`, a second program in the bundle: it must be built and named by target before every build, `tauri dev` included, and signed on the Mac; one program has none of that. A test starts the built app with `--mcp` and reads a made-up day through it. Not tried from a release's bundle (an AppImage's program is inside its mount while the app runs).

Done when: a release on Linux and on the Mac answers a local ask with no `todayd-mcp` on the PATH.

### LOCAL-7 Devin answers

Devin's adapter: the folder's two files, the command, the answer from plain text. Built against a stand-in here; tried on another computer by the developer.

Status: built 2026-12-24 from the docs and a stand-in, never run against Devin (`devin` in `core/src/local.rs`): `.devin/mcp_config.json` and `.devin/config.json` written in the run's folder each run (allow `mcp__todayd__<tool>` for each, deny `exec`, `edit`, `read`, `grep`, `glob`), the instructions and the request in `prompt.md`, `devin -p --prompt-file … --respect-workspace-trust false`, the plain text printed as the answer if it ends well. Guessed, to check there: that a bare tool's name is a deny rule; that web search needs no rule; what `-p` prints besides the answer.

To find out there: whether an admin's rules let the local server through; what a denied tool does in `-p` (refuses, or waits); whether web search is on.

Done when: the adapter's tests pass against the stand-in; the developer asks a question in a local journal on a computer with Devin and it answers from the journal.

### LOCAL-8 A follow-up continues the session

A reply in a thread the program answered resumes that run's session, so the thread isn't sent and read again; a session that is gone starts a new one with the thread.

Status: built 2026-12-24 for Claude Code and Codex, by tests and a real follow-up with each (told a made-up boat's name, then asked it with only the new post sent: both answered from the session; a session that isn't there was refused by both). Each names its session as a run starts (`Progress::Session`: Claude Code's first line, Codex's `thread.started`), and after an answer the app keeps it by thread with the thread as it then stood, its length and a hash (`Session`, `sessions.json` in the journal's run folder). A follow-up resumes it (`--resume`, `codex exec resume`) and is sent what the thread has since (`Session::more`, `prompt_more`). A new session with the thread whole: another program picked, a thread I changed above that point, nothing kept, or a resumed run that failed or gave nothing (`answer` in `src-tauri/src/local.rs`). So the programs' sessions are no longer thrown away: Claude Code keeps them by the run's folder, Codex among its own; neither shows among the sessions of my projects' folders. Devin: none, while a run's id can't be learnt from `-p`.

Done when: tests show the second ask resuming by the first's id, and a refused resume falling back; for Devin, once a run's id can be learnt.

### LOCAL-9 Codex answers

Its adapter, as LOCAL-7, after reading its flags for tools, sandbox and sessions.

Status: built 2026-12-24 (`codex`, `codex_line` in `core/src/local.rs`), by tests and by the real Codex 0.179.0 on this laptop, signed in with ChatGPT: it read a made-up day through the server, said it had no shell, searched the web when asked, and its change to a note waited as a draft. What was found:

- `codex exec --json`, the prompt on stdin, none of my config or rules (`--ignore-user-config`, `--ignore-rules`).
- It has no flag for a list of tools. Its shell goes as a feature (`--disable shell_tool`, `unified_exec`), with plugins, apps, browser and computer use, image generation, subagents, goals and hooks; the sandbox is read-only besides.
- Everything else is an override of its config (`-c key=value`, the value as TOML): the server (`mcp_servers.todayd.command`, `.args`, `.enabled_tools`), `web_search="live"`, `developer_instructions` for Todayd's instructions, `model_reasoning_effort`.
- A server's tools ask for approval, and `exec` refuses what asks: `mcp_servers.todayd.default_tools_approval_mode="approve"` with `approval_policy="never"`.
- Its model is `-m`. It has no command that lists models, so Todayd keeps the names its docs give for a ChatGPT sign-in (`gpt-6.2-sol` the middle one, `gpt-6.3-astra`, `gpt-6.1-terra`, `gpt-6-luna`); they carry versions and will age, and then a run fails in the program's words and I type another. An older name (`gpt-5`) was refused so.

Done when: its tests pass against a stand-in, and an ask on this laptop answers.

### LOCAL-10 Antigravity answers

Its adapter (`agy -p`, `--output-format stream-json`, `--model`, `--effort`; `agy models` lists what is offered: its docs, 2026-12-24), once it is on a computer of mine to try. Its middle model is Gemini Helium, by the name `agy models` gives. Reports say `agy -p` has dropped its output when not on a terminal: to try first.

Done when: its tests pass against a stand-in, and an ask answers on a computer that has it.

Status: built 2026-12-24 (`agy`, `agy_rules`, `agy_tools`, `agy_line` in `core/src/local.rs`), by tests and by the real `agy` 1.6.1 on this laptop, signed in with a Google account: on a made-up journal it read a day through the server, was refused the shell and a file outside, drafted a note's change, said its name from the instructions, and a follow-up went on with its conversation; in the app one ask of the local test journal was answered (`via agy`). Its output did reach a pipe. What it is, as found by trying:

- **The command**: `agy --output-format stream-json --no-server --disable-slash-commands --settings <rules> [--model M --effort E] [--conversation ID] --print=<prompt>`. The prompt is part of the flag (`-p` followed by a flag takes the flag as its prompt, and nothing is read from stdin). `--no-server`: a server of its own for the run, not one shared with the developer's sessions.
- **No flag for a server, for instructions or for a tool list.** The server is `.agents/mcp_config.json` in the run's folder (with `enabledTools`), the instructions `.agents/AGENTS.md` beside it (not the folder's own `AGENTS.md`, which Codex would read in the same folder). An untrusted folder was no hindrance.
- **Locked down by rules for the run** (`--settings`, never saved): allow `mcp(todayd/<tool>)` for each tool and `read_url(*)`; deny `command(*)`, `write_file(*)`, `read_file(*)`, `execute_url(*)`. A deny holds in a run and in a subagent it starts (tried: `id` refused in both); what would ask is refused, a run having no one to ask. Its web search needs no rule. Without the deny of `read_file` it read `/etc/hostname`, so reads are denied whole.
- **The tools are stated in the instructions.** It learns a server's tools from files it keeps of them (`~/.gemini/antigravity-cli/mcp/todayd/<tool>.json`), read with the file tool that is now refused; marking the server's tools to load at once (`tools`) did nothing. So `.agents/AGENTS.md` ends with each offered tool, what it is for and its arguments' schema, from the server's own list, which moved to `core/src/mcp_tools.rs` for that. Told so, it calls `call_mcp_tool` rightly.
- **Models**: `agy models` prints a model once for each depth (`gemini-helium-medium`), and refuses such a name with another `--effort`. Settings offers each family once (`gemini-helium`), which the program takes with `--effort`; a name typed with its depth is given alone. Depths: low to xhigh (the Claude models it offers have no xhigh, and it says so). Picked first here: `helium` before `sonnet` (`Program::prefers`), Google's own model on Google's program; my choice, the developer's list had Sonnet first, said of Devin.
- **Its events**: `init` with `conversation_id`; `step_update` with `step_type` `tool`, `tool_name` (`call_mcp_tool` with the tool in `tool_info.parameters.ToolName`, `search_web`, `read_url_content`); `result` with `status` and `response` or `error`. A model it doesn't know, or a conversation that isn't there, is an `ERROR` result with the reason.
- **Also found**: a journal's server that doesn't start gives no sign (as with Codex), and it answers that it has no such tool; each run leaves a conversation in its own list (`agy conversations`).

### LOCAL-12 A run knows the day, as the pod's agent does

The pod's agent is given the day in outline with every reply; a program here was given only the thread and read the day if it chose to. Now (the developer, 2026-12-24: match the pod):

- A thread's first ask carries the day in outline, the pod's (`requests::outline`, moved to `core` for both): the sections whole, each entry's marker, the start of its text (240 characters, 120 of the agent's own) and its thread's replies counted; the thread asked in only by its marker, then whole. Capped at 40,000 bytes, the newest entries kept (`DAY_MOST`: Antigravity takes the prompt as an argument, which Linux keeps under 128 KB).
- A follow-up on the session carries what the day gained since the session was given it (`Session::since`): entries that are new or read otherwise, a thread's new replies counted, and word of entries gone. The session keeps a hash of each part of the outline it was given (`day` in `sessions.json`).
- A change inside the thread itself above the last answer still starts a new session (LOCAL-8).

Decision: a session stays a thread's, not a day's. One session for the day, every ask its next turn with the thread named, would carry the program's own work (what it read and searched) from thread to thread; rejected for now because two asks of a day could no longer run at once, and it is the larger change. What this story built (the outline, and what a day gained since) is what that would need too.

Status: built 2026-12-24 (`5ba789e` on `local-agent`). The real programs (Claude Code, Codex, Antigravity) each named a fact from the outline and one from the day's additions without a tool (`a_real_follow_up_goes_on_with_the_session`); in the dev app, a new thread knew a plain entry above it and its follow-up one written after.

### LOCAL-11 A note's comments are answered

In a local journal, a comment I send under a note is answered by the program picked, as a thread of a day is (the developer, 2026-12-24: yes). The program is sent the note and the comment's thread, as the pod's agent is; its answer is written under my comment; a change to the note it makes is drafted for approval, as from a day (LOCAL-5); a follow-up goes on with the session kept for that comment's thread (LOCAL-8).

Done when: a comment sent under a note of a local journal is answered from the note's text, a follow-up under it goes on with the session, and a change asked for there waits on the note's page.

Status: built 2026-12-24 (`c22fc55` on `local-agent`). A note's threads file is in the day log's format and its key (`notes/<name>/threads`) stands for a date, as on the pod, so a run there is the day's run with two differences: the page asks by that key (`App.tsx`; it asked by the day's date, so a comment was sent to nothing), and the run reads and writes the threads file and is given the note in the day's place (`local::note`, `prompt_note`: title, summary and document up to 40,000 bytes, as the pod's `note_context`; not the logs waiting in New). A follow-up on the session is told of the note again only if it changed (`Session::since`, the note being an outline of one part). A new session is sent the thread up to 30,000 bytes, its last posts. The MCP tools have no way to read a note's comments, so earlier posts left out of a long thread can't be read by the run. Tried in the dev app with Claude Code on a made-up note: a comment answered from the note's text, a follow-up on the session, a line it was asked to add drafted on the note's page.

### LOCAL-13 What a pod's agent does with files, a local one does too

The developer, 2026-12-24, on a side-by-side of the two agents: "build everything in the doable category". Tools added to `todayd-mcp` after the pod's, the pure parts of the pod's moved to `core` for both (`suggestions.rs`, `fetch.rs`, and parts of `memory`, `articles`, `template`, `daylog`, `notes`, `merge`, the calendar and stocks tools); each guide's `local:` line names them, so settings and a run's tools follow.

- Days: `list_days`; `set_addendum`, `delete_addendum` (written at once, as on the pod); `read_template`, `propose_template_change` (a draft with `--drafts`); `propose_edit`, `propose_delete` on today, never written: kept in `.todayd/conflicts` as the pod keeps them, which the app shows with Approve and Reject. The tools take the thread's time (`thread`), since the server isn't told where a run answers; after an answer is written the app re-anchors a pending deletion (`suggestions::carry`).
- Notes: `set_note`, `add_to_note`, `remove_from_note`, `list_indexes`, `file_in_index` (written at once); `merge_note` and `move_content`, which the program does itself in steps with the text the tool gives it (no merge model here), their changes to a document drafted. No Undo of a merge (a pod's call). A change to an empty document is written at once: nothing to show a draft against, as on the pod.
- Memory: `remember`, the pod's files and limits; a run is given the memory and the list of my skills (`local::standing`), again at a follow-up only if they changed. `read_skill` for a skill of mine. The app passes `--thread` (a memory's link) and `--secrets` (the calendar's addresses, a 0600 file in the app's folder for the journal).
- The web's keeping: `list_articles`, `read_article`; `save_image`, fetched by the server through the pod's guards moved to `core/src/fetch.rs` (public addresses only, checked after DNS and at each redirect; loopback never).
- `read_calendar`, `read_markets`.

Left out, with why: a file I attach (a local journal's app refuses a file that isn't an image; reading PDFs is the pod's); `keep_article` (the pod's reader runs in its own sandboxed child); `draft_event`; `propose_skill_change`; marking posts done; a skill's section in a template.

Status: built 2026-12-24, three batches merged on `local-agent` (`2f7d8ff`); the workspace's tests pass but the pod's known `kept` flake. Tried in the dev app with Claude Code: the days listed, a fact remembered (`memory/Facts.md`, with its link) and recalled in a new thread without a tool, an addendum added to a past day, an edit suggested and shown on the day with Approve and Reject, the markets read, the indexes listed, the template read (none set). Not tried: the note tools but `list_indexes`, a deletion suggested, a template's draft, articles, `save_image`, the calendar, a skill of mine, and any of it with Codex or Antigravity.

### LOCAL-14 Search by meaning, with the app running the model

The developer, 2026-12-24: "I want to have the app run the model itself", and "download and run the model only when a local journal is being used". Rejected: the agent program's own embeddings (none offers them), and words only.

- The same model and runtime as the pod: `llama-server` (llama.cpp b12063) and `embeddinggemma-300M-Q8_0.gguf`, so the core's vectors, profile (`embeddinggemma-300m@1`) and mixing are used as they are. Both are downloaded by the app from pinned addresses, checked by SHA-256 before use (`src-tauri/src/runtime.rs`), into the app's data folder (`meaning/`); about 360 MB. Linux x64 and macOS arm64; not offered on Windows or a phone.
- One switch, This computer → Tools, "Search by meaning", off until turned on (`search_by_meaning` in `state.json`), with one line on how far it is. Nothing is downloaded or run unless the switch is on and the open journal is a local one (`meaning::wanted`); another journal opened, the switch off or the app ending stops the model at once, and it rests after five minutes unused.
- The model listens on 127.0.0.1 only, on a free port, under a shell that ends it when the app's pipe closes (a crash or a kill included). The app keeps the journal's vectors in its cache (`vectors/<journal>`), embedding days and notes as they change.
- A run's `search` mixes by meaning when the app gave the server `--meaning <address> --vectors <folder>` (an address on this computer or it is refused); a result found by meaning alone is marked related; an answer that searched without it ends "(By words only.)". The app's own search box mixes too.
- The nudge (the developer, 2026-12-24: say it is off where I search, with results or without; rejected: only when little is found, and on by default, a 360 MB download nobody asked for). Over the search page's results in a local journal: "Searched by words only. Turn on search by meaning", the link opening settings at This computer → Tools; "…is getting ready" with no link while it downloads or starts; nothing once ready, in a pod's journal, or where the model can't run. Rust decides (`meaning::nudge`, the command `meaning_nudge`).

Done when: with the switch on in a local journal, a search in other words than the entry's finds it, from the agent and from the search box; with a pod's journal open nothing of it runs.

Status: built 2026-12-24 (`la-e`, merged on `local-agent`); the workspace's tests pass. Tried in the dev app on Linux: the switch, the download (12 s here) and the model's start, the vectors written, and an ask to Claude Code for "flowers I bought to plant" that found the entry about tulip bulbs, marked related. Not tried: the search box by hand, another journal opened while it runs, macOS, Codex and Antigravity (`to-try.md`).

### LOCAL-15 Python in a sandbox

The developer, 2026-12-24, chose it over the program's own shell (which would open the computer to the run) and over none: a tool of the journal's server, `run_python`, the same for every program. My terms, said before the go: off until turned on; no network and no files in a run, in the first version.

- `mcp/src/python.rs`: the server runs `python3 -I main.py` itself, in a fresh folder, under `bwrap` on Linux (nothing shared but `/usr/lib` and Python read-only and the folder; no network, no `/proc`, no home; `--die-with-parent`) or `sandbox-exec` on a Mac (deny by default; no network). Never without the sandbox: where none can start (no `bwrap`, no `python3` in `/usr/bin`, another OS) the tool isn't offered and settings says why. The pod's limits (30 s, 16 KB of output, 20,000 bytes of code, 4 charts of 2 MB), moved to `core/src/python.rs` for both, with 2 GiB of memory on Linux. A chart written to `output/` is kept in the day's attachments as on the pod.
- The switch: This computer → Tools → Run Python, "Let the agent run Python on this computer" (`local_python` in `state.json`). The server gets `--python` only then; without it the tool is neither listed nor run, and the program is told Python is off and where to turn it on.
- Left to the pod: a file I add, and data fetched from the web for a program.

Done when: off, an ask for Python says it is off; on, a program's result comes back and nothing of the computer but its folder is seen.

Status: built 2026-12-24 (`la-d`, merged on `local-agent`); the sandbox's tests run for real on Linux (no network, no home, no journal, no write outside, the time limit with its children, links in `output/`). Tried in the dev app with Claude Code: off, it said so; on, 41! exact, a listing of "home" that showed only the run's two files, a name lookup that failed, and a chart shown in the answer. Not tried: macOS at all (the profile has never been compiled or run), other Linux layouts than Arch, Codex and Antigravity.

### LOCAL-16 The workflow's format and undo, shared

`core/src/workflows.rs` holds what the pod and the app both need: the record (`Workflow`, `Step`, `Status`), the words on the post's marker and its buttons, the checklist (`render`), finishing, stopping and pausing, the post found and written again (`entry_of`, `find_post`, `reposted`), and `undo` (the `Undo` record, its effects and their words). The pod's `agent/workflows.rs` and `tools/undo.rs` use them; nothing of the pod's behaviour changed.

Status: built 2026-12-24; the pod's tests pass unchanged.

### LOCAL-17 A plan is made in a run

- Four tools of the journal's server, offered only in a run the app started in a thread (`--asked-in <day>#<entry>`; outside the app there is no thread to post a plan in): `start_workflow`, `steer_workflow`, `list_workflows`, `undo_workflow` (`mcp/src/workflow.rs`; schemas in `core/src/mcp_tools.rs`). The guide `workflows` is now of both modes, with its words for here.
- A step is a call to one of the plannable note tools (`TOOLS`: make a note or an index, edit, settings, a log put in or taken out, a merge already written, filing, an index's text) with its whole input. The plan is checked whole before it is kept (every tool known, every note named there or made by an earlier step), saved in `<journal>/.todayd/workflows/active`, and posted in the thread with Start and Cancel. A second plan in a thread replaces the first.
- A run that made a plan ends with no reply of its own: the plan's post is the answer, and the request is marked done (`local::passed`).
- **A run changes one note, three times at most; the rest is a plan's** (`rpc::beyond`, found by the first try in the app: asked to make a note, file it and add to another, Claude Code did all three itself). The refusal tells it to call `start_workflow` with what is left.

Status: built 2026-12-24, with tests; tried in the app with Claude Code.

### LOCAL-18 The app runs the steps

`todayd_mcp::workflow::look`, called by the app (`src-tauri/src/local.rs`, `workflows_look`) when a day is saved with a button pressed, when a run ends, when a change is approved or rejected, and from the Workflows view. One look takes the buttons' words, then runs every step that can run: a change that would wait is drafted as the agent's and the plan waits until each is settled; a note changed since the plan was made pauses it (Resume takes it as it is now). A button's press is saved at once, as a post sent is (`src/workflow.ts`). Not here: `wf-all` ("approve all").

Status: built 2026-12-24, with tests; tried in the app: Start by the button, by "go ahead" in the thread and from the view; a step waiting, approved and rejected.

### LOCAL-19 Undo, by files

Each step keeps what it changed: a note or index it made (deleted to the trash while it is as the plan left it), a file's text before and after (put back while unchanged), a draft (suggestions still waiting withdrawn; one I approved offered back as a change to approve). Cancel and Undo all put steps back last first and say what stayed and why. A finished plan is undone from its thread: `undo_workflow` says first what it would do, and does it only at my yes in a later message (a later process: the first one's pid is kept).

Found by the try and fixed: what an undo would do was judged step by step against the files as they stood, so a note made and then coloured read "stays, changed since it was made" while the undo deleted it; the preview now carries what the later undos leave.

Status: built 2026-12-24, with tests; tried in the app: Undo all on a waiting plan, and a finished plan undone at my yes.

### LOCAL-20 The view, the sign and settings

The Workflows view and the corner's sign work in a local journal (`workflows_list` and `workflow_act` in `src-tauri/src/pod.rs` turn to the local ones; the sign no longer needs a pod online). This computer → Tools, Notes: one line on plans. In the view the whole "1 change to approve on …" is now the link (a click on its first words did nothing, found driving the app; the pod's view too).

Status: built 2026-12-24; the view tried in the app (Start, the link to a waiting note). The corner's sign and the Tools line not looked at.

### LOCAL-21 Past days get their subtitle and summary

Found 2026-12-25 (the developer): a local journal's day list showed each day's first entry, and a past day's header had no summary; the pod's routine writes both, and nothing did here. While the app is open, a routine (`write_subtitles` in `src-tauri/src/local.rs`) looks at start, when a journal is opened and every 10 minutes: each of the last 14 days (`SUBTITLES_BACK`) with a log and no subtitle or no summary is asked of the program picked, the latest first, one at a time. The prompt, the answer's reading and the days wanted are the pod's, moved to the core (`core/src/subtitles.rs`), which the pod's routine now uses too. The run has no tools at all (`local::run_bare`: Claude Code with `--tools ""`, no server and its system prompt replaced; Codex with web search off; Devin and Antigravity with no server in their folder), at the program's lightest depth, in a folder apart from a thread's runs, with no session kept. An answer that isn't two lines is asked once more, the new run given the first answer; a day failed is tried again the next day. Settings lists it under what works here; asking for one in a thread still needs a pod (`set_subtitle`).

Why 14 days and not the whole journal (the developer): each day is a run on my account with the program.

Done when: the day list of a local journal shows past days' two words, and a past day's header its summary, without a Send.

Status: built 2026-12-25; by tests (the runs' flags with stand-ins, the retry, the days wanted and the write) and one run of the real Claude Code with the same flags on a made-up day (no tools, no server, two lines). Not yet seen in the app.

### LOCAL-22 The agent is offered, and the welcome follows

The developer, 2026-12-31: the welcome's tutorial (`epics/beta-first-start.md`) should work in this mode; and since someone who starts writing with no pod never opens settings, "have the app discover the local claude, codex, agy, devin and ask the user to pick one when they first open today view".

- **The offer** (`LocalAgentOffer` in `src/LocalAgent.tsx`; `offer` in `src-tauri/src/local.rs`): on today's page of a journal with no pod, on a computer where a program is found and none is picked, a dialog, "An agent for your journal": the programs found (one found is named in a sentence, with no list), the name (Ada until changed), and a line that follows the pick, "It runs on your account with it. What it reads from your journal goes to <provider>." "Use <program>" saves the pick as settings does. "Not now" is kept (`local_agent_asked`), as is any choice in settings, Off too (the developer, 2026-12-31: turning the agent off opened the offer at once), so it is made by itself once on a computer; a click outside closes it until the app next runs. Nothing is offered where no program is found. Whether a program is signed in isn't known without a run, as in settings.
- **Turned down, it is said on today** (the developer, 2026-12-31: skipping is fine, "but I don't want the users to not know the capability. We want to nudge the users on the Today view"): one quiet line under today's title, in the text's column, "Claude Code, Codex or Antigravity can answer you here." with "Set it up" after its words, which opens the offer, and a small × (`LocalAgentNudge`; first a bar across the page as the pod's "Name it" line is, its button at the far edge: "too ugly"). It stays until its × and is back 1, 3, 7, 14 and 30 days after each × (the developer's schedule; each wait counted from that ×, and one return however long the app stayed shut), then never (`nudge_due`, `local_agent_nudge` in the app's state: the count of × and the day of the last). Not for someone who turned the agent off in settings, who knows of it. Rejected: the sparkle beside "Reply…" opening the offer, a control under every post of someone who declined.
- **An empty day's line** says how one is asked wherever one can be set up: "Write what's on your mind. Start a line with // to ask an AI assistant." (`setAssistantOffered` in `src/emptyday.ts`); it has no close.
- **A post that asks with no one to answer** leads to the offer where a program is found ("Pick an AI assistant…" in the place of "The AI assistant needs a pod…", `setWayToPod` in `src/send.ts`), also after "Not now".
- **The welcome's dialog follows a pick** (`MeetDialog` in `src/Agent.tsx`): the pod's six pages (a step wider and roomier, 512px, in a window of 1024px or more: at a phone's size it was lost in a wide one, and at 672px with larger text it was too large), without the character (a local run's instructions give it none), the credits and the lessons.
- **The tour** ("what can this app do for me?"): the guide works in both modes now. Its steps for a journal with no pod are a text of their own, `core/guides/tour-here.md` (`skills::TOUR_HERE`): what works here and that the rest needs a pod, answers on my account with the program, the journal on this computer only, and what a request reads going to the program's company, named. A local run reads it with `read_skill tour` (`mcp/src/skill.rs`), the one built-in text read there: a run's instructions hold a line a guide, and the tour is too long for them. A skill of mine named `tour` takes its place.
- **No lessons**: they are jobs, and a job needs a pod. Each tour step ends with a thing to try instead. Rejected: the app posting one each morning it is open (a run on my account I didn't Send), and lessons on request (the tour under a second name).

Done when: a new local journal on a computer with Claude Code offers it on today's page, a pick opens the dialog, and "ada, what can this app do for me?" is answered with the local tour's first step.

Status: built 2026-12-31 by tests (`an_agent_is_offered_once_where_a_program_is_found_and_none_is_picked`, `the_row_over_today_is_back_one_three_seven_fourteen_and_thirty_days_after_each_close`, `src/localagent.test.tsx`, `src/send.test.ts`, `mcp`'s `skill`). The offer, the dialog and the tour's first step were tried by the developer in the app with Claude Code the same evening (the dialog's size, a click beside it, turning the agent off and the tour's closing lines came of it); the row over today too, closed and brought back by moving its kept day.

## Open questions

- The marker of a local answer: the pod's is `by a1 "Ada"`. Whether a local agent has an id of its own, and whether the program is named in it (`via claude`, as `todayd-mcp`'s posts are).
- Devin at a workplace: is a personal journal through an employer's account within its rules. The user's to settle.
- Progress while a run works: Claude Code streams what it does; Devin's `-p` prints only the end.
