# Epic: Find anything I ever wrote

Status: done (2026-10-28). Brainstormed 2026-10-26 and settled with the developer 2026-10-27; built in six steps (see Build order) on 2026-10-27 and 2026-10-28, every story tried by the developer in the running app. Left over: the Android build check (with the Android epic) and tuning recency on a real journal (`HALF_LIFE_DAYS`, from use).

## Goal

Over time my days become my knowledge base, so finding something in them has to be as quick and natural as a web search: type a few words, see the entries that have them as I type, open one and land on it. This epic is search by words. Search by meaning, and mixing the two, is the next epic; this one builds the engine that it extends.

Use cases (`use-cases.md`, "Search"): Find anything I ever wrote, Search in Korean as well as English, Search on any device, even offline (the desktop here), Narrow it down (by dates said in plain words), Jump to the moment.

## Out of scope

- Search by meaning and hybrid search (the next epic), and "Ask my notes a question".
- The phone: it gets this search with the Android app, from the same core.
- A search API on the pod: it comes with its first user (the agent, or the phone if it ever asks the pod).
- Narrowing by kind of entry (links, images, agent posts), and filter controls of any kind: dates are said in the search itself (SRCH-5).
- Notes, link titles and what is inside images: notes don't exist yet, and the others aren't in the day files. Notes join search in their own epic; the right pane already takes "a day or a note".

## Design

As brainstormed on 2026-10-26 (`decisions.md`, "Search runs on each device"):

