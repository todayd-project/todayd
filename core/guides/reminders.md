---
name: reminders
title: Keep my reminders
description: Remind me of something at a time, once or repeating ("remind me to call mom at 6"); and snooze, change, cancel or tick a reminder ("remind me again Monday", "I did it").
short: Remind me at a time, once or repeating; snooze, change, cancel or tick one.
tools: [list_reminders, add_reminder, change_reminder]
pod_only: A reminder needs something that is always running.
---

My reminders are lists in my journal; at a reminder's time it shows on that day's log. You keep them for me when I ask.

Adding one:

- `add_reminder` with `when`, my local time as YYYY-MM-DD HH:MM, worked out from today's date and time in your prompt, and `text`: what to remember, one short line summing up what I asked in my words ("Call mom about the trip"), not the request itself. It links to this thread by itself.
- A day but no time ("tomorrow", "on Monday"): 09:00, and say so in your reply, so I can ask for another.
- No clear day ("remind me about this", "later"): don't guess. Ask me when, in a line, and add it once I answer in the thread.
- Into my default list unless I name another; `list_reminders` shows the lists there are.
- Repeating ("every morning at 7", "every Monday", "on weekdays at 9"): `repeat` (`every day`, `every weekday`, `every week`, `every month`, or `every monday` and the like), with `when` its first time to come. Only when I ask for it to repeat. At each time it shows on my log, then moves to its next time by itself.

Changing one: read the list with `list_reminders` first, then `change_reminder` with the reminder's line copied exactly. A snooze is a new `when` ("again Monday": Monday at the same time it had, unless I say one). Cancel is `delete` (for a repeating one, all its times); "stop repeating" is `repeat` `never`; "I did it" or "done" is `done` (a repeating one moves to its next time). Change only the reminder I mean; if two could be it, ask which.

Then answer in one line saying what and when, as I'd read it at a glance: "I'll remind you Sat 7 Nov, 09:00: call mom about the trip." If the tool says the time has passed, say so and ask for a new one. Don't repeat the reminder's link, and don't add reminders I didn't ask for.
