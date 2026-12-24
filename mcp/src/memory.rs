//! The agent's memory of me in a local journal: `remember` adds a memory
//! to one of the journal's memory files (`memory/`, the core's memory.rs),
//! changes one in place, or forgets one, as the pod's tool of that name
//! does (`pod/src/agent/tools/memory.rs`). The files are the ones a pod's
//! agent keeps, in the same format and held to the same limits, so a
//! journal put on a pod later goes on with what was remembered here.
//!
//! What a call may ask and the change it makes are the core's
//! (`memory::asked`, `memory::changed`), as the pod's are. As there:
//!
//! - it reaches only the memory files, named by the core's list;
//! - a memory added or changed links to the thread I asked in, when the
//!   app said which it is (`--thread`);
//! - a run that read an article kept from the web through this server
//!   can't write one after (`Server::outside`), nor can a later run of
//!   the same session, which still holds the page. What the program read with
//!   its own web search isn't seen from here, so that much of the pod's
//!   guard is not held;
//! - a forgotten memory is recorded as such (`Journal::forget_memories`).

use serde_json::Value;
use todayd_core::memory::{self, Action, File, Forgotten};

use crate::rpc::Server;

/// Tries at a write of a memory file: the app may save it in between (its
/// page is a file I can edit).
const TRIES: usize = 5;

/// What a run that read strangers' writing through this server is told.
const AFTER_READING: &str = "An article kept from the web was read in this conversation, so you can't change your memory in it: what a page says doesn't become a memory. Say so; I can ask again in a new thread.";

/// Changes the agent's memory as `args` ask, on the day `today`: its
/// answer for the model, or why not.
pub fn remember(server: &Server, args: &Value, today: chrono::NaiveDate) -> Result<String, String> {
    if server.outside.get() {
        return Err(AFTER_READING.into());
    }
    const TAKES: [&str; 5] = ["file", "action", "memory", "text", "until"];
    let fields = args.as_object().filter(|fields| fields.keys().all(|key| TAKES.contains(&key.as_str()))).ok_or_else(|| format!("remember takes only {}", TAKES.join(", ")))?;
    let (file, action) = memory::asked(fields, today)?;
    update(server, file, &action)?;
    if let Action::Forget(line) = &action {
        let gone = memory::parse_line(line, 1).ok_or("memory is a memory's whole line")?;
        // The memory is out of its file either way; the record only keeps a pod from learning it again.
        let _ = server.journal.forget_memories(&[Forgotten::of(file, &gone)]);
    }
    Ok(format!("Done, in {}. Say so in a few words, with that link, so I can look.", memory::link(file)))
}

