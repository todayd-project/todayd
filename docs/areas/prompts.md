# Prompts

Every text the pod sends to the model: what goes where, the rules for writing one, and the pass of 2026-11-12 that reworked the agent's prompts. The agent itself (its loop, tools, answers) is in `agent.md`; a note's routing and merging in `notes.md`.

## Where the words are

What the model reads on an answer, in the order the API renders it. A request is cached up to each marker, so what changes least comes first.

| Part | Holds | Lives in | Changes when |
|---|---|---|---|
| Tool definitions | What each tool does and takes | `description` and `input` of each tool, `pod/src/agent/tools/` | A deploy; a switch in settings |
| System block 1 | Who the agent is, where we are, how to answer, the skills list, links, what it can change, the rules | `character` in `pod/src/agent/answers.rs` (sections: `character` in `sections.rs`) | A deploy; settings (name, character, switches); a skill of mine |
| System block 2 | What it remembers: the three memory files | `prompt` in `pod/src/agent/memory.rs` | A memory written (by `remember`, by the night) |
| System block 3 | A thread under a note only: the note, its document, the logs in its New | `note_context` in `pod/src/agent/notes.rs` | The document changes |
| First message | The date and time; in a day's thread, today's file in outline; under a note, only that this is a thread of the note's | `conversation` in `answers.rs`, `conversation` in `jobs.rs` | Every request |
| A guide or skill | How to use one group of tools well; its `short` is its line in the skills list, its `description` what the decision model picks by | `core/guides/*.md`, `core/skills/*/SKILL.md`, read with `read_skill` | When the agent reads it |
| A tool's result | What happened, and what to tell me | Each tool's `run` | Every call |

The single calls with a prompt of their own (a day's subtitle, a link's summary, an image, routing, a merge, an edit to a note, the night's look back, a workflow's plan) are constants beside their code (`SYSTEM`, `ROUTE_SYSTEM`, `MERGE_SYSTEM`…, `agent/workflow-plan.md`). They were read in the pass below and left as they were: each is short, has one job and holds no rule that is false for its run. Since then the routing prompt asks for a plan and the merge prompt was rewritten (TC-10, 2026-11-12; `areas/notes.md`, "By hand, one log at a time").

### Roles

`character(ready, role)` frames the prompt by where the run answers (`Role` in `answers.rs`):

- **Thread**: a thread on a day. Asked with `//`, the answer is a reply, kept short; my later replies may pass with `[no reply]`.
- **Note**: a thread under a note (`epics/note-threads.md`; until 2026-11-30 **Chat**, the chat on a note's page, where every message was to the agent). Asked with `//` as a day's thread, and the same words on later replies and `[no reply]`; an answer is as long as the question needs; it sees its own thread and the note, not my day and not the note's other threads.
- **Job**: a job come due. A thread's frame, with the skills the job is given and nothing about changing my journal, as its tools only read (the request says so).

A section's run has its own `character` in `sections.rs` (it writes a section, nobody talks to it) and shares `LINKS` and `rules` with the answers.

### Caching

`request_body` in `pod/src/agent/model.rs` sends the system prompt as blocks, each with a cache marker (`system_blocks`): the character, then each part of `Ask::context` that isn't empty (the memory, a thread's note). A marker caches everything before it, tools included. So a memory written or a document changed between two answers leaves the tools and the blocks before it to be read at a twentieth of the price; as one block (until 2026-11-12) any such change wrote all of it again at the write price, about 14,000 tokens in a note's chat. Anthropic allows four markers in a request: three for the system blocks, the fourth is the conversation's automatic one.

