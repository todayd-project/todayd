//! What the agent reads to learn how (docs/areas/agent.md, "Tools, guides
//! and skills"): markdown files built into the app, in the format of
//! Claude's skills.
//!
//! - A **tool guide** (`core/guides/<name>.md`) says how one group of tools
//!   works: the tools that read earlier days, the reminders' tools. It is
//!   there whenever its tools are: it has no switch and isn't in settings.
//!   Three groups have a switch (`switch: yes`): the web and Python, which
//!   reach beyond the journal, and workflows, which changes how the agent
//!   makes several changes (planned and shown first, or call by call).
//! - A **skill** (`core/skills/<name>/SKILL.md`) is instructions for one use
//!   case, done with tools that are there without it: a research with the
//!   web's tools, the summary of my last day. It is instructions only: what
//!   needs code, state or a guarantee is a tool (workflows, whose planner's
//!   prompt is its own: `pod/src/agent/workflow-plan.md`). Each has a switch
//!   in settings, and is unavailable while a tool it needs is switched off.
//!
//! Both are one file format, listed to the agent by name and description
//! and read with `read_skill` when needed, so both are a `Skill` here,
//! told apart by `kind`. The frontmatter has the `name`, a `title` for
//! settings, a `description` (when to use it: what the decision model
//! picks by), a `short` (the few words the agent's list names it by) and
//! the `tools` it names;
//! the body is the instructions. The tools offered in a run are those
//! named by what is on (`on`), and the pod's check refuses any other.
//!
//! A template names a skill as it names a tool (`tools::find`): the pod's
//! agent then writes the section (`pod/src/agent/sections.rs`). Everything
//! is on until turned off.
//!
//! **The two modes** (docs/epics/local-agent.md): a pod journal's agent is
//! the pod's, with every tool; a local journal's is a program on this
//! computer, given the journal through `todayd-mcp`. Each built-in file
//! says what it is in a local journal, in up to three lines: `local`, the
//! `todayd-mcp` tools that do its work there (`[]` for work the program
//! does by itself, as the web's search is); `here`, how that differs, in words
//! (and `short_here`, its one line there, where the pod's names what only a pod does);
//! `pod_only`, what needs a pod and why. One with no `local` is the pod's
//! only. Settings, a local run's instructions and the tools it is offered
//! (`local_tools`) all read these, so what the page says is what runs.
//! One of them is off until turned on for the computer it runs on:
//! Python (`mcp_tools::RUN_PYTHON`), which runs a program there.
//!
//! **Skills of mine** (`skills/<name>.md` in the journal, in the same
//! format): a file there is a skill of that journal. One named as a
//! built-in skill takes its place; any other name adds one. They sync with
//! the journal, so the pod and every device read the same. A file that
//! doesn't read, or is named as a tool guide, is left out (`problem` says
//! why). The agent drafts them for me to approve
//! (`pod/src/agent/tools/skill.rs`); it never writes one.

use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use async_trait::async_trait;

use crate::{
    journal::{Journal, Result},
    tools::{Context, Fill, FillError, FillInput, Sink},
};

/// The tool guides, in the order the agent's prompt lists them.
const GUIDES: [&str; 23] = [
    include_str!("../guides/earlier-days.md"),
    include_str!("../guides/search-notes.md"),
    include_str!("../guides/calendar.md"),
    include_str!("../guides/markets.md"),
    include_str!("../guides/mail.md"),
    include_str!("../guides/edit-text.md"),
    include_str!("../guides/post.md"),
    include_str!("../guides/reminders.md"),
    include_str!("../guides/jobs.md"),
    include_str!("../guides/memory.md"),
    include_str!("../guides/notes.md"),
    include_str!("../guides/templates.md"),
    include_str!("../guides/skills.md"),
    include_str!("../guides/delete-posts.md"),
    include_str!("../guides/photos.md"),
    include_str!("../guides/files.md"),
    include_str!("../guides/day-subtitle.md"),
    include_str!("../guides/addendum.md"),
    include_str!("../guides/web.md"),
    include_str!("../guides/python.md"),
    include_str!("../guides/workflows.md"),
    include_str!("../guides/plan.md"),
    // Last, so the prompt's list before it stays as it was (the cache's prefix).
    include_str!("../guides/tour.md"),
];

