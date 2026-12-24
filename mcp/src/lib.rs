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
//! ```text
//! todayd-mcp --journal <folder> [--drafts <the agent's name>]
//! ```
//!
//! With `--drafts`, which the app gives for a local journal's agent
//! (docs/epics/local-agent.md, LOCAL-5), a change to a note isn't written:
//! it waits as that agent's suggestions, to approve or reject on the
//! note's page, as a pod's agent's change does. Without it a change is
//! written at once, as an agent in a project of mine is asked to. The
//! daily template's change goes the same two ways.
//!
//! The server is this library (`serve`); `main.rs` is the program of that
//! name.

mod days;
mod image;
mod logs;
mod moving;
mod post;
mod read;
mod rpc;
mod note;
mod suggest;
mod template;

use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

use todayd_core::journal::Journal;

/// Serves the journal named by `args` (`--journal <folder>`) over stdin
/// and stdout until the client closes them. `todayd-mcp` is this and no
/// more; the app's own program is it too when started with `--mcp`, so
/// that a local journal's agent needs no second program on the computer
/// (docs/epics/local-agent.md, LOCAL-6).
pub fn serve(mut args: impl Iterator<Item = String>) -> ExitCode {
    // The journal is named, not taken from the app's last one: the app is
    // often open on a test journal while this should write to mine.
    let (mut folder, mut drafts) = (None, None);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--journal", Some(named)) if folder.is_none() => folder = Some(PathBuf::from(named)),
            ("--drafts", Some(name)) if drafts.is_none() => drafts = Some(name),
            _ => folder = None,
        }
        if folder.is_none() {
            break;
        }
    }
    let Some(folder) = folder else {
        eprintln!("Usage: todayd-mcp --journal <folder> [--drafts <the agent's name>]");
        return ExitCode::from(2);
    };
    let journal = match Journal::open(&folder) {
        Ok(journal) => journal,
        Err(e) => {
            eprintln!("Could not open the journal at {}: {}", folder.display(), e.message);
            return ExitCode::FAILURE;
        }
    };
    // The search's index is kept with this user's other caches.
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("todayd-mcp");
    let server = rpc::Server { journal, cache, drafts };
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
