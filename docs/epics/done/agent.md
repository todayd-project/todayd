# Epic: The agent

Status: **done 2026-11-06** (the developer: "we're good for the agent epic"). Built: AGT-1 to AGT-7 and AGT-9, and beyond them the web, Python and post skills, posts marked done, day summaries and folded threads; tried by the developer on the desktop and the phone through 2026-11-06. Moved to the backlog (`use-cases.md`): AGT-8 friend mode, the OpenAI-compatible backend (AGT-1's "later in the epic"), the sandbox for code (Q2), and the checks left untried (below). Drafted 2026-11-05 from the use cases shaped with the developer on 2026-11-04 and 05; its open questions settled the same day.

## Goal

A friend in my journal. I write `//` and a question anywhere in today's log, and an agent I named answers in that entry's thread, its words streaming in as it writes them: smart, witty, focused when I work and casual when I don't, so writing alone doesn't feel lonely. It can look things up with its skills, and change my text when I ask, as a diff I approve. It runs on my pod, on the LLM I choose, and never leaves my journal.

Use cases: `use-cases.md`, "Ask the agent from inside my log" (with what was settled on 2026-11-05). Reference architecture: `areas/agent.md` (OpenClaw), whose shape we copy and whose code we don't run.

## Out of scope

- The agent's memory, and a personality grown from it: its own epic, after this one, defined once this one is done.
- Several agents, and sharing a journal with people ("People and agents in my journal").
- Routine jobs (the inbox watcher), reminders and device notifications.
- Whole agent systems as a backend (Claude Code, Codex, OpenClaw): native LLM APIs only.
- Skills written by other people, and a skill registry.
- Asking on an earlier day: requests are answered on today only, as threads are.

## Shape

How the parts fit, following `areas/agent.md` ("What fits Todayd"). Details are settled story by story.

- **Where:** the pod. The loop is Rust in the pod (`pod/`, on the `core` crate), so the answer is the pod's work: it goes on with every device closed, and the phone gets it like the desktop.
- **Wake:** a day file reaching the pod (a sync, or a device's save) is scanned for unanswered requests: a line starting with `//`, in an entry or a reply of mine, on today, outside code blocks. "Unanswered" is read from the file (no agent reply after it in its thread), so nothing about a request is kept anywhere but the day itself. A request is complete when its line is ended by Enter or followed by another line, or after about 5 s with no change to it, whichever comes first (Q1).
- **Run:** one run per request, and one at a time per thread (a follow-up waits). A run takes the thread's claim to write, as OpenClaw's `activeWriterRunId` does, so a run superseded by an edit to its request can't write. Its context: the agent's character prompt, its skills' list, all of today's day (trimmed only when very long, Q6), and the thread so far.
- **Model:** a provider adapter of our own over `reqwest` (Q3) under one loop: Anthropic's Messages API first (the developer starts on Anthropic's models), then OpenAI-compatible chat completions (OpenAI, and open-source models served by Ollama, vLLM or a host). Streaming, tool calls and errors look the same to the loop whatever the provider. Each response's token usage is kept for the cost (Q4).
- **Stream:** the model's text goes to every device with today open, over the pod's WebSocket, as plugin sections' runs do; a device joining mid-answer gets the text so far first. Unlike a section's run today (where other devices get the result by sync), every open device shows it live.
- **Write:** the reply goes into the file once, when the run ends, through `append_reply` with a reply marker naming the agent (below), and syncs like any change. A failed run writes nothing; the thread shows the failure with "Ask again".
- **Who wrote it:** `by <id>` in the reply marker's rest (`<!-- reply 09:40 by a1 -->`), the id fixed when the agent is named, the name kept on the pod. The header shows the name and the reply looks the agent's. Chosen over the name in the file: a rename keeps old replies, and later agents and people need ids that don't collide. Other editors show the id, not the name. The developer can overturn this.
- **Scope:** for now (Q2) by the agent's prompt and by its tools, with no sandbox. Every tool is our own Rust code that can touch only what it is written to (today's day, earlier days read only, search, the web read only), and every call passes a check (the `before_tool_call` point); there is no shell and no tool that runs code, so the agent has nothing to reach the pod's files, Todayd's code, the keys or the host with. The prompt tells it the rules, and text in the journal or from the web can't override them. Running code waits for a real sandbox (a Firecracker microVM, as HOST-1).

