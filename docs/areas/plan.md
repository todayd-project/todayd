# The week's plan

How planning ahead works: one page per calendar week, its files, the page in the app, how it meets the sections at the top of today, and the agent's tools. Built 2026-12-27 (the developer: "the app is too focused on today. I often want to plan a week ahead"; the model was a week page of tinted day cards, each a checklist). Code: `core/src/plans.rs` (the format and the text of every change), `Journal::read_plan`/`write_plan`/`day_into_plan` in `core/src/journal.rs`, `core/src/tools/plan.rs` (the two tools a template names), `src/plan.ts`, `src/PlanHeader.tsx`, the `plan` mode of `src/sections.ts`, `pod/src/agent/tools/plan.rs` and `core/guides/plan.md`.

## The files

- **A week's plan is one markdown file**, `plans/<the week's first day>.md` (`plans/2026-12-27.md`), for a calendar week by the journal's week start. Any week has one, past or to come.
- **It is written as the top of a day is**: a section `week` for the week's own list (what has no day yet), then a section for each of its seven days whose id is its date. One parser reads a plan and a day (`daylog.rs`), and the app draws a plan's cards with the code that draws a day's sections.

  ```markdown
  <!-- section week color=blue -->
  ## This week
  - [ ] Book the dentist
  <!-- section 2026-12-27 color=green -->
  ## Sunday, Dec 27
  - [ ] Water the ferns
  ```

- **A week with no file reads as a new plan** (`plans::skeleton`: every list one empty box), and no file is made until something is written: looking at next March makes nothing. A file written by hand or cut short is read with the sections it lacks put in (`plans::complete`); a whole one comes back byte for byte.
- **Sync**: `plans/<date>.md` is a synced path (`sync/paths.rs`) and merges by lines (`merge.rs`), a week with no base merging against a new plan. Lines changed in the same place on two devices show to settle, as a day's do.
- **Not in search or the link index** yet.

## The page

- **Opened by the signpost beside Today** in the left pane (`data-plan` in `DayList.tsx`), where the date picker was; the date picker, a way to a past day that is seldom wanted, sits at the end of the "Earlier · N days" row, or alone at the list's end when the list is short (the developer, 2026-12-27).
- **The head is one line** (`PlanHeader.tsx`; the developer, 2026-12-27: the head had too many buttons, "I care about this week or next week", and the dates are on the days' cards). The title is the week in a word: `This week`, `Next week`, `Last week`, another as `Week of Jan 10`. The two arrows after it step a week, and the calendar icon after them opens a month to pick any week from (the arrows are slow to a week far off), with the way back to this week under it from another; the way back to today is at the right. No dates, no second line.
- **To today's card** (`PlanJump`): the page opens at its top, where the week's list is, so while some of today's card is out of sight a small pill named for the weekday floats over the page's foot ("↓ Friday", "↑" when the card is above) and scrolls the card to the top. `App.tsx` measures the card against the page on scrolls, and on a slow tick for what typing moves.
- **The week's own list is headed "Any day"** on every week's page (`sections.ts`), whatever the heading in the file says (`## This week`, which was wrong under "Next week"). The file is not rewritten.
- In the pane the way in is a wide button beside Today, the signpost alone in it (no word).
- **One scrolling page**: the week's list, then a card a day, in the editor. Today's card says so; the days before it are dimmed. No card folds, hides or has a refresh (`sectionDay`'s `plan`).
- **Each day has its weekday's emoji** where a card's colour dot is (`DAY_EMOJI` in `sections.ts`; the developer, 2026-12-27: "creative (funny) emojis for each day of the week (instead of the green dots)", then "3 candidate emojis for each day and let me pick by tapping on the emoji"). A tap on the emoji shows that weekday's three; the one picked shows on that weekday of every week. The picks are a preference of the app (`day_emoji` in `prefs.rs`: seven numbers, Sunday first), so each device has its own; the file holds none. The week's own list keeps its dot.
- **A day's card is quiet and today's is in the accent** (2026-12-28; `cardColor` in `sections.ts`). A day's card is drawn in the muted colour of the colour set in use, and today's alone in its accent, title and "Today" pill with it; the week's own list keeps its marker's colour. Until then every day was the green its marker names: seven cards alike said nothing, today was told only by its pill, the green followed no colour set, and in the dark it was a murky olive close to the page (the developer, from two screenshots: "Are they the best color we can pick?", then of this, "ok better"). Drawn so only: the file keeps `color=green`, and a day's page draws its sections as before. A past day's card is not dimmer than the others yet, only its title.
- **The day's list on a day's page looks as its card does** (2026-12-31; `cardColor`): the section run by `plan` is drawn in the accent on today and in the muted colour on a past day, whatever its marker's `color=` says (the starter's green was the calendar's too, and was the plan's no longer). The file is not changed.
- **A row starts further in than on a day** (36px), which leaves the drag button its place in the card, its left edge under the emoji's (the developer, 2026-12-27).
- **More air between the cards than on a day** (`.cm-section-planned`; the developer, 2026-12-27).
- **A row moves by dragging** (`src/plandrag.ts`; the developer, 2026-12-27): a press in the square left of a row (24px; "a little bigger (square)"), where dots show beside the row the pointer is on and become a button under the pointer, carries the row (its line and the lines indented under it) to another card, the week's own list included, or to another place in its own; a line shows where it would land, Esc lets go. One edit of the text: it saves, mirrors into today and undoes as typing does. A list left empty keeps a box to write by; one it comes to loses its empty box.
- **Its head** (`PlanHeader.tsx`): the week in words, the weeks before and after, a month to pick any week from, "This week" from another week, and the way back to today.
- **It rides the page slot of a memory file**, named `plan:<week>` (`planFile`, as a skill is `skill:<name>`): `read_memory` and `write_memory` send that name to `read_plan` and `write_plan`, so it saves with the mtime check and takes in changes from disk as a day does.
- **Every row is a box** (the developer, 2026-12-27: "enforce the type of each row to only begin with `- [ ]`. When the day has no rows, it should always fill with one `- [ ]` as a placeholder"). A plain line or a bullet gets a box, a blank line goes, and a list with nothing in it has one empty box. Held in three places: the page as I edit (`src/planrows.ts`: what an edit leaves is made rows; a delete into a row's box takes an empty row whole and does nothing to one with words; a card's last row stays), a plan as it is read (`plans::complete`), and a list as it is written by the agent or carried from today (`plans::rows`). A row under another, indented, is a box too.
- **The box is drawn on the cursor's line too** (`boxesAlways` in `markup.ts`): elsewhere a line shows its markdown while the cursor is on it, but a plan's `- [ ]` has nothing to edit. The cursor never rests on a card's bar (`planCursor` in `sections.ts`): it opens at the end of the first row, and a click in a gap goes to the end of that card's first row.

