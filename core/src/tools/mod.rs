//! The tools a template can name, and `Fill`, the contract its sections are
//! filled by (docs/areas/templates.md, "Tool contract").
//!
//! A tool is code the app runs: here those that fill a section of the
//! day (`calendar`, `stocks`, `to-read`, and `plan`, which shows the
//! day's list from the week's plan), built in. They live in the
//! core, not on the pod with the agent's other tools, because a device
//! fills today itself when its pod isn't reached. The agent calls the same
//! code through its own tools (`read_calendar`, `read_markets`,
//! `pod/src/agent/tools/`): one tool, two callers.
//!
//! A template names a tool or a skill (`find`); the runner runs either
//! through `Fill`. A tool's `fill` is code. A skill's is the pod's agent
//! (`pod/src/agent/sections.rs`), and on a device a stand-in that says so
//! (`skills::OnPod`). The input is plain data, and a tool isn't told it
//! writes for a template: the size wanted is an ordinary input
//! (`max_lines`).

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use chrono::Weekday;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

pub mod calendar;
pub mod config;
pub mod inputs;
#[cfg(any(debug_assertions, feature = "demo"))]
mod demo_stream;
pub mod stocks;
mod plan;
mod to_read;

/// What a run is given: the day, the tool's settings, and what the
/// template knows of the section.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct FillInput {
    /// The day being filled, `YYYY-MM-DD`.
    pub date: String,
    /// Local time when the run started, `HH:MM`.
    pub now: String,
    pub section_id: String,
    /// The section's body in the active template, under its heading: an
    /// agent's prompt, later. Empty if the template no longer has it.
    pub template_body: String,
    /// This section on the latest earlier day that has it.
    pub previous: Option<Previous>,
    /// `plugins.<name>` in `.todayd.json`, with the declared defaults
    /// filled in for keys it doesn't have (`config::with_defaults`), and
    /// the inputs on the section's marker in place of the settings of
    /// their name (`inputs::resolved`).
    pub config: Value,
    pub week_start: Weekday,
    /// The most lines wanted, if the caller has a limit (a template's
    /// section: its `lines` input, or `template::SECTION_LINES`). A tool that lists things gives
    /// that many and says how many it left out; a skill is told in its
    /// prompt. A tool that carries my own text (the weekly todo) gives all
    /// of it: the view folds what is over (`sections.ts`).
    pub max_lines: Option<usize>,
    /// The journal's folder, for a tool that reads the journal itself (the
    /// articles waiting to be read); `None` where a run has none.
    pub journal: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Previous {
    pub date: String,
    /// The section's text under its heading.
    pub body: String,
}

/// Finds a journal's secrets folder from its root.
type SecretsFolder = Arc<dyn Fn(&Path) -> Option<PathBuf> + Send + Sync>;

/// What a tool may use besides its input. It has no file access: a tool
/// never reads or writes the journal itself.
#[derive(Clone)]
pub struct Context {
    http: reqwest::Client,
    /// The folder holding `secrets.json`; `None` in tests and when there is
    /// no config folder.
    secrets: Option<PathBuf>,
    /// The folder of each journal's secrets, by its root, where they are
    /// per journal (the app's journals); set, it decides `secrets` per run.
    per_journal: Option<SecretsFolder>,
    /// Whose secrets `secret` reads; set per run by `for_tool`.
    tool: &'static str,
}

