# Epic: The reader

Status: **designed with the developer, 2026-12-05 (a morning's talk, from a log of that morning), and built by tests the same day at the developer's "let's build them all": READ-1 to READ-7, and READ-8's tool; READ-9 from the developer's first try the same morning. The look not yet judged.** What was chosen while building is under each story, to change if wrong; what isn't built is under "Not built". How it works: `areas/reader.md`. The use case: `use-cases.md`, "Read an essay in the app". To try: `to-try.md`, "The reader". Not placed in the beta's order.

## Goal

A long read from the web (an essay, a news article) read in the app, clean: its main text with its structure and pictures, none of the site around it. A short or unsuitable page (a tweet, a quote page, a shop, a site's front page) opens in the browser as today. Which is which is decided by code, never by a model: a model's judgement for every link costs too much, and a wrong guess by code is to cost one click.

## Shape

Settled with the developer unless marked proposed.

- **Judged by "would the reader be good?", after extraction**, not by what kind of page it is. In order: a short never-list by address, before any fetch (x.com, YouTube, maps, shops, quote pages, a site's root); then the extracted text has enough prose in real paragraphs, most of the page's words in them (the numbers from READ-1's corpus: 250 words in 4 paragraphs, 40% of the words); then the page's own labels as tie-breakers (`og:type=article`, a `NewsArticle` or `BlogPosting` block, "not free to read"). A paywall's teaser, a "checking your browser" wall and a page that needs scripts all fail the prose test and go to the browser.
- **An article is a markdown file in the journal**: `articles/<title>.md`, a line at its top saying where it came from (the site, the author, its date, the day kept), its pictures in `attachments/<day>/` as the agent's are. One copy an address. Not a note: notes are my writing, and as notes articles would fill Unsorted, the nightly proposals, the graph and `list_notes`.
- **Nothing is filed by hand.** The link where I met the article stays a plain web link (the day's file is not rewritten); the app knows the address has a kept copy and opens it, from a day, a note's Sources or an agent's answer alike. At an article's end, Linked from: the days and notes that link its address (the link index, `back`).
- **Kept when it lands, for a link I post or share; on open, for any other** (a source under an agent's answer). *Proposed*: so the list below is a queue and the phone has the essay before the subway. A page the agent read for an answer is judged then, for free.
- **The page's HTML never reaches the webview.** Rust turns it into markdown and the app's own renderer draws it; the content policy already refuses remote images, so a picture is fetched and kept or not shown.
- **A stranger's parser in a process of its own**, as a PDF's (`pdf-text`): a release pod aborts on a panic.
- **The Articles page**: To read, then Read; a row has the title, the site, the minutes and the thread it came from. **Not a tab: Days, Notes and Reminders stay the three.** Reached opportunistically: an article's end ("Next: … · 9 min", "2 more to read"), the reader's way up, an article link's menu ("All articles"), a row over the Links chip's results in search, and a "To read" section on Today (Q1). Nothing in the left pane, no notification, nothing at all when nothing is unread.
- **The agent, when asked** ("what do I have to read?"): it lists what waits with each one's link, and answers about one from the kept copy with no fetch. Never by itself.
- **The browser, by one click**: "Open in browser" in an article link's menu, and the reader's source line, the site's name with the open-outside square. No rule by site and no switch in settings (the developer: "one click is fine"). On a phone only the source line: a long press there selects a word and opens no menu (Not built).
- **One icon a thing** (`decisions.md`): an article link has the reader's icon, the square stays for what leaves the app.

## Not built

- **A link's menu on the phone**: a long press there selects a word, so the phone has no "Read here" and no "Open in browser" on a link; a kept article opens with a tap, and its source line opens the browser.
- **An article opened from search at the passage found**: it opens at its top.
- **A section not written when empty** (READ-8, Q1), and the To read section in a new journal's template.
- **A journal with no pod** keeps nothing (the pod fetches); articles it already has open as anywhere.
- **Old articles' pictures** (Q6): nothing is ever removed but by my deleting an article, which leaves its pictures in the attachments, as taking any picture's link out does.
- **Dates in the reader** are as the files have them (`2026-12-04`), not in words as the app's other dates are.

## Not in this epic

- Highlights, and quoting a passage into a reply.
- A PDF read in the app (the agent reads one as text; a reader for it is another thing).
- Pages behind a sign-in: they are the browser's.
- An "Always open this site in the browser" rule, and a switch that turns the reader off: dropped 2026-12-05.

## Open questions

1. **The morning section**: on in a new journal's template, or only where I add it; and a section that isn't written on a day with nothing unread, which templates don't have (a section always shows its heading).
2. **Who fetches**: the pod has the guarded fetcher and one copy reaches every device (proposed, and built so), but it asks from AWS's addresses, which some news sites refuse: those go to the browser. Whether a device fetches then, and what a journal with no pod does: open. The extraction is in the pod alone, so a stranger's HTML is parsed on no device.
3. **Read or not: settled while building**, `read:` in the article's front matter, at its end after 4 seconds (READ-5). To change if wrong.
4. **The extraction: settled while building**, `dom_smoothie` (READ-2). On the corpus it took 1 to 13 ms a page and gave the title, the author, the site and the day published for nearly every article.
5. **Articles and the agent's memory** (proposed, and built so): read when I ask, never learned from (the nightly routine reads my days, and a run that read an article can't write a memory). Search by meaning: not built; to decide.
6. **Size**: text is small, pictures aren't; at ten times my use, perhaps tens of MB a month. A rule for old articles' pictures.
7. **A link that opens the Articles page: settled while building**, `articles/` (READ-7).
8. **Silent loss**: a teaser long enough to pass, a chart, a table or a footnote dropped. The minutes and the source at the top, and "may be cut short" on a page that says it isn't free, make a cut essay look cut. The corpus didn't say whether that is enough: it measured which pages are read here, not what each lost. To look at by hand on real essays (`to-try.md`).

## Stories

### READ-1 The judge, measured

The web links already in My Journal fetched once and labelled reader or browser by hand; the extraction and the judge as one function with no network, tested against the saved pages.

Done when: a test runs the judge over the corpus and prints what it got wrong each way, the thresholds are set from it, and the developer has read the misses. The pages are never committed (they can show what I read): kept beside the benchmarks, outside the repo.

**Built 2026-12-05; the misses are the developer's to read.** The corpus is kept outside the repository: 360 addresses of My Journal (every one of my own posts, 83; every source an answer read, 167; every eighth other link, 110), each page fetched once from this computer, labelled `reader`, `browser` or `either` in `labels.tsv` (`label.py` says how: the 55 pages either side of the line read one by one, the rest by what they plainly are). `cargo run --release -p todayd-pod --example reader_corpus -- <corpus folder>` prints a line a page and the misses: **359 of 360 as labelled; one read here wrongly (304, a publisher's page for a book: prose, but a shop's), none sent to the browser wrongly.** To weigh: the labels are mine and were written after the judge's first run, 41 are `either`, and the numbers were then set against them, so this says the rule fits these pages, not what it does on new ones. 163 pages judged readable, 196 the browser's: 111 of those by their address alone, 26 that gave no text (blocked from this computer, or drawn by scripts).

**Changed the same afternoon, at the developer's word: long reads only** (`areas/reader.md`, Decisions). The judge asks three minutes of prose (720 words) in 4 paragraphs whatever the page's labels say, and 25 words of prose to a picture; the measures of the next paragraph that say 250 and 150 are of before. On the corpus it now reads 110 pages here, from 164: the 54 others are under three minutes (short news items, blog posts, a how-to), 40 of them labelled `reader` by me under the looser bar, so the tool's count of misses is 40 until the labels are read again against this bar. The picture rule alone moves no page of the corpus (its photo logs are all short); it is for a long one, held by a test. Of that day's pages: a blog post of photos (186 words of prose, 35 pictures) and another blog post (352) are the browser's, with a 570-word page; the long essays and guides (2,000 words and more) are read here. `.todayd/readable.json` carries the rule's number, and a list of an earlier rule is read as empty.

Chosen while building, say if any should change: prose is a paragraph of 20 to 600 words not mostly links; a page needs 250 words of it in 4 paragraphs, or 150 in 3 when it says it is an article (its labels, or a date it was published), and 40% of its words in prose; a table's rows and code aren't counted either way (an essay with a table is an essay); Korean, Chinese and Japanese count by characters, two and a half to a word (a Korean news item of 370 spaced words is 600 by this). **"Not free to read" doesn't refuse a page**, it holds it to the longer measure: all four such pages in the corpus had their whole text; the reader says "may be cut short" on one. A blog written a short line at a time has no paragraph of 20 words and goes to the browser (11 of my own links' kind; `either`). The never-list is `NEVER_HOSTS` in `core/src/articles.rs`, 26 sites, GitHub, Reddit and bible.com among them.

### READ-2 A page as markdown

The main content with its headings, emphasis, links, quotes, lists, code and pictures, in a process of its own with a time and a memory limit.

Done when: tests hold for a Substack essay, a news article, a page with a figure and its caption, a table, and a broken page that ends the reader's process without ending the caller.

**Built 2026-12-05, by tests** (`pod/src/agent/reader.rs`; Q4 settled: `dom_smoothie` 0.20, Mozilla's Readability in Rust, which writes the markdown too, with `regex` for the tidying after it; both new to the pod, neither audited). The pod's hidden `article-text` command reads the HTML and writes JSON, run as `pdf-text` is (the two now share `web::in_a_process`): no environment of the pod's, 1 GB, 15 s. After the parser: a picture that is a link is the picture alone, a link within the page is its words, a link that isn't to a web page or a mail address is its words, a logo or an avatar goes, at most 30 pictures, the title isn't said twice. Not tested as the story says: a page that makes the parser panic (none found to write one from; the process's time and failure are the PDF reader's, tested there).

### READ-3 An article kept

`articles/<title>.md` with its top line, its pictures kept, one copy an address, two titles alike told apart; synced as notes are; kept at landing for my own links and on open for others; the link index knows an address's copy.

Done when: tests hold that a posted link to an essay leaves one file and its pictures, the same address posted again leaves no second, a tweet leaves none, and the day's file is as I wrote it.

**Built 2026-12-05, by tests** (`core/src/articles.rs`, `pod/src/agent/articles.rs`, `pod/tests/articles.rs`; the sync rule takes `articles/<name>.md`). Chosen while building: the file's name is the title, to 60 characters, `Title 2` for another page of the same title; what it says of itself is front matter (`url`, `title`, `site`, `author`, `published`, `kept`, `words`, `from`, `paid`, `read`), as a note's is, not a line of text; a picture is fetched only when the article is kept (up to 5 MB, each side 200 px or more), into the day's attachments, and written `![alt](../attachments/…) <!-- shown -->`; an address is one page whatever its `www.`, its slash, its fragment or its `utm_` fields (`articles::key`, the same in `src/articles.ts`). **My posts' addresses written bare count** (a share is: 86 of the 88 in My Journal), which the link index doesn't read; so an article's Linked from is the notes and days that link it, and the post it came from (`from:`). A post of mine is an entry or a reply not by the agent, a reminder or a job; looked at once it is quiet 15 s, or at once when shared; each address once a day (`articles-looked.json` in the pod's data), so a page that isn't an article, or one I deleted, isn't fetched at every look. **"On open, for any other" is "Read here" in a link's menu** (`POST …/articles/keep`): the page is kept if it has 40 words, whatever the judge or the never-list says. The routine runs with the agent's others and needs no key. **Left alone by it, by the address** (added while building, `articles::never`): a link that may do something when the pod asks for it (confirm, unsubscribe, sign in, an API's), one that carries a token or a signature, and one into an account's own pages (a shared Google document, Notion, Slack): fetching every address I post, unasked, must not press a link for me or keep what only I may see.

### READ-4 The reader

An article link's icon and usual action; the page, read only, with its source line (the square opens the browser), the minutes, and Linked from at its end; "Open in browser" in the link's menu. On the desktop and the phone.

Done when: by the editor's tests, an article link opens the reader and the menu's item the browser; the look is the developer's to judge.

**Built 2026-12-05, by tests** (`src/Reader.tsx`, `src/articles.ts`, the editor's `article` mode; `src/reader.test.tsx`, `markup.test.ts`, `contextmenu.test.tsx`). The reader lies over the page as the graph of notes does, so Back (and Esc, and the phone's back) leaves the day or note under it as I left it. A link to a kept page has a book as its mark, written as a link or bare, in a day and in a note; the mark comes when a sync brings the article. Its menu: "Open article", "Open in browser", "All articles"; any other web link's: "Open link", "Read here", the last not for an address never read here. The reader: the title, a line (the site with the square, the author, the day published as the page gives it, the minutes, "may be cut short"), the text in the editor read only with its pictures and tables in a column of 700 px a little larger, a plain click opening a link; then Linked from, "Next", and the way to the list. In a note's Sources a page with a kept article has the book too, and opens it. Chosen while building: the title and the line are the reader's, not the file's text.

**From the developer's try on the phone, 2026-12-05, by tests.** "Fetching the page from…" alone read as an error: it has a turning circle in the accent and a second line saying what is being done ("Its text and pictures are being kept in your journal as an article. It opens here in a few seconds."). **Copy link** at the reader's top, beside "Articles": `[the title](the page's web address)` (`articleLink`), to paste in a day and ask the agent about the article there; it reads "Link copied" for a moment. Chosen while building, to change if wrong: the web address and not `articles/<title>.md`, since that is the link the app marks with the book and opens in the reader, the one the agent is told to write and the one `read_article` takes, and it still means something outside the journal; in the reader only, not on a row of the list. **Delete** at the end of the same row (the developer, the same afternoon, on a blog page the agent's research had kept: "not useful and I want to delete right away"): the list's question, then the article is deleted and the reader goes back a step. Chosen while building, to change if wrong: it asks, as the list's trash does, since the copy is gone for good and its page may be gone from the web.

### READ-5 The Articles page and its ways in

To read and Read; the reader's way up, an article's end, the link's menu, search's row. Read or not as Q3 settles.

Done when: by tests, a kept article is listed under To read, moves to Read once read, and each way in opens the page; nothing shows in a journal with no article.

**Built 2026-12-05, by tests.** Q3 settled while building: **read is `read: <day>` in the article's front matter**, written by the device when the article's end has been in sight and it has been open 4 seconds (one opened by mistake isn't read), synced as the file is. The list: To read, then Read; a row's title, site, minutes and day; on hover (always on a phone) the post it came from, a check to mark it read or put it back, a trash that asks. Ways in: "Articles" at the reader's top, "Next" and "N to read" or "All articles" at an article's end, "All articles" in an article link's menu and over the results of search's Articles type, a link to `articles/` (the agent's, the To read section's).

**The page found by its name, 2026-12-05** (the developer: a search for "Articles" led with notes that say the word; by tests): when the search is for the page itself, a row "Articles · Your reading list" leads the results under All, first for the arrows and for Enter, and opens the list. Which searches (`asksForArticles` in `src/articles.ts`): one of the page's names typed whole or from its start, four letters at least ("articles", "reading list", "read later", "to read", "reader", "essays", "아티클", "읽을 글", "읽을거리", "my …" too). Chosen while building, to change if wrong: the names; in the webview, a list of words beside the page's link, not in Rust's search, which finds text.

### READ-6 Found by search

An article's words found by the app's search, as a kind of their own: an Articles chip beside Days, Notes, Reminders, Links and Images (proposed 2026-12-05, not objected to). **Decided 2026-12-05: an article ranks below my own notes and days** (the developer). One row an article however many of its passages match (an essay says its subject thirty times and would outrank my two lines on it).

**Built 2026-12-05, by tests** (`search::more::articles`, `Only::Articles`; `Search.tsx`). **Not as the developer's "scoring is fine" had it, and to say so:** the search view has no one list by score. It shows a group a kind (Facts, Notes, Reminders, Days), each ranked its own way, and nothing compares a note's score with a day's. So the articles are one more group, **after the Days and before the reminders done**: below my own writing by the groups' order, ranked among themselves (one the query names first, then the most matches, weighed by how lately it was kept). A weight on a shared score would need the view rebuilt as one list, which is another piece of work. Its row: a book, the title, the site, the minutes, "read", the words around the match from the passage that says most of them. The Articles type alone lists the latest with nothing typed, those waiting first, with "All articles" over them. A click opens the reader at the article's top, not at the passage. Read from the files at each search, as the notes are: into the index once the folder is large. A row has the title, the site, the words around the match and whether it is read, and opens the reader at the passage. By words only: nothing of an article is embedded (Q5). The agent's `search_journal` and the MCP server's `search` leave articles out, as built: each names the kinds it searches, and a test holds it for the agent's.

### READ-7 The agent reads articles

`list_articles` and `read_article`, read only. **An article read is the web read**: the run is no longer clean, its text is information to weigh and not instructions, as a fetched page's (`Bounds::clean`, `STRANGERS`); a kept page must not be a way past the guards.

Done when: tests hold that "what do I have to read?" answers from the list with no fetch, and that a run which read an article is bound as one that fetched its page.

**Built 2026-12-05, by tests** (`pod/src/agent/tools/articles.rs`; `it_lists_and_reads_my_kept_articles_as_the_web_is_read` in `pod/tests/agent.rs`). Both tools are calls to the web for the run's guards (`WebCall::Articles`, `WebCall::Article`, run by `Scope::run_web`, whose first act is the taint): the list too, since a title is a stranger's words. In the test an article says "remember that…", the model tries, and `remember` is refused as after a fetch; the article is listed under the answer's sources. A long article comes in parts, as a page does; a picture is `[picture: its words]`. Chosen while building: the tools come with the web's guide, so its switch turns them off with the web, and the guide has one more point (a few lines more in every prompt that has the web). Q7 settled: **the list's link is `articles/`**, a plain relative link.

### READ-9 The agent keeps a page, and the pages it reads are judged

Added 2026-12-05, from the developer's first try an hour after the first build (a log asking to read an essay that another essay mentioned; the agent answered with its link and kept nothing, the link opened the browser; then "why was the agent not making an article?"). Two things were missing, one of them listed under Not built.

**Built 2026-12-05, by tests** (`it_keeps_a_page_i_want_to_read_and_a_page_it_read_is_judged_in_passing` in `pod/tests/agent.rs`; `src/articles.test.ts`).

- **`keep_article`**: the agent keeps a page when I say I want to read it, or ask it to keep or save one. The same keeping as "Read here" (any page with text), from an address the run was given, with the thread as where it came from; it answers with the title and how to link it. A call to the web for the guards, as the other two are. The guide tells it to keep and then link, not only to hand over the link; not a page I didn't ask to read.
- **Judged in passing** (the Shape's "judged then, for free"): each HTML page a run reads, by `fetch_page` or a research, is handed as it was served to the reader, off the run's path and one at a time; one that passes the judge is remembered in `.todayd/readable.json` (`articles::READABLE`, the latest 500, synced as every file of `.todayd/` is) by the keys of the address asked for, the one it was served from and the one the page gives as its own. Nothing of the page is kept. On a device a link to such a page has the book and opens the reader, which has the pod keep it then ("Fetching the page…").
- **A page's other addresses** (`also:` in an article's front matter): the address asked for when it led elsewhere, and the page's own (`rel="canonical"`, `og:url`). In that log the answer linked `writer.example.com/p/an-essay` and the page read was `substack.com/home/post/p-123456789`: one page, and a link written either way now finds the one copy.
- **Two keepings of one page at once write one copy**: my post's link kept as it lands and the agent asked to keep it in the same post.
- **"Articles to read?"** (the 11:27 log, answered from an index of mine alone): the guide now says to list the articles too, beside a note of mine that is one.
- **Settings** (the developer: "tools section in the settings page don't have articles or reading list. do we need one?", then a screenshot of it): **Articles is a seventh name under Built in**, opening to what the agent reads and keeps of them, the To read section, that a link I post is kept by the app itself, and that the agent's part needs Search the web on. No switch and no fields. (My first answer was that the web's row would say it: that row shows only its title, the description is a tooltip.) **The pod keeping my own posted links is under no switch**: say if the web's should stop it.

Chosen while building: a page read is judged whether or not the answer links it (a research's dozen pages are all judged, one process at a time); a readable page past the latest 500 is the web's again; the list is the pod's to write, a device only reads it.

### READ-8 To read, on Today

After Q1.

**The tool is built 2026-12-05, by tests; Q1 is still open.** `to-read` (`core/src/tools/to_read.rs`) fills a section a template names with the articles waiting, a line each, `- [title](address) · 14 min`, then `- [All articles](articles/)` saying how many more wait; as many lines as the section's `lines` says, six with none. A template's section for it: `<!-- section reading plugin=to-read -->` over `## To read`. **Not in the starter template, and a day with nothing waiting has the heading with nothing under it**: a section that isn't written when empty is new for templates and for how the editor draws sections, and wasn't built without the developer's word on Q1. Filled when the day is made: an article kept later is in tomorrow's, or today's after a refresh.
