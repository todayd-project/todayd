# Templates, tools and skills

The top of each day: a template's sections, each written by me or filled by a tool or a skill. TPL-1 (the format, templates, the runner, the editor), TPL-2 (the `weekly-todo` tool), TPL-4 (the `stocks` tool), TPL-5 (secrets and the `calendar` tool), TPL-7 (tool settings), TPL-6 (editing templates in Todayd) and TPL-3 (the `yesterday` skill) are built (`docs/epics/done/daily-template.md`). Each Specification part that is built ends with a "How it is built" note. This file is the specification: what is agreed is under Specification and Decisions; what is only proposed stays under Proposed design. Overview and cross-cutting rules: `docs/architecture.md`. The agent's side of tools and skills: `areas/agent.md`.

## Terms

Three concepts, after Claude's (2026-11-11; before, tools, skills, plugins and templates overlapped: see Decisions).

- **Tool**: code the app runs. Everything that reads or changes the journal, or reaches outside it, is a tool: the agent's (`pod/src/agent/tools/`: read a day, add a reminder, search the web) and the four a template names (`core/src/tools/`: `calendar`, `stocks`, `weekly-todo`, and `to-read`, the articles waiting to be read: `areas/reader.md`). A tool has a name, an input and a checked call. One tool can have two callers: the template fills the calendar section and the agent calls `read_calendar` through the same code, and so with the markets (`read_markets`).
- **Skill**: a markdown file that tells the agent how to use tools for one use case. Two are built in (`core/skills/<name>/SKILL.md`: `research`, `yesterday`); the others are mine, files in the journal's `skills/` (`areas/agent.md`, Skills of mine), where one named as a built-in skill takes its place. It has no code and adds no ability: its tools are there without it, and without the skill the agent still does the job, less well. It names the tools it needs, and isn't offered while a tool it needs is switched off. Settings lists the skills by name; the agent is how I read, change or add one.
- **Which one a new thing is**: take the markdown away. If the agent can still do the job, it was a skill. If an ability is gone, or the job needs state, a guarantee or a run of its own, it is a tool. A tool may call the model itself with a prompt of its own (a note's merge, a workflow's planner): that prompt belongs to the tool. So workflows is a tool, though it was first filed as a skill: code checks its plan, runs the steps, waits for my approval and keeps the undo.
- **Template**: an ordered list of sections for the top of the day, at most 8 (`template::MAX_SECTIONS`). Each section names a tool, a skill or nothing; what the tool or skill returns is the section's text, and a section that names nothing (a **plain section**) is a heading I write under. A template holds layout only.

Three words that are not concepts of their own:

- **Section**: one slot in the template, and its content in a day's file.
- **Tool guide** (`core/guides/<name>.md`): how one group of tools works, read by the agent when it needs it. It comes with its tools and isn't a thing of its own in settings. Three groups of tools have a switch there: the web and Python, which reach beyond the journal, and workflows. Before 2026-11-11 the guides were listed as skills.
- **`plugin=`**: how a section's marker names its tool or skill in the file (`<!-- section markets plugin=stocks -->`), and `plugins` the key of the tools' settings in `.todayd.json`. The words are from before tools and skills were told apart; they stay because day files are never rewritten for a rename. In the code the marker's field is `SectionFields::runs`.

## Guiding sections

The use cases that drive the specification in v0.1 (2026-10-19): templates must support all four. Which of them are built, and when, is in the epic.

1. **This week** (the `weekly-todo` tool; titled "Weekly todo" until 2026-11-13). I write the week's list of things to do and finish, and update it during the week: tick items, change the text, add items. Its content carries over to every day of the same week. The week starts on Sunday by default; the start day is a setting. Since 2026-12-27 the week's list is on the week's plan (`areas/plan.md`) and the `weekly-todo` tool is gone; the tool `plan` shows the day's own list from that plan, under Today.
2. **Summary of yesterday** (a skill, after v0.1). An AI summary of my previous day. The skill has its own instructions; I can replace it with my own to direct how the summary is written.
3. **Stock market** (a tool). The S&P 500, Nasdaq and other key benchmarks; which ones is configurable. I hide it when it would distract me.
4. **Today's calendar** (a tool). Today's events from my calendar. For Google Calendar the source is the calendar's secret iCal address: an ICS file over HTTPS, no OAuth (the developer's account offers it, checked 2026-10-22). A Google Workspace admin can turn that address off.

## Specification

Agreed (2026-10-19 and 2026-10-20, reviewed as a whole on 2026-10-20); to be built in v0.1.

### Day file layout

A day's file has three parts, always in this order:

1. **Free preamble**: any text before the first section marker. Templates and tools never touch or move it, and it is part of no section. The AI subtitle goes here later (roadmap step 6).
2. **Sections**, in the template's order. Tool sections and plain sections mix freely.
3. **The log**: entries, oldest first, as in `areas/day-log.md`. New entries are always added at the end of the file, so sections are never below the log.

```markdown
Rainy Monday; mostly the template epic.
<!-- section weekly plugin=weekly-todo filled 07:02 edited 09:15 -->
## Weekly todo
- [x] ship the template format
- [ ] call the bank
### Stretch
- [ ] tidy attachments
<!-- section markets plugin=stocks color=amber filled 07:02 hidden -->
## Markets
S&P 500 6,712 (+0.4%) · Nasdaq 22,804 (+0.7%)
<!-- section notes -->
## Notes for today
<!-- entry 09:12 -->
Started on Q1.
```

- A day with no section markers (every day before this epic, any hand-written file) has no sections and behaves exactly as before.
- There is no "Log" heading in the file. Todayd draws a divider above the log when a day has sections; in other apps the entries simply follow the last section. A template that wants a visible heading there can end with a plain section (`## Log`).
- On a day with sections and no entries yet, the end of the last section is the end of the file. The day log's rule applies unchanged: with no entry yet, a new entry is due, so typing on a new line below the last text starts the first entry. The divider and the "new" header are drawn there, below the last section, to show it. Lines are added to the last section by typing within it (Enter in the middle, a list continuing).

### Section markers

```
<!-- section <id>[ plugin=<name>[ <key>=<value>]…][ color=<name>][ filled HH:MM][ edited HH:MM][ pending][ hidden][ <rest>] -->
```

- The same rules as entry markers: alone on its line, starting in the first column, matched exactly; any other line is ordinary text.
- A section marker is recognised only before the first entry marker. After it, the line is ordinary text, so a pasted marker can't split an entry.
- A section runs from its marker to the next section marker, the first entry marker, or the end of the file. Its first line is normally a markdown heading (any level), its visible title; the heading is ordinary text in the file. Subheadings inside a section don't end it.
- `id`: `[a-z0-9-]+`, unique within a day; it ties the section to the template's section with the same id.
- `plugin=<name>`: which tool fills the section, copied from the template. The day keeps it, so refresh works after the template changes.
- `<key>=<value>`: an input given to that tool or skill (`days=7`, `symbols=^FTSE,^GDAXI`; see Inputs): the key `[a-z][a-z0-9_]*`, the value anything without a space. Read only right after `plugin=<name>`, every such word up to the first that isn't one; written anywhere else it is part of `rest`. Copied from the template, so a refresh runs with them after the template changes.
- `color=<name>`: the header bar's colour, one of ten names (`COLORS` in `template.rs`: blue, green, amber, purple, teal, red, olive, indigo, orange, pink); unknown names get a neutral grey. Copied from the template, so a day keeps its look after the template changes.
- `filled HH:MM`: when the tool last finished writing the section. Times follow the entry markers' rule: a time on another calendar date than the file's carries the date.
- `edited HH:MM`: when I last changed a tool section's text in todayd. Removed when refresh replaces the content.
- `pending`: the section's tool run hasn't ended. Removed when the run ends, done or failed.
- `hidden`: no longer written or read for display (since 2026-11-03: see Decisions). Kept as written in older files.
- `rest`: later fields, kept as written.
- In a template, a marker is read for `id`, `plugin` with its inputs, and `color` only; `filled`, `edited`, `pending` and `hidden` belong to a day and are ignored there.
- Parsing is lossless, like the entry parse: the parsed day gives back its text byte for byte. The Rust parser in `daylog.rs` is the reference; the TypeScript copy changes with it.
- Edge cases: two sections with the same id on a day are both shown, but tools and refresh act only on the first (only it has a refresh button); nothing is deleted. A section whose id isn't in the template is still a section, just not linked to it. A section without a heading takes its id as title.