impl Context {
    /// A context whose runs read the secrets in the folder `secrets`.
    pub fn new(secrets: Option<PathBuf>) -> Self {
        let http = reqwest::Client::builder()
            // Some services refuse requests without a user agent.
            .user_agent(concat!("todayd/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(15))
            .build()
            .expect("the TLS backend is compiled in");
        Self { http, secrets, per_journal: None, tool: "" }
    }

    /// A context whose runs read the secrets of the journal they fill, in
    /// the folder `folder` gives for its root.
    pub fn per_journal(folder: impl Fn(&Path) -> Option<PathBuf> + Send + Sync + 'static) -> Self {
        Self { per_journal: Some(Arc::new(folder)), ..Self::new(None) }
    }

    /// This context as lent to one run of `tool` in the journal at
    /// `root`. The HTTP client is shared: cloning it is cheap.
    pub(crate) fn for_tool(&self, tool: &'static str, root: &Path) -> Self {
        let secrets = match &self.per_journal {
            Some(folder) => folder(root),
            None => self.secrets.clone(),
        };
        Self { tool, secrets, ..self.clone() }
    }

    /// The shared HTTP client, with a timeout per request.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The tool's own secret `name`, stored as `<tool>.<name>`; a
    /// tool can't read another's.
    pub fn secret(&self, name: &str) -> Option<String> {
        crate::secrets::get(self.secrets.as_deref()?, &secret_key(self.tool, name))
    }
}

/// Where `tool`'s secret `name` is stored in secrets.json.
pub fn secret_key(tool: &str, name: &str) -> String {
    format!("{tool}.{name}")
}

/// One setting a tool declares (docs/areas/templates.md, "Tool
/// settings"). The app stores it, checks its kind and draws its field in
/// settings; the tool only reads it, from `input.config` or, for a
/// secret, `ctx.secret(key)`.
#[derive(Debug, Clone, Serialize)]
pub struct Setting {
    /// The key under `plugins.<name>` in `.todayd.json`, or the secret's
    /// name (`<name>.<key>` in secrets.json).
    pub key: &'static str,
    pub label: &'static str,
    /// One or two lines under the field.
    pub help: &'static str,
    pub kind: Kind,
    /// Kept in secrets.json on this computer, and never sent back to the
    /// page; otherwise in `.todayd.json`, travelling with the journal.
    pub secret: bool,
    /// Given to a run when the setting isn't set; `null` for none.
    pub default: Value,
}

/// What a setting holds, and so which field settings draws for it. More
/// kinds (one line of text, a choice from a list) come when a tool needs
/// them.
// Only the debug-only `demo-stream` uses `Bool` and `Number` so far.
#[cfg_attr(not(any(debug_assertions, feature = "demo")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A list of text, one item per line; stored as a JSON array of strings
    /// (a secret: as one string, the lines joined by line breaks).
    Lines,
    Bool,
    Number,
}

/// Where a tool writes its output. Each push appends to the section's
/// body; the body is complete when `fill` returns `Ok`.
pub struct Sink {
    tx: UnboundedSender<String>,
}

impl Sink {
    /// A sink sending each push to `tx`: the runner's, or a tool's own
    /// (a skill's section on the pod, in its tests).
    pub fn new(tx: UnboundedSender<String>) -> Self {
        Self { tx }
    }

    pub fn push(&mut self, text: &str) {
        // The run is over (stopped at a limit or replaced) if nobody listens.
        let _ = self.tx.send(text.to_owned());
    }
}

/// Why a run produced no section text. The message is shown on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillError {
    /// The tool's settings are missing or wrong ("Set your calendar's
    /// address in settings").
    Config(String),
    Network(String),
    Failed(String),
    /// Set by the runner: no output for too long, or the run took too long.
    Timeout,
    /// Set by the runner: the output went over the size limit.
    TooLarge,
}

impl fmt::Display for FillError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Config(m) | Self::Failed(m) => f.write_str(m),
            Self::Network(m) => write!(f, "Network problem: {m}"),
            Self::Timeout => f.write_str("Took too long"),
            Self::TooLarge => f.write_str("Wrote more than a section can hold"),
        }
    }
}

#[async_trait]
pub trait Fill: Send + Sync {
    /// The name templates use, e.g. `stocks`; also whose secrets a
    /// run may read.
    fn name(&self) -> &'static str;

    /// The heading of the tool's group in settings.
    fn title(&self) -> &'static str {
        self.name()
    }

    /// Whether the tool reads its section's text in the template
    /// (`FillInput::template_body`). When it doesn't, text there does
    /// nothing, and the template editor won't save it (`template::check`).
    fn uses_template_text(&self) -> bool {
        false
    }

    /// The inputs a template may give it on its section's marker
    /// (`inputs.rs`), besides `lines`; none by default.
    fn inputs(&self) -> Vec<inputs::Input> {
        Vec::new()
    }

    /// The tool's own check of a value for its input `key`, after its kind
    /// was checked: the value a run gets, or why not, in words.
    fn check_input(&self, _key: &str, value: Value) -> Result<Value, String> {
        Ok(value)
    }

    /// The settings this tool reads; none by default.
    fn settings(&self) -> Vec<Setting> {
        Vec::new()
    }

    /// The tool's own check of a value for its setting `key`, after the
    /// app has checked the kind: the value to store (possibly tidied), or a
    /// message for settings. Checks that need the network stay in the run.
    fn check(&self, _key: &str, value: Value) -> Result<Value, String> {
        Ok(value)
    }

    async fn fill(&self, input: FillInput, ctx: &Context, out: &mut Sink) -> Result<(), FillError>;

    /// How long a run may push nothing before it is stopped, if not the
    /// runner's usual limit: an agent thinks and reads before it writes.
    fn idle(&self) -> Option<Duration> {
        None
    }

    /// Whether a refresh has anything to run from. The weekly todo has
    /// nothing to copy on the first day of a week, so its section shows no
    /// refresh button there.
    fn can_refresh(&self, _input: &FillInput) -> bool {
        true
    }
}

