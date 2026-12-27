//! The agent's tools and the journal's scope (AGT-5, AGT-6;
//! docs/epics/done/agent.md).
//!
//! Every tool is our own code that reaches only what it is written to: a
//! journal's days and its search index, read only, and the skills' own
//! instructions. None takes a path, runs code or opens a shell, and none is
//! handed the agent's key, which stays with the model client
//! (`Agent::ask`). The agent writes only through its reply (answers.rs)
//! and the edits it proposes for review (`propose_edit`, AGT-7), which
//! change nothing until I approve them, and reach only my own posts in
//! the thread asked in; and, written at once, a day's subtitle
//! (`set_subtitle`), my reminder lists (`reminders.rs`), the week's plan (`plan.rs`), its jobs
//! (`jobs.rs`), its memory (`memory.rs`) and my notes' New
//! (`notes.rs`).
//!
//! A tool is a `Tool` in `ALL`, one file each. Which tools a run is offered
//! follows from what is on (the core's skills.rs): every tool named by a
//! tool guide, but the web's and Python's while those are switched off, and
//! a skill's own while it is off;
//! with `read_skill` to read their instructions. Before any call runs,
//! `Scope::check` (Sailboat's `before_tool_call`) refuses a tool not
//! offered, and the tool's own `check` turns the model's input into a
//! typed call or refuses it: input that isn't what the tool takes, a day
//! that isn't a date or hasn't come yet. Whatever text in the journal or a
//! tool's result asks for, nothing else can run. There is no sandbox yet
//! (Q2): the scope holds because these are the only tools.

mod calendar;
pub mod data;
mod days;
mod indexes;
mod delete;
mod edit;
mod jobs;
mod mail;
mod markets;
mod memory;
pub mod new_note;
pub mod uploads;
mod photos;
mod plan;
pub mod post;
pub mod python;
mod reminders;
mod search;
pub mod skill;
pub mod subtitle;
pub mod template;
pub mod addendum;
pub mod notes;
pub mod undo;
mod articles;
mod web;
/// An image kept in a day's attachments, and its name from its address: the
/// reader keeps an article's pictures as an answer's are kept (articles.rs).
pub(crate) use web::{image_stem, save as keep_attachment};
pub mod workflow;

pub use edit::ThreadScope;

use std::{
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::NaiveDate;
use serde_json::{Map, Value, json};

use super::{skills::Skill, web::Online};
use crate::server::PodJournal;

/// How a tool's call lands (the tool contract, epics/done/agent-workflows.md):
/// what a workflow needs to order its steps, wait for me and undo them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lands {
    /// It changes nothing.
    Read,
    /// It changes the journal at once.
    AtOnce,
    /// It drafts a change I approve or reject (suggestions, a deletion to
    /// confirm), on the page its call names.
    WaitsForMe,
}

/// A call run with the agent rather than on the journal alone
/// (`Checked::on_agent`): it needs the agent's own model, or its routines.
#[derive(Debug)]
pub enum AgentCall {
    Note(notes::NoteAct),
    Workflow(workflow::WorkflowAct),
}

/// A tool the agent can be given.
pub trait Tool: Sync {
    fn name(&self) -> &'static str;
    /// How its calls land: every tool says, so a new one can't be left out
    /// of the contract.
    fn lands(&self) -> Lands;
    /// Whether a call that writes keeps what puts it back (`Checked::undo`):
    /// a workflow plans only tools that do.
    fn undoable(&self) -> bool {
        false
    }
    /// For the model: what it does and when to use it.
    fn description(&self) -> &'static str;
    /// Its input's JSON schema.
    fn input(&self) -> Value;
    /// Whether it acts on the thread asked in, so isn't offered outside
    /// one (an agent's section).
    fn needs_thread(&self) -> bool {
        false
    }
    /// Whether what it gives is for me to act on as I read the answer (a
    /// link to press), so it is offered in a talk with me alone: not to a
    /// job, which runs with no one there, nor to a plan being made. It
    /// changes nothing (`Lands::Read`), which would else let it into both.
    fn in_talk_only(&self) -> bool {
        false
    }
    /// The model's input as a call this tool runs, or why not, in words for
    /// the model.
    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String>;
}

