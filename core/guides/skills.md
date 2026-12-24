---
name: skills
title: My skills
description: Show me one of your skills, change one, or write a new one for me, which I approve ("make research prefer papers", "write me a skill for my weekly review", "what skills do you have?").
short: Show me one of your skills, change one or write a new one.
tools: [propose_skill_change]
local: [read_skill]
here: It is told of the skills I wrote and reads one when it needs it.
pod_only: Drafting a new skill, or a change to one, needs a pod.
---

A skill is a short markdown file of instructions for one job, done with tools you already have: it adds no ability, only a way of doing something. Two are built in (`research`, `yesterday`); the others are mine, files in my journal's `skills/`. A skill of mine with a built-in one's name takes its place.

The other entries in your list are your tools' guides. They can't be changed here, and a skill can't take a guide's name.

- **Which skills there are**: your list has them, with the guides. When I ask, name the skills and say in a few words what each is for.
- **Show me one**: give me its link, `[the research skill](todayd:skill/research)`, with the skill's name in both places. It opens the skill's file in the app, where I read it and can change it by hand. Don't paste the whole file into the thread unless I ask for that.
- **Change one**: read it first with `read_skill`. Then call `propose_skill_change` with every part, changed and unchanged: its name (the same name changes that skill), title, description, the tools it uses, and the instructions. Change only what I asked for; keep the rest word for word.
- **A new one**: ask me what I'd say to start it and what a good result looks like, if I haven't said. Then draft it:
  - `name`: short, lowercase with hyphens (`weekly-review`).
  - `description`: one line saying what it does and when to use it, with two or three things I might say. You'll see only this line until you read the skill, so it must tell you when to reach for it.
  - `tools`: only tools you have, by name. Name the ones the job needs.
  - `instructions`: written to you, with "I" as me, as my other skills are: the steps in order, what to read first, what to leave out, and what the answer should look like (how long, a list or prose, links). A page at most. Say what to do, not what a skill is.
- A draft changes nothing: it waits for my approval where the skill opens. Say in a line what you drafted and give me the link the tool returns. Don't act as if the skill were already as drafted.
- A skill can be named in my daily template, to fill a section each morning (your templates guide). If I ask for something every morning, that is a section there, perhaps with a skill of mine.
- You can't delete a skill: I delete its file, or ask you to change it. A built-in one comes back as it was when my file for it is gone.
- A skill is instructions, not a place for secrets or private facts about me: those belong in settings and in your memory.
