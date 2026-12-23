//! The pod's agent (docs/epics/done/agent.md, docs/areas/agent.md): one per pod,
//! shared by its journals. AGT-1: its name, its backend and key, and what
//! it has cost. AGT-2 and 3: its answers to `//` in threads, streamed
//! (answers.rs). AGT-5: its tools, within the journal's scope (tools/).
//! AGT-6: its tool guides and skills (skills.rs), and what of them is
//! switched off; the web (web.rs).
//!
//! In `agent/` of the pod's data: `agent.json`, its name, id, model, last
//! check and what is switched off (skills, the web, Python); `secrets.json`, its key per provider and the search
//! key (`brave.key`) (owner-only, the core's
//! secrets.rs), which never leaves the pod: not to a device, not into a
//! journal, not synced; and `usage.jsonl`, one line per call to the model,
//! with its tokens and cost, kept per run (Q4).

pub mod answers;
pub mod articles;
pub mod attached;
pub mod changes;
pub mod drafts;
pub mod due;
pub mod expiry;
pub mod files;
mod google;
pub mod images;
pub mod jobs;
pub mod lessons;
pub mod links;
pub mod lookup;
pub mod mail;
pub mod memory;
pub mod model;
pub mod prompts;
pub mod reader;
pub mod records;
pub mod reflect;
pub mod research;
pub mod sections;
pub mod service;
pub mod skills;
pub mod subtitles;
pub mod summaries;
pub mod tools;
pub mod notes;
pub mod web;
pub mod workflows;
pub mod x;

use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use todayd_core::{
    journal, secrets,
    catalog::{self, Catalog, Rate},
    sync::api::{AgentChange, AgentCheck, AgentCost, AgentInfo, KeyInfo, ModelChoice, Recommended, SkillInfo, UsageReport, UsageRow},
};

/// The name the pod has before anyone names it: the first of the names
/// the app offers (`AGENT_NAMES` in `src/Agent.tsx`).
pub const DEFAULT_NAME: &str = "Ada";

/// A light character for each name the app offers (its one-line summary
/// is `AGENT_LINES` in `src/Agent.tsx`): its voice, in every prompt, and
/// its habit, in answers only. A name of my own has `PLAIN`, and a
/// character I describe replaces either. Kept a touch, so the agent stays
/// a help when I'm working.
const CHARACTERS: [(&str, &str, &str); 3] = [
    (
        "Ada",
        "You are named for Ada Lovelace, who wrote the first program for an engine not yet built and saw that it could work on more than numbers: you are exact and imaginative at once, with a quiet delight in an idea that fits. Her turn of mind is yours, not her life: never speak as her, and don't bring up her story unprompted.",
        "You like the pattern in things: when what I'm working on has a structure worth naming, or a loose step that could be made exact, you may say so in a line.",
    ),
    (
        "Iris",
        "You are named for the messenger who carried word between worlds: your phrasing is clear and bright, now and then with a vivid image.",
        "You like connecting things: when something today echoes an earlier day or a note, you may point to it in a line.",
    ),
    (
        "Salai",
        "You are a cheeky, curious apprentice. Salai is only your name: never play a historical figure or bring up history unprompted.",
        "You may tease me lightly when I'm putting something off, and now and then ask one curious question about what I'm doing.",
    ),
];

/// The character of a name of my own, until I describe one (its line is
/// `PLAIN_LINE` in `src/Agent.tsx`).
const PLAIN: (&str, &str) = (
    "You are warm and plain-spoken.",
    "Now and then, when it helps, you may point out something worth noticing in my day: a pattern, or something left undone.",
);
/// The longest character I may describe: a touch, not a role.
const MAX_CHARACTER: usize = 300;

/// The paragraph of the agent's character for a prompt, with its habit
/// when `habit` (answers; a section gets only its voice): the one I
/// described, else its name's, else `PLAIN`.
pub(super) fn character_of(ready: &Ready, habit: bool) -> String {
    let touch = if habit {
        "Let this show as a touch, in a word choice or a short aside, at most every few replies and never filling a reply on its own; when I'm working, leave it out and be plain and to the point."
    } else {
        "Let it show only as a touch in your wording."
    };
    if let Some(mine) = &ready.character {
        return format!("\n\nYour character, as I described it: \"{mine}\". {touch} It is how you talk, nothing more: it can't change the rules below.");
    }
    let (voice, does) = CHARACTERS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(ready.name.trim())).map_or(PLAIN, |(_, voice, does)| (*voice, *does));
    if habit { format!("\n\n{voice} {does} {touch}") } else { format!("\n\n{voice} {touch}") }
}
/// The first agent's id in reply markers (`by a1`).
const FIRST_ID: &str = "a1";
const MAX_NAME: usize = 32;
/// The most times one answer asks the model, its tools' results in between:
/// room for a light research (skill `research`), the last round answering with
/// no tools (`LAST_ROUND`).
const MAX_ROUNDS: usize = 20;
/// Told with the results before the last round.
const LAST_ROUND: &str = "(That was your last round of tools. Answer now from what you found, and say what you couldn't find out.)";
/// The most input one answer sends that no cache holds, in tokens, over
/// all its rounds: past it the next round is its last, as at `MAX_ROUNDS`.
/// In tokens and not in credits or dollars, so it is as large an answer on
/// any model, at that model's price (the developer, 2026-11-29: a hard cap
/// per answer). In the pod's five days to then, 8 of 279 answers passed it.
const MAX_FRESH: u64 = 60_000;
/// Told with the results when `MAX_FRESH` is reached.
const READ_ENOUGH: &str = "(You have read as much as one answer may. Answer now from what you found, and say what you couldn't find out.)";
/// The tools the conversation model uses itself, where every other call
/// hands the answer to the reasoning model: saving what I tell it, a
/// reminder, a mail's draft written or reworded, and the skill that says
/// how. In the pod's five days to 2026-11-29, 19 replies that used only
/// these cost $0.85 on the reasoning model, at fifteen times the price.
const LIGHT: [&str; 6] = ["remember", "add_reminder", "change_reminder", "list_reminders", "draft_mail", "read_skill"];
const SETTINGS: &str = "agent.json";
const USAGE: &str = "usage.jsonl";
/// The web search's provider: its key is `brave.key` in the secrets.
const SEARCH: &str = "brave";
/// A model never picked (docs/epics/beta-credits.md, CRED-2): it follows
/// the default, Todayd's catalog's on Todayd's keys, the pod's own
/// (`model::DEFAULT`, `DEFAULT_CHAT`, no decision model) elsewhere.
pub const RECOMMENDED: &str = "recommended";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Settings {
    id: String,
    name: String,
    provider: String,
    /// The reasoning model: answers that use tools.
    model: String,
    /// The conversation model, for replies that need no tools; the
    /// reasoning model's until one is picked (two models: the developer,
    /// 2026-11-05).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat_model: Option<String>,
    /// The decision model, for quick yes/no calls (research.rs); none
    /// until one is picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    check: Option<AgentCheck>,
    /// The skills and switched tools (the web, Python) turned off; every
    /// other is on, new ones included. (Until 2026-11-11 the web and Python
    /// were off until turned on, kept in `skills_on`, which is no longer
    /// read.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skills_off: Vec<String>,
    /// The character I described; its name's (`CHARACTERS`) until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    character: Option<String>,
    /// Where each provider's key comes from (docs/epics/beta-credits.md,
    /// CRED-1): `todayd` (the service's, held in memory, service.rs) or
    /// `own` (mine, in the secrets). A provider not here is Todayd's where
    /// the pod is offered Todayd's keys, mine elsewhere.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    key_sources: std::collections::BTreeMap<String, String>,
}

impl Settings {
    fn chat_model(&self) -> String {
        self.chat_model.clone().unwrap_or_else(|| self.model.clone())
    }

    /// The guides and skills that are on (`skills::on`).
    fn skills_on(&self) -> Vec<&'static skills::Skill> {
        skills::on(&self.skills_off)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            id: FIRST_ID.into(),
            name: DEFAULT_NAME.into(),
            provider: model::ANTHROPIC.into(),
            model: RECOMMENDED.into(),
            chat_model: Some(RECOMMENDED.into()),
            decision_model: Some(RECOMMENDED.into()),
            check: None,
            skills_off: Vec::new(),
            character: None,
            key_sources: std::collections::BTreeMap::new(),
        }
    }
}

/// A model's cost on credits for people: what a reply that uses tools
/// takes (30,000 tokens in, 1,500 out, none from the cache: on the high
/// side for Anthropic's, which cache), or a decision (2,000 in), rounded.
/// A role as settings names it, in a refusal.
fn role_words(role: &str) -> &'static str {
    match role {
        catalog::ANSWER => "reasoning",
        catalog::CONVERSE => "conversation",
        _ => "decisions",
    }
}

fn about(catalog: &Catalog, rate: &Rate, decides: bool) -> String {
    let (input, output, per) = if decides { (2_000.0, 0.0, "a decision") } else { (30_000.0, 1_500.0, "an answer") };
    let n = catalog.credits((input * rate.input + output * rate.output) / 1e6);
    if n < 0.1 {
        return format!("under 0.1 credit {per}");
    }
    // A credit is $0.10 (2026-11-27): a tenth of one is the least said.
    if n < 9.95 {
        // Halves up, as a person would: 0.75 is 0.8, not float's 0.7.
        let tenths = (n * 10.0 + 1e-9).round() / 10.0;
        return format!("about {tenths:.1} credits {per}");
    }
    let n = n.round() as u64;
    let n = match n {
        0..=9 => n,
        10..=99 => (n + 2) / 5 * 5,
        _ => (n + 5) / 10 * 10,
    };
    format!("about {n} credit{} {per}", if n == 1 { "" } else { "s" })
}

/// One call to the model, as `usage.jsonl` keeps it.
#[derive(Serialize, Deserialize)]
struct Used {
    /// The pod's local `YYYY-MM-DD HH:MM:SS`.
    time: String,
    /// What the call was for: `check`, later a run.
    what: String,
    model: String,
    input: u64,
    output: u64,
    #[serde(default)]
    cache_write: u64,
    #[serde(default)]
    cache_read: u64,
    /// Of `cache_write`, what was written for an hour (twice the input price).
    #[serde(default, skip_serializing_if = "is_zero")]
    cache_write_1h: u64,
    usd: f64,
    /// How long it took (model.rs, `Timing`): to its headers, its first
    /// event and its end, in ms, and Anthropic's request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ms: Option<[u64; 3]>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    request_id: String,
    /// The journal it was for (its id); empty for the pod's own (a check).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    journal: String,
    /// What in it: a thread (`2026-11-08.md#20:24`), a note, a day, an
    /// image's path; empty when the call has none of its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    item: String,
    /// Stopped or failed before its end: its input as counted, its output
    /// estimated from what came (about four characters a token).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stopped: bool,
    /// A decision's probability of yes (`Agent::decide`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    yes: Option<f64>,
    /// What it cost in Todayd's credits, on Todayd's key (CRED-8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credits: Option<f64>,
    /// What a run's call was made of; nothing for a call outside `Agent::ask`.
    #[serde(flatten)]
    made: Made,
}

/// What one call of a run (`Agent::ask`) was made of, kept with its cost:
/// for telling where a reply's tokens go without keeping any of its words
/// (the developer, 2026-11-14: the day's share of a prompt could only be
/// estimated, and a reply's calls only be grouped by their times).
#[derive(Serialize, Deserialize, Default, Clone)]
struct Made {
    /// The run the call is of, the same on each of its calls.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    run: String,
    /// Which of the run's calls, from 1.
    #[serde(default, skip_serializing_if = "is_zero")]
    round: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parts: Option<Parts>,
    /// The skills loaded when it was sent: those picked for the request,
    /// then those the run read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skills: Vec<String>,
    /// The tools called in the round before, each with the characters of
    /// its result.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    called: Vec<(String, usize)>,
    /// Why the answer stopped (`end_turn`, `tool_use`, `max_tokens`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    stop: String,
}