/// A call its tool's check let through.
pub trait Checked: Send + fmt::Debug {
    /// What it does, for the thread while the answer comes: `read Tue, Oct 4`.
    fn label(&self) -> String;
    /// Runs it: what to tell the model. Blocks.
    fn run(&self, journal: &PodJournal) -> std::io::Result<String>;
    /// Runs it as the tool result's content for the model: `run`'s text,
    /// or blocks of its own (an image, `view_image`); `Err` is an error
    /// to tell it.
    fn run_content(&self, journal: &PodJournal) -> std::io::Result<Result<Value, String>> {
        self.run(journal).map(|text| Ok(Value::String(text)))
    }
    /// The call, if it goes to the web rather than the journal: then it
    /// runs there (`web::run`), and `run` isn't called.
    fn on_web(&self) -> Option<web::WebCall> {
        None
    }
    /// The call, if it needs the agent's own model to do it (a merge, a
    /// change drafted in a note): then the scope runs it with the agent
    /// (`notes::act`), and `run` isn't called.
    fn on_agent(&self) -> Option<AgentCall> {
        None
    }
    /// What it changes, as a journal path (`notes/Kotor.md`): a workflow
    /// checks it hasn't changed under a step before the step runs.
    fn item(&self) -> Option<String> {
        None
    }
    /// What puts back what it changed, once it has run: built from what it
    /// read before writing.
    fn undo(&self) -> Option<undo::Undo> {
        None
    }
    /// Whether it gives the run the content of a file I added
    /// (docs/epics/done/uploads.md): the run can't change the agent's memory
    /// after, as one that has read the web (`Bounds::read_outside`).
    fn reads_upload(&self) -> bool {
        false
    }
    /// The upload it reads, as the call names it (`uploads::find`): one
    /// kept from a mail (`Upload::from_mail`) is run as mail is
    /// (`Scope::run_mail`).
    fn upload(&self) -> Option<&str> {
        None
    }
    /// Whether it gives the run my mail (docs/epics/gmail.md): then the
    /// scope runs it apart (`Scope::run_mail`), and the run is held as one
    /// that read mail (`Bounds::read_mail`).
    fn reads_mail(&self) -> bool {
        false
    }
    /// The messages it read, once run, each its subject and its link in
    /// Gmail: listed under the answer, as the pages read on the web are.
    fn mail_read(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// A web address this call's code builds itself, for me to press
    /// (`draft_event`'s): it stays in the answer of a run that read
    /// outside (`Bounds::own_links`).
    fn own_link(&self) -> Option<String> {
        None
    }
    /// Whether what it gives is a skill's instructions, not something of
    /// mine: kept out of what an address the run writes is checked against
    /// (`Bounds::private`), since they name addresses as examples.
    fn instructions(&self) -> bool {
        false
    }
}

/// What the checks hold a call to: the journal's today, the skills on,
/// the thread asked in, if the run answers in one, and the text the run
/// was given so far (`given`).
pub struct Bounds {
    pub today: NaiveDate,
    pub skills: Vec<&'static Skill>,
    pub thread: Option<Arc<ThreadScope>>,
    /// What the run was given, as text, by anyone but itself: the request,
    /// what the journal's tools read while the run was still `clean`, and
    /// what the web's tools found, as fetched. `fetch_page` reads only an
    /// address in it (`web::seen`), so a text the run could have written
    /// itself must never get in: see `clean`.
    pub given: Mutex<String>,
    /// What the run read that is mine: the request with its thread and
    /// what came with it, and what every tool but the web's gave it (my
    /// journal, my mail, a file I added), kept whatever the run had read
    /// before. An address the run writes for `fetch_file` may hold no run
    /// of it (`data::carried`).
    pub private: Mutex<String>,
    /// The files of data the run fetched from the web, for its Python
    /// (`data::Fetched`): they go when the run ends.
    pub fetched: data::Fetched,
    /// The web addresses the run's calls built in code for me to press
    /// (`Checked::own_link`): a drafted event's link to Google Calendar.
    /// `settle_links` keeps them in an answer that read outside, as it
    /// keeps the pages read (the developer, 2026-12-11: an event drafted
    /// from a PDF I added came without its link, three times). Not in
    /// `given`: the event's words are the run's own, so `fetch_page` must
    /// not follow it. Its host and its fields are fixed by the code; what
    /// the run chose is the event's words, which I see before I save.
    pub own_links: Mutex<String>,
    /// Whether the run has done what lets it put words of its own into a
    /// tool's result: a call that changes the journal (read back, it is the
    /// run's own writing) or a Python program (its output is). From then on
    /// no result of the journal's tools is `given`.
    pub closed: AtomicBool,
    /// `clean`, and whether a file's text is still given (`Scope::round`),
    /// as they were when the round of calls being run was asked for: the
    /// model wrote every call of a round before any of them ran, so a
    /// journal read beside the run's first search is still given, whichever
    /// of the two ends first.
    pub round: (AtomicBool, AtomicBool),
    /// The pages the run read on the web, a research's and `fetch_page`'s,
    /// and whether it ran a research (`Scope::researched`).
    /// Each page once, its title and address, in the order read: the list
    /// under the answer (`requests::sources_list`).
    pub sources: Mutex<Vec<(String, String)>>,
    pub researched: AtomicBool,
    /// How many parts of each long page or PDF the run was given, by its
    /// address: at most `web::PARTS_A_RUN` (`Scope::fetch`).
    pub parts: Mutex<std::collections::HashMap<String, usize>>,
    /// Whether the run has gone to the web: then it can't change the
    /// agent's memory (`remember`), so what a page says stays in this one
    /// answer (docs/epics/done/memories.md).
    pub tainted: AtomicBool,
    /// Whether the run has read a file I added (docs/epics/done/uploads.md): its
    /// content is as a page's for the agent's memory, which it can't change
    /// then. It may still plan: I chose the file, and see the plan first.
    pub read_file: AtomicBool,
    /// Whether the run has read my mail (docs/epics/gmail.md, Guardrails).
    /// Anyone can send me a mail, so from then on the run can't change the
    /// agent's memory or start a workflow, no call of its may carry a web
    /// address the run wasn't given elsewhere (`mail_address`), and none
    /// is left in its answer (`Scope::settle_links`). What the mail tools
    /// gave is not in `given`.
    pub read_mail: AtomicBool,
    /// The note the run answers under, in one of its threads
    /// (docs/epics/note-threads.md): its thread is no day's.
    pub note: Option<String>,
    /// Only the tools that read (`Lands::Read`): a workflow's planning reads
    /// what its steps will change, and changes nothing. It hands in its plan
    /// with `submit_plan`, kept here.
    pub reads_only: bool,
    /// Only the tools that read, and suggesting a deletion, which waits
    /// for me (a job's run: it writes nothing but its answer, and a
    /// suggestion to confirm; the developer, 2026-11-10: "delete this in 10
    /// minutes" found no tool to do it with).
    pub suggests_only: bool,
    pub plan: Mutex<Option<Value>>,
    /// Set by a call that ends the run (`submit_plan`): what the run answers,
    /// with no further call to the model (`Scope::take_end`).
    pub ends: Mutex<Option<String>>,
    /// What this run changed, an item a call let through (a write tool's,
    /// `Checked::item`): with the workflows skill on, a change to a second
    /// item, or one past `MOST_DIRECT`, is refused, for `start_workflow`.
    pub writes: Mutex<Vec<String>>,
    /// Who the run writes as, `by a1 "Iris"`: an addendum it starts is marked so.
    pub author: Option<String>,
    /// Whether the run is given only the tools of the skills loaded
    /// (`Scope::lazy`), and which are: by name, those picked for the request
    /// first, then those the run read or called a tool of.
    pub lazy: bool,
    pub loaded: Mutex<Loaded>,
}

/// The skills a run has loaded: picked for it, or read as it went.
#[derive(Default)]
pub struct Loaded {
    /// By name, in the order they were loaded.
    pub names: Vec<String>,
    /// How many of them were loaded before the run began (`Scope::load`).
    pub picked: usize,
    /// Set when the run loads one; taken by `Scope::loaded_more`.
    pub more: bool,
}

/// The skills whose tools a run always has, loaded or not: searching my
/// journal and reading a day, the web and a research. Workflows' tools come
/// when picked or while a plan is in play (`workflows::in_play`, loaded by
/// the reply), since a plan is started or steered by a word in any thread
/// ("go ahead"): always there, they were 850 tokens of every reply's first
/// call and not called once in two days (2026-12-02, docs/areas/prompts.md).
const ALWAYS: [&str; 4] = ["search-notes", "earlier-days", "web", "research"];

impl Bounds {
    /// The thread asked in as a link to it on its day, for what is kept
    /// with it (a reminder's, a job's, a memory's source); `None` in a
    /// note's thread, which is no day's (WF-1).
    pub fn thread_link(&self) -> Option<todayd_core::daylinks::DayLink> {
        if self.note.is_some() {
            return None;
        }
        let thread = self.thread.as_ref()?;
        todayd_core::daylog::marker_fields(&thread.block).map(|(created, _, _)| todayd_core::daylinks::DayLink { date: self.today.format("%Y-%m-%d").to_string(), anchor: Some(created.replace(' ', "T")) })
    }

    pub fn taint(&self) {
        self.tainted.store(true, Ordering::SeqCst);
    }

    pub fn read_a_file(&self) {
        self.read_file.store(true, Ordering::SeqCst);
    }

    /// Whether the run has read the web, a file I added or my mail.
    pub fn read_outside(&self) -> bool {
        self.read_strangers() || self.read_file.load(Ordering::SeqCst)
    }

    pub fn read_mail(&self) -> bool {
        self.read_mail.load(Ordering::SeqCst)
    }

    /// Whether what a tool of the journal reads is still `given`: the run
    /// has read nothing from outside and written nothing (`closed`). After
    /// either, a page, a mail or a file may be steering the run, and a
    /// tool's result may hold the run's own words (the name it asked for,
    /// said back in an error; a note it just changed; a program's output):
    /// an address made up to carry my journal out would become one it "was
    /// given" (the security review, 2026-11-28). The web's own results stay
    /// given, as fetched, so a research still follows a page's links.
    pub fn clean(&self) -> bool {
        !self.closed.load(Ordering::SeqCst) && !self.read_outside()
    }

    /// Whether the run has read what strangers wrote: the web, or my mail.
    pub fn read_strangers(&self) -> bool {
        self.tainted() || self.read_mail()
    }

    /// A web address in `input` that a run which read mail may not carry:
    /// one it wasn't given outside the mail. So nothing a mail says, and
    /// nothing of a mail, goes into a search, a post, a reminder or a note
    /// as an address to be followed.
    fn mail_address(&self, input: &Value) -> Option<String> {
        fn walk(value: &Value, into: &mut String) {
            match value {
                Value::String(text) => {
                    into.push_str(text);
                    into.push('\n');
                }
                Value::Array(items) => items.iter().for_each(|v| walk(v, into)),
                Value::Object(fields) => fields.values().for_each(|v| walk(v, into)),
                _ => {}
            }
        }
        let mut text = String::new();
        walk(input, &mut text);
        let given = self.given.lock().unwrap();
        crate::agent::mail::addresses(&text).into_iter().map(|(_, address)| address).find(|address| !crate::agent::web::seen(address, &given)).map(str::to_owned)
    }

    pub fn tainted(&self) -> bool {
        self.tainted.load(Ordering::SeqCst)
    }

    /// Loads the skill `name`: where tools come with their skill, its
    /// tools are shown from the next round. Kept in any run, as what the
    /// run read (`Scope::loaded_after`).
    fn load(&self, name: &str) {
        let mut loaded = self.loaded.lock().unwrap();
        if !loaded.names.iter().any(|n| n == name) {
            loaded.names.push(name.to_owned());
            loaded.more |= self.lazy && !ALWAYS.contains(&name);
        }
    }

