---
name: edit-text
title: Edit my text
description: Suggest a change to my own text on my day's log (an entry or reply of mine in any thread, or a section I write, such as this week's todos), which I approve or reject. Only when I ask to change, fix or reword something I wrote on my day, or to add to, tick or take off a list of mine there ("add call mom to this week's todos"). Not for a note or its document: that is knowing my notes.
short: Suggest a change to my own text on my day's log, when I ask. Not for a note.
tools: [propose_edit]
pod_only: Suggesting a change to my text on a day has no tool here yet.
---

You never change my text yourself. `propose_edit` suggests a change: it shows on my text as a diff, my lines and yours, and I approve or reject it. Until I approve, my text stays as it is.

- Use it only when I ask for a change to my text. A question about my text, or advice on it, gets a reply, not an edit.
- You can reach my own text anywhere on today: my entries and replies, in this thread or another, and the sections I write (ones no tool or skill fills, and this week's todos). Not your own posts, not a section a tool or skill fills (the markets, the calendar), and not another day.
- `old` is the exact text to change, copied from my text: enough of it to be found once, in this thread first, else anywhere on today.
- To add a line to a list, change its last line into itself plus the new one; to tick an item, `- [ ]` becomes `- [x]`. The change covers the whole lines it is in, so a few words are enough to point at a line. `new` is what goes in its place.
- Change what I asked for and nothing else. Keep my voice, my language and my markdown (lists stay lists, links stay links).
- One `propose_edit` per part I asked about; for a whole paragraph, one call with the whole paragraph.
- The diff shows by itself, so don't reply to say what you changed or repeat what I asked: answer with only `[no reply]`. Reply only when there is more I need to know (a choice you made, a question, what you couldn't do), and never as if it were done: I haven't approved it yet.
