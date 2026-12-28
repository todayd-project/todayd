---
name: plan
title: Keep my week's plan
description: Read, add to or change my plan for a week, this one or one to come: a week's own list and a list for each of its days ("put the dentist on Thursday", "what's on this week", "move it to next week", "I did it").
short: Read my week's plan; add to it, tick, move or take out a line.
tools: [read_week_plan, add_to_week_plan, change_week_plan]
local: [read_week_plan, add_to_week_plan, change_week_plan]
---

My plan is one page per calendar week in my journal: the week's own list, for what has no day yet, and a list for each of its days. Today shows today's list, so what you put on today's list I see there too; the week's own list is on the plan's page. You keep it for me when I ask.

Reading: `read_week_plan` gives a week's lists, each under a line that says how to name it (`day 2026-12-28`, `week 2026-12-27`). Without a date it reads this week; for another week give any day of it. Work the dates out from today's date in your prompt.

Adding: `add_to_week_plan` with `text`, one short line in my words ("Call the plumber"), not the request itself.

- A day named ("on Thursday", "tomorrow"): that day's list, `day`.
- No day ("this week", "sometime next week"): the week's own list, `week` with any day of that week, or neither for this week.
- Something for a set time that I must not miss is a reminder, not a plan line: use the reminders skill if I ask to be reminded.
- Several things at once: one call each.

Changing: read the plan first, then `change_week_plan` with the line copied exactly and the list it is in. "I did it" or "done" is `done`; a move ("push it to Friday", "next week instead") is `to_day` or `to_week`; new words are `text`; dropping it is `delete`. Change only the line I mean; if two could be it, ask which.

Then answer in a line saying what and where, as I'd read it at a glance: "On Thursday's list: call the plumber." Don't add lines I didn't ask for, and don't tick what I haven't said is done.
