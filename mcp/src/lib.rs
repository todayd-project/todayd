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
//! todayd-mcp --journal <folder> [--drafts <the agent's name>] [--python]
//! ```
//!
//! With `--drafts`, which the app gives for a local journal's agent
//! (docs/epics/local-agent.md, LOCAL-5), a change to a note isn't written:
//! it waits as that agent's suggestions, to approve or reject on the
//! note's page, as a pod's agent's change does. Without it a change is
//! written at once, as an agent in a project of mine is asked to. The
//! daily template's change goes the same two ways.
//!
//! With `--python`, which the app gives only when I turned it on for this
//! computer, there is one more tool: `run_python`, a short program run
//! here in a sandbox with no network and none of my files (`python`).
//! Without it the tool is neither listed nor run.
//!
//! The server is this library (`serve`); `main.rs` is the program of that
//! name.

mod days;
mod image;
mod logs;
mod moving;
mod post;
mod python;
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

pub use python::unavailable as python_unavailable;

/// What the server was started with: the journal's folder, the agent's
/// name if a change is to wait as its draft, and whether `run_python` is
/// turned on. `None` for arguments it doesn't take.
fn asked(mut args: impl Iterator<Item = String>) -> Option<(PathBuf, Option<String>, bool)> {
    let (mut folder, mut drafts, mut python) = (None, None, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--journal" if folder.is_none() => folder = Some(PathBuf::from(args.next()?)),
            "--drafts" if drafts.is_none() => drafts = Some(args.next()?),
            "--python" if !python => python = true,
            _ => return None,
        }
    }
    Some((folder?, drafts, python))
}

/// Serves the journal named by `args` (`--journal <folder>`) over stdin
/// and stdout until the client closes them. `todayd-mcp` is this and no
/// more; the app's own program is it too when started with `--mcp`, so
/// that a local journal's agent needs no second program on the computer
/// (docs/epics/local-agent.md, LOCAL-6).
pub fn serve(args: impl Iterator<Item = String>) -> ExitCode {
    // The journal is named, not taken from the app's last one: the app is
    // often open on a test journal while this should write to mine.
    let Some((folder, drafts, python)) = asked(args) else {
        eprintln!("Usage: todayd-mcp --journal <folder> [--drafts <the agent's name>] [--python]");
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
    let server = rpc::Server { journal, cache, drafts, python };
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
    fn the_arguments_name_the_journal_and_what_is_turned_on() {
        let asked = |args: &[&str]| asked(args.iter().map(|arg| (*arg).to_owned()));
        assert_eq!(asked(&["--journal", "/journals/Mine"]), Some((PathBuf::from("/journals/Mine"), None, false)));
        assert_eq!(asked(&["--journal", "/journals/Mine", "--drafts", "Otis"]), Some((PathBuf::from("/journals/Mine"), Some("Otis".to_owned()), false)));
        assert_eq!(asked(&["--journal", "/journals/Mine", "--drafts", "Otis", "--python"]), Some((PathBuf::from("/journals/Mine"), Some("Otis".to_owned()), true)));
        assert_eq!(asked(&["--python", "--journal", "/journals/Mine"]), Some((PathBuf::from("/journals/Mine"), None, true)));
        // No journal, a flag with nothing after it, one given twice or one not known: nothing is served.
        for refused in [&[][..], &["--python"], &["--journal"], &["--journal", "/a", "--drafts"], &["--journal", "/a", "--journal", "/b"], &["--journal", "/a", "--python", "--python"], &["--journal", "/a", "--shell"]] {
            assert_eq!(asked(refused), None, "{refused:?}");
        }
    }
}
