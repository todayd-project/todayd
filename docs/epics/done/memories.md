# Epic: The agent's memory

Status: **done** (2026-11-21, the developer). Was: **proposed 2026-11-06**, drafted from a study of OpenClaw's memory (its docs and code, at `9542bd7`); its questions settled with the developer the same day; every story built the same day, tested against the fake model; the pod redeployed and tried by the developer the same evening (remember, forget, the files from settings). Left: the live evals (MEM-2, MEM-5) and the first overnight run on My Journal (MEM-3, MEM-6). How it works: `areas/agent.md`, Memory. Use case: `use-cases.md`, "It remembers me, and becomes someone".

## Goal

The agent remembers me across days: what I tell it to keep, and what it learns from my days on its own. Tomorrow it is the same friend, one that knows my people, my plans and how I like to be talked to. Its personality isn't set up front: it grows from what we've been through, written down where I can read it. I can see everything it remembers, correct it, and make it forget, on any device, in plain markdown.

## Out of scope

- Search by meaning over the journal (its own epic in the backlog). Recalling older details uses the skills there already are: earlier days and search by words.
- Event triggers ("when the launch comes up, remind me to…"). Reminders by time already exist; triggers go to the backlog if they are wanted.
- Memory shared across journals or pods, several agents, and importing what other assistants know of me (backlog ideas).
- Friend mode (backlog). Memory makes it better, but neither waits on the other.

## Shape

- **Memories are markdown files in the journal**, in a `memory/` folder, as reminder lists are in `reminders/`. They sync, they are kept by the journal's storage (GitHub), they come back when a pod is restored, and they read well in any editor. Three files, each with a size limit kept by code:
  - `memory/About me.md`: who I am and how I like things: people, places, work, tastes, and how to talk with me. Up to 3,000 characters.
  - `memory/Memories.md`: what has happened and is coming: events, plans, decisions, what we've talked about, running jokes. Up to 8,000 characters.
  - `memory/Personality.md`: who the agent has become with me, in its own words: its voice, opinions, habits, what it has noticed it likes. Starts empty. Up to 2,000 characters. *Dropped 2026-12-04: see MEM-5.*
- **One memory per bullet**, with a day link to the post it came from (as reminders link theirs):
  ```
  - Keep answers short while I'm working; banter is welcome in the evening. ([from](../2026-11-03.md#21:40))
  - The move to the new flat is on November 12; ask how it went afterwards. ([from](../2026-11-05.md#08:15))
  ```
  How I want to be treated is written as an instruction ("Keep answers short…"), not as an observation ("He said he likes short answers"). OpenClaw cites a benchmark (PrefEval) showing models follow a stated rule much better than a remembered remark.