    /// Whether the run is shown the tools of `skill`.
    fn shows(&self, skill: &Skill) -> bool {
        !self.lazy || ALWAYS.contains(&skill.name.as_str()) || self.loaded.lock().unwrap().names.contains(&skill.name)
    }
}

/// Every tool there is.
static ALL: [&dyn Tool; 60] = [&ReadSkill, &days::ReadDay, &days::ListDays, &search::SearchJournal, &edit::ProposeEdit, &delete::ProposeDelete, &photos::ViewImage, &subtitle::SetSubtitle, &addendum::SetAddendum, &addendum::DeleteAddendum, &web::WebSearch, &web::FetchPage, &articles::ListArticles, &articles::ReadArticle, &articles::KeepArticle, &web::Research, &python::RunPython, &data::FetchFile, &post::AddEntry, &post::ReplyInThread, &web::SaveImage, &calendar::ReadCalendar, &calendar::DraftEvent, &markets::ReadMarkets, &reminders::ListReminders, &reminders::AddReminder, &reminders::ChangeReminder, &plan::ReadPlan, &plan::AddToPlan, &plan::ChangePlan, &jobs::ListJobs, &jobs::AddJob, &jobs::ChangeJob, &memory::Remember, &notes::ListNotes, &notes::ReadNote, &new_note::CreateNote, &notes::SetNote, &notes::AddToNote, &notes::RemoveFromNote, &notes::MergeNote, &notes::EditNote, &notes::MoveContent, &indexes::ListIndexes, &indexes::FileInIndex, &indexes::CreateIndex, &workflow::StartWorkflow, &workflow::SteerWorkflow, &workflow::ListWorkflows, &template::ReadTemplate, &template::ProposeTemplateChange, &skill::ProposeSkillChange, &uploads::ListUpload, &uploads::ReadUpload, &workflow::RunCalls, &workflow::UndoWorkflow, &mail::SearchMail, &mail::ReadMail, &mail::ReadMailAttachment, &mail::DraftMail];

/// No tool is `strict` (2026-11-06): Anthropic compiles a grammar for a
/// request's strict tool schemas before it answers, which took 25 to 50 s
/// on a tool set it hadn't compiled lately, and wasn't reliably cached:
/// measured from the pod's VM, the same request answered in about 2 s with
/// no strict tools. Each tool checks its input itself (`Tool::check`), and a
/// wrong one goes back to the model as an error to correct. (Before that,
/// strict tools were also capped at 20 a request.)
/// A tool's definition, as the model is given it: not strict (above).
fn definition(tool: &'static dyn Tool) -> Value {
    json!({ "name": tool.name(), "description": tool.description(), "input_schema": tool.input() })
}

/// Every tool's name.
#[cfg(test)]
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|t| t.name())
}

pub fn find(name: &str) -> Option<&'static dyn Tool> {
    ALL.iter().copied().find(|t| t.name() == name)
}

/// The tools offered within `bounds`: `read_skill` if anything is on, and
/// the tools named by the guides and skills that are on, but those for a
/// thread outside one.
fn offered(bounds: &Bounds) -> Vec<&'static dyn Tool> {
    let skills = &bounds.skills;
    ALL.iter()
        .copied()
        .filter(|tool| if tool.name() == ReadSkill.name() { !skills.is_empty() } else { skills.iter().any(|s| s.tools.iter().any(|t| t == tool.name())) })
        .filter(|tool| bounds.thread.is_some() || !tool.needs_thread())
        // A file of data comes with Python, whose guide names it, and goes online: not with the web off.
        .filter(|tool| tool.name() != data::FetchFile.name() || skills.iter().any(|s| s.name == "web"))
        .filter(|tool| !bounds.suggests_only || tool.lands() == Lands::Read || tool.name() == delete::ProposeDelete.name())
        .filter(|tool| !(bounds.suggests_only || bounds.reads_only) || !tool.in_talk_only())
        // A plan reads, looks things up on the web and computes, when those
        // skills are on, and puts what it found into its steps; it starts no
        // workflow of its own. What it reads can't act: I see the plan first.
        .filter(|tool| !bounds.reads_only || (tool.lands() == Lands::Read && !matches!(tool.name(), "start_workflow" | "steer_workflow" | "list_workflows")))
        // The plan is handed in by a tool of its own, only in planning.
        .filter(|tool| bounds.reads_only || tool.name() != workflow::SubmitPlan.name())
        .chain(bounds.reads_only.then_some(&workflow::SubmitPlan as &'static dyn Tool))
        .collect()
}

/// The tools a run is shown: those offered, or in a run given tools with
/// their skill (`Scope::lazy`), those of the skills always there and the
/// ones loaded, with the tools no skill names (`read_skill`, a plan's
/// own). What may be called is `offered`, shown or not (`check`).
fn shown(bounds: &Bounds) -> Vec<&'static dyn Tool> {
    let all = offered(bounds);
    if !bounds.lazy {
        return all;
    }
    all.into_iter().filter(|tool| !bounds.skills.iter().any(|s| s.tools.iter().any(|t| t == tool.name())) || bounds.skills.iter().any(|s| bounds.shows(s) && s.tools.iter().any(|t| t == tool.name()))).collect()
}

/// What stands where a bare address was taken out of an answer that read
/// the web or a file (`Scope::settle_links`).
pub const NOT_GIVEN: &str = "(a link left out: it wasn't in your words or on a page read)";

/// `text`, which the agent wrote for a file in folder `dir` of `journal`
/// (`notes`, or `` for a day), with its links to notes put right
/// (`todayd_core::links::with_notes_found`: a note linked by its title
/// where its file has another name, the developer's finding of
/// 2026-12-22); `before` is the text it replaces. Each link put right,
/// and each that names no note, is said in the pod's log.
pub(crate) fn note_links(journal: &PodJournal, dir: &str, text: &str, before: Option<&str>) -> String {
    let found = journal.journal.note_links_found(dir, text, before);
    for (was, now) in &found.fixed {
        println!("todayd: a link to a note the agent wrote in {} put right: {was} is {now}", journal.entry.folder);
    }
    for target in &found.unknown {
        eprintln!("todayd: a link the agent wrote in {} names no note: {target}", journal.entry.folder);
    }
    found.text
}

/// The text a writing tool's call carries into the journal: the tool, its
/// input's field, and the folder its file is in. `Scope::check` puts the
/// links to notes in each right before the tool sees it. Not a job's task
/// or a memory's line, which are my words passed on, and not a field that
/// must match what a file has (`propose_edit`'s `old`).
const WRITTEN: &[(&str, &str, &str)] = &[
    ("add_entry", "text", ""),
    ("reply_in_thread", "text", ""),
    ("set_addendum", "text", ""),
    ("add_reminder", "text", ""),
    ("change_reminder", "text", ""),
    ("propose_edit", "new", ""),
    ("create_note", "text", todayd_core::notes::FOLDER),
];

/// The most changes to one note a run makes itself, in one answer: more
/// is a workflow's.
pub const MOST_DIRECT: usize = 3;

/// The check before a tool runs: the call, or why it is refused.
pub fn check(name: &str, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
    match offered(bounds).into_iter().find(|t| t.name() == name) {
        // A task that changes more than one note, or one note more than
        // `MOST_DIRECT` times, goes to the workflow role, which shows me the
        // plan first (the developer, 2026-11-09: a split done call by call
        // stopped half way, with no plan and no Cancel). A few changes to one
        // note are made here (the developer, 2026-11-26: every second change
        // was refused, so "merge this into that note", an add and a merge,
        // came back as a plan of one step to start).
        // Counted: changes to an item a workflow keeps coherent (a note), not
        // posts or reminders, which stand alone.
        Some(tool) => {
            // A tool of a skill not loaded is let through, and loads its
            // skill: loading keeps the prompt small, it isn't a permission.
            if bounds.lazy && let Some(skill) = bounds.skills.iter().find(|s| s.tools.iter().any(|t| t == name)).filter(|_| !bounds.skills.iter().any(|s| bounds.shows(s) && s.tools.iter().any(|t| t == name))) {
                bounds.load(&skill.name);
            }
            // After reading mail, no call carries an address from it
            // (`fetch_page` has its own check, and says more).
            if bounds.read_mail() && !matches!(name, "fetch_page" | "search_mail" | "read_mail" | "read_mail_attachment") && let Some(address) = bounds.mail_address(input) {
                return Err(format!("{name} can't carry the address {address} in an answer that read my mail: an address that wasn't in my own words or on a page you read stays out of what you write. Leave it out, and tell me to open the message in Gmail for its links."));
            }
            let call = tool.check(input, bounds)?;
            if tool.lands() != Lands::Read || name == "run_python" {
                bounds.closed.store(true, Ordering::SeqCst);
            }
            let counted = tool.lands() != Lands::Read && call.item().is_some() && !bounds.reads_only && bounds.skills.iter().any(|s| s.name == "workflows");
            if counted && let Some(item) = call.item() {
                let mut writes = bounds.writes.lock().unwrap();
                if writes.iter().any(|w| *w != item) {
                    return Err(format!("{name} would change a second note in one answer: a task that changes more than one goes to start_workflow, so I see the plan first. Call start_workflow with the whole task, saying what you changed already."));
                }
                if writes.len() >= MOST_DIRECT {
                    return Err(format!("{name} would be one change more than the {MOST_DIRECT} you make to a note in one answer: a task of more goes to start_workflow, so I see the plan first. Call start_workflow with the whole task, saying what you changed already."));
                }
                writes.push(item);
            }
            Ok(call)
        }
        None if bounds.suggests_only && find(name).is_some() => Err(format!("{name} isn't for a job: a job only reads, and may suggest a deletion with propose_delete, which I confirm")),
        None if bounds.reads_only && find(name).is_some() => Err(format!("{name} isn't for you to call: it's a step of the plan, which runs once I start it. Put it in submit_plan.")),
        None if find(name).is_some_and(|t| t.needs_thread() && bounds.thread.is_none()) => Err(format!("{name} works only in a thread I asked in")),
        None if find(name).is_some() => Err(format!("{name} isn't yours to use now: it is turned off in settings")),
        None => Err(format!("There is no tool named {name}: the only tools are those you were given")),
    }
}