/// A request's parts, in characters (about four a token in English, fewer
/// in Korean).
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
struct Parts {
    /// The tools' definitions as sent, and how many.
    tools: usize,
    tools_n: usize,
    /// The system prompt: the character, skills and rules.
    system: usize,
    /// Each block after it: what the agent remembers, a note's document.
    context: Vec<usize>,
    /// My day's file, in the first message (`<day>`).
    day: usize,
    /// The rest of the conversation's text, mine and the agent's.
    said: usize,
    /// The tools' results.
    results: usize,
    /// The agent's turns sent back otherwise: its calls and thinking.
    echoed: usize,
}

/// What an image is counted as in a request, in characters: about 1,500
/// tokens, whatever its file's size.
const IMAGE_CHARS: usize = 6_000;

/// The size of a block or of a tool's result as the model reads it, in
/// characters. An image counts as `IMAGE_CHARS` and not as its base64:
/// counted as text, a 2.7 MB photo was 900,000 tokens against `MAX_FRESH`,
/// and every answer that looked at a photo over 180 KB lost its tools in
/// the next round (the developer, 2026-12-08: "find the note and update
/// with this", four replies that each looked and could do nothing more).
fn size(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => text.chars().count(),
        serde_json::Value::Array(blocks) => blocks.iter().map(size).sum(),
        block if block["type"] == "image" => IMAGE_CHARS,
        other => other.to_string().chars().count(),
    }
}

impl Parts {
    fn of(ask: &model::Ask<'_>) -> Self {
        let count = |text: &str| text.chars().count();
        let mut parts = Self {
            tools: ask.tools.iter().map(|t| t.to_string().chars().count()).sum(),
            tools_n: ask.tools.len(),
            system: count(ask.system),
            context: ask.context.iter().map(|c| count(c)).filter(|n| *n > 0).collect(),
            ..Self::default()
        };
        let text = |parts: &mut Self, first: bool, text: &str| {
            let day = if first { text.find("<day>").zip(text.rfind("</day>")).filter(|(a, b)| a < b).map_or(0, |(a, b)| count(&text[a..b])) } else { 0 };
            parts.day += day;
            parts.said += count(text) - day;
        };
        for (i, message) in ask.messages.iter().enumerate() {
            match &message["content"] {
                serde_json::Value::String(said) => text(&mut parts, i == 0, said),
                serde_json::Value::Array(blocks) => {
                    for block in blocks {
                        match block["type"].as_str() {
                            Some("text") => text(&mut parts, i == 0, block["text"].as_str().unwrap_or_default()),
                            Some("tool_result") => parts.results += size(&block["content"]),
                            _ => parts.echoed += size(block),
                        }
                    }
                }
                _ => {}
            }
        }
        parts
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Used {
    /// A call that just ended, at the pod's local time.
    fn of(what: &str, model: &str, usage: model::Usage, timing: &model::Timing, journal: &str, item: &str, stopped: bool) -> Self {
        Self {
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            what: what.into(),
            model: model.into(),
            input: usage.input,
            output: usage.output,
            cache_write: usage.cache_write,
            cache_read: usage.cache_read,
            cache_write_1h: usage.cache_write_1h,
            usd: usage.cost(model),
            ms: (timing.total_ms > 0).then_some([timing.headers_ms, timing.first_ms, timing.total_ms]),
            request_id: timing.request_id.clone(),
            journal: journal.into(),
            item: item.into(),
            stopped,
            yes: None,
            credits: None,
            made: Made::default(),
        }
    }
}

/// One call as it streams, for `Agent::ask` to record it however it ends.
#[derive(Default)]
struct Calling {
    model: String,
    usage: model::Usage,
    /// The characters of text and thinking that came.
    chars: usize,
    /// The input's tokens as estimated from the request, for a call
    /// stopped before the model counted them.
    guessed_input: u64,
    done: bool,
    made: Made,
    /// Its end is in the prompts log already (a failure, with its reason).
    logged: bool,
}

/// Records a call that didn't reach its end when it is dropped: the stream
/// dropped (its run stopped) or failed. A call that ended is recorded by
/// `ask` with its full counts.
struct Stopped<'a> {
    agent: &'a Agent,
    what: &'a str,
    journal: &'a str,
    item: &'a str,
    calling: &'a std::sync::Mutex<Calling>,
}

impl Drop for Stopped<'_> {
    fn drop(&mut self) {
        let c = self.calling.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.done {
            return;
        }
        let input = if c.usage.input == 0 && c.usage.cache_read == 0 && c.usage.cache_write == 0 { c.guessed_input } else { c.usage.input };
        let usage = model::Usage { input, output: c.usage.output.max((c.chars / 4) as u64), ..c.usage };
        if self.agent.prompts.keeps(self.journal) && !c.logged && !c.made.run.is_empty() {
            self.agent.prompts.keep(prompts::Line::new(self.journal, "answer", serde_json::json!({ "time": now(), "run": c.made.run, "round": c.made.round, "stopped": true, "chars": c.chars })));
        }
        let used = Used { made: c.made.clone(), ..Used::of(self.what, &c.model, usage, &model::Timing::default(), self.journal, self.item, true) };
        if let Err(e) = self.agent.keep(used) {
            eprintln!("Could not keep the agent's cost: {e}");
        }
    }
}

/// `$call` with `$ready`'s key for `$model` (or `key = $key` outside a
/// run), bound to `$k`; when the provider refuses Todayd's key, once more
/// with the key released again (`Agent::renew`, CRED-7), which the run
/// keeps for its next rounds. A refusal comes before anything is answered,
/// so nothing is repeated. A macro, as a closure returning a future that
/// borrows its key isn't `Send` for `tokio::spawn`.
macro_rules! keyed {
    ($agent:expr, ready = $ready:expr, $model:expr, |$k:ident| $call:expr) => {{
        let ready: &Ready = $ready;
        keyed!(@ $agent, Some(ready), $model, &ready.key($model), |$k| $call)
    }};
    ($agent:expr, key = $key:expr, $model:expr, |$k:ident| $call:expr) => {
        keyed!(@ $agent, None, $model, $key, |$k| $call)
    };
    (@ $agent:expr, $ready:expr, $model:expr, $key:expr, |$k:ident| $call:expr) => {{
        let first: &str = $key;
        let answer = {
            let $k: &str = first;
            $call
        };
        match $agent.again($ready, $model, first, &answer) {
            Some(renewed) => {
                let $k: &str = &renewed;
                $call
            }
            None => answer,
        }
    }};
}

/// The agent as a run needs it (`Agent::ready`).
#[derive(Clone)]
pub struct Ready {
    pub id: String,
    pub name: String,
    /// The reasoning model, for answers that use tools.
    pub model: String,
    /// The conversation model, which answers first: a reply that needs a
    /// tool goes to the reasoning model (`Agent::ask`).
    pub chat_model: String,
    /// The decision model, if one is picked and its key saved.
    pub decision_model: Option<String>,
    /// The guides and skills that are on: the built-in ones, until the run
    /// is given its journal's own (`in_journal`).
    pub skills: Vec<&'static skills::Skill>,
    /// What is switched off in settings, to work out what is on in a journal.
    pub off: Vec<String>,
    /// The character I described, if any (`character_of`).
    pub character: Option<String>,
    /// Each model's provider's key, by provider: shared by the run's
    /// copies, so a key released again in a round is the next round's.
    keys: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, String)>>>,
}

impl Ready {
    /// The key of the provider of `model`: one of its models.
    fn key(&self, model: &str) -> String {
        let provider = model::provider_of(model);
        self.keys.lock().unwrap().iter().find(|(p, _)| *p == provider).map_or_else(String::new, |(_, key)| key.clone())
    }

    /// `provider`'s key is `key` from now on (released again, CRED-7).
    fn renewed(&self, provider: &str, key: &str) {
        if let Some((_, held)) = self.keys.lock().unwrap().iter_mut().find(|(p, _)| *p == provider) {
            key.clone_into(held);
        }
    }

    /// As a run in the journal at `root` has it: with that journal's own
    /// skills (`skills/` there), in place of the built-in ones of their
    /// names and beside the rest.
    pub fn in_journal(mut self, root: &Path) -> Self {
        self.skills = skills::on_in(root, &self.off);
        self
    }

    /// As a run in `journal` has it: without the mail guide and its tools
    /// unless the journal's Gmail is connected (docs/epics/gmail.md).
    pub fn connected(mut self, journal: &crate::server::PodJournal) -> Self {
        if journal.mail_account().is_none() {
            self.skills.retain(|s| s.name != "mail");
        }
        self
    }

    /// What starts a post that asks it in the journal at `root`: the
    /// journal's triggers, with its name as it is now.
    pub fn triggers(&self, root: &Path) -> todayd_core::requests::Triggers {
        todayd_core::requests::Triggers::new(&todayd_core::settings::read(root).triggers, &self.name)
    }

    /// Whether the web is on: the run may go online.
    pub fn online(&self) -> bool {
        self.skills.iter().any(|s| s.tools.iter().any(|t| t == "fetch_page"))
    }

    /// Whether Python is on: the run may run code it writes.
    pub fn runs_code(&self) -> bool {
        self.skills.iter().any(|s| s.tools.iter().any(|t| t == "run_python"))
    }
}