A reply's system blocks are marked for an hour (`Ask::long_cache`, since 2026-11-14: written at twice the input price, where five minutes is 1.25 times); the conversation's automatic marker and every other run keep five minutes. The conversation model's first round of a reply carries no conversation marker (`Ask::once`, 2026-12-14): it answers alone or hands the reply to the reasoning model, and the next reply's first message opens with another time of day, so what it wrote was never read (the week to 12-14: 98 Haiku replies wrote 309,000 tokens of thread at 1.25 times the input price, every read was the system blocks' alone). Its system blocks stay marked. Google's models take no marker and keep nothing between replies ("What a reply costs", below).

A day's thread and a note's are offered the same tools since 2026-11-30 (`write_up`, a note's chat's own tool, went with the chat), so the tools' part of the cache is one; their system prompts differ by role, so the rest isn't shared.

To check it works, look at a note's reply in the pod's `usage.jsonl`: after approving a change to the document, the next reply's `cache_read` should be most of its input, not zero.

## What a reply costs, and the pass of 2026-11-14

The developer asked for the agent to be as smart as it can be, on a prompt no larger and no slower than it needs. Measured from the pod's `usage.jsonl` (3,900 calls) and the tool definitions as the code renders them.

**What a reply's first call sends** (tokens, about):

| Part | Tokens |
|---|---|
| 51 tool definitions | 9,500 |
| Character, skills list, rules | 2,400 |
| Memory (About me, Memories; Personality until 2026-12-04) | 3,000 |
| Today's file and the thread | 2,000 to 10,000 |
| Median first call | 21,900 |

**What was found**

- *On Hydrogen the prompt is paid in full once per reply.* Google caches a prompt's start by itself, and within a reply it works (136 of 137 calls read the cache). Between replies it doesn't: of 59 replies started after another, 5 read it, all within about 20 s. Google's page gives no lifetime and says explicit caching isn't offered for Gemini 4 models. So a reply's first call costs about $0.033 before the model has done anything, of a median $0.06 for a reply that uses tools (50 replies, 2026-11-13 and -14; a third of replies are answered by Haiku alone for $0.003).
- *On Anthropic the cost was cache writes.* In Sonnet's last week, 75% of a reply's cost was writing the cache again after its five minutes had passed: 100 of 339 replies started 5 to 60 minutes after the one before.
- *Most replies spend a round reading a guide.* The prompt says to read a skill's instructions before first use, and a thread's earlier turns hold only words, so every reply that uses a skill reads its guide again: one round, 2.3 to 3 s and about $0.007. (Inferred from the calls' sizes: tool names aren't in `usage.jsonl`.)
- *Memories said what was no longer true.* "It has no web access, cannot read photos, and cannot delete entries" (true on 2026-11-05) was in every prompt; half the file was old lists of the app's bugs; seven bullets began `- - `.
- *The prompt's own words were left alone:* clear, and no sentence found false of its run.

**What changed.** Each is small on its own; together about $0.02 and 2.5 s off a reply that uses tools, on either provider (estimated from the sizes above, not measured).

| Change | Where | For |
|---|---|---|
| **The decision model picks the skills** a request likely needs, in a call beside the one that asks whether it needs a tool; those skills' instructions go with my message, so no round is spent on `read_skill` | `skill_questions`, `picked` in `answers.rs`; `google::decide_all` | Both |
| **Tools come with their skill** on a model whose cache doesn't hold between replies: a reply is given a few tools always (below) and those of the skills picked; `read_skill` gives a skill's tools with its instructions. When the tools grow mid-answer on an Anthropic model (the conversation model, Haiku, beside Hydrogen), the turns sent so far lose their thinking (`model::forget_thinking`): Anthropic refuses a thinking block sent back beside another tools' list than it was made with (2026-12-07, "Invalid `signature` in `thinking` block"). Not done: all tools declared at the start with `defer_loading` and shown by `tool_addition`, which would keep the thinking, a beta and more code for the few short replies this touches | `Scope::lazy`, `shown` in `tools/mod.rs`; `model::keeps_cache` | Hydrogen |
| **A one-hour cache** on a reply's system blocks | `Ask::long_cache`, `system_blocks` in `model.rs` | Anthropic |
| **The day comes in outline** (2026-11-29; until then whole but for the agent's long posts, cut to 600 characters): what stands before the entries whole, then each entry's marker, its first 240 characters (120 of a post of the agent's own) and how many replies its thread has; the thread asked in is its marker only, its posts being the conversation; `read_day` gives the day whole. In My Journal's five days to then the day was 16,300 characters of a reply's first prompt at the median and 58,800 at most, a third of the prompt by an evening, and about a tenth of the whole bill on a model that keeps no cache between replies. Lost: the agent no longer sees what I wrote elsewhere today past each entry's start without a round of `read_day` | `outlined` in `answers.rs` | Both |
| **The night keeps nothing about the agent's own abilities or the app's bugs**, and a memory's text never starts with a second dash | `system` in `reflect.rs`; `memory::bullet` | Both |
| Sonnet 5.5's cache read is priced $0.10 (was $0.20) | `MODELS` in `model.rs` | Cost shown |

### Skills picked before the reply

Before a reply in a thread, a day's or a note's, two calls go to the decision model together (`agent.md`, A decision model): the one that was there, whether the request needs a tool at all, and a new one with a question per skill that is on, "would answering use this?", the skill's own description as what yes means. The skills rated 0.5 or more, the four highest at most (`PICK`, `MOST_PICKED`), are *picked*: their instructions are added to my last message, under a line saying they are loaded and needn't be read again. They go in the message, not the system prompt, so the cached start of the prompt stays as it was.

A wrong pick costs a guide's tokens once (500 to 2,500). A skill not picked is read with `read_skill` as before. No decision model, a failed call or one over 2 s: nothing is picked, and the reply goes as it did. Only replies: a job, a section and a plan's run are as they were. The shape of a call with several questions is taken from the one-question call the real API accepts; there is no public page for it, so the first replies after a deploy say whether it holds (the pod's log: `picked: …`, or `no skills picked: …`).

### Tools with their skill

Where the cache doesn't hold between replies (`model::keeps_cache` is false: Google's models), a reply is given the tools of the skills *loaded*, not all 51:

- **Always loaded:** searching my journal and reading a day (`search-notes`, `earlier-days`), the web and a research. Workflows, until 2026-12-02: now loaded while a plan is in play (one not finished, or one planned in this thread: `workflows::in_play`), so "go ahead" still finds them; picked as any skill otherwise.
- **Loaded with the pick:** each picked skill's tools.
- **Loaded by `read_skill`:** reading a skill's instructions loads its tools for the next round; its result says which.

What is *allowed* is unchanged: `Scope::check` lets through any tool of a skill that is on, loaded or not, and loads its skill, so loading is about the prompt's size and never about what the agent may do.

Loading a skill mid-reply changes the tool list, which may cost that reply's cache once (about $0.03 where the pick saved $0.018): the pick is generous for that reason, and the pod's log says what was picked and what was read after (`read after: …`), to tune `PICK` from.

On Anthropic every tool stays in every request: tools render first, so a list that changes writes the whole cache again, and cached they cost a tenth of a cent a call. Anthropic's deferred tools (`defer_loading` with a `tool_addition` message) would keep the cache; not built: a beta, for about half a cent a reply once the one-hour cache is on.

**Rejected:** every guide in every prompt (decided 2026-11-11; on Hydrogen 14,000 tokens more at full price each reply); Memories found by search like Facts, out of the prompt (the agent would stop bringing up what it remembers unless it thought to search); cutting the tool descriptions (nothing measures wrong calls); effort `low` for rounds that only call a tool (not known before the round).

**Not verified.** None of this was run against the real models. To check after a deploy, in `usage.jsonl`: a reply's first call on Hydrogen near 14,000 tokens (was 21,900), and replies of two calls where there were three.

**First afternoon on the pod (2026-11-14, from 15:17, 11 Hydrogen replies): no drop seen.** A reply's first call was 23,300 tokens at the median (21,950 in the 16 before it that day), three calls a reply as before, $0.076 against $0.077. The day's file was larger by then (about 10,000 tokens of the prompt), and the log kept only a call's totals, so the tools' share could not be told from the day's. Also seen: a Haiku reply reads only 10,749 tokens from cache between replies minutes apart and writes the rest again (16,000 to 27,000), where the memory block was expected to be read too. Neither is explained yet.

**What a call was made of** (2026-11-14, `Made` and `Parts` in `agent/mod.rs`): each call of a run (`Agent::ask`) is kept in `usage.jsonl` with `run` (the same on a reply's calls), `round`, `parts` (characters of the tools and how many, the system prompt, each context block, the day's file, the rest said, the tools' results, the agent's calls sent back), `skills` (those loaded when it was sent), `called` (the round before: each tool and the size of its result) and `stop`. Sizes and names only, none of the journal's words.

**The prompts log** (2026-11-14, at the developer's wish: data to evaluate the prompts with; `agent/prompts.rs`, its header has the format). Every call to a model is kept as it was sent and answered, for a journal set to keep it (settings' Agent section, "Keep the prompts sent to the models", `keep_prompts` in its `.todayd.json`, off by default; CRED-8, `epics/beta-credits.md`), for 7 days (`TODAYD_PROMPT_DAYS` in the pod's environment; 0 keeps none). Today's is in the pod's data (`agent/today/<journal>/prompts.jsonl`); a finished day, and at a session's end the day so far, goes into the journal as a part written once, `.todayd/prompts/YYYY-MM-DD/HH-MM-SS.jsonl` (the time of its first line), kept apart in the store like a photo and never in a sandbox's folder, synced to computers only (a phone leaves the folder alone), not exported to GitHub. A call for no journal (a key's check, a replay) isn't kept. `todayd-pod replay-draft` reads the parts under `--journals` and the pod's data. Three exports by hand from Google's console had shown a note chat reading the note already in its prompt, a planner reading the whole day for one thread and 163 notes from `list_notes`, and a call made only to say "Planned.": the sizes in `usage.jsonl` say that a part is large, not what is in it or what the model did with it.

- *What a line holds.* `ask`: the call's kind, model, `run` and `round` (those of `usage.jsonl`), journal and item, its settings, the skills loaded and the tools called the round before, and the hashes of its system prompt, context blocks, tools and messages. `answer`: the blocks as the model sent them (thinking as summarized, text, tool calls), why it stopped, tokens, cost and times; or the error; or that it was dropped midway. `decide`: a decision's input, questions and the probability of each, so a pick can be judged against the skills the reply then read.
- *Each part once a part.* A request's part is a `blob` line under the hash of its JSON, written the first time it is sent in that part of the log (so a part of the log reads on its own; a run cut by a session's end has its answer in the next part). A reply sends the same character and tools as the one before, and each round of a run its whole conversation again; whole, a day like 2026-11-14 (332 calls) would be about 30 MB, and this way it is the day's distinct text.
- *Off the request's path.* A call hands its parts to a thread of the log's own and goes on: the hashing, the JSON and the disk are the thread's, and a full disk is said once in the pod's log and costs no reply.
- *It holds my journal's text*, and goes where the journal goes: the pod's store and my computers' copies of the journal, sealed in the store as the journal's days are; never to the phone or GitHub. Rejected: the provider's request body as sent (two shapes to read, and the key's header a step away; the `Ask` is what our code decides).

### What the records of 2026-11-25 to 29 said

My Journal's usage records of five days on the hosted pod (1,423 calls, $13.15; the developer, 2026-11-29, after a thread of nine answers cost 5 credits). Gemini 4 Hydrogen was 91% of it: a reply's first call, never cached (0 of 169), $4.37; later rounds' input no cache held, $4.41 (tool results about $1.90, and 63 of 370 rounds where the cache missed and the prompt was paid again, $1.50, 6 of them after a skill read changed the tools); output $2.65. A reply cost $0.048 at the median and $0.185 at most. Replies were 72%, jobs 10%. The largest tool results: `list_notes` 47,000 characters a call, `read_day` 40,000, `research` 18,400, `search_journal` 14,500, `fetch_page` 13,400. Built from it the same day: the day in outline (the table above), small acts on the conversation model, a cap per answer and a job's skills with it (`areas/agent.md`, "A decision model, and which model answers"). Not built: a shorter notes list and caps on `read_day` and `search_journal` (about $0.55 of the five days; a weekly summary reads whole days); a thread keeping the skills it used; the mail guide asking for an address rather than searching for it (17 mail searches in one answer, cut by my edit after four minutes with nothing posted); a call cut before the model answered charged only what the provider counted. The one large lever, undecided: Haiku is a fifteenth of Hydrogen's price and its cache holds between replies; the 120 replies Hydrogen answered with tools cost $7.80.

**The daily lesson at the cap** (2026-11-30; the developer, after the lesson said it "hit the tool limit" before it had read its note). A run of the day before, the same job, by its rounds: the conversation model's handoff 17,900 tokens (the whole prompt written to a cache for one call), the prompt again on the reasoning model 14,200, then `list_notes` 48,000 characters (188 notes: 64% of it the mirrored project docs, 63% of it tables of contents), its own earlier lessons by `search_journal` 37,500 characters in two calls, two guides 12,400: 57,500 of the 60,000 before the note was read, and each of the five lessons before it took 63,000 to 75,000. Four changes, by tests: the cap starts again when the reasoning model takes an answer over (`fresh = 0` in `Agent::asked`); a job runs on the reasoning model from its first call (`jobs::run`); `list_notes` takes an `index` and lists no headings (`areas/notes.md`, The agent's skill); a repeating job is told how its posts of the last 14 days start (`jobs::posted_before`, 300 characters each), in place of a search for them. The job's words now name the indexes to pick from. Expected: about 28,000 tokens and four rounds; to measure in the records. The cap's own guess of what is to come, four characters a token, is low: Hydrogen counted about 3.3, Haiku 2.5.

