# Epic: Find it in other words

Status: **done 2026-11-07**. Drafted and settled with the developer 2026-11-06; every build step built 2026-11-06/07, deployed to the cloud pod and tried on the phone by `adb`; the agent's search tried by the developer. Left to try in the running app: the look of "related" and the wait on the desktop (`progress.md`). The model runs on the pod (EmbeddingGemma-300m, swappable by a profile), no benchmark of our own. Use case: `use-cases.md`, Search, "Find by meaning, not just words". Builds on word search (`done/search.md`) and the engine brainstormed 2026-10-26 (`decisions.md`, "Search runs on each device").

## Goal

I search the way I remember, not the way I wrote. "that article about database indexing" finds the entry where I pasted a B-tree post. "호숫가 집" finds "drove up to the lake house". An entry that shares no word with my search still shows up, marked as related. The agent finds things the same way when I ask it about my past. Word search stays as it is: instant, offline, and exact when I know the words.

## Out of scope

- "Ask my notes a question" (an answer written from my notes, with a reranker). That is the next step; this epic gives it its retrieval.
- Searching what I collected: link titles and page text, what is in images (`use-cases.md`, "Search what I collected").
- An embedding model on the devices, for search by meaning offline or for a journal with no pod. Offline, search is words only.
- Notes (they don't exist yet).
- Narrowing by kind of entry.

## Design

The engine as brainstormed, made concrete:

- **The pod embeds, with a model of its own; devices search.** The pod computes a vector for every entry and section of each journal, with an embedding model running next to it on the VM (Q1, Q2). No text leaves the pod for it. Devices download the vectors into their cache folder, next to their word index. Searching on a device works like this: the device asks the pod to embed the query, then compares the query's vector against its own copy of the vectors (a dot product per entry, a few ms even for ten years) and merges that list with its word results. The agent's `search_journal` does the same on the pod, against the pod's own vectors.
- **What is embedded** (2026-11-06, the developer): my own writing only. Each entry I wrote, with my replies in its thread, and each section I write in. Plugin sections (calendar, market) and the agent's replies are left out, so a long answer or a list of events can't make an entry look related to anything; word search still finds them. A long entry (a transcript, a pasted article) is cut into overlapping chunks that fit the model's context (2,048 tokens for EmbeddingGemma), and its best chunk counts as its score. Each vector is keyed by its text's hash and the model's name, so an unchanged entry is never embedded twice, and a new model means embedding everything again, in the background.
- **Vectors are a cache**, like the word index. They live in the pod's data folder and the devices' cache folders, never in the journal or its storage. Anything missing or stale is rebuilt; nothing in the journal is touched.
- **Kept up to date**: the pod embeds a day again when it syncs a change to it (a short delay after the last change, so typing doesn't embed on every keystroke). A device fetches the vectors that changed since its last fetch when search opens, and while it is open. An entry the pod hasn't embedded yet, such as text written offline, is still found by its words.
- **Mixing**: the word results and the meaning results are merged by rank, with Reciprocal Rank Fusion, and recency weighs on both. A date phrase ("last march") limits both lists. A meaning result has to pass a minimum similarity, so a query that is close to nothing shows nothing, rather than the nearest noise. The cutoff is set by the check in build step 1, per model (see Swapping the model).
- **As I type** (Q3): the word results come at once, as now. The query is embedded only once a word is complete (a space, or a pause), never for a half-typed word. Then the list waits up to about 300 ms for the meaning results and shows one merged list. If they come later, they are merged in only while the selection hasn't moved. The query goes device → pod → model, so the 300 ms is checked in build step 1; repeated queries are cached on the pod.
- **A result found only by meaning** has nothing to highlight. It shows a muted "related" label, and opening it scrolls to the entry without highlighting anything.
- **The model runs as its own container** beside the pod in the Compose file: llama.cpp's `llama-server` in embedding mode, with the model's GGUF file, reached only by the pod over the VM's internal network, with its own memory limit so it can't starve sync or the agent. The pod calls it through the OpenAI-style `/v1/embeddings` endpoint. The first pass over a journal runs at low priority, a few entries at a time.
- **No pod, pod not reachable, or vectors not ready**: words only, and the search box says nothing about it. It doesn't fail, and it doesn't show a warning in normal use.

## Swapping the model

The developer's wish (2026-11-06): EmbeddingGemma-300m for now, and another model must be a change of settings, not of code.

- **One interface in the pod**, `Embedder`: embed documents, embed a query, and say which model it is. Its first backend speaks the OpenAI-style `/v1/embeddings` endpoint, which `llama-server` serves and most hosted APIs accept, so a hosted model later is the same backend with another address and a key.
- **A model profile, not code, holds what differs between models**: its id (`embeddinggemma-300m@1`), the GGUF file, the text put before a query and before a document (EmbeddingGemma: `task: search result | query: ` and `title: none | text: `; bge-m3: none; Harrier: an `Instruct: … Query: ` line), its context length (for chunking), its dimensions and the ones kept, and its similarity cutoff. Profiles for EmbeddingGemma-300m, bge-m3 and harrier-oss-v1-0.6b are written from the start, so the other two are known to fit; only EmbeddingGemma is shipped and used.
- **Every vector carries the model's id**, in the pod's store and in what devices download, and a query is answered with the id of the model that embedded it. Vectors of different models are never compared: a device holding another model's vectors, or asking with another model's query, uses words only until it has caught up.
- **Changing the model doesn't break search.** The pod builds the new model's vectors in a folder of their own, and deletes the old ones only once the new set is complete. Until then search by meaning covers the days done so far, and word search everything. It can't keep answering from the old vectors (as first written here): a query has to be embedded by the same model, and only the new one runs (2026-11-06, while building step 2). Devices see the new id and fetch the new set.

## Stories

One story per user journey. Status values: done, partly done, to do.

### SEM-1 Find it in other words

Status: built 2026-11-06 (build steps 4 and 5); the developer's look in the running app and the check on My Journal's queries are left.

The journey: I search for what something was about, in words I didn't use when I wrote it, and the entry is there, mixed in with the entries that have my words. One that has none of my words says "related". I open it and land on it, as with any result.

Done when:

- Hybrid results on the desktop: word and meaning results merged by rank, with recency and date phrases applying to both.
- Meaning-only results carry "related" and open scrolled to the entry, with no highlight.
- A query close to nothing shows no meaning results (below the cutoff).
- No pod, or the pod not reachable: word search exactly as now, with no error.
- Checked on build step 1's queries from My Journal, each finding its entry in the top 5.

### SEM-2 Across Korean and English

Status: built with SEM-1; build step 1's cross-language queries all found their entry with the real model (2026-11-06). Left: the same in the running app.

The journey: I search in Korean and find what I wrote in English, and the other way round, including entries that mix the two.

Done when: build step 1's cross-language queries (Korean → English, English → Korean, mixed) find their entries in the top 5 with EmbeddingGemma-300m. If it is weak here, bge-m3 is the next profile to try (Notes).

### SEM-3 The agent finds by meaning

Status: built 2026-11-06 (`pod/src/agent/tools/search.rs`, the search-notes skill, `meaning::mix` in the core); covered by `pod/tests/meaning.rs` with a fake model. Not yet tried with the real model: needs the pod redeployed.

The journey: I ask the agent about something in my past in my own words ("when did I last go to the lake house?"), and it finds the days where I wrote about it in other words.

Done when: `search_journal` on the pod returns hybrid results, labelled the same way. Its skill's instructions say it can search by what something was about. Covered by a test against the fake model with a vector index made from test entries.

### SEM-4 Always ready, without thinking about it

Status: built (2026-11-06): the pod side (build step 2) and the devices' copy (step 4). Left: the phone, with step 6.

The journey: search by meaning works on every device I use, finds what I wrote a minute ago on another device, and I never wait for it or think about vectors.

Done when:

- The pod embeds a journal's existing entries in the background the first time (and after a model change), without slowing the agent or sync noticeably, and keeps up with new and changed entries.
- Devices fetch only what changed. A device that has been away for weeks catches up on its next search.
- The phone has the same search as the desktop.
- Deleting a device's vectors, or the pod's, only means rebuilding them.
- Changing the pod's model profile re-embeds in the background while search keeps working with the old vectors (Swapping the model); tested with two fake models.

## Build order

1. A small check by hand on My Journal, not a benchmark (the developer, 2026-11-06): `llama-server` with EmbeddingGemma-300m on this laptop, held to 2 cores like the VM; a dozen queries in other words and across Korean and English; the time per query and per entry; the similarity cutoff.
2. The `llama-server` container in the pod's Compose file and deploy; the pod's `Embedder`, model profiles and vector store, with the background first pass and the catch-up after syncs (SEM-4, pod side). **Built 2026-11-06** (`core/src/search/meaning.rs`, `pod/src/meaning.rs`, `pod/embed/`, the Compose files; tests in both, `pod/tests/meaning.rs` with a fake model and a fake `/v1/embeddings`). Tried here: the pod binary with `llama-server` on 2 cores embedded a copy of My Journal's 22 days (172 KB of vectors) and a new entry about 20 s after it was written. Not tried: the images and the deploy, which need `sudo` for Docker.
3. The agent's `search_journal` hybrid (SEM-3): the first thing to use it, all on the pod. **Built 2026-11-06**: the query embedded on the pod, results by meaning limited to the dates asked and weighted by recency as word search's are, mixed by RRF (`meaning::mix`, for the devices too); one found only by meaning is told to the model as related. The model down or the vectors not ready: words only, logged on the pod.
4. The pod's API: embed a query, fetch the vectors that changed. The device's vector cache. The merge in the core (SEM-4, device side). **Built 2026-11-06**: `GET vectors` (the model, complete or not, each day's file by tag), `GET vectors/{date}`, `POST vectors/query` under a journal (`sync/api.rs`); the device's copy in its cache folder (`vectors/<journal key>/<model>/`), brought up to date in the background when the journal opens and at a search by meaning, at most every 30 s (`meaning::mirror`, `src-tauri/src/search.rs`); the command `search_meaning`, which mixes in meaning when it can and says whether it did, while `search` stays words only for the first results as I type. Tested in `pod/tests/meaning.rs` against a real pod over HTTP. Needs the pod redeployed.
5. The search view: meaning results joining, "related" (SEM-1, SEM-2). **Built 2026-11-06** (`src/Search.tsx`, tests in `src/search.test.tsx`): each search asks words and meaning at once; the words alone show after `MEANING_WAIT_MS` (300 ms) if meaning hasn't come, and a late mixed list replaces them only while no result has been picked; after the pod fails to embed a query (offline, the pod down), 30 s of words alone without asking it, kept on the Rust side (`MEANING_OFF`): first kept in the view, where vectors still being copied after a start also counted as a failure and stopped search by meaning for 30 s (seen on the phone, 2026-11-07). A result found by meaning only has a muted, italic "related" on its row; in a mixed list the "some of the words" headings are left out, since the order is no longer words first. Not yet seen in the running app.
6. The phone release, tried on the phone (in this epic, the developer, 2026-11-06). **Done 2026-11-07**: the release installed by `scripts/android-release.sh` and tried by `adb` in My Journal's search: "noisy neighbours" found "the upstairs flat is drilling again" as related; "how to keep basil alive" found the Korean entry of Oct 18 first. Found and fixed there: a word result with only "the" in common ranked first and related results highlighted "the" (now: partial word results after those by meaning, no highlights in related), and the 30 s pause above (fixed and seen working right after the app started, the same night). Seen then too: "Noisy neighbours" (capitalised by the keyboard) brought five related results, the loose ones a busy day at work and a thread with the agent, where "noisy neighbours" brought two: the cutoff (0.28) may be loose for short queries, for the developer to judge.

## Build step 1: the check on My Journal (2026-11-06)

`llama-server` (llama.cpp b12143, the prebuilt release) with `ggml-org/embeddinggemma-300M-GGUF` (Q8_0, 334 MB), held to 2 cores (`taskset -c 0,1`, `-t 2`) on this laptop. My Journal's 154 units of my own writing (the rules in Design: no plugin sections, no agent replies). 14 searches in words the entries don't use, 7 of them across Korean and English, plus 2 nonsense searches; the prefixes `task: search result | query: ` and `title: none | text: `.

- **Quality**: at 768 dimensions every search found its entry in the top 5, 13 of them first: "how to keep basil alive on a balcony" found the Korean entry of 10-18, "빵 굽기" the sourdough that came out flat, "a shop that looks like a house" "집인가 가게인가", "윗집 소음" "the upstairs flat is drilling again". At 512 one fell to fifth, at 256 one was lost and the gap between matches and noise narrowed.
- **Speed**: a query 21–27 ms; an entry about 80 ms (these are short), so 12 s for the journal.
- **Scores**: right matches 0.29–0.54, the best of a nonsense search 0.25 or less; the cutoff is in Decisions.
- The script is not kept; it parsed day files with regexes. The pod will use the core's own parser.

## Open questions

None open.

## Decisions

- **The model runs on the pod** (Q1, 2026-11-06, the developer; first chosen as a hosted API the same day, then reversed). No third party sees the journal, nothing is billed per call, and the VM has the room (3.3 GB free of 4, 2 cores; the model takes about 0.3–0.6 GB). Its cost: search by meaning only for journals on a pod, a bigger deploy, and a first pass that is slow on 2 shared cores (seconds for My Journal, hours for a ten-year one, once). Rejected: a hosted API (Voyage `voyage-4`, Gemini, OpenAI; Anthropic has none): better models, but every entry goes to a new company. It stays possible as another backend (Swapping the model).
- **`llama-server` in its own container** (2026-11-06). Rejected: llama.cpp inside the pod's binary (a C++ toolchain in our build, and the model sharing the pod's memory); ONNX Runtime in Rust (not every candidate is published as ONNX, and each needs its own pooling code).
- **EmbeddingGemma-300m, for now** (Q2, 2026-11-06, the developer), from published benchmarks rather than one of our own. On Korean retrieval (Korea University's KURE table: nine MTEB(kor, v2) tasks, average nDCG@10) it scores 0.725, against bge-m3 0.751 and Qwen3-Embedding-0.6B 0.714; on multilingual MTEB v2 about 61, against harrier-oss-v1-0.6b 69.0 (Microsoft's figure; no Korean score at that size) and bge-m3 59.6. It is the smallest of them (308M parameters, 768 dimensions that can be cut to 512, 256 or 128), so the fastest on the VM. Its costs: a 2,048-token context, so long entries are chunked, and the Gemma licence rather than Apache or MIT (fine for this use). Rejected: `voyage-4-nano` (no published scores; 58.9 on multilingual MTEB by Jina's count), Qwen3-Embedding-0.6B (below EmbeddingGemma on Korean at twice the size). No benchmark covers a Korean query finding an English entry; build step 1 checks that.
- **Wait briefly, then merge** (Q3, 2026-11-06, the developer). Once a word is complete, the list waits up to ~300 ms for the meaning results and shows one list merged by RRF. Late results re-sort it only while the selection hasn't moved. Rejected: re-sorting whenever they arrive (the list moves under the arrow keys), and a separate "Related" group (stable, but meaning then can't raise an entry that also has the words).
  - **Changed 2026-11-21** (`epics/private-pod-memory.md`, PM-18): the app waits 20 s for the pod to embed a query, not 2, and a wait that runs out no longer turns meaning off for 30 s: on a private pod a query waits behind the pod's own embedding of a journal (up to 18 s a piece), so most searches then went by words alone. With answers that late, re-sorting moved rows I was reading or scrolling (a scroll or an unfolded group wasn't a pick), so a late answer now adds only what isn't shown, at the end, under "Related" when the list has groups: the separate group rejected above, for late answers only. Within 300 ms the list is still merged by rank.

- **Made by Claude, unless the developer objects** (2026-11-06, agreed): the model in an image of its own, built once, so a pod deploy doesn't copy it again; the model's container limited to about 1 GB, the first pass at low priority; `search_journal` hybrid by itself, no separate tool for meaning; words and meaning weighing the same in the merge until use says otherwise. Vectors were to be cut to 256 dimensions; build step 1 showed that loses quality, so they keep all 768, in 8 bits on the devices (about 60 MB for a ten-year journal on the phone).
- **"Related" at a similarity of 0.28 or more** (2026-11-06, the developer, from build step 1's table): every search kept its entry and the nonsense searches showed nothing; 0.22 let "kimchi stew recipe" find something, 0.35 lost three Korean searches. To look at again as the journal grows.
- **Tightened to 0.30, and at most 3 related results in the search view** (2026-11-07, the developer: "lets tighten", after short queries on the phone brought five loose ones). Rechecked at 768 dimensions with the app's rules (no agent posts) and the phone's short queries: 0.30 kept every right answer that 0.28 did and showed 16 other results instead of 24; 0.32 lost 날씨와 산책, 0.34 빵 굽기 too. The one search lost at every cutoff, 화분 물주기, matched only through the agent's reminder, no longer embedded. The agent's search gets up to 5 related results, since it reads and judges them (`meaning::mix`'s `related`).
- **Left to the developer**: the look of meaning results and the wait, in the running app.

## Notes

- The case that started this (2026-11-06, 16:12 thread in My Journal: "when did i last go to the lake house?") isn't a test case for this epic. The visit isn't written in any day file, only in the calendar on days with no file, so search by meaning wouldn't find it either. Finding calendar events is the calendar skill's job (it found the visit).
- Next models to try, if EmbeddingGemma falls short (2026-11-06, from the same tables): bge-m3 (best small model on Korean, MIT, 8k context) and harrier-oss-v1-0.6b (best small model on multilingual MTEB, MIT, 32k context, Korean not measured). Korean-only models (KURE-v3, 0.803) lead the Korean table but aren't known for Korean ↔ English.