## Search

- **The plan is a kind of result of its own** (the developer, 2026-12-27: "the search should include the plan as a section (Days, Notes, ...)"): "Plan" among the types to pick, and a group "Plan" after the reminders, a row each with its day (`Mon, Dec 28`) or its week (`Dec 27 – Jan 2`). A result opens the plan on its week.
- **Read at each search, not indexed** (`search::more::plans`): the plans are a file a week, a few lines each, as the reminders' lists are; at ten years of weeks that is some five hundred small files.
- **A row a day already has is the day's result**: a row of a day that has come is left out when that day's file has it (its "Today" section showed the plan), so it is found once, under Days. Rows of days to come, of the week's own list, and of days whose file doesn't have them are the plan's.
- A time said in the search (`next week`, `oct 22`) limits the rows to its days, and the week's own list to weeks that reach into it.
- The MCP server's `search` finds them too, under "In my weeks' plans" (`mcp/src/read.rs`, 2026-12-28). Not yet in the pod's agent's own search of the journal: it reads the plan with `read_week_plan`.

## Settings

- **Nothing of the plan is a setting** but the day the week starts on, which was there (Settings, Day: "For the day list's weeks and the week's plan"). The emojis are picked on the page.
- **Tools lists it**: "Plan" among Built in, on a pod and on this computer (`BUILT_IN` in `Tools.tsx`, `LOCAL_BUILT_IN`): it fills Today's list, and on a pod the agent reads and changes the plan.
- **A template that still has the old "This week" section needs no change**: a section run by `weekly-todo` is left out of new days, with nothing said (`template::load`); the template's file stays as written, and its editor says at that section that the tool is gone and the section can be removed.

