# Epic: Daily template and plugins

Status: **done** (2026-11-21, the developer). Was: specified (created 2026-10-18 from a brainstorm; specification settled 2026-10-19/20 and reviewed as a whole on 2026-10-20). TPL-1 and TPL-4 are done (2026-10-22), TPL-5 and TPL-6 on 2026-10-23; TPL-2 and TPL-7 are built and await the rest of their checks in the running app. The open questions that remain don't block v0.1.

On 2026-11-11 plugins became tools and skills (`areas/templates.md`, Terms): a code plugin is a tool, an agent plugin a skill, and `plugin=` stays only as the word in the files. The stories below keep the words they were written with; TPL-8 is that change.

The specification lives in `docs/areas/templates.md`: terms, the four guiding plugins, the specification and its decisions. This file is the plan: the stories, their order and what is still open.

## v0.1 scope

Decided 2026-10-19. The goal of v0.1 is the template format and the initial architecture of templates and plugins. Only code plugins fill sections in this iteration; agent plugins (TPL-3) come later, when AI agents are integrated in the backend (the pod). The plugin contract is still designed so that an agent plugin fits it without changing the format.

## Goal

My days follow a routine: this week's to-dos, a few things I check every morning, then the day's log. Each day in Todayd starts with that structure at its top, from a template I control, so I can keep things in order without setting the day up by hand. Some sections fill themselves: code or an AI agent writes their content every day (a summary of yesterday, the stock market, my calendar), all fitting one consistent shape that the app defines.

Use cases covered (`use-cases.md`, Done, "My day"): Start each day from my template, with sections that fill themselves (the weekly to-dos and the opening entry folded into it, 2026-11-08).

## Out of scope

- Templates for anything other than the top of a day (templates for entries, for research notes).
- Changing past days to fit a new template.
- Reminders and reports (their own use cases), even where they might later appear as sections.
- Plugins that feed other plugins (code fetches data, an agent comments on it).
- Agent plugins in v0.1 (TPL-3 and anything that calls an LLM).
- A new week's weekly todo starting from last week's list (unticked items); in v0.1 it starts from the template's text (2026-10-22).
- Daily todo carry-over (unticked items moving to the next day): not among the guiding plugins; see Q4.
- Plugins written by other people (external plugins). Their settings use the same declaration as TPL-7 (`docs/areas/templates.md`, Proposed design).

## Stories

One story per user journey: what I do, start to finish, and what I see. Each also lists the parts of the system it is the first to need, so the specification grows story by story. Status values: done, partly done, to do.

### TPL-1 Start my day with my sections

Status: done (built 2026-10-20; checked 2026-10-22 in the running app and by tests)

The journey: I open Todayd in the morning. Today's page has my template's sections at the top, each a heading I can write under, and the log of entries below them, working as it always did. Yesterday's page still looks the way I left it.

Done when:

- The active template in `.todayd/templates/` (hand-written, `default.md` to start) gives today its sections when today is opened without a file ("When the template is written").
- Sections are parsed losslessly in Rust and TypeScript ("Section markers") and drawn with header bars, colours, hiding and the log divider ("Sections in the editor").
- New entries, the pause rule, Ctrl+Enter, merging and deleting entries ignore the sections; the first entry starts below the last section.
- Days with no log are muted in the day list, and previews skip sections ("Days with no log").
- Past days are never changed. The file stays plain markdown, readable in any editor.

First needs: the section parser, the template loader, the runner with incremental filling and streaming events, the editor's section bars. The dev-only `demo-stream` plugin is enough to exercise the runner before TPL-2.

Steps (one commit each, planned 2026-10-20):