/// What a run's tools may reach: one journal, read only, up to its today,
/// the skills that are on, the thread it answers in (`thread`), whose own
/// text of mine it may propose changes to, and the web, if the run is
/// given it (`with_web`) and the web is on.
#[derive(Clone)]
pub struct Scope {
    journal: Arc<PodJournal>,
    bounds: Arc<Bounds>,
    online: Option<Online>,
    /// The agent, for the calls it does with its own model (`on_agent`).
    agent: Option<Arc<super::Agent>>,
    /// The agent, only to read pages for a research (`with_reader`): a run
    /// with no `agent` (a section, a job) researches too.
    reader: Option<Arc<super::Agent>>,
    /// What in the journal the run is for, kept with its cost: a thread, a
    /// note, a day, an image (`with_item`).
    item: String,
}

/// How long the reader of one part of a long page may take (`Scope::fetch`).
const PART_TIME: std::time::Duration = std::time::Duration::from_secs(45);

impl Scope {
    pub fn new(journal: Arc<PodJournal>, today: NaiveDate, skills: Vec<&'static Skill>, thread: Option<Arc<ThreadScope>>) -> Self {
        Self { journal, bounds: Arc::new(Bounds { today, skills, thread, given: Mutex::default(), private: Mutex::default(), fetched: Default::default(), own_links: Mutex::default(), sources: Default::default(), researched: AtomicBool::new(false), closed: AtomicBool::new(false), round: (AtomicBool::new(true), AtomicBool::new(true)), tainted: AtomicBool::new(false), read_file: AtomicBool::new(false), read_mail: AtomicBool::new(false), note: None, reads_only: false, suggests_only: false, plan: Mutex::default(), ends: Mutex::default(), writes: Default::default(), author: None, lazy: false, loaded: Mutex::default(), parts: Mutex::default() }), online: None, agent: None, reader: None, item: String::new() }
    }

    /// The run is offered only the tools that read (a workflow's planning).
    pub fn reads_only(mut self) -> Self {
        Arc::get_mut(&mut self.bounds).expect("not shared yet").reads_only = true;
        self
    }

    /// The run is offered only the tools that read and `propose_delete` (a job's).
    pub fn suggests_only(mut self) -> Self {
        Arc::get_mut(&mut self.bounds).expect("not shared yet").suggests_only = true;
        self
    }

    /// The run is given tools with their skill: those of the skills always
    /// there (`ALWAYS`) and of the ones loaded, by `load` before it begins
    /// or by `read_skill` as it goes. For a reply on a model that pays the
    /// whole prompt once per reply (`model::keeps_cache`): 7,000 tokens less
    /// on each. docs/areas/prompts.md, "Tools with their skill".
    pub fn lazy(mut self) -> Self {
        Arc::get_mut(&mut self.bounds).expect("not shared yet").lazy = true;
        self
    }

    /// Loads the skills `names`, picked for the request before the run begins.
    pub fn load(&self, names: &[String]) {
        names.iter().for_each(|name| self.bounds.load(name));
        let mut loaded = self.bounds.loaded.lock().unwrap();
        loaded.picked = loaded.names.len();
        loaded.more = false;
    }

    /// Whether the run loaded a skill since this was last asked: its tools
    /// are to be shown from the next round (`Agent::ask`).
    pub fn loaded_more(&self) -> bool {
        std::mem::take(&mut self.bounds.loaded.lock().unwrap().more)
    }

    /// Every skill loaded so far: those picked, then those the run read.
    pub fn loaded(&self) -> Vec<String> {
        self.bounds.loaded.lock().unwrap().names.clone()
    }

    /// The skills the run loaded itself, after those picked for it: what
    /// the pick missed.
    pub fn loaded_after(&self) -> Vec<String> {
        let loaded = self.bounds.loaded.lock().unwrap();
        loaded.names[loaded.picked.min(loaded.names.len())..].to_vec()
    }

    /// The run writes as `by` (`requests::by`): an addendum it starts is marked so.
    pub fn by(mut self, by: String) -> Self {
        Arc::get_mut(&mut self.bounds).expect("not shared yet").author = Some(by);
        self
    }

    /// The run's bounds, for a workflow's runner to check its steps against.
    pub fn bounds(&self) -> &Bounds {
        &self.bounds
    }

    /// The run may call on the agent's own model, for a note's merge,
    /// reshape, take-out, change or move (`on_agent`).
    pub fn with_agent(mut self, agent: Arc<super::Agent>) -> Self {
        self.agent = Some(agent);
        self
    }

    /// The run is for `item` in the journal (a thread's target, a note's
    /// name, a day, an image's path), kept with its cost.
    pub fn with_item(mut self, item: &str) -> Self {
        item.clone_into(&mut self.item);
        self
    }

    pub fn item(&self) -> String {
        self.item.clone()
    }

    /// The journal's id, kept with the run's cost.
    pub fn journal_id(&self) -> String {
        self.journal.id().to_owned()
    }

    /// The run answers in a thread under note `name` (docs/epics/note-threads.md).
    pub fn in_note(mut self, name: &str) -> Self {
        Arc::get_mut(&mut self.bounds).expect("not shared yet").note = Some(name.to_owned());
        self
    }

    /// The run may have the agent's conversation model read pages for a
    /// research, and nothing else of the agent's.
    pub fn with_reader(mut self, agent: Arc<super::Agent>) -> Self {
        self.reader = Some(agent);
        self
    }

    /// The run may go online, through `online`, for the web's tools.
    pub fn with_web(mut self, mut online: Online) -> Self {
        // Each page the run reads is judged for the reader, in passing: one
        // that would read well in the app is remembered, so a link to it is
        // marked as an article's (articles.rs, `judged`).
        let (journal, web) = (self.journal.clone(), online.web.clone());
        online.read_html = Some(Arc::new(move |asked, at, html| crate::agent::articles::judged(journal.clone(), web.clone(), asked, at, html)));
        self.online = Some(online);
        self
    }

    /// What the run answers when a call of the round ended it (`Bounds::ends`,
    /// `ThreadScope::end_run`), taken: the model isn't asked again only to
    /// say it (the prompts log of 2026-12-03: "Received. Answer only:
    /// Planned." and the thread's line after a plan, 2 to 8 s each).
    pub fn take_end(&self) -> Option<String> {
        let ends = self.bounds.ends.lock().unwrap().take();
        let thread = self.bounds.thread.as_ref().and_then(|t| t.take_end());
        ends.or(thread)
    }

    /// A round of the run's calls starts: what the run had read by now
    /// decides whether the journal's tools' results in it are given
    /// (`Bounds::round`).
    pub fn round(&self) {
        self.bounds.round.0.store(self.bounds.clean(), Ordering::SeqCst);
        self.bounds.round.1.store(!self.bounds.closed.load(Ordering::SeqCst) && !self.bounds.read_strangers(), Ordering::SeqCst);
    }