## The plan and today

- **One section at the top of today shows the plan**: the one filled by the tool `plan` shows today's list. A template names it (`areas/templates.md`); the starter has it. The week's own list is on the plan's page only: the tool `weekly-todo`, which showed it on each day ("This week"), is gone (the developer, 2026-12-27, once rows could be dragged from the week's list to a day).
- **Filled from the plan** as the day is made (`tools/plan.rs`); a day with nothing planned starts with the template's text.
- **A change on either side is written to the other.** A save of a day whose plan section changed goes into its week's plan (`write_day` in `src-tauri`, `Journal::day_into_plan`, `plans::changed_in_day`); a save of a plan goes into the section of each of its days whose list changed (`Journal::write_plan`, `plans::changed_in_plan`, `plans::into_day`). Only the lists that changed are carried, so a section still being filled, or one whose tool failed, never empties the plan.
- **A day that has ended follows too** (2027-01-02; the developer: a row checked off on a past day's card was still unchecked on that day's page). Until then only today did, and a past day kept its section as a record of what it showed, so the one list read two ways. A day with no file, or no section that shows the plan, gets nothing: no day is made by a plan. Another week's plan never touches a day.
- **The pod's agent still writes into today only** (`into_today` in `pod/src/agent/tools/plan.rs`): its tools reach `plans/` and today and nothing else of the journal, and a past day was left out of that reach.
- **Nothing carries over by itself**: an unticked line stays on its day. Moving it is mine to do, or the agent's when asked.
- **This week's first plan starts from today** (`plans::seeded`): a week with no plan file opens with today's list, and with the list of a "This week" section left on today from before, so what was written there is not lost. That old section is then only text on its day.

## The agent

- **Three tools** (`pod/src/agent/tools/plan.rs`, guide `plan`): `read_week_plan` (a week's lists, each named as the other tools take it), `add_to_week_plan` (a line on a day's list or a week's own) and `change_week_plan` (tick, untick, reword, move to another list or week, delete; the line found by its text). Named apart from a workflow's plan.
- **A local journal's agent has the same three** (`mcp/src/plan.rs`, 2026-12-28; the developer: "Do it", on hearing they were the pod's only): the same names, inputs and descriptions (`core/src/mcp_tools.rs`), offered through the guide's `local:` line, written through `Journal::change_plan`, so today's list follows as when I type on the page. Written at once, with no suggestion to approve, as on the pod.
- **Written at once**, as a reminder is: through the store with the plan's rev, then into today's sections for this week's plan, as the app does. They reach only `plans/<a date>.md` and today.
- **The conversation model uses them itself** (`LIGHT` in `agent/mod.rs`), as it does the reminders' tools.
- **A local journal's agent has none** (`pod_only`), and the MCP server has no plan tool.

## Decisions

- **The plan is where the lists live** (the developer, 2026-12-27: "replace the This week plugin with this feature by having one calendar week to-do list at the top of the weekly plan"). For an evening "This week" on a day was a window onto the week's list; it was taken out the same day, and Today stays as the window onto the day's.
- **The same format as a day's sections**, not a new one: the cards, the checkboxes and the parser were there, and the file still reads as plain markdown.
- **Suggested and not built**: unticked lines offered to move on at a day's or week's end; the plan in search; a plan tool for the MCP server; a week's heading that says which week it is.
