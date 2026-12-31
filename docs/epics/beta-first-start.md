# Epic: An invitee's first start

Status: planned with the developer, 2026-11-22, and in detail 2026-11-30 (The plan). **The way in built 2026-11-30 by tests** (START-1 to START-3: the welcome screen, the join from it, the first journal on the pod, the typed way in for another device, the pointers from a journal with no pod), **START-8's screen with the words as drafted, and START-7's "Copy a report"** the same day; none of it seen in a window or on a phone, nothing run against the service (`to-try.md`). The developer's answers the same day: START-8 has two points; no sheet (START-4); the recommended trims of settings and the word for an old app, built by tests. **The rest built the same day at the developer's "build the rest with reasonable choices"** (START-5's items 6 to 10 and the long texts, how to ask in the naming banner, the report's session line, a test for the waiting first journal), and the new screens looked at in a throwaway window (the welcome screen, both forms, the `//` row, settings' Pod with no pod, Copy a report). Left: START-4's reminder (wave 2), the page for "The details" (`beta-distribution.md`), the tries that need the service or a phone (`to-try.md`). Beta epic G. Needs `beta-accounts.md` for START-1 to START-3; START-4 to START-7 need nothing.

## Goal

Someone who has never seen the app gets from an install to an entry synced between two devices, without me beside them, and knows what the password means before they rely on it.

## What is there

- The first start's pick and a local journal (`areas/journals.md`).
- Joining with an invitation, in settings' Pod on a computer and a phone (2026-11-26, `beta-accounts.md`, "The apps' side, as built"): the code, the password made and saved, the account made and its pod opened. The first start's screens lead to it.
- Making the private pod's password, on a computer only, in settings (`areas/private-pod.md`, "My password, as built"); a phone gets the pod's file and the password by scanning a device's code.
- Settings written for the developer: model keys, the pod's screens, GitHub storage, Tools.

## Out of scope

- Signing in itself and the pod's making on the server (`beta-accounts.md`).
- Platform ports (`beta-macos.md`, `beta-ios.md`).
- A tour of the app's features.

## The plan (with the developer, 2026-11-30)

Order: the way in (START-1 to START-3, one welcome screen), then the words (START-8, the rest of START-6), settings (START-5), kept and reported (START-4, START-7).

- **The app says little** (the developer): each point simple, on every screen of this epic; the details are on a linked page.
- **The welcome screen has three ways in**: Start writing (no pod), I have an invitation, I use Todayd on another device. **Writing without a pod is as important as joining, for an invitee too** (the developer): the same weight as the invitation, not small text.
- **The screen**, agreed 2026-11-30: two buttons of the same size and weight, each with one muted line saying what it gives, and the second device a step down. Settled the same day: the invitation's button is the accented one (the developer: "Pod"), the two the same size; the word is "AI assistant".

  ```
              Todayd

        [ Start writing ]
        Your journal, on this device.

        [ I have an invitation ]
        Adds sync between your devices
        and an AI assistant.

        I use Todayd on another device
  ```

- **"Pod" isn't on the welcome screen, and is explained once** (the developer asked whether to write "pod (server)": people who aren't technical may not know the word): the join's first step says "Your pod is a private server for your journal. Only you can open it."; after that, "pod" alone. Rejected: "pod (server)" wherever it shows, words on every screen.
- **From Start writing to a pod**: settings' Join with an invitation…, then the "Put up" offer (START-1). Two quiet pointers to it, to build: a line in the Journal menu of a local journal ("Sync and the agent: join with an invitation…"), and where the agent is asked with no pod, a word that it needs one, both opening the join's steps. What an ask with no pod does today: not looked at.
- **I have an invitation** runs the join's steps from the welcome screen, not through settings. **"My Journal" is made on the pod straight away**, with no local step (the developer, Q1); a journal begun with Start writing is put up after.
- **The details page is on `todayd.app`**, not in the app (the providers' terms change before the builds do; the developer took the recommendation).
- **I use Todayd on another device**: a phone scans the first device's code (built); typed, the pod's name and the password, is the way that works for every pair of devices and has no form for a hosted pod yet.
- **START-8 is a screen of its own**, between the code and the password: a few short points and a link to the details.
- **START-7 in wave 1**: proposed, a "Copy a report" button and no service; no crash reports (Q4).
- **To find out on the phone**: whether Android's password manager saves and fills the password from the app's webview.

## Stories

One per journey.

### START-1 From install to my first entry, on a computer

Status: built by tests 2026-11-30 (`src/welcome.test.tsx`, `src/join.test.tsx`, `src/connect.test.tsx`), not tried by hand.

As built:

- **The welcome screen is `src/Welcome.tsx`**, taken out of `App.tsx` so it has tests: Start writing and I have an invitation in one column, the same shape, the invitation's accented, a muted line under each; "I use Todayd on another device" a smaller grey button under them. The word "pod" isn't on it.
- **Three choices and no more** (the developer, 2026-11-30, from a screenshot: "why 4 options? too many"): "Import a folder…", on the screen since before, is gone from it; it stays in settings' Journal menu.
- **How to ask, said once**: the banner that names the assistant ends "Start a post with ada or // to ask." (`AgentNameBanner`; chosen while building: the developer was asked and hadn't answered, and nothing else on the page says it; the words are the journal's first triggers, not read from its settings).
- **The join's steps run from it** (`JoinForm`, the same as settings'). Its first step says once what a pod is: "It makes your pod: a private server for your journal. Only you can open it." (in settings too).
- **After Make my pod**: the note with the pod's name and the entry to rename, and one button, "Open My Journal", which makes the default journal and puts it on the pod (`openFirstOnPod` in `App.tsx`: `create_default_journal`, then `pod_connect`, then the folder it moved to is opened).
- **A pod that can't take it yet** (full, offline): the journal opens on this device only and a line says why. It is remembered as waiting (`src/firstjournal.ts`, the page's local storage, by its folder) and put on the pod by itself, tried when the window gets the focus and every minute while it is open (`src/firstjournal.test.ts`; the timer and the focus in `App.tsx` have no test).
- **"Put <journal> on it"** in the note after a join from settings, when the open journal is on this device only (`JoinedNote`'s `putUp`).
- **The Journal menu in settings**, on a device with no pod: "Add sync and an AI assistant…", which shows Pod with the join's form open.
- **A `//` post in a journal with no pod** gets a quiet row under it, "Just a log" and "The AI assistant needs a pod…", which opens settings at Pod with the join's form (`setWayToPod` in `src/send.ts`, `src/send.test.ts`). Until then such a post got nothing: with no pod no agent is known, so no request was looked for. Only a post asked outright: a trigger word needs the agent's name. "Just a log" takes the row away for good, as it does an Ask.

Chosen while building (say if any should change): the join's first line as above, in place of "Your pod is a private server…" (at that step the person has no pod yet); a journal a person began with Start writing and then left for the welcome screen is the one "Open My Journal" puts on the pod, not a second one.

My invitation's code entered, my password made and saved, my pod made, my first journal on the pod, the first entry written.

- **Right after the pod is made, offer "Put up" for the local journal** (the developer, 2026-11-27, after the first join by hand): the note after Make my pod (`JoinedNote`) only says to put a journal on the pod from the Journal menu. The open journal, when it is a local one, is offered there, one click to put it on the new pod. Bears on Q1.

Done when: someone new does it on a clean computer with nothing explained aloud.

### START-2 The same, starting on a phone

Status: to do

Status: the same screen and steps as START-1, built by tests 2026-11-30; never run on a phone.

Someone may have an iPhone and no computer of ours. The password is made on the phone: the join's form has done that on both kinds of device since 2026-11-26. To find out on the Fold: whether Android's password manager saves and fills the password from the app's webview.

Done when: the same on a clean phone, with no computer involved.

### START-3 My second device

Status: the typed way built by tests 2026-11-30 (`a_pods_name_typed_on_another_device_becomes_its_pod_and_nothing_else_does` in `core/src/attest/session.rs`, `src/journals.test.tsx`), never run against the service; the scan as before.

My pod's name and the password: by the first device's code, or typed.

As built: "I use Todayd on another device" shows a form for the pod's name and its password (`EnterForm`; a hidden username field `todayd: <name>`, so a password manager offers the entry), then the pod's journals to open. In Rust, `session::enter` writes the pod's file from the name and `hosted.json` (its place in the bucket taken as `pods/<name>`, as the control plane gives every account), and `private_pod_enter` opens it with the password as a typed one, which pairs the device; if it doesn't open, for any reason, the file is removed and the form can be filled again. On a phone, "Or scan a pod's code" under it. A pod at an address of its own (address and pairing code) is behind a quiet link, "A pod at its own address…".

Chosen while building (say if any should change): the place in the bucket worked out on the device rather than asked of the control plane; nothing kept after a failure, also when the pod was only out of reach.

Done when: an entry written on one device shows on the other, on each pair of kinds in the beta.

### START-4 My password, kept

Status: nothing to build in wave 1. **No printable sheet** (the developer, 2026-11-30: "we don't need to be that paranoid"): the join's save step is what there is. Asking every few months to fill the password in again stays for wave 2.

There is no reset. Not built: the printable sheet for someone with no password manager, and asking every few months to fill it in again.

Done when: someone who lost a device, and has what the setup told them to keep, opens the journal on a new one.

### START-5 Settings for someone who isn't the developer

Status: the first trims built by tests 2026-11-30 (`src/connect.test.tsx`, `src/agent.test.tsx`), at the developer's word on the recommendation; the rest of the list below is open. **Built**: a hosted pod is told apart (`DevicePod.hosted`, `private::hosted`: its file names a control plane); for it, Manage pod has Disconnect… in Switch pod…'s place (no address and code, no Load from a file…; on a phone, Scan a code beside it since 2026-12-01: it went with the Switch pod… form, and a phone scans its pod's code again after a new image) and its row reads "Add a device"; the journal's GitHub row was hidden and is back the same day (the developer looked for Export…: it is the one way a journal's files leave a hosted pod); in Agent, whose key each provider's is, the models and the check are behind one fold, "Advanced" ("Keys · Models"), open by itself when a check failed, and in view as before on a pod not offered Todayd's keys. Items 1 to 5 below are those, item 2 undone. **Items 6 to 10 and the long texts, the same day, by reasonable choices** (say if any should change): Add a device… says how a phone and a computer join, in the welcome screen's words, with the pod's name to type; Keep prompts isn't shown on a pod with Todayd's keys; Python's note no longer says "no sandbox yet" and Markets' no longer shows `symbols=…`; `.todayd.json`, `~/Journals` and a copy's path are out of the texts (the path is the line's tooltip); a phone's settings say whose the section shown is, in one small line under the tabs; Ask with says "for this journal"; with no pod, "Connect to a pod…" is small muted text, "A pod at its own address…". Cut short: the password's notes at the join (the breach check, why 15 characters, "There is no reset", "Best in a password manager."), Gmail's paragraph (the pod's risk sentence kept: it was put there on purpose), the week start's line, the day start's. Left as they are: Open templates folder and the template's name rule (a computer's, for whoever edits templates), and the calendar and markets settings under Tools. What an invitee can't use or shouldn't see, read from the code 2026-11-30: Fixed that day, being a gap in START-3: settings' Pod, with no pod, has "I have a pod…", the name and password typed (a second computer had only the address and code, or a file).

Apart from the password's row, nothing in settings is hidden because a pod is hosted. Found, most important first:

1. **Switch pod… and Connect to a pod…** on a hosted pod: the address-and-code form, its hint naming `todayd-pod pair`, a Tailscale placeholder, Load from a file….
2. **The GitHub row** on a computer for a hosted journal: Export…, a repo's address, a deploy key (`Storage.tsx`).
3. **"My own key"** beside Todayd's for each provider, with the key fields and each provider's console.
4. **The model pickers** (Reasoning, Conversation, Decision, "Recommended: <id>"), "dollars per million tokens", the Check line.
5. **Manage pod's summary says "Add a device · Password"**, and a hosted pod has no password control there.
6. **Add a device…** gives a code to scan only: nothing says a computer joins by the pod's name and password.
7. **Keep prompts** names `.todayd/prompts/`, JSON and a file of this repo.
8. **Python's "no sandbox yet"**, and Markets' `symbols=^GSPC,NVDA`.
9. **File names and paths in plain view**: `.todayd.json` (Day, Tools), `~/Journals`, a copy's path, Open templates folder, the journal's folder as a tooltip.
10. **Whose a setting is**: Ask with and Keep prompts are the journal's under the pod's Agent; the calendar and markets are the journal's under Tools (a third, the switch for jobs with the app closed, was taken out 2026-11-30); a phone's tabs have no "This journal / The pod / This phone" labels.

Long texts to cut to a point and a link: Gmail's paragraph (`Tools.tsx`), the password's notes at the join (why 15 characters, which managers encrypt, the breach check), the week start's line.

What a stranger can't use or shouldn't see is hidden or said plainly: the model key fields (Q2), the pod's and storage's screens, what belongs to the journal and what to the pod (an open problem in `progress.md`).

Done when: a walk through every settings screen as an invitee finds nothing that needs the developer.

### START-6 Words for what goes wrong

Status: mostly there, to read. Worded already: a code that isn't one, used, or asked too often (`beta-accounts.md`, the table); the service full, the password, a suspended account, access removed (`areas/sync.md`, "Out of reach, and why"); credits at zero (CRED-4). A pod asleep says nothing, by design. **An app too old for its pod** read "Pod not trusted" in the footer; since 2026-11-30 it reads "Update Todayd to open your pod" (the developer took the recommendation; a sandbox the device doesn't trust for any other reason reads the same). **A request with no model key** can't happen to an invitee on Todayd's keys, and stays an open problem for a person on their own.

Not invited, the host full, the pod asleep, a limit reached, an app too old for its pod, a request with no model key (an open problem in `progress.md`): each said where the person is looking, with what to do.

Done when: each is brought about on purpose and its words read.

### START-7 Telling me of a problem

Status: built by tests 2026-11-30 (`a_report_says_where_things_stand_and_nothing_of_the_journal` in `src-tauri/src/pod.rs`, `src/connect.test.tsx`), not tried by hand.

As built: settings, "A problem?", under Appearance: "Copy a report" puts a few lines on the clipboard to paste in a message to me (`report` in `pod.rs`): the app's version and platform, the device's name, the time, the pod's name, the newest image the build trusts, and where the open journal's sync stands (in reach or why not, last reached, the last sync's time and whether it failed). A failed sync's words aren't in it, nor any file's name. No service, no crash reports (Q4). With a private pod, a last line has this run's session: the sandboxes opened and how long ago the last was asked for, the keyring's generation, how long the app has run (`private::session_line`; nothing is asked of the pod for it). Not in it: the pod's own memory readings, which would start a sandbox.

A way to report from the app, with what helps find it (versions, the device, times, the measurements' numbers) and nothing of the journal.

Done when: a report sent from each kind of device reaches me, and I can tell which build and session it was.

### START-8 What the promise covers, said at setup

Status: the screen built by tests 2026-11-30 (`src/join.test.tsx`), with the words the developer agreed that day; **the page doesn't exist yet**.

As built: a step of the join between the code and the password (`PROMISE` in `src/PrivatePassword.tsx`), in settings and at the welcome screen alike: "Before you make your pod", two points, Continue, and "The details", which opens `https://todayd.app/privacy` in the browser (`PROMISE_PAGE`; the address is a guess, the page is `beta-distribution.md`'s). The points: "Only your password opens your journal. Todayd can't read it, and can't reset it." / "What you ask the AI assistant goes to its provider, which may keep it for a while." A third, "In this beta, you can't yet check this for yourself.", was taken out at the developer's word the same day ("we don't need this"). A code changed after a refusal doesn't show it again.

- **What the model's provider keeps** (from `beta-credits.md`, 2026-11-27): a prompt carries journal text to Anthropic or Google, who by default keep it a while for abuse checks unless they agree in writing to keep nothing. The words here say it as it is, and that a person's own key is under their own terms. The words for Todayd's keys are one promise for all providers (`beta-credits.md`, The shape). Found 2026-11-27 by search, to confirm on each provider's own page: Anthropic about 30 days, nothing kept by agreement with its sales; Google's Gemini API about 55 days for abuse checks and no way to nothing (Vertex AI has one: for wave 2, with strangers); Brave's queries up to 90 days, nothing on Enterprise only; OpenAI up to 30 days, nothing on its approval.

The limits in `areas/private-pod.md` ("What it doesn't cover") in plain words.

Done when: the developer has read the words and they are in the setup.

## The developer's first try (2026-12-01)

The welcome and the join, run by the developer against the service in a clean window (`pod/desktop-new.sh`, a code from the front) up to a pod made and My Journal opened on it. Five findings, built the same day at their word, by tests:

1. **"The details" led nowhere** (todayd.app has no privacy page). It now unfolds three short points in place (`PROMISE_DETAILS`, `src/PrivatePassword.tsx`): the key made from the password, the pod sealed ("no one at Todayd can look inside"), and what goes to the AI provider; nothing on exporting (the second try). A page can take its place once it exists.
2. **How strong the suggested password is**: "Very strong: guessing it would take billions of years. 15 letters and digits, easy to type on a phone." (87 bits, each guess 64 MiB of Argon2id.)
3. **The free credits**, 4. **what the app is for**, and 5. **a tour by the assistant**: the banner that names it has a second line, "You start with 100 Todayd credits, free. Try "ada, what can this app do for me?"" (the number once the pod has heard it, else "free Todayd credits"; no credits on keys of one's own). The question starts a tour by a guide built into the core, `core/guides/tour.md` (words only, no tools; last in the guides' list so the prompt before it is unchanged): one step per answer, each ending in the next question to ask: the day log, notes and reminders; what the assistant can do (only what is on) and that answers use credits; plain markdown files, with nothing on exporting or GitHub (the developer, 2026-12-01: "Developers can also export it" said only developers could, which is false, and exporting plain text is advanced); who can see the journal, with the same facts as the join's details, the provider's limit included. Rejected: the whole tour in one answer, and the tour in the banner.

### The lessons: the tutorial as the first jobs (designed with the developer 2026-12-01; built the same day by tests)

The developer: a job doing a thing at its time is what they like most (their daily morning lesson), so the welcome shows one. A job of the person's own (a topic, a time) can't be made for them, so the tutorial is the job: people learn jobs by getting them.

- **Made when the agent is named**, on a new pod's first journal: six one-time jobs, one per lesson, at 08:00 on the next six mornings, every day (one job each, not one repeating: jobs have no end after n runs, and the agent would keep a count). They end by themselves, and the Jobs list shows what is coming. "Stop the lessons" cancels them like any job.
- **The banner's second line** says they are coming: the free credits, then "Each morning this week, I'll show you one thing Todayd can do." (wording to settle in the build).
- **Each lesson** is a short post on that day's log: one thing, and a small thing to try, from the tour guide (`core/guides/tour.md`). Cheap: no web, no notes read.
  1. The day log: posts, threads, earlier days.
  2. Notes and reminders.
  3. Asking the agent: the web, research, changing my notes and log.
  4. The agent's Python: calculate and chart (the developer: their chart of the S&P 500 over 20 years). Its try: "ada, chart the S&P 500 over the last 20 years", or one from the person's own log. Said only as far as Python and the web are on.
  5. My files (plain markdown; nothing on exporting), and who can see them.
  6. Jobs, like these lessons: offers one of the person's own, a lesson on what they are learning at a time they say (as the developer's morning lesson), set up from one answer.
- **"ada, what can this app do for me?" stays** (the developer): the tour all at once on demand.

As built: `pod/src/agent/lessons.rs` writes the six jobs (`todayd lesson N of 6: <about>. Read the tour guide (read_skill tour) and teach me its lesson N.`) into `jobs/Jobs.md` when `PUT …/agent` names the agent for the first time, on a pod with one journal whose jobs list doesn't exist yet (a rename, a second journal, or jobs of its own: nothing); the answer carries `lessons: true` and the banner then says "Each morning this week at 8, I'll show you one thing Todayd can do." The lessons' words are the tour guide's "Lessons" section. Tests: `naming_the_agent_on_a_new_pod_gives_its_journal_the_lessons` (pod), the jobs' times (`lessons.rs`), the banner (`src/agent.test.tsx`). Not run with a model.

### The week's plan in the tutorial, and the tutorial in a local journal (2026-12-31, by tests)

The developer: the week's plan (`areas/plan.md`) is new and belongs in the narrative; and a journal with no pod should have the tutorial too.

- **The dialog has six pages**: after "Quick thoughts become what you know" comes "Plan the week": "What's left to do goes on the week's plan: a list for each day, and today's shows on today.", the thread going on ("<name>, put booking the flights on Thursday", "On Thursday's list: book the flights.") and a card of the plan as its page lists it (Any day, Thursday; `plan` in `LogDemo`). A page of its own: the note's page already carries what the app is for.
- **The tour** says four things (the plan with the day log, notes and reminders), and keeping the week's plan among what the agent does.
- **Seven lessons, a week of mornings**: the week's plan is lesson 3, between notes and reminders and asking the agent (`LESSONS` in `pod/src/agent/lessons.rs`; the tour guide's "Lessons"). A journal that has its six keeps them.
- **In a local journal** (`epics/local-agent.md`, LOCAL-22): the same dialog once a program is picked, with no character, credits or lessons; the tour in words of its own (`core/guides/tour-here.md`); no lessons, which are jobs.
- **The example trip is Kyoto with a day in Nara** again, as first written.

### The developer's second try (2026-12-01, evening)

On the Fold (the app's data wiped, a new account) and the desktop. Six findings, fixed the same night at their word, by tests:

1. **The invitation field adds the dashes** as typed, in upper case (`invitationShape`); the service ignores dashes and case anyway.
2. **The join's details in simpler words**: "Your pod is sealed: no one at Todayd can look inside. Your devices check this before sending it anything."; the exported files' sentence gone. The tour's step 4 and lesson 5 in the same words.
3. **Copy beside the pod's name and beside `todayd: <pod>`** in the note after the pod is made (`CopyText`).
4. **"Open My Journal" no longer leaves the app on a folder that moved** (the Fold: "This day has unsaved changes. Resolve them before switching.", then "No folder is open"; a restart recovered). The journal was opened on today, then `podConnect` moved its folder into the pod's, and the switch to the moved one was refused by today's unsaved template day. Now `openFirstOnPod` makes the journal and puts it on the pod inside the switch, before any day of it opens; while the new pod starts (55 s on the Fold), the welcome says "Your pod is starting: the first time takes up to a minute." `App.tsx` has no test of this.
5. **After naming, a dialog of two pages that slide** in place of the banner over today ("sorta ugly", two long lines): "Meet Ada", its character and how to ask; then "To start": the free credits, the lessons if added, and "Try now: …" (`MeetDialog`, `src/Agent.tsx`; the slide is a CSS transform, no library).
6. **No GitHub and no exporting in the welcome** (the join, the tour, the lessons): "Developers can also export it to a GitHub repo" said only developers could, which is false; exporting plain text is advanced. The tour's step 3 says settings can make a copy on the device, without the menu's name.
7. **The phone's "I use Todayd on another device"** (the developer's journal, 21:42): "Scan your pod's code" first, as a button, with where the code is shown under it, then "Or type your pod's name and its password:" (its field not focused, so no keyboard comes up); "Or scan a pod's code" had been muted text under Open. "A pod at its own address…" is off the welcome (read as the invitation's code of the screen before); a pod run outside Todayd's service is connected from settings, Pod.

### The developer's third try (2026-12-01, late)

On the desktop; three findings, built the same night by tests:

1. **The naming dialog's first page showed little** ("feels too empty"): under how to ask, a post and its answer as the log draws them (`AskDemo`, `src/Agent.tsx`): "iris, what's a quick dinner with eggs and rice?" typed out letter by letter, then the agent's reply under it, its name in the link colour and its time in the accent, with the reply's tinted border. Played once; shown whole and still under reduced motion. The question needs nothing on a first day (no notes, no tool).
2. **A Copy beside "Try now: …"** on the last page. Not built: an "Ask it" button posting the question on today.
3. **Five pages, one story** (the developer: the basics before the agent; "connect the pages with one example narrative", a simple trip; and the last page on what the app is for, "An agent that turns quick bursts of thought into a living knowledge base"; looked at in their own app through a preview, since removed). The words are a line a page: the tutorial illustrates what the app achieves, it isn't a manual (how a post starts is the lessons').
   1. "Write as you go": a post typed out, "Thinking about **Kyoto** this spring" and a list of three; one small line on the two marks, `**bold**` and `- ` (a to-do's made it complex).
   2. "Add to it later": the post, then a reply typed under it that afternoon ("Checked the forecast: the blossoms peak around March 28. Going that week, 4 nights.").
   3. "Meet <name>": its character, how to ask, and the whole thread going on: "<name>, what shouldn't we miss in 4 days?" and its answer.
   4. "Quick thoughts become what you know": "Yes. And keep all of this in a note.", the agent's "Done", and a note card, Kyoto trip, each line from a post above (When, Stay, See, Day trip), drawn plain.
   5. "To start": the free credits, the lessons, "Try now: …" with Copy.
   `LogDemo` (`src/Agent.tsx`) draws the posts as the log does and plays once, when its page is first shown. The dialog is as tall as the page shown, eased (measured, again as a demo grows), and never taller than the screen (the page scrolls inside). The dinner question of finding 1 gave way to the trip's.

### A first note (the developer on the Fold, 2026-12-01, late)

Trying the app as someone new, they made a note and wrote their first words as a comment. Two causes, both fixed the same night by tests (`areas/notes.md`): the new note asked for its scope before it took a word of the note, and the comments' line, in the text's size right under the empty document, was the only invitation on the page. Now a new note is "Write here…" with the first words its own, no scope asked; and comments come once the note has text, as one quiet word.

## Open questions

- **Q1 A journal on the pod from the start, or a local one first.** Settled 2026-11-30: both, by the way in. An invitation makes "My Journal" on the pod straight away; Start writing makes a local one, as important a way, put on the pod after a join from settings.
- **Q2 The model key in wave 1.** Settled 2026-11-27: my keys on credits, or a person's own keys (`beta-credits.md`), built before this epic.
- **Q3 The daily template for someone new.** Settled 2026-11-30 (the developer): only the weekly and the daily todo list; nothing that spends credits. The other sections are there to add in settings. Built 2026-12-09 by a test (`born_here`, `src-tauri/src/lib.rs`; `areas/templates.md`, Template files): until then a first journal had no template at all.
- **Q4 Crash reports**: none today. A service for them sends data out of the app; what it may carry.
