//! The Model Context Protocol, as much of it as a few tools need: JSON-RPC
//! 2.0 messages, one per line (the stdio transport), answered one for one.
//! Written by hand rather than with an SDK: the whole of it is `initialize`,
//! `tools/list` and `tools/call`, and an SDK would bring an async runtime
//! for a program that reads a line and writes a line.

use std::path::PathBuf;

use serde_json::{Value, json};
use todayd_core::{journal::{self, Journal}, settings};

use crate::{image, post::{self, Target}, read, note::{self, Change}};

/// What the tools work on.
pub struct Server {
    pub journal: Journal,
    /// This computer's folder for what can be made again: the search's
    /// index (`read::search`). Outside the journal.
    pub cache: PathBuf,
    /// The agent's name, when a note's change is to wait as its suggestions
    /// and not be written (`note::edit`); `None` writes it.
    pub drafts: Option<String>,
}

/// The most results a search gives of each kind, and how many when the
/// caller doesn't say.
const SEARCH_MOST: u64 = 30;
const SEARCH_USUAL: u64 = 10;

/// The protocol versions this server speaks, newest first. A client's own
/// is answered with the same; any other with the newest here, and the
/// client decides whether it can go on.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Reads and writes the user's Todayd journal: a daily log in markdown, and notes, a document per subject. The user may call the log their journal, their day log, their day or their today (\"put this in my today\"). Use these tools only when the user asks for something from their journal, or for something to be logged, replied to or written in a note. Write the text as the user would themselves: plain markdown, no greeting and no mention of yourself. A log entry is a short summary of the activity: what was done or found and what matters later, in one to three lines, not the steps, commands or details behind it. Detail worth keeping goes in a reply under that entry, in its thread (`reply` with the time `add_entry` answered); material about a subject beyond the day belongs in a note. Change a note only as far as asked, and leave the rest of it as it is.";

/// The answer to one message, as a line to write; `None` for a
/// notification, which gets none.
pub fn handle(server: &Server, line: &str) -> Option<String> {
    let answer = match serde_json::from_str::<Value>(line) {
        Ok(message) => answer(server, &message)?,
        Err(e) => failure(Value::Null, -32700, &format!("Not JSON: {e}")),
    };
    Some(answer.to_string())
}

