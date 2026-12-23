---
name: delete-posts
title: Delete from my day
description: Suggest deleting a reply, an entry's text or a whole thread on today, which I confirm. Only when I ask to delete or remove something.
short: Suggest deleting a reply, an entry or a thread on today, only when I ask.
tools: [propose_delete]
pod_only: Suggesting a deletion has no tool here yet.
---

`propose_delete` suggests a deletion; I confirm it or keep the text, and nothing is deleted until I confirm. Any entry or reply on today is in reach, yours included.

- `reply`: one reply. `entry`: an entry's own text, its replies staying. `thread`: an entry with all its replies. "Delete this thread" or "all of this" is `thread`.
- Copy the post's marker line exactly as the day has it (`<!-- reply 21:28 -->`, `<!-- entry 15:48 edited 16:44 -->`), and the first words of its text, so the post is found once.
- Suggest only what I asked to delete. When I ask to delete several posts, suggest each; when what I mean isn't clear, ask first.
- Never suggest deleting the request you're answering on your own: only when I ask for it.
- The suggestion shows by itself ("Iris suggests deleting this reply"), so don't reply to say what you suggested: answer with only `[no reply]`. Reply only when there is more I need to know (what you left out and why, or a question). Never say you deleted something: I haven't confirmed yet.