/// Makes `action`'s change to the memory file `file`, read and written
/// again if it changed on disk meanwhile.
fn update(server: &Server, file: &File, action: &Action) -> Result<(), String> {
    for _ in 0..TRIES {
        let read = server.journal.read_memory(file.name).map_err(|e| e.message)?;
        let after = memory::changed(file, &read.content, action, server.thread.as_ref())?;
        if after == read.content {
            return Ok(());
        }
        match server.journal.write_memory(file.name, &after, read.mtime, false) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind == "conflict" => continue,
            Err(e) => return Err(format!("The memory couldn't be written: {}", e.message)),
        }
    }
    Err(format!("{} kept changing on disk: try again.", memory::path(file)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use todayd_core::journal::Journal;

    fn server() -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir(&root).unwrap();
        let thread = todayd_core::daylinks::parse("2026-11-05.md#09:12");
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: None, secrets: None, thread, asked: None, changed: Default::default(), outside: Default::default(), meaning: None, python: false };
        (dir, server)
    }

    fn today() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap()
    }

    #[test]
    fn a_memory_is_added_changed_and_forgotten_in_its_file() {
        let (_dir, server) = server();
        let file = |name: &str| fs::read_to_string(server.journal.root().join(format!("memory/{name}.md"))).unwrap_or_default();
        let said = remember(&server, &json!({ "file": "About me", "action": "add", "text": "Allergic to\npeanuts" }), today()).unwrap();
        assert_eq!(said, "Done, in [About me](memory/About%20me.md). Say so in a few words, with that link, so I can look.");
        // One line, linked to the thread I asked in.
        assert_eq!(file("About me"), "- Allergic to peanuts ([from](../2026-11-05.md#09:12))\n");
        // The line as the prompt gives it, without its link, finds it.
        remember(&server, &json!({ "file": "about me", "action": "change", "memory": "- Allergic to peanuts", "text": "Allergic to peanuts and sesame" }), today()).unwrap();
        assert_eq!(file("About me"), "- Allergic to peanuts and sesame ([from](../2026-11-05.md#09:12))\n");
        remember(&server, &json!({ "file": "Facts", "action": "add", "text": "The locker code is 4411", "until": "2026-11-20" }), today()).unwrap();
        assert_eq!(file("Facts"), "- The locker code is 4411 (until 2026-11-20) ([from](../2026-11-05.md#09:12))\n");

        remember(&server, &json!({ "file": "About me", "action": "forget", "memory": "- Allergic to peanuts and sesame" }), today()).unwrap();
        assert_eq!(file("About me"), "");
        // What was forgotten is on the journal's record, as the pod keeps it.
        let record: memory::Record = serde_json::from_str(&fs::read_to_string(server.journal.root().join(memory::RECORD)).unwrap()).unwrap();
        assert_eq!(record.forgotten, [Forgotten { file: "About me".into(), text: "Allergic to peanuts and sesame".into(), source: None }]);
    }

    #[test]
    fn a_memory_with_no_thread_named_has_no_link_and_my_own_lines_stay() {
        let (_dir, mut server) = server();
        server.thread = None;
        fs::create_dir(server.journal.root().join("memory")).unwrap();
        fs::write(server.journal.root().join("memory/Memories.md"), "# What happened\r\n\r\n- Moved the desk to the window\r\n").unwrap();
        remember(&server, &json!({ "file": "Memories", "action": "add", "text": "Planted the pear tree" }), today()).unwrap();
        assert_eq!(fs::read_to_string(server.journal.root().join("memory/Memories.md")).unwrap(), "# What happened\r\n\r\n- Moved the desk to the window\r\n- Planted the pear tree\r\n");
    }

    #[test]
    fn what_cant_become_a_memory_is_refused_and_nothing_is_written() {
        let (_dir, server) = server();
        let refused = |args: Value| remember(&server, &args, today()).unwrap_err();
        assert!(refused(json!({ "file": "../2026-11-05", "action": "add", "text": "x" })).contains("no memory file"));
        assert!(refused(json!({ "file": "About me", "action": "add" })).contains("words as text"));
        assert!(refused(json!({ "file": "About me", "action": "add", "text": "x".repeat(401) })).contains("at most 400 bytes"));
        assert!(refused(json!({ "file": "About me", "action": "erase", "memory": "- y" })).contains("add, change or forget"));
        assert!(refused(json!({ "file": "About me", "action": "add", "text": "x", "path": "a" })).contains("takes only"));
        assert!(refused(json!({ "file": "Memories", "action": "add", "text": "x", "until": "2026-11-20" })).contains("Facts only"));
        assert!(refused(json!({ "file": "Facts", "action": "add", "text": "x", "until": "2026-11-04" })).contains("or later"));
        assert!(refused(json!({ "file": "About me", "action": "forget", "memory": "- Never said" })).contains("No memory in that file has that line"));
        assert!(refused(json!("About me")).contains("takes only"));
        assert_eq!(fs::read_dir(server.journal.root()).unwrap().count(), 0);

        // There already; and a file is held to its limit.
        remember(&server, &json!({ "file": "About me", "action": "add", "text": "Lives by the harbour" }), today()).unwrap();
        assert!(refused(json!({ "file": "About me", "action": "add", "text": "Lives by the harbour" })).contains("in the file already"));
        fs::write(server.journal.root().join("memory/About me.md"), format!("- {}\n", "a ".repeat(1_490))).unwrap();
        assert!(refused(json!({ "file": "About me", "action": "add", "text": "b".repeat(100) })).contains("over its limit of 3000 characters"));
    }

    #[test]
    fn not_after_reading_an_article_kept_from_the_web() {
        let (_dir, server) = server();
        server.outside.set(true);
        assert!(remember(&server, &json!({ "file": "About me", "action": "add", "text": "x" }), today()).unwrap_err().contains("doesn't become a memory"));
        assert!(!server.journal.root().join("memory").exists());
    }

    #[test]
    fn nor_in_a_later_run_of_a_session_that_read_one() {
        // The run that reads leaves the mark's file, once; nothing before it does.
        let (dir, mut server) = server();
        let mark = dir.path().join("read");
        server.outside = crate::rpc::Outside::new(false, Some(mark.clone()));
        remember(&server, &json!({ "file": "About me", "action": "add", "text": "Lives by the harbour" }), today()).unwrap();
        assert!(!mark.exists());
        server.outside.set(true);
        assert!(mark.exists());
        // The next run of that session starts marked, having read nothing itself.
        server.outside = crate::rpc::Outside::new(true, None);
        assert!(remember(&server, &json!({ "file": "About me", "action": "add", "text": "x" }), today()).unwrap_err().contains("ask again in a new thread"));
        assert_eq!(fs::read_to_string(server.journal.root().join("memory/About me.md")).unwrap().matches("- ").count(), 1);
    }
}
