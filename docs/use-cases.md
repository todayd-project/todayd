# Use cases

What Todayd should let me do, as a backlog. Each entry is one thing I want to be able to do, in plain words; how it is built belongs in `architecture.md` and `docs/areas/`, and its history in the epics and git. Move entries between sections as they are built, keep a done one to a line or two, and add new ones at the end of the matching "Backlog" group.

## Terms

- **Entry**: one piece of free-form text added to a day's log. On the desktop I just keep typing as in any text editor: a new entry starts each time I come back to the log, or with Ctrl+Enter; elsewhere it ends with the submit button in an app, or the share button when sharing from another app. An entry has no headings of its own. Headers and metadata about an entry (its times, where it came from, a reminder), whether added by me or by the agent, sit inside a dedicated tag so the apps can show them differently from the text itself.
- **Day log**: the markdown file for one day. Today and past days use the same format; a past day is only one or two clicks away from today.
- **Template**: the layout of the top of a day: which sections, in what order, with what names. It holds no logic.
- **Section**: one slot in the template, and its content in a day's file. It names a tool, a skill or nothing; one that names nothing is a heading I write under.
- **Tool**: code the app runs: everything that reads or changes the journal or reaches outside it. The agent calls tools; a template names one to fill a section (the calendar, the markets, the weekly todo).
- **Skill**: a markdown file that tells the agent how to use tools for one use case (a research, a task of several steps, the summary of yesterday). A template can name one too.
- **Agent output** comes in three kinds. *Replies*: the agent's answers in a thread, landing without a review, marked as its own. *Reviewed*: changes to my own text, shown as a diff that reaches my notes only once I approve it. *Automatic*: features that appear without asking, such as the day subtitle and agent plugins' sections.

## Done

### My day

- **Write about today.** The app opens on today, ready to type.
- **Log as I go.** Each chunk of text I add is an entry stamped with its creation time, like a live blog.
- **Fix an earlier entry.** An edited entry shows when it was last updated beside when it was created.
- **Look back at earlier days.** Browse past days, open one and read it. Its log is closed: entries can be deleted but not changed (epic `done/past-days.md`).
- **Close the day, at the hour I choose.** A passed day takes no new entries but stays editable; a new day starts at the hour I set (say 4 am).
- **Go to a date.** The month's name in the day list opens a month and calendar picker; the calendar by Today opens the same, its box taking a typed date ("last friday").
- **Back to the top of a long day.** A round button once I've scrolled a screen and a half down.
- **Merge entries.** Select across consecutive entries and merge them (the Merge button in the first one's header).
- **Reply to an entry, as in a Slack thread.** Replies stay under their entry in the day's file, a long thread cut to its last replies, any thread folded to one line (epic `done/threads.md`).
- **Start each day from my template, with sections that fill themselves.** My sections at the top of today; this week's to-dos carry over the week; tools (the calendar, the markets) and a skill (a summary of yesterday) fill theirs, each showing at most ten lines with the rest folded; a section's marker says what it is called with (`days=7`, `symbols=…`, `lines=12`) (epic `done/daily-template.md`, checks left).
- **Feel what a day was like at a glance.** The agent gives each day a two-word, poetic subtitle beside its date, and a one or two sentence summary on hover (on the phone, holding the day). I can hide them for a journal: a day's row then says how much the day held, and the agent still keeps them for its own list of days.
- **Past days closed, with addenda** (epic `done/past-days.md`). A past day's log can't be changed in place, only deleted from; one more thread at the end of a past day, the addendum, open at any time for my replies, drawn apart from the log; the agent can start, change or delete it when asked from today.

### Writing

- **Style text like in any text editor.** Bold, italic, headings, lists, quotes and checklists from the right-click menu and the usual shortcuts, shown styled as in Obsidian; the file stays plain markdown (epic `done/text-editing.md`).
- **Look up the markdown.** A help dialog, from the edit bar's ? or the right-click menu, shows each markup as typed and as shown, with the keyboard shortcuts.
- **Write tables.** Markdown tables shown as a grid, Tab between cells, rows and columns added from the keyboard or the menu.
- **Add images to my log.** Drop, pick or paste an image; a click on its link shows it under the link (epic `done/images.md`).
- **Open a link from my log.** Ctrl+click or the right-click menu opens web and mail links in my browser.

### My journals and devices

- **Keep my days on all my devices.** My days, images, settings and templates sync through my pod within seconds, also into a day I have open (epic `done/pod-sync.md`).
- **Write on two devices at once.** Both edits end up in the day, even offline; lines changed on both show as a diff to choose from.
- **See whether my day has synced.** The footer is quiet while all is well, and says "Offline" or "Offline: saved locally" when the pod can't be reached.
- **Start a new device from my journal, and keep several journals.** A new device pairs with my pod by a short code and follows a pod journal in a folder of its own; journals local and on the pod side by side, switched between and forgotten here (epic `done/journals.md`, one pod at a time).
- **My pod is up when my laptop is closed.** My pod runs on a small cloud VM reached only through my tailnet; one command deploys it (epic `done/cloud-pod.md`).
- **Keep my journal in the storage I choose.** The pod keeps my journal in a folder or a private GitHub repo, and a new pod is restored from it (epic `done/storage.md`). Google Drive, S3 and Dropbox come through the same interface when wanted.
- **Use the app in Korean.** The app's own words in Korean or English, asked once at the first start, before the welcome screen and the tutorial, and changed in settings (where it can also follow my device); a word that reads better in English stays English. What the agent writes and what is put in my files is not translated (`architecture.md`, The app's words). Left: errors worded in Rust and on the pod, the shared-note page, the tutorial and the starter template.
- **Write in my journal on my Android phone.** Today first, typing in English and Korean, photos, search and earlier days, in step through my pod, offline too; a signed APK built here (epic `done/android.md`).
- **Collect from my phone.** A link, a tweet, text, an image or a file for the agent (a PDF, a zip, text) shared from Android becomes an entry on today, opened with a reply started. Left: a shared link's title and preview, iOS, and a quiet save without opening the app.