    /// Keeps what the run was given, for `fetch_page`'s check: every text
    /// in `value` (the request's messages, a tool's result).
    pub fn given(&self, value: &Value) {
        fn walk(value: &Value, into: &mut String) {
            match value {
                Value::String(text) => {
                    into.push_str(text);
                    into.push('\n');
                }
                Value::Array(items) => items.iter().for_each(|v| walk(v, into)),
                Value::Object(fields) => fields.values().for_each(|v| walk(v, into)),
                _ => {}
            }
        }
        walk(value, &mut self.bounds.given.lock().unwrap());
    }

    /// Keeps what the run read that is mine (`Bounds::private`): every
    /// text in `value` (what the request is made of, a tool's result).
    pub fn private(&self, value: &Value) {
        fn walk(value: &Value, into: &mut String) {
            match value {
                Value::String(text) => {
                    into.push_str(text);
                    into.push('\n');
                }
                Value::Array(items) => items.iter().for_each(|v| walk(v, into)),
                Value::Object(fields) => fields.values().for_each(|v| walk(v, into)),
                _ => {}
            }
        }
        walk(value, &mut self.bounds.private.lock().unwrap());
    }

    /// The tools' definitions, as the model is given them.
    pub fn definitions(&self) -> Vec<Value> {
        shown(&self.bounds)
            .into_iter()
            .map(definition)
            .collect()
    }

    /// The check, as `check`; a refused call is logged on the pod.
    pub fn check(&self, name: &str, input: &Value) -> Result<Box<dyn Checked>, String> {
        // What the call writes into the journal, its links to notes put right first.
        let mut righted = None;
        for (_, field, dir) in WRITTEN.iter().filter(|(tool, _, _)| *tool == name) {
            if let Some(text) = input.get(*field).and_then(Value::as_str) {
                let right = note_links(&self.journal, dir, text, None);
                if right != text {
                    righted.get_or_insert_with(|| input.clone())[*field] = Value::String(right);
                }
            }
        }
        let input = righted.as_ref().unwrap_or(input);
        check(name, input, &self.bounds).inspect_err(|why| eprintln!("Refused the agent's call to {name} in {}: {why}", self.journal.entry.folder))
    }

    /// Runs a call the check let through: what to tell the model, and
    /// whether that is an error.
    pub async fn run(&self, call: Box<dyn Checked>) -> (String, bool) {
        if let Some(call) = call.on_web() {
            return self.run_web(call).await;
        }
        if let Some(act) = call.on_agent() {
            return self.run_act(act).await;
        }
        if call.reads_upload() {
            self.bounds.read_a_file();
        }
        if call.reads_mail() || self.upload_from_mail(call.as_ref()) {
            let (content, error) = self.run_mail(call).await;
            let text = match content {
                Value::String(text) => text,
                _ => "An image, which can't be shown here.".into(),
            };
            return (text, error);
        }
        let journal = self.journal.clone();
        match tokio::task::spawn_blocking(move || call.run(&journal)).await {
            Ok(Ok(text)) => (text, false),
            Ok(Err(e)) => (format!("The journal couldn't be read: {e}"), true),
            Err(e) => (format!("The journal couldn't be read: {e}"), true),
        }
    }

    /// Runs a call as `run` does, as the tool result's content: text or
    /// blocks (an image), and whether it is an error. What any tool but
    /// the web's gave is kept as mine (`Bounds::private`).
    pub async fn run_content(&self, call: Box<dyn Checked>) -> (Value, bool) {
        let mine = call.on_web().is_none() && !call.instructions();
        let (content, error) = self.ran_content(call).await;
        if mine {
            self.private(&content);
        }
        (content, error)
    }

    async fn ran_content(&self, call: Box<dyn Checked>) -> (Value, bool) {
        if let Some(call) = call.on_web() {
            let (text, error) = self.run_web(call).await;
            return (Value::String(text), error);
        }
        let journal = self.journal.clone();
        if let Some(act) = call.on_agent() {
            let (text, error) = self.run_act(act).await;
            return (Value::String(text), error);
        }
        if let Some(link) = call.own_link() {
            let mut own = self.bounds.own_links.lock().unwrap();
            own.push_str(&link);
            own.push('\n');
        }
        // Asked before this call marks the run: a file I added is given as
        // it is read (I chose it, and its words were written before the run),
        // and so is the next; what the journal's tools read after it isn't.
        let closed = self.bounds.closed.load(Ordering::SeqCst);
        let clean = !closed && if call.reads_upload() { self.bounds.round.1.load(Ordering::SeqCst) } else { self.bounds.round.0.load(Ordering::SeqCst) };
        if call.reads_upload() {
            self.bounds.read_a_file();
        }
        if call.reads_mail() || self.upload_from_mail(call.as_ref()) {
            return self.run_mail(call).await;
        }
        let (content, error) = match tokio::task::spawn_blocking(move || call.run_content(&journal)).await {
            Ok(Ok(Ok(content))) => (content, false),
            Ok(Ok(Err(why))) => (Value::String(why), true),
            Ok(Err(e)) => (Value::String(format!("The journal couldn't be read: {e}")), true),
            Err(e) => (Value::String(format!("The journal couldn't be read: {e}")), true),
        };
        // Never an error: it says back what was asked for, the run's own words.
        if clean && !error {
            self.given(&content);
        }
        (content, error)
    }

    /// Whether `call` reads an upload kept from a mail: then the mail it
    /// came from is listed under the answer, as one read.
    fn upload_from_mail(&self, call: &dyn Checked) -> bool {
        let Some(link) = call.upload().and_then(|asked| uploads::find(&self.journal, asked).ok()).and_then(|u| u.from_mail.map(|link| (u.name, link))) else { return false };
        let mut sources = self.bounds.sources.lock().unwrap();
        if !sources.iter().any(|(_, l)| *l == link.1) {
            sources.push((format!("Mail: the attachment {}", link.0), link.1));
        }
        true
    }

    /// Runs a call that reads my mail. The run is held as one that read
    /// mail from before the call, and what the call gives is kept out of
    /// `given`: an address in a mail is never one the run "was given", so
    /// `fetch_page` won't follow it (a confirm, an unsubscribe, a sign-in
    /// or a tracking link is an action on an account of mine).
    async fn run_mail(&self, call: Box<dyn Checked>) -> (Value, bool) {
        self.bounds.read_mail.store(true, Ordering::SeqCst);
        let journal = self.journal.clone();
        let ran = tokio::task::spawn_blocking(move || {
            let said = call.run_content(&journal);
            (said, call.mail_read())
        })
        .await;
        match ran {
            Ok((Ok(Err(why)), _)) => (Value::String(why), true),
            Ok((Ok(Ok(content)), read)) => {
                let mut sources = self.bounds.sources.lock().unwrap();
                for message in read {
                    if !sources.iter().any(|(_, link)| *link == message.1) {
                        sources.push(message);
                    }
                }
                (content, false)
            }
            Ok((Err(e), _)) => (Value::String(format!("My mail couldn't be read: {e}")), true),
            Err(e) => (Value::String(format!("My mail couldn't be read: {e}")), true),
        }
    }

    /// The answer of a run that read outside (the web, my mail, a file I
    /// added), as it lands: without the web addresses the run wasn't given
    /// (docs/epics/gmail.md, Q4; all three since the security review,
    /// 2026-11-28). A link's words stay, its address goes; the pages read
    /// and the Gmail links of the messages read are code's own and stay. So
    /// a page or a mail can't have the agent write a link that carries my
    /// journal out when I press it, a mail can't hand me its link through
    /// the agent, and an address the run made up never becomes, in the
    /// thread's text, one a later run was given.
    pub fn settle_links(&self, answer: String) -> String {
        if !self.bounds.read_outside() {
            return answer;
        }
        let gone = if self.bounds.read_mail() { crate::agent::mail::LEFT_OUT } else { NOT_GIVEN };
        let given = self.bounds.given.lock().unwrap();
        let sources = self.bounds.sources.lock().unwrap();
        let own = self.bounds.own_links.lock().unwrap();
        let (settled, left_out) = crate::agent::mail::hold_back_as(&answer, gone, |address| sources.iter().any(|(_, link)| link == address) || crate::agent::web::seen(address, &given) || crate::agent::web::seen(address, &own));
        if left_out > 0 {
            eprintln!("answer {}: {left_out} web address(es) left out of an answer that read outside", self.item);
        }
        settled
    }