1. The section format in Rust (`daylog.rs`): free preamble, sections, entries; the marker grammar in its strict field order; writing markers; `has_log`. Lossless, with tests.
2. **Done** (2026-10-20). Template, settings, day list: load and validate `.todayd/templates/<name>.md`; the `template` and `week_start` settings; `has_log` and section-free previews in the day list.
3. **Done** (2026-10-20). The runner: the `Plugin` trait, `Sink`, `Context`, registry and `demo-stream`; `start_day`, `refresh_section`, `run_pending` with the limits and `run_id` events; writing the result itself when today isn't open. New dependencies: `tokio` (`time`), `async-trait`.
4. **Done** (2026-10-20). Showing sections in the editor: the TypeScript parser, header bars, the colour palette, hiding (folding), the log divider.
5. **Done** (2026-10-20). Live sections: applying runner events outside the undo history, the pending guard and placeholder, `edited` stamps, refresh with a confirmation (since 2026-10-23 the app's own dialog), errors and "Didn't finish"; entries ignore sections.
6. **Done** (2026-10-20). Wiring and settings: `start_day` when today opens without a file, rerunning pending sections, "Add today's sections", the midnight rule, the template picker (choosing "default" creates the starter `default.md`) and week start in settings; file-safety rule 4 and the area docs.

Then a check in the running app with a test template (`test-journal/.todayd/templates/demo.md`), done 2026-10-22: it found two bugs (a second `start_day` failing while the first ran; an unknown plugin's error not shown), both fixed. The flows not clicked through (refresh after an edit, "Add today's sections", quitting mid-stream) are covered by tests in `runner.rs` and `src/sections.test.ts`. Editing a template inside Todayd ("Edit template", "New template", "Open templates folder") is TPL-6; until then templates are edited in another editor.

### TPL-2 Keep my week's to-do list

Status: partly done (built 2026-10-22: the `weekly-todo` plugin, no refresh on a week's first day, the weekly todo in the starter and demo templates; tests in `weekly_todo.rs`, `runner.rs` and `src/sections.test.ts`). Left: a look in the running app over two days of one week.

The journey: on the week's first day (Sunday, unless I set another: 2026-11-13) I write this week's to-dos under "This week" ("Weekly todo" until then). On Tuesday the list is there again, without copying, and during the week I tick items off, rename them and add more. On Friday I can see what I finished this week. The next Monday a new week starts.

Done when:

- The weekly todo section on each day of the week starts from the list as it was on the latest earlier day of that week; a new week starts from the section's text in the template, a checklist by default ("Weekly todo").
- Ticked items stay until the week ends. Refresh copies the list again from the latest earlier day, asking first if I edited today's.
- The week starts on the configured day, Monday by default (a journal setting next to the day start).
- Each day's file is still readable on its own outside todayd.

First needs: the first real code plugin, end to end through the plugin contract; edit stamps and refresh; the week-start setting.

### TPL-3 Read a summary of yesterday

Status: built on the pod with the agent epic's AGT-9 (2026-11-05, not yet tried; `docs/epics/done/agent.md`). Differs from below: with nothing to summarise the section stays empty rather than missing, and a device that can't reach its pod says so in the section rather than writing it.

The journey: when I start today, a short AI summary of my last day with a log appears in its section, a few seconds after the page opens, while I may already be typing. I can edit it like any text. If I want it written differently, I change the prompt in my template, and from then on summaries follow it; I can also ask for a new one today.

Done when:

- The summary arrives in the background and lands in its section without disturbing what I'm typing.
- It has a default prompt; a prompt of my own in the template replaces it.
- A refresh gives a new summary, asking first if I edited the text.
- When the agent can't run (offline, no key), the section says so on screen, and nothing about the failure is written to the file.
- On a Monday it summarises Friday (the last day with a log); with nothing to summarise, there is no section.

First needs: the first agent plugin; how it reaches an LLM before the pod exists; what an agent may read (Q7). Streaming into the open editor, refresh and failure display are built in v0.1.

### TPL-4 Glance at the market, then hide it

Status: done (2026-10-22: the `stocks` plugin on Yahoo Finance's keyless chart endpoint, symbols in `plugins.stocks.symbols`; a Markets section in the demo template; tests in `stocks.rs`; checked in the running app: the list, hiding over a restart, refresh; a bad symbol is covered by the live test). Indices are chosen in settings since TPL-7 (2026-10-23).

The journey: in the morning I see the S&P 500, Nasdaq and the other benchmarks I chose, with today's change. Once I've looked, I hide the section so it doesn't distract me while I write; it stays hidden today, also after a restart. Tomorrow it shows again. If I want current numbers in the afternoon, I refresh it.

Done when:

- I choose which indices are shown.
- The section shows their latest values and change.
- Hiding works for it like for any section (built in TPL-1): hidden today, also after a restart, shown again tomorrow. (Changed 2026-11-03: stays hidden on every day until shown, `areas/templates.md`.)
- Refresh fetches current numbers.

First needs: plugin settings in `.todayd.json`, a plugin that uses the network, a market data source (Q7). Hiding comes with TPL-1.

### TPL-5 See today's calendar

Status: done (built 2026-10-22; checked 2026-10-23 with the developer's Google Calendar: today's 4 events match Google, recurring ones and times included, and a refresh after changing an event showed it within about a second. A reset address, a page that isn't a calendar and a server error are covered by a test in `calendar.rs` against a local server.)

The journey: I connect my Google Calendar once in settings. Each morning, today's events (times and titles) are listed in their section. When my day changes, I refresh it.

Done when:

- I can give the calendar's address once, and it is kept on this computer only, never in the journal folder.
- Today's events are listed, recurring ones included, in my time zone.
- Refresh picks up changed events.
- A bad or revoked address shows an error on screen, not in the file.

Settled 2026-10-22: the developer's Google Calendar offers the secret address; several addresses (one per line); declined invitations hidden; all-day events first; the day is midnight to midnight. How it is built: `docs/areas/templates.md`, "Today's calendar".

### TPL-7 Set up a plugin in settings

Status: built (2026-10-23; covered by tests in `plugins/config.rs`). Its look was checked in the running app on 2026-10-23: one Plugins section, a box per plugin with its title in the accent colour. Saving through the form is not yet tried in the app

The journey: I add the market to my template and want the Nikkei in it. In settings, the Markets plugin has its own group with an "Indices" field; I add `^N225`, and the next refresh shows it. The calendar's group asks for its address the same way. Every plugin's settings look and behave alike, because the app draws them from what each plugin declares.

Done when:

- Each built-in plugin declares its settings, and settings shows a group for each plugin my active template names, drawn from those declarations; the calendar's hand-written field and its two commands are gone.
- An ordinary setting is saved in `.todayd.json` under `plugins.<name>`, changing nothing else in the file; a secret is saved in `secrets.json` and never shown back, only whether it is set.
- A value of the wrong kind, or one the plugin's own check refuses, is refused with a message in settings and not saved.
- A plugin run gets the declared defaults for settings I left alone.

First needs: the `Setting` declaration on the plugin trait, the two generic commands, a form component per kind (`docs/areas/templates.md`, "Plugin settings"). Settled 2026-10-23: settings shows only the plugins the active template names.

### TPL-6 Change my template

Status: done (built and checked in the running app 2026-10-23: editing and saving, problems marked and held before saving, Keep editing or Discard changes, "Apply to today", New template's "Copy of". A few small flows were not clicked through; they are listed in `docs/progress.md`. Tests in `template.rs`, `runner.rs`, `src/templates.test.ts` and `src/dialog.test.tsx`. A form-based editor was not needed.)

The journey: I decide I want the market after my calendar, a new "Reading" section, and a sharper summary prompt. On Friday evening I switch to my weekend template. I change the template, and from tomorrow (or from today, if today hasn't got its sections yet) days follow it. Earlier days keep the sections they had.

Done when:

- I can add, remove, rename and reorder sections, choose a section's plugin and change its settings (the settings form is TPL-7).
- I can keep several templates and switch the active one in settings.
- Earlier days keep their sections as they are. After I edit the active template, I choose whether today follows it now or from tomorrow (changed 2026-10-23); a template switch applies from tomorrow.
- The plugins my template names are clear to me.

First needs: "Edit template" and the active-template list in settings. A form-based editor only if editing the file turns out not to be enough. Enabling plugins per computer waits for external plugins.

### Order

TPL-1 first: the format, the template, the runner and the editor, exercised with `demo-stream`. TPL-2 brings the first real code plugin. TPL-4 and TPL-5 add hiding, configuration and secrets on that base, TPL-7 one settings form for every plugin, and TPL-6 the editing UI. The template can be hand-edited until TPL-6. TPL-3 follows after v0.1.

### TPL-8 Tools, skills and a section's size

Status: built (2026-11-11; covered by tests in `core/src/skills.rs`, `core/src/tools/mod.rs`, `core/src/template.rs`, `pod/tests/agent.rs`, `src/sections.test.ts` and `src/agent.test.tsx`; not yet tried in the app: `to-try.md`).

I name a tool or a skill in a section of my template, and nothing else: there are no plugins. Done when:

- `calendar`, `stocks` and `weekly-todo` are tools, and the agent calls the calendar and the markets through the same code (`read_calendar`, `read_markets`).
- `yesterday` is a skill, and any skill can be named in a section, its text in the template being what I ask (`plugin=research` over "What's new in Rust this week?").
- Settings has a switch for the web, for Python and for workflows, and one for each skill (`research`, `yesterday`); everything is on until turned off, and a skill waits while a tool it needs is off. The agent's other tools have no switch.
- Workflows is a tool, not a skill: its guide is `core/guides/workflows.md` and its planner's prompt its own (`pod/src/agent/workflow-plan.md`).
- A section shows at most 10 lines, the rest folded under a row that opens it; a tool or skill that fills it is asked for no more; a template has at most 8 sections.
- No day file or template changes for it: `plugin=` and `plugins` stay as written.

### TPL-9 A section's inputs, and the agent changing my template

Status: built (2026-11-12; covered by tests in `core/src/daylog.rs`, `core/src/tools/inputs.rs`, `core/src/template.rs`, `core/src/runner.rs`, `core/src/tools/calendar.rs`, `pod/src/agent/tools/template.rs`, `pod/tests/agent.rs`, `src/sections.test.ts` and `src/templates.test.ts`; not yet tried in the app: `to-try.md`).

I see in my template what each section is called with, and I can ask the agent to change the template. Done when:

- A marker carries inputs after its name (`plugin=calendar days=7 lines=12`), every one with a default, so my template as it is makes the same day.
- The calendar lists several days, each under its date; a markets section can have its own symbols; `lines` sets how many lines any section shows.
- The template editor marks an input that doesn't fit; a run leaves it out.
- The agent reads my template and what a section can name, and drafts a change; the draft shows in the template's editor as its text against mine, to approve or reject; its reply links there. Nothing is written before I approve.

### TPL-10 Skills of mine, through the agent

Status: built (2026-11-12; covered by tests in `core/src/skills.rs`, `core/src/journal.rs`, `pod/src/agent/tools/skill.rs`, `pod/tests/agent.rs`, `src/conflicts.test.ts`, `src/workflows.test.tsx` and `src/agent.test.tsx`; not yet tried in the app: `to-try.md`).

I ask the agent to show me a skill, change one, or write a new one, and settings only names them. Done when:

- Settings lists the skills by name, with a line on asking the agent; no switch per skill.
- The agent's link opens a skill in the app, built in or mine.
- A skill of mine is a file in my journal's `skills/`, synced; one named as a built-in skill takes its place; the agent uses it in threads, and a section of my template can name it.
- The agent drafts a change or a new skill; the draft shows where the skill opens, to approve or reject; nothing is written before.

## Open questions

Q1, Q2, Q5 and Q6 are settled, Q3 is answered by the weekly todo design and Q7 in part; the answers are in `docs/areas/templates.md`. Kept below as they were asked, for the record.

### Q1 Where the sections live in the file, and how they are recognised

Settled 2026-10-19: see `docs/areas/templates.md`, "Day file layout" and "Section markers". The questions as they were asked:

The day log format (`docs/areas/day-log.md`, "Day log format") already has a **preamble**: text before the first `<!-- entry ... -->` marker. A hand-written file with no markers is all preamble. The preamble is also where the AI subtitle (roadmap step 5) is meant to go.

- Sections in the preamble, after the subtitle and before the first entry? Or sections as special entries?
- How a section is marked so plugins can find their own section again, also after the file was edited in another editor:
  - a plain markdown heading (`## Weekly todo`): readable everywhere, but renaming the heading by hand breaks the link to the template;
  - a marker comment like the entries (`<!-- section weekly -->` before the heading): survives renaming, invisible in other apps, needs parsing in Rust and TypeScript like entry markers (proposed);
  - both.
- Is "Today logs" a heading written in the file, or only shown by the app above the first entry?
- How does this fit with the preamble being free text the user may already have written by hand?

### Q2 When the template is written into the day

Settled 2026-10-19: see `docs/areas/templates.md`, "When the template is written" and "Days with no log". The questions as they were asked:

Today a day's file is created only by the user's first save with content, and the app never writes what the user didn't ask for (`CLAUDE.md`, file-safety rules). Filling in the template is a write without a keystroke, so the rule has to allow it explicitly. Obsidian writes its daily template when today is opened.

- On opening today (the file appears even if I write nothing that day)?
- On my first keystroke in the day (the template and my text arrive together)?
- Shown but not written until I type into a section (display only, like the "new" header)?
- Only from a button or command ("Start the day")?
- What happens when another writer (phone share, agent post) creates today's file first: does it get the template too?

### Q3 What carry-over means

Answered 2026-10-20: copied into each day, refreshable from the latest earlier day; a new week starts empty in v0.1 (`docs/areas/templates.md`, "Weekly todo").

- **Copied into each day** (proposed): each file stands alone and is readable without the app; but if I edit Monday's copy on Wednesday, Wednesday's doesn't change, which may surprise.
- **One shared weekly note** (a separate file, for example per ISO week, as Obsidian's Periodic Notes do), shown in each day's section: one place to edit; but a day file alone no longer shows it, and the journal gets files that aren't days.
- What does a day show if it is opened after the week ended (past days are never rewritten)?

### Q4 Does a daily todo carry over?

- Should unticked items move or copy to the next day? Move (removed from yesterday) changes a past day, which is against "past days are never changed"; copy duplicates them.
- If yes, how far back: only yesterday, or the last day with a log (weekends, days off)?
- Does this belong in this epic, or with reminders and "Keep track of what's coming"?

### Q5 Where the template itself is kept

Settled 2026-10-19: see `docs/areas/templates.md`, "Template files" and "Settings and secrets". The questions as they were asked:

- In the journal folder (like `.todayd.json`, or a markdown file such as `.todayd/template.md`), so the phone, the pod and agents apply the same template;
- or per device (like text size and theme, `prefs.rs`).
- Written as what: a list of section names in JSON, or a markdown file that is the template itself (editable in any editor, can hold default text or an agent plugin's prompt under each heading)?
- How is it edited: in settings, or by opening the template file in the editor?

### Q6 How sections behave in the editor

Settled 2026-10-19: see `docs/areas/templates.md`, "Sections in the editor". The questions as they were asked:

- Plain editable text, or drawn with headers like entries (muted section headers, which would also hold the hide and refresh buttons)?
- Do edits in a section get edit stamps (sections have no entry marker today)?
- What a hidden section looks like: only its header, or a thin line.
- Do the "new entry after a pause" and "Ctrl+Enter" rules need to skip sections (they look for the last entry, so probably already fine)?
- How do merging and deleting entries treat a selection that includes a section?

### Q7 Plugins

Partly settled 2026-10-20: see `docs/areas/templates.md`, "Plugin contract" and "Runner" (built-in plugins, input and output, streaming, limits, errors). Still open: when plugins run besides day start and refresh, and the agent questions (after v0.1).

- Where they run before the pod exists. (How an agent plugin reaches an LLM, what it may read, and whether its output is reviewed: after v0.1.)
- When: at day start (Q2), on refresh, both?
- Agent output in a section: automatic, or reviewed before it lands (see Terms in `use-cases.md`)?
- What an agent plugin may read: today and yesterday, the whole journal, the web.
- What happens when a plugin fails or is slow: an empty section, the previous content, a message?
- How plugins are added, configured and trusted.
- Data sources: which market data source for the stock plugin (free ones are unofficial or need a key; settled 2026-10-22: Yahoo's keyless chart endpoint); whether the developer's Google Calendar offers a secret iCal address (settled 2026-10-22: it does).

### Q8 Other writers and devices

Settled 2026-10-24 by the pod-sync epic (`pod-sync.md`, Q3): the pod creates each day and runs plugins; a device that can't reach it creates today itself, and the merge takes the pod's sections in when it reconnects.

- Phone shares, HTTP posts and agents append entries to today (backlog). If today's file doesn't exist yet when they write, which of them applies the template (Q2), and do they all need the template rules (a Rust copy, like the pause rule)?
- With several devices (later), two of them could fill in the template for the same day; how is a double template avoided? (Obsidian has this problem with Sync: each device applies the template itself. One option: only the pod applies templates and runs plugins; the desktop app stands in until the pod exists.)
