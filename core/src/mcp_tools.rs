//! The tools `todayd-mcp` offers, as the protocol lists them: each one's
//! name, what it is for and the arguments it takes. Here and not in the
//! server because a local journal's agent is told of them too, where a
//! program can't look them up for itself (`local`, Antigravity).

use serde_json::{Value, json};

/// Every tool, in the order the server lists them.
pub fn tools() -> Value {
    json!([
        {
            "name": "add_entry",
            "description": "Add a new entry at the end of today's log in the user's Todayd journal. Keep it a short summary of the activity, one to three lines: the outcome and what matters later, not the steps or details; put detail worth keeping in a `reply` under it. Answers with the time the entry got, which names it for a later `reply`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "The entry's text, in markdown: a short summary, one to three lines." },
                },
                "required": ["text"],
            },
        },
        {
            "name": "reply",
            "description": "Add a reply under any entry of the user's Todayd journal, after the replies its thread already has. Name the entry by `entry` (its time, as `read_day` shows it) or by `containing` (words of it).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "The reply's text, in markdown. A reply can hold the detail behind its entry's short summary." },
                    "entry": { "type": "string", "description": "The entry's time as its header shows it, HH:MM in 24 hours (\"14:30\")." },
                    "containing": { "type": "string", "description": "Words found in exactly one entry of the day or in its replies, in any case. Used when `entry` is not given." },
                    "day": { "type": "string", "description": "The entry's day, YYYY-MM-DD. Today when left out." },
                },
                "required": ["text"],
            },
        },
        {
            "name": "read_day",
            "description": "Read a whole day of the user's Todayd journal, as its file is written: the day's sections under their headings, then its entries. An entry starts at a line `<!-- entry HH:MM -->` and a reply to it at `<!-- reply HH:MM -->`; the entry's time names it for `reply`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "day": { "type": "string", "description": "The day, YYYY-MM-DD. Today when left out." },
                },
            },
        },
        {
            "name": "read_image",
            "description": "See an image of the user's Todayd journal: a photo or screenshot an entry or a note links to, as `![name](attachments/2026-11-22/name.jpg)`. Answers with the image; a large one is scaled down to 1568 pixels on its longest edge.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "The image's path as its link gives it, relative to the journal (\"attachments/2026-11-22/photo.jpg\"); `%20` for a space or a plain space." },
                },
                "required": ["path"],
            },
        },
        {
            "name": "search",
            "description": "Search the user's Todayd journal by words: the entries and sections of every day, and the sections of the notes. A result has every word, in any form of it (a note's section may take a word from its note's title or from the index the note is filed under); each is one line with where it is and the words around the match. Read the whole of one with `read_day` or `read_note`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "The words to find. A time said among them (\"last week\", \"in october\", \"2026-11-03\") limits the days searched." },
                    "limit": { "type": "integer", "description": "The most results of each kind, days and notes. 10 when left out, 30 at most." },
                },
                "required": ["query"],
            },
        },
        {
            "name": "list_notes",
            "description": "List the titles of every note in the user's Todayd journal, one a line. An archived one is marked `(archived)`. Then the indexes, marked `(index)`: files of links that sort the notes into groups, as the Notes pane shows them; the top index, the pane's first level, isn't listed.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "read_note",
            "description": "Read a note's document from the user's Todayd journal, in markdown; or an index's rows, given its title (`top` for the top index). Its first paragraph, in `>` lines, is its summary. After a note's document, apart and not part of it (`edit_note` can't change them): `<proposed>`, the logs proposed in its New, not yet in the document; `<sources>`, what its document links (logs, days, notes, web pages); `<linked_from>`, the notes and days that link to it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it, in any case." },
                },
                "required": ["title"],
            },
        },
        {
            "name": "edit_note",
            "description": "Change a note's document in the user's Todayd journal. Give `old` and `new` to replace one piece of text, which leaves the rest untouched: the usual way. Give `content` instead to replace the whole document. Read the note first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it." },
                    "old": { "type": "string", "description": "Text of the document to replace, exactly as `read_note` gives it, and enough of it to be there only once." },
                    "new": { "type": "string", "description": "What goes in its place. Empty, or left out, takes `old` away. To add text, give a line next to its place as `old` and that line with the addition as `new`." },
                    "content": { "type": "string", "description": "The whole new document, in markdown. Used when `old` is not given." },
                },
                "required": ["title"],
            },
        },
        {
            "name": "create_note",
            "description": "Make a new note in the user's Todayd journal; `within` files it in an index. A title that is taken is refused.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title: at most 60 characters, none of / \\ : * ? \" < > |." },
                    "content": { "type": "string", "description": "Its document, in markdown, without its title as a heading. Left out, the note starts empty." },
                    "within": { "type": "string", "description": "The title of the index to file it in, at its end, as `list_notes` gives it; `top` for the top index. Left out, it is in Unsorted. An index that isn't there makes nothing." },
                },
                "required": ["title"],
            },
        },
        {
            "name": "set_note",
            "description": "Change a note's settings in the user's Todayd journal, as its header does: `new_title` renames it (its file keeps its name), `summary` rewrites the line saying what the note is for, the kind of log that belongs in it (only when the user asks; set this way it is theirs, kept as written), `color` its colour, `archived` true archives it (no more logs come in; it can be put back). Give only what changes. Written at once. The title and the summary change only on a settled note: nothing waiting in its New, no change waiting for approval.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it." },
                    "new_title": { "type": "string", "description": "Its new title, at most 60 characters; empty shows its file's name again." },
                    "summary": { "type": "string", "description": "What the note is for, the kind of log that belongs in it, not what it holds now, one or two short sentences in its document's language: at most 240 characters, a Korean, Chinese or Japanese one counting two." },
                    "color": { "type": "string", "enum": crate::template::COLORS },
                    "archived": { "type": "boolean" },
                },
                "required": ["title"],
            },
        },
        {
            "name": "add_to_note",
            "description": "Put a log of the user's days into a note's New, where it waits to be merged into the document: the entry at `log` (its link, 2026-11-07.md#13:52: the day's file, then the entry's time as `read_day` shows it). `line` says how the log bears on the note; its row in New shows it. Written at once: the document isn't changed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it." },
                    "log": { "type": "string", "description": "The log's link: 2026-11-07.md#13:52." },
                    "line": { "type": "string", "description": "One line, at most 160 characters, in the log's language: what the log adds to the note (\"adds the resort's price\"). Optional." },
                },
                "required": ["title", "log"],
            },
        },
        {
            "name": "remove_from_note",
            "description": "Take a log out of a note's New, by its link, as `read_note` lists it under `<proposed>`: it doesn't belong there. Written at once. A log the document links isn't in New: its points and links are taken out of the document with `edit_note`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it." },
                    "log": { "type": "string", "description": "The log's link, as the note lists it: 2026-11-07.md#13:52." },
                },
                "required": ["title", "log"],
            },
        },
        {
            "name": "merge_note",
            "description": "Merge the logs waiting in a note's New into its document, only when the user asks. In three steps, the writing yours: call it with the title alone for the document and each waiting log's whole thread with its link, and how a merge is written; write them into the document with `edit_note`, each point ending with a link to its log; then call it again with `written` true, and the logs the document links leave New, one it doesn't link staying there marked left out.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The note's title, as `list_notes` gives it." },
                    "written": { "type": "boolean", "description": "true once the logs are written into the document with `edit_note`: settles New. Left out, the logs and the document are given to read." },
                },
                "required": ["title"],
            },
        },
        {
            "name": "move_content",
            "description": "Move items of one note's document to another's, word for word with their links. In two steps: call it with `from` and `to` for the first note's document item by item, numbered (a list item or a paragraph, with the heading it is under); then again with `items`, the numbers of those to move, and `listed` as the first answer gave it. Each goes under its own heading in the other note, at the end of what is there. Both notes must be settled (nothing in New, no change waiting for approval): merge first. Make the other note first if there's none (`create_note`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "The title of the note the items are in, as `list_notes` gives it." },
                    "to": { "type": "string", "description": "The title of the note they go to." },
                    "items": { "type": "array", "items": { "type": "integer" }, "description": "The numbers of the items to move, as the first call listed them. Left out, the items are listed." },
                    "listed": { "type": "string", "description": "The word the list ended with (`listed`): it tells whether the document changed since." },
                },
                "required": ["from", "to"],
            },
        },
        {
            "name": "list_indexes",
            "description": "How the notes of the user's Todayd journal are filed: the top of the Notes pane and every index, each with what it holds in order (notes and other indexes), and what is in no index (Unsorted). A note can be in several indexes. Read it before filing, and to say where a note is.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "file_in_index",
            "description": "File a note or an index in an index of the user's Todayd journal: its link goes at that index's end, so it shows there in the Notes pane. With `remove` true, take its link out of that index instead; out of its last index it shows under Unsorted, and is neither archived nor deleted. A note can be in several indexes: to move one, file it in the new index, then remove it from the old. Only when the user asks. Written at once.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item": { "type": "string", "description": "The note's or index's title, as `list_notes` or `list_indexes` gives it." },
                    "index": { "type": "string", "description": "The index's title, as `list_indexes` gives it, or `top` for the top of the Notes pane." },
                    "remove": { "type": "boolean", "description": "true to take its link out of the index." },
                },
                "required": ["item", "index"],
            },
        },
        {
            "name": "edit_index",
            "description": "Change an index of the user's Todayd journal: its rows, a link a line (`- [Kotor trip](Kotor%20trip.md)`, the file's name percent-encoded), in the order the Notes pane shows them, and any other line in it. Read it first with `read_note`. Give `old` and `new` to replace one piece of text, or `content` for the whole body. A row's link names a file in `notes/`; one that names no file shows nothing. Taking a note's row out of every index leaves it in Unsorted, never deletes it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The index's title, as `list_notes` gives it; `top` for the top index, the pane's first level." },
                    "old": { "type": "string", "description": "Text of the index to replace, exactly as `read_note` gives it, and enough of it to be there only once." },
                    "new": { "type": "string", "description": "What goes in its place. Empty, or left out, takes `old` away." },
                    "content": { "type": "string", "description": "The whole new body. Used when `old` is not given." },
                },
                "required": ["title"],
            },
        },
        {
            "name": "create_index",
            "description": "Make a new index in the user's Todayd journal: a group in the Notes pane that notes and other indexes are filed in. It starts empty, linked at the end of the top index (the pane's first level) or of the index named by `within`. A title any note or index has is refused.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "The index's title: at most 60 characters, none of / \\ : * ? \" < > |." },
                    "within": { "type": "string", "description": "The title of the index to put it in, as `list_notes` gives it. Left out, the top index." },
                },
                "required": ["title"],
            },
        },
    ])
}