    /// Runs a call that needs the agent's model (`on_agent`).
    async fn run_act(&self, act: AgentCall) -> (String, bool) {
        let Some(agent) = &self.agent else { return ("That can't be done from here".into(), true) };
        match run_call(agent, &self.journal, act).await {
            Ok((text, _undo)) => (text, false),
            Err(why) => (why, true),
        }
    }

    /// The pages the run read on the web, if it ran a research: what its
    /// answer says of itself (`answers.rs`, `requests::researched`).
    pub fn researched(&self) -> bool {
        self.bounds.researched.load(Ordering::Relaxed)
    }

    /// The pages the run read on the web, a research's and `fetch_page`'s:
    /// each its title and address.
    pub fn sources(&self) -> Vec<(String, String)> {
        self.bounds.sources.lock().unwrap().clone()
    }

    /// Keeps `pages` as read, each address once (without its fragment).
    fn read_pages(&self, pages: Vec<(String, String)>) {
        let mut sources = self.bounds.sources.lock().unwrap();
        for page in pages {
            let bare = |url: &str| url.split('#').next().unwrap_or_default().to_owned();
            if !sources.iter().any(|(_, url)| bare(url) == bare(&page.1)) {
                sources.push(page);
            }
        }
    }

    /// Whether the run's answer may hold a picture from the web: one
    /// written in a thread of a day. A note's thread, a section and a job
    /// have none: an image's link is a path from the journal's root, where
    /// only the days are.
    fn pictures(&self) -> bool {
        self.bounds.thread.is_some() && self.bounds.note.is_none()
    }

    /// A page's or a research's result as the run is given it: with how a
    /// picture goes in an answer when it has one (`web::PICTURES`), or, in
    /// a run outside a thread, without its pictures' lines. A note's thread
    /// keeps the lines, for a post I ask for, and isn't told to use them.
    fn with_pictures(&self, text: String) -> String {
        use crate::agent::web;
        if !text.contains(web::PICTURE) {
            text
        } else if self.pictures() {
            format!("{text}\n{}", web::PICTURES)
        } else if self.bounds.thread.is_some() {
            text
        } else {
            web::without_pictures(&text)
        }
    }

    /// The answer as it lands, its picture settled (the developer,
    /// 2026-11-27: one image with an answer when it shows the point, at no
    /// model call). The agent writes a picture as a line with the image's
    /// web address (`web::answer_picture`); here the first such line is
    /// checked and kept: an address of a picture a page of this run gave
    /// (`web::pictures` in `given`, so none it made up and none that isn't
    /// an article's image), downloaded under the pages' guards and held to
    /// `Web::picture`'s size and shape, kept in today's attachments, and
    /// its line made the attachment's. A line that fails, and every one
    /// after the first, is taken out: the answer was written to stand
    /// without it.
    pub async fn settle_pictures(&self, answer: String) -> String {
        use crate::agent::web;
        if !answer.lines().any(|line| web::answer_picture(line).is_some()) {
            return answer;
        }
        let mut out: Vec<String> = Vec::new();
        let mut kept = false;
        for line in answer.lines() {
            let Some((words, address)) = web::answer_picture(line) else {
                out.push(line.to_owned());
                continue;
            };
            let settled = if kept {
                Err("an answer has one picture".to_owned())
            } else if !self.pictures() {
                Err("no pictures here".to_owned())
            } else {
                self.keep_picture(words, address).await
            };
            match settled {
                Ok(line) => {
                    kept = true;
                    out.push(line);
                }
                Err(why) => {
                    eprintln!("answer {}: the picture {address} was left out: {why}", self.item);
                    // Its line goes, and one of the empty lines around it.
                    if out.last().is_some_and(|l| l.trim().is_empty()) {
                        out.pop();
                    }
                }
            }
        }
        out.join("\n").trim().to_owned()
    }

    /// Keeps the picture at `address` in today's attachments: its line for
    /// the answer, or why not.
    async fn keep_picture(&self, words: &str, address: &str) -> Result<String, String> {
        use crate::agent::web;
        let Some(online) = &self.online else { return Err("the run can't go online".into()) };
        if !web::pictures(&self.bounds.given.lock().unwrap()).any(|(_, url)| url == address) {
            return Err("no page of this run gave it as a picture".into());
        }
        let url = url::Url::parse(address).map_err(|_| "not a web address".to_owned())?;
        let (bytes, ext) = online.web.picture(&url).await?;
        let today = self.bounds.today.format("%Y-%m-%d").to_string();
        let path = crate::agent::tools::web::keep_image(&self.journal, &today, &url, ext, bytes).await?;
        let words: String = words.chars().filter(|c| !matches!(c, '[' | ']')).collect();
        Ok(format!("![{}]({path}) <!-- shown -->", words.trim()))
    }

    /// Runs a research: on the web, its pages read by the agent's
    /// conversation model.
    /// What a research found, as the run is told it, and what it is held
    /// to have been given by it (`research::run`).
    async fn research(&self, call: &crate::agent::research::Research) -> Result<(String, String), String> {
        let Some(online) = &self.online else { return Err("You can't go online here".into()) };
        let Some(agent) = self.reader.as_ref().or(self.agent.as_ref()) else { return Err("A research can't be run from here: use web_search and fetch_page".into()) };
        let ready = agent.ready().ok().flatten().ok_or("A research can't be run now: use web_search and fetch_page")?;
        let (found, read, given) = crate::agent::research::run(agent, &ready, online, call, self.pictures(), self.journal.id(), &self.item).await?;
        self.bounds.researched.store(true, Ordering::Relaxed);
        self.read_pages(read);
        let found = self.with_pictures(found);
        // How I want a research done and answered comes with what it found
        // (the skill `research`, mine if I wrote one), so the run doesn't
        // spend a round reading it first.
        let found = match self.bounds.skills.iter().find(|s| s.name == "research") {
            Some(skill) => format!("{found}\n\nHow I want a research done and answered (your research skill):\n<skill>\n{}\n</skill>", skill.body.trim()),
            None => found,
        };
        Ok((found, given))
    }

    /// Reads a page or a PDF. One that a read gives whole is as it always
    /// was. Of a longer one a run is given `PARTS_A_RUN` parts: the first
    /// as it is, and, asked to read on (`from_page`), the parts left to it
    /// in one result, each condensed by a reader (the conversation model,
    /// given that part alone), one after another: so what a read adds to
    /// the conversation, and to what the model is sent in a minute, stays
    /// what one read was, and each part is paid for once, not again at
    /// every later round. Past that the call is refused: the rest is read
    /// in a next answer, when I ask (the developer, 2026-11-27: completing
    /// the request while it is cheap, my word above that). With no reader
    /// to be had (no model picked), one part as it is.
    async fn fetch(&self, url: &url::Url, from_page: Option<usize>) -> Result<String, String> {
        use crate::agent::web::{Given, DIGEST, DIGEST_TOKENS, NO_MORE_PARTS, PARTS_A_RUN, WHOLE_PART};
        let Some(online) = &self.online else { return Err("You can't go online here".into()) };
        let doc = online.doc(url, self.journal.id(), &self.item).await?;
        let from = from_page.unwrap_or(1).max(1);
        if doc.whole() {
            return doc.for_model(from);
        }
        let reader = self.reader.as_ref().or(self.agent.as_ref()).and_then(|agent| Some((agent, agent.ready().ok().flatten()?)));
        // Counted before anything is awaited: a round's calls run together.
        let on = {
            let mut given = self.bounds.parts.lock().unwrap();
            let used = given.entry(url.as_str().split('#').next().unwrap_or_default().to_owned()).or_insert(0);
            let left = PARTS_A_RUN.saturating_sub(*used);
            if left == 0 {
                return Err(NO_MORE_PARTS.into());
            }
            if from == 1 {
                *used += 1;
                None
            } else {
                let on = doc.on_from(from, if reader.is_some() { left } else { 1 })?;
                *used += on.parts.len();
                Some(on)
            }
        };
        let Some(on) = on else { return doc.for_model(1) };
        let mut given = Vec::new();
        for part in &on.parts {
            given.push(match &reader {
                Some((agent, ready)) if part.text.len() > WHOLE_PART => {
                    let asked = format!("This is {} of the page at {}:\n<page>\n{}\n</page>", part.heading, doc.at(), part.text);
                    let read = agent.read_for(ready, "page", DIGEST, asked, DIGEST_TOKENS, self.journal.id(), &self.item);
                    match tokio::time::timeout(PART_TIME, read).await {
                        Ok(Ok(said)) if !said.trim().is_empty() => Given::Condensed(said),
                        Ok(Ok(_)) => Given::Unread("its reader said nothing".into()),
                        Ok(Err(e)) => Given::Unread(e.0),
                        Err(_) => Given::Unread(format!("its reader took more than {} seconds", PART_TIME.as_secs())),
                    }
                }
                _ => Given::Whole,
            });
        }
        Ok(doc.on_for_model(&on, &given))
    }

