//! The workflows skill's tools (epics/done/agent-workflows.md, WF-4 to WF-6): the
//! day's or a note's role hands a task of several steps to the workflow
//! role. `start_workflow` has it planned and the plan posted in the thread
//! for me to start; `steer_workflow` does what I say of it in the thread, as
//! the plan's buttons do: start, pause, resume, end here (keep), undo all (cancel), look now,
//! or do the rest (my approval for every step left). Both are
//! run with the agent (`AgentCall::Workflow`), and neither changes my
//! journal beyond the plan's post: the steps run once I start them
//! (`agent::workflows`).
//!
//! Only a run answering my request may start one, and not once it has read
//! the web (`Bounds::tainted`): a page or a log can't start a workflow.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use todayd_core::{daylog, notes};

use super::{AgentCall, Bounds, Checked, Lands, ThreadScope, Tool, fields, object, text};
use crate::{agent::Agent, server::PodJournal};

pub struct StartWorkflow;
/// Has a program's calls checked and posted as a plan (docs/epics/done/uploads.md, UP-5).
pub struct RunCalls;
/// The planner's own: hands in the plan (`agent::workflows::plan`).
pub struct SubmitPlan;

impl Tool for SubmitPlan {
    fn name(&self) -> &'static str {
        "submit_plan"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Hands in the plan: its title and steps, or `refuse` instead. Call it once, when the plan is ready."
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "The task in a few words." },
                "steps": { "type": "array", "items": { "type": "object", "properties": {
                    "tool": { "type": "string", "description": "A tool from <tools>." },
                    "input": { "type": "object", "description": "Its input, as the tool takes it." },
                    "after": { "type": "array", "items": { "type": "integer" }, "description": "The steps it comes after, from 1." },
                    "says": { "type": "string", "description": "The step in a few plain words, for my checklist." },
                }, "required": ["tool", "input", "says"] } },
                "refuse": { "type": "string", "description": "Instead of steps: why it can't be planned, or what to ask me first." },
            },
            "additionalProperties": false,
        })
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        if !bounds.reads_only {
            return Err("submit_plan is for planning only".into());
        }
        let fields = fields(input, &["title", "steps", "refuse"], self.name())?;
        if fields.get("refuse").is_none() && !fields.get("steps").is_some_and(Value::is_array) {
            return Err("submit_plan takes the steps, or refuse".into());
        }
        // Each step says what it does: my checklist shows it (a plan without
        // them showed "✓ 1. " lines, 2026-11-09).
        let unsaid: Vec<String> = fields.get("steps").and_then(Value::as_array).into_iter().flatten().enumerate().filter(|(_, s)| s.get("says").and_then(Value::as_str).is_none_or(|w| w.trim().is_empty())).map(|(i, _)| (i + 1).to_string()).collect();
        if !unsaid.is_empty() {
            return Err(format!("Each step's `says` is the step in a few plain words for my checklist: step {} has none. Hand in the plan again with them.", unsaid.join(", ")));
        }
        *bounds.plan.lock().unwrap() = Some(input.clone());
        // Handed in: the planning ends here (`plan` reads it from the bounds).
        *bounds.ends.lock().unwrap() = Some(String::new());
        Ok(Box::new(Submitted))
    }
}

#[derive(Debug)]
struct Submitted;

impl Checked for Submitted {
    fn label(&self) -> String {
        "planned the steps".into()
    }

    fn run(&self, _: &PodJournal) -> std::io::Result<String> {
        Ok("Received. Answer only: Planned.".into())
    }
}
pub struct SteerWorkflow;
/// Undoes the thread's last finished plan, at my word (`agent::workflows::undo_finished`).
pub struct UndoWorkflow;
/// The workflows not finished, wherever they were asked for, and the link
/// to the view that manages them (WF-8).
pub struct ListWorkflows;

impl Tool for ListWorkflows {
    fn name(&self) -> &'static str {
        "list_workflows"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Lists my workflows not finished, in any thread: each one's title, state, where it was asked for, what it waits on, and what Undo all would put back; and the link to Workflows, the view where I manage them. Call it when one elsewhere is in the way, or I ask about my plans."
    }

    fn input(&self) -> Value {
        object(json!({}), &[])
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        fields(input, &[], self.name())?;
        Ok(Box::new(Listed(asked(bounds, self.name()).ok().map(|(a, _)| a))))
    }
}