### A plan's 41 seconds

A long note's split, its two plans (2026-12-03, 20:34 and 20:38; the developer: "generating the plan takes a significant amount of time"), from the prompts log, every call on Gemini 4 Hydrogen: the thread's reply calling `start_workflow` 4.9 s; the planner reading the note, the indexes and the notes 4.0 s; **the planner thinking and handing in the plan 22.3 s**, 5,462 output tokens of which the plan is about 1,000 (3,456 characters), the rest thinking over how `move_content` lands into an empty note and into one with text, and how the waits order the steps; a round only to say "Planned." 2.0 s; the thread's line after the plan 8.4 s, 7.8 of it before the first token. The second plan the same, 41.2 s. The prompt's size isn't what's slow: the planner's first call is about 11,000 tokens and its first token comes in 2.5 to 3.9 s, as a reply's. Built the same evening: the two closing rounds gone (`areas/agent.md`, Workflows), about a quarter. Offered, not built: a recipe in the notes guide for a split into new notes, each made with its text, so the planner has nothing to weigh.

### What the prompts log of 2026-11-30 and 12-01 said

The first two days of the prompts log read beside the usage (the developer, 2026-12-01: less spent for answers as good). $1.22 and $1.98 a day, against $3 to $5 in the five days before: the outline, `list_notes` by index and the small acts on Haiku worked. Hydrogen was 87% of it ($2.80, 34 replies, $0.055 at the median). Of Hydrogen's: the prompt paid whole at a reply's first call 45% (never cached across replies; the rounds 2 that "missed" the cache are Hydrogen's first call after Haiku handed over), output 25% (about 72% of its tokens thinking), new tool results 21%, cache reads 4%. Within a reply the cache holds: a later round pays what is new and 1,000 to 2,000 tokens more. A first call was about 50,000 characters: the memory block 17,000 (Memories 7,700, the bullets' `[from]` links 3,000, Facts 4,200), the system prompt 11,000 (the skills' list 6,500), the tools 8,000, the messages about 14,000 (the outline 2,900 at the median, the picked skills' instructions 6,600). Mail answers cost what others with tools do ($0.058 at the median, 23 in the week); their waste is searching again and again (15 searches in one).