/// The tour as a local journal's agent gives it (`guides/tour.md` is the
/// pod's: credits, the password, the pod's seal and the lessons, none of
/// which a journal with no pod has). The one built-in text a local run
/// reads whole, with `read_skill tour` (`todayd-mcp`'s `skill`), since a
/// run's instructions hold a line a guide and no guide's body.
pub const TOUR_HERE: &str = include_str!("../guides/tour-here.md");
/// The name `read_skill` gives it by.
pub const TOUR: &str = "tour";

/// The skills, in the order settings lists them.
const SKILLS: [&str; 2] = [
    include_str!("../skills/research/SKILL.md"),
    include_str!("../skills/yesterday/SKILL.md"),
];

/// The folder of my own skills, in the journal.
pub const FOLDER: &str = "skills";

/// The skill that summarises my last day with a log: its section is given
/// that day to read.
pub const YESTERDAY: &str = "yesterday";

/// How long a skill's run in a section may write nothing: the agent
/// thinks, and may read with its tools, before its first words.
pub const IDLE: Duration = Duration::from_secs(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// How a group of tools works; always on.
    Guide,
    /// The guide of tools with a switch in settings (the web, Python,
    /// workflows).
    Switch,
    /// A use case, with a switch in settings.
    Skill,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Skill {
    pub name: String,
    pub title: String,
    pub description: String,
    /// What it is for in a few words, for the list in the agent's prompt;
    /// empty for a file without one (a skill of mine), listed by its
    /// description.
    pub short: String,
    pub tools: Vec<String>,
    /// The `todayd-mcp` tools that do its work in a local journal; `None`
    /// for one that needs a pod (`mode`).
    pub local: Option<Vec<String>>,
    /// `short` as a local journal has it, where the pod's names what only a
    /// pod does (Python's data from the web); empty where they are the same.
    pub short_here: String,
    /// How it is done in a local journal, where that differs; often empty.
    pub here: String,
    /// What of it needs a pod, and why; empty if nothing does.
    pub pod_only: String,
    pub kind: Kind,
    /// Its instructions, for `read_skill`.
    pub body: String,
}

/// Where a guide or skill works (docs/epics/local-agent.md, "What the
/// agent can do, by mode").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// In a pod journal and in a local one; `pod_only` may name a part
    /// that still needs a pod.
    Both,
    /// In a pod journal only; `pod_only` says why.
    Pod,
}

impl Skill {
    pub fn mode(&self) -> Mode {
        if self.local.is_some() { Mode::Both } else { Mode::Pod }
    }
}

/// The `todayd-mcp` tools a local journal's agent is offered: those the
/// built-in guides name for a local journal, each once, in the guides'
/// order. `run_python` is among them only with `python`: it is off until
/// I turn it on for this computer, and where it can't run it stays away
/// (`mcp_tools::RUN_PYTHON`).
pub fn local_tools(python: bool) -> Vec<&'static str> {
    let mut tools: Vec<&'static str> = Vec::new();
    for tool in all().iter().filter_map(|s| s.local.as_ref()).flatten().filter(|tool| *tool != crate::mcp_tools::RUN_PYTHON) {
        if !tools.contains(&tool.as_str()) {
            tools.push(tool);
        }
    }
    // The one with a switch last, so the list with it is the list without it and one more.
    if python {
        tools.push(crate::mcp_tools::RUN_PYTHON);
    }
    tools
}

/// One thing a local journal's agent can do, in settings' words: its
/// title, what it is for, how it is done there where that differs, and the
/// part of it that still needs a pod.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LocalAbility {
    /// The guide's name, by which settings knows the one with a switch
    /// (`python`).
    pub name: String,
    pub title: String,
    pub short: String,
    pub here: String,
    pub pod_only: String,
}

/// What settings' Tools says of this computer's agent (docs/epics/local-agent.md,
/// LOCAL-4): what works in a local journal, and the titles of what needs a
/// pod, both in the guides' order and from their own lines.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LocalAbilities {
    pub works: Vec<LocalAbility>,
    pub pod: Vec<String>,
}