### Search

- **Find anything I ever wrote.** Matches from every day as I type, one entry or section each, with its day and time and the words highlighted; typos, word forms and accents forgiven (epic `done/search.md`).
- **Search in Korean as well as English**, offline, on this computer, with the time said in the search ("dentist last march"), and land on the entry within its day.
- **Search one kind of thing.** A search field at the top right of a day; chips for Days, Notes, Reminders, Links (entries with one) and Images (entries with one, the latest shown with nothing typed) (`epics/done/search.md`, SRCH-6).
- **Find by meaning, not just words.** A search finds entries in other words and the other language, mixed with results by words (epic `done/search-by-meaning.md`).
- **Ask my journal a question.** Search is a page in the main column; Enter on a question ("what time does nora arrive") gets the agent's answer over the results, with links to the logs and notes it read, or nothing when they don't answer it; a link takes the question to today to go on with the agent's tools (epic `search-answers.md`; built by tests 2026-12-12, to try).

### The agent

- **Ask about my mail, and have a mail written for me.** The agent searches and reads my Gmail when I ask and answers in the thread with links to the messages; it writes a mail as a draft in the thread, which goes out only when I press Send. Set up in settings beside the calendar; it can't delete or mark anything, and never sends by itself (epic `gmail.md`; built by tests 2026-11-28, not yet tried on a real mailbox).
- **Have an event drafted for my calendar.** "Put dinner with Mina on Friday at 7 in my calendar": the agent answers with a link that opens Google Calendar with the event filled in, and I save it there. It can't add one itself.
- **Comment on a part of a note.** I select text in a note, pick Comment on selection, and a comment starts under the note with the passage quoted and a link to it under the quote, which opens the note at that passage.
- **Quote a part of an article on today.** Reading an article, I select a passage and pick Post selection to today (a chip under the selection on a phone): today gets the passage quoted and a link to it under the quote, and I read on; a chip offers the way to today. Passages of one article quoted in a row are one entry. The link opens the article at that passage. A note's selection is posted the same way.
- **Reach the read-it-later list from the pane.** A book icon in the left pane's top row, with how many articles wait unread, opens the Articles page from anywhere.
- **Read on the web what reads better there.** A kept page whose charts couldn't be kept opens on the web from its link and from the list; its saved text is a press away.
How it works: `areas/agent.md`; the epics `done/agent.md`, `done/memories.md` and `done/agent-jobs.md`.

