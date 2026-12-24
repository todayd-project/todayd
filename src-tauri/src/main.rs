// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    // A local journal's agent program started this one to reach the journal: the MCP server, no window (local.rs).
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return todayd_mcp::serve(std::env::args().skip(2));
    }
    // The system's timer, with the app closed: a wake for a job, no window.
    if std::env::args().nth(1).as_deref() == Some("--wake") {
        todayd_lib::wake_once();
        return std::process::ExitCode::SUCCESS;
    }
    // A newer release installed with no window: the release script's rehearsal (update.rs).
    #[cfg(desktop)]
    if std::env::args().nth(1).as_deref() == Some("--update") {
        std::process::exit(if todayd_lib::update_once() { 0 } else { 1 });
    }
    todayd_lib::run();
    std::process::ExitCode::SUCCESS
}
