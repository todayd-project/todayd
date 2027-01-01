//! Todayd's core, shared by the desktop app and the pod: the day log format,
//! the journal's files, settings, templates, the runner and tools. Nothing
//! here knows about Tauri or a window; the app and the pod wrap it
//! (docs/architecture.md, "Shape").

pub mod articles;
pub mod attachments;
pub mod attest;
pub mod catalog;
pub mod daylinks;
pub mod daylog;
pub mod daystats;
pub mod edits;
pub mod fetch;
pub mod journal;
pub mod links;
pub mod locale;
pub mod local;
pub mod mcp_tools;
pub mod memory;
pub mod merge;
pub mod tools;
pub mod registry;
pub mod remind;
pub mod reminders;
pub mod requests;
pub mod runner;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod share;
pub mod skills;
pub mod subtitles;
pub mod suggestions;
pub mod sync;
pub mod template;
pub mod textdiff;
pub mod indexes;
pub mod notes;
pub mod plans;
pub mod proposals;
pub mod python;
pub mod uploads;
pub mod wake;
pub mod weather;
pub mod workflows;