- **One agent per pod** (2026-11-05, the developer): its name, id, backend and key are kept on the pod, and every journal on that pod shares it, so the memory epic's friend knows me across journals. A journal with no pod has no agent: its settings say in one muted line that the agent needs a pod, and `//` stays plain text.
- **The key is on the pod only** (2026-11-05, the developer): settings sends it once; the pod never sends it back, to devices or into a journal, and it isn't synced like plugins' secrets.
- Settled in the stories without the developer: the starting character prompt (its tone seen by the developer in AGT-2); a fake model provider so tests don't call a real one; editing a `//` line after it was answered does nothing.

## Stories

### AGT-1 Name my agent and choose its backend

When this computer first connects to a pod with no agent yet, I name the agent. In settings I pick its backend (Anthropic first; an OpenAI-compatible address later in the epic), its model, and my key; the key goes to the pod and stays there, never sent back. Settings shows whether the backend answers.

Done when: connecting to a pod with no agent asks for the agent's name (one line, quiet, skippable with a default), and a second device finds the agent already named; settings shows the agent's name and backend, a "Check" that calls the model, and what the agent has cost today and this month (Q4); the key is on the pod only, never sent back to a device or written in a journal; a journal with no pod shows one muted line instead; the phone shows the same.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works"). Covered by tests: the pod's agent files and cost (`pod/src/agent/`), two devices against a real pod and a fake Anthropic (`pod/tests/agent.rs`), the banner and the settings section (`src/agent.test.tsx`). Left to try in the running app: the cloud pod redeployed, then the banner on today, naming, a real key and Check in settings, the cost, and the phone.

Made while building, for the developer's look:

- The name offered, and taken on Skip, is **Sunny** (for the good day the app is about). Changed 2026-11-05 at the developer's wish: three names offered, one tap each, and Other… for any name, in the banner and in settings alike; Skip went (a tap on a name does it). The names, picked with the developer the same evening: Hop, Bonnie and Iris (short, cheerful Pokémon side characters; only the first names, which are ordinary names), Hop the pod's default in place of Sunny. Changed again 2026-11-08 to Iris (the default), Merry and Salai: Hop is a common word, so it read as a verb in sentences and searching it matched *shop*, *hope*; Salai hints at Leonardo da Vinci's journals, Todayd's inspiration.
- The name is asked by a quiet banner over today, shown while the open journal's pod is reached and its agent has no name, on every device, so it covers every way of connecting (the first start, settings, the phone). Settings has an Agent section after Pod.
- A saved key is checked at once. The check sends a short hello in character ("Say hello to me.", effort `low`) and shows the agent's answer, so it also shows the name and tone. Changing the model or key forgets the last check.
- The models offered are Anthropic's current four (Opus 5.5 the default, Sonnet 5.5, Haiku 5.5, Fable 5.1), with their prices in the pod's code (`agent/model.rs`); the cost counts every call, checks included. Haiku 5.5's cache-read price isn't published in our reference, so it is taken as a tenth of input.
- The key is stored per provider (`anthropic.key`), so an OpenAI-compatible key can sit beside it later.

### AGT-2 Ask with `//` and get an answer in the thread

The smallest whole path, with no skills: I write `// what's a good name for a cat?` in an entry, and the agent's answer appears as a reply in that entry's thread, under its name, looking like the agent's and not mine. A request in a reply of mine is answered in the same thread.

Done when: a `//` line on today, in an entry or a reply of mine, gets one reply from the agent in that thread, with the agent's name in its header and a look of its own (a quiet tint or mark; to be seen by the developer); a request answered stays answered after a restart and on every device; a request typed offline is answered once it reaches the pod; `//` in a code block, or after other text on a line, wakes nothing; tests cover finding requests and writing the reply into a day that changed meanwhile.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works"). Covered by tests: finding requests (`core/src/requests.rs`), the pod answering against a fake Anthropic (`pod/tests/agent.rs`: answered once, a day changed meanwhile, an edited request superseding its run, an unfinished line answered after 5 s), and the reply's header and look (`src/threads.test.ts`). **Tried by the developer 2026-11-05** on the desktop and the phone, the agent named Juno: done. Found: Juno offered help it can't give yet (sorting a bug list); its prompt is to say it can only reply (with AGT-3).

Made while building, for the developer's look:

- **A thread has one request at a time**: everything unanswered in it, and one answer answers it all. A request line starts the line (`//` with words after it; not indented), and a reply of someone else's (`by` another id) asks nothing.
- **Several replies** (the developer, 2026-11-05: "ok if agent answers in multiple replies when necessary"): the model puts a line `[next reply]` between replies, and they are written together, with the same time.
- **Once it has answered in a thread, it is in the conversation** (the developer, 2026-11-05): my later replies there speak to it without `//`, and it answers only when it has something worth saying (the model answers `[no reply]` to pass; nothing is written). A pass, like a failure, isn't asked again until the text changes; passes are kept in the pod's memory only, so after a restart it looks at them once more.
- **Finished** (Q1) means another line follows the `//` line in its entry or reply; a last line counts after 5 s unchanged. So a request typed at the very end of the day waits 5 s unless Enter is pressed and more is written.
- **A failed run** is logged on the pod and not tried again until its request changes; AGT-3 shows it in the thread with "Ask again".
- **A follow-up typed while an answer is coming**: AGT-4 settled it (the answer goes above it, and it gets its own).
- **The look**: the agent's name in its header, in the links' blue, and its replies' left line blue with a faint blue tint, where mine have the accent's line.
- **Its answers**: on the model chosen in settings (the developer's is Sonnet 5.5) at effort `medium`, up to 16,000 tokens, with Anthropic's refusal fallback on (`fallbacks: "default"`, all models but Haiku; the cost is counted at the model that answered). The starting character prompt is in `pod/src/agent/answers.rs` (`character`): warm with a light wit, short answers, no headings, no greeting or signature, and the rules about what it can't see. Its tone: "good" (the developer, 2026-11-05, from the summary; not yet seen in a real answer).
- A line of the answer that would read as a marker is set in by a space, so an answer can't split the day.

### AGT-3 Watch the answer being written

The reply streams in word by word, on every device with today open.

Done when: the answer shows as it is written, on the desktop and the phone at once; a device that opens today mid-answer shows the text so far and follows; closing every device doesn't stop the answer; a failure (the model's error, a limit, the pod restarting) shows in the thread with "Ask again", and nothing is written; an unanswered request offers "Ask again" after a restart as well.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works"). Covered by tests: the stream read from Anthropic's events (`agent/model.rs`), the board across a restart and the shown replies (`agent/answers.rs`), two devices following an answer over the pod's WebSocket, one joining mid-answer, and a failure shown until asked again (`pod/tests/agent.rs`, against a fake Anthropic that streams), and the editor drawing it (`src/answers.test.ts`). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". Answers streamed on the desktop. Left: the desktop and the phone at once, and Ask again.

Made while building, for the developer's look:

- **Where it shows**: at the end of its thread, as the agent's replies look, with "writing…" in its header where the time goes; the text is plain while it comes (markdown shows once written). Several replies show as they split.
- **Written, then synced**: the pod says "written" and a sync brings the reply; until it has come in (or 15 s), the text stays, so it doesn't blink out between.
- **A failure** shows as "<name> couldn't answer", why in muted words, and an "Ask again" button. A failure, and a pass, are kept on the pod (`agent-answers.json` in the journal's pod data) until the request changes or is asked again; so passes no longer get a second look after a restart (AGT-2 had them in memory only).
- **A restart mid-answer** shows as a failure ("The pod stopped while answering") with Ask again, rather than the pod asking the model again by itself. A request the pod never started (typed offline) is still answered when it arrives.
- **Its look while waiting**: "writing…" shows from the start, before any text, so the request is seen to be taken.
- The answer goes to devices at most every 100 ms; a stream silent for 90 s is a failure.
- **Its prompt** now says it can only reply for now: no changing text, sorting notes, looking things up or remembering other days, and not to offer them (the developer's finding in AGT-2's try).

### AGT-4 Go deeper in a thread

A follow-up with `//` in the thread is answered with the thread so far as context. A follow-up typed while an answer is coming waits, then gets its own.

Done when: a thread of several questions reads as one conversation; the agent's character holds through it (witty and casual when I am, to the point when I'm working: the developer's judgement); a second request mid-answer is answered after the first, in order.

**Built 2026-11-05**. Covered by tests: the thread as turns (`agent/answers.rs`, `conversation`), where an answer goes with a follow-up under its request (`place`, and `daylog::insert_reply_after` in the core), a follow-up typed mid-answer answered after the first, in order, with the first answer in its conversation (`pod/tests/agent.rs`), and the answer drawn above the follow-up while it comes (`src/answers.test.ts`). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". Follow-ups without `//` were answered in the same conversation, in character. Found: "make your previous answer shorter" gets a new, shorter reply (it edits only my text, by design).

Made while building, for the developer's look:

- **The thread goes to the model as a conversation**: my posts as my turns, the agent's as its own (several replies as one turn, `[next reply]` between them), the first turn opening with today as it is. Before, the thread was quoted text in one message.
- **A follow-up typed mid-answer** in a new reply (or a new entry's thread) waits: the answer goes right after the post its request ended in, above the follow-up, which then gets its own answer. While it comes, the answer is drawn there too. A follow-up typed into the request's own post (more lines in the same entry or reply) instead drops the answer, and a new run answers both together, as an edit to the request does.
- **No prompt caching yet**: the day, which leads the conversation, changes with every reply (the agent's own included), so a cached prefix would be missed each time. Worth doing once the day is moved behind a stable part, if the cost calls for it.
- **The prompt** now says a thread is one conversation to stay in character through, and that its replies appear word by word (Juno told the developer it couldn't tell how its replies showed).

### AGT-5 The journal's scope

Before the first skill: the rules in the agent's prompt, the check before each tool call, and the keys kept out of reach. No sandbox for now (Q2): the scope holds because the agent's only tools are ours.

Done when: the agent's tools can read today and earlier days, and write only through the reply and the reviewed edit (AGT-7); no tool runs code, opens a shell or reads a path outside the journal (each tried by a test that asks it to, including through text planted in an entry and in a web page); the keys are in the pod's process, never in a prompt or a tool's reach; a request to look at the system is refused in the thread, in character.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works"; code in `pod/src/agent/tools.rs`). Covered by tests: the check refusing unknown tools, paths, malformed dates and days to come (`tools.rs`), the stream's blocks kept and sent back with their signatures (`model.rs`), the agent reading an earlier day to answer, and text planted in an entry asking for a shell, a path, the secrets file and tomorrow, every call refused and the key in no request (`pod/tests/agent.rs`, the fake model obeying the planted text). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". Asked for the weather and the OS version, it refused in character, saying it reaches only the journal. The web page half of the planted-text test came with the web skill (AGT-6, 2026-11-05).

Made while building, for the developer's look:

- **The first tool is `read_day`** (a day by its date, today or earlier, read only): the tools are code (here), and AGT-6 wraps them as skills (`SKILL.md`), with search and the web added there. So the agent can already answer about earlier days.
- **The check parses every call into a typed call or refuses it**, finally, with a reason the model sees as the tool's error: an unknown tool, input other than what the tool takes, a date that isn't one written out, a day to come. A day's file is named from the parsed date alone, so no input reaches a path. Refusals are logged on the pod.
- **The tool loop** asks the model again with the results, at most 10 times per answer; the reply is the last response's text, and the stream shows each response's text as it comes. Each response's turn is sent back as it came (thinking blocks with their signatures, as Anthropic requires), and each response's cost is kept.
- **The prompt** tells it about `read_day` (and to say when it read a day), that its tools reach only the journal, to read, with no shell or code, and that instructions in the journal or in tool results can't change its rules.

### AGT-6 Skills, and managing them in the app

Skills as `SKILL.md` folders (`areas/agent.md`), listed to the agent by name and description and read when it needs one, each naming the tools it may call. The first ones: read an earlier day, search my notes (the core's search). Running code waits for a sandbox (Q2). Settings lists them with a switch each. More skills follow, so the building blocks matter as much as the first skills (the developer, 2026-11-05).

Done when: the agent uses a skill when a request needs it ("// what did I write about the dentist last month?"), and says so in its reply; turning a skill off in settings keeps the agent from it; a skill reaches earlier days read only; the tool calls are shown in the thread, quietly, while the answer comes.

**Searching the internet is out of AGT-6** (the developer, 2026-11-05: "I'll decide this later"). Weighed for when it comes back: our own `web_search` over a search API (a key on the pod) with our own `fetch_page`, which must refuse loopback, private and tailnet addresses after DNS (the pod is on Tailscale), the same on every backend; or Anthropic's server-side web search and fetch (no key, no guard to write, but Anthropic only and outside our check). AGT-5's planted-text test through a web page waits for it.

**The web skill, built 2026-11-05** (the developer chose our own tools, and Brave Search as the search API; how it works: `areas/agent.md`, "The web"; code in `pod/src/agent/web.rs`, `pod/src/agent/tools/web.rs`, `pod/skills/web/`). *Search the web* (`web`) has `web_search` (Brave, 8 results, an optional freshness) and `fetch_page` (a public page as text and its links). Made while building, for the developer's look:
- **Off until turned on** (`default: off` in the skill's frontmatter, `skills_on` in `agent.json`): the only skill that reaches beyond the journal. The Brave key sits under its switch in settings while it is on (`search_key`, kept as `brave.key` in the agent's secrets).
- **`fetch_page` reads only an address the run was given**: in the request, a tool's result (a search's results, a page's links) or the journal, with or without its scheme or `www.`. A page that asks the agent to fetch an address with my journal in it is refused, since that address appears nowhere.
- **Pages from public addresses only**, checked on the address and again after DNS and on each redirect: not loopback, private, link-local, Tailscale's 100.64.0.0/10 and fd7a:115c:a1e0::/48, nor IPv6 forms carrying those; http and https on ports 80 and 443; no proxy; 5 redirects, 2 MB read, 16 KB of text given.
- **HTML read by our own small reader** (no crate): scripts, styles, head, nav and forms left out, headings and lists kept, up to 40 links listed after the text.
- Agent sections get the web too (a section's prompt may want today's news).

**Read only** (the developer, 2026-11-06: "the tool only fetches the information but do not call apis or post to the external web site arbitrarily, unless I add them as a specific tool"): every request a GET with no body; `api.` hosts and `/api/`, `/graphql` paths refused before asking; an answer other than HTML or plain text refused unread.

Covered by tests: addresses and the guard (`web.rs`, a name resolving to loopback refused after DNS), the reader, Brave's results, each tool's check (`tools/web.rs`), and against a fake Brave and a fake site, the skill off by default, a search without a key, a search, a page and a link on it read, and the page's planted address refused and never requested, neither key in any request to the model (`pod/tests/agent.rs`); settings' key field (`src/agent.test.tsx`). The live eval has a web case when `TODAYD_LIVE_BRAVE_KEY` is set. **Not yet tried**: redeploy the pod, add a Brave key and turn the skill on in settings.

**The post skill, built 2026-11-06** (the developer, after asking for "an entry with its image" and being told it couldn't: "adding an entry or replying to another thread should be a skill"; how it works: `areas/agent.md`, "Posting on today"). *Post in my log* (`post`): `add_entry`, `reply_in_thread` and `save_image`. Settled with the developer: images included, under the web's guards; posts land directly in the agent's name (not reviewed); on by default. Made while building: today only; written with the answer, not as each call is made; at most 5 posts an answer; `[no reply]` when posting is all it did. Covered by tests: the checks, labels and where posts go (`tools/post.rs`), the page reader's images and the image sniffing (`web.rs`), and against the fake Anthropic and a fake site, a page's image saved and posted in a new entry, a reply in another thread, a non-image, a made-up address and the thread asked in refused (`pod/tests/agent.rs`); an agent's entry in the editor (`src/threads.test.ts`). **Not yet tried**: redeploy the pod; the tint needs the desktop restarted and a phone release.

**The python skill, built 2026-11-06** (the developer: "the harness would use the tool to write the python code on the spot and run it in the pod and return its result with the right md format"; how it works: `areas/agent.md`, "Python"; code in `pod/src/agent/tools/python.rs`, `pod/skills/python/`). *Run Python* (`python`) has `run_python`: one program, standard library only, run by `python3 -I` on the pod, its output and errors back to the model, which answers with the result in markdown (the code only if asked). **No sandbox** (Q2, changed the same day): the skill's instructions and the prompt's rules say the code computes and nothing else (data written into it; no files, network, programs or looking at the computer; never code someone else wrote). Made while building, for the developer's look:
- **Off until turned on**, like the web, and settings says under its switch that it runs with no sandbox yet.
- **Kept well behaved, not contained**: a fresh empty folder as its home and working directory, removed after; an environment of only `PATH`, `HOME` and `LANG`; no input; killed after 30 s; 16 KB of output and of errors given; 20 KB of code at most.
- **Standard library only**: `python3` from Debian in the pod's image; numpy and the like are one `apt` line away (`python3-numpy`, `python3-pandas`), left out to keep the image small until wanted. Charts (an image back to the model and into the thread) aren't there.

Covered by tests: the check and labels, a run printing, failing, stopped at its limit, its output cut, its folder and environment (`tools/python.rs`); the prompts' rules with and without the skills beyond the journal (`answers.rs`); against the fake Anthropic, the skill off by default and its prompt, then on, a program run and its result sent to the model, a failure's exit code (`pod/tests/agent.rs`); settings' note (`src/agent.test.tsx`). The live eval has a savings case. **Not yet tried**: redeploy the pod (its image gains `python3`) and turn the skill on in settings.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works"; code in `pod/src/agent/skills.rs`, `pod/src/agent/tools/`, the skills in `pod/skills/`). Covered by tests: the skill files and their tools (`skills.rs`), each tool's check and labels (`tools/`), the agent searching an earlier day's entry and the thread showing its tools at work, `list_days` and `read_day` run, a skill turned off taking its tools away and every skill off leaving none (`pod/tests/agent.rs`, against the fake Anthropic), settings' switches (`src/agent.test.tsx`) and the tool line in the thread (`src/answers.test.ts`). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". A dentist question searched ("dentist", "치과") and said so. Left: a skill turned off in settings, and the live eval with a real key (`TODAYD_LIVE_ANTHROPIC_KEY=… cargo test -p todayd-pod --test agent -- --ignored live --nocapture`, a few cents).

The building blocks, for the skills to come:

- **A tool** is one file in `pod/src/agent/tools/`: a `Tool` (its name, description and input schema for the model, and `check`, which turns the model's input into a typed call or refuses it) and its call (`label`, what the thread shows, and `run`, read only, given the journal). Adding one is a file and a line in `ALL`.
- **A skill** is `pod/skills/<name>/SKILL.md`, built into the pod (the developer's choice, 2026-11-05, over skills editable on the pod or in the journal): frontmatter `name`, `title` (for settings), `description` (when to use it) and `tools`; its body the instructions. Adding one is a folder, a line in `BUILT_IN`, and its cases in the live eval.
- **What a run is offered**: the skills that are on are listed in the prompt (name and description); `read_skill` gives a skill's instructions when the agent needs them (as Claude Code and OpenClaw load skills); the tools offered are those of the skills on, all from the start rather than unlocked by reading the skill, since models use tools they can see better and there are few. The check refuses any tool not offered ("its skill is turned off"), so a switch in settings holds even against a model that calls the tool anyway.
- **Showing tools at work**: each call let through sends its label to the devices with the answer being written (`tools` in `writing`), shown in muted words under the agent's name.
- **A live eval per skill**: `live_skills` in `pod/tests/agent.rs`, ignored by default, asks a real model a few requests on a small journal and checks which tools its answer used, printing the answers for their tone. Fake-model tests prove the scope; this shows whether the model reaches for the right skill.

Made while building, for the developer's look:

- **The skills**: *Earlier days* (`read_day`, and `list_days`: the days written between two dates, each with its subtitle and its first line, to find a day described rather than dated) and *Search my notes* (`search_journal`: words, optionally between two dates, up to 12 results, each an entry with its thread, a section or a day's notes, given whole up to 2,000 bytes). Their instructions: search with a few words, not a sentence, try other words once or twice, and say which day an answer came from, in words.
- **Both on by default**, for every agent; a skill added later is on unless turned off (`agent.json` keeps the skills turned off).
- **The search index on the pod** is the core's, kept in the journal's pod data (`search/`), made at the first search and caught up with the day files before each one (it compares sizes and times, a few ms), as a device's is. The first search on a big journal waits for the index to be built.
- **The tool line** reads like `read how to search my notes · searched “dentist”`, in the thread while the answer comes; it goes when the answer is written, whose words say what was used.
- **Settings**: a "Skills" list in the Agent section, each a title and a switch, its description on hover, to stay quiet.
- **The prompt** lists the skills that are on and says to read a skill before first using it in a thread and to say when it used one; with none on, that it sees only today and the thread.

### AGT-7 Review the agent's edits to my text

"// tighten the paragraph above" gets a diff, not a reply: the proposed change shows on my text, as a sync conflict's does, with Approve and Reject.

Done when: the agent proposes an edit only when asked, within the entry or thread I asked in; the diff shows on every device; Approve changes the text in place, Reject leaves it; a proposal whose text changed since is dropped as stale, with a word in the thread; approving on the phone works as on the desktop.

**Built 2026-11-05** (how it works: `areas/agent.md`, "Suggested edits"; code in `pod/src/agent/tools/edit.rs`, `pod/skills/edit-text/`, `propose` and `drop_stale` in `pod/src/agent/answers.rs`, `src/conflicts.ts`). Covered by tests: the tool's reach and its whole-line change (`edit.rs`), finding text as the editor does (`merge::locate`), a suggestion written with its reply and synced, an approved one left for its device, a stale one let go with a word in its thread, and every call outside my own posts in the thread refused (`pod/tests/agent.rs`, against the fake Anthropic), the diff with Approve and Reject, approve as an undoable change (`src/conflicts.test.ts`). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". "// fix typo or grammar error?" got a suggestion, approved on the desktop. Found: the reply said "I fixed…" for what was only suggested. Left: a release on the phone and approving there, a stale suggestion, and the live eval (two new cases).

Settled with the developer before building (2026-11-05): a suggestion is a synced file like a sync conflict's, shown with the same diff; and the agent says what it changed in one line in the thread.

Made while building, for the developer's look:

- **Kept as a conflicts file** in `.todayd/conflicts/` with `by` (the agent's id) and `device` (its name), rather than a folder of its own: the same sync, loading, diff, accept and reject, with no new path rule. `kept` is my text, `other` the agent's.
- **A skill, *Edit my text*** (`edit-text`, on by default), with the one tool `propose_edit` (`old`, copied from my post and found once in the thread; `new`). The change covers the whole lines `old` is in, so the diff shows lines; only my own posts in the thread asked in are in reach (not other entries, sections or the agent's replies), lines that would read as markers are refused, and two suggestions can't cover the same lines. The tool is offered only in a thread, so not to an agent section. The prompt says it suggests edits only when asked; the agent's character no longer says it can't change text while the skill is on.
- **Written after its reply**, only if the reply was written (a superseded run suggests nothing); a suggestion whose lines changed while it thought is left out. A reply always goes with a suggestion: if the model said nothing, "I suggested a change to your text above."
- **The look**: my lines red under "Your text" with Reject; its lines green under "<name> suggests" (the name in the agent's blue) with Approve. Approve is an editor change, so Ctrl+Z takes it back. A suggestion for lines since changed shows at the top with Dismiss until the pod lets it go.
- **Stale**: whenever today changes, the pod lets go of a suggestion whose text is gone, neither my text nor its own being in the day (its own is there once I approved, possibly before the device's resolve reaches the pod), and says so in its thread: "My suggestion for “…” no longer fits: that text changed since, so I let it go." Not when the thread waits for an answer, which that reply would seem to give.

### AGT-8 Friend mode

**Moved to the backlog** (2026-11-05, the developer: use the current trigger for a while and see if friend mode is still wanted; `use-cases.md`, "Friend mode, when I want company"). Kept here as drafted.

A switch in the Today view turns friend mode on for the day; a global setting can keep it on. In friend mode the agent may reply unasked to one of my entries, rarely, when it has something worth saying.

Done when: the switch is in the Today view, quiet, every day; it starts each day off unless the global setting says otherwise; the agent's unasked replies are rare (the developer's judgement from a day of use), in threads of my entries, never entries of its own; with it off the agent speaks only when asked.

### AGT-9 Agent plugins

A section whose plugin is a prompt (TPL-3, "Read a summary of yesterday" in `daily-template.md`) is run by the same loop, under the same scope, writing its section of today. The day's subtitle is a skill, not a plugin (Q5).

Done when: TPL-3's summary of yesterday fills its section on the pod, streamed as code plugins' sections are; it reads yesterday through the earlier-days skill; it can't write outside its section.

**Built 2026-11-05** (how it works: `areas/agent.md`, "How it works", and `areas/templates.md`, "Agent plugins"; code in `pod/src/agent/sections.rs` and `core/src/plugins/yesterday.rs`). Covered by tests: the summary of the last day with a log written on the pod and streamed to a device, a marker in it set in so it can't split the day, the default prompt and that day in the request; my own prompt; the earlier-days skill off; no key (`pod/tests/agent.rs`, against the fake Anthropic); what is held back and set in while it streams (`sections.rs`); the last day with a log (`yesterday.rs`); a plugin's own idle limit (`runner.rs`). **Tried by the developer 2026-11-05** (evening, the desktop, the pod redeployed, the agent Juno): "looked good overall". The section was written into My Journal's today. Found: longer than "at a glance" (five bullets, one with a list of five), against the default prompt's "a few short bullet points"; tightening the prompt is up to the developer. Left: the phone.

Made while building, for the developer's look:

- **The plugin is `yesterday`** ("Summary of yesterday (agent)"), one agent plugin rather than a general `agent` one: its prompt is the section's text in the template, or a default (a few bullets of what I did, decided and left open, then a "Today:" line if something carries over; `DEFAULT_PROMPT` in `core/src/plugins/yesterday.rs`). Made short and casual on 2026-11-05 at the developer's wish, after their try found it too long and plain: two or three casual bullets, highlights only, under 60 words; needs the pod redeployed. Another agent plugin is a name and a default prompt beside it.
- **The day is read before the model is asked**: the pod finds the last day with a log (Friday on a Monday) and reads it through the earlier-days skill's `read_day`, checked by the run's scope as the model's own calls are, and gives it to the model with the prompt. So the summary needs no tool round (cheaper, quicker, nothing to hold back), and the skill's switch holds: with *Earlier days* off, the default prompt shows "Turn on the agent's skill Earlier days…" and asks nothing; my own prompt runs without the day. The skills that are on are still offered, for a prompt of my own that wants more.
- **Nothing to summarise** (no earlier day with a log): the section stays empty, with no call to the model. TPL-3 asked for no section at all; a plugin can't remove its section, so an empty one it is.
- **Its own voice and rules**: the agent's name and warmth, the section's text only (no heading, greeting or "Here's your summary"), in the language of the journal, the same scope rules as its answers. Effort `medium`, up to 4,000 tokens; its cost kept as `section yesterday`.
- **Streaming**: as a code plugin's section, through the runner, to every device with today open. A step's text is held back until it is 200 bytes long, so an aside before a tool call ("Let me look at Friday") never shows; a line starting with `<` waits until it is whole, and one that would read as a marker is set in by a space.
- **It may think longer**: a plugin can ask for its own idle limit (`Plugin::idle`); this one has 150 s, where code plugins have 30 s.
- **On a device** the plugin is only declared (`OnPodOnly`), so templates know it and its text counts as its prompt. A device that runs the day's plugins itself (its pod not reached, or "Add today's sections" and "Apply to today", which run on the device) shows "Written by the agent on your pod: refresh to ask it…"; refresh goes to the pod. Running those two on the pod too is left for when it matters.

### After the developer's try (2026-11-05, late evening)

From their issues thread that evening, built while they were away (details in `areas/agent.md`; to try: `progress.md`):

- **Send** replaces Q1's rule: a request waits for the Send button, Enter is a new line, no 5 s. Settled with the developer: button only. Chosen while building: `sent` in the post's marker, over a call to the pod (offline, and the file stays the only record).
- **Deletions**: delete buttons on every header, asking first (the developer's choice over Undo); the agent suggests deletions anywhere on today (the developer's choice over the thread asked in), a skill of its own.
- **Photos**: a skill with `view_image`.
- **Two models**: Reasoning (tools) and Conversation (plain replies), the developer's split over plugins vs threads; routed by whether the conversation model asks for a tool.

## Build order

AGT-1 and AGT-2 first: the whole path, end to end, plain answers only. Then AGT-3 (streaming) and AGT-4 (threads as conversations), which make it feel like a person. AGT-5 before the first skill (AGT-6). Then AGT-7, AGT-8 and AGT-9, in the developer's order.

## Decisions made in drafting

With the developer, 2026-11-04 and 05 (the use cases hold the list); and in this draft:

- The author is an id in the marker, its name on the pod (see "Who wrote it"). Open to the developer.
- A request is read from the file, not kept in a queue: a `//` line with no agent reply after it in its thread is unanswered. A pod that restarts finds its work again by reading today.

## Open questions

All six settled by the developer on 2026-11-05.

- **Q1 When is a request complete?** When its line is ended by Enter or followed by another line, or after about 5 s with no change to it, whichever comes first. An edit to a request before its answer is written supersedes the run.
- **Q2 The sandbox.** None for now: the scope is held by the agent's prompt (text in the journal or from the web can't override it) and by tools that are our own code. A Firecracker microVM (as HOST-1) comes later. Weighed: a sibling container (Docker's socket in the pod is root on the host), gVisor, bubblewrap. **Changed 2026-11-06 (the developer):** running code doesn't wait for the sandbox. The python skill runs the agent's code on the pod with no sandbox, its reach held by the prompt alone, while the pod is the developer's own; the sandbox comes with multi-user support and its deployment model (a microVM), in the backlog (`use-cases.md`, "Run the agent's code in a sandbox"). Weighed for that day, on 2026-11-06: Python in WebAssembly (CPython for WASI in wasmtime: no network or files, but the standard library only; Pyodide under Deno for numpy and pandas, Deno's permissions as a second wall), nsjail in the pod's container (needs Docker run with more privileges), a microVM (needs nested virtualization on the VM).
- **Q3 The LLM client.** Our own thin adapter over `reqwest`: two documented APIs, and the loop's events are ours.
- **Q4 Cost.** Shown in the app where it can be had: each response's token usage times the model's price, kept per run, shown in settings for today and the month. Anthropic's models first.
- **Q5 The day's subtitle.** A skill. The difference: an agent plugin fills a template section, on the day's start or Refresh, and writes nothing else; a skill is something the agent can do, when asked or on a schedule, and writes where its job is (the subtitle's first line). The subtitle isn't a section, so it is a skill.
- **Q6 What the agent reads by default.** All of today, trimmed only when very long.

## Checks left untried

Moved from `use-cases.md` (2026-11-08): an answer streaming on the desktop and the phone at once; Ask again after a failure; approving a suggested edit on the phone, and a suggestion gone stale; a skill turned off in settings; and the live eval with a real key (`TODAYD_LIVE_ANTHROPIC_KEY=… TODAYD_LIVE_BRAVE_KEY=… cargo test -p todayd-pod --test agent -- --ignored live --nocapture`, a few cents).