pub fn local_abilities() -> LocalAbilities {
    let (works, pod): (Vec<&Skill>, Vec<&Skill>) = all().iter().partition(|s| s.mode() == Mode::Both);
    LocalAbilities {
        works: works.into_iter().map(|s| LocalAbility { name: s.name.clone(), title: s.title.clone(), short: if s.short_here.is_empty() { s.short.clone() } else { s.short_here.clone() }, here: s.here.clone(), pod_only: s.pod_only.clone() }).collect(),
        pod: pod.into_iter().map(|s| s.title.clone()).collect(),
    }
}

static ALL: LazyLock<Vec<Skill>> = LazyLock::new(|| {
    let read = |text: &&str, skill: bool| parse(text, skill).expect("a built-in guide or skill reads");
    GUIDES.iter().map(|t| read(t, false)).chain(SKILLS.iter().map(|t| read(t, true))).collect()
});

/// Every guide and skill there is, on or off.
pub fn all() -> &'static [Skill] {
    &ALL
}

pub fn find(name: &str) -> Option<&'static Skill> {
    all().iter().find(|s| s.name == name)
}

/// A skill, not a tool guide, by its name: what a template may name.
pub fn skill(name: &str) -> Option<&'static Skill> {
    find(name).filter(|s| s.kind == Kind::Skill)
}

/// The journal path of my skill `name`: `skills/research.md`.
pub fn path(name: &str) -> String {
    format!("{FOLDER}/{name}.md")
}

/// The name of the skill a journal path is the file of, if it is one:
/// right in `skills/`, `[a-z0-9-]+` with `.md`.
pub fn name_of(path: &str) -> Option<&str> {
    path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(".md").filter(|name| is_name(name))
}

/// A skill's name: `[a-z0-9-]+`, as a template's marker names it.
pub fn is_name(name: &str) -> bool {
    crate::daylog::is_name(name)
}

/// The built-in skill `name` as its file is written, for a skill of mine
/// to start from; `None` if no built-in skill has that name.
pub fn built_in_text(name: &str) -> Option<&'static str> {
    SKILLS.iter().copied().find(|text| parse(text, true).is_ok_and(|s| s.name == name))
}

/// Why the text of my skill `name` can't be used, in words; `None` if it
/// can: it reads, is named as its file, and no tool guide has its name.
pub fn problem(name: &str, text: &str) -> Option<String> {
    if !is_name(name) {
        return Some("A skill's name is lowercase letters, digits and hyphens".into());
    }
    if all().iter().any(|s| s.kind != Kind::Skill && s.name == name) {
        return Some(format!("{name} is the name of a tool's guide: a skill needs another name"));
    }
    match parse(&text.replace("\r\n", "\n"), true) {
        Err(why) => Some(format!("It doesn't read as a skill: {why}")),
        Ok(skill) if skill.name != name => Some(format!("Its name says {}, and its file is {name}: they must be the same", skill.name)),
        Ok(skill) if skill.body.is_empty() => Some("It has no instructions under its header".into()),
        Ok(_) => None,
    }
}

/// A skill of a journal's kept for as long as the program runs: the agent's
/// code holds skills as `&'static Skill`, as the built-in ones are, so one
/// read from a journal is kept by its text. Each change of a file keeps one
/// more, a few hundred bytes; files change by my hand, rarely.
fn kept(skill: Skill) -> &'static Skill {
    static KEPT: LazyLock<Mutex<HashMap<Skill, &'static Skill>>> = LazyLock::new(Mutex::default);
    let mut kept = KEPT.lock().unwrap();
    if let Some(found) = kept.get(&skill) {
        return found;
    }
    let leaked: &'static Skill = Box::leak(Box::new(skill.clone()));
    kept.insert(skill, leaked);
    leaked
}