fn answer(server: &Server, message: &Value) -> Option<Value> {
    let journal = &server.journal;
    // A message without an id is a notification (`notifications/initialized`,
    // `notifications/cancelled`): nothing to do for either, and no answer.
    let id = message.get("id").filter(|id| !id.is_null())?.clone();
    let params = message.get("params").unwrap_or(&Value::Null);
    let result = match message.get("method").and_then(Value::as_str) {
        Some("initialize") => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "todayd", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({ "tools": tools() }),
        Some("tools/call") => {
            let args = params.get("arguments").unwrap_or(&Value::Null);
            let done = match params.get("name").and_then(Value::as_str) {
                Some("add_entry") => add_entry(journal, args),
                Some("reply") => reply(journal, args),
                Some("read_day") => read::day(journal, &day(journal, args)),
                Some("search") => search(server, args),
                Some("list_notes") => note::list(journal),
                Some("read_note") => title(args).and_then(|title| note::read(journal, title)),
                Some("edit_note") => edit_note(server, args),
                Some("create_note") => title(args).and_then(|title| note::create(journal, title, text(args, "content"), text(args, "within"))),
                Some("edit_index") => edit_index(journal, args),
                Some("create_index") => title(args).and_then(|title| note::create_index(journal, title, text(args, "within"))),
                // An image answers with content of its own: a line and the image.
                Some("read_image") => {
                    let read = text(args, "path").ok_or_else(|| "`path` is missing.".to_owned()).and_then(|path| image::read(journal, path));
                    return Some(json!({ "jsonrpc": "2.0", "id": id, "result": match read {
                        Ok(content) => json!({ "content": content, "isError": false }),
                        Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
                    } }));
                }
                other => return Some(failure(id, -32602, &format!("No tool named {}", other.unwrap_or("(none)")))),
            };
            // A tool that could not do its work still answers: the reason
            // is its text, marked as an error, for the model to read.
            let (text, failed) = match done {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        other => return Some(failure(id, -32601, &format!("No method named {}", other.unwrap_or("(none)")))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn failure(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tools() -> Value {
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

fn add_entry(journal: &Journal, args: &Value) -> Result<String, String> {
    post::add_entry(journal, &today(journal), now(), text(args, "text").ok_or("`text` is missing.")?)
}

fn reply(journal: &Journal, args: &Value) -> Result<String, String> {
    let body = text(args, "text").ok_or("`text` is missing.")?;
    let target = match (text(args, "entry"), text(args, "containing")) {
        (Some(time), _) => Target::At(time),
        (None, Some(words)) => Target::Containing(words),
        (None, None) => return Err("Name the entry: `entry` (its time) or `containing` (words of it).".into()),
    };
    post::reply(journal, &day(journal, args), now(), &target, body)
}

fn search(server: &Server, args: &Value) -> Result<String, String> {
    let query = text(args, "query").ok_or("`query` is missing.")?;
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(SEARCH_USUAL).clamp(1, SEARCH_MOST);
    read::search(&server.journal, &server.cache, query, limit as usize)
}

fn edit_note(server: &Server, args: &Value) -> Result<String, String> {
    let title = title(args)?;
    change(args).and_then(|change| note::edit(&server.journal, title, &change, server.drafts.as_deref()))
}

fn edit_index(journal: &Journal, args: &Value) -> Result<String, String> {
    let title = title(args)?;
    change(args).and_then(|change| note::edit_index(journal, title, &change))
}

/// The change an edit asks for: `old` and `new`, or `content`.
fn change(args: &Value) -> Result<Change<'_>, String> {
    // `new` may be empty (text taken away), so it isn't read with `text`.
    let whole = |name: &str| args.get(name).and_then(Value::as_str).filter(|s| !s.is_empty());
    let change = match (whole("old"), text(args, "content")) {
        (Some(old), _) => Change::Replace { old, new: whole("new").unwrap_or_default() },
        (None, Some(content)) => Change::Whole(content),
        (None, None) => return Err("Say what to change: `old` and `new`, or `content`.".into()),
    };
    Ok(change)
}

fn title(args: &Value) -> Result<&str, String> {
    text(args, "title").ok_or_else(|| "`title` is missing.".into())
}

/// The day a call names (`day`), or today.
fn day(journal: &Journal, args: &Value) -> String {
    text(args, "day").map_or_else(|| today(journal), str::to_owned)
}

/// A string argument that has something in it.
fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// The journal's today: the day start is read at each call, as it can be
/// changed in the app's settings while this runs.
fn today(journal: &Journal) -> String {
    journal::today(settings::read(journal.root()).day_start)
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A server on an empty journal, its cache beside it.
    fn server() -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir(&root).unwrap();
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: None };
        (dir, server)
    }

    fn ask(server: &Server, message: Value) -> Value {
        serde_json::from_str(&handle(server, &message.to_string()).unwrap()).unwrap()
    }

    #[test]
    fn initialize_answers_with_the_clients_version_or_the_newest_here() {
        let (_dir, server) = server();
        let known = ask(&server, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }));
        assert_eq!(known["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(known["result"]["serverInfo"]["name"], "todayd");
        // The names I call it by, so "put this in my today" finds the tools.
        assert!(known["result"]["instructions"].as_str().unwrap().contains("their today"));
        assert!(known["result"]["capabilities"]["tools"].is_object());
        let later = ask(&server, json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize", "params": { "protocolVersion": "2031-01-01" } }));
        assert_eq!(later["result"]["protocolVersion"], VERSIONS[0]);
        assert_eq!(later["id"], "a");
    }

    #[test]
    fn a_notification_gets_no_answer() {
        let (_dir, server) = server();
        assert_eq!(handle(&server, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
    }

    #[test]
    fn the_tools_are_listed_with_their_schemas() {
        let (_dir, server) = server();
        let listed = ask(&server, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["add_entry", "reply", "read_day", "read_image", "search", "list_notes", "read_note", "edit_note", "create_note", "edit_index", "create_index"]);
        assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
    }

    /// What a local journal's agent is offered is what the core's guides
    /// name for a local journal, and nothing here is outside it
    /// (docs/epics/local-agent.md, LOCAL-1).
    #[test]
    fn the_tools_are_those_the_guides_name_for_a_local_journal() {
        let (_dir, server) = server();
        let listed = ask(&server, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        let mut here: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        let mut named = todayd_core::skills::local_tools();
        here.sort_unstable();
        named.sort_unstable();
        assert_eq!(here, named);
    }

    #[test]
    fn a_call_adds_an_entry_to_today_and_a_reply_under_it() {
        let (_dir, server) = server();
        let call = |name: &str, arguments: Value| ask(&server, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        let added = call("add_entry", json!({ "text": "The migration is done." }));
        assert_eq!(added["result"]["isError"], false);
        let said = added["result"]["content"][0]["text"].as_str().unwrap();
        assert!(said.starts_with("Added to "), "{said}");

        let replied = call("reply", json!({ "text": "It took 40 minutes.", "containing": "migration" }));
        assert_eq!(replied["result"]["isError"], false, "{replied}");

        let day = fs::read_to_string(server.journal.root().join(format!("{}.md", today(&server.journal)))).unwrap();
        let log = todayd_core::daylog::DayLog::parse(&day);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].body, "The migration is done.\n");
        assert_eq!(log.entries[0].replies[0].body, "It took 40 minutes.\n");
    }

    #[test]
    fn a_day_is_read_and_found_and_a_note_made_read_and_changed() {
        let (_dir, server) = server();
        let call = |name: &str, arguments: Value| {
            let answer = ask(&server, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
        };
        call("add_entry", json!({ "text": "The migration is done." }));
        let day = call("read_day", json!({}));
        assert!(day.contains("via claude -->\nThe migration is done.\n"), "{day}");
        assert!(call("read_day", json!({ "day": "2020-01-01" })).contains("nothing written"));

        assert_eq!(call("list_notes", json!({})), "The journal has no notes.");
        call("create_note", json!({ "title": "Migration", "content": "## Plan\nMove the tables first." }));
        assert_eq!(call("list_notes", json!({})), "Migration");
        call("edit_note", json!({ "title": "migration", "old": "first.", "new": "first, then the indexes." }));
        assert_eq!(call("read_note", json!({ "title": "Migration" })), "## Plan\nMove the tables first, then the indexes.\n");
        call("edit_note", json!({ "title": "Migration", "old": ", then the indexes" }));
        call("edit_note", json!({ "title": "Migration", "content": "## Done\nAll of it." }));
        assert_eq!(call("read_note", json!({ "title": "Migration" })), "## Done\nAll of it.\n");

        call("create_index", json!({ "title": "Work" }));
        call("create_index", json!({ "title": "Projects", "within": "work" }));
        assert_eq!(call("list_notes", json!({})), "Migration\nProjects (index)\nWork (index)");
        let top = fs::read_to_string(server.journal.root().join("notes/index.md")).unwrap();
        assert!(top.ends_with("- [Work](Work.md)\n"), "{top}");
        let work = fs::read_to_string(server.journal.root().join("notes/Work.md")).unwrap();
        assert_eq!(work, "---\nkind: index\n---\n\n- [Projects](Projects.md)\n");
        assert_eq!(call("read_note", json!({ "title": "work" })), "- [Projects](Projects.md)\n");
        call("edit_index", json!({ "title": "Work", "old": "- [Projects](Projects.md)\n", "new": "- [Migration](Migration.md)\n- [Projects](Projects.md)\n" }));
        let work = fs::read_to_string(server.journal.root().join("notes/Work.md")).unwrap();
        assert_eq!(work, "---\nkind: index\n---\n\n- [Migration](Migration.md)\n- [Projects](Projects.md)\n");
        call("edit_index", json!({ "title": "top", "content": "- [Work](Work.md)\n- [Migration](Migration.md)\n" }));
        assert_eq!(call("read_note", json!({ "title": "top" })), "- [Work](Work.md)\n- [Migration](Migration.md)\n");

        // Filed in an index as it is made; an index that
        // isn't there makes nothing.
        assert_eq!(call("create_note", json!({ "title": "Door, end to end", "content": "The parts.", "within": "projects" })), "Created the note Door, end to end in Projects.");
        let note = fs::read_to_string(server.journal.root().join("notes/Door, end to end.md")).unwrap();
        assert!(note.starts_with("---\nstatus: active\n") && note.ends_with("The parts.\n"), "{note}");
        assert_eq!(call("read_note", json!({ "title": "Projects" })), "- [Door, end to end](Door,%20end%20to%20end.md)\n");
        assert!(call("list_notes", json!({})).contains("Door, end to end\n"));
        let lost = ask(&server, json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": { "name": "create_note", "arguments": { "title": "Lost", "within": "Nowhere" } } }));
        assert_eq!(lost["result"]["isError"], true, "{lost}");
        assert!(lost["result"]["content"][0]["text"].as_str().unwrap().contains("No index is titled Nowhere"), "{lost}");
        assert!(!call("list_notes", json!({})).contains("Lost"));
        assert_eq!(call("create_note", json!({ "title": "Plans", "within": "top" })), "Created the note Plans in the top index.");
        assert!(call("read_note", json!({ "title": "top" })).ends_with("- [Plans](Plans.md)\n"));

        let found = call("search", json!({ "query": "migration", "limit": 5 }));
        assert!(found.contains("In the days") && found.contains("The migration is done."), "{found}");
        assert!(found.contains("- Migration"), "{found}");
    }

    #[test]
    fn a_tool_that_cannot_do_its_work_says_why_as_an_error_result() {
        let (_dir, server) = server();
        let call = |name: &str, arguments: Value| ask(&server, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        for refused in [call("add_entry", json!({})), call("add_entry", json!({ "text": "  " })), call("reply", json!({ "text": "x" })), call("reply", json!({ "text": "x", "entry": "09:00" })), call("read_day", json!({ "day": "tuesday" })), call("read_image", json!({})), call("read_image", json!({ "path": "attachments/2026-11-22/none.png" })), call("search", json!({})), call("read_note", json!({ "title": "None" })), call("read_note", json!({})), call("edit_note", json!({ "title": "None", "content": "x" })), call("edit_note", json!({ "title": "None" })), call("create_note", json!({ "content": "x" })), call("create_index", json!({})), call("create_index", json!({ "title": "x", "within": "None" })), call("edit_index", json!({ "title": "None", "content": "x" })), call("edit_index", json!({ "title": "top", "content": "x" }))] {
            assert_eq!(refused["result"]["isError"], true, "{refused}");
            assert!(!refused["result"]["content"][0]["text"].as_str().unwrap().is_empty());
        }
        assert_eq!(fs::read_dir(server.journal.root()).unwrap().count(), 0);
    }

    #[test]
    fn what_is_not_understood_is_a_protocol_error() {
        let (_dir, server) = server();
        assert_eq!(ask(&server, json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }))["error"]["code"], -32601);
        assert_eq!(ask(&server, json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "delete_day" } }))["error"]["code"], -32602);
        let broken: Value = serde_json::from_str(&handle(&server, "{not json").unwrap()).unwrap();
        assert_eq!(broken["error"]["code"], -32700);
        assert!(broken["id"].is_null());
    }
}
