//! `todayd-mcp`: lets an MCP client (Claude Code) read and write a journal
//! (docs/areas/mcp.md): read a day and its images, add an entry or a reply to it, read,
//! change, make, merge and file notes, and search. The client starts it and talks to
//! it over stdin and stdout; it opens no port. A day only ever gets text
//! added; a note's document is changed as asked.
//!
//! What a pod's agent can also do to the days is here for a local
//! journal's (docs/epics/local-agent.md): the days written in a stretch,
//! my daily template read and changed, and a change to my text on today
//! or a deletion there, which is never written: it waits beside the day
//! as a suggestion I approve in the app. One thing of a day is written
//! over at my word, as the pod's agent does it: a past day's addendum, the
//! thread at its end, whose text is replaced or whose thread is deleted.
//!
//! And what a local journal's agent has of the pod's agent's abilities
//! beyond those (docs/epics/local-agent.md): its memory of me
//! (`remember`), the skills I wrote (`read_skill`), the articles I kept
//! (`list_articles`, `read_article`), an image from the web for a post
//! (`save_image`), my calendar and the markets (`read_calendar`,
//! `read_markets`), and my week's plan (`read_week_plan`,
//! `add_to_week_plan`, `change_week_plan`: plan.rs). An image, the
//! calendar and the markets reach the network, by the core's code for
//! each (src/outside.rs); nothing else here does.
//!
//! ```text
//! todayd-mcp --journal <folder> [--drafts <the agent's name>] [--secrets <folder>] [--thread <day>.md#<time>]
//!            [--asked-in <the thread's file>#<time>]
//!            [--meaning <the model's address> --vectors <folder>] [--python]
//! ```
//!
//! With `--drafts`, which the app gives for a local journal's agent
//! (docs/epics/local-agent.md, LOCAL-5), a change to a note isn't written:
//! it waits as that agent's suggestions, to approve or reject on the
//! note's page, as a pod's agent's change does. Without it a change is
//! written at once, as an agent in a project of mine is asked to. The
//! daily template's change goes the same two ways.
//!
//! The app gives two more for a local journal's agent. `--secrets` names
//! this computer's folder of the journal's tool secrets (the core's
//! `secrets`), where the calendar's addresses are kept, outside the
//! journal: with it `read_calendar` reads my calendars as a day's calendar
//! section does; without it the tool says no calendar is set up.
//! `--thread` is the thread I asked in, as a day's link
//! (`2026-11-05.md#09:12`): a memory `remember` adds or changes links to it.
//! `--asked-in` names it too, under a note as well, by its file's key and
//! its entry's time (`2026-11-05#09:12`): a plan of several steps
//! (`start_workflow`) is posted there, and without it none is made
//! (`workflow`).
//!
//! With `--meaning` and `--vectors`, which the app gives while it runs its
//! embedding model for a local journal (`src-tauri/src/meaning.rs`), `search`
//! finds by meaning too: the query is embedded by that model, on this
//! computer, and compared with the vectors the app keeps in that folder.
//! Without them, or when the model doesn't answer, it is by words only.
//!
//! With `--python`, which the app gives only when I turned it on for this
//! computer, there is one more tool: `run_python`, a short program run
//! here in a sandbox with no network and none of my files (`python`).
//! Without it the tool is neither listed nor run.
//!
//! The server is this library (`serve`); `main.rs` is the program of that
//! name.

mod article;
mod days;
mod image;
mod logs;
mod memory;
mod moving;
mod outside;
mod plan;
mod post;
mod python;
mod read;
mod rpc;
mod note;
mod skill;
mod suggest;
mod template;
pub mod workflow;

use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

use todayd_core::journal::Journal;

pub use python::unavailable as python_unavailable;

/// What the server was started with.
#[derive(Debug, PartialEq)]
struct Named {
    folder: PathBuf,
    drafts: Option<String>,
    secrets: Option<PathBuf>,
    thread: Option<todayd_core::daylinks::DayLink>,
    /// The thread asked in, by its file's key and its entry's time
    /// (`rpc::Server::asked`).
    asked: Option<(String, String)>,
    /// The app's model's address and the folder of the journal's vectors:
    /// both, or the search is by words only.
    meaning: Option<(String, PathBuf)>,
    /// Whether `run_python` is turned on for this computer.
    python: bool,
    /// Whether the session this run goes on with has read strangers'
    /// writing already, and the file to make when this run does
    /// (`rpc::Outside`).
    outside: bool,
    mark: Option<PathBuf>,
}

/// What `args` name, each flag once and in any order; `None` without a
/// journal, or with anything not understood.
fn named(mut args: impl Iterator<Item = String>) -> Option<Named> {
    // The journal is named, not taken from the app's last one: the app is
    // often open on a test journal while this should write to mine.
    let (mut folder, mut drafts, mut secrets, mut thread, mut asked, mut model, mut vectors, mut python, mut outside, mut mark) = (None, None, None, None, None, None, None, false, false, None);
    while let Some(arg) = args.next() {
        // The ones that take nothing after them.
        if arg == "--python" && !python {
            python = true;
            continue;
        }
        if arg == "--outside" && !outside {
            outside = true;
            continue;
        }
        match (arg.as_str(), args.next()) {
            ("--journal", Some(named)) if folder.is_none() => folder = Some(PathBuf::from(named)),
            ("--drafts", Some(name)) if drafts.is_none() => drafts = Some(name),
            ("--secrets", Some(named)) if secrets.is_none() => secrets = Some(PathBuf::from(named)),
            ("--meaning", Some(url)) if model.is_none() => model = Some(url),
            ("--vectors", Some(named)) if vectors.is_none() => vectors = Some(PathBuf::from(named)),
            ("--mark", Some(named)) if mark.is_none() => mark = Some(PathBuf::from(named)),
            // A link to a post of a day, as a memory's source is; one that doesn't read as that names no thread, and the server serves all the same.
            ("--thread", Some(link)) => thread = todayd_core::daylinks::parse(&link),
            // The thread's file and its entry's time, parted at the last `#`: neither has one in it but a note's name may.
            ("--asked-in", Some(named)) if asked.is_none() => asked = Some(named.rsplit_once('#').map(|(key, entry)| (key.to_owned(), entry.to_owned()))?),
            _ => return None,
        }
    }
    Some(Named { folder: folder?, drafts, secrets, thread, asked, meaning: model.zip(vectors), python, outside, mark })
}

