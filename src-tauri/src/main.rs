// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The system's timer, with the app closed: a wake for a job, no window.
    if std::env::args().nth(1).as_deref() == Some("--wake") {
        todayd_lib::wake_once();
        return;
    }
    todayd_lib::run()
}