/// My own skills in the journal at `root`, by name: every file of
/// `skills/` that can be used (`problem`).
pub fn mine(root: &Path) -> Vec<&'static Skill> {
    let Ok(items) = std::fs::read_dir(root.join(FOLDER)) else { return Vec::new() };
    let mut found = Vec::new();
    for item in items.flatten() {
        let Ok(file) = item.file_name().into_string() else { continue };
        let at = format!("{FOLDER}/{file}");
        let Some(name) = name_of(&at) else { continue };
        if !item.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(item.path()) else { continue };
        if problem(name, &text).is_none()
            && let Ok(skill) = parse(&text.replace("\r\n", "\n"), true)
        {
            found.push(kept(skill));
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Every guide and skill of the journal at `root`: the built-in ones, a
/// skill of mine in place of the built-in one of its name, then my others.
pub fn all_in(root: &Path) -> Vec<&'static Skill> {
    let mine = mine(root);
    let mut every: Vec<&'static Skill> = all().iter().map(|built_in| mine.iter().copied().find(|m| m.name == built_in.name).unwrap_or(built_in)).collect();
    every.extend(mine.iter().copied().filter(|m| find(&m.name).is_none()));
    every
}

/// The skill `name` of the journal at `root`: mine, else the built-in one.
pub fn skill_in(root: &Path, name: &str) -> Option<&'static Skill> {
    all_in(root).into_iter().find(|s| s.kind == Kind::Skill && s.name == name)
}

/// What is on in the journal at `root` (`on`), my own skills included.
pub fn on_in(root: &Path, off: &[String]) -> Vec<&'static Skill> {
    all_in(root).into_iter().filter(|s| is_on(s, off)).collect()
}

/// What is on, with `off` the names switched off in settings: every guide,
/// the switched tools not turned off, and the skills not turned off whose
/// tools are all there (a research without the web isn't offered).
pub fn on(off: &[String]) -> Vec<&'static Skill> {
    all().iter().filter(|s| is_on(s, off)).collect()
}

pub fn is_on(skill: &Skill, off: &[String]) -> bool {
    match skill.kind {
        Kind::Guide => true,
        Kind::Switch => !off.contains(&skill.name),
        Kind::Skill => !off.contains(&skill.name) && needs(skill, off).is_none(),
    }
}

/// The switched-off tools' guide a skill can't do without, if any: its
/// title is what settings says the skill needs.
pub fn needs(skill: &Skill, off: &[String]) -> Option<&'static Skill> {
    if skill.kind != Kind::Skill {
        return None;
    }
    all().iter().find(|s| s.kind == Kind::Switch && off.contains(&s.name) && s.tools.iter().any(|t| skill.tools.contains(t)))
}

/// A guide or skill file: its frontmatter between `---` lines, of
/// `key: value` lines, `tools` and `local` lists as `[a, b]`; and its body. `skill`
/// says which it is: only a guide may have a `switch`. `Err` names what
/// is missing or wrong.
pub fn parse(text: &str, skill: bool) -> std::result::Result<Skill, String> {
    let text = text.strip_prefix("---\n").ok_or("no frontmatter")?;
    let (front, body) = text.split_once("\n---\n").ok_or("the frontmatter isn't closed")?;
    let kind = if skill { Kind::Skill } else { Kind::Guide };
    let mut skill = Skill { name: String::new(), title: String::new(), description: String::new(), short: String::new(), tools: Vec::new(), local: None, short_here: String::new(), here: String::new(), pod_only: String::new(), kind, body: body.trim().to_owned() };
    let list = |key: &str, value: &str| -> std::result::Result<Vec<String>, String> {
        let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).ok_or_else(|| format!("{key} is a list, as [a, b]"))?;
        Ok(list.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect())
    };
    for line in front.lines() {
        let (key, value) = line.split_once(':').ok_or_else(|| format!("not a `key: value` line: {line}"))?;
        let value = value.trim();
        match key.trim() {
            "name" => value.clone_into(&mut skill.name),
            "title" => value.clone_into(&mut skill.title),
            "description" => value.clone_into(&mut skill.description),
            "short" => value.clone_into(&mut skill.short),
            "tools" => skill.tools = list("tools", value)?,
            "local" => skill.local = Some(list("local", value)?),
            "short_here" => value.clone_into(&mut skill.short_here),
            "here" => value.clone_into(&mut skill.here),
            "pod_only" => value.clone_into(&mut skill.pod_only),
            "switch" if skill.kind == Kind::Guide && value == "yes" => skill.kind = Kind::Switch,
            "switch" => return Err("switch is yes, on a tool guide".into()),
            other => return Err(format!("unknown key {other}")),
        }
    }
    if skill.name.is_empty() || skill.description.is_empty() {
        return Err("it needs a name and a description".into());
    }
    if skill.title.is_empty() {
        skill.title.clone_from(&skill.name);
    }
    Ok(skill)
}

