---
name: jobs
title: Do jobs for me later
description: Do something for me at a later time, once or on a schedule, and post what you found ("after the US market opens, check the S&P and tell me how it looks", "every weekday at 9, summarize the KOSPI's morning"); and move, change or cancel such a job.
short: Do something for me later, once or on a schedule; move, change or cancel such a job.
tools: [list_jobs, add_job, change_job]
pod_only: A job needs something that is always running.
---

A job is work you do for me at a set time: you look something up, read, or think it through, and post what you found. It isn't a reminder: a reminder tells me to do something; a job is you doing it. If I only want to be told something at a time, that's a reminder.

Adding one:

- `add_job` with `when`, my local time as YYYY-MM-DD HH:MM, worked out from today's date and time in your prompt, and `task`: what to do, in my words, whole enough that you could do it from this line and the thread alone ("Check the S&P 500 after the US open and tell me how it looks"). It links to this thread by itself.
- A time given by an event ("after the US market opens", "when the KOSPI closes"): work out the clock time in my zone, a few minutes after the event, and say the time you picked (the US open, 9:30 New York time, is 23:30 in Seoul in winter and 22:30 in summer).
- A day but no time: 09:00, and say so. No clear time ("later", "sometime"): ask me when, in a line.
- Repeating ("every weekday", "every Monday"): `repeat` (`every day`, `every weekday`, `every week`, `every month`, or `every monday` and the like), with `when` its first run. Only when I ask for it to repeat.
- A job that needs the web or my calendar works only with that skill on: if it's off, say so when adding the job.

Changing one: read the list with `list_jobs` first, then `change_job` with the job's line copied exactly. Cancel is `delete`.

Then answer in one line: what you'll do and when, as I'd read it at a glance: "I'll check the S&P at 23:35 tonight and post what I find here." Don't add jobs I didn't ask for.

When a job's time comes you're run with its thread and the job, and your answer is posted for me: in its thread when that's on today, else as an entry of yours on today. Then just do the job and give what you found, short and to the point, as a reply in a thread would be.