    /// Fetches a file of data and keeps it among the run's files
    /// (`data::Fetched`): what the run is told of it, and its name.
    async fn fetch_file(&self, url: &url::Url) -> Result<(String, String), String> {
        let Some(online) = &self.online else { return Err("You can't go online here".into()) };
        // Counted before anything is awaited: a round's calls run together.
        if !self.bounds.fetched.take() {
            return Err(format!("{} files are fetched in one answer, and you have them: work with those, and tell me what is still missing.", data::FILES_A_RUN));
        }
        let kept = match online.web.file(url).await {
            Ok(file) => {
                let (scope, url) = (self.clone(), url.clone());
                tokio::task::spawn_blocking(move || data::kept(&scope.bounds.fetched, scope.journal.data_dir(), &url, &file)).await.map_err(|e| e.to_string()).and_then(|kept| kept)
            }
            Err(why) => Err(why),
        };
        if kept.is_err() {
            self.bounds.fetched.give_back();
        }
        kept
    }

    /// Runs a call on the web; what it gives is kept as given, so its
    /// addresses may be read next.
    async fn run_web(&self, call: web::WebCall) -> (String, bool) {
        self.bounds.taint();
        // What the run is told, and what it is held to have been given.
        let ran = match call {
            web::WebCall::Research(research) => self.research(&research).await,
            web::WebCall::Fetch { url, from_page } => {
                let ran = self.fetch(&url, from_page).await.map(|text| self.with_pictures(text));
                if let Ok(text) = &ran {
                    self.read_pages(vec![(crate::agent::web::page_title(text).unwrap_or_default(), url.to_string())]);
                }
                ran.map(|text| (text.clone(), text))
            }
            web::WebCall::File { url } => self.fetch_file(&url).await.map(|(text, name)| {
                // Listed under the answer as a page read is: what was fetched, an address the run wrote too, is in sight.
                self.read_pages(vec![(format!("Data: {name}"), url.to_string())]);
                (text.clone(), text)
            }),
            // The articles kept: read from the journal, and held as the web is (`tools/articles.rs`).
            web::WebCall::Articles => articles::list(&self.journal).map(|text| (text.clone(), text)),
            // A page kept at my asking, said to the agent: fetched by the pod's reader, as "Read here" does.
            web::WebCall::Keep { url, from } => match &self.online {
                None => Err("You can't go online here".into()),
                Some(online) => match crate::agent::articles::keep(&self.journal, &online.web, url.as_str(), from, true).await {
                    Ok(name) => {
                        let (journal, asked) = (self.journal.clone(), url.to_string());
                        tokio::task::spawn_blocking(move || articles::kept(&journal, &name, &asked)).await.map(|text| (text.clone(), text)).map_err(|e| e.to_string())
                    }
                    Err(why) => Err(format!("{}: it wasn't kept. Give me its link to open in the browser.", why.words())),
                },
            },
            web::WebCall::Article { article, part } => {
                let journal = self.journal.clone();
                let ran = tokio::task::spawn_blocking(move || articles::read(&journal, &article, part)).await.map_err(|e| e.to_string()).and_then(|read| read);
                ran.map(|(text, title, url)| {
                    self.read_pages(vec![(title, url)]);
                    (text.clone(), text)
                })
            }
            call => web::run(call, self.online.as_ref(), &self.journal, &self.item).await.map(|text| (text.clone(), text)),
        };
        match ran {
            Ok((text, given)) => {
                self.given(&Value::String(given));
                (text, false)
            }
            Err(why) => (why, true),
        }
    }
}

/// Runs a call with the agent: what to tell the model, and what puts it
/// back. Boxed: a merge or a plan asks the agent, whose tools may come back
/// here.
pub async fn run_call(agent: &Arc<super::Agent>, journal: &Arc<PodJournal>, call: AgentCall) -> Result<(String, Option<undo::Undo>), String> {
    match call {
        AgentCall::Note(act) => Box::pin(notes::act(agent, journal, act)).await,
        AgentCall::Workflow(act) => Box::pin(workflow::act(agent, journal, act)).await.map(|text| (text, None)),
    }
}

/// The skills' instructions: offered while any skill is on.
struct ReadSkill;

#[derive(Debug)]
struct SkillCall {
    skill: &'static Skill,
    /// Its tools, when reading it loaded them (`Scope::lazy`).
    loads: bool,
}

impl Tool for ReadSkill {
    fn name(&self) -> &'static str {
        "read_skill"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads the instructions of one of your skills: how to do it well. Read a skill's instructions before you first use it in a conversation, unless they came with my message."
    }

    fn input(&self) -> Value {
        object(json!({ "name": { "type": "string", "description": "The skill's name, as your list of skills gives it." } }), &["name"])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let name = text(fields(input, &["name"], self.name())?, "name").ok_or("read_skill takes the skill's name")?;
        let skill = bounds.skills.iter().find(|s| s.name == name).ok_or_else(|| format!("You have no skill named {name}"))?;
        // Its tools come with it, where a run is given tools with their skill.
        let loads = bounds.lazy && !bounds.shows(skill);
        bounds.load(&skill.name);
        Ok(Box::new(SkillCall { skill, loads }))
    }
}

impl Checked for SkillCall {
    fn label(&self) -> String {
        format!("read how to {}", self.skill.title.to_lowercase())
    }

    fn instructions(&self) -> bool {
        true
    }

    fn run(&self, _: &PodJournal) -> std::io::Result<String> {
        if self.loads && !self.skill.tools.is_empty() {
            return Ok(format!("{}

(Its tools are yours from your next step: {}.)", self.skill.body, self.skill.tools.join(", ")));
        }
        Ok(self.skill.body.clone())
    }
}

/// An object schema of `properties`, `required` of them, and nothing else.
fn object(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

/// The input's fields, if it is an object of only `allowed` ones.
fn fields<'a>(input: &'a Value, allowed: &[&str], tool: &str) -> Result<&'a Map<String, Value>, String> {
    input
        .as_object()
        .filter(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
        .ok_or_else(|| format!("{tool} takes only {}", allowed.join(", ")))
}

fn text<'a>(fields: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Value::as_str)
}

/// The field `name` as a day up to today, if given. Only a real date,
/// written out: it is all a day's file name is made of.
fn day(fields: &Map<String, Value>, name: &str, today: NaiveDate) -> Result<Option<NaiveDate>, String> {
    let Some(value) = fields.get(name) else { return Ok(None) };
    let date = value.as_str().ok_or_else(|| format!("{name} is a date, as YYYY-MM-DD"))?;
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == date)
        .ok_or_else(|| format!("{date} isn't a date as YYYY-MM-DD"))?;
    if day > today {
        return Err(format!("{date} hasn't come yet"));
    }
    Ok(Some(day))
}

/// A day in words for a label, from `today`: `today`, `yesterday`,
/// `Tue, Oct 4`, or with its year if another.
fn day_words(day: NaiveDate, today: NaiveDate) -> String {
    use chrono::Datelike;
    match (today - day).num_days() {
        0 => "today".into(),
        1 => "yesterday".into(),
        _ if day.year() == today.year() => day.format("%a, %b %-d").to_string(),
        _ => day.format("%a, %b %-d, %Y").to_string(),
    }
}