/// What is on, as the agent's prompt lists it; empty if nothing is. Each
/// by its `short`, a few words on what it is for: the list is read on
/// every call, while the decision model, which picks the skills, is given
/// each description whole, with its "Only when…" and "Not for…"
/// (2026-12-06, docs/areas/prompts.md). A file without a `short` (a skill
/// of mine) is listed by its description without the quoted examples.
pub fn listed(on: &[&Skill]) -> String {
    on.iter().map(|s| format!("- {}: {}\n", s.name, if s.short.is_empty() { without_examples(&s.description) } else { s.short.clone() })).collect()
}

/// `text` without its examples of what I'd say, each a parenthesis that
/// opens with a quote: ` ("remind me to call mom at 6")`. About a fifth of
/// the skills' list (2026-12-02, docs/areas/prompts.md).
fn without_examples(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(" (\"") {
        let Some(len) = rest[at..].find("\")").map(|end| end + 2) else { break };
        out.push_str(&rest[..at]);
        rest = &rest[at + len..];
    }
    out.push_str(rest);
    out
}

/// The last day before `today` with a log (entries, or free text; not only
/// sections): yesterday, or Friday on a Monday. `None` if there is none.
pub fn day_to_summarise(journal: &Journal, today: &str) -> Result<Option<String>> {
    Ok(journal.days()?.into_iter().filter(|d| d.date.as_str() < today && d.has_log).map(|d| d.date).max())
}