/// The thread asked in, if any: noted as one about my workflows.
#[derive(Debug)]
struct Listed(Option<Asked>);

impl Checked for Listed {
    fn label(&self) -> String {
        "looking at the workflows".into()
    }

    fn run(&self, journal: &PodJournal) -> std::io::Result<String> {
        if let Some(asked) = &self.0 {
            crate::agent::workflows::note_thread(journal, &asked.key, &asked.entry)?;
        }
        let all = crate::agent::workflows::summaries(journal);
        let link = crate::agent::workflows::MANAGE;
        if all.active.is_empty() {
            return Ok(format!("No workflow is open. {} finished in the last 30 days. The view: {link}", all.done.len()));
        }
        let mut out = String::new();
        for w in &all.active {
            let from = w.from.as_ref().map_or_else(|| "its thread is gone".to_owned(), |f| format!("asked in [{}]({})", f.label, f.target));
            out.push_str(&format!("- \"{}\": {}{}, {from}.", w.title, w.status, if w.orphaned { ", orphaned" } else { "" }));
            let done = w.steps.iter().filter(|s| s.state == "done").count();
            out.push_str(&format!(" {done} of {} steps done.", w.steps.len()));
            // Said, or the model takes an old plan for one in the way (the
            // developer's 15:16 try, 2026-11-09).
            out.push_str(match w.status.as_str() {
                "planned" => " Not started: it blocks nothing.",
                _ => " Started: while it isn't finished, no other plan that changes the same notes can be planned or started; plans on other notes can.",
            });
            for wait in w.steps.iter().flat_map(|s| &s.waits) {
                out.push_str(&match wait.left {
                    0 => format!(" Nothing of it waits on [{}]({}) now.", wait.title, wait.target),
                    1 => format!(" Waits for 1 change on [{}]({}).", wait.title, wait.target),
                    n => format!(" Waits for {n} changes on [{}]({}).", wait.title, wait.target),
                });
            }
            if !w.note.is_empty() {
                out.push_str(&format!(" {}", w.note));
            }
            if !w.undoes.is_empty() {
                out.push_str(&format!(" Undo all would: {}.", w.undoes.join("; ")));
            }
            out.push('\n');
        }
        out.push_str(&format!("Give me the link to manage them: {link}"));
        Ok(out)
    }
}

/// Where a workflow is asked for: the file of its thread (a day's date, or
/// a note's threads key) and its entry's creation time, as its marker has it.
#[derive(Debug, Clone)]
pub struct Asked {
    pub key: String,
    pub entry: String,
    /// The entry's own text: two entries started in the same minute share
    /// `entry` (the developer's 16:18 try, 2026-11-09: a plan posted in the
    /// other one).
    pub text: String,
}

#[derive(Debug)]
pub enum WorkflowAct {
    Start { asked: Asked, words: String, thread: Arc<ThreadScope> },
    Steer { asked: Asked, word: &'static str, thread: Arc<ThreadScope> },
    Calls { asked: Asked, file: String, title: String, thread: Arc<ThreadScope> },
    Undo { asked: Asked, confirm: bool, thread: Arc<ThreadScope> },
}

/// The thread asked in, as a workflow knows it.
fn asked(bounds: &Bounds, tool: &str) -> Result<(Asked, Arc<ThreadScope>), String> {
    let thread = bounds.thread.clone().ok_or_else(|| format!("{tool} works only in a thread I asked in"))?;
    let (created, _, _) = daylog::marker_fields(&thread.block).ok_or("The thread asked in has no marker I can read")?;
    let key = match &bounds.note {
        Some(name) => notes::threads_key(name),
        None => bounds.today.format("%Y-%m-%d").to_string(),
    };
    Ok((Asked { key, entry: created.to_owned(), text: thread.first_post().trim().to_owned() }, thread))
}

impl Tool for StartWorkflow {
    fn name(&self) -> &'static str {
        "start_workflow"
    }

    fn lands(&self) -> Lands {
        // It changes nothing of mine: the plan waits for my Start.
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Hands a larger task in my journal (changes to more than one note, or more than three changes to one) to your workflow role: it plans the steps with your tools and posts the plan in this thread, for me to start. Nothing changes before I start it. `task` is what I asked, in my words, with what we agreed in the thread. Called again in a thread whose plan waits, the new plan takes its place."
    }

