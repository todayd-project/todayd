# Epic: Text editing like a text app

Status: done (2026-10-18). All stories done except TXT-5 (menu bar), dropped; spell check is English only. Follow-ups (Add to dictionary, Korean, language choice, shortcuts for line styles) are in `use-cases.md`.

## Goal

Writing in Todayd feels like writing in Obsidian or the Mac's text app. I can make text bold, a heading, a list or a checklist from a menu or with the usual shortcuts, and it looks styled, without markdown markers in the way. The usual editing actions are in a menu and on right-click, and misspelled words are marked. The file underneath stays ordinary markdown.

When this epic is done, I can:

- select text and style it from the menu bar, the right-click menu or a shortcut, and apply the same style again to remove it,
- read my log with styles rendered and markers hidden, and see the markdown again on the line I'm editing,
- tick checklist items with a click,
- cut, copy, paste, undo and fix spelling from menus, as in any text app.

Use cases covered (`use-cases.md`): Style text like in any text editor. Settles "Seeing entries rendered" for text styles.

## Out of scope

Fonts, colours, text sizes and alignment (markdown can't store them), tables, footnotes, links between notes, rendering HTML in notes, and a rich-text editor that keeps anything other than markdown. Image links keep the behaviour from `images.md`, apart from how their markers show (TXT-3).

## Decided (2026-10-18)

- **Styles are markdown.** Each style is the markdown for it, inserted or removed in the text. Nothing outside markdown is stored.
- **Markers hide except on the cursor's line**, like Obsidian's live preview. The line with the cursor shows its raw markdown; every other line is rendered.
- **Ctrl+B is bold.** The day list moves to another key (TXT-1); the left-edge hover still opens it.
- **Menus**: ~~a native menu bar at the top of the window and the same items on right-click~~. Changed 2026-10-18 after trying it: no menu bar; everything is in the right-click menu.
- **Checkboxes** (`- [ ]`) are in this epic.

## Stories

Status values: done, partly done, to do.

### TXT-1 Style text with shortcuts

Status: partly done (2026-10-18). Built and checked headlessly against CodeMirror state (wrapping, removing, word at cursor, empty pairs, multi-line and list lines, marker lines skipped, edit stamp, one undo step); not yet tried in the running app.

Done when:

- With text selected, a shortcut wraps it in a style: bold (Ctrl+B), italic (Ctrl+I), strikethrough, inline code and link. With no selection, it applies to the word at the cursor, or starts the style for what I type next.
- Applying a style that is already there removes it.
- Each style is one undo step. Styling text in an earlier entry stamps it as edited, like typing.
- The day list has a new key; the shortcut list in settings shows all of these.

Keys (chosen 2026-10-18): bold Ctrl+B, italic Ctrl+I, strikethrough Ctrl+Shift+X, inline code Ctrl+E, link Ctrl+K; the day list moved to Ctrl+L. A link command on a link turns it back into its text; on a selected URL it makes `[](url)`, otherwise `[text]()` with the cursor in the parentheses.

Design notes: the exact keys besides Ctrl+B and Ctrl+I are chosen when the story starts, avoiding the app's own keys (Ctrl+M, Ctrl+O, Ctrl+Enter). The commands work on the editor's text, so they live in the webview (a new `format.ts`), with the menus (TXT-5, TXT-6) calling the same commands.

### TXT-2 Turn lines into headings, lists, quotes

Status: partly done (2026-10-18). The commands are built and checked headlessly against CodeMirror state; they are reached from the right-click menu's Format submenu (TXT-6). No shortcuts, and none planned for now (2026-10-18): the developer isn't sure more keys are worth it; revisit if menus feel slow. Not yet tried in the running app.

Done when:

- A shortcut turns the cursor's line, or every selected line, into a heading (levels 1 to 3 at least), back to normal text, a bulleted list, a numbered list, a checklist, a quote or a code block. Applying the same one again turns the lines back into normal text.
- Switching between them replaces the old style (a heading becomes a list item, not both).
- Entry header lines are never changed.

Built (2026-10-18), in `format.ts`: Heading 1 to 3, Bulleted List, Numbered List, Checklist, Quote, Code Block, and Clear Formatting (which replaced a Normal Text item the same day, at the developer's request).

- A line has one style, read from its outermost markup (`> - item` is a quote). Lists keep their indentation when switching between list kinds; other switches drop it. Numbered lines count from 1 per indentation. Blank lines in a selection get no markup, unless every selected line is blank (a style for what is typed next).
- A code block puts fences around the selected lines (longer than any backtick fence inside); applied inside code blocks it removes their fences. Any other line style applied in a code block first removes its fences; Normal Text then leaves the code as written. A code block can't cross an entry header: the command does nothing then.
- Same undo, edit-stamp and new-entry rules as TXT-1.
- Clear Formatting removes every style from the selection (a cursor: its whole line): the markers of any inline style that overlaps it (the whole styled run, even if only part is selected; links become their text; image links stay), the line markup and code fences of its lines. Text that only becomes styled once markers go (`` `~~x~~` ``) is cleared too: up to five passes, one undo step.

### TXT-3 Hide markers outside the cursor's line

Status: done (2026-10-18). Built in `markup.ts`, checked headlessly, and seen working in the running app.

Done when:

- On every line except the cursor's, the markers are hidden and the text is shown styled: `**`, `*`, `~~` and backticks around text, `#` before headings, `>` before quotes (shown as a bar), list markers (shown as bullets, numbers stay).
- A link shows only its text, in the link colour. An image link shows as today's styled link, with its markers hidden the same way; clicking still shows or hides the image (IMG-2).
- Moving the cursor onto a line shows its markdown at once; leaving it hides it. Nothing in the file changes.
- The cursor and selections step correctly over hidden markers; copying a selection copies the markdown.
- It works the same on today and on past days, and on read-only days.

Design notes: CodeMirror decorations that replace marker ranges, built from the markdown syntax tree, the way entry headers and the hidden `<!-- shown -->` comment already are. The current colours and sizes in `Editor.tsx` stay as the styled look.

Built (2026-10-18): every line a selection range touches shows its markdown; the rest hide `**`, `*`, `~~`, inline-code backticks, ATX heading `#`s (opening and closing), quote `>` (drawn as a bar on the line), bullets (drawn as `•`; numbers stay), a link's or image link's brackets and URL, and an autolink's `<>`. Kept: code blocks and their fences, setext headings, a bare `#` line, `****`, `![](path)` and `[](url)` (nothing would be left to see). Checklists show a checkbox (TXT-4). Clicking rendered text places the cursor there and the line switches to its markdown, so the text shifts under the pointer, as in Obsidian; Ctrl+click on a link and a click on an image link don't move the cursor, so the line stays rendered.

### TXT-4 Tick checklist items

Status: done (2026-10-18). Built in `markup.ts`, checked headlessly, and seen working in the running app.

Done when:

- A `- [ ]` or `- [x]` item shows a checkbox (outside the cursor's line, as in TXT-3); clicking it ticks or unticks it, writing `[x]` or `[ ]` to the file.
- Enter after a checklist item starts a new unticked item.
- Ticked items look done (muted or struck through).

Built (2026-10-18): off the cursor's line a bullet item's `- [ ]` is drawn as a checkbox (a numbered item keeps its number and gets the box after it). A mousedown on the box writes `x` or a space between the brackets as a user edit (`input.check`): one undo step, and it stamps the entry as edited like typing (open question settled: yes; with the "Edited" display rule a tick within the pause of creating the entry doesn't show). The cursor doesn't move, so the line stays rendered. Ticked items are muted and struck through from their first letter, on every line including the cursor's. On read-only days the box is disabled. Enter after a bullet checklist item already started a new `- [ ]` (CodeMirror's markdown keymap, which also turns `[x]` into `[ ]`); numbered checklist items don't continue as checklists.

### TXT-5 Menu bar

Status: dropped (2026-10-18). Built and tried the same day; the developer disliked the GTK menu bar across the top of the window. Its items moved to the right-click menu (TXT-6). A Mac build may still want the screen's top menu; decide then.

### TXT-6 Right-click menu

Status: done (2026-10-18). Seen working in the running app (menu position, Format first, Clear Formatting, Open Link); spelling corrections added with TXT-7 and seen working.

Done when:

- Right-clicking in the note opens a menu with a Format submenu first, then Cut, Copy and Paste (Select all dropped 2026-10-18 at the developer's request; Ctrl+A remains).
- On a misspelled word (TXT-7), the menu starts with spelling suggestions; choosing one replaces the word.

Built (2026-10-18): right-clicking the note calls `show_context_menu`, which pops up a native GTK menu built fresh each time (`menu.rs`): a Format submenu with every style from TXT-1 and TXT-2 and Clear Formatting, then Cut, Copy and Paste. The webview passes the click position: without it GTK placed the menu by the pointer's screen position, which Wayland doesn't give, and it showed in the wrong place. Choosing an item sends its id back as a `menu` event and `menu.ts` runs it. A right-click outside the selection first moves the cursor there. Cut, Copy and Paste use `document.execCommand` (clipboard access is enabled for the webview), so they fire the usual clipboard events, image paste included. The menu shows no shortcut keys: GTK draws them only for menus attached to a window, and attaching would take the keys from the webview, which is what the dropped menu bar did. In the search box the edit items act on the box.

Added 2026-10-18 (asked for while trying the menu): "Open Link" at the top of the menu when the selection, or the cursor after the right-click, touches exactly one link (`[text](url)`, `<url>` or a bare URL; not image links); with two or more it is left out. Ctrl+click on a link opens it too. Rust opens only `http`, `https` and `mailto` targets (`links.rs`, `www.` gets `https://`), with `tauri-plugin-opener`'s Rust API.

### TXT-7 Spell check

Status: done for English (2026-10-18), seen working in the running app, corrections from the menu included. Korean is not checked (see findings); "Add to dictionary" and choosing the language are follow-ups in `use-cases.md`.

Done when:

- Misspelled words are underlined as I type, in my language.
- Suggestions are offered on right-click (TXT-6).
- Markdown markers, entry headers, links and code aren't checked.

Design notes: to be found out first: whether WebKitGTK's own spell checker can be turned on from Tauri (it needs a dictionary installed), and whether its suggestions can reach our own right-click menu, or WebKit's context menu has to be kept and extended instead. The answer shapes TXT-6.

Findings (2026-10-18):

- Platform built-in checkers were compared first: Linux (WebKitGTK through Enchant) is off by default, needs installed dictionaries, and gives suggestions only in WebKit's own menu, which ours replaces. macOS, Windows, iOS and Android are easier, but suggestions in our menu would need a native API per desktop platform. Chosen (option 2): a spell checker in Rust on desktop; on phones, leave spelling to the keyboard.
- Test with `spellbook` 0.4 (pure Rust, hunspell dictionaries, alpha) on the four days in `My Journal/`, scratch program outside the repo: English (LibreOffice `en_US`) loads in 11 ms, checks 630 words in 4 ms, and found the real typos (contrl, editng, enw, separte); the other flags were slang (ok, haha, hehe), abbreviations (url, IMG), names and Latin. Suggestions are good (recieve → receive). Korean (`hunspell-dict-ko` 0.7.94) flagged 42 of 69 correctly spelled words (개발자는, 코드가, ...). The C `hunspell` program accepts all of them with the same dictionary, so the failure is Spellbook's: the Korean dictionary uses `ICONV` and many `COMPOUNDRULE`s. C hunspell's Korean suggestions are good (안녕하세용 → 안녕하세요) and it also flags spacing (돌리고있는 → 돌리고 있는).
- Both dictionaries loaded: about 52 MB of memory, 170 ms to load Korean. The Korean dictionary is 14 MB on disk and licensed GPL-3+ / CC-BY-SA-4.0 (parts MPL/GPL/LGPL); English (SCOWL-based) is permissive.
- Decided (2026-10-18): option 2 with Spellbook, English only; words with Hangul are skipped. Korean would need the C hunspell library (desktop only, so buildable); left for later.

Built (2026-10-18): `spelling.rs` compiles the LibreOffice `en_US` dictionary (`src-tauri/dictionaries/`, license in `README_en_US.txt`) into the binary and parses it on first use; `check_spelling` answers for a batch of words. `spelling.ts` collects the visible words (skipping entry headers, code, link targets, URLs, image links, HTML comments, all-caps words, words with inner capitals or digits, and runs touching non-English letters), asks Rust about new ones 300 ms after typing stops, caches the answers for the session, and underlines misspelled words (wavy red). The word being typed is underlined only once the cursor leaves it. Right-clicking an underlined word puts up to five corrections at the top of the menu ("No Suggestions" if none). They are worked out in the background when the word is underlined: computing them on right-click delayed the popup by about 100 ms, and on Wayland a popup that late is refused, so the menu didn't appear at all on misspelled words (found while trying it, 2026-10-18). choosing one replaces the word as a user edit (one undo step, stamps the entry). Not built: "Add to dictionary" (casual words like ok, haha are underlined), choosing the language.

Order: TXT-1, TXT-2, TXT-3, TXT-4, then find out TXT-7's question, then TXT-5, TXT-6, TXT-7. (Changed 2026-10-18: menu-based editing first, so TXT-2's commands and the right-click menu (TXT-6, without spelling) came before TXT-3; TXT-5 dropped; shortcuts for line styles later.)

## Open questions

- ~~Does ticking a checkbox stamp the entry as edited?~~ Yes (2026-10-18).
- ~~Which key the day list moves to.~~ Ctrl+L (2026-10-18).
