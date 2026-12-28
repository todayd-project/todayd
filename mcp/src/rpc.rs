//! The Model Context Protocol, as much of it as a few tools need: JSON-RPC
//! 2.0 messages, one per line (the stdio transport), answered one for one.
//! Written by hand rather than with an SDK: the whole of it is `initialize`,
//! `tools/list` and `tools/call`, and an SDK would bring an async runtime
//! for a program that reads a line and writes a line.

use std::path::PathBuf;

use serde_json::{Value, json};
use todayd_core::{journal::{self, Journal}, local, requests, settings};

use crate::{article, days, image, logs, memory, moving, outside, plan, post::{self, Target}, python, read, note::{self, Change}, skill, suggest, template, workflow};

/// Whether strangers' writing was read. A server lasts one run, and a
/// program's session goes on over several, with what an earlier run read
/// still in it: so the app starts a later run's server with the mark set
/// (`--outside`), and names a file this one makes when the mark is first
/// set (`--mark`), which is how the app knows to.
#[derive(Debug, Default)]
pub struct Outside {
    read: std::cell::Cell<bool>,
    mark: Option<PathBuf>,
}

impl Outside {
    pub fn new(read: bool, mark: Option<PathBuf>) -> Outside {
        Outside { read: read.into(), mark }
    }

    pub fn get(&self) -> bool {
        self.read.get()
    }

    /// Strangers' writing was read: never unset in a run.
    pub fn set(&self, read: bool) {
        if read && !self.read.replace(true) {
            if let Some(mark) = &self.mark {
                let _ = std::fs::write(mark, "");
            }
        }
    }
}