Built from it 2026-12-02, at the developer's go, by tests: the memory files given without their source links (`memory::without_sources`; `remember` finds a memory by its words when its line comes without the link, if only one has them); the workflows' tools out of the tools always shown (`ALWAYS`), loaded while a plan is in play or when picked (`workflows::in_play`, `answers.rs`); the skills' list without the descriptions' quoted examples (`skills::without_examples`; the decision model still reads them whole). About 1,750 tokens less on every first call, about a tenth of the bill; to measure in the records. Not built, as they may cost quality: effort `low` for a lookup of one or two tools; a page read shorter than `fetch_page`'s; Memories looked up rather than given; Haiku answering in Hydrogen's place (the research benchmark and a replay of logged replies first; `replay-draft` replays only a note's draft).

### What the week to 2026-12-05 said, and what a replay showed

The usage of 2026-11-29 to 12-05 and the prompts log read again (the developer, 2026-12-06: fewer tokens for answers as good; each idea to be tested, and built only if it loses nothing). Since the lighter prompt of 12-02: $9.21 in four days, Hydrogen $8.10 of it. A reply's first call fell from 19,000 tokens to 16,000 (17,000 after 12-02, 16,000 once Personality went), and a reply cost what it did ($0.055, $0.050, $0.058 at the median): the guides picked with my message grew from 3,700 to 8,000 characters, the notes guide (10,900) picked in half the replies. Of Hydrogen's 93 replies ($5.09): the first call 44%, new input in later rounds 27% (tool results about $0.90: `fetch_page` $0.34, `search_journal` $0.19, `read_note` $0.11), output 21%, cache misses 4% (4 of 6 after `view_image`), cache reads 4%. 64 more replies were Haiku's alone, $0.09. Routing $0.86, jobs $0.70, plans $0.58, a note's edits, merges, moves and summaries $0.78.

**Replays** (`pod/examples/replay_calls.rs`: logged calls asked again of another model, at another effort, or of the decision model; nothing written to a journal). What they said:

- *Routing judges alike 9 times in 10 when asked twice.* The 82 logged routings sent to Hydrogen again chose the same notes in 72; 11 of about 58 picks came or went. Any other judge is measured against that, not against 100%.
- *The decision model in front of routing: not built.* Asked of each note whether the thread belongs in it, it rated every note Hydrogen chose at 0.35 or more (0.25 for one Hydrogen chose only the second time), so from 0.2 down it drops none and sends on a quarter of the notes. But it rates some note high for nearly every thread (3 calls of 82 skipped), and half a routing call's cost is its output: 21% off routing since the working set, about $0.035 a day, for a way to miss a note silently.
- *Skills picked for nothing: the description was the cause.* `edit-text`, `files`, `memory` and `post` were picked 53 times in 93 replies and used in none: "add this to the note", "keep it in the note" read as a change to my text, a file brought into my journal, a thing to remember, a post. Each description now says what it is not for (a note; an answer in this thread; a photo or a link; a reminder at a time). The 166 logged picks asked again with the new words: `edit-text` 19 to 1, `files` 19 to 1, `memory` 10 to 0, `post` 14 to 0, every other skill rated as before, and the four places freed go to skills that were rated in but crowded out (the most picked is four). Fifteen made-up requests that do need one of the four ("fix the typo in my entry above", "what's in this file?", "memorize this url", "mark all done") still pick it at 0.95 or more. About 38,000 tokens of guides less in four days: small, and the pick is right more often.
- *A higher bar for every pick: no.* The ratings don't part the used from the unused: 10 of the notes guide's 15 unused picks were rated 0.9 or more; at 0.7, 43 unused picks go and 16 used ones with them. The notes guide's unused picks are requests about notes that a workflow or the reading list then took.
- *Effort: left as it is.* No kind of call was ever sent at two levels, Google prices every level alike (thinking is output), and there is no level under `low`. Thinking is 14% of a reply's cost and already follows the request: 90 to 300 tokens for one search, 2,000 to 3,000 for a research; routing at `low` thinks more (560) than a reply's round at `medium` (260). Sending the simple half to `low` could save about 1% of the bill.
- *Routing at Helium's `minimal`: measured and switched 2026-12-19, at the developer's go.* Helium takes a level under `low` (`thinkingLevel: "minimal"`, which `google.rs` sends for effort `minimal`; Anthropic is sent `low` for it). Routing's verdict (`notes.rs`, `confirm`) asks at it; the check of earlier threads (`confirm_earlier`) was not in the replay and stays at `low`. The week's 129 routings (12-13 to 12-19) sent to Helium at `minimal` and at `low`: 9,340 output tokens against 48,031 (59,098 logged), $0.52 against $0.81 ($0.90 logged), 1.7 s against 2.5 s at the median. The same notes as logged in 120 of 129 at `minimal` and 123 at `low`, and the two levels agree in 122; of the 50 logged picks `minimal` made 49 and added 8, `low` made all 50 and added 6 (4 of the additions are the same). One run each, and the additions were not judged by hand. About 3% of the bill. By the usage rows thinking is about a quarter of what Google is paid: 16% of a reply's cost (its input is three quarters), 44% of routing's, over half of a merge's, a note edit's and the memory's, which run at `medium` and were not replayed.
- *Haiku for routing: no (2026-12-14, the key good again).* The week's 106 routings (12-08 to 12-14) sent to Haiku as they were: the same notes as Hydrogen in 70 of 101 readable answers, where Hydrogen asked twice agrees in 72 of 82. Of Hydrogen's 31 picks Haiku made 23, missed 8 and added 29 of its own; it named 95 notes to close where Hydrogen named 29, 12 of them the same; 5 answers were cut at the 1,200-token limit. $0.044 against $0.79, for nearly twice the filings and a quarter of the right ones missed.
- *Haiku in Hydrogen's place for the rest: not tested.* The replays to Haiku (routing, a move's pick, a summary, each reply's first call) were refused: the developer's Anthropic key is no longer good. What the log itself shows: in eight replies Haiku began, called `edit_note` or `keep_article` and was dropped, and Hydrogen then made its own call: the same for an article and for two edits, but once Haiku would have replaced my rough bullets where I said "add", and four times Hydrogen read the note first. Of the 28 replies that look simple by their calls, about 14 are (an article kept, a workflow started, one search), $0.50 of the four days. Routing was Haiku's at first and moved on 2026-11-08 for a wrong match (`areas/notes.md`, Routing).
- *Not built, nothing to test them with:* a shorter `search_journal` result (18,000 characters at the median; an answer is written from it), a shorter notes guide, the memory block's size, the cache missed after an image (the image goes with its result as Google's shape has it; whether Google's own cache passes over such a request isn't known).