### When the template is written

- Tools only ever run for today. When today is opened and has no file yet, and the journal has an active template, the app runs the template's tools and creates today's file from it. Each tool runs once per day; after that only refresh runs it again, so what I saw is what the file holds.
- A template section without a colour is given one when the template is used for today (a new day, "Add today's sections", "Apply to today"), and the template file is saved with it, without asking (decided 2026-10-24): its colour on today if it is there, else the first of the ten that neither today nor the template uses; after ten they repeat. Only those marker lines change (`template::fill_colors`).
- The new day gets the template's sections in order: marker (`id`, `plugin` with its inputs, `color`), heading, and body. A plain section's body is its starting text; a tool section's body is what the tool writes. Template text before the first section marker is not copied (it can hold notes about the template).
- Past days are never given sections. An existing day file without sections (written in another editor, or later created by a phone share) never gets them on its own: when it is today, it shows an "Add today's sections" button above the log. The button adds the active template's sections after the free preamble and before the first entry, running their tools as on a new day. It is shown only when today has no sections at all.
- Switching the active template applies from the next day created; a today that already has its sections keeps them. Editing the active template in Todayd asks, when I leave the editor, whether the changes apply to today too ("Apply to today" or "From tomorrow"; decided 2026-10-23). Applied, today takes the template's layout: a section still in the template keeps its content, hidden state and stamps and takes the template's heading, colour and place (a plain section keeps its text when it became plain); a new section, or one whose tool changed, is filled as on a new day; a section removed from the template is removed from today with its content, which the question says. The free preamble and the entries stay. Starting text changed in the template doesn't change today's text. Earlier days are never changed. The question comes only when today has sections whose layout differs from the template (`Runner::differs_from_template`); closing the window from the editor doesn't ask, so the change applies from tomorrow. Applying compares today with the template as it now is (by section id and tool), not with what the edit changed: a section I deleted from today by hand comes back, and one I added to today by hand goes. A three-way diff against the template as opened was considered and left until that matters in practice (2026-10-23).
- When the day ends while Todayd is open and today was untouched without a file, the window switches to the new date as before, but the new day's template is run only at my next interaction with the window or when it is focused, not at midnight unattended.
- This changes file-safety rule 4 in `architecture.md` ("opening a day never creates its file"): opening today creates its file from the template, if it has none and the journal has a template. Update the rule when this is built.

### Incremental filling

Today must appear at once, even when some tools are slow.

1. Opening today with no file starts all the template's tools at once.
2. After at most 0.5 s the app writes today's file: sections whose tool has finished, with their content and `filled`; plain sections with their starting text; every section still running with `pending` and whatever its tool has pushed so far. The write goes through `write_day` expecting no file (`None`). If today's file appeared meanwhile (a sync, another editor), the write is refused, the tool results are dropped, and the existing file opens as usual (with the "Add today's sections" button if it has no sections).
3. On screen a pending section with no text yet shows a placeholder ("Loading Markets…") in place of its body. The placeholder is never written to the file: if the app closes mid-load, the file holds only the `pending` flag, not a "Loading" line that would stay forever and show in other apps. A pending section's body can't be typed into; the rest of the day can.
4. Later text streams in (see "Runner"). When the run ends, `pending` is removed and `filled` is set. If today is open, the editor applies the text as changes without an edit stamp and outside the undo history, so it never fights with typing; autosave writes it. If another day is open, Rust puts the final result into the file itself when the run ends, re-reading the file just before writing.
5. A run that fails or goes over its limits has its partial text removed and `pending` cleared; the section stays empty, and an error with a retry shows on screen, not in the file.
6. When today is opened and has sections still marked `pending` (the app closed mid-load or mid-stream), they are run again; the new run replaces any partial text. On a past day, a `pending` section is not run: it shows "Didn't finish" on screen.

This is the background filling skills will need later, built in v0.1 for tools.

### Days with no log

- A day has a log if it has entries or non-blank free preamble. A day whose content is only sections has no log, whatever they hold (ticking the weekly todo alone doesn't count). Hand-written days from before entries existed are all preamble, so they have a log. The check is on the parsed day, in Rust.
- The day list shows days with no log muted, with "no log" as preview; they can still be opened. Ctrl+PageUp/PageDown skip them. "The last day with a log" (summary of yesterday, later) skips them too.
- The day list preview, for every day, skips sections: it is the first line of the first entry, else of the free preamble.

### Template files

- Templates live in the journal, in `.todayd/templates/`, one markdown file per template (`workday.md`, `weekend.md`). The journal setting `template` in `.todayd.json` names the active one (`"template": "workday"`); it is picked from a list in settings. v0.1 ships one starter template, `default.md`.
- **Someone's first journal is born with the starter as its active template** (2026-12-09; `born_here` in `src-tauri/src/lib.rs`, for Start writing and for an invitation's My Journal, which both make it by `create_default_journal`): its first day opens with Today and This week (`beta-first-start.md`, Q3, settled 2026-11-30 and not made until the developer found a new journal's days with no sections). A folder that is a journal already keeps its setting; a journal made later in settings (New journal) starts with no template, as before.
- **A phone reads a template and doesn't edit it** (2026-12-09, the developer; before, the phone had the pick only): under the pick in settings, View template opens the picked one in the template's editor read only (`frozen`), with "To edit it, use the desktop app"; another template is read by picking it. The agent's `todayd:template` link opens the same view; a change it drafted is approved there, being the editor's own change, not typing.
- A template is written in the day file's section format: the top of a day before tools fill it. One parser reads both. Template names are `[a-z0-9-]+` like section ids (other file names aren't listed). A section's heading is its first line if that is an ATX heading (`#` to `######`); the rest is its body. `\r\n` in a template becomes `\n`, since new days are written with `\n`.

  ```markdown
  <!-- section weekly plugin=weekly-todo -->
  ## This week
  <!-- section calendar plugin=calendar color=blue -->
  ## Calendar
  <!-- section markets plugin=stocks color=amber -->
  ## Markets
  <!-- section today -->
  ## Today
  - [ ] 
  ```