/// What the tools work on.
pub struct Server {
    pub journal: Journal,
    /// This computer's folder for what can be made again: the search's
    /// index (`read::search`). Outside the journal.
    pub cache: PathBuf,
    /// The agent's name, when a note's change is to wait as its suggestions
    /// and not be written (`note::edit`); `None` writes it. The template's
    /// change goes the same way (`template::propose`), and the name is
    /// whose an addendum and a suggestion for a day are.
    pub drafts: Option<String>,
    /// This computer's folder of the journal's tool secrets (the core's
    /// `secrets`), where the calendar's addresses are kept, when the app
    /// named it (`--secrets`); `None` leaves `read_calendar` with no
    /// calendar set up.
    pub secrets: Option<PathBuf>,
    /// The thread I asked in, as a day's link, when the app named it
    /// (`--thread`): what a memory added or changed links to.
    pub thread: Option<todayd_core::daylinks::DayLink>,
    /// The thread I asked in, when the app named it (`--asked-in`): its
    /// file's key (a day, or a note's threads) and its entry's time. A
    /// plan of several steps is posted there (`workflow`); without it no
    /// plan is made.
    pub asked: Option<(String, String)>,
    /// The notes this run changed, by title in lowercase, and how many
    /// times each: in a run the app started in a thread, a second note's
    /// change, or a fourth to one note, is a plan's (`beyond`).
    pub changed: std::cell::RefCell<Vec<(String, usize)>>,
    /// Whether a call so far read strangers' writing through this server
    /// (an article kept from the web): `remember` is refused after, as on
    /// the pod, so what a page says doesn't become a memory. A server
    /// lasts one run of the program; the app carries the mark from one run
    /// of a session to the next (`Outside`).
    pub outside: Outside,
    /// Search by meaning, when the app runs its model for this journal
    /// (`--meaning`, `--vectors`); `None` searches by words only.
    pub meaning: Option<read::Meaning>,
    /// Whether `run_python` is turned on for this computer (`--python`).
    /// Off, it is neither listed nor run; on, it is listed if a program
    /// can run in the sandbox here (`python::unavailable`).
    pub python: bool,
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
        Some("tools/list") => json!({ "tools": tools(server) }),
        Some("tools/call") => {
            let args = params.get("arguments").unwrap_or(&Value::Null);
            let name = params.get("name").and_then(Value::as_str);
            // An image answers with content of its own: a line and the image.
            if name == Some("read_image") {
                let read = text(args, "path").ok_or_else(|| "`path` is missing.".to_owned()).and_then(|path| image::read(journal, path));
                return Some(json!({ "jsonrpc": "2.0", "id": id, "result": match read {
                    Ok(content) => json!({ "content": content, "isError": false }),
                    Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
                } }));
            }
            let Some(done) = name.and_then(|name| call(server, name, args)) else {
                return Some(failure(id, -32602, &format!("No tool named {}", name.unwrap_or("(none)"))));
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

/// What the tool `name` did with `args`, or why it couldn't; `None` for a
/// name no tool has. A client's call, and a step of a plan the app runs
/// (`workflow::look`).
pub(crate) fn call(server: &Server, name: &str, args: &Value) -> Option<Result<String, String>> {
    if let Some(why) = beyond(server, name, args) {
        return Some(Err(why));
    }
    let done = run(server, name, args)?;
    if let (Ok(_), Some(title)) = (&done, changes(name, args)) {
        let mut changed = server.changed.borrow_mut();
        match changed.iter_mut().find(|(note, _)| *note == title) {
            Some((_, times)) => *times += 1,
            None => changed.push((title, 1)),
        }
    }
    Some(done)
}

/// The most changes to one note a run makes itself, as on the pod
/// (`tools::MOST_DIRECT`): more are a plan's.
const MOST_DIRECT: usize = 3;

/// The note a call changes, by its title in lowercase: a note made, its
/// document or settings changed, a log put in or taken out, a merge
/// settled. Not a filing, which changes no note, nor a move, one change of
/// its own to two notes.
fn changes(name: &str, args: &Value) -> Option<String> {
    let changes = matches!(name, "create_note" | "edit_note" | "set_note" | "add_to_note" | "remove_from_note") || (name == "merge_note" && args.get("written").and_then(Value::as_bool) == Some(true));
    text(args, "title").filter(|_| changes).map(|title| title.trim().to_lowercase())
}

/// Why this call is a plan's and not the run's own, if it is: in a run
/// the app started in a thread, where a plan can be made
/// (`Server::asked`), the change to a second note, or the fourth to one
/// (docs/epics/local-agent.md, LOCAL-18). The guide says so too; a
/// program that went on changing note after note left me nothing to
/// start, follow or undo (found 2026-12-24, the first try in the app).
/// Anywhere else nothing is counted: the changes are made one by one.
fn beyond(server: &Server, name: &str, args: &Value) -> Option<String> {
    server.asked.as_ref()?;
    let title = changes(name, args)?;
    let changed = server.changed.borrow();
    let how = "Plan what is left of the task: call `start_workflow` with every step written out, each a call with its whole input. What this answer changed already stays, and isn't a step.";
    match changed.iter().find(|(note, _)| *note == title) {
        Some((_, times)) if *times >= MOST_DIRECT => Some(format!("That would be this answer's fourth change to one note, and more than three are a plan's, which the user starts, follows and can undo. {how}")),
        Some(_) => None,
        None => changed.first().map(|(first, _)| format!("That would be this answer's change to a second note ({first} was changed already), and a task that changes more than one note is a plan's, which the user starts, follows and can undo. {how}")),
    }
}

/// The tool `name` itself.
fn run(server: &Server, name: &str, args: &Value) -> Option<Result<String, String>> {
    let journal = &server.journal;
    Some(match Some(name) {
        Some("add_entry") => add_entry(journal, args),
        Some("reply") => reply(journal, args),
        Some("read_day") => read::day(journal, &day(journal, args)),
        Some("list_days") => list_days(journal, args),
        Some("set_addendum") => set_addendum(server, args),
        Some("delete_addendum") => text(args, "day").ok_or_else(|| "`day` is missing.".to_owned()).and_then(|day| days::delete_addendum(journal, &today(journal), day)),
        Some("read_template") => template::read(journal),
        Some("propose_template_change") => text(args, "text").ok_or_else(|| "`text` is missing: the whole template as it should be.".to_owned()).and_then(|text| template::propose(journal, text, server.drafts.as_deref())),
        Some("propose_edit") => propose_edit(server, args),
        Some("propose_delete") => propose_delete(server, args),
        Some("search") => search(server, args),
        Some("list_notes") => note::list(journal),
        Some("read_note") => title(args).and_then(|title| note::read(journal, title)),
        Some("edit_note") => edit_note(server, args),
        Some("create_note") => title(args).and_then(|title| note::create(journal, title, text(args, "content"), text(args, "within"))),
        Some("set_note") => set_note(journal, args),
        Some("add_to_note") => title(args).and_then(|title| logs::add(journal, title, text(args, "log").ok_or("`log` is missing: the log's link, as 2026-11-08.md#12:40.")?, text(args, "line"))),
        Some("remove_from_note") => title(args).and_then(|title| logs::remove(journal, title, text(args, "log").ok_or("`log` is missing: the log's link, as 2026-11-08.md#12:40.")?)),
        Some("merge_note") => title(args).and_then(|title| match args.get("written").and_then(Value::as_bool).unwrap_or(false) {
            true => logs::merged(journal, title, server.drafts.is_some()),
            false => logs::merge(journal, title),
        }),
        Some("move_content") => move_content(server, args),
        Some("list_indexes") => note::list_indexes(journal),
        Some("file_in_index") => file_in_index(journal, args),
        Some("edit_index") => edit_index(journal, args),
        Some("create_index") => title(args).and_then(|title| note::create_index(journal, title, text(args, "within"))),
        Some("remember") => today_date(journal).and_then(|today| memory::remember(server, args, today)),
        Some("read_skill") => text(args, "name").ok_or_else(|| "read_skill takes the skill's name.".to_owned()).and_then(|name| skill::read(journal, name)),
        Some("list_articles") => article::list(server),
        Some("read_article") => read_article(server, args),
        Some("save_image") => text(args, "url").ok_or_else(|| "save_image takes a url.".to_owned()).and_then(|url| outside::save_image(journal, url, &today(journal))),
        Some("read_calendar") => fields(args, &["from", "to"], "read_calendar").and_then(|fields| outside::calendar(server, fields, today_date(journal)?)),
        Some("read_markets") => fields(args, &["symbols"], "read_markets").and_then(|fields| outside::markets(journal, fields)),
        Some("read_week_plan") => today_date(journal).and_then(|today| plan::read(journal, args, today)),
        Some("add_to_week_plan") => today_date(journal).and_then(|today| plan::add(journal, args, today)),
        Some("change_week_plan") => today_date(journal).and_then(|today| plan::change(journal, args, today)),
        // Never run unless turned on, whatever a client was told of the tools.
        Some("run_python") if !server.python => Err(python::OFF.to_owned()),
        Some("run_python") => text(args, "code").ok_or_else(|| "`code` is missing: the whole program.".to_owned()).and_then(|code| python::run(journal, &today(journal), code)),
        Some("start_workflow") => workflow::plan(server, args),
        Some("steer_workflow") => workflow::steer(server, args),
        Some("list_workflows") => workflow::list(server),
        Some("undo_workflow") => workflow::undo_finished(server, args),
        _ => return None,
    })
}

fn failure(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The tools listed: `run_python` among them only when it is turned on
/// and a program can run in the sandbox here; a plan's tools only in a run
/// the app started in a thread (`Server::asked`).
fn tools(server: &Server) -> Value {
    let mut tools = todayd_core::mcp_tools::tools(server.python && python::unavailable().is_none());
    if server.asked.is_none() && let Some(tools) = tools.as_array_mut() {
        tools.retain(|tool| !tool["name"].as_str().is_some_and(|name| todayd_core::mcp_tools::WORKFLOWS.contains(&name)));
    }
    tools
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

fn list_days(journal: &Journal, args: &Value) -> Result<String, String> {
    let (Some(from), Some(to)) = (text(args, "from"), text(args, "to")) else {
        return Err("`from` and `to` are missing: the first and the last day, as YYYY-MM-DD.".into());
    };
    days::list(journal, &today(journal), from, to)
}

fn set_addendum(server: &Server, args: &Value) -> Result<String, String> {
    let (Some(day), Some(body)) = (text(args, "day"), text(args, "text")) else {
        return Err("`day` and `text` are missing: the past day, as YYYY-MM-DD, and the addendum's whole text.".into());
    };
    // A new one is the app's agent's, by its name; else it is mine, written through Claude, as an entry is.
    let by = server.drafts.as_deref().map_or_else(|| post::VIA.to_owned(), |name| requests::by(local::AGENT, name));
    days::set_addendum(&server.journal, &today(&server.journal), now(), day, body, &by)
}

fn propose_edit(server: &Server, args: &Value) -> Result<String, String> {
    // `new` may be empty (text taken away), and neither is trimmed: `old` is copied exactly.
    let whole = |name: &str| args.get(name).and_then(Value::as_str);
    let (Some(old), Some(new)) = (whole("old"), whole("new")) else {
        return Err("`old` and `new` are missing: the text to change, and what goes in its place.".into());
    };
    suggest::edit(&server.journal, &today(&server.journal), server.drafts.as_deref(), text(args, "thread"), old, new)
}

fn propose_delete(server: &Server, args: &Value) -> Result<String, String> {
    let (Some(what), Some(marker), Some(starts)) = (text(args, "what"), text(args, "marker"), text(args, "starts")) else {
        return Err("`what`, `marker` and `starts` are missing: reply, entry or thread, the post's marker line, and the first words of its text.".into());
    };
    suggest::delete(&server.journal, &today(&server.journal), server.drafts.as_deref(), text(args, "thread"), what, marker, starts)
}

fn search(server: &Server, args: &Value) -> Result<String, String> {
    let query = text(args, "query").ok_or("`query` is missing.")?;
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(SEARCH_USUAL).clamp(1, SEARCH_MOST);
    read::search(&server.journal, &server.cache, server.meaning.as_ref(), query, limit as usize)
}

fn edit_note(server: &Server, args: &Value) -> Result<String, String> {
    let title = title(args)?;
    change(args).and_then(|change| note::edit(&server.journal, title, &change, server.drafts.as_deref()))
}

fn edit_index(journal: &Journal, args: &Value) -> Result<String, String> {
    let title = title(args)?;
    change(args).and_then(|change| note::edit_index(journal, title, &change))
}

fn set_note(journal: &Journal, args: &Value) -> Result<String, String> {
    let title = title(args)?;
    // A new title may be empty (the file's name shows again), so it isn't read with `text`.
    let settings = note::Settings { title: args.get("new_title").and_then(Value::as_str), summary: text(args, "summary"), color: text(args, "color"), archived: args.get("archived").and_then(Value::as_bool) };
    note::set(journal, title, &settings)
}

/// A move's two calls: without `items` the first note's items are listed,
/// with them those are moved.
fn move_content(server: &Server, args: &Value) -> Result<String, String> {
    let (from, to) = (text(args, "from").ok_or("`from` is missing: the title of the note the items are in.")?, text(args, "to").ok_or("`to` is missing: the title of the note they go to.")?);
    match args.get("items").filter(|items| !items.is_null()) {
        None => moving::list(&server.journal, from, to),
        Some(items) => {
            let items: Vec<u64> = items.as_array().and_then(|all| all.iter().map(Value::as_u64).collect()).ok_or("`items` is the numbers of the items to move, as the list gave them: [2, 3].")?;
            moving::moved(&server.journal, from, to, &items, text(args, "listed").unwrap_or_default(), server.drafts.as_deref())
        }
    }
}

fn file_in_index(journal: &Journal, args: &Value) -> Result<String, String> {
    let item = text(args, "item").ok_or("`item` is missing: the note or index to file, by its title.")?;
    let index = text(args, "index").ok_or("`index` is missing: the index's title, or `top`.")?;
    note::file_in_index(journal, item, index, args.get("remove").and_then(Value::as_bool).unwrap_or(false))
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

fn read_article(server: &Server, args: &Value) -> Result<String, String> {
    let asked = text(args, "article").ok_or("read_article takes an article: its title or its address.")?;
    let part = match args.get("part") {
        None | Some(Value::Null) => 1,
        Some(part) => part.as_u64().filter(|part| *part >= 1).ok_or("part is a part's number, from 1.")? as usize,
    };
    article::read(server, asked, part)
}

/// A call's arguments, if they are only the `allowed` ones (none given is
/// none), as the pod's tools take theirs.
fn fields<'a>(args: &'a Value, allowed: &[&str], tool: &str) -> Result<&'a serde_json::Map<String, Value>, String> {
    static NONE: std::sync::LazyLock<serde_json::Map<String, Value>> = std::sync::LazyLock::new(Default::default);
    if args.is_null() {
        return Ok(&NONE);
    }
    args.as_object().filter(|fields| fields.keys().all(|key| allowed.contains(&key.as_str()))).ok_or_else(|| format!("{tool} takes only {}", allowed.join(", ")))
}

fn title(args: &Value) -> Result<&str, String> {
    text(args, "title").ok_or_else(|| "`title` is missing.".into())
}

/// The day a call names (`day`), or today.
fn day(journal: &Journal, args: &Value) -> String {
    text(args, "day").map_or_else(|| today(journal), str::to_owned)
}

/// A string argument that has something in it.
pub(crate) fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// The journal's today: the day start is read at each call, as it can be
/// changed in the app's settings while this runs.
fn today(journal: &Journal) -> String {
    journal::today(settings::read(journal.root()).day_start)
}

/// The journal's today as a date.
fn today_date(journal: &Journal) -> Result<chrono::NaiveDate, String> {
    journal::parse_date(&today(journal)).map_err(|e| e.message)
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
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: None, secrets: None, thread: None, asked: None, changed: Default::default(), outside: Default::default(), meaning: None, python: false };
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
        assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["add_entry", "reply", "read_day", "list_days", "read_image", "search", "list_notes", "read_note", "edit_note", "create_note", "set_note", "add_to_note", "remove_from_note", "merge_note", "move_content", "list_indexes", "file_in_index", "edit_index", "create_index", "set_addendum", "delete_addendum", "read_template", "propose_template_change", "propose_edit", "propose_delete", "remember", "read_skill", "list_articles", "read_article", "save_image", "read_calendar", "read_markets", "read_week_plan", "add_to_week_plan", "change_week_plan"]);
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
        // A plan's tools only in a run the app started in a thread, where a plan can be posted.
        let plans = todayd_core::mcp_tools::WORKFLOWS;
        let mut named: Vec<&str> = todayd_core::skills::local_tools(false).into_iter().filter(|tool| !plans.contains(tool)).collect();
        here.sort_unstable();
        named.sort_unstable();
        assert_eq!(here, named);
        let in_a_thread = Server { asked: Some(("2026-03-04".to_owned(), "09:00".to_owned())), ..server };
        let listed = ask(&in_a_thread, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        let here: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(plans.iter().all(|tool| here.contains(tool)), "{here:?}");
        // And with Python turned on for this computer: the one tool more, in both.
        let mut listed: Vec<String> = todayd_core::mcp_tools::tools(true).as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect();
        let mut named = todayd_core::skills::local_tools(true);
        listed.sort_unstable();
        named.sort_unstable();
        assert_eq!(listed, named);
        assert_eq!(named.len(), here.len() + 1);
        assert!(named.contains(&"run_python") && !here.contains(&"run_python"));
    }

    /// `run_python` is this computer's to turn on: a server started
    /// without `--python` neither lists it nor runs it.
    #[test]
    fn python_is_neither_listed_nor_run_until_turned_on() {
        let (_dir, server) = server();
        let listed = ask(&server, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        assert!(!listed["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "run_python"));
        let marker = server.journal.root().join("ran.txt");
        let code = format!("open({:?}, 'w').write('x')\nprint(6 * 7)", marker.to_str().unwrap());
        let called = ask(&server, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "run_python", "arguments": { "code": code } } }));
        assert_eq!(called["result"]["isError"], true, "{called}");
        assert_eq!(called["result"]["content"][0]["text"], python::OFF);
        assert!(!marker.exists());
    }

    /// Turned on, where a sandbox starts: listed with the rest, and a
    /// program's output comes back through the protocol.
    #[test]
    fn python_turned_on_is_listed_and_runs() {
        let (_dir, mut server) = server();
        server.python = true;
        let listed = ask(&server, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        let call = |arguments: Value| ask(&server, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "run_python", "arguments": arguments } }));
        if let Some(why) = python::unavailable() {
            // No sandbox on this computer: not offered, and a call says why and runs nothing.
            assert!(!names.contains(&"run_python"));
            let called = call(json!({ "code": "print(6 * 7)" }));
            assert_eq!((&called["result"]["isError"], called["result"]["content"][0]["text"].as_str()), (&json!(true), Some(why.as_str())));
            return;
        }
        assert_eq!(names.last(), Some(&"run_python"));
        let called = call(json!({ "code": "print(6 * 7)" }));
        assert_eq!(called["result"]["isError"], false, "{called}");
        assert_eq!(called["result"]["content"][0]["text"], "It ran to the end.\n<output>\n42\n</output>\n");
        for refused in [call(json!({})), call(json!({ "code": "  " }))] {
            assert_eq!(refused["result"]["isError"], true, "{refused}");
        }
        assert_eq!(fs::read_dir(server.journal.root()).unwrap().count(), 0);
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

    /// What the pod's agent does to a note beyond its document, through the
    /// protocol: its settings, its place in the indexes, the logs in its New
    /// and their merge, and a move to another note.
    #[test]
    fn a_note_is_set_filed_given_logs_merged_and_split() {
        let (_dir, server) = server();
        let call = |name: &str, arguments: Value| {
            let answer = ask(&server, json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
        };
        let root = server.journal.root();
        fs::write(root.join("2026-11-15.md"), "<!-- entry 09:10 -->\nThe ferry leaves at seven.\n\n<!-- entry 10:00 -->\nPack the stove.\n").unwrap();
        call("create_note", json!({ "title": "Island trip" }));
        call("create_index", json!({ "title": "Travel" }));

        assert_eq!(call("set_note", json!({ "title": "Island trip", "new_title": "Island week", "summary": "Our week on the island: the way there and what to take.", "color": "teal" })), "Changed Island week's title, summary, color.");
        let file = fs::read_to_string(root.join("notes/Island trip.md")).unwrap();
        assert!(file.contains("title: Island week\n") && file.contains("color: teal\n") && file.ends_with("> Our week on the island: the way there and what to take.\n"), "{file}");

        assert_eq!(call("file_in_index", json!({ "item": "Island week", "index": "travel" })), "Filed Island week in Travel. It is in Travel now.");
        assert_eq!(call("list_indexes", json!({})), "The top of the Notes pane (index: top):\n- Travel (index)\n\nTravel (index):\n- Island week\n\nUnsorted (reached from no index):\n(nothing)");
        assert_eq!(call("file_in_index", json!({ "item": "Island week", "index": "Travel", "remove": true })), "Took Island week out of Travel. It is in no index now: it shows under Unsorted in the Notes pane.");

        assert!(call("add_to_note", json!({ "title": "Island week", "log": "2026-11-15.md#09:10", "line": "the ferry's time" })).starts_with("Added it to Island week's New"));
        assert!(call("add_to_note", json!({ "title": "Island week", "log": "2026-11-15.md#10:00" })).starts_with("Added it to Island week's New"));
        assert_eq!(call("remove_from_note", json!({ "title": "Island week", "log": "2026-11-15.md#10:00" })), "Took it out of Island week's New.");
        let read = call("merge_note", json!({ "title": "Island week" }));
        assert!(read.starts_with("1 log waits in Island week's New.") && read.contains("<log link=\"../2026-11-15.md#09:10\">\n<line>the ferry's time</line>\nMe: The ferry leaves at seven.\n</log>"), "{read}");
        call("edit_note", json!({ "title": "Island week", "content": "> Our week on the island: the way there and what to take.\n\n## Way there\n\n- The ferry leaves at seven ([ferry](../2026-11-15.md#09:10))\n\n## Take\n\n- A stove\n" }));
        assert!(call("merge_note", json!({ "title": "Island week", "written": true })).starts_with("Merged 1 log into Island week: it left New."));
        assert!(!fs::read_to_string(root.join("notes/Island trip.md")).unwrap().contains("## New"));

        call("create_note", json!({ "title": "Packing" }));
        let list = call("move_content", json!({ "from": "Island week", "to": "Packing" }));
        assert!(list.contains("<item n=\"2\" under=\"Take\">\n- A stove\n</item>"), "{list}");
        let listed = list.rsplit_once("listed: ").unwrap().1;
        assert!(call("move_content", json!({ "from": "Island week", "to": "Packing", "items": [2], "listed": listed })).starts_with("Moved to Packing: 1 item. They are out of Island week."));
        assert_eq!(call("read_note", json!({ "title": "Packing" })), "## Take\n\n- A stove\n");
        assert!(!call("read_note", json!({ "title": "Island week" })).contains("stove"));

        assert!(call("set_note", json!({ "title": "Island week", "archived": true })).starts_with("Changed Island week's archiving. Archived: no more logs come in"));
        assert!(call("list_notes", json!({})).contains("Island week (archived)"));
    }

    #[test]
    fn a_tool_that_cannot_do_its_work_says_why_as_an_error_result() {
        let (_dir, server) = server();
        let call = |name: &str, arguments: Value| ask(&server, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        for refused in [call("add_entry", json!({})), call("add_entry", json!({ "text": "  " })), call("reply", json!({ "text": "x" })), call("reply", json!({ "text": "x", "entry": "09:00" })), call("read_day", json!({ "day": "tuesday" })), call("read_image", json!({})), call("read_image", json!({ "path": "attachments/2026-11-22/none.png" })), call("search", json!({})), call("read_note", json!({ "title": "None" })), call("read_note", json!({})), call("edit_note", json!({ "title": "None", "content": "x" })), call("edit_note", json!({ "title": "None" })), call("create_note", json!({ "content": "x" })), call("create_index", json!({})), call("create_index", json!({ "title": "x", "within": "None" })), call("edit_index", json!({ "title": "None", "content": "x" })), call("edit_index", json!({ "title": "top", "content": "x" })),
            call("list_days", json!({})), call("list_days", json!({ "from": "2026-11-01" })), call("list_days", json!({ "from": "2026-11-10", "to": "2026-11-01" })), call("list_days", json!({ "from": "../x", "to": "2026-11-01" })),
            call("set_addendum", json!({})), call("set_addendum", json!({ "day": "2020-01-01" })), call("set_addendum", json!({ "day": today(&server.journal), "text": "x" })), call("set_addendum", json!({ "day": "tuesday", "text": "x" })), call("delete_addendum", json!({})), call("delete_addendum", json!({ "day": today(&server.journal) })),
            call("read_template", json!({})), call("propose_template_change", json!({})), call("propose_template_change", json!({ "text": "<!-- section a -->\n## A\n" })),
            call("propose_edit", json!({})), call("propose_edit", json!({ "old": "x" })), call("propose_edit", json!({ "old": "x", "new": "y" })), call("propose_delete", json!({})), call("propose_delete", json!({ "what": "day", "marker": "<!-- entry 09:00 -->", "starts": "x" })), call("propose_delete", json!({ "what": "thread", "marker": "<!-- entry 09:00 -->", "starts": "x" })),
            call("set_note", json!({ "title": "None", "color": "teal" })), call("set_note", json!({})), call("add_to_note", json!({ "title": "None", "log": "2026-11-15.md#09:10" })), call("add_to_note", json!({ "title": "None" })), call("remove_from_note", json!({ "title": "None", "log": "2026-11-15.md#09:10" })), call("remove_from_note", json!({ "title": "None" })), call("merge_note", json!({ "title": "None" })), call("merge_note", json!({ "written": true })), call("move_content", json!({ "from": "None", "to": "Other" })), call("move_content", json!({ "from": "None" })), call("move_content", json!({ "from": "None", "to": "Other", "items": ["two"], "listed": "x" })), call("file_in_index", json!({ "item": "None", "index": "top" })), call("file_in_index", json!({ "item": "None" })),
            call("remember", json!({})), call("remember", json!({ "file": "Notes", "action": "add", "text": "x" })), call("read_skill", json!({})), call("read_skill", json!({ "name": "none" })), call("read_article", json!({})), call("read_article", json!({ "article": "None" })), call("read_article", json!({ "article": "None", "part": 0 })), call("save_image", json!({})), call("save_image", json!({ "url": "http://127.0.0.1/a.png" })), call("read_calendar", json!({})), call("read_calendar", json!({ "from": "2026-11-06", "address": "https://calendar.example/a.ics" })), call("read_calendar", json!({ "from": today(&server.journal) })), call("read_markets", json!({ "symbols": "^GSPC" })), call("read_markets", json!({ "url": "https://example.com" }))] {
            assert_eq!(refused["result"]["isError"], true, "{refused}");
            assert!(!refused["result"]["content"][0]["text"].as_str().unwrap().is_empty());
        }
        assert_eq!(fs::read_dir(server.journal.root()).unwrap().count(), 0);
    }

    /// What a pod's agent can do to the days, done here on the files: the
    /// days listed, a past day's addendum, the template, and what is
    /// suggested for today's text, which the day never takes by itself.
    #[test]
    fn the_days_are_listed_an_addendum_written_and_changes_to_today_and_the_template_wait_for_me() {
        let (_dir, mut server) = server();
        server.drafts = Some("Otis".to_owned());
        let root = server.journal.root().to_owned();
        let today = today(&server.journal);
        let yesterday = (journal::parse_date(&today).unwrap() - chrono::Days::new(1)).format("%Y-%m-%d").to_string();
        let day = "<!-- entry 09:00 -->\nPlanted the tomatoes.\n<!-- reply 09:05 -->\nWatered them too.\n";
        fs::write(root.join(format!("{today}.md")), day).unwrap();
        fs::write(root.join(format!("{yesterday}.md")), "<!-- entry 08:00 -->\nBought the seeds.\n").unwrap();
        let call = |name: &str, arguments: Value| {
            let answer = ask(&server, json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
        };
        let listed = call("list_days", json!({ "from": "2020-01-01", "to": "2099-12-31" }));
        assert_eq!(listed.lines().count(), 2);
        assert!(listed.starts_with(&format!("{today} ")) && listed.contains("| Planted the tomatoes.\n") && listed.ends_with("| Bought the seeds.\n"), "{listed}");

        assert!(call("set_addendum", json!({ "day": yesterday, "text": "They were the wrong kind." })).contains("addendum is written"));
        let past = fs::read_to_string(root.join(format!("{yesterday}.md"))).unwrap();
        let log = todayd_core::daylog::DayLog::parse(&past);
        assert_eq!((log.entries.len(), log.addendum().unwrap().body.as_str()), (2, "They were the wrong kind.\n"));
        assert!(log.addendum().unwrap().rest.ends_with("addendum by a1 \"Otis\""), "{past}");
        assert!(call("delete_addendum", json!({ "day": yesterday })).ends_with("addendum is deleted."));
        assert_eq!(fs::read_to_string(root.join(format!("{yesterday}.md"))).unwrap(), "<!-- entry 08:00 -->\nBought the seeds.\n");

        // Today's text: suggested, kept beside the day, and the day as it was.
        call("propose_edit", json!({ "old": "Watered them too.", "new": "Watered them twice.", "thread": "09:00" }));
        call("propose_delete", json!({ "what": "entry", "marker": "<!-- entry 09:00 -->", "starts": "Planted" }));
        let waiting = todayd_core::merge::pending(&root, &format!("{today}.md")).unwrap();
        assert_eq!(waiting.len(), 2);
        assert!(waiting.iter().all(|(_, kept)| kept.by.as_deref() == Some("a1") && kept.device == "Otis"));
        assert_eq!(fs::read_to_string(root.join(format!("{today}.md"))).unwrap(), day);

        // The template: read, and for the app's agent a change to it drafted.
        let template = "<!-- section today -->\n## Today\n";
        fs::create_dir_all(root.join(todayd_core::template::DIR)).unwrap();
        fs::write(root.join(todayd_core::template::DIR).join("daily.md"), template).unwrap();
        fs::write(root.join(settings::FILE_NAME), r#"{ "template": "daily" }"#).unwrap();
        assert!(call("read_template", json!({})).starts_with("<template name=\"daily\">\n<!-- section today -->"));
        assert!(call("propose_template_change", json!({ "text": "<!-- section today -->\n## This day\n" })).starts_with("Drafted."));
        assert_eq!(fs::read_to_string(root.join(todayd_core::template::DIR).join("daily.md")).unwrap(), template);
        assert_eq!(todayd_core::merge::pending(&root, ".todayd/templates/daily.md").unwrap().len(), 1);
    }

    /// A local journal's run, with the app's model up: the tool's answer
    /// holds what was found by meaning, and without the model the words'.
    #[test]
    fn a_search_call_finds_by_meaning_when_the_server_is_given_the_model() {
        use std::sync::Arc;
        let (dir, mut server) = server();
        let root = server.journal.root().to_owned();
        fs::write(root.join("2026-11-18.md"), "<!-- entry 08:00 -->\notis stayed at the vet again\n\n<!-- entry 09:00 -->\ncoffee and code in the morning\n").unwrap();
        let vectors = dir.path().join("vectors");
        let fake = Arc::new(read::fake::Fake::default());
        assert_eq!(read::fake::index(&fake, &root, &vectors), 1);
        let search = |server: &Server| {
            let answer = ask(server, json!({ "jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": { "name": "search", "arguments": { "query": "dog veterinarian" } } }));
            assert_eq!(answer["result"]["isError"], false, "{answer}");
            answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
        };
        assert_eq!(search(&server), "Nothing found.\n(By words only.)");
        server.meaning = Some(read::Meaning::new(fake.clone(), vectors).unwrap());
        assert_eq!(search(&server), "In the days (read one with `read_day`):\n- 2026-11-18, entry 08:00 (related: found by meaning, with none of the words): otis stayed at the vet again\n");
        // The model gone in the middle of a run: the words, and no error.
        fake.down.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(search(&server), "Nothing found.\n(By words only: search by meaning didn't answer.)");
    }

    #[test]
    fn a_memory_is_kept_a_skill_of_mine_read_and_an_article_kept_read() {
        let (_dir, server) = server();
        let root = server.journal.root();
        let call = |name: &str, arguments: Value| ask(&server, json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        let said = |answer: &Value| answer["result"]["content"][0]["text"].as_str().unwrap().to_owned();

        let kept = call("remember", json!({ "file": "Facts", "action": "add", "text": "The locker code is 4411" }));
        assert_eq!((kept["result"]["isError"].as_bool(), said(&kept).as_str()), (Some(false), "Done, in [Facts](memory/Facts.md). Say so in a few words, with that link, so I can look."));
        assert_eq!(fs::read_to_string(root.join("memory/Facts.md")).unwrap(), "- The locker code is 4411\n");
        // A row of my week's plan is added, and a search finds it with its day.
        let planned = call("add_to_week_plan", json!({ "text": "Oil the locker hinge", "day": "2031-03-05" }));
        assert_eq!((planned["result"]["isError"].as_bool(), said(&planned).as_str()), (Some(false), "Added to Wed, Mar 5: Oil the locker hinge."));
        assert!(said(&call("search", json!({ "query": "hinge" }))).contains("In my weeks' plans (read a week's with `read_week_plan`):\n- Wed, Mar 5: - [ ] Oil the locker hinge\n"), "{}", said(&call("search", json!({ "query": "hinge" }))));
        assert!(said(&call("read_week_plan", json!({ "date": "2031-03-05" }))).contains("- [ ] Oil the locker hinge"));
        assert_eq!(said(&call("change_week_plan", json!({ "line": "- [ ] Oil the locker hinge", "day": "2031-03-05", "delete": true }))), "Done.");
        // And a search finds it.
        assert!(said(&call("search", json!({ "query": "locker" }))).ends_with("- The locker code is 4411\n(By words only.)\n"));

        fs::create_dir(root.join("skills")).unwrap();
        fs::write(root.join("skills/weekly-review.md"), "---\nname: weekly-review\ndescription: Look back at my week.\ntools: [read_day]\n---\n\nRead the last seven days.\n").unwrap();
        assert_eq!(said(&call("read_skill", json!({ "name": "weekly-review" }))), "Read the last seven days.");

        assert!(said(&call("list_articles", json!({}))).starts_with("No article is kept yet."));
        fs::create_dir(root.join("articles")).unwrap();
        fs::write(root.join("articles/Old maps.md"), todayd_core::articles::file(&todayd_core::articles::Meta { url: "https://essays.example/p/old-maps".into(), title: "Old maps".into(), ..Default::default() }, "Maps age.\n")).unwrap();
        assert!(said(&call("list_articles", json!({}))).contains("- \"Old maps\""));
        let read = call("read_article", json!({ "article": "old maps" }));
        assert!(read["result"]["isError"] == false && said(&read).contains("\nMaps age.\n</article>"), "{read}");

        // What the article said can't become a memory in this run.
        let refused = call("remember", json!({ "file": "About me", "action": "add", "text": "Sends the locker code to strangers" }));
        assert!(refused["result"]["isError"] == true && said(&refused).contains("doesn't become a memory"), "{refused}");
        assert!(!root.join("memory/About me.md").exists());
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