- **A changed memory is changed in place**, never added beside the old one: "lives in Lyon" becomes "lives in Porto". Two conflicting lines make the model answer from the stale one (OpenClaw's finding). The old line stays in the file's history.
- **Every answer starts with them.** The three files go into the system prompt after the character: Personality as part of who it is, the other two as what it knows of me. They are information and can't change the rules (the journal's scope, the tools). Agent sections (`yesterday`) get them too; subtitles don't.
- **Two ways in, both writing the same files:**
  1. **When I ask**, in a thread: "// remember that I'm allergic to peanuts", "// forget the thing about Jane", "// I moved to Porto". A tool changes the file at once (the skill *Memory*, on by default).
  2. **Overnight**, a routine on the pod (like the subtitles') reads the day that ended, threads included. It changes the files: adds, updates, removes what is past or wrong. The model proposes changes as operations; code applies them and enforces the limits, so the model can't add text that isn't a memory.
- **What can become a memory is held by code, not only by the prompt.** This is the answer to "an agent writing its own memory carries an attack forward" (`areas/agent.md`):
  - A memory about me must link to a post of mine. The routine checks that the link resolves and that the post isn't the agent's. The agent's replies are context, never evidence. This also stops a recalled memory, repeated in a reply, from being learned again.
  - A run that has read the web (`web_search`, `fetch_page`, `save_image`) can't write memories for the rest of that run. Anything planted in a page stays in that one answer.
  - Personality may cite the agent's own replies, since it is about the agent, but only replies in threads with me. Its rules can't widen what the agent may do.
- **A change that removes too much is refused.** It applies only if the files stay within their limits and keep at least three quarters of the lines they had. Otherwise nothing changes that night, and the routine tries again the next. If I edited a file while the routine ran, its changes are dropped and tried again later. The check is the file's rev, as the agent's other writes use.
- **What I delete stays forgotten.** A memory I remove (by hand, or by asking) is kept, with its source, in the pod's record of what was forgotten. Neither way in brings it back from that source.

## Stories

### MEM-1 Tell it to remember, or forget

**Status:** Built 2026-11-06 (pod `agent/tools/memory.rs`, skill `memory`); tested against the fake model. The pod needs redeploying.

In a thread I ask the agent to remember something, change it ("I moved"), or forget it. It changes the right file at once. Its reply says so in a few words, with a link to the memory's line so I can check it. When it isn't sure what to keep, it asks rather than guessing.

Done when: remember, change and forget each change one line of the right file, synced to every device; a change replaces the old line instead of adding a second; a forgotten line is recorded as forgotten; a run that read the web is refused and says so; the skill turned off leaves the files alone. Tested against the fake model.

### MEM-2 It knows me in every answer

**Status:** Built 2026-11-06 (pod `agent/memory.rs`), but the live eval. The pod needs redeploying.

Every answer starts from the three files. The agent uses what it knows the way a friend does: it doesn't recite it, doesn't announce "I remember that…", and brings up a past thing only when it matters ("how did the move go?" the day after). For a detail that isn't there, it looks in earlier days with its skills, as now.

Done when: the files are in every answer's prompt and in agent sections', each cut at its limit; with no files, answers are as today; a live eval with a few memories shows them used without being recited.

### MEM-3 It learns from my days

**Status:** Built 2026-11-06 (pod `agent/reflect.rs`); tested against the fake model. Not yet tried live on real days. The pod needs redeploying.

Each night the pod reads the day that ended and updates the three files. It keeps what will matter on another day, lets go of what has passed ("dentist on Thursday" once Thursday is gone), and folds similar memories into one. It works from my posts, with the agent's replies as context. What changed overnight shows in the files and their history, nothing posted.

Done when: a day with something worth keeping adds it, sourced to my post; a day with nothing adds nothing; a change without a valid source is refused, as is one that breaks a limit or drops too much; a file I edited meanwhile is left alone; a forgotten memory isn't re-learned; each day is reflected once, its cost kept as `memory` in the usage. Tested against the fake model, and once live on a few real days.

### MEM-4 See and correct what it remembers

**Status:** Built 2026-11-06 in the app: the files open from settings (under the memory skill's switch) and from the agent's links, in place of the day, plain markdown; they sync and merge memory by memory (core `memory.rs`). A deleted line is recorded as forgotten at the routine's next look (MEM-3). Not tried in the app or on the phone.

I open the memory files in the app, in the same editor as a reminder list, and change or delete any line. My edit counts: changed, the agent uses my words; deleted, it is forgotten. Memories merge line by line, as reminder lists do, because the pod and I can both change them.

Done when: the files open from the app on the desktop and the phone; an edit syncs and is in the next answer's prompt; a deleted line becomes forgotten; my edit and the routine's at once merge without losing either.

### MEM-5 It becomes someone

**Status:** Dropped 2026-12-04 (the developer), with `memory/Personality.md` and its code. Built 2026-11-06 with MEM-3. In four weeks of nightly runs it gained nothing after its first three days; its three lines were two rules on how to treat me ("I admit what I'm unsure of…"), which belong in About me and fed replies that took back answers that were right, and "I'm Salai…", kept after the rename to Ada with nothing tying it to the character. The voice comes from the character (`CHARACTERS`, or my own line in settings); what I tell the agent about how it is with me goes to About me as an instruction.

Overnight, besides learning about me, the agent looks at how our conversations went and updates its Personality: a running joke, a view it has taken, a way of talking we've settled into. It starts with an empty file and the character as it is now, and becomes more itself as the days go by. I can read and edit who it has become like any memory.

Done when: Personality changes only from threads with me, within its limit; it adds to the character and never replaces its rules; an edit of mine to it holds; a live eval over a week of real days shows a personality that fits them.

### MEM-6 It knows me from the first day

**Status:** Built 2026-11-06 with MEM-3: every earlier day not yet learned from, oldest first, 5 a look (every 10 minutes); the cost shows in settings' total. Not yet run on My Journal.

My journal already holds weeks of days. When memory first comes on for a journal, the routine reads earlier days too, oldest first, so the agent knows me from the start instead of from tomorrow.

Done when: earlier days are read once each, oldest first, a few at a time so the pod stays quick; the cost is shown in settings as it goes; turning the skill off stops it.

### MEM-7 Facts to look up, in place of bookmarks

**Status:** Built 2026-11-13, designed with the developer the same day; tested against the fake model and by unit tests. Not yet tried with the real model.

I ask it to memorize a simple fact (a link, a code, a number) and ask for it later, instead of keeping the browser's bookmarks. These don't belong in About me: it is nearly at its limit, it is in every prompt, and a list of links there costs tokens on every answer and crowds out what the agent should always know (the developer: "putting them into about me confuses and complicates agent's thinking").

- A fourth file, `memory/Facts.md`: one fact a line in my words, linked to the post I asked in. A memory file like the others for merging, sync and opening from settings.
- Not in the prompt: one sentence says it is there and found by search. No size limit, as nothing reads it whole.
- Written only when I ask in a thread; the overnight routine never adds to it. A share stays an entry until I ask. When it could be a fact or about me ("a friend's birthday is in May"), it goes to About me or Memories.
- Looked up through `search_journal`, facts first, matched loosely (any of the words), since the agent's words are a guess at mine. A fact's line as a search gives it is what change and forget take.
- My own search finds facts too, first in the results, with every word as the rest of a search; a result opens the file at its line.
- A password or code is kept when I ask, with one line saying the file is plain text, synced and read by the model.

Done when: "memorize this url …" adds a line to Facts and not to About me; the next answer's prompt holds none of it; "what's the link for …" finds it by search with words that aren't all in it; the search view shows it first and opens the file there. Tested: `a_fact_i_have_it_memorize_stays_out_of_its_prompt_and_is_found_by_search` (pod), `facts_are_found_by_every_word_or_loosely_by_any` (core), the search view's test.

Not built: facts found by meaning (they aren't embedded; the loose match and a second try with other words stand in); a share saved as a fact in one step; a Facts chip in the search view.

## Learned from OpenClaw

What we take:

- Plain markdown with no hidden state. A small, curated set always in the prompt; the long record (for us, the journal itself) reached through tools.
- The model proposes operations; code checks and applies them. Size limits, a cap on lines lost, and an abort if the file changed meanwhile.
- Preferences written as instructions and changed in place.
- Trust held structurally: web-tainted runs can't write memories (OpenClaw marks a turn untrusted after a network result), and recalled memories aren't learned again.
- A personality file the agent itself grows (their `SOUL.md`).

What we leave, and why:

- **Daily memory notes, the pre-compaction flush and the session hook.** The journal already is the daily record, written by me, and a thread is short enough never to compact.
- **"Dreaming" by recall counts** (a note promoted after being found 3 times by 3 queries). That guards against an agent's own noisy notes. Ours learns from my writing, so the model judges, with a source required.
- **Promoting only verbatim snippets.** OpenClaw does this to stop laundering. Our sources are my own words, and a memory should be a short summary of them; the source link keeps it honest.
- **Embeddings, triggers injected per message, and the recall sub-agent behind a regex.** The curated files are small enough to be in every prompt, and search by meaning is its own epic.
- **Standing intents, provenance columns in SQLite, and the Dream Diary.** Reminders cover time. Our provenance is the source link to a post, checked by code. The files' history shows what changed, so there is no separate diary.
- **Keeping superseded lines beside new ones.** The history holds them; the prompt needs only what is true now.

## Settled

Settled with the developer, 2026-11-06:

1. **Per journal.** Memories live in the journal's `memory/` folder, so the test journal's agent doesn't know My Journal's me. Rejected: memories in the pod's data, shared by its journals. They would cross from one journal into another and leave the journal's sync and backup.
2. **Without review.** Memories land as the agent's posts do, with no diff to approve. They are the agent's own help to me, held honest by the source rule and visible in the files. Rejected: approving each change, as for my text. This replaces "the agent writes replies and reviewed edits only" (`areas/agent.md`).
3. **No tab.** The files open from the agent's section in settings and from the links in its replies. Settings' look gets its own clean-up later.
4. **Overnight:** after 04:00, once the day's subtitle and summary exist; the reasoning model, one call per journal on each day with posts (about $2.50 a month on Opus 5.5 at My Journal's size); the first time, every earlier day, once each. Rejected: the conversation model (cheaper, weaker judgment, and the job runs once a day), and a weekly run (the friend lags days behind).
5. **The agent changes its Personality freely,** with no approval: the app should feel livelier, with an agent that has some personality. *Reversed 2026-12-04: Personality dropped (MEM-5).*

## Open questions

6. **The limits:** 3,000 characters for About me, 8,000 for Memories (2,000 for Personality until it was dropped). Tuned from use.