- **Ask the agent from inside my log.** A line starting with `//`, the agent's name or Hey in an entry or a reply is a request, the first line or one in the middle of what I write (the name and Hey also where they start a sentence, or end a line), sent with a small Send button; or any post made a request as it is, with no name typed, by the sparkle in its header (then Ask) or at once by Alt+Enter; the agent answers in that thread, streamed as it writes, with the thread so far as its context, on every device that has the day open. While it works, the thread says it is thinking, with Stop beside it: stopped, nothing is written and the request waits for Ask again.
- **Company, not a tool.** The agent answers like a friend in a chat: smart and witty, focused when I'm working and casual when I'm having fun. This is the feeling the whole agent serves, more than any one skill.
- **It remembers me, and becomes someone.** Memories of what we've talked about and what it learns of me, kept in two files I can open and edit from settings (a third, its own personality, was dropped on 2026-12-04: the character gives its voice); it remembers or forgets when I ask, and learns from each day overnight (epic `done/memories.md`: the live evals and the first overnight run left).
- **It keeps facts for me to ask for, in place of bookmarks.** "Memorize this url", a door code, a licence number: kept in a Facts file that isn't in its every prompt, found by its search when I ask and by mine, first in the results (epic `done/memories.md`, MEM-7: to try with the real model).
- **Name my agent.** At the first start I take the name offered, Ada, with its light character, or give a name of my own; renamed and described in my words in settings. Everything it writes carries its name and looks distinct from mine.
- **Read, change and write skills through the agent.** "Show me your research skill" opens it; "make research prefer papers" and "write me a skill for my weekly review" draft a change or a new skill, which I approve where the skill opens. My skills are files in my journal's `skills/`; a section of my template can name one.
- **Ask the agent to change my template.** "Add the week ahead under my calendar", "split markets into US and Asia", "every morning, tell me what changed in Rust": it drafts the change, and I approve it in the template's editor.
- **Let it use its tools and skills.** Its tools are always there: it reads earlier days, searches my notes, looks at my photos, reads my calendar and the markets, and posts entries or replies on today in its own name. The web, Python and tasks of several steps (workflows) have a switch in settings, on until I turn them off. Its skills are instructions for a use of those tools: a research that starts from what my journal already holds and reads a dozen web pages at once, PDFs too, for the rest, still answering in about half a minute, the summary of yesterday, and my own. A skill waits while a tool it needs is off. Settings shows what it can use in a few rows: the web with its key, Python and workflows under Advanced, my calendar and the markets under Connections, and the app's own abilities by group, each saying what it reads, writes at once and asks me about first; a skill's name opens its file.
- **See what an answer read.** An answer from the web says how many pages it read ("9 sources · 27 s"); a click on that unfolds them under the answer, each with its title, its link and its site, and they are plain markdown in the day's file (`areas/agent.md`).
- **Review the agent's edits to my text.** A change it makes to my own text on today (an entry, a reply, a section I write) shows as a diff I approve or reject; it can also suggest deleting a post.
- **Delete an entry, a reply or a thread.** A trash on each header, after asking.
- **Open what the agent cites.** Its links to an entry, a section or a day open the day there, flashed.
- **Keep the agent inside my journal.** It writes only on today (and, asked, a past day's subtitle or addendum), reaches earlier days and search only through skills, and never looks at Todayd's code or the systems my pod runs on.
- **Log from Claude Code.** In any project, "log that the migration is done" adds an entry to today in my journal, and "reply to my entry about the migration" a reply under it, marked `via claude` (`areas/mcp.md`).
- **My journal in Claude Code.** In any project, Claude reads a day of my log, lists my notes and reads one, changes a note or makes a new one, and searches the days and notes by words, when I ask (`areas/mcp.md`).
- **Choose my agent's models.** A reasoning model for answers that use tools and a cheaper conversation model for plain replies.
- **Have it work something out from data on the web** (epic `web-data.md`; built 2026-12-24, not on a pod yet). I ask for a trade simulated over three years of an index, a sum over a table, a chart of a series: it fetches the data as a file (a price's history, a CSV I link, a page's table), a program reads it whole, and the answer has the real numbers with where they came from. It doesn't retype the data, and doesn't hand me a script to run.
- **Give the agent a file to work on** (epic `done/uploads.md`). I add a text, JSON, CSV or PDF file, or a zip of them, to my log; it stays on the pod, not in my journal, and I can't open it in the app. The agent looks at it at once, says what it holds and asks what to do; then it works on it with its tools: reading parts, a Python program over the whole, and, for many notes at once, a program of its own that writes tool calls a workflow runs once I start it, its end result shown first. Kept 30 days; text kinds only, told by content; from the desktop and the phone. First use: my Google Keep notes as plain notes.
- **A picture with an answer from the web, when it shows the point.** At most one image an answer, from a page it read, kept in my journal: only when its caption says it shows what the answer explains (a chart, a diagram, a map), and none by default. The model never looks at it; code holds its size, shape and where it came from (`areas/agent.md`, "A picture with an answer").

### The week's plan

How it works: `areas/plan.md`.

- **Plan a week ahead.** The signpost beside Today opens this week's plan: the week's own list and a list for each day, on one page. Any week to come opens from its head.
- **See the plan on today.** Today's list shows at the top of today; ticking or changing it there changes the plan, and the plan changes it.
- **Move a line to another day.** On the plan, a row drags from one day's card to another's, or to and from the week's own list.
- **Ask the agent.** "// put the plumber on Thursday" adds a line to that day; "// move it to next week" moves it.

### Reminders and jobs

How they work: `areas/reminders.md`; the epics `done/reminders.md`, `done/notifications.md`, `done/agent-jobs.md` and `done/watch.md`.

- **Get reminded of something, by asking the agent.** "// remind me about this tomorrow" adds it to a reminder list linked to the entry; at its time it is posted on today, and the Reminders tab counts it until I tick, snooze or cancel it. Repeating reminders too ("every Monday at 9").
- **Keep track of what's coming.** Reminder lists as markdown files under the Reminders tab, a reminder app's view of each.
- **Get reminded wherever I am.** My phone notifies at a reminder's time, the app open or not; the desktop pops one up while I use it.
- **Reminders on my watch.** The phone's notification, shown on my Pixel Watch, carries Done, 1 hour and Tomorrow 9:00, carried out by the phone with the app closed (epic `done/watch.md`).
- **Ask the agent to do something later, once or on a schedule.** "After the US market opens, check the S&P": the agent does it at that time with its skills and posts the result in the thread.
- **See what a note's document said before.** History on a note's page lists its earlier versions from the last 30 days, each to read and copy from; a merge lands as the model wrote it, never as changes to approve (2026-11-13; `areas/notes.md`, History).

### Notes

How they work: `areas/notes.md`, `areas/indexes.md`.

- **Notes** (epic `done/topics.md`; how it works `areas/notes.md`). A document per subject I care about now: my logs routed to it as I write them, merged into it (by me, or each night), and a chat on its page to dig deeper. Built: starting a note by its name (with its logs from earlier days), routing and correcting it, merging with Undo, a summary kept current, the chat and its write-up, archiving, search, the agent's skill and its index of notes, New capped at 10 with a reply when full.
- **Notes that keep up with what they hold** (epic `done/topics-by-content.md`). A note routes and merges by what its document holds, not by a description and format I write when I start it: a summary the agent keeps current and its table of contents; I start a note with a name, and notes change only when I ask (no nightly merge). The same summaries are the agent's index of my notes, to find the right ones among hundreds. The summary is the document's first `>` paragraph, mine to edit, and written again at a tap of its refresh icon (2026-11-11). Since 2026-11-12 that line says what the note is for, so logs on something new still find it; once I edit it, it is mine and the agent leaves it alone; the agent checks its own only after I corrected its routing or renamed the note (TC-9).
- **Find a note among a hundred** (epic `done/topic-indexes.md`; how it works in `areas/indexes.md`). The Notes pane shows a few indexes in place of one long list; an index is a markdown file of links to notes and other indexes, to any depth; I file a note in one or several, and what is in none shows under Unsorted. The app enforces nothing else. A field at the pane's top narrows it to the titles I type, and the agent files a note where I ask. A button under the list draws every note in one graph, by the indexes' links (2026-11-15).
- **Route and merge by hand, one log at a time** (TC-10, epic `done/topics-by-content.md`). Nothing is routed by itself: I press →N on a log. In the note it waits as a card showing what it says and how the agent would fold it in; I say how instead, merge it or drop it; a merge I don't like I redo with my words. At most 5 wait in a note. A merge brings a point up to date where a new log changes it.
- **Back to where I was after following a link** (raised 2026-11-06, built 2026-11-21). A link in a day to a day opens it with the way back in its header (to the thread as I left it, or the day and my place), as a day opened from a note or a reminder list has; a note opened from a day's link has Back to the thread.
- **Point at a log or a note from another.** Copy a post's link (an entry or a reply), a note's or a note section's, and paste it in a day or a note to reflect on it there; a click opens it, a reply in its thread (2026-11-21; how it works in `areas/day-log.md`, Copy link).
- **See what a note draws on and what uses it** (epic `links.md`, built by tests 2026-12-03). At a note's end, folded: Sources, the logs, days, notes and web pages it links, and Linked from, the notes and days that link to it; a click opens one, a log's row has its X. Links between notes are kept as links to logs are: a link is what the text writes, and one index in each copy of the journal works out both ways (`decisions.md`, "Links are one schema"). A log proposed in a note's New is no link: no N mark, not found by the note's name.
- **Keep notes of one kind.** Every note is a document I write in, add logs to from my days, and can ask about in its chat; there is no plain note to choose instead, and nothing to convert (epic `done/one-note.md`, built 2026-11-28; before it, 2026-11-08, a plain note beside the notes, TOP-12).

## Next

- **Keep my notes up with my days, with little upkeep.** Each night the agent proposes which of the day's threads belong to which notes, each with one line on how it bears on the note. I keep or drop each with a click, from a short list of recently changed notes on top of the Notes pane; what I leave goes after a week. A kept log waits in the note's New as a proposal, merged into its document only when I choose, and as many wait as I keep (epic `proposals.md`; built by tests 2026-12-02, to try).
- **Keep threads on a note, as on a log.** Under a note's document I write and ask in a thread as I do on Today; nothing I write there asks the agent unless I say so. A note has one thread, a flat list of replies under it: the last day's shown when I open the note, the earlier ones folded to a line; a change it made to the note leads to the note as it was before, and I point at a part of the note with a link to its section. It replaces the note's chat, and its Clear (epic `note-threads.md`; built by tests 2026-11-30).
- **Read an essay in the app.** A link to a long read (an essay, a news article) opens in the app as clean text with its pictures, kept in my journal so it reads offline and outlives its page; a tweet or a quote page opens in the browser as today, decided by code and never a model, with "Open in browser" one click away. What I kept and haven't read is on an Articles page, reached from an article and never a tab, and the agent lists it when I ask (epic `reader.md`; `areas/reader.md`; designed and built by tests 2026-12-05, not yet seen in the app).
- **Refine when a log is routed** (set aside while routing is by hand, TC-10). A thread is routed once it has gone 2 minutes without a change. Refine when routing happens (by sync, after a pause, when a conversation with the agent ends) and how a thread judged early is judged again as it grows.

## Backlog

### My journals

- **Manage my journals without knowing how they sync.** Each journal on this computer only or on a pod, by Connect and Disconnect; one list of my journals from the second on; no pairing, folders or merges to think about. Epic `done/pods-and-journals.md` (redesigned 2026-11-20; it took over `simple-journals.md`, parked 2026-10-26).
- **Delete a journal from the pod.** From the app, not only unticked on each device; today only the pod's command line, and nothing for the private pod. Epic `delete-from-pod.md` (a placeholder, 2026-11-20).
- **Get back text I lost.** Open an earlier version of a day and copy back what I need. The pod keeps the versions since SYNC-7 (every version for a week, hourly to 30 days, then daily); left: browsing and restoring them from the app, and something for a journal without a pod.
- **Past days refinement.** A past day open in the app looks too much like today (the developer, 2026-11-09: looked for the + on yesterday's page and took it as lost; only today has it). For now a past day differs from today only by its date and the "← Today" button. Read-only past days and addenda moved to Next (epic `done/past-days.md`).
- **A journal arrives day by day on a new device.** Today first, earlier days and images arriving newest first; today the whole journal downloads before it opens.
- **Back up a journal that is only on my phone.** Export or back up a local-only journal from the app's private storage.
- **A journal with many years of days.** One file per day in the root reaches GitHub's 3,000 entries per directory in about 8 years, `attachments/` sooner. Open: year folders, and moving existing journals to them.
- **Forget old history in my repo.** Squash the repo's history older than some months.
- **Notice edits made elsewhere.** Changes from another editor show up without a restart; done for a journal with a pod (its folder is watched), on focus and at the next save otherwise.
- **Use any of my devices.** iOS and macOS are left. Planned: `epics/beta-macos.md`, `epics/beta-ios.md`.

### Writing

- **Spelling that fits how I write.** My own dictionary from the right-click menu, Korean as well as English (needs the C hunspell library, `areas/editor.md`), and a choice of language.
- **Photos named by what is in them.** An AI describes a photo I add in a few words, kept as the link's alt text, so the entry shows "whiteboard sketch of the sync flow" in place of `JPEG_2026…` and the photo is found by its content. Open: where it runs and whether sending my photos is acceptable; length; editing or redoing one.
- **Pasted images kept small.** Saved at a sensible size and format (WebP or JPEG rather than full-size PNG).
- **Add other media to my log.** Videos, audio and other files the same ways as images, played or opened from the entry.
- **An app icon of its own**, on the "good day" theme.

- **Pick a note to link while writing.** Typing `[[` in any document lists my notes, filtered as I type, and inserts a plain markdown link to the one picked (from the note-indexes design, 2026-11-14: a link to a note typed by hand needs its whole path).

### Search

- **Narrow it down by kind of entry.** Links, images, agent posts or things I typed, said in plain words ("links about rust").
- **Search what I collected, not just what I wrote.** Shared links by their page's title and content, images by what is in them. Later: an LLM reading each image, giving it labels and a descriptive name in place of its file name (the developer, 2026-11-08). Links and images by the entry that holds them are searchable already (SRCH-6).
- **Search like a power user, when I want to.** "Exact phrase" (needs word positions in the index, roughly a third bigger), `-word`, `OR`, and words written joined or apart matching (follow-up, followup).

### The agent

- **Friend mode, when I want company.** A switch in the Today view lets the agent speak without a `//`, rarely, when it has something worth saying. Drafted as AGT-8 (`epics/done/agent.md`); the `//` trigger first, to see if it is still wanted.
- **Choose my agent's backend.** OpenAI and open-source models (Ollama, vLLM, a host) beside Claude: a second adapter under the same loop (`agent/model.rs`) and a provider and address in settings; the harness stays the same whichever drives it.
- **Run the agent's code in a sandbox.** The Python it writes runs with no network, no pod files, no keys and no tailnet, with limits on time and memory. Comes with multi-user support and its deployment model (the developer, 2026-11-06); options in the agent epic's Q2 (Python in WebAssembly, nsjail, a microVM).
- **Keep my AI keys away from the agent.** Its calls go out through a proxy that adds the keys; the proxy is also where spending is limited.
- **The agent acts on the web through tools made for it.** Calling a site's API or posting to it (booking, sending, buying) is a tool of its own for that site, added when I want it; the web skill only reads.
- **Claude Code finds my journal by itself.** After I switch pods, "put this in my today" still works, with nothing registered again. Today `todayd-mcp --journal <folder>` names a folder, and a pod journal's folder is under its pod's name, so each pod switch breaks it (the fourth time on 2026-11-25). The app already writes where each journal is (`journals.json` by id, `state.json`'s open one): the server could take a journal's id or name and look its folder up at each call. To choose: the named journal (proposed: the open one can be a test journal) or the one the app has open.
- **The agent on my subscription, with no API key.** On the desktop (the Mac first, Linux too), the agent's answers come from the `claude` or `codex` I am already signed in to, so the app is useful with no pod and no model bill (the developer, 2026-11-25: the cost of the model APIs is the barrier). The app would start the unchanged program (`claude -p`) and give it the journal's tools through `todayd-mcp`. Designed 2026-12-23 for a local journal, for the developer's own computers: `epics/local-agent.md`. Open: the providers' terms for a product built on it (allowed for a person's own use as of 2026-10, changed twice in 2026), no way on a phone without a desktop or pod behind it, the Mac App Store's sandbox, the start time of each reply.
- **Bring in a deep research from Claude or ChatGPT.** A long research run there lands in my journal through Todayd's API, as an entry or a note's material. Open: how they reach the pod (an MCP server, an API with a token), what the result becomes, how its sources are kept.
- **Post to today over HTTP.** Any script or AI agent appends an entry to today through an endpoint (a summary of a coding session); the same door as the deep research above.
- **Ask the agent to do anything I can do in the app, from the day or a note.** From the day it manages notes (start, narrow, rename, archive, split one in two with what it holds), from a note's chat it posts or edits on today, and so on for every feature: it answers from its role there first (day, note), and goes beyond it through skills that carry what the feature is, its workflows and the tools for each step (`decisions.md`, 2026-11-09). First case: splitting a note, a workflow of several steps over two notes (rename and narrow the old one, start the new one, move logs and document points), where a change to a note's document still waits for my approval on its page: the agent hands it from its day or note role to its workflow role, which plans the steps, keeps their state in a file in the pod's data and links me to the page for the steps only I can do, checks each step is done before the one that depends on it, and tells me where it stands. When it waits on me, its post in the thread carries two small buttons: Done, and the agent checks the step and carries on; Cancel, and the workflow stops where it is (the developer, 2026-11-09). It speaks in the thread or note chat I asked in, as the same agent. It also notices by itself when my step is done (the developer, 2026-11-09), as the write-up notices its suggestions settled, and carries on without Done. Cancel rolls back the steps already done; to keep them, I tell it in the thread to stop where it is (the developer, 2026-11-09). A workflow skill is how the workflow role designs the steps of a task: from what the feature skills say each feature is and can do, it plans the steps, their order and what each depends on, which ones wait on me, and how each is undone. Epic `done/agent-workflows.md`: built for notes 2026-11-09, to try.
- **Manage the agent: a record of what it did and what it cost**, beside its skills and schedules in settings.

### People and agents in my journal

Far off (raised 2026-11-04).

- **Share my journal.** With other people, or on the internet; each writer, person or agent, has an identity, and each post shows whose it is.
- **Several agents in my journal.** More than one agent, each with its own name and skills, working together.

Gaps: what an identity is and how a journal tells people and agents apart; what sharing grants; with several agents, who answers a `//` and how they keep from talking in circles.

### Reminders

- **Reminders reach the phone while the app is closed.** A reminder added or ticked elsewhere while the phone app stays closed is known only at its next opening: a background sync, then real push from the pod if needed.
- **Say when to remind me as I add something.** However a note reaches my log (typing, a share, an agent over HTTP), I say when in plain words ("tomorrow morning", "in 2 hours").
- **Reminder lists by group.** Add, rename and delete lists from the app (a list file made by hand already shows); the agent picks the list; the last one can't be deleted.
- **Link a reminder to the reply it came from**, not only its thread's entry.

### Routine jobs and reports

Jobs that run on their own and report to my day log, so my day is where things that need me show up (raised 2026-10-26).

- **Give a job lasting access.** A job keeps its access while my devices are off; I see which jobs have access to what, and revoke it.
- **Get regular reports.** Daily, weekly and monthly reports of what I did and learned.
- **Be nudged to look back at my day.** In the evening, a post on today (and a notification) sums up my day and links to it.

Gaps before an epic: how I tell the agent what is worth my attention (a prompt, learning from what I ignore, both); noise (grouping, quiet hours, which posts notify); what a job may do beyond posting, and with what approval; where credentials are kept; other jobs of the same shape (calendar, GitHub, bank alerts).

### Notes and tasks

The topical half grew into Notes (2026-11-07). Left:


- **Share a note by a link** (epic `share-note.md`; built by tests 2026-12-19, live but not tried: `areas/sharing.md`). A note of mine opens on the web, read-only, for whoever has its link and nobody else; the page shows the note as it is now, and I stop it from the note's page. A hosted pod's journals only.
- **Keep a task as a note.** A checklist plus whatever I want to add about it; my open tasks in one list. Open: whether a checkbox written in a day becomes a task.

### Move in and move out

Moving in brings years of notes under Todayd's agents; moving out keeps the promise that the files are plain markdown and mine (raised 2026-10-27).

- **Bring in my notes from another app.** Through the agent and an uploaded file (epic `done/uploads.md`), not an importer per app. Import a folder of markdown notes into a journal, in Todayd's format. Open: what an imported note becomes (a note, a day by its date, an entry), how links and attachments carry over, whether the originals are left untouched.
- **Take my journal to another app.** Export as plain markdown, Todayd's markup stripped or kept readable, as I choose. Open: what "kept" looks like, and whether images and filled sections go along.

### Tools and skills

- **Ask for a deep research.** A subject researched over many rounds, in the background, with a report and its sources landing in a note. A tool of its own, beside the quick `research` (which reads widely in one go and answers in the thread): it needs a run in the background, a budget, and notes kept between rounds (`areas/agent.md`, Research). The bringing-in of one from Claude or ChatGPT (The agent, above) is the other way to the same end.
- **More quick decisions.** A decision model (yes or no with a probability, in a fraction of a second) says before a reply whether it needs a tool (`areas/agent.md`, A decision model). If it proves itself: which notes a log belongs to (it answers up to 1,000 questions on one input in one call), and effort `low` for a simple request (the developer, 2026-11-13).
- **Sections by weekday.** No markets at the weekend; a different template on Saturday. Not expressible yet, by me or by the agent.
- **Delete a skill by asking.** Today I delete its file myself. Open: whether a deletion is a suggestion to confirm, as for a post.

- **Use tools other people wrote, and share mine.** Install one (code in any language) and use it like a built-in one, once I trust it; a proposed design in `areas/templates.md`, WebAssembly an option to weigh.
- **Find tools and skills I can add.** See which exist, what each fills in and how it looks, and add one to my template from there.

### Hosting

- **Have a pod without running a server.** Someone who isn't a developer gets a pod run for them in the cloud, there only while they use it (`areas/private-pod.md`; the 0.1 prototype is the three `private-pod-*.md` epics, for me alone). After the prototype, a beta: sign-in and a pod per account (`beta-first-start.md`), many pods at once, the service's model key under limits.
- **Reach my pod without Tailscale.** A public HTTPS address with a proper authentication layer, keeping the phone's one VPN slot free. Planned: `epics/done/beta-public-door.md`.
- **The agent on credits, or on my own keys.** On a hosted pod the agent answers and searches with the service's keys, paid for in credits, with a recommended model; or with my own key, provider by provider, spending no credits. Designed 2026-11-27.
- **My hosted pod is private from whoever runs the host.** Designed 2026-11-17 (`areas/private-pod.md`): a sandbox the host can't read into, checked by my app before it sends my key; my data encrypted in S3 under a key only my devices hold. The 0.1 prototype: epics `private-pod-platform.md`, `private-pod-store.md`, `private-pod-sessions.md`. After it: builds anyone can reproduce and a published list of good hashes; a recovery code and my key passed to a new device at pairing; my own model key; a record of what was sent to the model, for me alone.
- **My pod's secrets locked with my password.** What a pod can't get back from storage (keys, device tokens, the list of journals) in a store encrypted with a key from my password, so a pod with no lasting disk restarts with my identity. Open: where the store lives, how a restarted pod gets the key, a forgotten or changed password, devices noticing the pod's history started over.

### Elsewhere

- **Capture a meeting as an entry.** The agent transcribes a meeting and adds a summary to my log, the transcript alongside. Not prioritized. Open: where the audio comes from, where the transcript lives, which speech-to-text runs where.

### To be defined

Gaps found in review (2026-10-14), each to be turned into use cases.

- Setting up: deploying a pod, pairing devices, connecting storage, choosing an AI provider.
- Privacy and security: who can reach my pod, and which of my notes go to which AI model.
- Attachments other than images: where shared files are kept and how they show.
- Deleting a whole day.
- Who Todayd is for: one person, or shared (a family on one pod).
- Time zones: what "today" means when I travel.