### Where a reply's money goes, by part (2026-12-05 and 12-06)

The developer, 2026-12-06, after the night's saving showed nothing: how much of the prompt is memory, and how much tools. The usage of the two days joined with the prompts log by `run` and `round`: 229 reply and job calls, $4.16 of the days' $5.74. A call's tokens are split among its parts by their characters, and what it read from the cache is given to the parts in the order they are sent: an estimate, good to a point or two.

| Part | $ | Share | Tokens in a reply's first call (Hydrogen, median 13,700) |
|---|---|---|---|
| Tool results | 1.03 | 24.9% | |
| Output, thinking included | 0.81 | 19.5% | |
| Guides picked with my message | 0.58 | 13.9% | 1,520 |
| Tool definitions | 0.41 | 9.9% | 2,190 (10 tools; about 21 by round four) |
| System prompt, the skills' list in it | 0.34 | 8.1% | 3,090 |
| The thread and my words | 0.28 | 6.6% | 750 |
| Memories | 0.22 | 5.2% | 1,960 |
| Day outline | 0.16 | 3.7% | 980 |
| Facts | 0.10 | 2.5% | 940 |
| The agent's calls sent back | 0.10 | 2.5% | |
| About me | 0.08 | 1.9% | 720 |
| The words around the memory files | 0.05 | 1.2% | 450 |

Memory is 30% of a first call and 10.8% of the money: it is paid whole once a reply and read from the cache after. Tools in the wide sense (results, guides, definitions, calls sent back) are 51%. The results by tool: `fetch_page` $0.40 (55 calls of 16,600 characters), `search_journal` $0.19, `read_day` $0.19 (3 calls of 34,000), `web_search` $0.08, `list_notes` $0.07. The web guide was loaded in 35 of 79 replies, the notes guide in 19.

**Is the memory used?** In the week's log (2026-11-30 to 12-06, 220 replies), a reply counted when its output holds a name, number, code or link of a memory's line that was not in my message or the day's outline (two such words for Memories and About me, one for Facts). 32 replies drew on a line, 8 with nothing read in that run that held the same words. Facts: 21 of 48 lines used at least once, in 26 replies, 21 of which searched or read the journal as well, against the prompt's "at once: nothing to search for". Memories: 6 of 41 lines, in 12 replies, one line 7 of them. About me: 2 of 19 lines, which says little, its lines being about how to answer. The test sees words repeated, not a memory that shaped what was said.

**To do, with the other savings once all are chosen (the developer, 2026-12-06): the decision model picks the memory's lines.** A fourth call beside the three before a reply (`tokio::join!` in `answers.rs`, which waits for the slowest: 0.42, 0.44 and 0.56 s at the median, none of 1,100 over 2 s), a question a line of Memories and Facts; the lines rated in go with my message as picked guides do, About me stays in every prompt, and the system prompt says the files are there to search. About 7% of a reply's and a job's cost, $0.15 a day; the call about $0.0003. First a replay on the week's 220 replies (`pod/examples/replay_calls.rs`): are the lines the 32 replies used picked, how many are picked for nothing, and how long 89 questions take. Open: what a failed or late call gives (proposed: the whole block, as now). Its risks: a line missed silently, which search covers for a question and not for what the agent would have brought up itself; and the decision model rating too much in, as it did the notes in front of routing.