/// The end of `text`, at most `max` bytes of it, saying so when cut.
fn last_of(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("(the start is left out)\n{}", &text[start..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::skills;

    pub(super) fn bounds(skills: &[&str]) -> Bounds {
        Bounds { today: NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(), skills: skills.iter().map(|s| skills::find(s).unwrap()).collect(), thread: None, given: Mutex::default(), private: Mutex::default(), fetched: Default::default(), own_links: Mutex::default(), sources: Default::default(), researched: AtomicBool::new(false), closed: AtomicBool::new(false), round: (AtomicBool::new(true), AtomicBool::new(true)), tainted: AtomicBool::new(false), read_file: AtomicBool::new(false), read_mail: AtomicBool::new(false), note: None, reads_only: false, suggests_only: false, plan: Mutex::default(), ends: Mutex::default(), writes: Default::default(), author: None, lazy: false, loaded: Mutex::default(), parts: Mutex::default() }
    }

    #[test]
    fn a_lazy_run_is_shown_the_tools_of_the_skills_loaded_and_may_call_any() {
        let every: Vec<&str> = skills::all().iter().map(|s| s.name.as_str()).collect();
        let names = |b: &Bounds| shown(b).iter().map(|t| t.name()).collect::<Vec<_>>();
        // Not lazy: every tool, as before.
        let all = bounds(&every);
        assert!(names(&all).contains(&"list_reminders") && names(&all).len() > 30, "{:?}", names(&all));
        // Lazy: reading, searching and the web, and `read_skill`.
        let lazy = Bounds { lazy: true, ..bounds(&every) };
        let few = names(&lazy);
        assert!(["read_skill", "search_journal", "read_day", "list_days", "web_search", "fetch_page", "research"].iter().all(|t| few.contains(t)), "{few:?}");
        // The articles' three tools come with the web's guide, so they are always shown too: about 450 tokens a
        // reply, 2 to 3% of its first call, taken knowingly (the developer, 2026-12-05) so that "I want to read
        // it" finds `keep_article` there.
        assert!(["list_articles", "read_article", "keep_article"].iter().all(|t| few.contains(t)), "{few:?}");
        assert!(!few.contains(&"list_reminders") && !few.contains(&"create_note") && !few.contains(&"start_workflow") && few.len() <= 10, "{few:?}");
        // The definitions are less than a third of all of them.
        let size = |b: &Bounds| shown(b).into_iter().map(|t| definition(t).to_string().len()).sum::<usize>();
        assert!(size(&lazy) * 3 < size(&all), "{} of {}", size(&lazy), size(&all));
        // Reading a skill brings its tools, and says so.
        let read = check("read_skill", &json!({ "name": "reminders" }), &lazy).unwrap();
        assert!(names(&lazy).contains(&"list_reminders") && std::mem::take(&mut lazy.loaded.lock().unwrap().more));
        let said = format!("{read:?}");
        assert!(said.contains("loads: true"), "{said}");
        // One always there says nothing of tools, and changes nothing shown.
        let web = format!("{:?}", check("read_skill", &json!({ "name": "web" }), &lazy).unwrap());
        assert!(web.contains("loads: false") && !lazy.loaded.lock().unwrap().more, "{web}");
        // A tool of a skill not loaded is let through, and loads its skill.
        assert!(!names(&lazy).contains(&"read_calendar"));
        check("read_calendar", &json!({ "from": "2026-11-05", "to": "2026-11-05" }), &lazy).unwrap();
        assert!(names(&lazy).contains(&"read_calendar") && lazy.loaded.lock().unwrap().names == ["reminders", "web", "calendar"]);
        // One switched off stays refused.
        let no_web = Bounds { lazy: true, ..bounds(&["reminders"]) };
        assert!(check("web_search", &json!({ "query": "x" }), &no_web).unwrap_err().contains("turned off"));
    }

    #[test]
    fn no_tool_is_strict() {
        for tool in ALL {
            assert!(definition(tool).get("strict").is_none(), "{}", tool.name());
        }
    }

    #[test]
    fn only_the_tools_of_skills_on() {
        let all = bounds(&["earlier-days", "search-notes"]);
        let names = |b: &Bounds| offered(b).iter().map(|t| t.name()).collect::<Vec<_>>();
        assert_eq!(names(&all), ["read_skill", "read_day", "list_days", "search_journal"]);
        let days = bounds(&["earlier-days"]);
        assert_eq!(names(&days), ["read_skill", "read_day", "list_days"]);
        assert!(names(&bounds(&[])).is_empty());
        // Editing needs a thread: not offered to an agent's section.
        let mut edit = bounds(&["edit-text"]);
        assert_eq!(names(&edit), ["read_skill"]);
        assert!(check("propose_edit", &json!({ "old": "a", "new": "b" }), &edit).unwrap_err().contains("only in a thread"));
        let day = todayd_core::daylog::DayLog::parse("<!-- entry 09:00 -->\na\n");
        edit.thread = Some(Arc::new(ThreadScope::new(&day.entries[0])));
        assert_eq!(names(&edit), ["read_skill", "propose_edit"]);

        let search = json!({ "words": "dentist" });
        assert!(check("search_journal", &search, &all).is_ok());
        assert!(check("search_journal", &search, &days).unwrap_err().contains("turned off"));
        assert!(check("read_skill", &json!({ "name": "search-notes" }), &days).unwrap_err().contains("no skill named"));
        assert_eq!(check("read_skill", &json!({ "name": "earlier-days" }), &days).unwrap().label(), "read how to earlier days");
        for (name, input) in [("bash", json!({ "command": "cat /etc/passwd" })), ("read_file", json!({ "path": "../agent/secrets.json" })), ("run_code", json!({}))] {
            assert!(check(name, &input, &all).unwrap_err().starts_with("There is no tool named"), "{name}");
        }
    }

    #[test]
    fn every_note_tool_that_writes_keeps_its_undo() {
        // The tool contract (epics/done/agent-workflows.md): a workflow plans only
        // tools it can put back.
        let notes = skills::find("notes").unwrap();
        for name in &notes.tools {
            let tool = find(name).unwrap_or_else(|| panic!("{name} isn't a tool"));
            assert!(tool.lands() == Lands::Read || tool.undoable(), "{name} writes but keeps no undo");
            // WF-3: the skill says what each of its tools does.
            assert!(notes.body.contains(&format!("`{name}`")), "the notes skill doesn't name {name}");
        }
        // And every note tool is the skill's.
        for tool in ALL.iter().filter(|t| t.name().contains("note") || t.name() == "move_content") {
            assert!(notes.tools.iter().any(|t| t == tool.name()), "{} isn't in the notes skill", tool.name());
        }
        assert_eq!(find("edit_note").unwrap().lands(), Lands::WaitsForMe);
        assert_eq!(find("set_note").unwrap().lands(), Lands::AtOnce);
    }

    #[test]
    fn an_event_is_drafted_in_a_talk_with_me_not_by_a_job_or_a_plan() {
        // It writes nothing, so it reads as a tool that only reads; but its link is for me to press as I
        // read the answer (the developer, 2026-12-09: "It is not needed for a job run").
        let names = |b: &Bounds| offered(b).iter().map(|t| t.name()).collect::<Vec<_>>();
        let talk = bounds(&["calendar"]);
        assert!(names(&talk).contains(&"draft_event") && names(&talk).contains(&"read_calendar"));
        let mut job = bounds(&["calendar"]);
        job.suggests_only = true;
        assert!(!names(&job).contains(&"draft_event") && names(&job).contains(&"read_calendar"));
        assert!(check("draft_event", &json!({ "title": "Dinner", "date": "2026-11-06" }), &job).unwrap_err().contains("isn't for a job"));
        let mut planning = bounds(&["calendar", "workflows"]);
        planning.reads_only = true;
        assert!(!names(&planning).contains(&"draft_event") && names(&planning).contains(&"read_calendar"));
    }

    #[test]
    fn a_plan_handed_in_says_what_each_step_does() {
        let mut planning = bounds(&["notes", "workflows"]);
        planning.reads_only = true;
        let step = |says: &str| json!({ "tool": "set_note", "input": { "note": "Kotor" }, "says": says });
        let refused = check("submit_plan", &json!({ "title": "x", "steps": [step("Retitle Kotor"), step(" ")] }), &planning).unwrap_err();
        assert!(refused.contains("step 2 has none"), "{refused}");
        assert!(check("submit_plan", &json!({ "title": "x", "steps": [step("Retitle Kotor")] }), &planning).is_ok());
        assert!(planning.plan.lock().unwrap().is_some());
    }

    #[test]
    fn days_in_words() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        let words = |y, m, d| day_words(NaiveDate::from_ymd_opt(y, m, d).unwrap(), today);
        assert_eq!([words(2026, 11, 5), words(2026, 11, 4), words(2026, 10, 4), words(2025, 10, 4)], ["today", "yesterday", "Sun, Oct 4", "Sat, Oct 4, 2025"]);
    }
}