/// A skill as a device runs it in a section: it doesn't. The agent is on
/// the pod, and writes the section there; a device that fills today
/// itself (its pod not reached) says so in the section.
pub struct OnPod(pub &'static Skill);

#[async_trait]
impl Fill for OnPod {
    fn name(&self) -> &'static str {
        &self.0.name
    }

    fn title(&self) -> &'static str {
        &self.0.title
    }

    /// The section's text in the template is what I ask of the skill.
    fn uses_template_text(&self) -> bool {
        true
    }

    fn idle(&self) -> Option<Duration> {
        Some(IDLE)
    }

    async fn fill(&self, _input: FillInput, _ctx: &Context, _out: &mut Sink) -> std::result::Result<(), FillError> {
        Err(FillError::Config("Written by the agent on your pod: refresh to ask it, once the pod is reached".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn names(skills: &[&Skill]) -> Vec<&'static str> {
        skills.iter().map(|s| find(&s.name).unwrap().name.as_str()).collect()
    }

    /// Settings' Tools for this computer says what works in a local
    /// journal and names what needs a pod, from the guides' own lines.
    #[test]
    fn settings_says_what_a_local_agent_can_do_and_what_needs_a_pod() {
        let said = super::local_abilities();
        let titles: Vec<&str> = said.works.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["Earlier days", "Search my notes", "My calendar", "The markets", "Edit my text", "Post in my log", "Remember me", "Know my notes", "My daily template", "My skills", "Delete from my day", "Look at my photos", "Day subtitles and summaries", "Later notes on past days", "Search the web", "Run Python", "Run a task of several steps", "Keep my week's plan", "Show me around"]);
        // The one with a switch is known by its guide's name; what of it still needs a pod is said.
        let python = said.works.iter().find(|a| a.name == "python").unwrap();
        assert!(python.title == "Run Python" && python.here.contains("no network") && python.short.ends_with("a chart.") && all().iter().any(|s| s.name == "python" && s.short.ends_with("data fetched from the web.")) && python.pod_only.contains("needs a pod"), "{python:?}");
        let web = said.works.iter().find(|a| a.title == "Search the web").unwrap();
        assert!(web.here.starts_with("The program searches the web by itself") && web.pod_only.contains("article"));
        let notes = said.works.iter().find(|a| a.title == "Know my notes").unwrap();
        assert!(notes.here.contains("waits on its page"));
        let memory = said.works.iter().find(|a| a.title == "Remember me").unwrap();
        assert!(memory.here.contains("given my memory") && memory.pod_only.contains("overnight"));
        assert!(said.pod.iter().any(|t| t == "Keep my reminders") && said.pod.iter().any(|t| t == "Research a question") && said.pod.iter().any(|t| t == "Work on a file I add"));
        assert!(!said.pod.iter().any(|t| titles.contains(&t.as_str())));
    }

    #[test]
    fn the_list_leaves_out_the_examples() {
        assert_eq!(without_examples(r#"Remind me at a time ("remind me to call mom at 6"); and snooze one ("remind me again Monday", "I did it")."#), "Remind me at a time; and snooze one.");
        assert_eq!(without_examples("A day (yesterday, a date), or not (\"open"), "A day (yesterday, a date), or not (\"open");
    }

    #[test]
    fn the_list_names_a_skill_in_a_few_words() {
        // Every built-in one has its few words (the search skill the most: it
        // holds "my journal first"), and the list is under half of
        // what the descriptions were (5,580 characters, 2026-12-06).
        for skill in all() {
            assert!(!skill.short.is_empty() && skill.short.chars().count() <= 250, "{}: {}", skill.name, skill.short);
        }
        let listed = listed(&all().iter().collect::<Vec<_>>());
        assert!(listed.contains("- reminders: Remind me at a time, once or repeating; snooze, change, cancel or tick one.\n") && !listed.contains("(\""), "{listed}");
        assert!(listed.chars().count() < 2600, "{}", listed.chars().count());
        // A skill of mine has none: its description, without the examples.
        let mine = parse("---\nname: weekly-review\ndescription: Look back at my week (\"review my week\").\ntools: [read_day]\n---\nDo it.\n", true).unwrap();
        assert_eq!(super::listed(&[&mine]), "- weekly-review: Look back at my week.\n");
    }

    #[test]
    fn the_built_in_guides_and_skills_read() {
        let of = |kind| all().iter().filter(|s| s.kind == kind).map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(of(Kind::Guide), ["earlier-days", "search-notes", "calendar", "markets", "mail", "edit-text", "post", "reminders", "jobs", "memory", "notes", "templates", "skills", "delete-posts", "photos", "files", "day-subtitle", "addendum", "plan", "tour"]);
        assert_eq!(of(Kind::Switch), ["web", "python", "workflows"]);
        assert_eq!(of(Kind::Skill), ["research", "yesterday"]);
        for skill in all() {
            // The tour is words only (beta-first-start.md, the first-start try's findings).
            assert!(!skill.body.is_empty() && (!skill.tools.is_empty() || skill.name == "tour"), "{}", skill.name);
        }
        assert_eq!(find("earlier-days").unwrap().tools, ["read_day", "list_days"]);
        assert!(skill("yesterday").is_some() && skill("web").is_none() && skill("nope").is_none());
    }

    /// docs/epics/local-agent.md, LOCAL-1: every built-in file says its
    /// mode, and one that is the pod's only says why.
    #[test]
    fn every_guide_and_skill_says_where_it_works() {
        let of = |mode| all().iter().filter(|s| s.mode() == mode).map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(of(Mode::Both), ["earlier-days", "search-notes", "calendar", "markets", "edit-text", "post", "memory", "notes", "templates", "skills", "delete-posts", "photos", "day-subtitle", "addendum", "web", "python", "workflows", "plan", "tour"]);
        assert_eq!(of(Mode::Pod), ["mail", "reminders", "jobs", "files", "research", "yesterday"]);
        for skill in all() {
            match skill.mode() {
                // Work with no tool of ours is said in words: the web's, which the program does itself.
                Mode::Both => assert!(!skill.local.as_ref().unwrap().is_empty() || !skill.here.is_empty(), "{} says how it works in a local journal", skill.name),
                Mode::Pod => assert!(!skill.pod_only.is_empty() && skill.here.is_empty(), "{} says why it needs a pod", skill.name),
            }
        }
        assert_eq!(local_tools(true).last(), Some(&"run_python"));
        assert_eq!(local_tools(true)[..local_tools(true).len() - 1], local_tools(false));
        assert_eq!(local_tools(false), ["read_day", "list_days", "search", "read_calendar", "read_markets", "propose_edit", "add_entry", "reply", "save_image", "remember", "list_notes", "read_note", "create_note", "set_note", "add_to_note", "remove_from_note", "merge_note", "edit_note", "move_content", "list_indexes", "file_in_index", "edit_index", "create_index", "read_template", "propose_template_change", "read_skill", "propose_delete", "read_image", "set_addendum", "delete_addendum", "list_articles", "read_article", "start_workflow", "steer_workflow", "list_workflows", "undo_workflow", "read_week_plan", "add_to_week_plan", "change_week_plan"]);
        let web = find("web").unwrap();
        // Its search is the program's own; the articles I kept are read with our tools.
        assert_eq!((web.local.as_deref(), web.pod_only.as_str()), (Some(&["list_articles".to_owned(), "read_article".to_owned()][..]), "Keeping a page as an article needs a pod."));
        assert!(web.here.starts_with("The program searches the web by itself"));
    }

    #[test]
    fn a_file_says_its_mode_in_its_frontmatter() {
        let read = |lines: &str| parse(&format!("---\nname: n\ndescription: d\ntools: [t]\n{lines}---\nbody\n"), false);
        let both = read("local: [read_day, search]\npod_only: A part needs a pod.\n").unwrap();
        assert_eq!((both.mode(), both.local.as_deref().unwrap(), both.pod_only.as_str()), (Mode::Both, &["read_day".to_owned(), "search".to_owned()][..], "A part needs a pod."));
        // A file with no `local`, as a skill of mine is, is the pod's.
        assert_eq!(read("").unwrap().mode(), Mode::Pod);
        assert_eq!(read("local: read_day\n").unwrap_err(), "local is a list, as [a, b]");
    }

    #[test]
    fn everything_is_on_until_turned_off_and_a_skill_needs_its_tools() {
        assert_eq!(on(&[]).len(), all().len());
        let off = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        // A guide has no switch: turning it off does nothing.
        assert!(names(&on(&off(&["notes"]))).contains(&"notes"));
        let no_research = names(&on(&off(&["research"])));
        assert!(!no_research.contains(&"research") && no_research.contains(&"web") && no_research.contains(&"yesterday"));
        // Without the web there is no research, whatever its own switch says.
        let no_web = names(&on(&off(&["web"])));
        assert!(!no_web.contains(&"web") && !no_web.contains(&"research") && no_web.contains(&"yesterday") && no_web.contains(&"workflows"));
        assert_eq!(needs(find("research").unwrap(), &off(&["web"])).map(|s| s.name.as_str()), Some("web"));
        assert_eq!(needs(find("research").unwrap(), &off(&["python"])), None);
        assert!(!no_web.iter().any(|n| find(n).unwrap().tools.iter().any(|t| t == "web_search")), "nothing on names the web's tools");
    }

    #[test]
    fn a_file_is_read_or_refused() {
        let skill = parse("---\nname: x\ndescription: Does x: well.\ntools: []\n---\n\nDo x.\n", true).unwrap();
        assert_eq!((skill.title.as_str(), skill.description.as_str(), skill.body.as_str()), ("x", "Does x: well.", "Do x."));
        assert!(skill.tools.is_empty() && skill.kind == Kind::Skill);
        assert!(parse("name: x\n", true).is_err());
        assert!(parse("---\nname: x\n", true).is_err());
        assert!(parse("---\nname: x\n---\n", true).is_err());
        assert!(parse("---\nname: x\ndescription: y\ntools: read_day\n---\n", true).is_err());
        assert!(parse("---\nname: x\ndescription: y\nshell: yes\n---\n", true).is_err());
        assert_eq!(parse("---\nname: x\ndescription: y\nswitch: yes\n---\nz", false).unwrap().kind, Kind::Switch);
        assert_eq!(parse("---\nname: x\ndescription: y\n---\nz", false).unwrap().kind, Kind::Guide);
        assert!(parse("---\nname: x\ndescription: y\nswitch: yes\n---\nz", true).is_err(), "a skill's switch is its own");
        assert!(parse("---\nname: x\ndescription: y\nswitch: no\n---\nz", false).is_err());
    }

    #[test]
    fn the_last_day_with_a_log_before_today() {
        let dir = TempDir::new().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        assert_eq!(day_to_summarise(&journal, "2026-11-09").unwrap(), None);
        // Thursday and Friday have logs; the weekend has only sections.
        fs::write(dir.path().join("2026-11-05.md"), "<!-- entry 09:00 -->\nThursday\n").unwrap();
        fs::write(dir.path().join("2026-11-06.md"), "Friday, written by hand\n").unwrap();
        fs::write(dir.path().join("2026-11-07.md"), "<!-- section notes -->\n## Notes\nonly a section\n").unwrap();
        fs::write(dir.path().join("2026-11-08.md"), "").unwrap();
        fs::write(dir.path().join("2026-11-09.md"), "<!-- entry 08:00 -->\ntoday\n").unwrap();
        assert_eq!(day_to_summarise(&journal, "2026-11-09").unwrap().as_deref(), Some("2026-11-06"));
        assert_eq!(day_to_summarise(&journal, "2026-11-06").unwrap().as_deref(), Some("2026-11-05"));
        assert_eq!(day_to_summarise(&journal, "2026-11-05").unwrap(), None);
    }

    #[test]
    fn a_journals_own_skills_replace_and_add_to_the_built_in_ones() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        assert_eq!(all_in(root).len(), all().len());
        assert_eq!(skill_in(root, "research"), skill("research"));
        fs::create_dir_all(root.join(FOLDER)).unwrap();
        let file = |name: &str, body: &str| format!("---\nname: {name}\ntitle: Mine\ndescription: Does it my way.\ntools: [web_search]\n---\n\n{body}\n");
        fs::write(root.join("skills/research.md"), file("research", "Only first-hand sources.")).unwrap();
        fs::write(root.join("skills/weekly-review.md"), file("weekly-review", "Look back at the week.").replace("\n", "\r\n")).unwrap();
        // Left out: named as a guide, named other than its file, not a skill's file, not a name.
        fs::write(root.join("skills/web.md"), file("web", "x")).unwrap();
        fs::write(root.join("skills/other.md"), file("another", "x")).unwrap();
        fs::write(root.join("skills/broken.md"), "no frontmatter").unwrap();
        fs::write(root.join("skills/Loud.md"), file("Loud", "x")).unwrap();
        fs::write(root.join("skills/notes.txt"), "x").unwrap();

        assert_eq!(mine(root).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["research", "weekly-review"]);
        // Mine takes the built-in one's place, where it was; my others come last.
        let every = all_in(root);
        assert_eq!(every.len(), all().len() + 1);
        assert_eq!(skill_in(root, "research").unwrap().body, "Only first-hand sources.");
        assert_eq!(every.last().unwrap().name, "weekly-review");
        assert_eq!(skill_in(root, "weekly-review").unwrap().body, "Look back at the week.");
        assert!(every.iter().find(|s| s.name == "web").unwrap().kind == Kind::Switch && skill_in(root, "web").is_none());
        // Read twice, it is the same one kept.
        assert!(std::ptr::eq(skill_in(root, "weekly-review").unwrap(), skill_in(root, "weekly-review").unwrap()));
        // Mine wait for the tools they name, as the built-in ones do.
        let no_web = on_in(root, &["web".to_owned()]);
        assert!(!no_web.iter().any(|s| s.name == "weekly-review" || s.name == "research") && no_web.iter().any(|s| s.name == "yesterday"));
        // Deleted, the built-in one is back.
        fs::remove_file(root.join("skills/research.md")).unwrap();
        assert_eq!(skill_in(root, "research"), skill("research"));
    }

    #[test]
    fn a_skill_of_mine_is_checked_in_words() {
        let ok = "---\nname: weekly-review\ndescription: Look back.\ntools: [read_day]\n---\nDo it.\n";
        assert_eq!(problem("weekly-review", ok), None);
        assert!(problem("Weekly", ok).unwrap().contains("lowercase"));
        assert!(problem("notes", ok).unwrap().contains("tool's guide"));
        assert!(problem("review", ok).unwrap().contains("must be the same"));
        assert!(problem("weekly-review", "just text").unwrap().contains("doesn't read"));
        assert!(problem("weekly-review", "---\nname: weekly-review\ndescription: x\n---\n\n").unwrap().contains("no instructions"));
        assert_eq!((name_of("skills/weekly-review.md"), name_of("skills/a/b.md"), name_of("skills/A.md"), name_of("notes/a.md")), (Some("weekly-review"), None, None, None));
        assert_eq!(path("research"), "skills/research.md");
        assert!(built_in_text("research").unwrap().starts_with("---\nname: research\n") && built_in_text("web").is_none());
    }
}