- One search in the core crate (`core/src/search/`), which the app calls through a Tauri command and the pod can call later. The webview only shows results.
- A `tantivy` index per journal on each device, on disk in the app's cache folder by journal id, outside the journal folder and never synced. One document per entry and per template section (plugin sections included), with its day, its time or section, and its text.
- Ranking: BM25, multiplied by a recency factor that decays with the day's age (a half-life of a few months to start, tuned on a real journal), so recent days weigh noticeably more and a much better old match still wins. Ties broken by day and time, so every device orders results the same way.
- The index is a cache. It is built once per device and journal, in the background, when the journal opens. It keeps each day file's size and mtime; catching up stats the day files and reindexes whole every day whose file changed or went (a few ms when nothing did). It catches up at launch and before every search, so a search finds what was just saved, synced or edited in another editor, with no watcher and no hooks in the app's writers (built 2026-10-27, see Decisions). A missing or damaged index, or one from another version (a version string in each commit), is deleted and rebuilt in the background. It is kept in the app's cache folder under the journal's key (`<cache>/search/<key>`), and refused inside the journal.
- Words: Latin and digit runs as lowercased words (English is matched exactly as words). Korean as character pairs: a run of Hangul is indexed as its overlapping pairs (회의에서 → 회의, 의에, 에서), a single syllable as itself. On the query side, a Hangul word loses a trailing particle when two syllables or more remain (치과에서 → 치과), and a one-syllable word matches as a prefix of the indexed pairs (책 finds 책을). No dictionary. See Decisions.
- The index doesn't store the entries' text; snippets come from the day file, only for the results on screen and around the match, from the core's own highlighter, which marks whole written words (Benchmark).
- A prefix or typo is expanded to the actual words in the index before searching, so the highlighter knows what matched.
- Dates in plain words (SRCH-5): a small parser of our own in the core, rules over English and Korean phrases, run on the query before the words are searched. It finds a phrase that names a time (today, yesterday, last week, this month, 3 days ago, last monday, march, last march, march 2025, 2025, 2025-03-14; 오늘, 어제, 지난주, 이번 달, 3일 전, 지난 월요일, 3월, 작년 3월, 2025년), turns it into a date range (weeks start on the journal's week start, as the weekly to-do), takes it out of the words, and the range limits the results. Words that are also ordinary words (march, may, sunday) count as a date only with a qualifier (last, this, in, a year) or when the query has other words; the range shows as a chip I can remove, which searches the phrase as words instead. `chrono` does the date arithmetic. The English date-phrase crates (`chrono-english`, `interim`) are worth a look in the benchmark step, though none is known to do Korean.

## Stories

One story per user journey. Status values: done, partly done, to do.

### SRCH-1 Find something I wrote and go to it

Status: done (2026-10-28): built and covered by tests (`core/src/search/found.rs`, `query.rs`, `src/Search.tsx`, `src/searchmarks.ts`), tried by the developer in the running app.

The journey: I open search with a key from anywhere in the app, or with the search button at the top of the day list, and the app turns into its search view: two panes, the results on the left, the day on the right. The results start empty and fill in as I type; matching entries and sections show as I type, recent days first, each with its day, its time or section name, and a snippet with the words I typed highlighted. I pick one and the right pane shows that day, scrolled to the entry or section, its words highlighted there too. I can edit the day there as anywhere, go through other results, and close search to get back to where I was.

Done when:

- Ctrl+Shift+F and a search button at the top of the day list open the search view: results on the left, the day (later a note) on the right, the cursor in the search box. Esc closes it and returns to the day I was on.
- The results are empty until I type, then follow the typing: a search runs once typing pauses for 120 ms, and an answer that comes after a newer search started is dropped. The word being typed matches as the start of a word (`dent` finds `dentist`) unless the query ends in a space, so results don't empty out mid-word (moved here from SRCH-2, 2026-10-27).
- While searching, the day list doesn't open: the results have its place.
- Results come as I type, one per entry or section, ranked by match with recent days weighing more, without a wait I notice on a large journal.
- A long entry (a pasted article, later a transcript) shows the part where my words are, not its first lines.
- Picking a result shows its day on the right, scrolled to it, with the matches highlighted; the results stay as they were.
- Ctrl+F still searches the open day, as it does now.

### SRCH-2 Find it however I wrote it

Status: done (2026-10-28): built and covered by tests (`core/src/search/query.rs`, `words.rs`, `SearchIndex::clause` and `search` in `mod.rs`); the first try in the running app found plurals not matching, so stemming, folding and partial matches were added the same day, and tried by the developer.

The journey: I don't have to type a word exactly as I wrote it. A word I'm still typing already matches (dent → dentist), a typo still finds it (dentsit), and in Korean a word is found whatever ending it carries (회의 finds 회의에서, 회의를).

Done when:

- Small typos forgiven, ranked below exact matches. (Prefix matching on the last word came with SRCH-1; it ranks the whole word double.)
- Korean words found across their endings, in entries that mix Korean and English.
- Highlighting marks the words as written in the entry (회의에서, dentist), not the query.
- Added 2026-10-28 with the developer, after the first try (plurals didn't match), as what search engines commonly do: an English word finds its other forms (book, books, booking; city, cities), ranked below the word as typed; accents and Unicode forms don't matter (cafe finds café; Korean pasted as jamo is found); and a query with words no entry has together still shows the entries with most of them (at least half), below those with all, under a quiet "Some of the words:" line.

### SRCH-3 Search remembers what I looked for

Status: done (2026-10-28): built and covered by tests (`core/src/search/recent.rs`, `src/Search.tsx`), tried by the developer in the running app, with Clear added at their wish.

The journey: when I open search, my recent searches are there; as I type, earlier searches that start the same way are suggested, and I pick one to run it again. I never save a search by hand.

Done when:

- Recent searches are shown and suggested as I type, most recent first, and I can remove one, or clear them all.
- They are kept by the app on this computer, across journals, and don't sync.

### SRCH-4 Search is ready and up to date

Status: done (2026-10-28): built and covered by tests (`core/src/search/`, `src-tauri/src/search.rs`), tried by the developer in the running app.

The journey: search works as soon as the app opens, and it finds what is in my journal now: what I just typed, a day that came from my other computer, a file I edited in another editor while Todayd was closed. I never wait for it or think about an index.

Done when:

- The first search after launch needs no rebuild; launch catches up with days changed while the app was closed.
- What was just saved, synced or edited outside the app is found in the next search.
- The first time a journal is opened on this computer, the index builds in the background; search says it is still getting ready and shows what it has.
- Deleting the index (or a version change) only means a rebuild in the background; nothing in the journal is touched.

### SRCH-5 Say when in plain words

Status: done (2026-10-28): built and covered by tests (`core/src/search/when.rs`, the range in `SearchIndex::search`, the chip in `src/Search.tsx`), tried by the developer in the running app.

The journey: I search "dentist last march" or "회의 지난주" and get only the entries from that time, without filters to set. The time I meant shows above the results; if search took a word for a date that I meant as a word, I remove it and the word is searched instead.

Done when:

- English and Korean time phrases (see Design) narrow the results to their range, relative to today; a query that is only a time phrase lists that time's entries, newest first.
- The range shows as a removable chip with the dates it covers; removing it searches the phrase as words.
- Ambiguous words (march, may) are dates only as Design says; the parser has tests for each phrase and for words it must leave alone.

### SRCH-6 Search from the day, one type at a time (2026-11-08, after the epic)

Built 2026-11-08 at the developer's wish (after Google Keep's search), tests passing, not yet tried. A rounded "Search" field at the top right of a day's header opens the search view (on a phone beside the way back to today, only its icon); the left pane's search button is gone; Ctrl+Shift+F stays. Over the results, chips pick one type: All, Days, Topics, Reminders, Links, Images; a second tap is All again (`Only` in `core/src/search/found.rs`, the `only` of the `search` and `search_meaning` commands). Links and Images are entries holding one in my own posts (the entry and my replies, not the agent's, whose answers cite the web), filtered from more hits than are shown (`holding`, `fetched`); with nothing typed they list the latest (`latest`), so Images browses my photos, an image result showing its picture. On a phone the view's ← closes it.

- Only on a day: a topic's or a reminder list's header has a long name to fit (the developer).
- One type at a time, as Keep (the developer); rejected: several at once.
- Links and images by what the entry holds; what is in an image or at a link waits (use-cases, Search what I collected: an LLM labelling images and naming them).

## Build order

1. **Benchmark**: done 2026-10-27, except the Android build (see Benchmark below). The spike, as planned: generate a ten-year journal at the large size (entries, pasted articles, transcripts, Korean and English), and measure tantivy's index size, first build and query times; compare `lindera-tantivy` with character pairs for Korean (quality, index size, dictionary size); check that tantivy builds for Android.
2. The core's index and its lifecycle, with tests (SRCH-4). Built 2026-10-27, with the `search` command (hits without snippets yet).
3. The search command and the two-pane view, opening a result (SRCH-1). Built 2026-10-27.
4. Prefix, typos, Korean, highlighting the written forms (SRCH-2). Built 2026-10-28.
5. Dates in plain words (SRCH-5). Built 2026-10-28.
6. Recent searches (SRCH-3). Built 2026-10-28.

## Benchmark (2026-10-27)

A spike outside the repo (a generator and a tantivy 0.26.1 benchmark), on this desktop (22 cores). The generator is kept as `core/examples/gen_journal.rs` (`cargo run --release -p todayd-core --example gen_journal -- <empty-dir> [heavy|large|xl]`), with made-up words in place of the spike's word lists (a system word list and ko-dic's nouns), at about the same sizes (25, 130 and 333 MB). Three generated ten-year journals (3,653 days, about 71,000 entries and sections; English words from a word list and Korean nouns from ko-dic, both with Zipf frequencies, with particles and endings): heavy 20 MB (no transcripts), large 125 MB (a transcript most workdays, an article on a third of days), xl 328 MB (two transcripts every workday, an article every day).

| xl journal (328 MB) | lindera (ko-dic) | character pairs |
|---|---|---|
| First build, all cores / 2 threads | 5.9 s / 16.7 s | 2.5 s / not run |
| Index on disk, with entry text stored / without | 274 MB / 85 MB | 319 MB / 130 MB |
| Open at launch; catch-up scan (stat 3,653 files) | 0.7 ms; 2–4 ms | 0.2 ms; 2–4 ms |
| Reindex one day (15–131 KB), commit, reload | 6–28 ms | 5–10 ms |
| Query, top 20 by match and recency (every query tried) | 0.01–2.2 ms | 0.01–3.4 ms |
| 20 snippets with the query | 1–35 ms; 126 ms for a one-syllable prefix (회) | 0.4–16 ms |
| Process memory after queries | 183 MB | 110 MB |

The large and heavy journals scale down from there (large with lindera: 2.6 s build, 108 MB index, the same query times).

Korean, on 25 hand-written sentences and 22 queries (all words must match):

- lindera: 18 of 22 queries exactly right, 5 entries missed, none wrongly found. Particles in the text and in the query are handled (치과에서 and 책을 find every 치과 and 책). Missed: compounds (회의 doesn't find 회의실, 노트 not 노트북), and 달리기 found nothing, because the dictionary splits it differently alone than in a sentence.
- Character pairs: 15 of 22, 10 entries missed, none wrongly found. A particle in the query breaks it: 회의에서 finds only the 회의에서 entries, not 회의를 or 회의.
- Character pairs with the query-side rules (a trailing particle stripped, a one-syllable word as a prefix; see Design): 18 of 22, 3 entries missed, 1 wrongly found (책 finds 산책), level with lindera. Left: 책을 doesn't find "책:" (a particle isn't stripped down to one syllable, or 회의 would lose 의), and 달리기 doesn't find 달렸다 (only a dictionary knows the verb).
- Unknown words (리모델링 isn't in ko-dic) are split into odd pieces, but the same way in text and query, so they are still found.

Costs of lindera: ko-dic embedded makes a binary 86 MB bigger (5.3 MB → 91.8 MB; 1.5 → 14.4 MB compressed with xz), and loading it adds about 90 MB of memory (process at 151 MB against 64 MB with character pairs, on the heavy journal); loading it from a file with memory-mapping didn't lower that. Its build script downloads the dictionary (mecab-ko-dic 2.1.1) at build time, so an offline build needs it cached.

Findings that change the design:

- **Snippets are ours, not tantivy's.** tantivy's snippet generator highlights nothing for prefix and typo matches, and with lindera it marks the stem (치과 in 치과에서) or pieces (리모, 델 in 리모델링) rather than the written word. The core expands a prefix or typo to the actual words in the index before searching, and its own highlighter widens each match to the whole written word.
- **The index doesn't store the entries' text.** The files have it; without it the index is about a quarter of the journal (85 MB for 328 MB) rather than its size. Snippets are made from the day file, only for the results on screen, and in a long entry only around the match.
- **Speed is no concern.** Every query is a few ms at most on the largest journal, a day reindexes in under 30 ms, and launch needs no rebuild (under a millisecond to open, a few ms to scan for changes). A first build takes seconds on a desktop; on a phone, with fewer and slower cores, expect up to a minute for the largest journal, once.
- **Not checked: an Android build.** tantivy compiles zstd's C code (`zstd-sys`), which needs the Android NDK's compiler; the NDK isn't installed here and comes with the Android epic. zstd builds for Android widely, so no problem is expected.

## Open questions

None open.

## Decisions

- **Everything in a day file is searched** (2026-10-27, the developer): entries, the sections I write in, and plugin sections (the calendar, the market), each a result of its own. Leaving plugin output out, or ranking it lower, was weighed against "when did I meet X"; tuning comes later, from use.
- **Results and the day side by side** (2026-10-27, the developer): search splits the window, results on the left, the day (or later a note) on the right, scrolled to the match and highlighted. Rejected: a box over the day (a command palette), which hides the day a result is in.
- **Dates said in the search, read by rules, in this epic** (2026-10-27): the developer wants search natural rather than filtered. Rejected: filter controls (not natural), and an AI reading the query (a model call on each keystroke, so needing the pod and not working offline, for phrases a small parser handles).
- **Recent days weigh noticeably more** (2026-10-27, the developer): a recency factor on the match score, tuned on a real journal.
- **Search is a view of its own, and it holds the day list's place** (2026-10-27, the developer): opened by a key or a button at the top of the day list, it turns the app into the two panes; the day list doesn't open while searching.
- **Korean as character pairs, with no dictionary, for 0.1** (2026-10-27, the developer: Korean is little used; efficient, exact for English, reasonable for Korean). With the query-side rules it matched lindera on the test (18 of 22). Rejected for now: lindera with ko-dic (better on verbs and with fewer odd splits, but 86 MB more app and about 90 MB more memory, which matters on the phone). One tokenizer on every device, so devices give the same results; changing it later is a rebuild of the index (its version number), nothing in the journal.
- **The notes' words are kept in memory between searches** (2026-12-22; the developer: search had become slow, "Looking for related results…" a second or two after Enter). Measured on My Journal (290 notes, 3.4 MB): the pod embedded a query in about 35 ms, and `more::notes`, which read every note and matched it word by word (a stem and a typo's distance worked out for every word, for each word of the query), took 2 to 5 s in the development build and 0.2 to 0.5 s in a release one, once in `search` and once in `search_meaning`; the titles over a section (2026-12-21) had added about 40%. Now a shelf per journal (`more.rs`, `Shelf`) holds each different word once with its stem and each section as its words' numbers, a file read again when its time or size changed; a search matches each different word once and reads the files only for the snippets of the 20 shown: 2 to 30 ms in a release build, 30 to 250 ms in development, and a search by meaning 180 to 400 ms whole in the app. About four bytes a word in memory, so about the notes' own size; at ten times the notes, tens of ms. Rejected for now: the notes in the days' index (a second kind of document with its own stamps and ranking, for what a list in memory does); the articles stay read at each search, each different word matched once (15 articles, 20 ms in a release build), to follow the notes when they grow.
- **The notes and the articles in an index of their own** (2026-12-22, in place of the shelf above; built on a branch, tried in the app by the developer and merged the same day; the developer: the data will be 10 times today's, "can be like 30x for real", and the days are in an index already). The shelf held every note's words in memory and read every note at the first search after a start; the index (`core/src/search/beyond.rs`, a second tantivy index in `<the days' index>/beyond`) holds them on disk and reads a file only when its stamp changed, or the titles of the indexes over it did. A document per note (its title and summary), per section and per article, and one per file for its stamp. A search walks the postings of its words itself (each word with its stems, typos and prefixes, as the days': `expand`) and scores as the shelf did: the same results in the same order as main's, checked list for list on My Journal (89 queries, typed and whole) and on a generated journal. Snippets are made from the files of the 20 shown. Why a second index and not the days': the notes' documents would change the days' ranking (BM25 counts every document) and the suggestions' counts. Measured in a release build on generated journals (`core/examples/gen_journal.rs` with notes and articles, `search_speed.rs`), a whole search (catch-up, days, notes, articles, reminders, facts): My Journal 10 to 19 ms; 10 times (3,653 days, 2,900 notes, 150 articles) 10 to 29 ms; 30 times (8,700 notes of 133 MB, 450 articles) 22 to 47 ms, 17 of them the catch-up's look at 12,700 files' stamps; the index made from nothing in 4 s at 30 times, 52 MB on disk. What it found on the way: the link index dropped gone files by a look through a list for each (71 ms of each search at 30 times, now 17); a typo's automaton was built for each field and walked through every Korean word; a snippet matched each word against the query anew. Not done: a phone build; reminders, facts and the latest articles still read their files at each search (0.2 ms today).
- **Ctrl+Shift+F opens search** (2026-10-27, the developer): Ctrl+F stays find in the open day. Rejected: Ctrl+F for this search, moving or dropping find in the day.
- **Results and the day side by side on any window width, for now** (2026-10-27, the developer): the results pane keeps a narrow fixed width and the day takes the rest, also on a window tiled to half a screen. Rejected for now: one pane at a time on a narrow window; to revisit if it reads badly.
- **Recent searches are the app's, per device** (2026-10-27, the developer): across journals, not synced.
- **The index catches up before every search, instead of being told of each change** (2026-10-27, while building SRCH-4): the indexed days' stamps are kept in memory, so a catch-up is a stat of the day files (a few ms for ten years). Rejected: reindexing from each writer (autosave, sync, the runner, apply template) with commits batched a second later, which needed a hook in each and still missed edits from another editor while the app runs (the folder isn't watched without a pod).
- **Snippets from the lines around the first match; matches only for the result opened** (2026-10-27, while building SRCH-1): a result carries its snippet and where it starts, and the matches to highlight are found when it is opened, in the editor's text as it is then (`search_locate`), so positions hold even after edits. With every match in every result (19,000 for `d` on the xl journal) 50 results took up to 112 ms; now any query takes 10–20 ms, mostly reading the 50 result files.
- **Keys in search** (2026-10-27, while building SRCH-1): ↑ and ↓ show the next result in the day while the focus stays in the box; Enter goes into it (the cursor at the first match); a click shows it, a double-click goes into it; Esc closes search and returns to the day that was open. The day list's Ctrl+L does nothing while searching. **Changed 2026-11-08** (the developer's finding: a result picked, then × to close the list, went back to today; topics' and reminders' results did the same, and search opened from a topic or list could only go back to a day): closing search (×, Esc, a phone's ←) stays on the result shown once one was shown, by a click, the arrows or Enter; with none shown, it goes back to where I was, a day, topic, reminder list or memory file (`closeSearch`, `returnTo`, `resultOpened` in `App.tsx`). The day's Search field always starts a new search, empty, letting go of one still open behind a result (the developer, 2026-11-08: it brought back the last search's words); Ctrl+Shift+F and a phone's "back to the results" go back to the open one (`openSearch(fresh)`, `searchRun`).
- **One writer thread** (2026-10-27): a first build takes 4.7 s for the large journal and 7 s for the xl one on this desktop (index 24 and 50 MB, without positions or stored text; peak memory 120 MB), against 2.5 s on all cores in the benchmark. A single thread keeps the always-open writer small; it's once per device. In the dev app (a debug build) the xl journal's first build took about a minute (2026-10-27, tried in the running app with its own config and cache folders), with the window usable throughout. During a first build a search doesn't commit (the build commits every second), and the search view says it is getting ready from the moment it opens, until a `search-ready` event.
- **Typos, and how a word's other forms weigh** (2026-10-28, while building SRCH-2): a word of 5 to 8 letters matches words one edit away, 9 or more two (a swap of neighbours is one edit: dentsit finds dentist); not shorter words, words with digits, or Korean pairs. The index finds them with the Levenshtein automata tantivy's own fuzzy query uses, and the highlighter checks the same distance. Each word a query word stands for weighs a fixed share of the word itself, whatever its own frequency: the word as typed 1, a word it starts ½, a typo ⅓ (the boost cancels each word's idf against the typed word's). So a rare typo in the text doesn't outrank the word written right. Rejected: tantivy's `FuzzyTermQuery` (a constant score, no BM25, and its words unknown to the highlighter). On the xl journal a word with typos takes about 20 ms (the dictionary walked in each of 6 segments), three such words about 65 ms; other queries stay under 5 ms.
- **Korean particles taken off the query** (2026-10-28, while building SRCH-2): 24 particles, up to two at the end of a word (회의에서는 → 회의), only when two syllables or more remain, or when the word before them is in Latin letters (tantivy로 → tantivy; otherwise 로 alone would be a one-syllable prefix that has to match).
- **How the time phrases read** (2026-10-28, while building SRCH-5): rules as regular expressions (`regex`), the first phrase in the query at its longest. A month alone (march, in march) is the last March up to this month; "last march" the last one before this month (March 2026 in October 2026), "this march" this year's; a day said without a year that is still to come is last year's. A weekday alone or with "on" is the last one up to today, "last monday" the last one before today, "this monday" the one in this week (by the journal's week start). "past week" and "last 3 days" are the days up to today; "a week ago", "2주 전" the whole week of that day. Korean phrases may carry a particle (지난주에, 3월부터); Korean month and weekday names are always dates. A month or weekday alone in the query, or the word being typed (the last, before a space), is a word, so typing "maybe" doesn't pass through May. Not read: abbreviations (jan, mon: ordinary words too), ranges (since march, from … to), the future (next week).
- **A removed chip lasts while its phrase is in the query** (2026-10-28, while building SRCH-5): removing it searches the same query with dates off; typing on keeps them off while the phrase is still there, and a new phrase is read as a time again. The search answers with the words without the time, which the opened result highlights.
- **Stems, folding and partial matches** (2026-10-28, with the developer, after comparing with what search engines commonly do): English stems from the Snowball stemmer (`rust-stemmers`, already in the build through tantivy), applied at search time: a query word stands for the indexed words with its stem (found among the words starting with the stem but its last letter), weighing ¾ of the word itself, so the index is unchanged and the stemmer can be tuned without a rebuild. Its known cost: unrelated words sharing a stem (universe, university), ranked below the exact word. Folding is in the tokenizer (NFKD without combining marks for Latin letters and digits, NFC for Korean jamo), so the index went to version 2 and rebuilds once; a first build takes about 40% longer (9.8 s for the xl journal, release build). Partial matches: when fewer than the results asked for have every word, those with at least half the words (rounded up) follow, ranked by BM25 and recency on their own; on the xl journal no query got noticeably slower. Rejected: a stop-word list (English only, and it drops words some queries need); requiring all but one word (a four-word sentence then still needs "with" or "the"). Phrase search, `-word`, `OR` and joined words went to the backlog (`use-cases.md`, "Search like a power user").
- **A search is remembered when a result of it is opened** (2026-10-28, while building SRCH-3): shown with the arrows, clicked, or gone into with Enter; not each pause in typing, which would keep half-typed words. Kept in `recent-searches.json` in the app's config folder (50, the newest first; the same words in another case or spacing take the earlier one's place). An empty box lists the ten newest (↑/↓ and Enter run one); while typing, up to three that start the same way show over the results, and Tab takes the first. Each has a × to forget it, and "Clear" beside the list's heading forgets them all, without asking (added 2026-10-28 at the developer's wish; little is lost, and the list fills again as I search).
- **Words that stand together** (2026-12-20, from the developer's search for a model's two-word name: a note's section that said it was shown by an earlier line with the first word alone, below nothing that told the two apart): a snippet starts where the query's words come closest together, the shortest run of the text's words holding every query word it has (`Query::nearest`; the first match, for one word), in days, notes and articles alike; and among the notes' sections, one with the words next to each other, in any order, comes before any with them apart, however often it says them (`Query::together`, in `more::notes`). The days' order is unchanged: the index keeps no positions, so two days that both have every word are still ranked by BM25 and recency alone, and only their snippets show the words together. Quoted phrases stay in the backlog (`use-cases.md`, "Search like a power user").
- **A note's section is found by the titles over it** (2026-12-21, from the developer's search for an index's name and a word of a note filed under it: the section with the word wasn't listed, as it doesn't say the index's name). A section had to hold every word itself, and indexes weren't read at all. Now a word a section lacks may be in its note's title or in the title of an index the note is filed under, any level up (`more::score_under`, `filed_under`; the top index's name says nothing and is left out), as long as one of the query's words is the section's own: an index's name alone lists only what says it, not every section filed there. The note itself (its title and summary) is found by its indexes the same way. Results with every word their own come first. In the app, the MCP server and the agent's own search alike (`more::notes`). Not done: search by meaning's units don't carry the indexes' titles, and the result doesn't say which index a word came from.
