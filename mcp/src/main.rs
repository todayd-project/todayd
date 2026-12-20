//! `todayd-mcp`: lets an MCP client (Claude Code) read and write a journal
//! (docs/areas/mcp.md): read a day and its images, add an entry or a reply to it, read,
//! change and make notes, and search. The client starts it and talks to
//! it over stdin and stdout; it opens no port. A day only ever gets text
//! added; a note's document is changed as asked.
//!
//! ```text
//! todayd-mcp --journal <folder>
//! ```

mod image;
mod post;
mod read;
mod rpc;
mod note;

use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
};

use todayd_core::journal::Journal;

fn main() -> ExitCode {
    // The journal is named, not taken from the app's last one: the app is
    // often open on a test journal while this should write to mine.
    let mut args = std::env::args().skip(1);
    let folder = match (args.next().as_deref(), args.next(), args.next()) {
        (Some("--journal"), Some(folder), None) => PathBuf::from(folder),
        _ => {
            eprintln!("Usage: todayd-mcp --journal <folder>");
            return ExitCode::from(2);
        }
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
    let server = rpc::Server { journal, cache };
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