/// Every built-in tool's name, for settings and tests.
#[cfg(test)]
pub const NAMES: &[&str] = &["calendar", "plan", "stocks", "to-read"];

/// Every built-in tool in this build (`demo-stream` in debug builds only).
pub fn all() -> Vec<Arc<dyn Fill>> {
    ["calendar", "demo-stream", "plan", "stocks", "to-read"].into_iter().filter_map(tool).collect()
}

/// The built-in tool called `name`, if there is one.
pub fn tool(name: &str) -> Option<Arc<dyn Fill>> {
    match name {
        #[cfg(any(debug_assertions, feature = "demo"))]
        "demo-stream" => Some(Arc::new(demo_stream::DemoStream)),
        "calendar" => Some(Arc::new(calendar::Calendar)),
        "stocks" => Some(Arc::new(stocks::Stocks)),
        "to-read" => Some(Arc::new(to_read::ToRead)),
        "plan" => Some(Arc::new(plan::Plan)),
        _ => None,
    }
}

/// What a template's name runs, as a device has it: the tool called
/// `name`, or the stand-in of the built-in skill called so (the pod's
/// runner is given the agent for those). Without a journal: `find_in` knows
/// my own skills too.
pub fn find(name: &str) -> Option<Arc<dyn Fill>> {
    tool(name).or_else(|| crate::skills::skill(name).map(|skill| Arc::new(crate::skills::OnPod(skill)) as Arc<dyn Fill>))
}

/// `find`, in the journal at `root`: its own skills are names too.
pub fn find_in(root: &Path, name: &str) -> Option<Arc<dyn Fill>> {
    tool(name).or_else(|| crate::skills::skill_in(root, name).map(|skill| Arc::new(crate::skills::OnPod(skill)) as Arc<dyn Fill>))
}

/// Every name a template can use, with its title and whether it is a
/// skill: the tools, then the built-in skills.
pub fn names() -> Vec<(&'static str, &'static str, bool)> {
    let skills = crate::skills::all().iter().filter(|s| s.kind == crate::skills::Kind::Skill).map(|s| (s.name.as_str(), s.title.as_str(), true));
    all().iter().map(|t| (t.name(), t.title(), false)).chain(skills).collect()
}

/// `names`, in the journal at `root`: with its own skills.
pub fn names_in(root: &Path) -> Vec<(&'static str, &'static str, bool)> {
    let skills = crate::skills::all_in(root).into_iter().filter(|s| s.kind == crate::skills::Kind::Skill).map(|s| (s.name.as_str(), s.title.as_str(), true));
    all().iter().map(|t| (t.name(), t.title(), false)).chain(skills).collect()
}

/// `body` cut to `max` lines, the last saying how many `things` are left
/// out ("and 3 more events"): for a tool that lists one thing a line.
pub fn shortened(body: &str, max: Option<usize>, things: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    match max {
        Some(max) if max > 0 && lines.len() > max => {
            let kept = max - 1;
            let mut text: String = lines[..kept].iter().map(|l| format!("{l}\n")).collect();
            text.push_str(&format!("- and {} more {things}\n", lines.len() - kept));
            text
        }
        _ => body.to_owned(),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_names_a_tool_or_a_skill() {
        for name in NAMES {
            assert_eq!(find(name).map(|t| t.name()), Some(*name));
        }
        // A skill is the agent's on the pod: a device has its stand-in.
        let skill = find("yesterday").unwrap();
        assert_eq!((skill.name(), skill.title(), skill.uses_template_text()), ("yesterday", "Summary of yesterday", true));
        // A tool guide isn't something to run, nor is a name there isn't.
        assert!(find("web").is_none() && find("earlier-days").is_none() && find("nope").is_none());
        let names = names();
        assert!(names.contains(&("stocks", "Markets", false)) && names.contains(&("research", "Research a question", true)));
        assert!(!names.iter().any(|(name, ..)| *name == "web"));
    }

    #[test]
    fn a_list_is_cut_to_the_lines_wanted_and_says_what_is_left_out() {
        let body = "- a\n- b\n- c\n- d\n";
        assert_eq!(shortened(body, None, "events"), body);
        assert_eq!(shortened(body, Some(4), "events"), body);
        assert_eq!(shortened(body, Some(3), "events"), "- a\n- b\n- and 2 more events\n");
        assert_eq!(shortened(body, Some(1), "events"), "- and 4 more events\n");
        assert_eq!(shortened(body, Some(0), "events"), body, "no limit to keep to");
        assert_eq!(shortened("", Some(3), "events"), "");
    }
}