/// Where the search's index is kept: with this user's other caches.
pub(crate) fn cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("todayd-mcp")
}

/// Serves the journal named by `args` (`--journal <folder>`) over stdin
/// and stdout until the client closes them. `todayd-mcp` is this and no
/// more; the app's own program is it too when started with `--mcp`, so
/// that a local journal's agent needs no second program on the computer
/// (docs/epics/local-agent.md, LOCAL-6).
pub fn serve(args: impl Iterator<Item = String>) -> ExitCode {
    let Some(Named { folder, drafts, secrets, thread, asked, meaning, python, outside, mark }) = named(args) else {
        eprintln!("Usage: todayd-mcp --journal <folder> [--drafts <the agent's name>] [--secrets <folder>] [--thread <day>.md#<time>] [--asked-in <the thread's file>#<time>] [--meaning <the model's address> --vectors <folder>] [--python] [--outside] [--mark <file>]");
        return ExitCode::from(2);
    };
    let journal = match Journal::open(&folder) {
        Ok(journal) => journal,
        Err(e) => {
            eprintln!("Could not open the journal at {}: {}", folder.display(), e.message);
            return ExitCode::FAILURE;
        }
    };
    let cache = cache();
    // Search by meaning, when the app gave its model: an address on this computer only.
    let meaning = meaning.and_then(|(url, vectors)| read::Meaning::at(&url, vectors));
    let server = rpc::Server { journal, cache, drafts, secrets, thread, asked, changed: Default::default(), outside: rpc::Outside::new(outside, mark), meaning, python };
    // Stdout is the protocol's; anything for people goes to stderr.
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = rpc::handle(&server, &line)
            && writeln!(out, "{answer}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_is_named_its_journal_and_what_the_app_adds() {
        let named = |args: &[&str]| named(args.iter().map(|arg| (*arg).to_owned()));
        assert_eq!(named(&["--journal", "/journals/Mine"]), Some(Named { folder: "/journals/Mine".into(), drafts: None, secrets: None, thread: None, asked: None, meaning: None, python: false, outside: false, mark: None }));
        // In any order, as the app puts its own before the journal.
        let all = named(&["--secrets", "/config/journals/a1", "--thread", "2026-11-05.md#09:12", "--journal", "/journals/Mine", "--drafts", "Otis"]).unwrap();
        assert_eq!((all.folder.to_str(), all.drafts.as_deref(), all.secrets.as_deref().and_then(|dir| dir.to_str())), (Some("/journals/Mine"), Some("Otis"), Some("/config/journals/a1")));
        assert_eq!(all.thread, Some(todayd_core::daylinks::DayLink { date: "2026-11-05".into(), anchor: Some("09:12".into()) }));
        for refused in [&[][..], &["--drafts", "Otis"], &["--journal"], &["--journal", "a", "--journal", "b"], &["--journal", "a", "--port", "80"]] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
        // The model comes with its vectors: one without the other is words only.
        let meant = named(&["--journal", "/journals/Mine", "--meaning", "http://127.0.0.1:41873", "--vectors", "/cache/vectors/k"]).unwrap();
        assert_eq!(meant.meaning, Some(("http://127.0.0.1:41873".to_owned(), "/cache/vectors/k".into())));
        assert_eq!(named(&["--journal", "/j", "--meaning", "http://127.0.0.1:41873"]).unwrap().meaning, None);
        assert_eq!(named(&["--journal", "a", "--thread", "not a day"]), Some(Named { folder: "a".into(), drafts: None, secrets: None, thread: None, asked: None, meaning: None, python: false, outside: false, mark: None }));
        // The thread asked in, a day's or a note's, parted from its entry's time at the last `#`; one with no time is refused.
        assert_eq!(named(&["--journal", "a", "--asked-in", "2026-11-05#09:12"]).unwrap().asked, Some(("2026-11-05".to_owned(), "09:12".to_owned())));
        assert_eq!(named(&["--journal", "a", "--asked-in", "notes/C# notes/threads#2026-11-05 09:12"]).unwrap().asked, Some(("notes/C# notes/threads".to_owned(), "2026-11-05 09:12".to_owned())));
        assert_eq!(named(&["--journal", "a", "--asked-in", "2026-11-05"]), None);
        // Python is turned on by a flag that takes nothing after it, anywhere among the others; twice is refused.
        assert!(named(&["--python", "--journal", "/journals/Mine", "--drafts", "Otis"]).is_some_and(|all| all.python && all.drafts.as_deref() == Some("Otis")));
        assert_eq!(named(&["--journal", "/a", "--python", "--python"]), None);
        assert_eq!(named(&["--python"]), None);
        // A session that read strangers' writing in an earlier run says so, and the run is named the file to make when it does.
        let read = named(&["--outside", "--journal", "/journals/Mine", "--mark", "/cache/runs/read"]).unwrap();
        assert_eq!((read.outside, read.mark), (true, Some("/cache/runs/read".into())));
        assert_eq!(named(&["--journal", "/a", "--outside", "--outside"]), None);
    }
}
