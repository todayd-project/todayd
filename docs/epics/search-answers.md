# Epic: Search that answers

Status: **designed with the developer, 2026-12-12 (from two searches of the night before: "what was the latest bread baking essay i wanted to read?" and "nora's arrivate time", whose answers sat in the first results' threads, to be read out by hand). ASK-1 to ASK-6 built by tests the same night at the developer's "build all the way to the end", and measured once on My Journal's copy on the laptop (ASK-6). Nothing seen in the app: the look of the page, the field on a note, the answer and the way to today are the developer's (`to-try.md`, "Search that answers").** What was chosen while building is under each story, to change if wrong. Not placed in the beta's order.

## Goal

I ask search in a few words or a whole sentence, and it says the answer, with links to the logs and notes it read it from, over the results by words and meaning it has today. When the results don't answer, it says nothing and the results stand. Going deeper (the web, my mail, a research) happens on today, in a thread, which is then the record the next search finds.

## Shape

Settled with the developer.

- **Search is a page in the main column**, on a computer as on a phone: the field where I pressed it, the results under it at the text's width; the left pane keeps its days. Until now its results took the left pane, far from the field at a day's top right and 320 px wide.
- **The same field at the top right of a day, a note and the Articles page.**
- **Typing searches as before**, on this device, no model. **Enter asks for the answer** (a phone: its keyboard's Search key); a result is opened by a click or a tap, or ↓ and Enter. Until now Enter went into the first result.
- **One call, to the converse model** (Haiku 5.5 on credits), no tools, on the pod. The device sends which results it shows (their days and times, no text), so the answer rests on the rows under it (changed 2026-12-18, ASK-8: and on what the pod's own search adds to them, so an answer can link a log the page doesn't list); the pod reads those passages, each widened to its thread (the answers of both first searches were in a reply of the agent's), in the order shown, each with its day, with About me and Facts.
- **The model says the answer or says it has none.** It names passages by number and code writes the links: an answer naming none isn't shown, and no address is the model's.
- **No answer adds nothing to the page.** No results: no call.
- **No follow-up in the page.** A link to today shows with an answer and without one; it starts an entry on today with the question, and the answer as a quote when there was one, for me to press Ask. An answer I only read leaves no trace.
- **No gate by the decision model** before the call (2026-12-12, from the prices and the filter's evaluation of 2026-12-06, `areas/prompts.md`): it reads at Haiku's price, so it pays only if three searches in four end in silence, a call being under a hundredth of a credit either way; in front it adds half a second to every answer; and it rates passages on the subject that don't answer high, the searches where a wrong answer is likely, and a list's rows low.
- **The list's noise first**: a sentence's small words ("the", "to", "I") counted as matches, and one note's near-identical days filling the list.

## Not built

- **The answer written as it comes.** It arrives whole, about 2 s after Enter ("Ada is looking for an answer…" until then): an answer in a thread streams over the journal's events, which a search has no place in, and three sentences didn't seem worth a second way. A new search drops the wait, not the pod's call (a tenth of a cent).
- **Reminders, articles and facts' rows as sources**: the notes' sections and the days shown are sent. Facts are read whole by the pod either way.
- **The search field on a reminder list's page and a memory file's**: a day, a note and the Articles page have it.

## Not in this epic

- The agent's own tools and the web in the search page: they are today's.
- A conversation kept in the search page.

## Open questions

1. **Haiku's reading on the hard ones** ("latest", two entries alike, a Korean log for an English question): the first measure had none wrong of 18 (ASK-6); the set is small and mine to grow. Hydrogen not tried: Haiku didn't fall short.
2. **Enter on a page asked for by name** ("articles", "about me"): it asks for an answer like any search; the page's row is one ↓ away. To say if Enter should open it.
3. **A search that only Facts answer, with no day or note found**: no call is made (no results sent); the fact's own row is the answer.

## Stories

### ASK-1 Search in the main column

Done when: the day's Search field opens search over the page, the results at the text's width, the left pane as it was; a result opens in the same column with a way back to the results as I left them; Esc and × close search; a phone works as it did.

**Built 2026-12-12, by tests; not seen.** `Search` is a layer over the page inside `<main>` (as the reader is), in the page's column and paddings, its box where a day's field is; it stays mounted, hidden, behind a result gone into. Chosen while building: a click goes into a result (it used to show it beside the list, a double-click going in); ↑ and ↓ only pick a row; "← Search results" sits over the opened page's title, where a page's own way back is, and Esc does the same; × on the results after a result was opened stays on that page, as before; the left pane is no longer closed by a search on a window wide enough for both, and its menu icon stays over the search page.

### ASK-2 The same field on a note and on the Articles page

Done when: a note's page and the Articles page have the field at their top right, and closing a search opened there goes back there.

**Built 2026-12-12, by tests; not seen.** One component, `SearchField` (`Search.tsx`), in the three places. Chosen while building: a phone's note has its icon alone, its row holding the way back too; on a computer the note's title shares its row with the whole field, to look at with a long title.

### ASK-3 A sentence searched as its words that matter, and no note filling the list

Done when: "what was the latest bread baking essay i wanted to read" marks none of "the", "to", "I" and isn't told "Nothing has every word" for them; days alike but for their date show as one row with a count.

**Built 2026-12-12, by tests.** `SMALL` in `core/src/search/query.rs`: 52 English words left out of a query that has any other word, for every search that parses one (the app's, the agent's, the MCP server's); alone they are searched ("about me", "to do"). No word that is also a name or a thing (will, may, us, can). `one_of_each` in `core/src/search/found.rs`: sections with the same title and the same words shown, digits apart, are one row, "and 6 more days like it"; entries are never folded. Chosen while building: the count isn't a way to the other days (a date in the search is). The rows that filled the list of 2026-12-11 were the `demo-stream` plugin's section, written into My Journal's days of late October.

### ASK-4 The answer

Done when: Enter on a query shows the model's answer over the results, written as it comes, its links opening the logs and notes it names; a query the results don't answer, no key, no credits, offline or a slow start shows nothing; a new query drops the call; the call is in the usage records as a search's.

**Built 2026-12-12, by tests and by ASK-6's runs against the real model; not seen in the app; not written as it comes (Not built).** `POST /v1/journals/{journal}/search/answer` (`SearchAsk`: the query, the device's time, the results shown by place; `SearchAnswer`), `pod/src/agent/lookup.rs`, the `search_answer` command, the block in `Search.tsx`. How it works: `areas/agent.md`, "A search's answer". Chosen while building: the first 6 notes' sections and 16 days shown are sent; the first five as ranked are read to 6,000 characters, the rest to 1,500, around the words searched; Facts is one more numbered passage, linked as its file; About me is given and is never a source; an answer with a web address that is in no passage isn't shown; the wait is 12 s; the block is drawn as the agent's reply in a thread, its name over it; an ask is remembered as a recent search.

### ASK-5 On to today

Done when: the link under an answer, and over the results without one, opens today with an entry started: the question, and the answer quoted with its links; nothing is written until I press Ask.

**Built 2026-12-12, by tests of its text and its button; the entry on today not seen.** "Go on with Ada on today →" under an answer, "Ask Ada on today →" when Enter got none; `askOnToday` in `App.tsx` starts the entry as a quote from the reader does (`quoteOnDay`), with `askText`: the journal's first trigger, the question, the answer quoted. Chosen while building: the entry is in today's file as soon as it is started, as anything typed there is, and nothing is asked of the agent until Ask; the link shows only after Enter, so a search I only type has nothing added. Changed 2026-12-12 after the developer's first use (the entry read as a finished post repeating a question already answered): with an answer, the entry is the quote first, labelled `> Search: <the question>`, and the trigger alone under it with the cursor after it, for what is asked next; with no answer, the question after the trigger, the cursor at its end.

### ASK-7: typing suggests, Enter searches and asks

The developer, 2026-12-12, after a morning with it: a search at every key was sluggish and when the results would change was a guess; the answer took a second Enter and showed nothing when there was none.

Done when: typing runs no search; under the box are the searches made before that start so and the index's words that start as the word being typed does; Enter searches and asks in one press; the answer's block always says what came of it; an empty box lists 20 recent searches.

**Built 2026-12-12, by tests; not seen.** `SearchIndex::words_starting` (core, read from the index's terms, the most used first, 6 shown; `search_words`). A word picked ends the word being typed and searches nothing; a recent search picked is searched at once; ↑↓ go through the suggestions, Tab takes the first. While the box says something other than what was searched, the results and the answer are hidden, so what is listed is never for another search; back to the same words, they are there again. The block says "Ada is looking for an answer…", the answer, "No answer in these results.", or "Ada couldn't be asked: " with the pod's words (credits run out had looked like no answer: `search_answer` now fails with why). A type picked searches again in it and asks only if that search has no answer yet. A search is remembered at Enter. Chosen while building: Korean typing gets recent searches only (the index holds Korean as pairs of syllables, no words to show); the words are the days' index's, not the notes'; every Enter is a call, a single word too.

**The order things come in (2026-12-12, after the developer saw one question answered and then not).** Read through for races and fixed, by tests of each order: the ask waits for the results by meaning (up to 1.5 s from the search's start, `ANSWER_MEANING_WAIT_MS`) and is read from what the page then shows, late results among them; it used to go with whatever 0.3 s had brought, so other results were read as the pod was quick or slow. An ask owed to a search is kept by a ref of its own (`wanted`), so a search run again for the same words (the index just built, a type picked) takes it over, where it was dropped. From Enter the page is the new search's: the last results go, "Ada is looking for an answer…" shows at once, nothing is called not found while it runs; a failed search clears the wait. A time's chip removed asks again (other results) and shows only with its search. Found and left: a result is named to the pod by its place in its day (the nth entry), read from the pod's copy; with an entry deleted on the device and not yet synced, another entry would be read. Its time would name it more surely.

**Which searches ask (2026-12-12; the developer: "Pip", "Nora", "travel" each cost a call and a wait for an answer the results couldn't hold).** A rule of the words alone, `Query::asks` in core, said with the search by words' results (`asks`): a search asks when it ends in a question mark, has a word that asks (what, when, how; 언제, 어디, 얼마), starts as a question does (is, did, can), or has three words or more, a time's among them. A word or two looked up asks nothing: no call, no wait, and "Ask Ada →" in the answer's place asks of the results shown with one press. All 13 questions of ASK-6's set that are due an answer pass it; "dentist" is no longer sent. The count of three is the one to move if two-word searches should ask.

### ASK-9: the words suggested are the ones I'd type next

The developer, 2026-12-21: the words under the box were every word of the index that starts as typed, whoever wrote it and however it was used, so they predicted nothing. The index holds the agent's replies, addresses' pieces, file names and ids beside my own words, and the order was only how many entries had the word (`th`: the, that, this).

Done when: a hint is a word I wrote; after a word or two, the words that go with them come first, and after a space they show before any letter; a word I searched before comes before one I only wrote; small words and filler are never suggested; Korean words are suggested; no search runs while I type.

**Built 2026-12-21, by tests; not seen.** `SearchIndex::hints` (`core/src/search/hints.rs`; the command `search_hints`, the box's whole text in, 6 words out). Settled with the developer before building:

- **Only my words.** The index has a second field, `mine`, never searched: my entries, my replies and the sections no tool fills, without the agent's replies (`by <id>`), a link's address, a bare address, code and comments; each word whole, a Korean one without its particles (회의에서: 회의), no single letter, number or id. The index's version went to 4, so each device builds it anew once.
- **Three tiers, the first shown first**: a word in the entries that have the words already in the box; a word of mine in this device's recent searches; any other word of mine that starts as typed. After a space, before any letter, only the first tier.
- **Inside a tier, by use**: each entry with the word counts, an older one less, by the rule the results age by (`recency`); in the first tier only the entries with the box's words. A word written once goes last in its tier (a typo, mostly).
- **Never**: a word already in the box; a small word no search looks for (`query::SMALL`, added while building: the rule below is too coarse for a journal half in Korean, where "the" is in fewer entries); a word in more than a fifth of the entries, from 20 entries on (`FILLER_SHARE`, `FILLER_LEAST`).
- A word picked is added with a space, and the words that go with it are suggested at once.

Rejected: the entries' text stored in the index to read a matching entry's words from (the index stays a quarter of the journal, `done/search.md`, Decisions): the words' own lists are read instead, the filler's long ones left out. Ranking the first tier by how much more often a word comes with the box's words than anywhere (no cut-off to hide a word I use everywhere, a project's name, but it favours rare words and is harder to reason about): to take up if the cut-off hides words I want. Left out: notes' titles and text as hints, and a correction when nothing starts as typed.

Measured (`hints_are_quick_on_a_large_journal`, an 8 MB journal of made-up words, ten times the developer's, the core unoptimized as in the dev app): a word being typed 0.3 to 4 ms; after a space 40 to 46 ms, the one case that reads every word's list.

### ASK-8 More read than the page shows

The developer, 2026-12-18: gather the results so the right one is more likely among what the model reads, if a measure says there is something to gain; search stays quick and its quality isn't traded for that.

Done when: a measure tells a miss of the search from a miss of the reading; what it shows worth changing is changed, an answer no slower.

**Built 2026-12-18, by tests and by the measure; the pod's wait not seen on a pod.** The measure first (ASK-6): the tool searches as the app does, words mixed with meaning, takes a third column that says where each answer is, and says of a miss whether the place wasn't found, was found and cut, or was read and not said. A second set, 53 questions over the journal's eight weeks (written by Claude from the days through the MCP server: a third in the journal's words, the rest reworded or in the other language; 20 with the answer deep in a thread; 8 due none). Before: 49 right of the 58 due an answer over the two sets, none answered of the 13 due none. Of the 9 misses, 6 were the search's: the place not among the results sent.

What a page of results leaves out, and the pod now adds (`lookup::gathered`, `areas/agent.md`, "A search's answer"):

- **Results by meaning past the third.** The page shows at most three found by meaning alone (a short query would fill it otherwise); a question worded otherwise than the journal had its answer in the fifth. The pod adds the ten days' results and six notes' sections nearest to the whole question.
- **A time's word that only mentions a time.** "Which museum had no tour on Monday" searched Monday's days and found nothing. When a time was read, the pod also searches the words with the time as a word.
- **One list**, by Reciprocal Rank Fusion: a result both the device and the pod found comes first, and the first five are read deep, as before.
- **A long thread is cut where most of the question's words are**, not at the first of any: a thread that says "Nora" at its top was read there.

After: **53 right of 58** (52 and 53 in two more runs), none of the 13 answered, no new wrong answer; 2.1 s a call as before, 4% more read ($0.0015 a question). Still missed, the same five in every run: three whose place neither search finds (a calendar's line in Korean asked in English among them), one "last" where three days fit and the model takes an earlier one, one whose question is loose.

Chosen while building, by the measure:

- *The pod searches, not the device*: no app to build again, a phone's among them, and the pod has the index, the vectors and the model. It embeds the question again (35 ms).
- *An answer waits 400 ms at most for it* (`OWN_WAIT`): past that (the model busy with a day, the index being made) the page's results are read alone, as before.
- *Tried and left*: one reading budget spent down the list in place of five deep and the rest short (an eighth to a third more read, no more right); the pod's own results by words for every question (a thread found by meaning fell out of the first five); the entries a first result links (found nothing more).

### ASK-6 Measured

Twenty to thirty questions of My Journal with their answers, some that should get none, kept outside the repo. Done when: a run prints right, wrong and rightly silent, and the developer has read the wrong ones.

**Built and run 2026-12-12; the set is 18 questions, seeded from the log of 2026-12-11, for the developer to grow; a second of 53 since 2026-12-18 (ASK-8, `questions-2026-12-18.tsv`).** `cargo run --release -p todayd-pod --example search_answers -- <journal folder> <keys.json> <questions.tsv> [model]`; the questions and the runs are kept outside the repository. It searched by words only until 2026-12-18; with `EMBED_URL` it mixes in the search by meaning as the app does (`docker run --rm -p 127.0.0.1:8089:8080 todayd-embed:cloud`, `VECTORS` a folder that keeps the journal's vectors: ten minutes to make the first time), and `DRY` runs the search and the reading with no model. The numbers below are the words' alone, of 2026-12-12. On My Journal's copy on the laptop, Haiku 5.5, twice the same: **12 right, 5 rightly silent, 1 silent where an answer was due, none wrong; $0.0013 and 2.2 s a question** (11,900 tokens in, 290 out). The one silence is the search's: "when does nora leave town" finds none of the threads that say it by words. What the runs changed:

- *The limit of 400 tokens gave an empty answer one time in four*: Haiku's thinking counts in it and used it up. 1,500 now.
- *"A question about the world" was told to get none*, so "what is the game hanabi", which a thread of mine answers, got none. Now: from a passage when the journal has it, not otherwise. "What is the capital of australia" still gets none.
- *Every result cut at 2,000 characters* named four of five tools from a thread's start. The first five are read to 6,000 now.
- *`[facts]` written as a source* stayed in the answer as text. Facts is a numbered passage now.