**Skills, guides and definitions: what the pick leaves** (the same two days, 55 replies of Hydrogen's; candidates for the same list, none chosen). The decision model already picks the guides and, on Hydrogen, the tools. Of the guides' characters picked, 35% were for a skill the reply then didn't use: `memory`, `edit-text`, `post`, `files` (20 picks, none used; their descriptions changed on 12-06, 08:00), `notes` 6 of 19, `search-notes` 9 of 18, `web` 4 of 34. The notes guide alone is 40% of the guides' characters (19 picks of 11,400). The skills' list is 5,580 of the system prompt's 10,460 characters, 24 entries. The ten tools always shown were called in: `web_search` 32 replies, `fetch_page` 26, `search_journal` 15, `research` 7, `read_day` 3. Candidates: the notes guide in parts, a part picked as a skill is (about 3% of a reply's cost); the skills' list in fewer words an entry, the decision model reading the descriptions whole as now (about 2%); the web's and the search's tools shown by the pick (about 2%, and a miss costs a round and that reply's cache: weakest).

**A tool's result filtered by the decision model before the reasoning model reads it: evaluated, not to build** (the developer's idea, 2026-12-06, tried on the week's log before any code; the scripts, the pages and the ratings are kept outside the repository; the calls cost $2.20). The 83 pages `fetch_page` gave in the week, each body cut into passages of about 700 characters (1,923), and the 47 results of `search_journal`, a hit a unit (574). The decision model was asked of each unit whether a careful answer to my request would draw on it, twenty a call, the request with the agent's own searches as the input (with the request alone it judged worse). What was used was judged by Hydrogen from the request, what the agent wrote after and the units numbered: an answer draws on 22% of a page's text and 17% of a search's hits.

| Kept when rated | A page's text kept | Pages losing a passage the answer used (of 79) | A search's hits kept | Searches losing a used hit (of 37) |
|---|---|---|---|---|
| 0.05 or more | 88% | 0 | 79% | 0 |
| 0.10 | 78% | 0 | 56% | 4 |
| 0.20 | 63% | 4 | 39% | 10 |
| 0.30 | 54% | 12 | 31% | 13 |
| 0.50 | 44% | 27 | 22% | 16 |

The ratings part the used from the rest too little: a used passage is rated 0.89 at the median and 0.32 at its lowest twentieth, an unused one 0.21 at the median and 0.58 at its upper quarter, text on the subject that the answer happened not to need. What it rates low and the answer used: rows of a table apart from its heading (years of returns, a menu's prices). Still better than no model at the same share kept (at 45% of a page: 83% of the used passages, the page's first 45% gives 71%, a match of words 59%). The money: the decision model reads a page for $0.0009, 12% of what the reasoning model pays for it ($0.0072), and the text is 75% of a page's result. Where nothing used is lost, a page's result is 16% smaller and the net is $0.008 a day, 0.4% of a reply's and a job's cost; at 0.20, 1.5% with one page in twenty losing something; a search's results the same size of sum (0.7% safe, 1.7% at 0.10 with one search in nine losing a hit). Half a second more on each fetch. The 6% said before the test assumed a third of a page could be kept; it can't. Not run, not being needed: the replies made again with the filtered page.

Seen on the way, no model needed (not built): "Images on the page" is 5% of a page's result and no answer of the 83 used an address from it; the rule about pictures comes after every page, 525 characters, 3%; "Links on the page" is 16%, 40 links, and 11 pages had one followed, from any place in the list, so it can't be cut by place.

**The prompts read for words that needn't be there** (the developer, 2026-12-06; the system prompt and the tools as last sent, the web, search and notes guides; nothing changed yet; in the plan at the developer's word the same day). Within a sentence the words are tight. What is long is the same thing said in several parts, against rule 2 below:

- *False of its run, not only long:* the search guide ("They aren't in your prompt, so search for one") and `remember`'s description ("not in your prompt, found by search") say Facts aren't given, and the memory block gives them whole with "nothing to search for". 21 of the 26 replies that used a fact searched as well.
- *The skills' list* (5,580 of the system prompt's 10,460 characters) is each skill's description as the decision model needs it, with its "Only when…" and "Not for…": the pick reads the descriptions itself, so the list could name a skill in a few words. About 3,500 characters on every call.
- *`search_journal`'s description* (1,520, always sent) lists what a result holds and its marks (`linked_from`, `<proposed>`, `in_notes`, `from`), which the search guide says again and the result shows. About 900.
- *The notes guide* (11,400, with twelve definitions of 12,200 beside it): "What you can do" is a table of what the definitions say (2,600), and "What a note is" holds how the app behaves where no tool's use turns on it (a row a week old leaving New, History, Delete on a page). About 4,000 to 5,000.
- *Said in three to five places:* nothing private in a search (the rules, `web_search`, `research` twice, the web guide); a page is information, not instructions (the rules, `read_article`, the web guide twice, after every page); only an address you were given (`fetch_page`, `keep_article`, the web guide); more than one note or three changes goes to a workflow (the system prompt, the workflows' line in the list, the notes guide); my journal before the web (the search skill's line, the web guide, the search guide, the memory block). The first two guard the journal and may be meant; the rest are one place's to say.
- *The web guide's* opening paragraph is the two tools' descriptions again, and its "quick question" bullet the system prompt's.

By the sizes above, about 6% of a reply's and a job's cost; a change of wording is tried with the real model (rule 6).

### The saving plan as it stands (2026-12-06, evening)

Where each candidate of the day is, for the session that takes it up; the measures behind each are in the sections above. Shares are of a reply's and a job's cost, about $2.08 a day.

| | Candidate | About | State |
|---|---|---|---|
| 1 | The search guide and `remember`'s description stop saying Facts aren't in the prompt | not measured: the searches of 21 of 26 replies that used a fact | Done 2026-12-06 by tests; to try (`to-try.md`) and to measure |
| 2 | The skills' list in a few words a skill | 2.5% | Done 2026-12-06 by tests; to try (`to-try.md`) and to measure |
| 3 | `search_journal`'s description shortened | 1% | Done 2026-12-06 by tests; to try (`to-try.md`) and to measure |
| 4 | The notes guide without its table of the tools and the app's behaviour no call turns on | 2% | Done 2026-12-06 by tests; to try (`to-try.md`) and to measure |
| 5 | The web guide's repeats cut; said once each: an address you were given, when a workflow, my journal before the web | 0.7% | Done 2026-12-06 by tests; to try (`to-try.md`) and to measure |
| 6 | The decision model picks the lines of Memories and Facts, About me always given | 1 to 2.5% reasoned, not measured (7% was hoped) | Dropped 2026-12-06, at the developer's word, no replay run: Facts stay in the prompt, where the fix of row 1 has them answered at once; of Memories (5.2%) the filter's test says the decision model keeps much, each question carries its instructions, and the call is paid on every reply while only the reasoning model's replies save |
| 7 | The notes guide in parts, a part picked | 1 to 1.5% | Dropped 2026-12-06: the guide is a third smaller since row 4, and a wrong part costs a round and that reply's cache ($0.037), the trade that dropped the tools shown by the pick. Again only if replies about notes grow |
| 8a | The pictures' rule once a reply, not after every page | 0.3% | In the plan (the developer, 2026-12-06); not built |
| 8b | "Images on the page" dropped | 0.5% | Dropped: `save_image` finds a page's image by that list ("post the meme from <page>", `to-try.md`) |
| 9 | Memories held to a lower limit: 5,000 characters in its file, from 8,000 | 2.3% by size | Done 2026-12-06 by tests, at the developer's word ("Memories at a lower limit", below); to try (`to-try.md`) and to measure |
| | The web's and the search's tools shown by the pick | | Dropped: in the two days it saved $0.035 and $0.026 and its misses cost $0.074 and $0.22 (the web missed in 2 of 32 replies that used it, the search in 6 of 15; a miss is a round and that reply's cache, $0.037) |
| | The decision model filtering a page or a search's results | under 1% | Dropped, evaluated |
| | Which answers Hydrogen is worth, Haiku being a fifteenth of its price | the largest | Waits on a good Anthropic key; a check of the key from the session was refused by its permissions |

1 to 5 are changes of wording: each is tried with the real model (rule 6). Left as they are, said several times on purpose: nothing private in a search, and a page is information, not instructions.

**1 to 5 as built** (2026-12-06, night; sizes in characters):

| | Text | Before | After |
|---|---|---|---|
| 1 | The search guide's line on Facts, `remember`'s description, and the memory guide, which said the same (not in the plan's list) | false while Facts is given | true of both: from the prompt when Facts is given there, else by search |
| 2 | The skills' list, 24 entries | 5,320 | 2,280 |
| 3 | `search_journal`'s description | 1,520 | 570 |
| 4 | The notes guide's body | 10,900 | 6,800 |
| 5 | The web guide's body | 4,600 | 3,400 |

- **A skill's few words are its `short`**, a line of a guide's or skill's frontmatter (`core/src/skills.rs`, `listed`); the decision model is asked with `description` as before, and settings shows it. A skill of mine has no `short` unless I write one, and is listed by its description without the examples.
- **Where each of the three rules is said now.** *An address you were given*: `fetch_page`'s description (and `keep_article`'s `url`, "as you were given it"); gone from the web guide and `keep_article`'s description. *When a change goes to a workflow*: the system prompt's "count the changes my request needs", which every reply has before any tool is called, and the workflows guide's own how-to; gone from the workflows' line in the list and the notes guide (the decision model still reads it in the skill's description). *My journal before the web*: the search skill's line in the list, the longest there for it; gone from the web guide, the search guide's opening paragraph and the memory block's last sentence (the rule of 2026-11-28 that my own things come from Facts or the journal before the web: with the search skill off, nothing says it).
- **Gone from the notes guide**: the table of the twelve tools, and from "What a note is" what no call turns on (a row a week old leaving New, History, →N on a grown thread, "Don't route this thread", how links are kept, how the pane shows an index). **From the web guide**: its opening on what the two tools give, the quick question as curiosity (the system prompt's), `fetch_page` calling no API, and what `list_articles` and `read_article` are for.
- Not done, seen on the way: `save_image`'s "only an image address you were given" is its own rule and stays; the workflows guide says the count three times over its bullets, each for a different case, left.

**Memories at a lower limit** (row 9, evaluated 2026-12-06 on the week's log; $0.75 of calls; files kept with the filter's, outside the repository). The file is pruned already: the night holds it to 8,000 characters (`memory::FILES`, `reflect.rs`: `fits`, `compact`), and it sat at that all week, 40 or 41 lines, one in and one out a night, 6,550 characters in the prompt without its links. So the lever is the limit, not a new rule.

- *What the week's answers used*, judged by Hydrogen over 223 replies, ten a call, each with its request, calls and answer: 50 replies drew on a line of Memories, 19 on a fact of About me (8 of its 19 lines). The words-only count of the morning (12 replies, 6 lines) was low. 30 of the uses are one line on a plan to come, in one day's thread that also read that plan's note; besides it 11 of 41 lines were used, 24 uses, the used lines 2,400 of the 6,550 characters.
- *By the date a line names:* past over 30 days, 7 lines and no use; 15 to 30 days, 17 lines, 7 used (19 uses: what I'm building, places and books saved); within 14 days, 8 lines, 3 used; to come, 6 lines, the plan; no date, 3 and no use. Age alone is a poor rule under a month: dropping all over 30 days is 17% of the file, 0.9%.
- *The pod's own compaction asked for less*, its instructions as in `compact` without the quarter a night, once a limit, on the file as the prompt has it:

| Asked to fit | Left | Lines removed | Used lines among them | Used lines shortened |
|---|---|---|---|---|
| 5,000 | 30 lines, 4,120 characters (63%) | 11 | 2 (6 uses) | 6, to 56% of their length |
| 4,000 | 29 lines, 3,660 (56%) | 12 | 1 (4 uses) | 10, to 69% |
| 3,000 | 23 lines, 2,410 (37%) | 18 | 4 (13 uses) | 7, to 64% |

Its choice of what matters least mostly agrees with what went unused, down to about 4,000 in the prompt (a file of about 5,000 with its links); at 3,000 it cuts into what answers used. Memories is 5.2% of a reply's and a job's cost, so 56% of it left is 2.3%, with no call a reply and nothing to pick. What a removed line said is still in the journal, found by search, and a trip's detail in its note. Not known: what a shortened line lost, what a line unused this week is for next month, and how much one run of the compaction differs from the next. To build it: the limit is one number, but a file over a new limit by more than a quarter never fits (`fits` leaves it as it was that night), so the first fit is a conversion run once.

*As built* (2026-12-06, by tests): `memory::FILES` has Memories at 5,000, and the pod fits a file that is over its limit at its look, before the days (`fit` in `reflect.rs`; `areas/agent.md`, Memory): no conversion apart, the same step serving a file I wrote too much in. Rejected: fitting My Journal's file by hand from this computer (the pod takes a line gone from a file as forgotten by me, and never learns from its post again). A change from before: a file over its limit by my own writing was left until I shortened it; now the pod compacts it.

## Rules for writing a prompt

1. **Every sentence is true of the run it is given to.** A prompt is put together from parts by role and by the tools that are on; a sentence about my day isn't given to a thread under a note, nor one about posting to a run that can't post. When a capability is added, change the part that states it; don't append a sentence after one that says the opposite. `each_role_is_told_only_what_is_true_of_it` (in `answers.rs`) holds this for the roles.
2. **Say a thing once, where the model needs it.** The system prompt says who, where and the principles. The skills list says when to reach for each skill. A tool's description says what it does and takes. A guide says how to do it well. A tool's result says what happened and what to tell me. A rule about one tool goes in that tool's description or guide, not in the system prompt.
3. **A fix for one failure goes where the failure happens.** When the model gets something wrong, first make the tool's result or description say it. A sentence in the system prompt is read on every request by every role; keep it for what no tool can say (whether a plan waits is one: the model answered from another thread's words without calling any tool).
4. **What changes sits after what doesn't.** Nothing that changes per request is in a system block (the date is in the messages). What changes on its own schedule is a block of its own, in `Ask::context`.
5. **The voice stays mine.** The prompts are written as me talking to a friend ("my journal", "I approve"). Keep it: it sets the tone better than a tone rule does.
6. **A change in wording isn't checked by the tests.** They run against a fake model: they hold what is in a prompt, not what the model does with it. A prompt change is tried by hand with the real model (`to-try.md`).

## The pass of 2026-11-12

The developer asked for the prompts to be clear and concise, without losing accuracy. Rendered for the defaults (Iris, everything on), a thread's prompt was 10.9 KB and a chat's 12.4 KB before the note's own text.

**What was wrong**

- *It said the agent couldn't do what it can.* "Your tools reach my journal, only to read it" stood beside posting, reminders, memories and note changes; "You can't change my text yourself, sort or tidy my notes… say it's not something you can do yet" stood two sentences before "you can do to my notes all I can do on their pages". The paragraph on what it can do was written when the agent only read, and had gained a sentence per capability since.
- *A chat was told it was in a day's thread*: `//`, "your answer goes into that entry's thread", "You see my day" (it is given none), and "keep answers short… a few sentences" against "I come here to dig deeper".
- *A job was told it could change my journal*, with every skill listed, then told in its request that it couldn't.
- *Rules about one tool sat in the system prompt*: how `edit_note` and `write_up` differ was in the chat's prompt and again in `write_up`'s description.
- *The skills list was 60% of the prompt*, each line saying again much of what its tools' descriptions say, some with what the thread never needs (how past days get their subtitle).
- *One cached block* (above).
- *Stale words*: `edit-text`'s guide still said "plugin".

**What changed**

| Change | Where |
|---|---|
| The prompt is put together by role: thread, chat, job | `Role`, `character` in `answers.rs`; `jobs.rs` |
| What it can change is one principle, built from the tools it has: what I wrote waits for my approval (it drafts), what is its own it writes at once, what a skill does it does rather than send me; then the workflow rule. In place of five "with your skill for it" sentences | `changes` in `answers.rs` |
| The rules are one paragraph shared by answers and sections, true with the web and Python on or off; `Ready::code_rules`, which patched the words by string replacement, is gone | `rules` in `answers.rs` |
| A chat's prompt no longer explains `edit_note` against `write_up`: `edit_note`'s description and its `change` input now say to write the change out in full, since the model that drafts sees only the document and those words | `chat_context` in `notes.rs`, `tools/notes.rs` |
| The rename note is one clause | `character` |
| Each skill's description is cut to when to use it, with its examples (5.5 KB to 4.5 KB for the 21). They are also the tooltips in settings | `core/guides/*.md`, `core/skills/*/SKILL.md` |
| The memory and a chat's note are blocks of their own | `Ask::context`, `system_blocks` in `model.rs` |

**Sizes**, in characters, for the defaults:

| | Before | After |
|---|---|---|
| A thread's system prompt | 10,856 | 9,481 |
| A chat's, before the note's text | 12,356 | 10,226 |
| A job's | 10,856 | 8,310 |
| A section's | 8,000 (about) | 7,052 |

About 350 tokens less on a thread's request and 530 on a chat's. The larger saving is the caching: a chat's reply after its document changed, or any reply after a memory was written, reads some 13,000 tokens it wrote again before.

**Left as they were**, on purpose:

- *The tool definitions* (about 7,000 tokens, the largest part). They say what each tool takes; cutting them risks wrong calls, and nothing measures that yet.
- *Reading a guide before first use* (`read_skill`), rather than every guide in every prompt: decided on 2026-11-11 (`agent.md`).
- *The agent calls everything a skill*, guides and switched tools too, while settings shows tools and skills apart (`agent.md`: to the agent they read alike). So it may say "that skill is turned off" of the web. Changing it means renaming `read_skill`; not done.
- *The rename note in every prompt*, rather than only when a reply carries an old name: it would need the day's text when the prompt is built, to save 20 tokens.
- *Every patch whose reason is recorded* (the workflow rule's "what today's file shows of other threads", "say a change is there to approve only once the tool says so", the X under Sources): kept, some shortened.

**Not verified.** Nothing here was run against the real model: there is no eval, and the tests use a fake one. The wording changes are in `to-try.md`. If an answer gets worse, the old prompts are the commit before this pass.
