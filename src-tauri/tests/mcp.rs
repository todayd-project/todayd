//! The app's own program is the journal's MCP server when started with
//! `--mcp` (main.rs; docs/epics/local-agent.md, LOCAL-6): a local
//! journal's agent is given this program, and no window opens.

use std::{
    io::Write,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

#[test]
fn the_apps_program_serves_a_journal_with_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("Made up");
    std::fs::create_dir_all(&journal).unwrap();
    std::fs::write(journal.join("2026-03-03.md"), "<!-- entry 08:15 -->\nplanted the pear tree\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_todayd"))
        .args(["--mcp", "--journal"])
        .arg(&journal)
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let asks = [json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }), json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "read_day", "arguments": { "day": "2026-03-03" } } })];
    let mut stdin = child.stdin.take().unwrap();
    for ask in asks {
        writeln!(stdin, "{ask}").unwrap();
    }
    // The client closing its end is what ends the server.
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let answers: Vec<Value> = String::from_utf8(output.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "todayd");
    assert!(answers[1]["result"]["content"][0]["text"].as_str().unwrap().contains("planted the pear tree"), "{}", answers[1]);

    // Without a journal named it says how it is used and serves nothing.
    let output = Command::new(env!("CARGO_BIN_EXE_todayd")).arg("--mcp").stdin(Stdio::null()).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--journal <folder>"));
}
