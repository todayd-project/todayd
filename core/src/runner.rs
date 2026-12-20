//! Runs tools and puts their output into day files (docs/areas/templates.md,
//! "Incremental filling" and "Runner").
//!
//! Each run is two tasks: the tool's `fill`, pushing text into a channel,
//! and a supervisor that collects it, enforces the limits, sends progress
//! events to the UI about every 50 ms, and settles the result:
//! - while `start_day` is still building today's file, the result goes into
//!   that file;
//! - if the run's day is open in the editor, only the event is sent and the
//!   editor applies it (autosave writes it);
//! - otherwise the runner writes it into the file itself, re-reading first.
//!
//! The open day is set under the same lock the runner writes under, so the
//! editor never reads a day in the middle of a runner write. On the pod,
//! which has no editor, the runner also takes the store's lock for each
//! write (`with_write_lock`), so a device's upload never lands between its
//! read and its write.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::Local;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{
        Notify,
        mpsc::{self, UnboundedReceiver},
    },
    task::{AbortHandle, JoinHandle},
    time::{Instant, sleep_until, timeout_at},
};

use crate::daylog::{self, DayLog, RunEnd, Section, SectionFields};
use crate::journal::{Error, Journal, LineEnding, FileText, Result};
use crate::tools::{Context, Fill, FillError, FillInput, Previous, Sink, config, inputs};
use crate::template::{self, Template};
use crate::settings;

/// Sent to the UI as the `section-run` event. `body` is the whole output so
/// far, so an editor that missed events catches up from the next one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunEvent {
    pub date: String,
    pub section_id: String,
    /// Grows with each run; the editor ignores events of runs older than the
    /// newest it has seen for a section.
    pub run_id: u64,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum EventKind {
    Progress { body: String },
    /// The final body, with `\n` line endings and one final line break.
    Done { body: String },
    Error { message: String },
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// A run that pushes nothing for this long is stopped.
    pub idle: Duration,
    /// A run is stopped after this long in any case.
    pub total: Duration,
    pub max_bytes: usize,
    pub max_lines: usize,
    /// How long `start_day` waits for tools before writing today's file.
    pub first_write: Duration,
    /// Progress events are sent at most this often per run.
    pub batch: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30),
            total: Duration::from_secs(5 * 60),
            max_bytes: 16 * 1024,
            max_lines: 200,
            first_write: Duration::from_millis(500),
            batch: Duration::from_millis(50),
        }
    }
}

pub type Emit = Arc<dyn Fn(RunEvent) + Send + Sync>;
/// Looks up what a section names, in the journal at the path given:
/// `tools::find_in`, fakes in tests, or on the pod the agent for a skill
/// and the built-in tools.
pub type Find = Arc<dyn Fn(&Path, &str) -> Option<Arc<dyn Fill>> + Send + Sync>;

/// A day and a section id.
type Key = (String, String);

#[derive(Clone)]
pub struct Runner {
    shared: Arc<Shared>,
}

struct Shared {
    emit: Emit,
    find: Find,
    limits: Limits,
    /// Lent to each run, scoped to its tool's secrets.
    ctx: Context,
    /// Taken around each write of a day file, if set (`with_write_lock`).
    writes: Option<Arc<Mutex<()>>>,
    state: Mutex<State>,
    /// Woken when a day leaves `State::starting`.
    started: Notify,
}

#[derive(Default)]
struct State {
    /// The day open in the editor, which applies its own runs' results.
    open: Option<String>,
    last_run_id: u64,
    runs: HashMap<Key, Run>,
    /// Days `start_day` is creating; runs ending meanwhile leave their result
    /// in `early` for it.
    starting: HashSet<String>,
    early: HashMap<Key, std::result::Result<String, FillError>>,
}

struct Run {
    run_id: u64,
    /// The output so far.
    body: String,
    journal: Journal,
    /// The tool task and the supervisor, to stop a replaced run.
    tasks: Vec<AbortHandle>,
}

impl Run {
    fn stop(&self) {
        self.tasks.iter().for_each(AbortHandle::abort);
    }
}

impl Runner {
    pub fn new(emit: Emit, find: Find, limits: Limits, ctx: Context) -> Self {
        Self {
            shared: Arc::new(Shared {
                emit,
                find,
                limits,
                ctx,
                writes: None,
                state: Mutex::default(),
                started: Notify::new(),
            }),
        }
    }

    /// This runner, taking `lock` around each write of a day file: the
    /// pod's store's, so its writes and the devices' uploads take turns.
    /// Call it before the runner is cloned.
    pub fn with_write_lock(mut self, lock: Arc<Mutex<()>>) -> Self {
        Arc::get_mut(&mut self.shared).expect("not shared yet").writes = Some(lock);
        self
    }

    /// Run ids start after `first`: the pod's start time, so ids keep
    /// growing across its restarts and a device never takes a new run for
    /// an old one.
    pub fn with_first_run_id(self, first: u64) -> Self {
        self.state().last_run_id = first;
        self
    }

    /// A new run id, for a run another runner started (the pod's, whose
    /// events the device passes on as its own).
    pub fn next_run_id(&self) -> u64 {
        let mut state = self.state();
        state.last_run_id += 1;
        state.last_run_id
    }