    fn input(&self) -> Value {
        object(json!({ "task": { "type": "string", "description": "The task as I asked it, with what we agreed." } }), &["task"])
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        if bounds.read_strangers() {
            return Err("A run that read the web or my mail can't start a workflow: ask me again in a new message".into());
        }
        let fields = fields(input, &["task"], self.name())?;
        let words = text(fields, "task").map(str::trim).filter(|t| !t.is_empty()).ok_or("start_workflow takes the task, in my words")?.to_owned();
        let (asked, thread) = asked(bounds, self.name())?;
        Ok(Box::new(Call { act: Mutex::new(Some(WorkflowAct::Start { asked, words, thread })), label: "planning the steps".into() }))
    }
}

impl Tool for RunCalls {
    fn name(&self) -> &'static str {
        "run_calls"
    }

    fn lands(&self) -> Lands {
        // It changes nothing of mine: the plan waits for my Start.
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Takes the tool calls your program left for a file I added (output/calls.jsonl of the last run_python with that `file`: one JSON object a line, {\"tool\": \"create_note\", \"input\": {…}}), checks each as its tool would, and posts them in this thread as a plan for me to start: what my journal will hold after, a few of the notes whole, the calls left out and why, and a warning when it is a lot at once. Nothing changes before I start it; then the calls run in order, each undone by Undo all. Only calls that add may be in it: create_note, create_index, file_in_index. `title` names the plan."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "file": { "type": "string", "description": "The file I added, by the id in its link (upload:7f3a9c21) or its name." },
                "title": { "type": "string", "description": "The plan's name, a few words: Google Keep notes." },
            }),
            &["file", "title"],
        )
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["file", "title"], self.name())?;
        let file = text(fields, "file").map(str::trim).filter(|t| !t.is_empty()).ok_or("run_calls takes the file")?.to_owned();
        let title = notes::one_line(text(fields, "title").unwrap_or_default());
        if title.is_empty() {
            return Err("run_calls takes the plan's title".into());
        }
        let (asked, thread) = asked(bounds, self.name())?;
        Ok(Box::new(Call { act: Mutex::new(Some(WorkflowAct::Calls { asked, file, title, thread })), label: "checking the program's calls".into() }))
    }
}

impl Tool for UndoWorkflow {
    fn name(&self) -> &'static str {
        "undo_workflow"
    }

    fn lands(&self) -> Lands {
        // Nothing of mine changes at the first call; the second is my own word, in the thread.
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "The way back from a plan that has finished in this thread (kept, or done) when I ask for it undone: \"undo that import\". Never offered by you first, and only for this thread's last finished plan, while its record is kept (30 days). Two calls, in two answers: with `confirm` false it changes nothing and tells you what the undo would do (what is deleted, what is put back, what stays because I changed it since), which you tell me, asking whether to go ahead; with `confirm` true, only after I answered yes in a new message, it puts back every step, last first. A plan not finished is undone with steer_workflow (cancel)."
    }

    fn input(&self) -> Value {
        object(json!({ "confirm": { "type": "boolean", "description": "false to learn what the undo would do; true to do it, once I said yes after hearing that." } }), &["confirm"])
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        if bounds.read_strangers() {
            return Err("A run that read the web or my mail can't undo a plan: ask me again in a new message".into());
        }
        let fields = fields(input, &["confirm"], self.name())?;
        let confirm = fields.get("confirm").and_then(Value::as_bool).ok_or("undo_workflow takes confirm: false first, true once I said yes")?;
        let (asked, thread) = asked(bounds, self.name())?;
        Ok(Box::new(Call { act: Mutex::new(Some(WorkflowAct::Undo { asked, confirm, thread })), label: if confirm { "undoing the plan".into() } else { "looking at what an undo would do".into() } }))
    }
}

/// What `steer_workflow` does, and the word it puts on the plan's post.
const STEER: [(&str, &str); 7] = [
    ("start", crate::agent::workflows::START),
    ("pause", crate::agent::workflows::PAUSE),
    ("resume", crate::agent::workflows::RESUME),
    ("keep", crate::agent::workflows::KEEP),
    ("cancel", crate::agent::workflows::CANCEL),
    ("check", crate::agent::workflows::CHECK),
    ("do_the_rest", crate::agent::workflows::ALL),
];

