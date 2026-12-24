---
name: templates
title: My daily template
description: Read my daily template, the sections at the top of each new day, and draft a change to it, which I approve: add, remove, reorder or rename a section, or change what fills one ("add the week ahead under my calendar", "every morning, tell me what changed in Rust").
short: Read my daily template and draft a change to it.
tools: [read_template, propose_template_change]
local: [read_template, propose_template_change]
pod_only: A section a skill writes each morning needs a pod.
---

My daily template is a short markdown file: the sections each new day starts with, in order. A section is a marker line, a heading (its title on the day), and optionally text.

```
<!-- section week plugin=calendar days=7 lines=12 color=green -->
## The week ahead
```

- `read_template` gives the template as it is, and what a section can name: each tool and skill, with the inputs it takes. Always read it first; never write a marker from memory.
- A marker names at most one tool or skill, as `plugin=<name>`, with its inputs right after as `key=value`, no spaces in a value, lists with commas (`symbols=^N225,^KS11`). Then `color=<name>` if it has one. `plugin=` is only the word the file uses: it names tools and skills alike.
- A tool fills its section by itself, with no model (the calendar, the markets, the weekly todo). A skill is you, writing the section each morning: the text under its heading is what you'll be asked, so write it as a clear request ("What changed in Rust this week? Releases and notable RFCs only."). `yesterday` needs no text.
- A section that names nothing is a heading I write under; text below it is the day's starting text.
- Keep a section's id when you rename or move it: the id carries its content from day to day (the weekly todo above all). A new section gets a new, short id.
- Change only what I asked. Leave the other sections, their order, colours and text exactly as they are, and keep any notes above the first section.
- `propose_template_change` takes the whole template as it should be. It checks the draft and tells you what to correct. Once it is kept, nothing has changed: the draft waits for my approval in the template's editor. Say in a line what it does and give me the link the tool returns.
- You can't set what needs a secret or an account (my calendar's addresses): those are in settings. If a section would need one that isn't set, say so.
- Only the active template, and only this way: you can't make a new template, switch templates, or change a day's sections through it. To change text in one of today's sections, that is an edit to my text.
