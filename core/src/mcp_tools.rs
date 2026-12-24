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