    /// Holds the write lock, if there is one.
    fn write_guard(&self) -> Option<MutexGuard<'_, ()>> {
        self.shared.writes.as_ref().map(|lock| lock.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock leaves plain data; keep going.
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The day the editor shows (`None`: none, or no journal).
    pub fn set_open_day(&self, date: Option<String>) {
        self.state().open = date;
    }

    /// Stops every run without writing anything: another journal was opened.
    pub fn stop_all(&self) {
        let mut state = self.state();
        state.runs.drain().for_each(|(_, run)| run.stop());
        state.early.clear();
    }

    /// Creates today's file from the active template and starts its tools
    /// (call it for today only). Writes after at most `first_write`: finished
    /// sections with their text and `filled`, running ones `pending` with
    /// their text so far. Returns the day as it is on disk: unchanged if it
    /// already has a file (also when one appeared meanwhile, in which case
    /// the runs are dropped), still empty if there is no usable template.
    pub async fn start_day(&self, journal: &Journal, date: &str) -> Result<FileText> {
        let note = journal.read_day(date)?;
        if note.mtime.is_some() {
            return Ok(note);
        }
        // A broken template is a warning in settings; the day starts plain.
        let Some(template) = colored_template(journal, &[]) else {
            return Ok(note);
        };
        let empty = DayLog {
            preamble: String::new(),
            sections: Vec::new(),
            entries: Vec::new(),
        };
        match self.add_template(journal, date, &template, empty, "\n", None).await {
            Err(e) if e.kind == "conflict" => journal.read_day(date),
            result => result,
        }
    }

    /// Adds the active template's sections to today when its file has none
    /// ("Add today's sections"; call it for today only): after the free
    /// preamble, before the first entry, with tools run as for a new day.
    /// A day that has sections is returned as it is. Refused (`conflict`) if
    /// the file changes meanwhile; the runs are then dropped.
    pub async fn add_sections(&self, journal: &Journal, date: &str) -> Result<FileText> {
        let note = journal.read_day(date)?;
        if note.mtime.is_none() {
            return self.start_day(journal, date).await;
        }
        let mut log = DayLog::parse(&note.content);
        if !log.sections.is_empty() {
            return Ok(note);
        }
        let eol = match note.line_ending {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
            LineEnding::Mixed => return Err(Error::new("invalid", "The file mixes line-ending styles")),
        };
        let template = colored_template(journal, &[])
            .ok_or_else(|| Error::new("invalid", "The journal has no usable template; see Settings"))?;
        // The first marker needs a line of its own.
        if !log.preamble.is_empty() && !log.preamble.ends_with('\n') {
            log.preamble.push_str(eol);
        }
        self.add_template(journal, date, &template, log, eol, note.mtime).await
    }

    /// Whether today's sections differ from the active template's in
    /// layout: their ids and order, or a section's tool, colour or
    /// heading. Their content isn't compared. False when today has no
    /// sections or there is no usable template.
    pub fn differs_from_template(&self, journal: &Journal, date: &str) -> Result<bool> {
        let log = DayLog::parse(&journal.read_day(date)?.content);
        let Some(template) = active_template(journal) else {
            return Ok(false);
        };
        if log.sections.is_empty() {
            return Ok(false);
        }
        let layout = |fields: &SectionFields, heading: &str| {
            (fields.id.clone(), fields.runs.clone(), fields.inputs.clone(), fields.color.clone(), heading.trim_end().to_owned())
        };
        let today: Vec<_> = log
            .sections
            .iter()
            .map(|s| layout(&s.fields, daylog::split_heading(&s.body).0))
            .collect();
        let wanted: Vec<_> = template
            .sections
            .iter()
            .map(|s| layout(&s.fields, &s.heading))
            .collect();
        Ok(today != wanted)
    }

    /// Gives today, which has sections, the active template's layout after
    /// the template was edited ("Apply to today"; call it for today only).
    /// A section still in the template with the same tool keeps its
    /// content, stamps and hidden state, and takes the template's heading,
    /// colour and place; so does one that became a plain section. A new
    /// section, or one whose tool or inputs changed, is filled as on a new
    /// day.
    /// Sections no longer in the template are removed with their content.
    /// The free preamble and the entries stay as they are. Refused
    /// (`conflict`) if the file changes meanwhile.
    pub async fn apply_template(&self, journal: &Journal, date: &str) -> Result<FileText> {
        let note = journal.read_day(date)?;
        let mut log = DayLog::parse(&note.content);
        if log.sections.is_empty() {
            return self.add_sections(journal, date).await;
        }
        let eol = match note.line_ending {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
            LineEnding::Mixed => return Err(Error::new("invalid", "The file mixes line-ending styles")),
        };
        let today: Vec<_> = log.sections.iter().map(|s| (s.fields.id.clone(), s.fields.color.clone())).collect();
        let template = colored_template(journal, &today)
            .ok_or_else(|| Error::new("invalid", "The journal has no usable template; see Settings"))?;
        // The sections to keep go to `add_template` in `log.sections`.
        let mut keep = Vec::new();
        for section in std::mem::take(&mut log.sections) {
            let Some(wanted) = template.sections.iter().find(|t| t.fields.id == section.fields.id) else {
                continue; // removed from the template
            };
            if wanted.fields.runs.is_some() && (wanted.fields.runs != section.fields.runs || wanted.fields.inputs != section.fields.inputs) {
                continue; // filled again by its new tool, or with its new inputs
            }
            // A run still going for a section that keeps its tool carries on.
            let plain = wanted.fields.runs.is_none();
            let fields = SectionFields {
                runs: wanted.fields.runs.clone(),
                inputs: wanted.fields.inputs.clone(),
                color: wanted.fields.color.clone(),
                filled: if plain { None } else { section.fields.filled.clone() },
                edited: if plain { None } else { section.fields.edited.clone() },
                pending: !plain && section.fields.pending,
                ..section.fields.clone()
            };
            let body = format!("{}{}", wanted.heading.replace('\n', eol), section.content());
            keep.push(Section {
                marker: format!("{}{eol}", daylog::section_marker_line(&fields)),
                fields,
                body,
            });
        }
        log.sections = keep;
        self.add_template(journal, date, &template, log, eol, note.mtime).await
    }

    /// Starts the template's tools, waits up to `first_write`, puts the
    /// sections into `log` and writes it, expecting the file at mtime `seen`.
    /// Sections already in `log` are kept as they are (`apply_template`): put
    /// in the template's order, their tools not run. If the write fails, the runs are dropped. A call
    /// while the day is already being made (the UI asked twice) waits for
    /// that one and returns the day as it then is.
    async fn add_template(
        &self,
        journal: &Journal,
        date: &str,
        template: &Template,
        mut log: DayLog,
        eol: &str,
        seen: Option<u64>,
    ) -> Result<FileText> {
        if !self.state().starting.insert(date.to_owned()) {
            loop {
                // Created before the check, so a wakeup in between isn't missed.
                let started = self.shared.started.notified();
                if !self.state().starting.contains(date) {
                    return journal.read_day(date);
                }
                started.await;
            }
        }

        let mut keep: HashMap<String, Section> =
            std::mem::take(&mut log.sections).into_iter().map(|s| (s.fields.id.clone(), s)).collect();
        let mut supervisors = Vec::new();
        let mut unknown = Vec::new();
        for section in &template.sections {
            let Some(name) = &section.fields.runs else { continue };
            if keep.contains_key(&section.fields.id) {
                continue;
            }
            match (self.shared.find)(journal.root(), name) {
                Some(tool) => {
                    let input = fill_input(journal, date, &section.fields.id, &*tool, &section.body, &section.fields.inputs);
                    supervisors.push(self.spawn_run(journal, date, &section.fields.id, tool, input).1);
                }
                None => unknown.push((section.fields.id.clone(), format!("No tool or skill is named '{name}'"))),
            }
        }
        let deadline = Instant::now() + self.shared.limits.first_write;
        for supervisor in &mut supervisors {
            if timeout_at(deadline, supervisor).await.is_err() {
                break;
            }
        }

        let mut state = self.state();
        let filled = stamp(date);
        for section in &template.sections {
            if let Some(kept) = keep.remove(&section.fields.id) {
                log.sections.push(kept);
                continue;
            }
            let mut fields = section.fields.clone();
            let key = (date.to_owned(), fields.id.clone());
            let content = if fields.runs.is_none() {
                section.body.clone()
            } else if let Some(outcome) = state.early.remove(&key) {
                match outcome {
                    Ok(body) => {
                        fields.filled = Some(filled.clone());
                        body
                    }
                    // Left empty; the error event has been sent.
                    Err(_) => String::new(),
                }
            } else if let Some(run) = state.runs.get(&key) {
                fields.pending = true;
                run.body.clone()
            } else {
                String::new() // unknown tool
            };
            log.sections.push(Section::new(fields, &section.heading.replace('\n', eol), &content, eol));
        }
        let text = log.to_text();
        let written = {
            let _guard = self.write_guard();
            journal.write_day(date, &text, seen, false)
        };
        state.starting.remove(date);
        self.shared.started.notify_waiters();
        let mtime = match written {
            Ok(mtime) => mtime,
            Err(e) => {
                // Most likely the file appeared or changed (a sync, another
                // editor): keep it and drop the runs.
                state.runs.retain(|key, run| {
                    let keep = key.0 != date;
                    if !keep {
                        run.stop();
                    }
                    keep
                });
                state.early.retain(|key, _| key.0 != date);
                return Err(e);
            }
        };
        let mut errors = Vec::new();
        for (section_id, message) in unknown {
            state.last_run_id += 1;
            errors.push(event(date, &section_id, state.last_run_id, EventKind::Error { message }));
        }
        drop(state);
        errors.into_iter().for_each(|e| (self.shared.emit)(e));
        Ok(FileText {
            content: text,
            line_ending: if eol == "\r\n" { LineEnding::Crlf } else { LineEnding::Lf },
            mtime,
        })
    }

    /// Runs a section's tool again (call it for today only, after asking
    /// if the section was edited). Nothing is written until it ends; the
    /// editor clears the section and shows the text as it arrives. Replaces
    /// a run of the same section that is still going.
    pub fn refresh_section(&self, journal: &Journal, date: &str, section_id: &str) -> Result<u64> {
        let log = DayLog::parse(&journal.read_day(date)?.content);
        let section = log
            .sections
            .iter()
            .find(|s| s.fields.id == section_id)
            .ok_or_else(|| Error::new("not_found", "The section is no longer in the day"))?;
        let name = section
            .fields
            .runs
            .as_deref()
            .ok_or_else(|| Error::new("invalid", "The section names no tool or skill"))?;
        let tool = (self.shared.find)(journal.root(), name).ok_or_else(|| Error::new("invalid", format!("No tool or skill is named '{name}'")))?;
        let input = fill_input(journal, date, section_id, &*tool, &template_body(journal, section_id), &section.fields.inputs);
        if !tool.can_refresh(&input) {
            return Err(Error::new("invalid", "Nothing to refresh from"));
        }
        Ok(self.spawn_run(journal, date, section_id, tool, input).0)
    }

    /// The tool sections of today's text `content` whose tool has
    /// nothing to refresh from (the weekly todo on the week's first day):
    /// the editor shows no refresh button on them.
    pub fn no_refresh(&self, journal: &Journal, date: &str, content: &str) -> Vec<String> {
        let log = DayLog::parse(content);
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for section in &log.sections {
            let id = &section.fields.id;
            let Some(name) = section.fields.runs.as_deref() else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            let Some(tool) = (self.shared.find)(journal.root(), name) else {
                continue;
            };
            if !tool.can_refresh(&fill_input(journal, date, id, &*tool, "", &section.fields.inputs)) {
                ids.push(id.clone());
            }
        }
        ids
    }

    /// Runs again the sections of a day still marked `pending` with no run
    /// going (the app closed mid-run); call it for today only, when it is
    /// opened. Each new run replaces the partial text.
    pub fn run_pending(&self, journal: &Journal, date: &str) -> Result<()> {
        let log = DayLog::parse(&journal.read_day(date)?.content);
        let mut seen = HashSet::new();
        for section in &log.sections {
            let id = &section.fields.id;
            // Only the first section with an id is the template's.
            if !seen.insert(id) || !section.fields.pending {
                continue;
            }
            let key = (date.to_owned(), id.clone());
            {
                let state = self.state();
                if state.starting.contains(date) || state.runs.contains_key(&key) {
                    continue;
                }
            }
            let name = section.fields.runs.as_deref().unwrap_or_default();
            match (self.shared.find)(journal.root(), name) {
                Some(tool) => {
                    let input = fill_input(journal, date, id, &*tool, &template_body(journal, id), &section.fields.inputs);
                    self.spawn_run(journal, date, id, tool, input);
                }
                None => {
                    let mut state = self.state();
                    state.last_run_id += 1;
                    let run_id = state.last_run_id;
                    let outcome = Err(FillError::Failed(if name.is_empty() {
                        "The section names no tool or skill".to_owned()
                    } else {
                        format!("No tool or skill is named '{name}'")
                    }));
                    let _guard = self.write_guard();
                    settle(&state, journal, &key, &outcome);
                    drop(state);
                    self.emit_end(&key, run_id, &outcome);
                }
            }
        }
        Ok(())
    }

    /// Starts one run and returns its id and the supervisor task, which ends
    /// when the run has been settled.
    fn spawn_run(
        &self,
        journal: &Journal,
        date: &str,
        section_id: &str,
        tool: Arc<dyn Fill>,
        input: FillInput,
    ) -> (u64, JoinHandle<()>) {
        let key = (date.to_owned(), section_id.to_owned());
        // Registered before the tasks start, so a run that ends at once is
        // still the current one when it settles.
        let run_id = {
            let mut state = self.state();
            state.last_run_id += 1;
            let run = Run {
                run_id: state.last_run_id,
                body: String::new(),
                journal: journal.clone(),
                tasks: Vec::new(),
            };
            if let Some(old) = state.runs.insert(key.clone(), run) {
                old.stop();
            }
            state.last_run_id
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let ctx = self.shared.ctx.for_tool(tool.name(), journal.root());
        let idle = tool.idle().unwrap_or(self.shared.limits.idle);
        let fill = tokio::spawn(async move { tool.fill(input, &ctx, &mut Sink::new(tx)).await });
        let fill_task = fill.abort_handle();
        let this = self.clone();
        let supervisor = tokio::spawn(this.supervise(key.clone(), run_id, idle, rx, fill));
        match self.state().runs.get_mut(&key) {
            Some(run) if run.run_id == run_id => run.tasks = vec![fill_task, supervisor.abort_handle()],
            // Replaced already; the supervisor finds itself stale and stops.
            _ => fill_task.abort(),
        }
        (run_id, supervisor)
    }

    async fn supervise(
        self,
        key: Key,
        run_id: u64,
        idle: Duration,
        mut rx: UnboundedReceiver<String>,
        mut fill: JoinHandle<std::result::Result<(), FillError>>,
    ) {
        let limits = self.shared.limits;
        let end = Instant::now() + limits.total;
        let mut idle_end = Instant::now() + idle;
        let mut body = String::new();
        // When the unsent progress is due.
        let mut flush: Option<Instant> = None;
        let outcome = loop {
            tokio::select! {
                text = rx.recv() => match text {
                    Some(text) => {
                        body.push_str(&text);
                        if body.len() > limits.max_bytes || body.lines().count() > limits.max_lines {
                            fill.abort();
                            break Err(FillError::TooLarge);
                        }
                        idle_end = Instant::now() + idle;
                        if let Some(run) = self.state().runs.get_mut(&key).filter(|r| r.run_id == run_id) {
                            run.body.push_str(&text);
                        }
                        flush.get_or_insert(Instant::now() + limits.batch);
                    }
                    // The tool is done and its sink dropped.
                    None => break match (&mut fill).await {
                        Ok(Ok(())) => Ok(body),
                        Ok(Err(e)) => Err(e),
                        Err(_) => Err(FillError::Failed("The tool stopped unexpectedly".to_owned())),
                    },
                },
                _ = sleep_until(idle_end.min(end)) => {
                    fill.abort();
                    break Err(FillError::Timeout);
                }
                _ = sleep_until(flush.unwrap_or(end)), if flush.is_some() => {
                    flush = None;
                    (self.shared.emit)(event(&key.0, &key.1, run_id, EventKind::Progress { body: body.clone() }));
                }
            }
        };
        self.finish(key, run_id, outcome);
    }

    fn finish(&self, key: Key, run_id: u64, outcome: std::result::Result<String, FillError>) {
        let outcome = outcome.map(|body| daylog::content_lines(&body, "\n"));
        let mut state = self.state();
        if !state.runs.get(&key).is_some_and(|run| run.run_id == run_id) {
            return; // replaced or stopped
        }
        let run = state.runs.remove(&key).expect("checked above");
        if state.starting.contains(&key.0) {
            state.early.insert(key.clone(), outcome.clone());
        } else {
            let _guard = self.write_guard();
            settle(&state, &run.journal, &key, &outcome);
        }
        drop(state);
        self.emit_end(&key, run_id, &outcome);
    }

    fn emit_end(&self, key: &Key, run_id: u64, outcome: &std::result::Result<String, FillError>) {
        let kind = match outcome {
            Ok(body) => EventKind::Done { body: body.clone() },
            Err(e) => EventKind::Error { message: e.to_string() },
        };
        (self.shared.emit)(event(&key.0, &key.1, run_id, kind));
    }
}

/// Writes a run's end into its day's file unless the editor has that day
/// open. Called with the state locked, so the open day can't change midway.
fn settle(state: &State, journal: &Journal, key: &Key, outcome: &std::result::Result<String, FillError>) {
    let (date, section_id) = key;
    if state.open.as_deref() == Some(date) {
        return;
    }
    let end = match outcome {
        Ok(body) => RunEnd::Done {
            content: body,
            filled: stamp(date),
        },
        Err(_) => RunEnd::Failed,
    };
    let result = (|| {
        // Re-read right before writing: the file is the user's too.
        let note = journal.read_day(date)?;
        if note.mtime.is_none() {
            return Ok(()); // deleted meanwhile
        }
        let mut log = DayLog::parse(&note.content);
        if log.finish_section(section_id, end) {
            let text = log.to_text();
            if text != note.content {
                journal.write_day(date, &text, note.mtime, false)?;
            }
        }
        Ok::<_, Error>(())
    })();
    // The section stays `pending` and is run again when today is opened.
    if let Err(e) = result {
        eprintln!("todayd: could not write section {section_id} of {date}: {}", e.message);
    }
}

fn event(date: &str, section_id: &str, run_id: u64, kind: EventKind) -> RunEvent {
    RunEvent {
        date: date.to_owned(),
        section_id: section_id.to_owned(),
        run_id,
        kind,
    }
}

/// Now as a section stamp for the day `date`: `HH:MM`, with the calendar
/// date in front when it isn't `date` (after midnight, before the day start).
fn stamp(date: &str) -> String {
    let now = Local::now().naive_local();
    if now.date().format("%Y-%m-%d").to_string() == date {
        now.format("%H:%M").to_string()
    } else {
        now.format("%Y-%m-%d %H:%M").to_string()
    }
}

/// What a run of `tool` for a section is given; `given` are the inputs on
/// the section's marker, which take its settings' place (`inputs.rs`).
fn fill_input(journal: &Journal, date: &str, section_id: &str, tool: &dyn Fill, template_body: &str, given: &[(String, String)]) -> FillInput {
    let root = journal.root();
    let (config, lines) = inputs::resolved(tool, given, config::with_defaults(tool, settings::tool_config(root, tool.name())));
    FillInput {
        date: date.to_owned(),
        now: Local::now().format("%H:%M").to_string(),
        section_id: section_id.to_owned(),
        template_body: template_body.to_owned(),
        previous: previous(journal, date, section_id),
        config,
        week_start: settings::read(root).week_start,
        max_lines: Some(lines),
        journal: Some(root.to_owned()),
    }
}

/// The active template, if it can be used and has sections.
fn active_template(journal: &Journal) -> Option<Template> {
    let root = journal.root();
    let template = template::load(root, &settings::read(root).template?).ok()?;
    (!template.sections.is_empty()).then_some(template)
}

/// The active template, as `active_template`, after giving its sections
/// without a colour one (`template::fill_colors`): its colour on today if
/// it is there, else one that neither today's nor the template's other
/// sections use.
fn colored_template(journal: &Journal, today: &[(String, Option<String>)]) -> Option<Template> {
    let root = journal.root();
    if let Some(name) = settings::read(root).template {
        // A template that can't be written still makes the day, in grey.
        let _ = template::fill_colors(root, &name, today);
    }
    active_template(journal)
}

/// The section's body in the active template, or empty.
fn template_body(journal: &Journal, section_id: &str) -> String {
    let root = journal.root();
    settings::read(root)
        .template
        .and_then(|name| template::load(root, &name).ok())
        .and_then(|t| t.sections.into_iter().find(|s| s.fields.id == section_id))
        .map(|s| s.body)
        .unwrap_or_default()
}

/// The section `section_id` on the latest day before `date` that has it.
fn previous(journal: &Journal, date: &str, section_id: &str) -> Option<Previous> {
    let days = journal.days().ok()?;
    days.iter().filter(|day| day.date.as_str() < date).find_map(|day| {
        let log = DayLog::parse(&journal.read_day(&day.date).ok()?.content);
        let section = log.sections.into_iter().find(|s| s.fields.id == section_id)?;
        Some(Previous {
            date: day.date.clone(),
            body: section.content().to_owned(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::fs;
    use tempfile::TempDir;

    const DAY: &str = "2026-10-20";

    /// Test tools, told apart by name.
    struct Fake(&'static str);

    #[async_trait]
    impl Fill for Fake {
        fn name(&self) -> &'static str {
            self.0
        }

        fn idle(&self) -> Option<Duration> {
            (self.0 == "patient").then_some(Duration::from_secs(90))
        }

        fn inputs(&self) -> Vec<inputs::Input> {
            vec![inputs::Input { key: "days", help: "", kind: inputs::InputKind::Number { min: 1, max: 14 } }]
        }

        async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> std::result::Result<(), FillError> {
            match self.0 {
                "instant" => out.push("hello\n"),
                "slow" => {
                    out.push("part");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    out.push(" two");
                }
                "silent" => tokio::time::sleep(Duration::from_secs(3600)).await,
                "patient" => {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    out.push("thought it over\n");
                }
                "flood" => out.push(&"line\n".repeat(201)),
                "broken" => {
                    out.push("half");
                    return Err(FillError::Failed("nope".into()));
                }
                "echo-inputs" => out.push(&format!("{} lines={:?}\n", input.config, input.max_lines)),
                "echo-previous" => match input.previous {
                    Some(p) => out.push(&format!("{}: {}", p.date, p.body)),
                    None => out.push("none"),
                },
                _ => unreachable!(),
            }
            Ok(())
        }
    }

    /// The fakes, else the built-in tools.
    fn find(_root: &Path, name: &str) -> Option<Arc<dyn Fill>> {
        match ["instant", "slow", "silent", "patient", "flood", "broken", "echo-inputs", "echo-previous"]
            .into_iter()
            .find(|n| *n == name)
        {
            Some(name) => Some(Arc::new(Fake(name))),
            None => crate::tools::find(name),
        }
    }

    type Events = Arc<Mutex<Vec<RunEvent>>>;

    fn setup(template: &str) -> (TempDir, Journal, Runner, Events) {
        let dir = TempDir::new().unwrap();
        let templates = dir.path().join(template::DIR);
        fs::create_dir_all(&templates).unwrap();
        fs::write(templates.join("t.md"), template).unwrap();
        fs::write(dir.path().join(settings::FILE_NAME), r#"{"template": "t"}"#).unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        let events: Events = Arc::default();
        let sink = events.clone();
        let runner = Runner::new(Arc::new(move |e| sink.lock().unwrap().push(e)), Arc::new(find), Limits::default(), Context::new(None));
        (dir, journal, runner, events)
    }

    fn day_file(journal: &Journal, date: &str) -> String {
        fs::read_to_string(journal.root().join(format!("{date}.md"))).unwrap()
    }

    /// `text` with every `filled` stamp replaced by `T`, which tests can't predict.
    fn unstamp(text: &str) -> String {
        let mut log = DayLog::parse(text);
        for section in &mut log.sections {
            if section.fields.filled.is_some() {
                section.fields.filled = Some("T".into());
                section.marker = format!("{}\n", daylog::section_marker_line(&section.fields));
            }
        }
        log.to_text()
    }

    /// (section, run id, kind, body or message) of each event so far.
    fn seen(events: &Events) -> Vec<(String, u64, &'static str, String)> {
        events
            .lock()
            .unwrap()
            .iter()
            .map(|e| {
                let (kind, text) = match &e.kind {
                    EventKind::Progress { body } => ("progress", body.clone()),
                    EventKind::Done { body } => ("done", body.clone()),
                    EventKind::Error { message } => ("error", message.clone()),
                };
                (e.section_id.clone(), e.run_id, kind, text)
            })
            .collect()
    }

    async fn wait(secs: u64) {
        tokio::time::sleep(Duration::from_secs(secs)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn today_is_written_after_the_first_wait_and_finished_later() {
        let (_dir, journal, runner, events) = setup(
            "About this template.\n\
             <!-- section plain -->\n## Plain\n- [ ] \n\
             <!-- section fast plugin=instant color=blue -->\n## Fast\nignored\n\
             <!-- section slow plugin=slow -->\n## Slow\n\
             <!-- section ghost plugin=nope -->\n## Ghost\n",
        );
        let note = runner.start_day(&journal, DAY).await.unwrap();
        assert!(note.mtime.is_some());
        // Sections without a colour are given unused ones (`template::fill_colors`).
        let expected = "<!-- section plain color=green -->\n## Plain\n- [ ] \n\
                        <!-- section fast plugin=instant color=blue filled T -->\n## Fast\nhello\n\
                        <!-- section slow plugin=slow color=amber pending -->\n## Slow\npart\n\
                        <!-- section ghost plugin=nope color=purple -->\n## Ghost\n";
        assert_eq!(unstamp(&note.content), expected);
        assert_eq!(day_file(&journal, DAY), note.content);

        // Not open in the editor: the runner writes the result itself.
        wait(60).await;
        assert_eq!(
            unstamp(&day_file(&journal, DAY)),
            expected.replace("slow plugin=slow color=amber pending -->\n## Slow\npart\n", "slow plugin=slow color=amber filled T -->\n## Slow\npart two\n")
        );
        let mut events = seen(&events);
        events.sort();
        let ids: Vec<_> = events.iter().map(|e| (e.0.as_str(), e.2, e.3.as_str())).collect();
        assert_eq!(
            ids,
            [
                ("fast", "done", "hello\n"),
                ("ghost", "error", "No tool or skill is named 'nope'"),
                ("slow", "done", "part two\n"),
                // " two" came just before the end: it arrives with "done".
                ("slow", "progress", "part"),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_start_waits_for_the_first() {
        let (_dir, journal, runner, events) = setup("<!-- section slow plugin=slow -->\n## Slow\n");
        let (first, second) = tokio::join!(runner.start_day(&journal, DAY), runner.start_day(&journal, DAY));
        let (first, second) = (first.unwrap(), second.unwrap());
        assert_eq!(first.content, second.content);
        assert_eq!(first.mtime, second.mtime);
        wait(60).await;
        let ends = seen(&events).into_iter().filter(|e| e.2 == "done").count();
        assert_eq!(ends, 1, "the tool ran once");
    }

    #[tokio::test(start_paused = true)]
    async fn an_open_day_gets_events_only() {
        let (_dir, journal, runner, events) = setup("<!-- section slow plugin=slow -->\n## Slow\n");
        runner.set_open_day(Some(DAY.into()));
        let note = runner.start_day(&journal, DAY).await.unwrap();
        wait(60).await;
        assert_eq!(day_file(&journal, DAY), note.content, "the editor applies it");
        assert!(note.content.contains("pending"));
        assert_eq!(seen(&events).last().unwrap().2, "done");
    }

    #[tokio::test(start_paused = true)]
    async fn a_tool_may_think_longer_than_the_usual_idle_limit() {
        let (_dir, journal, runner, events) = setup("<!-- section a plugin=patient color=blue -->\n## A\n");
        runner.start_day(&journal, DAY).await.unwrap();
        wait(61).await;
        assert_eq!(day_file(&journal, DAY).lines().nth(2), Some("thought it over"));
        assert_eq!(seen(&events).last().unwrap().2, "done");
    }

    #[tokio::test(start_paused = true)]
    async fn runs_over_a_limit_or_failing_leave_the_section_empty() {
        let (_dir, journal, runner, events) = setup(
            "<!-- section a plugin=silent color=blue -->\n## A\n\
             <!-- section b plugin=flood color=green -->\n## B\n\
             <!-- section c plugin=broken color=amber -->\n## C\n",
        );
        let note = runner.start_day(&journal, DAY).await.unwrap();
        let empty = "<!-- section b plugin=flood color=green -->\n## B\n<!-- section c plugin=broken color=amber -->\n## C\n";
        assert_eq!(note.content, format!("<!-- section a plugin=silent color=blue pending -->\n## A\n{empty}"));
        wait(31).await;
        assert_eq!(day_file(&journal, DAY), format!("<!-- section a plugin=silent color=blue -->\n## A\n{empty}"));
        let mut errors: Vec<_> = seen(&events).into_iter().filter(|e| e.2 == "error").map(|e| (e.0, e.3)).collect();
        errors.sort();
        assert_eq!(
            errors,
            [
                ("a".into(), "Took too long".into()),
                ("b".into(), "Wrote more than a section can hold".into()),
                ("c".into(), "nope".into()),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_file_that_appears_meanwhile_is_kept_and_the_runs_dropped() {
        let (_dir, journal, runner, events) = setup("<!-- section slow plugin=slow -->\n## Slow\n");
        let task = tokio::spawn({
            let (runner, journal) = (runner.clone(), journal.clone());
            async move { runner.start_day(&journal, DAY).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        fs::write(journal.root().join(format!("{DAY}.md")), "synced from the phone\n").unwrap();
        let note = task.await.unwrap().unwrap();
        assert_eq!(note.content, "synced from the phone\n");
        wait(60).await;
        assert_eq!(day_file(&journal, DAY), "synced from the phone\n");
        assert!(seen(&events).iter().all(|e| e.2 == "progress"));
        // An existing file is returned as it is, without runs.
        assert_eq!(runner.start_day(&journal, DAY).await.unwrap().content, "synced from the phone\n");
    }

    #[tokio::test(start_paused = true)]
    async fn refresh_replaces_a_running_refresh_and_pending_sections_rerun() {
        let (_dir, journal, runner, events) = setup("<!-- section s plugin=slow -->\n## Slow\n");
        fs::write(
            journal.root().join(format!("{DAY}.md")),
            "<!-- section s plugin=slow filled 07:00 edited 09:00 -->\n## Slow\nold\n\n\
             <!-- section p plugin=instant pending -->\n## P\npartial\n\n\
             <!-- section q plugin=instant -->\n## Q\n\n\
             <!-- section plain -->\n## Plain\n",
        )
        .unwrap();
        let first = runner.refresh_section(&journal, DAY, "s").unwrap();
        let second = runner.refresh_section(&journal, DAY, "s").unwrap();
        assert!(second > first);
        runner.run_pending(&journal, DAY).unwrap();
        wait(60).await;
        assert_eq!(
            unstamp(&day_file(&journal, DAY)),
            "<!-- section s plugin=slow filled T -->\n## Slow\npart two\n\n\
             <!-- section p plugin=instant filled T -->\n## P\nhello\n\n\
             <!-- section q plugin=instant -->\n## Q\n\n\
             <!-- section plain -->\n## Plain\n"
        );
        let s_ends: Vec<_> = seen(&events).into_iter().filter(|e| e.0 == "s" && e.2 == "done").map(|e| e.1).collect();
        assert_eq!(s_ends, [second], "the replaced run sent no result");
        assert_eq!(runner.refresh_section(&journal, DAY, "gone").unwrap_err().kind, "not_found");
        assert_eq!(runner.refresh_section(&journal, DAY, "plain").unwrap_err().kind, "invalid");
    }

    #[tokio::test(start_paused = true)]
    async fn an_edited_template_is_applied_to_today_keeping_content_and_entries() {
        let (dir, journal, runner, _events) = setup(
            "<!-- section todo -->\n## Todo\n- [ ] \n\
             <!-- section old plugin=instant -->\n## Old\n",
        );
        fs::write(
            journal.root().join(format!("{DAY}.md")),
            "Rainy.\n\
             <!-- section todo hidden -->\n## Todo\n- [x] mine\n\n\
             <!-- section old plugin=instant filled 07:00 edited 08:00 -->\n## Old\nmy notes\n\n\
             <!-- entry 09:00 -->\nhi\n",
        )
        .unwrap();
        assert!(!runner.differs_from_template(&journal, DAY).unwrap());

        // Reordered and renamed, a colour added, a section removed, one added.
        fs::write(
            dir.path().join(template::DIR).join("t.md"),
            "<!-- section fast plugin=instant -->\n## Fast\n\
             <!-- section todo color=green -->\n## To do\n- [ ] \n",
        )
        .unwrap();
        assert!(runner.differs_from_template(&journal, DAY).unwrap());
        runner.apply_template(&journal, DAY).await.unwrap();
        assert_eq!(
            unstamp(&day_file(&journal, DAY)),
            // Fast is given a colour today's sections don't use.
            "Rainy.\n\
             <!-- section fast plugin=instant color=blue filled T -->\n## Fast\nhello\n\
             <!-- section todo color=green hidden -->\n## To do\n- [x] mine\n\n\
             <!-- entry 09:00 -->\nhi\n"
        );
        assert!(!runner.differs_from_template(&journal, DAY).unwrap());

        // A new tool fills its section again, as on a new day (shown, new
        // content); a section made plain keeps its text, without the
        // tool's stamps.
        fs::write(
            dir.path().join(template::DIR).join("t.md"),
            "<!-- section fast -->\n## Fast\n<!-- section todo plugin=instant -->\n## To do\n",
        )
        .unwrap();
        runner.apply_template(&journal, DAY).await.unwrap();
        assert_eq!(
            unstamp(&day_file(&journal, DAY)),
            "Rainy.\n\
             <!-- section fast color=blue -->\n## Fast\nhello\n\
             <!-- section todo plugin=instant color=green filled T -->\n## To do\nhello\n\
             <!-- entry 09:00 -->\nhi\n"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sections_are_added_between_the_free_preamble_and_the_entries() {
        let (_dir, journal, runner, _events) = setup("<!-- section fast plugin=instant -->\n## Fast\n<!-- section plain -->\n## Plain\nx\n");
        let path = journal.root().join(format!("{DAY}.md"));
        fs::write(&path, "Rainy.\r\n<!-- entry 09:00 -->\r\nhi\r\n").unwrap();
        let note = runner.add_sections(&journal, DAY).await.unwrap();
        let expected = "Rainy.\r\n\
            <!-- section fast plugin=instant color=blue filled T -->\r\n## Fast\r\nhello\r\n\
            <!-- section plain color=green -->\r\n## Plain\r\nx\r\n\
            <!-- entry 09:00 -->\r\nhi\r\n";
        assert_eq!(unstamp(&note.content.replace("\r\n", "\n")), expected.replace("\r\n", "\n"));
        assert_eq!(fs::read_to_string(&path).unwrap(), note.content);
        assert!(!note.content.replace("\r\n", "").contains('\n'), "CRLF throughout");
        // A day that has sections is left alone.
        assert_eq!(runner.add_sections(&journal, DAY).await.unwrap().content, note.content);

        // No final line break before the first marker; no entries.
        fs::write(&path, "just a line").unwrap();
        let note = runner.add_sections(&journal, DAY).await.unwrap();
        assert!(note.content.starts_with("just a line\n<!-- section fast"), "{}", note.content);
    }

    #[tokio::test(start_paused = true)]
    async fn a_tool_gets_the_section_from_the_latest_earlier_day() {
        let (_dir, journal, runner, _events) = setup("<!-- section weekly plugin=echo-previous -->\n## Weekly\n");
        let write = |date: &str, text: &str| fs::write(journal.root().join(format!("{date}.md")), text).unwrap();
        write("2026-10-17", "<!-- section weekly -->\n## Weekly\n- [ ] old\n");
        write("2026-10-19", "no sections that day\n");
        write("2026-10-21", "<!-- section weekly -->\n## Weekly\n- [ ] future\n");
        let note = runner.start_day(&journal, DAY).await.unwrap();
        assert!(note.content.contains("\n2026-10-17: - [ ] old\n"), "{}", note.content);
    }

    #[tokio::test(start_paused = true)]
    async fn a_sections_inputs_reach_its_tool_and_stay_on_the_day() {
        let (_dir, journal, runner, _events) = setup(
            "<!-- section week plugin=echo-inputs days=7 lines=12 color=green -->\n## Week\n\
             <!-- section plain plugin=echo-inputs nope=1 days=99 -->\n## Plain\n",
        );
        let note = runner.start_day(&journal, DAY).await.unwrap();
        // The day's marker keeps them, so a refresh runs with them after
        // the template changes; what doesn't fit is left out of the run,
        // not out of the file.
        assert_eq!(
            unstamp(&note.content),
            "<!-- section week plugin=echo-inputs days=7 lines=12 color=green filled T -->\n## Week\n{\"days\":7} lines=Some(12)\n\
             <!-- section plain plugin=echo-inputs nope=1 days=99 color=blue filled T -->\n## Plain\n{} lines=Some(10)\n"
        );
        // Changed in the template: the day differs, and applying it fills
        // the section again with the new inputs.
        fs::write(journal.root().join(template::DIR).join("t.md"), "<!-- section week plugin=echo-inputs days=3 color=green -->\n## Week\n").unwrap();
        assert!(runner.differs_from_template(&journal, DAY).unwrap());
        let note = runner.apply_template(&journal, DAY).await.unwrap();
        assert_eq!(unstamp(&note.content), "<!-- section week plugin=echo-inputs days=3 color=green filled T -->\n## Week\n{\"days\":3} lines=Some(10)\n");
        assert!(!runner.differs_from_template(&journal, DAY).unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn the_weekly_todo_carries_over_the_week_only() {
        let template = "<!-- section weekly plugin=weekly-todo -->\n## Weekly todo\n- \n";
        let write = |journal: &Journal, date: &str, text: &str| fs::write(journal.root().join(format!("{date}.md")), text).unwrap();

        // Tuesday after a Monday with the list: copied, and refresh offered.
        let (_dir, journal, runner, _events) = setup(template);
        write(&journal, "2026-10-19", "<!-- section weekly plugin=weekly-todo edited 09:00 -->\n## Weekly todo\n- [x] done\n- [ ] open\n");
        let note = runner.start_day(&journal, DAY).await.unwrap();
        assert!(note.content.contains("## Weekly todo\n- [x] done\n- [ ] open\n"), "{}", note.content);
        assert!(runner.no_refresh(&journal, DAY, &note.content).is_empty());

        // Tuesday after last week's Friday: the template's text, and nothing
        // to refresh from.
        let (_dir, journal, runner, _events) = setup(template);
        write(&journal, "2026-10-16", "<!-- section weekly plugin=weekly-todo -->\n## Weekly todo\n- [ ] old\n");
        let note = runner.start_day(&journal, DAY).await.unwrap();
        assert!(note.content.contains("## Weekly todo\n- \n"), "{}", note.content);
        assert!(!note.content.contains("old"), "{}", note.content);
        assert_eq!(runner.no_refresh(&journal, DAY, &note.content), ["weekly"]);
        let refused = runner.refresh_section(&journal, DAY, "weekly").unwrap_err();
        assert_eq!(refused.message, "Nothing to refresh from");
    }
}
