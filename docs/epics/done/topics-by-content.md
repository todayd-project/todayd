# Epic: Topics shaped by what they hold

Status: **done** (2026-11-21, the developer). Was: built (2026-11-09, the night after it was proposed with the developer), covered by tests, not yet tried. How it works is in `areas/notes.md` (Files, Making one, Routing, Merge, A topic's summary, kept current, Search).

How topics work today is in `areas/notes.md`; the topics epic is `topics.md`.

## Goal

A topic routes and merges by two fields I write when I make it: `description` (what belongs in it, read by the router) and `format:` (the document's shape, read by the merge). The developer, 2026-11-09:

1. **They cost thought up front.** What a topic will hold is hard to say when it starts; it grows as logs are routed, merged and edited with the topic's chat.
2. **They drift.** The document keeps changing, mostly through the chat, and the description and format stay as written, so routing and merging follow a spec the topic no longer matches.

They were the quickest way to get routing and merging working: a spec kept beside the content, never tied to it. **The document is the one true account of a topic.** Routing and merging read it, through a solid summary of what it holds and its table of contents.

The same summary and table of contents give the agent an index of my topics, as in Karpathy's LLM Wiki pattern (`index.md`: each page with a link, a one-line summary and a little metadata, read first to pick the pages to open; his gist is a pattern, not a standard).

The router judges each topic on its own, not against its neighbours. When logs keep matching several topics, I tidy them up myself (merge them, split them, archive one).

Use case (`use-cases.md`, Next): Topics that keep up with what they hold.

## What changes

| Today | After |
|---|---|
| `description`, written when the topic is made, for routing | `summary`, what the topic holds, kept current by the agent (TC-1) |
| The router reads descriptions and headings | it reads the title, summary and table of contents (TC-2) |
| `format:`, its templates in the new-topic box, Reshape after a format change | gone: the merge follows the document's own structure; a new shape is asked of the topic's chat (TC-3) |
| The new-topic box asks for a description and a format | a name, or nothing when started from a log (TC-4) |
| The nightly merge (`nightly:`, Auto merge, the post on today of what it merged) | gone: a topic is merged when I press Merge (TC-5) |
| The agent posts on today the topics I updated (10 to 20 quiet minutes after an edit) | gone (TC-5) |
| `list_topics` gives titles and descriptions | an index: title, summary, table of contents, sources, last change (TC-6) |
| Search knows a topic as a whole by its name and description | by its name and summary, shown under the topic's results (TC-7) |

## Topic metadata

The rule: **keep only what can't be worked out from the document.** Anything derived and stored drifts (the problem this epic fixes) and rewrites the file, a sync each time.

| Where | Field | Written by | What it is |
|---|---|---|---|
| Front matter | `title`, `status`, `color`, `order`, `kind` | me | As today |
| Document | the summary, a `>` paragraph at its top | the agent; I can edit it | What the topic holds (TC-1, TC-8). Replaces `description`, then the front matter's `summary` |
| Worked out | table of contents | | The document's headings |
| Worked out | sources, first and last log | | `## Sources` |
| Worked out | last change | | The file |
| Worked out | logs waiting | | `## New` |

Not kept (the developer, 2026-11-09): `format` (a spec beside the document, as `description` is); `nightly` (the nightly merge felt a gimmick); a topic's edges learned from my corrections (`scope.md`) and its recent logs as examples for the router ("I'd rather make the summary solid").

Existing topics: a first summary from each document (an empty one's from its description); then `description`, `format` and `nightly` lines leave the files.

### What the router reads of a topic

- **title**: the topic as I see it (`title:`, or the file's name without one). The file's name is the topic's lasting id (its chat, pod data and links hang on it; a rename changes the title only, WF-2), so the pod maps the model's answer back to it, and sends the names only when two titles are the same.
- **summary**: the `>` paragraph at the document's top (TC-8; the front matter's `summary:` until it moves).
- **table of contents**: the document's `##` and `###` headings, indented by level, read when the router runs; about 30 at most, the `###` ones dropped first past that. Always current, it covers what the summary hasn't caught up with yet.

Past 15 topics, the shortlist by meaning compares the log with the summaries.

### Keeping summaries current at a low cost

- **A merge writes the summary in the same call**: it reads the whole document and writes the new one already, so most content arrives with its summary at no extra call. A merge held as suggestions leaves the summary to the job below, once they are approved.
- **A job, about every hour, for the rest** (chat changes approved, my edits): a topic whose document changed enough since its last summary (its table of contents changed, or roughly 10 to 15% of its text), and has been quiet 30 minutes. The pod keeps the document as last summarized, in its pod data, to measure the change against.
- **The reasoning model chosen in settings** (Sonnet 5.5 on the developer's pod: about a cent a summary, 5 to 15 cents on a day of 5 to 15 topics edited), the whole document each time (only what changed saves little, and lets errors pile up).
- **Not now**: several topics in one prompt (the cost is the documents' tokens either way; one bad answer spoils several), and the Batch API (half the price, results later), should the count grow.

## Out of scope

- An `index.md` file in the journal for tools outside the app (Claude Code, Obsidian, qmd): backlog, if I want my journal read as a wiki elsewhere.
- A log of what changed (Karpathy's `log.md`) and a lint of topics (contradictions, stale claims, orphans): backlog.
- Links between topics and a graph.

## Stories

One story per user journey. Status values: done, partly done, to do.

### TC-1 A topic's summary says what it holds

Status: built, covered by tests (the merge's summary, the routine's choice of topics, `with_summary`), not yet tried. The routine's write with a real model is untried.

Done when: each topic has a summary in its front matter that says what it holds, not only what it is about ("5 bakeries with address and map link; one visit planned Nov 14", not "restaurant list"); one or two short sentences, at most about 200 characters (about 120 in Korean; the developer, 2026-11-09: two or three gave 470 to 620), in the document's language; rewritten as above (Keeping summaries current), my edit to it the base of the next; shown under the title where the description is. A plain note has none; it gets one when it becomes a topic. Existing topics get one when this ships.

### TC-2 Logs are routed by what a topic holds

Status: built, covered by tests (the request, labels mapped back), not yet tried.

Done when: the router judges a log against each topic's title, summary and table of contents, not its description; a topic with an empty document is judged by its name and the log it started from. A log that fits several topics goes to each; the router doesn't weigh close topics against each other.

### TC-3 A merge follows the document as it is

Status: built, covered by tests, not yet tried. A new layout goes through `edit_topic`, its prompt allowing a whole new layout when asked.

Done when: a merge keeps the structure the document has (headings, lists, a checklist), adding a heading only when nothing fits, so a document reshaped in the chat is merged into in its new shape; an empty document takes its shape from its first merge, fitting what the logs hold. No `format:`, no templates, no Reshape: a new shape is asked of the topic's chat.

### TC-4 Start a topic with a name, or from a log

Status: built, covered by tests, not yet tried. From a log, the box opens with the agent's name filled in and Create to press: one tap, not none.

Done when: the new-topic box asks only for a name, and "Start a topic from this" needs nothing but the log; the agent's "start a topic on…" works the same.

### TC-5 Topics change only when I ask

Status: built (the nightly merge, `nightly:`, Auto merge and `digest.rs` removed), covered by tests.

Done when: there is no nightly merge (no `nightly:` field, no Auto merge switch, no "Topics updated overnight" post) and no post of topics I updated; logs wait in New until I press Merge, or ask the agent to.

### TC-6 The agent finds the right topics among hundreds

Status: built, covered by tests (the index's form); that the agent reads it first is held by the topics skill's words only, untried.

Done when: the agent's topic tools give an index (each topic's title, summary, table of contents, sources count and last change), and asked a question, the agent reads it first and opens only the topics that bear on it.

### TC-7 Search finds a topic by what it holds

Status: built, covered by tests, not yet tried.

Done when: a topic's whole-topic search entry (`more::topic_units`' first line, by words and by meaning) is its title and summary, not its description, embedded again when the summary changes; a topic's results in the search view show its summary under the title; the agent's `search_journal` gives a topic's summary with its sections. A match on the summary alone opens the topic at its top.

### TC-8 The summary is the document's first paragraph

Status: built 2026-11-11, covered by tests (core, the routine's choices, the page's look), not yet tried. Proposed and agreed with the developer the same day. Not built: the page showing whether the line is the agent's or mine. Added the same evening, at the developer's findings: the first words typed into an empty topic get `> ` (the placeholder showed one, the text didn't), and a refresh icon under the Bot icon writes the summary again now, as the routine would (no dialog: a prompt asking how to write it was proposed and dropped).

Why: the summary routes logs, yet it sat in the front matter, shown only under the header's chevron, so a wrong early summary ("Only tomatoes so far" for a topic on the whole balcony garden) went unseen. The developer had written `>` lines at the top of five topics to set their direction: what a topic is for draws the line between close topics (herbs and vegetables, issues and ideas, bread and pastry) better than what it holds so far. One summary, not two: the agent's and mine would drift apart.

Done when:
- A topic's summary is the `>` paragraph at the top of its document (after New), not a front matter field; the router, the index, search and the summary routine read it there. A `>` further down is an ordinary quote.
- Shown on the page as the document's first paragraph, with a quiet mark saying the agent keeps it current; on a topic with an empty document, a muted placeholder on the first line says so. The header's summary row goes.
- The agent rewrites a line it wrote; once I edit it, the agent's changes to it come as suggestions. Deleting it hands it back: the agent writes a fresh one.
- A merge, take-out, edit, write-up or move never touches it: the models get the document without it.
- Existing topics: a `summary:` field moves into the document as its `>` line, with no call; where I wrote a `>` line already, mine stays and the field goes.
- Plain notes: none.

### TC-9 The line is the topic's scope, and mine once I edit it

Status: built 2026-11-12, covered by tests (the routine's choices and corrections, the pod's calls, the page's icon and note), not yet tried with the real model. How it works: `areas/notes.md`, "The line is the topic's scope". A line the agent wrote under the old rule is checked once at the pod's first look, a call per topic.

Why (the developer, 2026-11-12): the line is there for the agent to find the topic a log belongs to. On a list topic (issues, a reading list) I write it to set the topic's direction, and the routine keeps turning it into a summary of what the document holds now ("a misaligned delete-confirm button…"), which routes the next, unrelated log worse. Telling the prompt to build on the line as it is didn't hold: shown the whole document, the model summarizes it. I still read the line myself, as I read the summary.

Done when:
- The line says what kind of log belongs in the topic, in a sentence I'd read: still true once every item now in it is done or deleted. An open-ended list names no items; a bounded subject (a trip) may name its main parts.
- My edit makes it mine: the agent neither rewrites it nor suggests a change. The page shows whose it is (a Bot icon, or a pin), and its note says so and hands it back ("Let <agent> keep it"). Refresh on a line of mine asks for one suggestion; nothing comes by itself, and nothing is said about logs that didn't match.
- The agent checks a line it keeps: when the topic first holds something; after two corrections to its routing since the last check (a log I add by hand, one I dismiss from New, one a merge leaves out); when I rename the topic; at Refresh. Not at a merge, nor when the document's lines or headings change. At most one check by itself a day; "keep" resets the count.
- The model gets the title, the line, the headings and the corrected logs' first lines, each marked as belonging and missed or matched and not belonging; not the document. It keeps the line unless the scope doesn't cover something, or the line says what isn't true.
- A check waits while a merge or a workflow runs on the topic, while a change of the agent's waits for me, and until my editing has rested (shorter than the 30 minutes of now); not for New to be empty. The corrections stay counted meanwhile.

Open: the two corrections, and how long editing rests, are guesses to tune. If routing becomes mine to start (→T, a note of issues), a correction is my picking a topic the agent didn't.

### TC-10 A log goes to a topic when I press →T, and is merged from its card

Status: built 2026-11-12, covered by tests (the pod's switch, cap, plan and merge; the cards, the menu and the merge's line), not yet tried in the app or with the real model. How it works: `areas/notes.md`, "By hand, one log at a time".

Why (the developer, 2026-11-12): routing every minute is a gimmick; I press →T when a log is worth keeping in a topic. Merging is the hard part and hard to generalize: it depends on where the topic stands and on what I know about the topic and the log, so the page should show me the log again, nudge me to say how it should go in, and not let logs pile up in New until they are homework.

Done when:
- Nothing is routed by itself; the logic stays, switched off, until I decide. →T is easy to see and to press, and what the agent picked there I can take back.
- New holds at most 5, whatever puts a log in.
- A waiting log is a card: what it says, how the agent would fold it in, a field for how I want it instead, Merge and Drop. A log left for two days says so.
- A merge I don't like is done again with my words on how.
- A merge brings the document up to date: a point a new log changes is rewritten in place, not left beside the news.

Open: whether periodic routing comes back (as a setting, or not at all), with the earlier days' search and the updates that went with it; whether the plan is good enough written from the summary and headings alone; the merge prompt against real topics (old and new side by side on five or six).

### TC-11 A change to a document is operations on its parts

Status: built 2026-11-19, covered by tests (core `edits.rs`; the pod's merge, the retry and the failure, a cut-off answer, an edit that waits, a reorganization by moves, the replay). One real draft ran on the first build and was answered as a rewrite, since removed. On the build without it, one real edit of a long note (2026-11-19 15:05, 113 parts, 26,242 characters; three points added): three inserts, 1,117 output tokens and 19.8 s, of which 16.7 s passed before the answer's first byte and 3.1 s writing it, against 11,000 tokens and 32 to 41 s for the morning's edits; each point landed at the end of its list, the rest untouched. A merge and the reorganization's replay are still to run. How it works: `areas/notes.md`, "Changes as operations".

Why (the developer, 2026-11-19): a merge and a draft in a topic's chat are slow on a big topic, because the model writes the whole text again. The goal: the model uses code as much as it can, and the result can be held against what I asked.

Done when:
- A merge, an edit I ask for and a write-up of a document with text are answered as operations (replace, insert, delete, move, each on a part or a run of parts), and what they don't name is unchanged byte for byte. The model has no way to answer with the whole document.
- A merge lands and a draft waits for me, as before; an edit's result says what was done to the document's parts.
- Operations that can't be made cost one more ask, then fail with the document as it was. An answer cut off at its limit fails too.
- Today's reorganization of that long note, asked again (`replay-draft`), comes as moves with no line lost that the request didn't change, in well under its 49.7 s and 14,889 tokens.
- On that long note a merge takes about half of what it did (29 to 42 s, 7,000 to 11,000 output tokens, 2026-11-19).

Open: whether the model reorganizes well by moves, and how much it thinks to plan them (the replay); how often it answers in a form that can't be made (the pod's log says "can't be made"); a low effort for merges into a small topic; taking a log out and moving content, still written whole; showing what was done to the parts on the topic's page, not only in the agent's reply.