- A plain section's body is copied into the new day as starting text. A tool section's body is passed to the tool, which decides what to do with it (the weekly todo starts a new week from it; others ignore it). A skill section's body will be its prompt (later).
- The same id in two templates is the same section: switching from workday to weekend mid-week keeps the weekly todo carrying over.
- In v0.1 a template is edited as a file: "Edit template" in settings opens it in Todayd's editor, and any other editor works too. In Todayd's editor a section's marker stays a plain, editable line (no header bar), with a label after it naming the tool that fills the section, or warning that no tool has that name (decided 2026-10-23). No template file, or no active template, means no sections, as before this epic. A broken template (an unreadable or missing file, duplicate ids, entry markers) is reported as a warning in settings, and today is created without sections.
- How it is built (TPL-6): settings has "Edit template" (the active one), "New template…" (a copy of a template, the active one by default, or of the starter's text; the name starts as `<name>-copy`; never written over an existing file; it opens and doesn't become active) and "Open templates folder". Copying is the way to keep a backup before editing; a Duplicate button in the template editor was tried and removed (2026-10-23, the developer didn't want it there). The template opens where the day is, in the same `Editor` with `template` set (`templates.ts`): no entries, section bars, runs or images, but autosave, the conflict banner, line endings, undo, formatting and spelling as for a day. Marker lines are quiet small text; the text before the first section is muted (it is never copied). `set_open_day(null)` while a template is open, so a tool still running for today writes into today's file. The header says whether it is the active template and that today keeps its sections.
- **Checked before saving** (2026-10-23, the developer's request after the first look). `template::check` finds every problem with its line and what to do: a repeated id and an entry marker (`breaks_days`: new days would get no sections from the file), and text that does nothing: under a tool that doesn't read it (`Fill::uses_template_text`, true only for the weekly todo; skills will read it as their prompt) or under an unknown tool. Autosave checks first (`check_template`) and holds text with problems: each is marked on its line with its reason under it, a banner counts them, the footer says "Not saved: fix the marked lines", and the save goes through once they're fixed. Leaving the template, or closing the window, while it has problems asks: "Keep editing", or "Discard changes", which puts the file back as it was when I opened it (also undoing the saves made meanwhile). Saving a template with problems isn't offered (2026-10-23, the developer's choice: a broken template shouldn't be written). `load` refuses only a file with a problem that `breaks_days`, so a hand-written file with unused text still gives new days their sections. Settings shows a `load` problem under the template picker (`Settings::template_problem`, apart from the file's `warnings`). Commands in `lib.rs`: `read_template`, `check_template`, `write_template` (read and write through `journal::read_note`/`write_note`, the day files' code), `create_template`, `open_templates_folder`, `plugin_names` (titles for the labels; `tools::all`). Tests: `template.rs` (problems and their lines, copy or starter, never overwrite, names stay in the folder), `src/templates.test.ts` (labels, marks following edits) and `src/dialog.test.tsx` (the dialog's answers).
- A form-based template editor was left out of v0.1 (2026-10-23): editing the file, with the labels and the problems marked before saving, is tried first.
- Text a tool ignores is refused at save, not locked (2026-10-23). Locking the lines under such a section was rejected: adding a new section after it means typing its marker right there.
- Later, not in v0.1: choosing the template by weekday (`"templates": { "default": "workday", "sat": "weekend", "sun": "weekend" }`).

### Settings and secrets

| Setting | Where | Why |
|---|---|---|
| Active template | `.todayd.json` (`template`) | every writer (later the phone and the pod) must create days the same way |
| Week start (Sunday by default) | `.todayd.json` | decides what the weekly todo copies, for every writer; the day list, the date picker and search follow it too |
| Tool settings (stock symbols, calendar options) | `.todayd.json`, under `plugins` | the same content whichever device fills the section |
| Which tools may run on this computer (reserved for external tools; not in v0.1) | `state.json` | trust is per computer, so a synced journal can't make a computer run code |
| Secrets: the calendar's iCal URL, API keys | `secrets.json` | private; must not travel with the notes |

- `.todayd.json` is in the journal and travels with it; `state.json` and `secrets.json` are in the app config on this computer (`~/.config/dev.todayd.app/`). The tools' secrets are per journal (journals epic, 2026-10-26): `journals/<journal-key>/secrets.json` there, the key being the journal's id (or its path's hash), as on the pod; the computer's own `secrets.json` keeps only the pods' tokens. The secrets kept for the whole computer before were copied into each journal listed in `journals.json` once, at start (`registry::move_tool_secrets`).
- `secrets.json` is readable only by me (`0600`), written atomically one key at a time like the others. Only `secrets.rs` (get, set, remove by name) touches it, so it can move to the OS keyring later (planned when an LLM API key is needed) without changing anything else.
- The template names tools only, never code to run.

### Tool settings

Agreed 2026-10-23 and built the same day (TPL-7). Before it, each tool's settings were known only to its code: the calendar's field in settings was written by hand with its own two commands, and the stocks tool had no field at all.

- **A tool declares its settings**, and the app does the rest: where each is stored, the form in settings, type checks. Built-in tools declare them in Rust, next to `name()`; an external tool, later, in a manifest file with the same fields (see Proposed design).

  ```rust
  pub struct Setting {
      pub key: &'static str,      // "symbols", "ics_urls"
      pub label: &'static str,    // "Indices"
      pub help: &'static str,     // one or two lines under the field
      pub kind: Kind,             // Lines | Bool | Number
      pub secret: bool,           // secrets.json instead of .todayd.json
      pub default: serde_json::Value, // null: none
  }
  ```

  Besides `settings()`, a tool may give `title()` (its group's heading; the name by default) and `check(key, value)` (its own check after the kind's, returning the value to store). Kinds are added when a tool needs one: one line of text and a choice from a list are the likely next.

- **Where a value lives follows from `secret`**, by the table above: an ordinary setting in `.todayd.json` at `plugins.<name>.<key>`, a secret in `secrets.json` at `<name>.<key>`. Today's `plugins.stocks.symbols` and `calendar.ics_urls` already fit, so nothing moves. A secret is stored as a string (`Lines` joined by line breaks, as the calendar does now).
- **Two generic commands** replace the per-tool ones: one reads a tool's declaration with its current values, one writes a value (`null` removes it). A secret's value never goes to the webview: reading gives only whether it is set (and how many lines, for `Lines`); the field offers Add/Replace and Remove. Writing checks the kind in Rust, then a tool's own check if it has one (the calendar's: http(s), `webcal://` read as `https://`), and shows the message on a failed check. Checks that need the network (does this symbol exist?) stay in the run, as `Config` errors.
- **Writing `.todayd.json` keeps everything else in it**: re-read just before the write, change only that one key, write atomically. It is a journal file; nothing else in it is touched or reordered.
- **The runner fills in defaults** from the declaration before a run, so `input.config` always has every non-secret key.
- **Settings draws one group per tool the active template names** (decided 2026-10-23), from the declarations, in place of hand-written fields; each tool once, however many sections use it, and none for a tool without settings (the weekly todo). Listing every tool was rejected: settings would fill with tools I don't use. So a tool is set up after its section is added to the template; with no active template, or none that names a tool, there are no tool groups. Secrets saved for a tool the template no longer names stay in `secrets.json`.
- **A hand-edited value that doesn't fit** (`"symbols": "^GSPC"`) shows under its field as a problem, and the field shows the default; the run still gets the stored value and reports it as its own error.

How it is built (`tools/config.rs`, `Setting` and `Kind` in `tools/mod.rs`; TPL-7):

- `config::groups` (the `tool_settings` command) reads the active template's tools in order and builds each group: for an ordinary setting the stored value, checked, or the default; for a secret only `saved`, the number of non-blank lines. `config::set` (`set_tool_setting`) finds the declaration, turns text into a list for `Lines` (the textarea sends text), checks the kind, then the tool's `check`, and stores through `settings::set_tool_value` (which also removes a tool or `tools` object left empty, and refuses to overwrite one that isn't an object) or `secrets.rs`. An empty list is stored as nothing. Both commands answer with the groups as they now are.
- The runner passes `config::with_defaults(tool, config)` as `input.config`. Tools keep their own fallbacks (the stocks list), so a tool's tests can call `fill` without the runner.
- Declarations: `stocks` (Markets: `symbols`, a list, default S&P 500, Nasdaq, Dow), `calendar` (Calendar: `ics_urls`, a secret list, checked by `addresses`), `demo-stream` in debug builds (`delay_ms`, a number from 0 to 5000; `fail`, a switch).
- `Tools.tsx`, `ToolsSettings`: a tool with settings has a group (`config::groups`) whether or not the active template names it, since the agent reads my calendar and the markets through the same settings (2026-11-12; before, with no calendar section there was nowhere to give the address). Settings' Tools section shows them under Connections (`areas/settings.md`, "The Tools section"): a bordered box per tool (its title in the accent colour, and the template sections it fills, from `Group::sections`, when any), a field per kind: a textarea with Save and Cancel (and "Use the default" when the value isn't the default) for a list; the count with Add/Replace and Remove for a secret list; a checkbox; a number box saved on Enter or when it loses the focus. A refused value shows Rust's message under its field.
- Tests in `config.rs`: groups follow the template; an ordinary value lands in `.todayd.json` only and a secret in `secrets.json` only, never in what the page gets; refused values change nothing; a hand-edited value shows a problem; defaults; every built-in declaration is usable (unique keys, defaults that pass their own checks, no secret with a default).

### Sections in the editor

- **Everything is editable.** A section's text, tool-written or not, is ordinary text: I can type, tick, delete and select across it as anywhere else. Only two things are protected, as entry markers are: the header bar, and a `pending` section's body while its tool runs.
- **A card.** A shown section is a rounded card faintly tinted with its colour: the marker line and the heading under it are drawn as the card's top (a dot of the colour, the title in that colour, the buttons at its right end, shown on hover: refresh (tool sections on today) and hide (every section)); its body lines are the rest of the card (`cardLines`: line decorations). Signed changes in a section (`+0.36%`, `(-197.26)`) are green or red. Done checklist items fade, faintly struck through. (2026-11-04, at the developer's wish, the app "too crowded with texts" and "dull", with Google Keep as a reference. Before that a quiet bar with a stripe and no fill, from UI-1 on 2026-10-24: a filled bar alone drew the eye from the writing; a faint tint over the whole section reads as a block instead.) In v0.1 a title is renamed in the template (or in the file elsewhere), not on the bar.
- **An emptied section starts again as its template starts it.** A deletion that leaves a section's body blank puts the active template's text for that section there, with the cursor at its end: `- [ ] ` under Today and This week in the starter (`refill` in `sections.ts`; one undo step with the deletion). So an empty checklist's box can't be deleted: the section is at its start. Rust gives the editor the texts with the day (`OpenedDay::starts`, by section id, from `section_starts` in `lib.rs`; none without a template). A section the template gives no text, or one that is blank as the day opens, still draws one row under its bar, in the card, to write in: the blank line after the bar, when a marker follows it (`emptyRow`; the file's last line is the log's and isn't taken). (The developer, 2026-12-19: with every item of This week deleted, the card ended at its bar and the line to type on was drawn outside it, with no box; "the plugin's template has one empty checkbox always. The initial must follow that".) Rejected, built first that day: a box left only when the deleted text was a checklist, which Backspace could then take away; the start is the template's to say, not the deleted text's.
- **Colours.** Ten named colours, each with a light-theme and a dark-theme shade, so both themes look right. Default: a neutral grey. Clicking a bar's dot opens the ten to pick from (no colour picker, decided 2026-10-24). A pick changes the day's marker (undoable) and, on today, the active template's marker for that section too, so the next days keep it (`set_template_color`); on a past day only that day changes.
- **Hidden** takes the section out of view: it shows only as a small pill (a dot of its colour, its title, and a checklist's ticked count, `2/5`, on a tint of its colour) in one row at the right, above all the sections. Clicking the pill shows the section. The row ends with "Show all" (when any is hidden) and "Hide all" (when any is shown), drawn as eye icons with those names as labels. A section hidden on one day is hidden on every day, past and new, until shown again (by section id, on this computer). "Show all" and "Hide all" act on every section, including ones the day on screen doesn't have. In a thread's view the row still shows while the sections are out of sight with the rest of the day, so a pill, "Show all" and "Hide all" first go back to the day (a pill then scrolls to its section); before 2026-11-04 they did nothing visible on the desktop. (Until 2026-10-24 a hidden section kept its whole bar. Chips in place, with hidden neighbours sharing a line, were tried first that day and dropped: hiding the first and last of three put chips above and below the middle one.)
- **Pending**: the header bar shows "writing…"; the body shows the text so far, or "Loading <title>…" while there is none.
- **Log divider**: drawn below the last section whenever a day has sections. Display only, nothing in the file.
- **Entries ignore sections.** Merging and deleting entries act on entries only; the pause rule and Ctrl+Enter look at the last entry, after all sections.
- **Edit stamps.** A change to a tool section's text in Todayd (adding or removing anything but spaces and tabs, as for entries) sets `edited` in its marker, with the same code that stamps entries. Plain sections aren't stamped: nothing refreshes them. Edits made in other editors are not stamped.
- **Refresh** re-runs the section's tool, on today only. If the section has `edited`, it asks first ("You edited Markets at 09:30. Replace it?"); otherwise it replaces at once. The body is cleared and the new text streams in; when the run ends, `filled` is set to now and `edited` removed. Tool writes are not undo steps: the question is the safeguard. Known gap: an edit made in another editor isn't stamped, so refresh replaces it without asking; accepted, since refresh is always my click.

How it is built (`sections.ts`; TPL-1 step 4):

- `parseSectionMarker` and `sectionMarkerLine` are TypeScript copies of the Rust ones in `daylog.rs` (the reference), as for entry markers; the headings rule copies `split_heading`. Change both sides together.
- A StateField finds the sections (markers before the first entry) and draws: the top row (chips, Show all, Hide all) as a block widget before the first section; each shown section's bar as one block widget replacing the marker and heading lines; each hidden section replaced by nothing, from its marker to the line before the next section (the last one keeps its blank lines, which lead to the log); the log divider after the last section's last line of text. Bars and hidden sections are atomic, so the cursor steps over them.
- Bars are guarded like entry headers, by the same code (`protectHeaders` in `entries.ts`): typing at a bar's end goes to the line below, at its start onto the line above; a deletion may take a bar only together with text on both sides. Hidden sections are guarded together with the bar after them (or to their end, when last), so text can't be typed into a hidden body by accident.
- A section that holds a change waiting for me (an agent's suggestion, a merge conflict) is shown whole, though hidden or longer than its fold, until the change is approved or rejected; then it is hidden again (the developer, 2026-11-13: a suggestion for a hidden weekly todo went unseen). What is hidden doesn't change for it: conflicts.ts gives where its changes start through the `heldOpen` facet, and `isHidden` and `foldOf` in `sections.ts` answer "shown" for a section holding one. Its Hide button does nothing meanwhile. Rejected: a count on the hidden section's pill (a second step before seeing what I asked for).
- Hide (the bar's button), show (a chip), Show all and Hide all change the view (`viewField`): whether sections are hidden by default, set by Show all and Hide all, and the ids that differ from that, changed by the bar's button and the chips. The app keeps it as the `section_view` preference (`prefs.rs`). The document doesn't change, so nothing is saved to the day or added to undo. The editor follows the preference while mounted, since it can load after the first day opens.
- Live sections (step 5): `applyRun` takes `section-run` events. While a run goes (a `pending` section on today, or a refresh), the bar says "writing…" and the run's text so far is drawn over the body as plain text ("Loading <title>…" before any); the body's lines can't be edited, the blank lines after them can. The document changes only when the run ends, in one change outside the undo history: done writes the text, sets `filled` and clears `pending` and `edited`; an error empties a `pending` section and leaves a refreshed one as it was, and the bar shows the message and Retry. Events of older runs, and results for a section nothing here is writing, are ignored. A refresh marks the section before calling Rust and takes the first run id it hears of, since a quick tool can finish before the command returns.
- Refresh shows on tool sections on today, when nothing runs. If the section has `edited`, it asks first in the app's own dialog (`dialog.tsx`; a native dialog was used until 2026-10-23).
- A `pending` section on another day shows "Didn't finish" and is editable.
- `edited` stamps: a filter like the entries' one stamps tool sections (not plain ones) on user changes that add or remove non-whitespace text; the marker change joins the edit's undo step. As for entries, an edit that brings the body back to its text before the first stamp in this session (spaces and tabs aside) puts back the stamp it had then (`baselines`); a run that writes the section drops that baseline.
- Selections (UI-3): a bar, or a hidden section's text, that a selection takes in is drawn with the selection colour (a hidden one on its chip), as entry headers are. Copy, cut and drag leave section marker lines out; the heading line stays as the title. Moving one by dragging is refused, as for entry headers.
- Wiring (step 6, `App.tsx`): today is opened with `start_day` (its existing file, or a new one from the template), then `run_pending`. The automatic switch at the day's end opens the new today with `read_day` and sets `templateDue`; the next click or key in the note, or window focus, opens it again with the template (that key is held back, since the editor is replaced). "Add today's sections" is a banner on today when a template is set and the day, as opened, has a file without sections; `add_sections` saves nothing itself, so the app saves first, then shows the day Rust returns.
- Settings: the Day section picks the template (or none) and the week start (2026-11-12; "Daily template" was a section of its own). Picking `default` creates the starter `default.md` (Today, a plain checklist, then This week, the weekly todo; a third plain section, Notes, until 2026-11-13) if no file of that name exists; it never overwrites one.
- Colours: `--color-section-<name>` in `colors.css` for the ten names, and `neutral` for no or an unknown colour; each redefined for the light theme. The names are `COLORS` in `template.rs` and `sections.ts`: change both together.

### Weekly todo

- The section is copied from the same section on the latest earlier day of the same week, so each day's file stands alone. Editing an earlier day's copy doesn't change later days until refresh copies it again.
- A new week starts from the section's text in the template (a checklist `- [ ] ` in the starter; a bullet list or nothing if I write that instead); last week's list stays on last week's days. Last week's unticked items are not carried into the new week: what goes on is mine to choose (the developer, 2026-11-13).
- On the first day of a week with the section, there is nothing to copy, so the section has no refresh button.

How it is built (`tools/plan.rs`, `tools/weekly_todo.rs` until 2026-12-27; TPL-2):

- Gone since 2026-12-27 (`areas/plan.md`): a template's section that still names it is left out of new days. What follows is how it worked.

- The tool pushes `previous`'s body when its date is in the same week as the day being filled (chrono's `NaiveDate::week(week_start)`), else the template's body. The runner already finds `previous` and passes `week_start`.
- "No refresh button" is decided in Rust: the `Tool` trait has `can_refresh(&input)` (true by default; the weekly todo says whether it has a list to copy). `start_day`, `add_sections` and `read_day` return `no_refresh`, today's tool sections whose tool says no, and the editor leaves their refresh button out. `refresh_section` refuses them too ("Nothing to refresh from").

### Stock market

- The section lists the indices in `plugins.stocks.symbols` in `.todayd.json` (Yahoo Finance symbols, e.g. `["^GSPC", "^IXIC", "^N225"]`), in that order; with no setting, the S&P 500, Nasdaq Composite and Dow Jones. In v0.1 the list is edited in the file; a form for tool settings is TPL-6.
- One list item per index: name, latest value, change since the previous close in percent and points, then when: a price from an open session shows its local time (`· 10:42`); a close shows its day in the market's time zone (`- **S&P 500** 7,757.17 +0.58% (+44.60) · close Oct 21`). The first version showed the close's local time, which half a day ahead of the market read as a live price from 05:31 that morning.
- Data comes from Yahoo Finance's chart endpoint, keyless and unofficial (see Decisions). An unknown symbol is a `Config` error naming it; no answer is a `Network` error. Either way nothing is written to the file.
- Hiding and refresh are the general ones: hidden on every day until shown, refresh fetches current numbers.

How it is built (`tools/stocks.rs`; TPL-4):

- One request per symbol (`/v8/finance/chart/<symbol>?range=1d&interval=1d`), all at once in a `JoinSet`, so a stopped run aborts them. The price is `regularMarketPrice`, the change is against `chartPreviousClose`, the name is `shortName`. The session is open when the price's time is inside `currentTradingPeriod.regular` (until the next session opens, Yahoo reports the one that ended); the market's time zone is `gmtoffset`.
- `Context` holds the shared `reqwest` client (rustls, a `todayd/<version>` user agent, which Yahoo needs; 15 s per request). The runner creates one and lends it to every run.
- Tests parse a saved answer and check the formatting; `cargo test -- --ignored live` fetches real quotes.

### Today's calendar

- The section lists the day's events from the calendars whose secret iCal addresses are saved in settings ("Calendar": one address per line, several calendars merged). The addresses are a secret (`calendar.ics_urls` in `secrets.json`); settings shows only how many are saved, with Add/Replace and Remove.
- "The day" is the day file's calendar date, midnight to midnight in this computer's time zone, as Google shows it; not the journal's `day_start`.
- All-day events first (`- All day: Mom's birthday`), then timed ones by start (`- 09:00–09:30 Standup`; one with no length shows its start only). A part on another day shows as `…` (`- 23:00–… Into tomorrow`). No events: `No events.`
- Repeating events, their skipped dates and changed or cancelled occurrences are followed. Cancelled events and invitations I declined are left out. An event on two of the calendars shows once.
- Errors name a calendar by its place in the list, never by its address. A reset or wrong address (Google answers 404) is a `Config` error asking to set it again; an answer that isn't a calendar too.
- Google's feed is cached on Google's side, so a changed event can take a while to reach a refresh; not measured.

How it is built (`tools/calendar.rs`, `secrets.rs`; TPL-5):

- `secrets.rs` (get, set, remove) writes `secrets.json` atomically, created `0600` (and narrowed again on every write). `Context::new` takes the secrets' folder (the pod: the journal's), `Context::per_journal` a way to find it from the journal's root (the app); the runner lends each run `ctx.for_plugin(name, root)`, so `ctx.secret(name)` reads only `<tool>.<name>`. The page reads and writes the addresses through the tool settings commands ("Tool settings"); the calendar's `check` accepts http(s) only and reads `webcal://` as `https://`.
- The feeds are fetched side by side and parsed by hand (unfolding, parameters, escapes; components nested in an event, like alarms, are skipped). Repeating events are expanded with the `rrule` crate, in the event's own zone (`chrono-tz`), so a weekly event keeps its local time across clock changes; all-day events are expanded as midnight UTC dates. `UNTIL` is made UTC before the crate sees it (Google gives a date for all-day events). Zones the crate doesn't know (Outlook's Windows names) and floating times are read in this computer's zone (`iana-time-zone`). "This computer's zone" is `TZ` when it names a zone, else the system's (`local_zone`): a pod is told its zone in `TZ` (at the unlock) while its `/etc/localtime` says UTC, and `iana-time-zone` reads only the latter, so on the hosted pod an evening event was listed hours early (found 2026-12-11).
- Whose declines count: the owner is the calendar id in a Google address (`/ical/<id>/private-.../basic.ics`) when it is an email address; other feeds keep declined events.
- Tests run a Google-shaped feed (zones, a clock change, overrides, exceptions, declines, all-day and multi-day events). `cargo test -- --ignored live --nocapture` fetches the addresses saved on this computer and prints only counts.

### Tool contract

v0.1 tools are built-in Rust modules behind one trait: `weekly-todo`, `stocks`, `calendar`. External commands (JSON on stdin, markdown on stdout) and skills (run by the pod) come later as further implementations of the same contract, so the input is plain data.

```rust
pub struct FillInput {
    pub date: String,               // the day being filled, "2026-10-20"
    pub now: String,                // local time of the run, "07:02"
    pub section_id: String,         // "weekly"
    pub template_body: String,      // the section's body in the template (an agent's prompt, later)
    pub previous: Option<Previous>, // this section on the latest earlier day that has it
    pub config: serde_json::Value,  // .todayd.json → plugins.<name>
    pub week_start: Weekday,
    pub max_lines: Option<usize>,    // the most lines wanted (a section's limit); see Size
}
pub struct Previous { pub date: String, pub body: String }

pub trait Fill: Send + Sync {
    fn name(&self) -> &'static str; // "weekly-todo"
    async fn fill(&self, input: FillInput, ctx: &Context, out: &mut Sink)
        -> Result<(), FillError>;
}
```

- **Output is the section body only**, as markdown. The runner writes the marker and the heading, and refresh keeps them (updating only `filled` and `edited`), so a tool can't change anything outside its body.
- **Streaming.** A tool writes through `out.push(text)`, which appends to the body; the body is the concatenation of all pushes, complete when `fill` returns `Ok`. A tool pushes once; an agent pushes as tokens arrive. Pushes only append (no rewriting what was shown).
- **`previous`** is computed by the runner, not looked up by the tool: the same section id on the latest earlier day that has it, with that day's date. The weekly todo checks itself whether that date is in the same week.
- **`Context`**: `ctx.http()`, a shared HTTP client with a timeout (built in TPL-4); `ctx.secret(name)`, only this tool's own entries in `secrets.json` (stored as `<tool>.<name>`, e.g. `calendar.ics_urls`; TPL-5). No file access: a tool never reads or writes the journal itself.
- **Errors** are short messages shown on screen: `Config` ("Set your calendar's address in settings"), `Network`, `Failed`; the runner adds `Timeout` and `TooLarge`.
- A template naming an unknown tool gets its section with an empty body and "Unknown tool '<name>'" on screen; the rest of the day is created normally.
- A dev-only `demo-stream` tool pushes a paragraph word by word, to check the streaming path in the running app before any agent exists. It is not offered in templates.

### Runner

- Rust. Opening today with no file: parse the active template, start every tool as its own async task, wait up to 0.5 s, build today's text (sections with what has arrived, `pending` markers) and write it through `write_day`.
- Progress goes to the webview as events, batched about every 50 ms. Each event carries the whole body so far, not only the new piece, so an editor that opens today mid-run, or missed events while another day was open, catches up from the next event; the editor adds what it doesn't have yet. A body is at most 16 KB, so this costs nothing on one machine.

  ```
  { date, section_id, run_id, kind: "progress", body }
  { date, section_id, run_id, kind: "done", body }
  { date, section_id, run_id, kind: "error", message }
  ```

- `run_id` identifies one run; the editor ignores events from a run that is no longer current (for example a refresh pressed twice).
- Limits per run: idle (no push for 30 s), total (5 minutes), size (the running total over 16 KB or 200 lines). A run over a limit is stopped, its partial text removed, and the section shows the error. Keeping text cut at the size limit was rejected: truncated markdown could leave an open code block or a broken list.
- Refresh: the "replace your edits?" question comes before the tool runs. Refresh doesn't write `pending` to the file: if the app closes mid-refresh, the file still has the old content.
- Which tools may run on this computer (`state.json`) is reserved for external tools and not built in v0.1: built-in tools ship with the app.
- For a journal with a pod, the pod runs the same runner (SYNC-6, `epics/done/pod-sync.md`): it makes today, runs its tools and writes their results into the file; devices get the file by sync and the run's events over the pod's WebSocket, which the editor applies like its own. A device runs tools itself only when the pod can't be reached. The tools' secrets are synced between the pod and its devices.

How it is built (`runner.rs`, `plugins/`; TPL-1 step 3):

- The runner core is plain Rust over `Journal`; the Tauri side passes in the tool lookup and an emit callback (the `section-run` event), so tests use fake tools and tokio's paused clock.
- Each run is two tasks: the tool's `fill` pushing into a channel, and a supervisor that collects the text, enforces the limits (aborting the tool task), sends progress at most every 50 ms, and settles the result. A push just before the end isn't sent as progress; it arrives with `done`. The `done` body is normalised: `\n` line endings, one final line break.
- Where a result goes: while `start_day` is building today's file, into that file (finished: text and `filled`; running: `pending` and the text so far); if the run's day is open in the editor, nowhere (the event only; the editor applies it); otherwise into the file by the runner, re-reading it first (`DayLog::finish_section`). The UI calls `set_open_day` before reading a day and with `null` when none is shown; the runner checks it and writes under one lock, so the editor never reads a day mid-write.
- `run_id`s grow across all runs. A refresh replaces a run of the same section still going; the old one is stopped and sends nothing more.
- A failed or stopped run clears a `pending` section's text; a refresh that fails leaves the old text, since nothing was written for it.
- `start_day`, `refresh_section` and `run_pending` are refused for any day but today. A run with an unknown tool sends an error event and writes nothing.
- A result that ends while the editor is closing today (after its last save, before `set_open_day` moves on) isn't written by the runner. The UI keeps the latest event of every section from app start (`onSectionRun` in `api.ts`) and replays them when a day's editor mounts, so it is applied the next time today is opened; if the app quits first, the section stays `pending` and runs again.
- `demo-stream` is compiled into debug builds only. Config: `"plugins": {"demo-stream": {"delay_ms": 80, "fail": true}}`.

### Inputs

Built 2026-11-12 (TPL-9). A section's marker is a call: a name and its inputs. Before, the inputs were hidden (the calendar meant "today, ten lines, the addresses in settings"), and two sections of one tool could not differ.

```markdown
<!-- section calendar plugin=calendar color=green -->            today, 10 lines: as it always was
<!-- section week plugin=calendar days=7 lines=12 color=green -->
<!-- section europe plugin=stocks symbols=^FTSE,^GDAXI color=red -->
<!-- section rust plugin=research lines=6 color=blue -->
```

- **Every input has a default**, so a marker with none means what it always did, and no existing template or day changes.
- **A tool declares its inputs** (`Fill::inputs`, `tools/inputs.rs`), each a number in a range or a list with commas, and may check a value itself (`check_input`: a symbol must look like one).

  | Name | Inputs | Without them |
  |---|---|---|
  | `calendar` | `days` (1 to 14, from the day itself; several days are listed each under its date) | 1 |
  | `stocks` | `symbols` (Yahoo Finance symbols) | the symbols in settings |
  | `weekly-todo` | none | |
  | `to-read` | none: as many articles as `lines` less one, then the way to their list | |
  | any tool or skill | `lines` (1 to 50: how many lines the section shows) | 10 |

- **An input takes its setting's place for that section alone** (`inputs::resolved`): `symbols=` wins over the symbols in settings, and a section without it uses the settings. Two markets sections can so differ.
- **A tool's inputs and a skill's request stay different things**: a tool takes `key=value` on the marker, a skill is asked in words, the text under its heading. A skill takes only `lines`.
- **Secrets are never inputs.** A template travels with the journal; the calendar's addresses stay in settings.
- **The day keeps them**: its marker is copied from the template, so Refresh runs with the inputs the day was made with. Changing an input in the template counts as a change to apply to today, and the section is filled again.
- **What doesn't fit is marked in the template editor** (`template::check`: an input the tool doesn't take, a value out of range, one given twice, one written after the colour), and left out of a run, so a template written by hand still makes its day.
- **`lines` moves the fold** too (`linesOf` in `sections.ts`).
- Mixed versions: an app from before 2026-11-12 reads a marker with inputs as having none and no colour, and moves them behind its stamps if it rewrites the marker, where they are no longer read. Update every device before using inputs.

### The agent and my template

Built 2026-11-12 (TPL-9; `pod/src/agent/tools/template.rs`, guide `core/guides/templates.md`).

- `read_template` gives the agent the active template as its file, and what a section can name: each tool and skill with its inputs (from the declarations, so a new tool or input needs no change to the guide).
- `propose_template_change` takes the whole template as it should be. It is checked as the editor checks what I type (`template::check`); a draft with a problem goes back to the model to correct, never to me.
- **Nothing is written to the template.** The draft is kept as a suggestion beside it (`.todayd/conflicts/`, as an edit to my own text is: my text against the agent's), and the template's editor shows it to approve or reject. Approving is an ordinary editor change, saved through the editor's own check. A new draft takes an earlier one's place.
- The agent's reply carries a link, `[my template](todayd:template)`, which opens the active template's editor (`TEMPLATE_LINK` in `src/memory.ts`).
- **Out of its reach**: any secret; a template that isn't the active one; making or switching templates; applying without my approval, in a workflow too (the tool isn't a step a plan can hold).
- A section that names a skill with my text under it is a small skill of my own; the agent drafting such a section ("every morning, tell me what changed in Rust") is the first step toward skills I write myself (`use-cases.md`).

### Skills in a section

Built with the agent epic's AGT-9 (2026-11-05; `epics/done/agent.md`, how the agent runs one: `areas/agent.md`); made a skill, and open to any skill, on 2026-11-11.

- A template names a skill as it names a tool (`plugin=yesterday`, `plugin=research`, or a skill of mine, `plugin=weekly-review`), and the pod's agent writes the section. What it is asked is the section's text in the template, followed by the skill's instructions; a skill other than `yesterday` needs that text ("What's new in Rust this week?" under a `research` section), and says so in the section without it.
- `yesterday` (TPL-3) summarises the last day with a log (Friday on a Monday, `skills::day_to_summarise`); with none, its section stays empty. Without text of mine its own instructions are the request (two or three casual bullet points, highlights only, under 60 words; made shorter and more casual on 2026-11-05 at the developer's wish); text of mine takes their place (a prompt of my own).
- It runs only on the pod, where the agent and its key are. The core knows every skill's name and title (`core/src/skills.rs`), so templates, labels and checks know it, and gives a device a stand-in (`skills::OnPod`) that says in the section that the pod writes it; refresh goes to the pod. The pod's runner is given the agent for every skill through its lookup, a closure (`runner::Find`).
- A skill that is off, or waiting for a tool that is (a research without the web), isn't run: its section says what to turn on.
- It writes through the same contract: pushes to the section's body only, streamed by the runner, under its limits, except its idle limit (`Fill::idle`; a skill's is 150 s, as the agent thinks and reads before writing).

### Size

Built 2026-11-11. A section shows at most 10 lines (`template::SECTION_LINES`, mirrored as `SECTION_LINES` in `sections.ts`), and a template has at most 8 sections (`template::MAX_SECTIONS`).

- **The template owns the limit; a tool isn't told it writes for a template.** The limit is an ordinary input (`FillInput::max_lines`), as the date is. A tool that lists things gives that many lines, the last saying what it left out ("and 13 more events"; `tools::shortened`, used by the calendar and the markets). The agent calls the same tools with no limit and gets everything.
- **The weekly todo gives all of its list**, whatever the limit: it is my own text, and a line left out would be a todo lost.
- **A skill is told in its request** ("The section shows 10 lines: write no more than that"). The same skill in a thread gets no such line.
- **The view folds what is over** (`foldOf` in `sections.ts`), whoever wrote it: after the tenth line a small row says how many lines are under it and opens them. The file keeps every line. A section shows whole while the cursor is in its body (I am writing there), once opened until the day is left, and when something under the fold must be seen (a suggestion of the agent's, a search result).
- **The cap on sections is checked when a template is saved** (`template::check`). A template that already has more still makes its days.
- The safety limit on a run's output stays (16 KB or 200 lines).

## Proposed design

Not agreed; for after v0.1.

- **Tools written by other people** (raised 2026-10-23). A tool is a folder: a manifest (`plugin.toml`: name, command, its settings in the same fields as the Rust declaration) and the command, which reads the tool input as JSON on stdin and writes the section body as markdown on stdout. Installed per computer in the app config (`plugins/`), not in the journal, since trust is per computer; a template names it like a built-in, and a name that clashes with a built-in is refused. It runs, and receives its own declared secrets in its input, only once this computer trusts it (`state.json`). Its settings appear in settings like a built-in's, drawn from the manifest; a tool never draws its own settings screen.

  ```toml
  name = "calendar"
  command = "./calendar"
  [[settings]]
  key = "ics_urls"
  label = "Calendar addresses"
  help = "Google Calendar: Settings, your calendar, Integrate calendar, Secret address in iCal format"
  kind = "lines"
  secret = true
  ```


## Decisions

- **A marker is a call: a name and its inputs, written out** (2026-11-12, the developer: the name `calendar` hid what it was called with). As Obsidian's Templater and Dataview, Logseq's macros and org-mode's dynamic blocks do: what a use needs is written where it is used, and only accounts and secrets live in settings. Rejected: more settings per tool (two sections of one tool couldn't differ); a second tool for each variant (`calendar-week`).
- **The agent drafts a change to the template; it never writes it** (2026-11-12). A template shapes every day to come. Rejected: writing at once with an undo, as it writes a reminder; letting a workflow hold it as a step.
- **The draft is the whole template, one suggestion** (2026-11-12). Line-by-line suggestions were rejected for now: a template is a dozen lines, and a new section's marker and heading must land together.
- **Tool, skill and template are the three concepts; plugins are gone** (2026-11-11, the developer: the four words had been used loosely). A code plugin was a tool whose result goes into a section, and an agent plugin a skill whose answer does; `read_calendar` already borrowed the calendar plugin's code. Rejected: a template as a list of skills only (the weekly todo, the markets and the calendar would each need a model run, and today they work without the agent's key and when the pod isn't reached); a "section filler" as a fourth concept (in the code the runner still needs one contract for both, `Fill`, but it is not a concept of its own); renaming `plugin=` and `plugins` in the files (day files are never rewritten for a rename, and reading two spellings forever buys nothing).
- **A tool isn't told it writes for a template; the size is an input** (2026-11-11). A "template mode" per tool was rejected: one tool with one behaviour serves the template and the agent. Cutting the text at the limit was rejected again, as for the safety limit: the tool shortens its own list, and the view folds the rest.
- **Template, section and tool are separate ideas** (2026-10-19). The template is layout only; a tool fills one section. Treating "template" and "tool" as one thing was the source of confusion in the first brainstorm.
- **Both deterministic code and AI agents fill sections, through the same shape** (2026-10-19). A tool system for code only, with AI added separately, was not wanted: the agent is meant to become the core of the app.
- **Any section can be hidden, on every day until shown again** (2026-11-03, replaces hiding per day from 2026-10-19, at the developer's wish: moving between days should keep what is hidden). Only tool sections were hideable at first; one rule for all is simpler, and a plain section can distract as much (plain sections included since 2026-10-20).
- **The week start is a journal setting, Sunday by default, and everything that shows or counts a week follows it** (2026-11-13; Monday by default from 2026-10-19). The day list and the date picker drew weeks from Sunday, fixed, while the weekly todo and search read the setting: in My Journal the list started over on a Monday, a day after the day list's line. Rejected: one fixed week from Sunday with no setting. A reminder's "Next week" stays Monday at 9: the work week, not the calendar's.
- **Sections are marked by a comment line and a heading** (2026-10-19, Q1). The comment carries identity (id, tool, colour, state) and the heading is the visible title. A heading alone was rejected: renaming it would break the link to the template, and subheadings couldn't be told apart from section starts. A comment alone was rejected: the file would read as unlabeled text in other apps.
- **Sections sit in the preamble, not as special entries** (2026-10-19, Q1). As entries they would collide with every entry rule: emptying deletes, the pause rule, merging, creation times.
- **Sections only at the top, the log always last** (2026-10-19, Q1). Sections below the log (an evening review) were considered: every "end of the log" rule (typing at the end, the "new" header, Ctrl+Enter, appends from other writers) would have to become "before the first bottom section".
- **No "Log" heading in the file** (2026-10-19, Q1). The app draws a divider instead, so a day's format is the same with or without sections and there is no extra line to protect.
- **The first entry starts below the last section by the existing rule** (2026-10-20). With no entries, typing on a new line below the last section's text starts the first entry, as typing below the last text does today; the divider and "new" header show where. Starting it only below the divider was rejected: the divider isn't in the file, so it gives no position other writers could use.
- **The hidden state is a preference of this computer, not in the day files** (2026-11-03, replaces the section marker from 2026-10-19). Writing it to the markers was rejected: showing or hiding on one day would rewrite every other day's file, or files would have to change just by being looked at. A journal setting in `.todayd.json` was rejected: a phone and a desktop can want different things on screen. One view serves all journals on the computer, so a section id hidden in one is hidden in the others.
- **"Show all" and "Hide all" set a default, not a list of ids** (2026-11-03). Acting only on the ids of the day on screen was tried first and dropped the same day: a day with a section of its own (`notes` on some days) showed it after Hide all, with "Hide all" offered again.
- **Today's file is written from the template when today is opened** (2026-10-19, Q2), as Obsidian's daily notes do. Rejected: showing the sections at once but writing the file only at my first change (it avoided files for days I write nothing, but every launch before that reran every tool, and a restart could show different content, for example a new AI summary, than I had already read); keeping tool output in a cache outside the file until the first write (a second, hidden store); a "Start the day" button (easy to forget, as Ctrl+Enter-only entries were). The cost is files for days with only the template, handled by muting them in the day list.
- **Tools only run for today** (2026-10-20). Rerunning a past day's unfinished section, or refreshing a past day, would put today's data (stock numbers, events) into a past day.
- **Not at midnight unattended** (2026-10-20). The automatic switch to a new untouched today at the day start would otherwise run tools while nobody looks; the template waits for my next interaction.
- **Template-only days are muted in the day list, not left out** (2026-10-19). Leaving them out was rejected: the day's market numbers and calendar are in them and should stay reachable. "No log" means only sections: entries or free preamble text count as a log, so hand-written days from before entries existed aren't muted.
- **Today appears after 0.5 s, and slow tools fill in afterwards** (2026-10-19). Replaces waiting about 5 s for every tool before one write: today should appear as soon as possible. A slow section is marked `pending` in the file and shows "Loading …" on screen; writing the "Loading" text into the file was rejected, because a crash or close mid-load would leave it there for good.
- **Templates are markdown files in the journal, in the day file's section format, several of them with one active** (2026-10-19, Q5). Rejected: a list of section names in JSON (no place for starting text or prompts, and a second format to parse); templates per computer (the phone and the pod must create the same days); a single template file (switching between a workday and a weekend layout was wanted). Chosen by weekday: later.
- **Editing the template asks whether today follows it** (2026-10-23, after the first look at TPL-6: the developer expected today to change). Rejected: always from tomorrow (the earlier rule; edits made for today didn't show), rebuilding today's sections from the template (loses ticks, typed text and fetched data), and asking per removed section that holds text (one question that warns about removal is enough). Switching to another template stays from the next day.
- **"Add today's sections" shows only when today has no sections; a template switch applies from the next day** (2026-10-20). Showing the button whenever a template section is missing was rejected: it would come back every time I deleted a section on purpose.
- **Secrets in their own `secrets.json` on this computer, not in `state.json` or the journal** (2026-10-19). In the journal they would travel with the notes. Mixed into `state.json`, every preference save would rewrite a file holding secrets, and the file couldn't be shared in a bug report. The OS keyring was deferred: more work and a keyring service to depend on; it is planned for when an LLM API key is stored.
- **Which tools may run is set per computer** (2026-10-19). Obsidian keeps tools in the vault and asks once whether to trust it; here the journal is synced and later shared with the pod, so it can only name tools.
- **Every section is editable, tool-written ones included** (2026-10-19, Q6). Read-only tool sections were considered (no edit tracking, generated data stays a reliable record), and a mode declared per tool (editable seed vs read-only generated). Rejected: the weekly todo has to be edited, and one rule for all sections is simpler and more fun to use. Two other tool behaviours were dropped earlier: sections refreshed automatically by their tool, and live sections shown but never written (like Obsidian's Dataview). Since 2026-11-10, on today only: a past day's sections are frozen with its log (`areas/day-log.md`, past days).
- **Refresh asks before replacing an edited section, using an `edited` stamp in the marker** (2026-10-19, Q6). A content hash in the marker would also catch edits made in other editors, but it is an opaque string in the file and needs one hash function in both Rust and TypeScript. The stamp reuses the entries' code and is readable. Only tool sections are stamped.
- **Tool writes are not undo steps** (2026-10-20). Making refresh one undo step conflicted with streamed text staying out of the undo history; the confirmation before replacing edited text is the safeguard instead.
- **Section colours are named, not free** (2026-10-19). A hex colour would look right in one theme only.
- **A new week's weekly todo starts from the template's text** (2026-10-20; changed 2026-10-22). It started empty at first, which showed as a bare section in the app check; the template's text lets me choose the list's format (checklist by default, bullets, anything). Carrying last week's unticked items was left for later.
- **v0.1 tools are built-in Rust code behind a trait** (2026-10-20). External commands (any language, JSON in and markdown out) were proposed first: they would add process handling, packaging and a trust screen without serving any v0.1 tool, since we write all of them. The contract is kept as plain data so commands and agents can implement it later.
- **Tools stream their output from v0.1** (2026-10-20). Agents will write their sections live, token by token, which makes the day feel interactive. Returning one string and adding streaming later was rejected: it would change the tool interface, the runner's events and how the editor takes results, the pieces v0.1 builds. Pushes only append; a mode that rewrites what was shown was left out as no known tool needs it.
- **Stream events carry the whole body so far** (2026-10-20). Events with only the new piece were rejected: an editor that missed some (another day was open, or today opened mid-run) would have a gap.
- **Tools return the body only; the runner owns the marker and heading** (2026-10-20). Keeps every tool inside its section. May be revisited if a tool needs to set its own title.
- **v0.1 has tools only** (2026-10-19). Its goal is the template format and the initial architecture; skills come later with the backend agents. The contract must still fit skills (slow, can fail, not repeatable), so that adding them doesn't change the file format.
- **A run's text is drawn over the section and written into the document only when the run ends** (2026-10-20, TPL-1 step 5). Applying each progress event to the document, as first specified, was rejected: autosave would write half an output into the file, and a refresh cut short (the app closing) would leave a cleared or partial section instead of the old text. The cost is that streamed text shows as plain text until the run ends.
- **Market data from Yahoo Finance's keyless chart endpoint** (2026-10-22, Q7). It is unofficial and may break or throttle, but needs no account, key or `secrets.rs`, and serves real indices (`^GSPC`, `^N225`). Rejected for now: Financial Modeling Prep's free tier (official, 250 calls a day, but an API key to store); Stooq's CSV address no longer works. If Yahoo breaks, a keyed source goes behind the same tool, chosen in its settings.
- **The calendar takes several addresses, and its day is midnight to midnight** (2026-10-22, TPL-5). One address was the first plan; each Google calendar has its own secret address, so work and personal calendars need a list, and adding it later would change the stored secret. The journal's `day_start` window (4am to 4am, like entries) was rejected: the section should match what Google shows for the date. Declined invitations are hidden; all-day events are listed first rather than left out.
- **No blank line after a section** (2026-10-24, the developer's finding). The runner wrote each section as marker, heading, content and a blank line; in the editor this showed as space between sections that the developer didn't want, and markdown doesn't need it (a comment line may follow text directly, as for entries). Sections are now written without it, and the bars' padding keeps them apart. Existing days keep their blank lines: the app doesn't rewrite them.
- **Tools declare their settings; the app stores them and draws the form** (2026-10-23, TPL-7). Rejected: a hand-written field and commands per tool, as the calendar had (every tool with a secret repeats the work, and people writing tools can't do it); a tool drawing its own settings screen, as Obsidian does (tool code in the webview, and logic out of Rust). Declared fields, like Raycast's preferences or VS Code's configuration schema, cover the settings the guiding tools need.