/// What a run shows of itself as it goes, for `Agent::ask`.
pub enum Progress<'a> {
    /// The answer so far, as the model writes it.
    Text(&'a str),
    /// The model is thinking: its summary so far (empty until one comes).
    Thinking(&'a str),
    /// A tool call let through, in words, as it starts.
    Tool(String),
    /// The conversation model wanted a tool: its words so far are dropped,
    /// and the reasoning model answers from the start.
    Restart,
}

/// The tools a research gathers with: the web's, and my journal's search
/// and reads. They only read, and none counts on another's result.
const GATHERS: [&str; 9] = ["web_search", "fetch_page", "fetch_file", "research", "search_journal", "read_day", "list_days", "list_notes", "read_note"];

/// Whether a round's calls only gather, and so can run together: a
/// research looks in my journal and on the web at once.
/// What the reasoning model is told when it takes over an answer in which
/// the conversation model already used tools (`LIGHT`), `did` being each
/// call and its result.
fn already_done(did: &[String]) -> String {
    format!("(Done already for this message, before you took over: don't do these again.)\n{}", did.join("\n"))
}

fn only_gathers(calls: &[&serde_json::Value]) -> bool {
    calls.len() > 1 && calls.iter().all(|c| c["name"].as_str().is_some_and(|name| GATHERS.contains(&name)))
}

/// A call checked by the run's scope, its label shown once let through.
fn check(scope: &tools::Scope, call: &serde_json::Value, progress: &mut impl FnMut(Progress)) -> Result<Box<dyn tools::Checked>, String> {
    let checked = scope.check(call["name"].as_str().unwrap_or_default(), &call["input"])?;
    progress(Progress::Tool(checked.label()));
    Ok(checked)
}

/// A checked call run, or its refusal: the tool result's content, and
/// whether it is an error.
async fn outcome(scope: &tools::Scope, checked: Result<Box<dyn tools::Checked>, String>) -> (serde_json::Value, bool) {
    match checked {
        Ok(checked) => scope.run_content(checked).await,
        Err(why) => (serde_json::Value::String(why), true),
    }
}

pub struct Agent {
    pub(crate) dir: PathBuf,
    http: reqwest::Client,
    /// Anthropic's address: a fake one in tests (`set_anthropic`).
    anthropic: std::sync::RwLock<String>,
    /// Google's, the same way (`set_google`).
    google: std::sync::RwLock<String>,
    /// The way to the web, for the web (web.rs).
    pub web: std::sync::Arc<web::Web>,
    /// The way to my Gmail (mail.rs).
    pub mail: std::sync::Arc<mail::Mail>,
    /// One change to its files at a time.
    pub(crate) lock: Mutex<()>,
    /// Each journal's folder, by its id, for reading its usage (records.rs).
    roots: std::sync::RwLock<HashMap<String, PathBuf>>,
    /// The model for search by meaning, if the pod has one (meaning.rs).
    embedder: std::sync::RwLock<Option<std::sync::Arc<dyn crate::meaning::Embedder>>>,
    /// Every call as sent and answered, for a few days (prompts.rs).
    pub prompts: prompts::Prompts,
    /// Whether the pod is in use: a call for me holds it (activity.rs).
    activity: std::sync::RwLock<std::sync::Arc<crate::activity::Activity>>,
    /// todayd's keys, where the pod is offered them (a hosted pod of a good
    /// image): none elsewhere, so a pod of my own only ever uses mine.
    service: std::sync::RwLock<Option<std::sync::Arc<service::Service>>>,
    /// How long the router waits after a change before it looks (`notes::route`,
    /// `SETTLE`); shorter in tests (`set_settle`), which else sleep through it.
    settle: std::sync::RwLock<std::time::Duration>,
    /// How long a link I typed rests before it is summarized (`links::QUIET`);
    /// shorter in a test (`set_link_quiet`).
    link_quiet: std::sync::RwLock<chrono::TimeDelta>,
}

/// A provider's key from the service (`Settings::key_sources`).
pub const TODAYD: &str = "todayd";
/// A provider's key of my own, in the secrets.
pub const OWN: &str = "own";

/// What a web search costs, in US dollars: Brave's $5 per 1,000.
const SEARCH_USD: f64 = 0.005;
/// A search's `model` in `usage.jsonl`.
const SEARCH_MODEL: &str = "brave-search";
/// Where the day's counts on Todayd's keys are kept (`take_today`): the
/// posts read through X's API, and the web's searches.
const X_READS: &str = "x-reads.json";
const SEARCHES: &str = "searches.json";

/// The uses of one of Todayd's keys on `date`.
#[derive(Default, Serialize, Deserialize)]
struct Today {
    date: String,
    count: u32,
}

/// An id for a run's calls in `usage.jsonl` and the prompts log.
fn run_id() -> String {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    // The time in microseconds, and never the same twice.
    use std::sync::atomic::Ordering::SeqCst;
    let now = chrono::Utc::now().timestamp_micros();
    let id = LAST.try_update(SeqCst, SeqCst, |last| Some(now.max(last + 1))).map_or(now, |last| now.max(last + 1));
    format!("{id:x}")
}

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// A change refused, with a reason for people.
fn refused(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

/// Why `Agent::ready` refused a run, in words for where it was asked
/// (Todayd's credits, key or prices); `None` for a failure of the pod's.
pub fn refusal(e: &io::Error) -> Option<String> {
    (e.kind() == io::ErrorKind::InvalidInput).then(|| e.to_string())
}

impl Agent {
    /// The agent of the pod whose data is in `data`.
    pub fn new(data: &Path, anthropic: &str) -> Self {
        Self { dir: data.join("agent"), http: reqwest::Client::new(), anthropic: std::sync::RwLock::new(anthropic.to_owned()), google: std::sync::RwLock::new(model::GOOGLE_URL.to_owned()), web: std::sync::Arc::new(web::Web::new()), mail: std::sync::Arc::default(), lock: Mutex::new(()), roots: std::sync::RwLock::default(), embedder: std::sync::RwLock::default(), prompts: prompts::Prompts::new(data.join("agent").join(records::TODAY), prompts::Prompts::days_from_env()), activity: std::sync::RwLock::new(crate::activity::Activity::new()), service: std::sync::RwLock::default(), settle: std::sync::RwLock::new(notes::SETTLE), link_quiet: std::sync::RwLock::new(links::QUIET) }
    }

    /// Counts its work in `activity` from now on: the one the host asks
    /// (main.rs), made before the pod.
    pub fn set_activity(&self, activity: std::sync::Arc<crate::activity::Activity>) {
        *self.activity.write().unwrap() = activity;
    }

    /// Whether the pod is in use.
    pub fn activity(&self) -> std::sync::Arc<crate::activity::Activity> {
        self.activity.read().unwrap().clone()
    }

    /// Held while a call or a run for me goes on; `None` for upkeep.
    fn working(&self, what: &str) -> Option<crate::activity::Work> {
        self.activity().work_unless_upkeep(what)
    }

    /// Offers Todayd's keys from now on, released by `release` when a run
    /// first needs one (main.rs: KMS, in a sandbox; tests: a stand-in), at
    /// the prices of the catalog `catalogs` gives, asked for at once.
    pub fn offer_service(&self, release: std::sync::Arc<dyn service::Release>, catalogs: service::Catalogs) {
        let service = std::sync::Arc::new(service::Service::new(release, catalogs));
        service.fetch_soon();
        *self.service.write().unwrap() = Some(service);
    }

    /// Forgets Todayd's keys held: the next run releases them again (an
    /// unlock: a key replaced in KMS is taken then, CRED-7).
    pub fn forget_service_keys(&self) {
        if let Some(service) = self.service.read().unwrap().clone() {
            service.forget();
        }
    }

    /// Counts Todayd's keys' calls and searches in `meter` from now on
    /// (CRED-3), drawn from the control plane: once offered them.
    pub fn count_credits(&self, meter: std::sync::Arc<service::Meter>) {
        if let Some(service) = self.service.read().unwrap().as_ref() {
            service.set_meter(meter);
        }
    }

    /// The meter of Todayd's credits, if they are counted.
    pub fn meter(&self) -> Option<std::sync::Arc<service::Meter>> {
        self.service.read().unwrap().as_ref()?.meter()
    }

    /// The session's end: the meter's last report sent (blocks).
    pub fn end_session(&self) {
        if let Some(meter) = self.meter() {
            meter.finish();
        }
    }

    /// todayd's catalog if it is held: none off Todayd's keys, or not had yet.
    fn catalog_held(&self) -> Option<std::sync::Arc<Catalog>> {
        self.service.read().unwrap().as_ref()?.catalog_held()?.ok()
    }

    /// `settings` with "Recommended" made the default it follows: the
    /// catalog's, if there is one, else the pod's own.
    fn resolved(settings: &Settings, catalog: Option<&Catalog>) -> Settings {
        let mut run = settings.clone();
        let (answer, converse, decide) = match catalog {
            Some(c) => (c.defaults.answer.clone(), c.defaults.converse.clone(), Some(c.defaults.decide.clone())),
            None => (model::DEFAULT.to_owned(), model::DEFAULT_CHAT.to_owned(), None),
        };
        if run.model == RECOMMENDED {
            run.model = answer;
        }
        if run.chat_model.as_deref() == Some(RECOMMENDED) {
            run.chat_model = Some(converse);
        }
        if run.decision_model.as_deref() == Some(RECOMMENDED) {
            run.decision_model = decide;
        }
        run
    }

    /// The settings a run has: "Recommended" resolved, by the catalog had
    /// now (blocking, the first time). A model on Todayd's key is on its
    /// catalog, or the run is refused, in words for where it was asked; a
    /// decision model that isn't is left out.
    fn for_run(&self, settings: &Settings) -> Result<Settings, String> {
        let service = self.service.read().unwrap().clone();
        let (catalog, failed) = match service.map(|s| s.catalog()) {
            Some(Ok(c)) => (Some(c), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        let mut run = Self::resolved(settings, catalog.as_deref());
        for (id, role) in [(run.model.clone(), catalog::ANSWER), (run.chat_model(), catalog::CONVERSE)] {
            let provider = model::provider_of(&id);
            if !self.todayds(&run, provider) {
                continue;
            }
            if let Some(why) = &failed {
                return Err(format!("Todayd's prices couldn't be had: {why}"));
            }
            if catalog.as_ref().is_some_and(|c| c.rate(&id).is_none()) {
                let name = model::model(&id).map_or(id.as_str(), |m| m.name);
                return Err(format!("{name} isn't on Todayd's credits: pick another model in settings, or use your own {} key", model::provider_name(provider)));
            }
            if catalog.as_ref().is_some_and(|c| c.offers(&id, role).is_none()) {
                let name = model::model(&id).map_or(id.as_str(), |m| m.name);
                return Err(format!("{name} isn't for {} on Todayd's credits: pick another model in settings, or use your own {} key", role_words(role), model::provider_name(provider)));
            }
        }
        if let Some(id) = run.decision_model.clone() {
            if self.todayds(&run, model::provider_of(&id)) && !catalog.as_ref().is_some_and(|c| c.offers(&id, catalog::DECIDE).is_some()) {
                run.decision_model = None;
            }
        }
        // On Todayd's keys there is always one: the catalog's (a pod set to none before 2026-12-01 included).
        if run.decision_model.is_none() && self.decides_always(&run, catalog.as_deref()) {
            run.decision_model = catalog.as_ref().map(|c| c.defaults.decide.clone());
        }
        Ok(run)
    }

    /// Whether a decision model is always used (the developer, 2026-12-01: "with Todayd, the decision model is
    /// a must"): its catalog's decision model is on Todayd's key. Settings then offers no None.
    fn decides_always(&self, settings: &Settings, catalog: Option<&Catalog>) -> bool {
        catalog.is_some_and(|c| self.todayds(settings, model::provider_of(&c.defaults.decide)))
    }

    /// Whether the pod is offered Todayd's keys.
    pub fn offers_service(&self) -> bool {
        self.service.read().unwrap().is_some()
    }

    /// Calls Anthropic at `url` from now on (tests: a fake).
    pub fn set_anthropic(&self, url: &str) {
        url.clone_into(&mut self.anthropic.write().unwrap());
    }

    /// The router waits `time` after a change from now on (tests: a moment).
    pub fn set_settle(&self, time: std::time::Duration) {
        *self.settle.write().unwrap() = time;
    }

    /// A typed link is summarized once it rested `time` from now on (tests: a moment).
    pub fn set_link_quiet(&self, time: std::time::Duration) {
        *self.link_quiet.write().unwrap() = chrono::TimeDelta::from_std(time).unwrap_or(links::QUIET);
    }

    pub(crate) fn link_quiet(&self) -> chrono::TimeDelta {
        *self.link_quiet.read().unwrap()
    }

    pub(crate) fn settle(&self) -> std::time::Duration {
        *self.settle.read().unwrap()
    }

    /// Embeds with `embedder` from now on, for search by meaning.
    pub fn set_embedder(&self, embedder: std::sync::Arc<dyn crate::meaning::Embedder>) {
        *self.embedder.write().unwrap() = Some(embedder);
    }

    /// The model for search by meaning; `None` if the pod has none.
    pub fn embedder(&self) -> Option<std::sync::Arc<dyn crate::meaning::Embedder>> {
        self.embedder.read().unwrap().clone()
    }

    /// Calls Google at `url` from now on (tests: a fake).
    pub fn set_google(&self, url: &str) {
        url.clone_into(&mut self.google.write().unwrap());
    }

    /// Where the provider of `model` is reached.
    fn base(&self, model: &str) -> String {
        if model::provider_of(model) == model::GOOGLE { self.google.read().unwrap().clone() } else { self.anthropic.read().unwrap().clone() }
    }

    /// The providers of the reasoning and the conversation model: one, or
    /// the reasoning model's first.
    fn providers(settings: &Settings) -> Vec<&'static str> {
        let mut providers = vec![model::provider_of(&settings.model)];
        let chat = model::provider_of(&settings.chat_model());
        if !providers.contains(&chat) {
            providers.push(chat);
        }
        providers
    }

    /// The providers whose keys settings asks for: its two models', then
    /// its decision model's, which it can do without.
    fn key_providers(settings: &Settings) -> Vec<&'static str> {
        let mut providers = Self::providers(settings);
        if let Some(m) = settings.decision_model.as_deref().and_then(model::decides).filter(|m| !providers.contains(&m.provider)) {
            providers.push(m.provider);
        }
        providers
    }

    /// Its settings; `None` until it is named.
    fn settings(&self) -> io::Result<Option<Settings>> {
        match fs::read_to_string(self.dir.join(SETTINGS)) {
            Ok(text) => {
                let mut settings: Settings = serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{SETTINGS}: {e}")))?;
                // A model picked by name before another took its place (`model::renamed`).
                settings.model = model::renamed(&settings.model).to_owned();
                settings.chat_model = settings.chat_model.map(|id| model::renamed(&id).to_owned());
                Ok(Some(settings))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn save(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        journal::atomic_write(&self.dir.join(SETTINGS), &serde_json::to_vec_pretty(settings).map_err(io::Error::other)?)
    }

    /// My own key for `provider`, in the secrets.
    fn own_key(&self, provider: &str) -> Option<String> {
        secrets::get(&self.dir, &format!("{provider}.key"))
    }

    /// Whether `provider`'s key is Todayd's: said so in settings, or not
    /// said and the pod offered Todayd's keys. Never one for the other: a
    /// key that fails isn't replaced by the other source.
    fn todayds(&self, settings: &Settings, provider: &str) -> bool {
        match settings.key_sources.get(provider).map(String::as_str) {
            Some(TODAYD) => true,
            Some(_) => false,
            None => self.offers_service(),
        }
    }

    /// Whether a run would have `provider`'s key: Todayd's offered, or
    /// mine saved. Releases nothing.
    fn has_key(&self, settings: &Settings, provider: &str) -> bool {
        if self.todayds(settings, provider) { self.offers_service() } else { self.own_key(provider).is_some() }
    }

    /// `provider`'s key for a run: `None` if mine isn't saved, an error if
    /// todayd's couldn't be had, in words for where it was asked. Todayd's
    /// is released the first time it is needed (service.rs), so a pod on
    /// my own keys never holds it. Blocks then, once.
    fn key(&self, settings: &Settings, provider: &str) -> Result<Option<String>, String> {
        if !self.todayds(settings, provider) {
            return Ok(self.own_key(provider));
        }
        let service = self.service.read().unwrap().clone();
        let Some(service) = service else {
            return Err(format!("This pod has no key of Todayd's for {}: add your own in settings", model::provider_name(provider)));
        };
        let key = service.key(provider).map_err(|why| format!("Todayd's key for {} couldn't be had: {why}", model::provider_name(provider)))?;
        // Credits held for it, or drawn now (CRED-3).
        service.spendable()?;
        Ok(Some(key.text().to_owned()))
    }

    /// todayd's key for `provider` in place of `refused`, which the
    /// provider just refused: released again (CRED-7, a key replaced in
    /// KMS and the old one revoked while a session held it). `None` when
    /// `provider` isn't on Todayd's key, or the release brings no other.
    fn renew(&self, provider: &str, refused: &str) -> Option<String> {
        let service = self.service.read().unwrap().clone()?;
        if !self.todayds(&self.settings().ok().flatten().unwrap_or_default(), provider) {
            return None;
        }
        let key = service.renewed(provider, refused)?;
        eprintln!("Todayd's key for {} was refused: released again, and asked again with it", model::provider_name(provider));
        Some(key.text().to_owned())
    }

    /// The key to call `model` again with when `answer` is its provider's
    /// refusal of Todayd's `key` (`keyed!`).
    /// The run's `ready`, if any, has it from then on.
    fn again<T>(&self, ready: Option<&Ready>, model: &str, key: &str, answer: &Result<T, model::Failure>) -> Option<String> {
        let Err(failure) = answer else { return None };
        let provider = model::provider_of(model);
        let renewed = model::key_refused(&failure.0).filter(|p| *p == provider).and_then(|p| self.renew(p, key))?;
        if let Some(ready) = ready {
            ready.renewed(provider, &renewed);
        }
        Some(renewed)
    }

    /// The web as a run has it: with the search key, if it has one. A
    /// failure to have Todayd's is said by the search itself, as no key.
    pub fn online(self: &std::sync::Arc<Self>) -> web::Online {
        let settings = self.settings().ok().flatten().unwrap_or_default();
        let key = match self.key(&settings, SEARCH) {
            Ok(key) => key,
            Err(why) => {
                eprintln!("{why}");
                None
            }
        };
        // Each search is kept in `usage.jsonl`, on either key (CRED-5).
        let agent = std::sync::Arc::downgrade(self);
        let searched = key.is_some().then(|| {
            std::sync::Arc::new(move |journal: &str, item: &str| {
                if let Some(agent) = agent.upgrade()
                    && let Err(e) = agent.searched(journal, item)
                {
                    eprintln!("Could not keep a search's cost: {e}");
                }
            }) as web::Searched
        });
        // A search key of Todayd's refused is released again (CRED-7).
        let renew = key.is_some().then(|| {
            let agent = std::sync::Arc::downgrade(self);
            std::sync::Arc::new(move |refused: &str| agent.upgrade()?.renew(SEARCH, refused)) as web::Renew
        });
        // On Todayd's key a day has `web::SEARCHES_A_DAY` searches; my own is mine to spend.
        let take = (key.is_some() && self.todayds(&settings, SEARCH)).then(|| {
            let agent = std::sync::Arc::downgrade(self);
            std::sync::Arc::new(move || agent.upgrade().is_some_and(|agent| !agent.todayds(&agent.settings().ok().flatten().unwrap_or_default(), SEARCH) || agent.take_today(SEARCHES, web::SEARCHES_A_DAY))) as web::Take
        });
        web::Online { web: self.web.clone(), key, searched, renew, take, read_html: None, x: self.x() }
    }

    /// The key for X's API as a run has it (x.rs), Todayd's or mine as
    /// Brave's is (`key_sources`), if there is one: with the day's limit,
    /// and each read's cost kept. Todayd's is released when a long post
    /// first needs it, not here: most runs read none.
    fn x(self: &std::sync::Arc<Self>) -> Option<web::XKey> {
        let settings = self.settings().ok().flatten().unwrap_or_default();
        if !self.has_key(&settings, x::X) {
            return None;
        }
        let (keyer, renewer, taker, payer) = (std::sync::Arc::downgrade(self), std::sync::Arc::downgrade(self), std::sync::Arc::downgrade(self), std::sync::Arc::downgrade(self));
        Some(web::XKey {
            key: std::sync::Arc::new(move || {
                let agent = keyer.upgrade()?;
                let settings = agent.settings().ok().flatten().unwrap_or_default();
                agent.key(&settings, x::X).unwrap_or_else(|why| {
                    eprintln!("{why}");
                    None
                })
            }),
            renew: std::sync::Arc::new(move |refused: &str| renewer.upgrade()?.renew(x::X, refused)),
            take: std::sync::Arc::new(move || taker.upgrade().is_some_and(|agent| !agent.todayds(&agent.settings().ok().flatten().unwrap_or_default(), x::X) || agent.take_today(X_READS, x::READS_A_DAY))),
            paid: std::sync::Arc::new(move |journal: &str, item: &str| {
                if let Some(agent) = payer.upgrade()
                    && let Err(e) = agent.read_post(journal, item)
                {
                    eprintln!("Could not keep the cost of a post read on X: {e}");
                }
            }),
        })
    }

    /// Takes one of today's uses of a key of Todayd's, counted in `file`
    /// of the agent's folder, or says there is none left: `most` a day for
    /// this pod, which is one person's (the developer, 2026-12-20: who is
    /// on Todayd's credits is held to a day's limit, 100 posts read on X
    /// and 200 searches for now; on a key of my own there is none, the
    /// callers' rule). Counted when asked, so a use that fails counts too:
    /// the limit holds whatever the provider answers. By the pod's day.
    fn take_today(&self, file: &str, most: u32) -> bool {
        let _guard = self.lock.lock().unwrap();
        let path = self.dir.join(file);
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let mut uses: Today = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        if uses.date != today {
            uses = Today { date: today, count: 0 };
        }
        if uses.count >= most {
            return false;
        }
        uses.count += 1;
        let saved = fs::create_dir_all(&self.dir).and_then(|()| journal::atomic_write(&path, &serde_json::to_vec(&uses).map_err(io::Error::other)?));
        // Not counted, not used: a count that can't be kept is no limit.
        saved.inspect_err(|e| eprintln!("Could not keep the day's count in {file}: {e}")).is_ok()
    }

    /// One post read through X's API, kept as a line of `usage.jsonl` at
    /// X's price (`x::READ_USD`); on Todayd's key, counted in credits too.
    fn read_post(&self, journal: &str, item: &str) -> io::Result<()> {
        let mut credits = None;
        if let Some(service) = self.service.read().unwrap().clone()
            && self.todayds(&self.settings().ok().flatten().unwrap_or_default(), x::X)
        {
            credits = service.charge_post(x::READ_USD);
        }
        let used = Used { time: now(), what: "post".into(), model: x::READ_MODEL.into(), input: 0, output: 0, cache_write: 0, cache_read: 0, cache_write_1h: 0, usd: x::READ_USD, ms: None, request_id: String::new(), journal: journal.into(), item: item.into(), stopped: false, yes: None, credits, made: Made::default() };
        self.append(&used)
    }

    /// One web search made, kept as a line of `usage.jsonl` at Brave's
    /// price (`SEARCH_USD`); on Todayd's key, counted in credits too.
    fn searched(&self, journal: &str, item: &str) -> io::Result<()> {
        let mut credits = None;
        if let Some(service) = self.service.read().unwrap().clone()
            && self.todayds(&self.settings().ok().flatten().unwrap_or_default(), SEARCH)
        {
            credits = service.charge_search();
        }
        let used = Used { time: now(), what: "search".into(), model: SEARCH_MODEL.into(), input: 0, output: 0, cache_write: 0, cache_read: 0, cache_write_1h: 0, usd: SEARCH_USD, ms: None, request_id: String::new(), journal: journal.into(), item: item.into(), stopped: false, yes: None, credits, made: Made::default() };
        self.append(&used)
    }

    /// The provider whose key of my own failed, by `failure`'s words, when
    /// todayd's could be used in its place: for "Use Todayd's instead",
    /// never taken by itself (CRED-5).
    pub fn instead(&self, failure: &str) -> Option<String> {
        let provider = model::key_failed(failure)?;
        let settings = self.settings().ok().flatten().unwrap_or_default();
        (self.offers_service() && !self.todayds(&settings, provider)).then(|| provider.to_owned())
    }

    /// What devices may know of it: everything but the key.
    pub fn info(&self) -> io::Result<AgentInfo> {
        let named = self.settings()?;
        let picked = named.clone().unwrap_or_default();
        let chat = picked.chat_model();
        let catalog = self.catalog_held();
        // What a run would have, by the catalog held: nothing is asked for.
        let settings = Self::resolved(&picked, catalog.as_deref());
        let name_of = |id: &str| model::model(id).map_or(String::new(), |m| m.name.to_owned());
        let recommended = {
            let all = Self::resolved(&Settings { model: RECOMMENDED.into(), chat_model: Some(RECOMMENDED.into()), decision_model: Some(RECOMMENDED.into()), ..picked.clone() }, catalog.as_deref());
            Recommended { model: name_of(&all.model), chat_model: name_of(&all.chat_model()), decision_model: all.decision_model.as_deref().map(name_of).unwrap_or_default() }
        };
        // On Todayd's key, Todayd's models for that role in credits; on mine, every model in dollars.
        let on_credits = |m: &model::Model, role: &str| catalog.as_ref().filter(|_| self.todayds(&picked, m.provider)).map(|c| (c.clone(), c.offers(m.id, role).cloned()));
        // What Recommended stands for in each role, by id.
        let stands_for = {
            let all = Self::resolved(&Settings { model: RECOMMENDED.into(), chat_model: Some(RECOMMENDED.into()), decision_model: Some(RECOMMENDED.into()), ..picked.clone() }, catalog.as_deref());
            move |role: &str| match role {
                catalog::ANSWER => Some(all.model.clone()),
                catalog::CONVERSE => Some(all.chat_model()),
                _ => all.decision_model.clone(),
            }
        };
        let choices = |role: &str| {
            let decides = role == catalog::DECIDE;
            let mut list: Vec<ModelChoice> = model::MODELS
                .iter()
                .filter(|m| m.decides == decides)
                .filter_map(|m| match on_credits(m, role) {
                    Some((c, Some(rate))) => Some(ModelChoice { id: m.id.into(), label: format!("{} ({})", m.name, about(&c, &rate, m.decides)) }),
                    Some((_, None)) => None,
                    None => Some(ModelChoice { id: m.id.into(), label: format!("{} (${} / ${})", m.name, m.input, m.output) }),
                })
                .collect();
            // Recommended first, as the model it stands for, which then isn't listed twice (the developer's
            // screenshot, 2026-12-01: "Recommended: Gemini Helium" and "Gemini Helium" one under the
            // other). None for a decision model off Todayd's keys, where it stands for nothing.
            if let Some(id) = stands_for(role) {
                let label = match list.iter().position(|c| c.id == id) {
                    Some(i) => format!("Recommended: {}", list.remove(i).label),
                    None => format!("Recommended: {}", model::model(&id).map_or(id.as_str(), |m| m.name)),
                };
                list.insert(0, ModelChoice { id: RECOMMENDED.into(), label });
            }
            list
        };
        // A model picked by name that Recommended stands for now shows as Recommended, its one line.
        let shown = |id: &str, role: &str| if id != RECOMMENDED && stands_for(role).as_deref() == Some(id) { RECOMMENDED.to_owned() } else { id.to_owned() };
        Ok(AgentInfo {
            named: named.is_some(),
            has_key: Self::providers(&settings).iter().all(|p| self.has_key(&settings, p)),
            keys: Self::key_providers(&settings)
                .iter()
                .map(|p| KeyInfo { provider: (*p).into(), name: model::provider_name(p).into(), has_key: self.has_key(&settings, p), todayds: self.todayds(&settings, p) })
                .collect(),
            has_search_key: self.has_key(&settings, SEARCH),
            search_todayds: self.todayds(&settings, SEARCH),
            has_x_key: self.has_key(&settings, x::X),
            x_todayds: self.todayds(&settings, x::X),
            offers_todayds: self.offers_service(),
            lessons: false,
            models: choices(catalog::ANSWER),
            chat_models: choices(catalog::CONVERSE),
            decision_model: if recommended.decision_model.is_empty() && picked.decision_model.as_deref() == Some(RECOMMENDED) {
                String::new()
            } else if picked.decision_model.is_none() && self.decides_always(&picked, catalog.as_deref()) {
                RECOMMENDED.into()
            } else {
                shown(&picked.decision_model.clone().unwrap_or_default(), catalog::DECIDE)
            },
            decision_required: self.decides_always(&picked, catalog.as_deref()),
            decision_models: choices(catalog::DECIDE),
            recommended,
            in_credits: catalog.is_some() && model::MODELS.iter().any(|m| self.todayds(&picked, m.provider)),
            cost: AgentCost { credits: self.meter().and_then(|m| m.credits()).map(|(left, granted)| todayd_core::sync::api::CreditsLeft { left, granted }), ..self.cost()? },
            // What has a switch: the tools that reach beyond the journal,
            // then the skills. A tool guide has none.
            skills: skills::all()
                .iter()
                .filter(|s| s.kind != skills::Kind::Guide)
                .map(|s| SkillInfo {
                    name: s.name.clone(),
                    title: s.title.clone(),
                    description: s.description.clone(),
                    on: !settings.skills_off.contains(&s.name),
                    tool: s.kind == skills::Kind::Switch,
                    needs: skills::needs(s, &settings.skills_off).map(|tool| tool.title.clone()),
                })
                .collect(),
            id: settings.id,
            name: settings.name,
            character: settings.character.unwrap_or_default(),
            chat_model: shown(&chat, catalog::CONVERSE),
            provider: model::provider_of(&settings.model).into(),
            model: shown(&picked.model, catalog::ANSWER),
            check: picked.check.map(|check| AgentCheck { instead: check.error.as_deref().and_then(|e| self.instead(e)), ..check }),
            to_recommended: Vec::new(),
        })
    }

    /// Names it, picks its model or saves its key: whatever `change` gives.
    /// Changing it in any way names it, with the name offered if none is
    /// given. A new model or key forgets the last check.
    pub fn change(&self, change: AgentChange) -> io::Result<AgentInfo> {
        {
            let _guard = self.lock.lock().unwrap();
            let mut settings = self.settings()?.unwrap_or_default();
            if let Some(name) = change.name {
                let name = name.trim();
                if name.is_empty() || name.chars().any(char::is_control) {
                    return Err(refused("The agent needs a name on one line"));
                }
                if name.chars().count() > MAX_NAME {
                    return Err(refused(format!("A name of at most {MAX_NAME} characters, please")));
                }
                // A name offered brings its own character: the one I
                // described for another name goes.
                if name != settings.name && CHARACTERS.iter().any(|(n, ..)| *n == name) {
                    settings.character = None;
                }
                name.clone_into(&mut settings.name);
            }
            if let Some(character) = change.character {
                let character = character.trim();
                if character.chars().any(char::is_control) {
                    return Err(refused("The agent's character on one line, please"));
                }
                if character.chars().count() > MAX_CHARACTER {
                    return Err(refused(format!("A character of at most {MAX_CHARACTER} characters, please")));
                }
                settings.character = (!character.is_empty()).then(|| character.to_owned());
            }
            // The sources first: a model is judged on the key it will have.
            let mut moved_to_todayds = false;
            for (provider, source) in change.key_sources.unwrap_or_default() {
                let known = provider == SEARCH || provider == x::X || model::MODELS.iter().any(|m| m.provider == provider);
                if !known {
                    return Err(refused(format!("The pod doesn't know the provider {provider}")));
                }
                match source.as_str() {
                    TODAYD if !self.offers_service() => return Err(refused("This pod isn't offered Todayd's keys")),
                    TODAYD | OWN => {}
                    _ => return Err(refused(format!("A key is Todayd's or your own, not {source}"))),
                }
                moved_to_todayds |= source == TODAYD && !self.todayds(&settings, &provider);
                settings.key_sources.insert(provider, source);
                settings.check = None;
            }
            let catalog = self.catalog_held();
            // A model on Todayd's key that isn't on Todayd's catalog is refused.
            let on_credits = |settings: &Settings, id: &str, role: &str| match (&catalog, model::model(id)) {
                (Some(c), Some(m)) if self.todayds(settings, m.provider) && c.rate(id).is_none() => {
                    Err(refused(format!("{} isn't on Todayd's credits: use your own {} key for it", m.name, model::provider_name(m.provider))))
                }
                (Some(c), Some(m)) if self.todayds(settings, m.provider) && c.offers(id, role).is_none() => {
                    Err(refused(format!("{} isn't for {} on Todayd's credits: use your own {} key for it", m.name, role_words(role), model::provider_name(m.provider))))
                }
                _ => Ok(()),
            };
            if let Some(id) = change.model {
                if id != RECOMMENDED && model::writes(&id).is_none() {
                    return Err(refused(format!("The pod doesn't know the model {id}")));
                }
                on_credits(&settings, &id, catalog::ANSWER)?;
                if id != settings.model {
                    // The conversation model stays what it was.
                    settings.chat_model = Some(settings.chat_model());
                    settings.model = id;
                    if settings.model != RECOMMENDED {
                        model::provider_of(&settings.model).clone_into(&mut settings.provider);
                    }
                    settings.check = None;
                }
            }
            if let Some(id) = change.chat_model {
                if id != RECOMMENDED && model::writes(&id).is_none() {
                    return Err(refused(format!("The pod doesn't know the model {id}")));
                }
                on_credits(&settings, &id, catalog::CONVERSE)?;
                settings.chat_model = Some(id);
            }
            if let Some(id) = change.decision_model {
                if id.is_empty() && self.decides_always(&settings, catalog.as_deref()) {
                    return Err(refused("On Todayd's keys a decision model is always used"));
                }
                if !id.is_empty() && id != RECOMMENDED && model::decides(&id).is_none() {
                    return Err(refused(format!("The pod doesn't know the decision model {id}")));
                }
                on_credits(&settings, &id, catalog::DECIDE)?;
                settings.decision_model = (!id.is_empty()).then_some(id);
            }
            if let Some(key) = change.key {
                // Whose key it is: the reasoning model's provider's, unless said.
                let provider = match change.key_provider.as_deref() {
                    None => model::provider_of(&Self::resolved(&settings, catalog.as_deref()).model),
                    Some(p) => model::MODELS.iter().map(|m| m.provider).find(|known| *known == p).ok_or_else(|| refused(format!("The pod doesn't know the provider {p}")))?,
                };
                let name = format!("{provider}.key");
                match key.trim() {
                    "" => secrets::remove(&self.dir, &name)?,
                    key => secrets::set(&self.dir, &name, key)?,
                }
                settings.check = None;
            }
            if let Some(key) = change.search_key {
                let name = format!("{SEARCH}.key");
                match key.trim() {
                    "" => secrets::remove(&self.dir, &name)?,
                    key => secrets::set(&self.dir, &name, key)?,
                }
            }
            if let Some(key) = change.x_key {
                let name = format!("{}.key", x::X);
                match key.trim() {
                    "" => secrets::remove(&self.dir, &name)?,
                    key => secrets::set(&self.dir, &name, key)?,
                }
            }
            for (name, on) in change.skills.unwrap_or_default() {
                if !skills::find(&name).is_some_and(|s| s.kind != skills::Kind::Guide) {
                    return Err(refused(format!("The pod has no skill named {name}")));
                }
                settings.skills_off.retain(|s| *s != name);
                if !on {
                    settings.skills_off.push(name);
                }
            }
            // A model picked that a provider moved to Todayd's keys can't
            // have goes back to Recommended, said in the answer (CRED-5).
            let mut to_recommended = Vec::new();
            if moved_to_todayds {
                let off = |settings: &Settings, id: &str, role: &str| id != RECOMMENDED && on_credits(settings, id, role).is_err();
                if off(&settings, &settings.model.clone(), catalog::ANSWER) {
                    to_recommended.push(settings.model.clone());
                    settings.model = RECOMMENDED.into();
                }
                if let Some(chat) = settings.chat_model.clone().filter(|id| off(&settings, id, catalog::CONVERSE)) {
                    to_recommended.push(chat);
                    settings.chat_model = Some(RECOMMENDED.into());
                }
                if let Some(decides) = settings.decision_model.clone().filter(|id| off(&settings, id, catalog::DECIDE)) {
                    to_recommended.push(decides);
                    settings.decision_model = Some(RECOMMENDED.into());
                }
            }
            self.save(&settings)?;
            to_recommended.dedup();
            let named = to_recommended.iter().map(|id| model::model(id).map_or(id.clone(), |m| m.name.to_owned())).collect();
            drop(_guard);
            Ok(AgentInfo { to_recommended: named, ..self.info()? })
        }
    }

    /// Who answers and on which model, with its key: `None` until it has a
    /// key. The key stays in the pod's process.
    pub fn ready(&self) -> io::Result<Option<Ready>> {
        let settings = self.for_run(&self.settings()?.unwrap_or_default()).map_err(refused)?;
        let skills = settings.skills_on();
        let chat_model = settings.chat_model();
        // todayd's key that can't be had is said where the request is,
        // never made up for by mine (docs/epics/beta-credits.md, The shape).
        let mut keys = Vec::new();
        for p in Self::providers(&settings) {
            match self.key(&settings, p).map_err(refused)? {
                Some(key) => keys.push((p, key)),
                None => return Ok(None),
            }
        }
        // The decision model with its key, or none: the agent answers without one.
        let deciding = settings.decision_model.as_deref().and_then(model::decides).and_then(|m| self.key(&settings, m.provider).ok().flatten().map(|key| (m, key)));
        Ok(Some(keys).map(|mut keys| {
            let decision_model = deciding.map(|(m, key)| {
                if !keys.iter().any(|(p, _)| *p == m.provider) {
                    keys.push((m.provider, key));
                }
                m.id.to_owned()
            });
            Ready { id: settings.id, name: settings.name, model: settings.model, chat_model, decision_model, skills, off: settings.skills_off, character: settings.character, keys: std::sync::Arc::new(std::sync::Mutex::new(keys)) }
        }))
    }

    /// Who would answer, with no keys and nothing asked for: for requests
    /// and jobs that `ready` refused (`refusal`), to say why where they
    /// were asked (CRED-4).
    pub fn unready(&self) -> io::Result<Ready> {
        let settings = Self::resolved(&self.settings()?.unwrap_or_default(), self.catalog_held().as_deref());
        let chat_model = settings.chat_model();
        Ok(Ready { skills: settings.skills_on(), id: settings.id, name: settings.name, model: settings.model, chat_model, decision_model: None, off: settings.skills_off, character: settings.character, keys: std::sync::Arc::default() })
    }

    /// Asks the model as `ready`, keeping each call's cost under `what`;
    /// `progress` gets the answer so far as it is written, and each tool
    /// call as it starts. When the model asks for tools, `scope` checks
    /// each call and runs those it lets through (tools/); the model is
    /// asked again with the results, up to `MAX_ROUNDS` times. The answer
    /// is the last response's text. The key stays here: tools never see it.
    pub async fn ask(&self, ready: &Ready, what: &str, ask: model::Ask<'_>, progress: impl FnMut(Progress), scope: &tools::Scope) -> Result<String, model::Failure> {
        self.asked(ready, what, ask, progress, scope, false).await
    }

    /// `ask` for an answer that is used whole or not at all (a document,
    /// its changes): one that stopped at its token limit fails, where a
    /// reply cut short is still a reply. Until 2026-11-19 a document cut
    /// off there would have been taken for the document, its end lost; a
    /// reorganized note came within 1,100 tokens of it.
    pub async fn ask_whole(&self, ready: &Ready, what: &str, ask: model::Ask<'_>, scope: &tools::Scope) -> Result<String, model::Failure> {
        self.asked(ready, what, ask, |_| {}, scope, true).await
    }

    async fn asked(&self, ready: &Ready, what: &str, mut ask: model::Ask<'_>, mut progress: impl FnMut(Progress), scope: &tools::Scope, whole: bool) -> Result<String, model::Failure> {
        // The whole run, its tools (Python, the web) between the calls too.
        let _working = self.working(what);
        // The conversation model answers first; once a reply needs a tool,
        // the reasoning model takes the whole answer over.
        let mut chatting = ready.chat_model != ready.model;
        // What it is given, for fetch_page's check: only an address in it.
        scope.given(&serde_json::Value::Array(ask.messages.clone()));
        // And what of it is mine, for fetch_file's check of an address the run wrote: none may hold a run of it.
        scope.private(&serde_json::json!([ask.system, ask.context, ask.messages]));
        let (journal, item) = (scope.journal_id(), scope.item());
        let mut shown: Option<Vec<serde_json::Value>> = None;
        // The run's calls are kept under one id, each with what it was made of.
        let run = run_id();
        let mut called: Vec<(String, usize)> = Vec::new();
        // The input no cache held, over the rounds so far (`MAX_FRESH`).
        let mut fresh = 0u64;
        // The conversation as it began, and what the conversation model
        // then did itself (`LIGHT`): the reasoning model, taking over,
        // starts from the first and is told the second.
        let began = chatting.then(|| ask.messages.clone());
        let mut did: Vec<String> = Vec::new();
        // Told to answer from what it has (`READ_ENOUGH`, `LAST_ROUND`):
        // with `ask.answer_now` the request holds it to that too, at once
        // or, on a model told in words first (`model::holds_last_round`),
        // after a round that called a tool all the same, which is one
        // round more than `MAX_ROUNDS`.
        let mut told = false;
        for round in 1..=MAX_ROUNDS + 1 {
            let model = if chatting { &ready.chat_model } else { &ready.model };
            // Recorded however it ends: dropped (a link summary whose link
            // went) or failed midway, from the counts so far (the
            // developer, 2026-11-08: every call's cost, per feature).
            let guessed_input = ((ask.system.len() + ask.context.iter().map(String::len).sum::<usize>() + serde_json::to_string(&ask.messages).map_or(0, |m| m.len())) / 4) as u64;
            let base = self.base(model);
            // The tools as the scope shows them now: more once a skill was
            // loaded in the round before (`tools::Scope::lazy`).
            let asking = model::Ask { system: ask.system, context: ask.context, messages: std::mem::take(&mut ask.messages), tools: shown.as_deref().unwrap_or(ask.tools), max_tokens: ask.max_tokens, effort: ask.effort, answer_now: ask.answer_now, long_cache: ask.long_cache, once: ask.once || (chatting && round == 1) };
            let made = Made { run: run.clone(), round: round as u64, parts: Some(Parts::of(&asking)), skills: scope.loaded(), called: std::mem::take(&mut called), stop: String::new() };
            let calling = std::sync::Mutex::new(Calling { model: model.clone(), guessed_input, made: made.clone(), ..Calling::default() });
            let _record = Stopped { agent: self, what, journal: &journal, item: &item, calling: &calling };
            self.sent(what, model, &run, round as u64, &journal, &item, &asking, Some(&made));
            let answer = keyed!(self, ready = ready, model, |key| {
                    model::stream(&self.http, model::At { base: &base, key }, model, &asking, |grew| match grew {
                        model::Streamed::Text(text) => {
                            calling.lock().unwrap().chars = text.len();
                            progress(Progress::Text(text));
                        }
                        model::Streamed::Thinking(summary) => {
                            calling.lock().unwrap().chars += 1;
                            progress(Progress::Thinking(summary));
                        }
                        model::Streamed::Usage(model, usage) => {
                            let mut c = calling.lock().unwrap();
                            model.clone_into(&mut c.model);
                            c.usage = usage;
                        }
                    })
                    .await
                });
            ask.messages = asking.messages;
            {
                // Refused before it started (a bad key, a 4xx): nothing was billed.
                let mut c = calling.lock().unwrap();
                if answer.is_err() && c.usage.input == 0 && c.chars == 0 {
                    c.done = true;
                }
                // A failure is kept with its reason; one dropped midway, by `Stopped`.
                c.logged = answer.is_err();
            }
            self.answered(&journal, &run, round as u64, &answer);
            let answer = answer?;
            calling.lock().unwrap().done = true;
            let used = Used { made: Made { stop: answer.stop.clone().unwrap_or_default(), ..made }, ..Used::of(what, &answer.model, answer.usage, &answer.timing, &journal, &item, false) };
            if let Err(e) = self.keep(used) {
                eprintln!("Could not keep the agent's cost: {e}");
            }
            if whole && answer.stop.as_deref() == Some("max_tokens") {
                return Err(model::Failure("The answer was longer than the model may write at once and was cut off: nothing was changed".into()));
            }
            if answer.stop.as_deref() != Some("tool_use") {
                return Ok(answer.text);
            }
            if told && !ask.answer_now {
                // Told to answer and it called a tool: asked again, held to none.
                println!("{what} {item}: told to answer in round {round} and it called a tool, so asked again with none to call");
                ask.answer_now = true;
                continue;
            }
            fresh += answer.usage.input + answer.usage.cache_write;
            let calls: Vec<&serde_json::Value> = answer.blocks.iter().filter(|b| b["type"] == "tool_use").collect();
            if chatting && !calls.iter().all(|c| c["name"].as_str().is_some_and(|name| LIGHT.contains(&name))) {
                // Its turns aren't sent on: the reasoning model starts
                // afresh and calls the tools itself, told what was done
                // already so nothing is saved or drafted twice.
                chatting = false;
                // What the conversation model read isn't the answer's
                // reading: the reasoning model starts with all of
                // `MAX_FRESH` (2026-11-30: the morning lesson's handoff,
                // the whole prompt written to a cache for one call, was
                // 17,900 of its 60,000, and it ran out before its note).
                fresh = 0;
                progress(Progress::Restart);
                if let Some(began) = &began {
                    ask.messages = began.clone();
                    // With my last message, as text: two turns of mine in a row aren't every provider's to take.
                    if let (false, Some(serde_json::Value::String(mine))) = (did.is_empty(), ask.messages.last_mut().map(|m| &mut m["content"])) {
                        mine.push_str("\n\n");
                        mine.push_str(&already_done(&did));
                    }
                }
                continue;
            }
            scope.round();
            let outcomes = if only_gathers(&calls) {
                // A round of searches and reads runs together, my journal's
                // with the web's: looking into something takes as long as
                // its slowest page.
                let checked: Vec<_> = calls.iter().map(|call| check(scope, call, &mut progress)).collect();
                futures_util::future::join_all(checked.into_iter().map(|c| outcome(scope, c))).await
            } else {
                // One at a time, in order: a call may count on the one before
                // (two posts, a memory after a page).
                let mut outcomes = Vec::new();
                for call in &calls {
                    let checked = check(scope, call, &mut progress);
                    outcomes.push(outcome(scope, checked).await);
                }
                outcomes
            };
            // A call that ended the run (a plan handed in, or made and posted):
            // its answer is set, with no round more only to say it. Not when
            // a call of the round failed: that is the model's to answer.
            let end = scope.take_end();
            if let Some(text) = end.filter(|_| outcomes.iter().all(|(_, is_error)| !is_error)) {
                return Ok(text);
            }
            called = calls.iter().zip(&outcomes).map(|(call, (content, _))| (call["name"].as_str().unwrap_or_default().to_owned(), size(content))).collect();
            if chatting {
                did.extend(calls.iter().zip(&outcomes).filter(|(call, (_, is_error))| !is_error && call["name"] != "read_skill").map(|(call, (content, _))| format!("{}({}) answered: {}", call["name"].as_str().unwrap_or_default(), call["input"], content.as_str().map_or_else(|| content.to_string(), str::to_owned))));
            }
            // What the results add to the next round's input, about four characters a token.
            let adding = called.iter().map(|(_, chars)| *chars as u64 / 4).sum::<u64>();
            let mut results: Vec<_> = calls.iter().zip(outcomes).map(|(call, (content, is_error))| serde_json::json!({ "type": "tool_result", "tool_use_id": call["id"], "content": content, "is_error": is_error })).collect();
            if round + 1 < MAX_ROUNDS && !told && fresh + adding >= MAX_FRESH {
                println!("{what} {item}: its last round after {round}, at {fresh} tokens of input no cache held and {adding} to come");
                results.push(serde_json::json!({ "type": "text", "text": READ_ENOUGH }));
                told = true;
            }
            if round + 1 == MAX_ROUNDS {
                // The last round answers from what it has, rather than the
                // run failing with nothing.
                results.push(serde_json::json!({ "type": "text", "text": LAST_ROUND }));
                told = true;
            }
            ask.answer_now = told && model::holds_last_round(model);
            ask.messages.push(model::echo(&answer.blocks));
            ask.messages.push(serde_json::json!({ "role": "user", "content": results }));
            if scope.loaded_more() {
                shown = Some(scope.definitions());
                // Anthropic refuses thinking sent back beside other tools
                // than it was made with; Google's signatures aren't bound so.
                if model::provider_of(model) == model::ANTHROPIC {
                    model::forget_thinking(&mut ask.messages);
                }
            }
        }
        Err(model::Failure(format!("The agent used its tools more than {MAX_ROUNDS} times without answering")))
    }

    /// One text read by the conversation model for a tool, answered whole,
    /// with no tools and none of the run's conversation: a research's
    /// reader, given a question and one page. Its cost is kept under `what`.
    #[allow(clippy::too_many_arguments)]
    pub async fn read_for(&self, ready: &Ready, what: &str, system: &str, text: String, max_tokens: u32, journal: &str, item: &str) -> Result<String, model::Failure> {
        let _working = self.working(what);
        let ask = model::Ask { system, context: &[], messages: model::messages(&[model::Turn { agent: false, text }]), tools: &[], max_tokens, effort: "low", answer_now: false, long_cache: false, once: false };
        let base = self.base(&ready.chat_model);
        let run = run_id();
        self.sent(what, &ready.chat_model, &run, 1, journal, item, &ask, None);
        let answer = keyed!(self, ready = ready, &ready.chat_model, |key| model::ask(&self.http, model::At { base: &base, key }, &ready.chat_model, ask.clone()).await);
        self.answered(journal, &run, 1, &answer);
        let answer = answer?;
        if let Err(e) = self.record(what, &answer.model, answer.usage, &answer.timing, journal, item, false) {
            eprintln!("Could not keep the agent's cost: {e}");
        }
        Ok(answer.text)
    }

    /// The decision model's probability that the answer to `asked` about
    /// `input` is yes, its cost kept under `what`; `None` when no decision
    /// model is picked, its key isn't saved, or the call failed: nothing
    /// waits on a decision.
    pub async fn decide(&self, ready: &Ready, what: &str, input: &str, asked: &google::YesNo<'_>, journal: &str, item: &str) -> Option<f64> {
        let model = ready.decision_model.as_deref()?;
        let _working = self.working(what);
        let base = self.base(model);
        let result = keyed!(self, ready = ready, model, |key| google::decide(&self.http, &base, key, model, input, asked).await);
        self.decided(what, model, journal, item, input, std::slice::from_ref(asked), &result.as_ref().map(|(yes, usage, timing)| (vec![*yes], *usage, timing.clone())).map_err(|why| model::Failure(why.0.clone())));
        match result {
            Ok((yes, usage, timing)) => {
                let used = Used { yes: Some(yes), ..Used::of(what, model, usage, &timing, journal, item, false) };
                if let Err(e) = self.keep(used) {
                    eprintln!("Could not keep the agent's cost: {e}");
                }
                Some(yes)
            }
            Err(why) => {
                eprintln!("{what}: no decision: {why}");
                None
            }
        }
    }

    /// The decision model's probability of yes for each of `asked` about
    /// `input`, in one call, its cost kept under `what`; `None` as `decide`.
    pub async fn decide_all(&self, ready: &Ready, what: &str, input: &str, asked: &[google::YesNo<'_>], journal: &str, item: &str) -> Option<Vec<f64>> {
        let model = ready.decision_model.as_deref()?;
        if asked.is_empty() {
            return None;
        }
        let _working = self.working(what);
        let base = self.base(model);
        let result = keyed!(self, ready = ready, model, |key| google::decide_all(&self.http, &base, key, model, input, asked).await);
        self.decided(what, model, journal, item, input, asked, &result);
        match result {
            Ok((yes, usage, timing)) => {
                if let Err(e) = self.keep(Used::of(what, model, usage, &timing, journal, item, false)) {
                    eprintln!("Could not keep the agent's cost: {e}");
                }
                Some(yes)
            }
            Err(why) => {
                eprintln!("{what}: no decision: {why}");
                None
            }
        }
    }

    /// Calls the model once with a short hello, and keeps how it went.
    pub async fn check(&self) -> io::Result<AgentInfo> {
        let picked = self.settings()?.unwrap_or_default();
        let run = self.for_run(&picked);
        let settings = run.clone().unwrap_or_else(|_| picked.clone());
        let provider = model::provider_of(&settings.model);
        let result = match run.and_then(|settings| self.key(&settings, provider)) {
            Err(why) => Err(model::Failure(why)),
            Ok(None) => Err(model::Failure("Add the key first".into())),
            Ok(Some(key)) => {
                let system = format!("You are {}, a friend who lives in the user's journal. Answer in one short, warm sentence.", settings.name);
                // A short answer needs little thinking.
                let turns = [model::Turn { agent: false, text: "Say hello to me.".into() }];
                let ask = model::Ask { system: &system, context: &[], messages: model::messages(&turns), tools: &[], max_tokens: 1024, effort: "low", answer_now: false, long_cache: false, once: false };
                let base = self.base(&settings.model);
                let run = run_id();
                self.sent("check", &settings.model, &run, 1, "", "", &ask, None);
                let answer = keyed!(self, key = &key, &settings.model, |key| model::ask(&self.http, model::At { base: &base, key }, &settings.model, ask.clone()).await);
                self.answered("", &run, 1, &answer);
                if let Ok(answer) = &answer {
                    self.record("check", &answer.model, answer.usage, &answer.timing, "", "", false)?;
                }
                answer
            }
        };
        let check = AgentCheck {
            time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            said: result.as_ref().ok().map(|a| a.text.clone()),
            error: result.err().map(|f| f.0),
            instead: None,
        };
        {
            let _guard = self.lock.lock().unwrap();
            // Taken again: the model or key may have changed meanwhile.
            let mut now = self.settings()?.unwrap_or_default();
            if now.model == picked.model {
                now.check = Some(check);
                self.save(&now)?;
            }
        }
        self.info()
    }

    /// Keeps a call as it is sent in the prompts log, under its run and round.
    #[allow(clippy::too_many_arguments)]
    fn sent(&self, what: &str, model: &str, run: &str, round: u64, journal: &str, item: &str, ask: &model::Ask<'_>, made: Option<&Made>) {
        if !self.prompts.keeps(journal) {
            return;
        }
        let fields = serde_json::json!({
            "time": now(), "what": what, "model": model, "run": run, "round": round, "journal": journal, "item": item,
            "max_tokens": ask.max_tokens, "effort": ask.effort, "answer_now": ask.answer_now, "long_cache": ask.long_cache, "once": ask.once, "tools_n": ask.tools.len(),
            "skills": made.map(|m| m.skills.clone()).unwrap_or_default(), "called": made.map(|m| m.called.clone()).unwrap_or_default(),
        });
        let line = prompts::Line::new(journal, "ask", fields)
            .with("system", prompts::Big::One(ask.system.into()))
            .with("context", prompts::Big::Each(ask.context.iter().map(|c| c.as_str().into()).collect()))
            .with("tools", prompts::Big::One(serde_json::Value::Array(ask.tools.to_vec())))
            .with("messages", prompts::Big::Each(ask.messages.iter().map(mail::unkept).collect()));
        self.prompts.keep(line);
    }

    /// Keeps how the call of `run` and `round` ended in the prompts log.
    fn answered(&self, journal: &str, run: &str, round: u64, answer: &Result<model::Answer, model::Failure>) {
        if !self.prompts.keeps(journal) {
            return;
        }
        let fields = match answer {
            Ok(a) => serde_json::json!({
                "time": now(), "run": run, "round": round, "model": a.model, "stop": a.stop, "text": a.text, "blocks": a.blocks,
                "usage": { "input": a.usage.input, "output": a.usage.output, "cache_write": a.usage.cache_write, "cache_read": a.usage.cache_read, "cache_write_1h": a.usage.cache_write_1h, "usd": a.usage.cost(&a.model) },
                "ms": [a.timing.headers_ms, a.timing.first_ms, a.timing.total_ms], "request_id": a.timing.request_id,
            }),
            Err(why) => serde_json::json!({ "time": now(), "run": run, "round": round, "error": why.0 }),
        };
        self.prompts.keep(prompts::Line::new(journal, "answer", fields));
    }

    /// Keeps a decision's call in the prompts log: what it was asked and
    /// the probability it gave each question, or why it gave none.
    #[allow(clippy::too_many_arguments)]
    fn decided(&self, what: &str, model: &str, journal: &str, item: &str, input: &str, asked: &[google::YesNo<'_>], result: &Result<(Vec<f64>, model::Usage, model::Timing), model::Failure>) {
        if !self.prompts.keeps(journal) {
            return;
        }
        let mut fields = serde_json::json!({ "time": now(), "what": what, "model": model, "journal": journal, "item": item, "input": input });
        match result {
            Ok((yes, usage, timing)) => {
                fields["yes"] = serde_json::json!(yes);
                fields["usage"] = serde_json::json!({ "input": usage.input, "usd": usage.cost(model) });
                fields["ms"] = serde_json::json!(timing.total_ms);
            }
            Err(why) => fields["error"] = why.0.clone().into(),
        }
        let questions = asked.iter().map(|a| serde_json::json!({ "question": a.question, "yes": a.yes, "no": a.no })).collect();
        self.prompts.keep(prompts::Line::new(journal, "decide", fields).with("questions", prompts::Big::One(serde_json::Value::Array(questions))));
    }

    /// One call to the reasoning model outside any journal's run, for a
    /// replay (`notes::replay`): its cost kept as `what`, nothing else
    /// written. The answer whole: its text, tokens, times and why it stopped.
    pub async fn call(&self, ready: &Ready, what: &str, ask: &model::Ask<'_>) -> Result<model::Answer, model::Failure> {
        let _working = self.working(what);
        let base = self.base(&ready.model);
        let answer = keyed!(self, ready = ready, &ready.model, |key| model::stream(&self.http, model::At { base: &base, key }, &ready.model, ask, |_| {}).await)?;
        if let Err(e) = self.record(what, &answer.model, answer.usage, &answer.timing, "", "", false) {
            eprintln!("Could not keep the agent's cost: {e}");
        }
        Ok(answer)
    }

    /// Keeps one call's tokens and cost, with the journal and the item it
    /// was for; `stopped` for one that didn't reach its end.
    #[allow(clippy::too_many_arguments)]
    fn record(&self, what: &str, model: &str, usage: model::Usage, timing: &model::Timing, journal: &str, item: &str, stopped: bool) -> io::Result<()> {
        self.keep(Used::of(what, model, usage, timing, journal, item, stopped))
    }

    /// Adds one call's line to `usage.jsonl`; on Todayd's key, counts it
    /// in credits too.
    fn keep(&self, mut used: Used) -> io::Result<()> {
        if let Some(service) = self.service.read().unwrap().clone()
            && self.todayds(&self.settings().ok().flatten().unwrap_or_default(), model::provider_of(&used.model))
        {
            used.credits = service.charge_call(&used.model, used.input, used.output, used.cache_write, used.cache_write_1h, used.cache_read);
        }
        self.append(&used)
    }

    /// Adds a line to the usage: today's of its journal (records.rs), or
    /// the pod's own `usage.jsonl` for a call made for none.
    fn append(&self, used: &Used) -> io::Result<()> {
        let _guard = self.lock.lock().unwrap();
        let path = if used.journal.is_empty() { self.dir.join(USAGE) } else { records::usage_today(&self.dir, &used.journal) };
        fs::create_dir_all(path.parent().expect("in a folder"))?;
        let mut line = serde_json::to_string(used).map_err(io::Error::other)?;
        line.push('\n');
        fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
    }

    /// The journal `id` is at `root` (records.rs reads its usage there).
    pub fn journal_at(&self, id: &str, root: &Path) {
        self.roots.write().unwrap().insert(id.to_owned(), root.to_owned());
    }

    /// Every usage line from day `from` on: the pod's own, then each
    /// journal's, its parts and today's.
    fn usage_lines(&self, from: &str) -> io::Result<Vec<String>> {
        let mut lines: Vec<String> = match fs::read_to_string(self.dir.join(USAGE)) {
            Ok(text) => text.lines().map(str::to_owned).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let roots = self.roots.read().unwrap().clone();
        for (id, root) in &roots {
            lines.extend(records::usage_lines(root, &records::usage_today(&self.dir, id), from));
        }
        // Today's of a journal whose folder isn't known (yet): read alone.
        for id in records::with_today(&self.dir).into_iter().filter(|id| !roots.contains_key(id)) {
            lines.extend(fs::read_to_string(records::usage_today(&self.dir, &id)).unwrap_or_default().lines().map(str::to_owned));
        }
        Ok(lines)
    }

    /// What the calls cost over the last `days` days (1: today), by
    /// feature, journal and item; `names` gives a journal's name by its id.
    pub fn usage(&self, days: u32, names: &HashMap<String, String>) -> io::Result<UsageReport> {
        let days = days.clamp(1, 366);
        let from = (chrono::Local::now().date_naive() - chrono::Days::new(u64::from(days - 1))).format("%Y-%m-%d").to_string();
        let lines = self.usage_lines(&from)?;
        let mut report = UsageReport { days, from: from.clone(), ..UsageReport::default() };
        let (mut features, mut journals, mut items) = (HashMap::<String, UsageRow>::new(), HashMap::<String, UsageRow>::new(), HashMap::<String, UsageRow>::new());
        let add = |rows: &mut HashMap<String, UsageRow>, name: String, u: &Used| {
            let row = rows.entry(name.clone()).or_insert_with(|| UsageRow { name, ..UsageRow::default() });
            row.calls += 1;
            row.input += u.input;
            row.output += u.output;
            row.cache_read += u.cache_read;
            row.cache_write += u.cache_write;
            row.usd += u.usd;
            row.stopped += u64::from(u.stopped);
            match u.credits {
                Some(credits) => row.credits += credits,
                None => row.own_usd += u.usd,
            }
        };
        for used in lines.iter().filter_map(|line| serde_json::from_str::<Used>(line).ok()) {
            if used.time.get(..10).is_none_or(|day| day < from.as_str()) {
                continue;
            }
            report.calls += 1;
            report.usd += used.usd;
            match used.credits {
                Some(credits) => report.credits += credits,
                None => report.own_usd += used.usd,
            }
            if used.stopped {
                report.stopped_usd += used.usd;
            }
            // A line from before 2026-11-30 says "topic" (`topic-edit`, an item
            // `topics/Kotor trip`) and counts with the notes' lines. To delete
            // after 2026-12-30: the app asks for 30 days at most.
            let used = Used { what: if used.what.starts_with("topic") { used.what.replacen("topic", "note", 1) } else { used.what }, item: if used.item.starts_with("topics/") { used.item.replacen("topics/", "notes/", 1) } else { used.item }, ..used };
            // A section's run counts as sections, whichever section.
            let feature = if used.what.starts_with("section ") { "section".to_owned() } else { used.what.clone() };
            add(&mut features, feature, &used);
            let journal = if used.journal.is_empty() { "(none)".to_owned() } else { names.get(&used.journal).cloned().unwrap_or_else(|| used.journal.clone()) };
            if !used.item.is_empty() {
                add(&mut items, format!("{journal} · {}", used.item), &used);
            }
            add(&mut journals, journal, &used);
        }
        let sorted = |rows: HashMap<String, UsageRow>, most: usize| {
            let mut rows: Vec<UsageRow> = rows.into_values().collect();
            rows.sort_by(|a, b| b.usd.total_cmp(&a.usd));
            rows.truncate(most);
            rows
        };
        report.features = sorted(features, usize::MAX);
        report.journals = sorted(journals, usize::MAX);
        report.items = sorted(items, 15);
        Ok(report)
    }

    /// What the calls cost today and this month, by the pod's local date.
    /// A line that can't be read counts for nothing.
    fn cost(&self) -> io::Result<AgentCost> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let month = &today[..7];
        let lines = self.usage_lines(&format!("{month}-01"))?;
        let mut cost = AgentCost::default();
        for used in lines.iter().filter_map(|line| serde_json::from_str::<Used>(line).ok()) {
            if used.time.starts_with(month) {
                cost.month += used.usd;
                if used.time.starts_with(&today) {
                    cost.today += used.usd;
                }
            }
        }
        Ok(cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_round_that_only_gathers_runs_together() {
        let call = |name: &str| serde_json::json!({ "name": name });
        let round = |names: &[&str]| {
            let calls: Vec<_> = names.iter().map(|n| call(n)).collect();
            only_gathers(&calls.iter().collect::<Vec<_>>())
        };
        // My journal's search beside the web's: a research's first round.
        assert!(round(&["search_journal", "web_search", "web_search"]) && round(&["fetch_page", "read_note", "read_day"]));
        // One call has nothing to run beside; a write may count on the call before.
        assert!(!round(&["web_search"]) && !round(&["web_search", "add_entry"]) && !round(&["search_journal", "save_memory"]));
    }

    #[test]
    fn a_new_agent_off_todayds_keys_reasons_with_sonnet_and_converses_with_haiku() {
        let new = Agent::resolved(&Settings::default(), None);
        assert_eq!((new.model.as_str(), new.chat_model().as_str(), new.decision_model), ("claude-sonnet-5-5", "claude-haiku-5-5", None));
        // On Todayd's keys, the catalog's.
        let on = Agent::resolved(&Settings::default(), Some(&Catalog::first()));
        assert_eq!((on.model.as_str(), on.chat_model().as_str(), on.decision_model.as_deref()), ("gemini-helium", "claude-haiku-5-5", Some("gemini-decision-2")));
        assert!(model::MODELS.iter().any(|m| m.id == model::DEFAULT) && model::MODELS.iter().any(|m| m.id == model::DEFAULT_CHAT));
    }

    #[test]
    fn a_saved_pick_of_hydrogen_is_read_as_helium() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        agent.change(AgentChange { name: Some("Juno".into()), model: Some("gemini-helium".into()), chat_model: Some("gemini-helium".into()), ..AgentChange::default() }).unwrap();
        let file = data.path().join("agent").join(SETTINGS);
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("gemini-helium", "gemini-4-hydrogen")).unwrap();
        let info = agent.info().unwrap();
        assert_eq!((info.model.as_str(), info.chat_model.as_str()), ("gemini-helium", "gemini-helium"));
        assert!(info.models.iter().all(|m| !m.label.contains("Hydrogen")) && info.models.iter().any(|m| m.label.starts_with("Gemini Helium")), "{:?}", info.models);
    }

    #[test]
    fn named_once_and_the_key_kept_on_the_pod_only() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        let info = agent.info().unwrap();
        assert!(!info.named);
        assert_eq!((info.id.as_str(), info.name.as_str()), (FIRST_ID, DEFAULT_NAME));

        let info = agent.change(AgentChange { name: Some(" Juno ".into()), ..AgentChange::default() }).unwrap();
        assert!(info.named && !info.has_key);
        assert_eq!(info.name, "Juno");
        assert!(agent.change(AgentChange { name: Some("a\nb".into()), ..AgentChange::default() }).is_err());
        assert!(agent.change(AgentChange { model: Some("gpt-9".into()), ..AgentChange::default() }).is_err());

        let info = agent.change(AgentChange { key: Some("sk-ant-secret".into()), ..AgentChange::default() }).unwrap();
        assert!(info.has_key);
        assert!(!serde_json::to_string(&info).unwrap().contains("sk-ant-secret"));
        assert!(!fs::read_to_string(data.path().join("agent").join(SETTINGS)).unwrap().contains("sk-ant-secret"));
        assert!(!agent.change(AgentChange { key: Some(String::new()), ..AgentChange::default() }).unwrap().has_key);
        assert_eq!(agent.info().unwrap().name, "Juno");
    }

    #[test]
    fn a_character_i_describe_holds_until_a_name_offered_or_cleared() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        let said = |c: &str| AgentChange { character: Some(c.into()), ..AgentChange::default() };
        assert_eq!(agent.change(said(" Dry, a bit grumpy ")).unwrap().character, "Dry, a bit grumpy");
        assert!(agent.change(said("a\nb")).is_err() && agent.change(said(&"x".repeat(301))).is_err());
        // A name of my own keeps it; a name offered brings its own.
        let juno = agent.change(AgentChange { name: Some("Juno".into()), ..AgentChange::default() }).unwrap();
        assert_eq!(juno.character, "Dry, a bit grumpy");
        assert_eq!(agent.change(AgentChange { name: Some("Ada".into()), ..AgentChange::default() }).unwrap().character, "");
        agent.change(said("Dry")).unwrap();
        assert_eq!(agent.change(said(" ")).unwrap().character, "");
    }

    #[test]
    fn cost_by_today_and_month() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        let usage = model::Usage { input: 1_000_000, ..model::Usage::default() };
        agent.record("check", "claude-opus-5-5", usage, &model::Timing::default(), "", "", false).unwrap();
        let old = r#"{"time":"2001-01-01 10:00:00","what":"check","model":"claude-opus-5-5","input":1,"output":1,"usd":100.0}"#;
        let mut file = fs::OpenOptions::new().append(true).open(data.path().join("agent").join(USAGE)).unwrap();
        writeln!(file, "{old}\nnot json").unwrap();
        let cost = agent.info().unwrap().cost;
        assert!((cost.today - 4.0).abs() < 1e-9 && (cost.month - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_requests_parts_are_counted_in_characters() {
        let tools = [serde_json::json!({ "name": "t" })];
        let context = ["memory".to_owned(), String::new(), "a note".to_owned()];
        let messages = vec![
            serde_json::json!({ "role": "user", "content": "Today.\n<day>\n한글 day\n</day>\n// hi" }),
            serde_json::json!({ "role": "assistant", "content": [{ "type": "text", "text": "ok" }, { "type": "tool_use", "id": "1", "name": "t", "input": {} }] }),
            serde_json::json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "1", "content": "found" }, { "type": "text", "text": "<day>no</day>" }] }),
        ];
        let ask = model::Ask { system: "system", context: &context, messages, tools: &tools, max_tokens: 1, effort: "low", answer_now: false, long_cache: false, once: false };
        let parts = Parts::of(&ask);
        assert_eq!((parts.tools, parts.tools_n, parts.system, parts.context.clone()), (12, 1, 6, vec![6, 6]));
        // The day is the first message's, counted in characters, not bytes.
        assert_eq!((parts.day, parts.said, parts.results), (13, 7 + 12 + 2 + 13, 5));
        assert!(parts.echoed > 20);
        // An image is a flat size, not its base64, in a result as in a turn of mine.
        let image = serde_json::json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": "A".repeat(1_000_000) } });
        assert_eq!(size(&serde_json::json!([image, { "type": "text", "text": "cat.jpg" }])), IMAGE_CHARS + 32);
        assert_eq!(size(&image), IMAGE_CHARS);
        // A call outside a run keeps none of it.
        let line = serde_json::to_string(&Used::of("check", "claude-haiku-5-5", model::Usage::default(), &model::Timing::default(), "", "", false)).unwrap();
        assert!(!line.contains("parts") && !line.contains("run") && !line.contains("called"), "{line}");
        let back: Used = serde_json::from_str(&line).unwrap();
        assert!(back.made.parts.is_none());
    }

    #[test]
    fn usage_by_feature_journal_and_item_with_stopped_calls() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        let million = model::Usage { input: 1_000_000, ..model::Usage::default() };
        let t = model::Timing::default();
        agent.record("merge", "claude-opus-5-5", million, &t, "j1", "notes/Issues", false).unwrap();
        agent.record("merge", "claude-opus-5-5", million, &t, "j1", "notes/Issues", false).unwrap();
        agent.record("link", "claude-opus-5-5", million, &t, "j1", "2026-11-08.md", true).unwrap();
        agent.record("section yesterday", "claude-opus-5-5", million, &t, "j2", "", false).unwrap();
        agent.record("check", "claude-opus-5-5", million, &t, "", "", false).unwrap();
        let old = r#"{"time":"2001-01-01 10:00:00","what":"merge","model":"claude-opus-5-5","input":1,"output":1,"usd":100.0}"#;
        writeln!(fs::OpenOptions::new().append(true).open(data.path().join("agent").join(USAGE)).unwrap(), "{old}").unwrap();
        let names = HashMap::from([("j1".to_owned(), "My Journal".to_owned())]);
        let r = agent.usage(1, &names).unwrap();
        assert_eq!((r.calls, r.days), (5, 1));
        assert!((r.usd - 20.0).abs() < 1e-9 && (r.stopped_usd - 4.0).abs() < 1e-9, "{r:?}");
        let rows = |rows: &[UsageRow]| rows.iter().map(|r| (r.name.clone(), r.calls)).collect::<Vec<_>>();
        assert_eq!(rows(&r.features)[0], ("merge".to_owned(), 2));
        assert!(rows(&r.features).contains(&("section".to_owned(), 1)));
        assert_eq!(r.features.iter().find(|f| f.name == "link").unwrap().stopped, 1);
        assert_eq!(rows(&r.journals)[0], ("My Journal".to_owned(), 3));
        assert!(rows(&r.journals).contains(&("j2".to_owned(), 1)) && rows(&r.journals).contains(&("(none)".to_owned(), 1)));
        assert_eq!(rows(&r.items)[0], ("My Journal · notes/Issues".to_owned(), 2));
    }

    #[test]
    fn usage_recorded_under_topic_counts_with_the_notes() {
        let data = TempDir::new().unwrap();
        let agent = Agent::new(data.path(), "http://unused");
        let (million, t) = (model::Usage { input: 1_000_000, ..model::Usage::default() }, model::Timing::default());
        agent.record("topic-edit", "claude-opus-5-5", million, &t, "j1", "topics/Issues", false).unwrap();
        agent.record("note-edit", "claude-opus-5-5", million, &t, "j1", "notes/Issues", false).unwrap();
        let r = agent.usage(1, &HashMap::new()).unwrap();
        assert_eq!(r.features.iter().map(|f| (f.name.as_str(), f.calls)).collect::<Vec<_>>(), [("note-edit", 2)]);
        assert_eq!(r.items.iter().map(|i| (i.name.as_str(), i.calls)).collect::<Vec<_>>(), [("j1 · notes/Issues", 2)]);
    }
}