impl Tool for SteerWorkflow {
    fn name(&self) -> &'static str {
        "steer_workflow"
    }

    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Does what I say of the workflow in this thread, as its buttons do. `do`: start (\"go ahead\": the plan as it was posted), pause (any word that stops it, \"stop here\", \"wait\": nothing more runs until I choose), resume, keep (the End here button: end it, keeping what's done), cancel (the Undo all button, or Cancel on a plan not started: undo what it did), check (I've done my part: look now), do_the_rest (\"complete all\", \"approve everything\": my approval for every step left, those that would wait for me too). When my words could mean more than one, ask me which instead."
    }

    fn input(&self) -> Value {
        object(json!({ "do": { "type": "string", "enum": STEER.map(|(d, _)| d) } }), &["do"])
    }

    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        if bounds.read_strangers() {
            return Err("A run that read the web or my mail can't start a workflow: ask me again in a new message".into());
        }
        let fields = fields(input, &["do"], self.name())?;
        let doing = text(fields, "do").unwrap_or_default();
        let word = STEER.iter().find(|(d, _)| *d == doing).map(|(_, w)| *w).ok_or_else(|| format!("do is one of {}", STEER.map(|(d, _)| d).join(", ")))?;
        let (asked, thread) = asked(bounds, self.name())?;
        Ok(Box::new(Call { act: Mutex::new(Some(WorkflowAct::Steer { asked, word, thread })), label: format!("{doing} the workflow").replace('_', " ") }))
    }
}

#[derive(Debug)]
struct Call {
    act: Mutex<Option<WorkflowAct>>,
    label: String,
}

impl Checked for Call {
    fn label(&self) -> String {
        self.label.clone()
    }

    fn run(&self, _: &PodJournal) -> std::io::Result<String> {
        Ok("That needs your workflow role: it can't be done from here.".into())
    }

    fn on_agent(&self) -> Option<AgentCall> {
        self.act.lock().unwrap().take().map(AgentCall::Workflow)
    }
}

/// Runs a workflow tool's call: what to tell the model.
pub async fn act(agent: &Arc<Agent>, journal: &Arc<PodJournal>, act: WorkflowAct) -> Result<String, String> {
    match act {
        WorkflowAct::Start { asked, words, thread } => {
            let (said, planned) = crate::agent::workflows::plan(agent, journal, &asked, &words).await?;
            thread.mark_acted();
            // A plan made: its post says it all, so the run ends with no reply
            // of its own. One not made (refused, blocked, a plan in the way)
            // is the model's to tell.
            if planned {
                thread.end_run(crate::agent::answers::NO_REPLY);
            }
            Ok(said)
        }
        WorkflowAct::Calls { asked, file, title, thread } => {
            let (j, a) = (journal.clone(), asked.clone());
            let agent = agent.clone();
            let said = tokio::task::spawn_blocking(move || crate::agent::workflows::plan_calls(&agent, &j, &a, &file, &title)).await.map_err(|e| e.to_string())??;
            thread.mark_acted();
            Ok(said)
        }
        WorkflowAct::Undo { asked, confirm, thread } => {
            let ready = agent.ready().map_err(|e| e.to_string())?.ok_or("The agent has no key yet")?.in_journal(journal.journal.root()).connected(&journal);
            let (j, a) = (journal.clone(), asked.clone());
            let _ = crate::agent::workflows::note_thread(journal, &asked.key, &asked.entry);
            let said = tokio::task::spawn_blocking(move || crate::agent::workflows::undo_finished(&j, &a, &ready, confirm)).await.map_err(|e| e.to_string())??;
            thread.mark_acted();
            Ok(said)
        }
        WorkflowAct::Steer { asked, word, thread } => {
            let (j, a) = (journal.clone(), asked.clone());
            let _ = crate::agent::workflows::note_thread(journal, &asked.key, &asked.entry);
            let said = tokio::task::spawn_blocking(move || crate::agent::workflows::steer(&j, &a, word)).await.map_err(|e| e.to_string())??;
            thread.mark_acted();
            Ok(said)
        }
    }
}
