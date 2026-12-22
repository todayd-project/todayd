//! The agent's jobs, run at their time (docs/epics/agent-jobs.md, JOB-4).
//!
//! A job is a line in `jobs/Jobs.md` (core `reminders::JOBS`), added by
//! the jobs guide from a thread: a time, a repeat if it has one, what to do
//! and a link to the thread. Each journal has a routine that looks every
//! minute, and 2 s after a change: each open job whose time has come is
//! taken off (ticked, or moved to its next time if it repeats: the list's
//! `complete`) and then run, the agent's loop given the thread as a
//! conversation and the job as its last turn. Its answer is posted for me:
//! in that thread when it is on today, else as the agent's entry on today
//! with a link back to it; marked `job`, so the app can show where it came
//! from. A failed run posts why, in a line. An answer of only `[no reply]`
//! posts nothing: a job may say when to keep quiet ("if it moved 1% or
//! less, post nothing"; the developer's finding, 2026-11-11: that quiet run
//! was posted as "I couldn't do this job: I had nothing to say").
//!
//! A job is taken off before it runs, and noted (`RUN`, in the journal's
//! pod data) in case the list can't be written, so it never runs twice for
//! one time. A run is noted as begun until it ends (`RUNNING`): one cut
//! (a private pod's sandbox ended under it, a restart) runs again once at
//! the next start, and not a third time (docs/epics/app-driven-jobs.md,
//! WAKE-2).
//!
//! A job may run late: on a private pod nothing runs while no device of
//! mine has woken it. A run more than `LATE` after its time says so in its
//! post; a repeating job runs for its latest time passed only, and not at
//! all more than `TOO_LATE` after it (its next time comes soon enough); one
//! with no repeat runs however late (WAKE-2, Q1).
//!
//! A device wakes the pod at a job's time (`Board::wake`, WAKE-1): the
//! routine looks at once, and the device is told what it took up, and
//! which of those posted once they end.
//!
//! A job's run only reads (the developer, 2026-11-06): its tools are the
//! read-only ones of the skills on, the web too when that skill is on, so
//! the tools that post, mark, suggest edits, keep reminders, jobs or
//! memories aren't offered; nor is the subtitle skill. It writes its
//! answer, and may suggest deleting posts on today (`propose_delete`, the
//! delete-posts skill), which waits for me to confirm as from a thread
//! (the developer, 2026-11-10: "delete this entry in 10 minutes" had no
//! tool). Then its answer is an entry of its own, not in a thread it
//! would delete.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use chrono::{Local, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use todayd_core::{
    daylinks,
    daylog::{self, DayLog, Entry},
    journal,
    reminders::{self, Reminder},
    requests, settings,
};

use super::{
    Agent, Ready, memory,
    model::{self, Ask, Turn},
    tools,
};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// The note of the jobs taken off for their time, in the journal's pod data.
const RUN: &str = "jobs-run.json";
/// The runs begun and not yet ended, in the journal's pod data: what is
/// left in it at a start was cut.
const RUNNING: &str = "jobs-running.json";
/// A run cut this many times isn't begun again.
const MOST_TRIES: u32 = 2;
/// A run this long after its time says so in its post.
const LATE: chrono::Duration = chrono::Duration::minutes(10);
/// A repeating job this long after its latest time isn't run (Q1).
const TOO_LATE: chrono::Duration = chrono::Duration::hours(12);
/// The runs ended that a wake can still be told of.
const KEEP_ENDED: usize = 32;

/// What a wake watches of a journal's jobs: how many looks were done, and
/// the runs going and ended, each by the order it was begun in.
pub struct Board {
    /// Wakes the routine at once.
    now: Notify,
    state: watch::Sender<Looked>,
    /// The routine runs (a journal with the agent).
    live: AtomicBool,
}

#[derive(Default)]
struct Looked {
    looks: u64,
    next: u64,
    running: Vec<(u64, String)>,
    /// Each run ended: its job's words, and whether it posted.
    ended: VecDeque<(u64, String, bool)>,
}

/// What a wake found in one journal.
#[derive(Debug, Default)]
pub struct Woken {
    pub taken: Vec<String>,
    pub posted: Vec<String>,
    /// Every run taken up has ended.
    pub finished: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self { now: Notify::new(), state: watch::channel(Looked::default()).0, live: AtomicBool::new(false) }
    }
}

impl Board {
    /// The runs of `jobs` begun, then a look done: by their numbers.
    fn begin(&self, jobs: &[String]) -> Vec<u64> {
        let mut numbers = Vec::new();
        self.state.send_modify(|state| {
            for job in jobs {
                numbers.push(state.next);
                state.running.push((state.next, job.clone()));
                state.next += 1;
            }
            state.looks += 1;
        });
        numbers
    }

    fn end(&self, number: u64, posted: bool) {
        self.state.send_modify(|state| {
            if let Some(i) = state.running.iter().position(|(n, _)| *n == number) {
                let (_, job) = state.running.remove(i);
                state.ended.push_back((number, job, posted));
                while state.ended.len() > KEEP_ENDED {
                    state.ended.pop_front();
                }
            }
        });
    }

    /// A device woke the pod: the routine looks at once (after the runs it
    /// is on), and this waits up to `wait` for a look begun after now and
    /// every run then going to end. What was taken up: the runs going now
    /// and those that look began. A journal with no routine has none.
    pub async fn wake(&self, wait: Duration) -> Woken {
        if !self.live.load(Ordering::Relaxed) {
            return Woken { finished: true, ..Woken::default() };
        }
        let mut seen = self.state.subscribe();
        let (looks, from) = {
            let state = seen.borrow_and_update();
            (state.looks, state.running.first().map_or(state.next, |(n, _)| *n))
        };
        self.now.notify_one();
        let ends = tokio::time::Instant::now() + wait;
        let finished = loop {
            if seen.borrow_and_update().looks > looks && seen.borrow().running.is_empty() {
                break true;
            }
            match tokio::time::timeout_at(ends, seen.changed()).await {
                Ok(Ok(())) => {}
                _ => break false,
            }
        };
        let state = seen.borrow();
        let mut woken = Woken { finished, ..Woken::default() };
        for (_, job, posted) in state.ended.iter().filter(|(n, ..)| *n >= from) {
            woken.taken.push(job.clone());
            if *posted {
                woken.posted.push(job.clone());
            }
        }
        woken.taken.extend(state.running.iter().filter(|(n, _)| *n >= from).map(|(_, job)| job.clone()));
        woken
    }
}

/// A run begun, in `RUNNING`: the job's line as it was taken off, the time
/// it ran for, and how many times it was begun.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Begun {
    line: String,
    at: String,
    tries: u32,
}

/// A job to run: for its time `at` (its latest passed, if it repeats), the
/// `tries`th time it is begun.
#[derive(Debug, Clone)]
struct ToRun {
    job: Reminder,
    at: NaiveDateTime,
    tries: u32,
}
/// The word in the marker of a job's post.
pub const JOB: &str = "job";
/// Who writes, for the store's log.
const WRITER: &str = "agent";
/// The skills a job's run isn't given: they write.
const NOT_IN_JOBS: [&str; 1] = ["day-subtitle"];

/// Runs the journal's jobs as they come due. Runs until the pod stops or
/// the journal is removed.
pub async fn run_jobs(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    journal.jobs.live.store(true, Ordering::Relaxed);
    // The runs this start finds begun and not ended were cut: once more.
    let mut cut = {
        let journal = journal.clone();
        tokio::task::spawn_blocking(move || cut_runs(journal.data_dir())).await.unwrap_or_else(|e| Err(io::Error::other(e)))
    }
    .unwrap_or_else(|e| {
        eprintln!("Could not read the jobs' runs begun in {}: {e}", journal.entry.folder);
        Vec::new()
    });
    loop {
        if let Err(e) = look(&agent, &journal, &mut cut).await {
            eprintln!("Could not run the jobs due in {}: {e}", journal.entry.folder);
        }
        let next = Duration::from_secs(60 - u64::from(Local::now().second())) + Duration::from_millis(300);
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            () = journal.jobs.now.notified() => {}
            () = tokio::time::sleep(next) => {}
        }
    }
}

fn read_running(dir: &Path) -> BTreeMap<String, Begun> {
    fs::read(dir.join(RUNNING)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write_running(dir: &Path, running: &BTreeMap<String, Begun>) -> io::Result<()> {
    if running.is_empty() {
        return match fs::remove_file(dir.join(RUNNING)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    journal::atomic_write(&dir.join(RUNNING), &serde_json::to_vec_pretty(running).map_err(io::Error::other)?)
}

/// The runs a start finds begun and not ended, to begin once more; those
/// begun `MOST_TRIES` times already are let go.
fn cut_runs(dir: &Path) -> io::Result<Vec<ToRun>> {
    let running = read_running(dir);
    let mut again = Vec::new();
    for (key, begun) in &running {
        let at = NaiveDateTime::parse_from_str(&begun.at, reminders::TIME).ok();
        match (reminders::parse_line(&begun.line, 1), at) {
            (Some(job), Some(at)) if begun.tries < MOST_TRIES => {
                println!("The job “{}” was cut ({} times begun): once more", job.text, begun.tries);
                again.push(ToRun { job, at, tries: begun.tries });
            }
            _ => eprintln!("The job “{}” was cut {} times: not begun again", key.lines().last().unwrap_or_default(), begun.tries),
        }
    }
    // Let go of those not begun again; the others stay until they end.
    let kept = running.into_iter().filter(|(_, begun)| begun.tries < MOST_TRIES).collect();
    write_running(dir, &kept)?;
    Ok(again)
}

/// Notes the run as begun (`tries` times) before it runs.
fn note_begun(dir: &Path, run: &ToRun) -> io::Result<()> {
    let mut running = read_running(dir);
    let job = &run.job;
    let line = reminders::bullet_repeating(false, job.when.unwrap_or(run.at), job.repeat, &job.text, job.link.as_ref());
    running.insert(key(job), Begun { line, at: run.at.format(reminders::TIME).to_string(), tries: run.tries });
    write_running(dir, &running)
}

fn note_ended(dir: &Path, job: &Reminder) -> io::Result<()> {
    let mut running = read_running(dir);
    if running.remove(&key(job)).is_some() {
        write_running(dir, &running)?;
    }
    Ok(())
}

/// The time a job runs for at `now`: its latest passed, if it repeats
/// (missed times are never run one by one), else its own.
pub fn latest_time(job: &Reminder, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let mut at = job.when?;
    if let Some(repeat) = job.repeat {
        loop {
            let next = repeat.next(at);
            if next > now {
                break;
            }
            at = next;
        }
    }
    Some(at)
}

/// Whether a job run for `at` is past running at `now`: a repeating one
/// more than `TOO_LATE` after it.
pub fn too_late(job: &Reminder, at: NaiveDateTime, now: NaiveDateTime) -> bool {
    job.repeat.is_some() && now - at > TOO_LATE
}

/// What a post says of a run more than `LATE` after its time `at`.
pub fn late_words(at: NaiveDateTime, now: NaiveDateTime) -> Option<String> {
    if now - at <= LATE {
        return None;
    }
    let due = if at.date() == now.date() { at.format("%H:%M").to_string() } else { at.format("%b %-d, %H:%M").to_string() };
    Some(format!("Late: due {due}, run at {}.", now.format("%H:%M")))
}

/// A job's key in the note: its time and words.
fn key(r: &Reminder) -> String {
    let when = r.when.map(|t| t.format(reminders::TIME).to_string()).unwrap_or_default();
    format!("{when}\n{}", r.text)
}

fn read_note(dir: &Path) -> BTreeSet<String> {
    fs::read(dir.join(RUN)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write_note(dir: &Path, note: &BTreeSet<String>) -> io::Result<()> {
    journal::atomic_write(&dir.join(RUN), &serde_json::to_vec_pretty(note).map_err(io::Error::other)?)
}

/// The jobs of `text` due at `now` and not yet taken off for their time,
/// and the note as it should be once they are: the open jobs' keys it
/// holds, and these.
pub fn due(text: &str, note: &BTreeSet<String>, now: NaiveDateTime) -> (Vec<Reminder>, BTreeSet<String>) {
    let open: Vec<Reminder> = reminders::parse(text).into_iter().filter(|r| !r.done).collect();
    let mut kept: BTreeSet<String> = open.iter().map(key).filter(|k| note.contains(k)).collect();
    let mut due = Vec::new();
    for r in open {
        if r.when.is_some_and(|t| t <= now) && !r.text.is_empty() && kept.insert(key(&r)) {
            due.push(r);
        }
    }
    (due, kept)
}

/// Takes off the jobs due and runs them, after the runs `cut` (left begun
/// at the start), once the pod has a model key.
async fn look(agent: &Arc<Agent>, journal: &Arc<PodJournal>, cut: &mut Vec<ToRun>) -> io::Result<()> {
    let found = {
        let (agent, journal, carried) = (agent.clone(), journal.clone(), !cut.is_empty());
        tokio::task::spawn_blocking(move || -> io::Result<Option<(Ready, Option<String>, Vec<ToRun>)>> {
            let now = Local::now().naive_local();
            let listed = journal.store.read(reminders::JOBS_PATH)?.map(|(bytes, _)| String::from_utf8_lossy(&bytes).into_owned());
            let note = read_note(journal.data_dir());
            let (due, kept) = listed.as_deref().map(|text| due(text, &note, now)).unwrap_or_default();
            if due.is_empty() && !carried {
                if listed.is_some() && kept != note {
                    write_note(journal.data_dir(), &kept)?;
                }
                return Ok(None);
            }
            // No key yet: the jobs wait for one. Refused (Todayd's credits
            // ran out, its key or prices can't be had): each job due is taken
            // off for its time and says why, once (CRED-4).
            let (ready, refused) = match agent.ready() {
                Ok(Some(ready)) => (ready, None),
                Ok(None) => return Ok(None),
                Err(e) => match super::refusal(&e) {
                    Some(why) => (agent.unready()?, Some(why)),
                    None => return Err(e),
                },
            };
            let ready = ready.in_journal(journal.journal.root()).connected(&journal);
            if due.is_empty() {
                return Ok(Some((ready, refused, Vec::new())));
            }
            write_note(journal.data_dir(), &kept)?;
            for job in &due {
                if let Err(e) = take_off(&journal, job) {
                    eprintln!("Could not take the job “{}” off its list: {e}", job.text);
                }
            }
            let due = due.into_iter().filter_map(|job| Some(ToRun { at: latest_time(&job, now)?, job, tries: 0 })).collect();
            Ok(Some((ready, refused, due)))
        })
        .await
        .map_err(io::Error::other)??
    };
    let Some((ready, refused, due)) = found else {
        journal.jobs.begin(&[]);
        return Ok(());
    };
    let now = Local::now().naive_local();
    let (runs, late): (Vec<ToRun>, Vec<ToRun>) = cut.drain(..).chain(due).partition(|run| !too_late(&run.job, run.at, now));
    for run in late {
        println!("Skipped the job “{}”: due {}, more than {} hours ago", run.job.text, run.at.format(reminders::TIME), TOO_LATE.num_hours());
        let _ = note_ended(journal.data_dir(), &run.job);
    }
    let numbers = journal.jobs.begin(&runs.iter().map(|run| run.job.text.clone()).collect::<Vec<_>>());
    for (mut run, number) in runs.into_iter().zip(numbers) {
        run.tries += 1;
        let posted = run_one(agent, journal, &ready, &run, refused.as_deref()).await;
        journal.jobs.end(number, posted.as_ref().is_ok_and(|posted| *posted));
        if let Err(e) = note_ended(journal.data_dir(), &run.job) {
            eprintln!("Could not note the job “{}” as ended: {e}", run.job.text);
        }
        if let Err(e) = posted {
            eprintln!("Could not post the job “{}”: {e}", run.job.text);
        }
    }
    Ok(())
}

/// Runs one job and posts what it found, or why it couldn't run if it was
/// `refused`: whether it posted.
async fn run_one(agent: &Arc<Agent>, journal: &Arc<PodJournal>, ready: &Ready, run: &ToRun, refused: Option<&str>) -> io::Result<bool> {
    let job = &run.job;
    if let Err(e) = note_begun(journal.data_dir(), run) {
        eprintln!("Could not note the job “{}” as begun: {e}", job.text);
    }
    let late = late_words(run.at, Local::now().naive_local());
    println!("Running the job “{}”{}", job.text, late.as_deref().map(|l| format!(" ({l})")).unwrap_or_default());
    let ran = match refused {
        Some(why) => Err(why.to_owned()),
        None => self::run(agent, journal, ready, job, late.is_some().then_some(run.at)).await,
    };
    let (answer, proposed) = match ran {
        Ok(done) => done,
        Err(why) => {
            eprintln!("The job “{}” failed: {why}", job.text);
            (format!("I couldn't do this job: {why}"), Vec::new())
        }
    };
    if answer.is_empty() && proposed.is_empty() {
        println!("The job “{}” had nothing to post", job.text);
        return Ok(false);
    }
    let (journal, ready, job) = (journal.clone(), ready.clone(), job.clone());
    let (agent_id, name) = (ready.id.clone(), ready.name.clone());
    let today = journal::today(settings::read(journal.journal.root()).day_start);
    if let Err(e) = journal.runner.start_day(&journal.journal, &today).await {
        eprintln!("Could not start {today} for a job: {}", e.message);
    }
    let posted = !answer.is_empty();
    tokio::task::spawn_blocking(move || -> io::Result<()> {
        if !answer.is_empty() {
            post(&journal, &today, &agent_id, &name, &job, &answer, late.as_deref(), proposed.is_empty())?;
        }
        if proposed.is_empty() {
            return Ok(());
        }
        let day = journal.store.read(&format!("{today}.md"))?.map(|(b, _)| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let asked_in = job.link.as_ref().filter(|l| l.date == today).and_then(|l| l.anchor.as_ref()).map(|a| a.replace('T', " "));
        super::answers::propose(&journal, &today, &day, &agent_id, &name, asked_in.as_deref(), proposed)
    })
    .await
    .map_err(io::Error::other)??;
    Ok(posted)
}

/// Takes the job off its list for this time: ticked, or moved to its next
/// time if it repeats; if the list still has it as it was.
fn take_off(journal: &PodJournal, job: &Reminder) -> io::Result<()> {
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(reminders::JOBS_PATH)? else { return Ok(()) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some(at) = reminders::parse(&text).into_iter().find(|r| !r.done && key(r) == key(job) && r.repeat == job.repeat) else {
            return Ok(());
        };
        let Some(after) = reminders::complete(&text, at.line, Local::now().naive_local()) else { return Ok(()) };
        match journal.store.put(reminders::JOBS_PATH, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(()),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{} kept changing", reminders::JOBS_PATH)))
}

/// The day and entry the job's link points at, if both are there.
fn thread_of(journal: &PodJournal, job: &Reminder) -> io::Result<Option<(String, String, usize)>> {
    let Some(link) = &job.link else { return Ok(None) };
    let Some(anchor) = &link.anchor else { return Ok(None) };
    let Some((bytes, _)) = journal.store.read(&format!("{}.md", link.date))? else { return Ok(None) };
    let day = String::from_utf8_lossy(&bytes).into_owned();
    let created = anchor.replace('T', " ");
    let i = DayLog::parse(&day).entries.iter().position(|e| e.created == created);
    Ok(i.map(|i| (link.date.clone(), day, i)))
}

/// Runs the job: the agent's answer (empty when it has nothing to post) and
/// the deletions it suggested, or why it failed.
/// `late`: the time it was due, when it runs late.
async fn run(agent: &Arc<Agent>, journal: &Arc<PodJournal>, ready: &Ready, job: &Reminder, late: Option<NaiveDateTime>) -> Result<(String, Vec<todayd_core::merge::Conflict>), String> {
    // The reasoning model from the first call: a job reads or looks
    // something up nearly always, so the conversation model only read the
    // whole prompt to hand it on (2026-11-30: 17,900 tokens each morning
    // of the morning lesson, and a round).
    let ready = &Ready { chat_model: ready.model.clone(), ..ready.clone() };
    let today = Local::now().date_naive();
    let (thread, recalled, before) = {
        let (journal, job, ready) = (journal.clone(), job.clone(), ready.clone());
        tokio::task::spawn_blocking(move || Ok::<_, io::Error>((thread_of(&journal, &job)?, memory::recalled(&journal, &ready)?, posted_before(&journal, &ready.id, &job, today)?)))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?
    };
    let skills: Vec<_> = ready.skills.iter().copied().filter(|s| !NOT_IN_JOBS.contains(&s.name.as_str())).collect();
    let thread_scope = Arc::new(tools::ThreadScope::none());
    let on = skills.clone();
    let scope = tools::Scope::new(journal.clone(), today, skills.clone(), Some(thread_scope.clone())).suggests_only().with_web(agent.online()).with_reader(agent.clone());
    // The job's own frame: the skills it is given, and nothing about
    // changing my journal, which its tools can't (docs/areas/prompts.md).
    let system = super::answers::character(&Ready { skills, ..ready.clone() }, super::answers::Role::Job);
    let context = [recalled];
    let log = thread.as_ref().map(|(_, day, _)| DayLog::parse(day));
    let turns = conversation(ready, job, late, &before, thread.as_ref().zip(log.as_ref()).map(|((date, _, i), log)| (date.as_str(), &log.entries[*i])));
    // The skills the job likely needs come with it, as with a request
    // (`answers::picked`): in the pod's five days to 2026-11-29 every job
    // read two to four with read_skill, a round each morning for each.
    let mut turns = turns;
    let asked = super::answers::skill_questions(&on);
    let questions: Vec<super::google::YesNo<'_>> = asked.iter().map(|(skill, question)| super::google::YesNo { question, yes: &skill.description, no: super::answers::NOT_THIS_SKILL }).collect();
    let rated = agent.decide_all(ready, "pick", &job.text, &questions, &scope.journal_id(), &scope.item()).await;
    let picks = super::answers::picked(asked.iter().map(|(skill, _)| *skill), rated.as_deref().unwrap_or_default());
    scope.load(&picks.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
    if let Some(mine) = turns.iter_mut().rfind(|t| !t.agent) {
        mine.text.push_str(&super::answers::with_skills(&picks));
    }
    let definitions = scope.definitions();
    let ask = Ask { system: &system, context: &context, messages: model::messages(&turns), tools: &definitions, max_tokens: 16_000, effort: "medium", answer_now: false, long_cache: false, once: false };
    let answer = agent.ask(ready, JOB, ask, |_| {}, &scope).await.map_err(|failure| failure.0)?;
    let answer = super::answers::replies(&answer).join("\n");
    let answer = answer.trim();
    // Nothing to post, as the job allowed: quiet, not a failure.
    let answer = if answer == super::answers::NO_REPLY { "" } else { answer };
    // Its links to notes, as a reply's (`tools::note_links`).
    Ok((tools::note_links(journal, "", answer, None), thread_scope.proposed()))
}

/// How far back a repeating job is told what it posted, and the most posts.
const BEFORE_DAYS: u64 = 14;
const BEFORE_MOST: usize = 14;
/// The most characters of each.
const BEFORE_START: usize = 300;

/// What a repeating job posted on the days before `today`, the newest
/// first: each post's day and how it starts. Given to the run with the
/// job (the developer, 2026-11-30: the morning lesson, told to avoid the
/// last two weeks' subjects, searched my journal for its own posts each
/// morning, 37,500 characters of them, a sixth of what one answer may
/// read). A job run once has none.
fn posted_before(journal: &PodJournal, id: &str, job: &Reminder, today: chrono::NaiveDate) -> io::Result<Vec<(String, String)>> {
    let mut found = Vec::new();
    if job.repeat.is_none() {
        return Ok(found);
    }
    for back in 1..=BEFORE_DAYS {
        let Some(day) = today.checked_sub_days(chrono::Days::new(back)) else { break };
        let day = day.format("%Y-%m-%d").to_string();
        let Some((bytes, _)) = journal.store.read(&format!("{day}.md"))? else { continue };
        let mut posts = posts_of(&String::from_utf8_lossy(&bytes), id, job);
        posts.reverse();
        found.extend(posts.into_iter().map(|start| (day.clone(), start)));
        if found.len() >= BEFORE_MOST {
            found.truncate(BEFORE_MOST);
            break;
        }
    }
    Ok(found)
}

/// How each of the job's posts in the day `text` starts, in the day's
/// order: the agent `id`'s entries marked as a job's and headed as this
/// job's are (`with_post`), without that heading, on one line.
fn posts_of(text: &str, id: &str, job: &Reminder) -> Vec<String> {
    let heading = format!("**{}**", heading(&job.text));
    DayLog::parse(text)
        .entries
        .iter()
        .filter(|e| requests::author(&e.rest) == Some(id) && e.rest.split_whitespace().any(|word| word == JOB))
        .filter_map(|e| {
            let (head, answer) = e.body.trim_start().split_once('\n')?;
            if !head.starts_with(&heading) {
                return None;
            }
            let line = answer.split_whitespace().collect::<Vec<_>>().join(" ");
            let start: String = line.chars().take(BEFORE_START).collect();
            Some(if start.len() < line.len() { format!("{start}…") } else { start }).filter(|s| !s.is_empty())
        })
        .collect()
}

/// The job as a conversation: the thread it was asked in (its posts, mine
/// and the agent's), then the job, due now, as my last turn; or due at
/// `late` and run late (no device of mine woke a private pod at its time).
fn conversation(ready: &Ready, job: &Reminder, late: Option<NaiveDateTime>, before: &[(String, String)], thread: Option<(&str, &Entry)>) -> Vec<Turn> {
    let now = Local::now();
    let when = now.format("%A, %B %-d, %Y");
    let time = now.format("%H:%M");
    let repeats = job.repeat.map(|r| format!(" (it repeats {}; this is one run)", r.words())).unwrap_or_default();
    let due = match late {
        Some(at) if at.date() == now.date_naive() => format!("was due at {}, and runs late, now", at.format("%H:%M")),
        Some(at) => format!("was due on {}, and runs late, now", at.format("%A, %B %-d at %H:%M")),
        None => "is due now".to_owned(),
    };
    let ask = format!(
        "It's {time} on {when}. The job you took on {due}{repeats}: “{task}”.\n\
         \n\
         Do it now, with your skills, and give me what you found as your answer, short and to the point. It's posted for me as it is: don't say you'll do it, and don't ask me anything first. Your tools here only read: you can't post, mark, change my text, or add reminders or jobs. To delete something on today, suggest it with propose_delete, when you have it: I confirm it.",
        task = job.text,
    );
    let ask = if before.is_empty() {
        ask
    } else {
        let posts: Vec<String> = before.iter().map(|(day, start)| format!("- {day}: {start}")).collect();
        format!("{ask}\n\nWhat you posted for this job on earlier days, the newest first, each one's start only:\n{}\nThey are here so that you don't say the same again: don't search my journal for them.", posts.join("\n"))
    };
    let mut turns: Vec<Turn> = Vec::new();
    if let Some((date, entry)) = thread {
        let intro = format!("Earlier, in my thread of {date} at {created}, you took on a job for later. The thread:", created = entry.created);
        let posts = std::iter::once((entry.rest.as_str(), entry.body.as_str())).chain(entry.replies.iter().map(|r| (r.rest.as_str(), r.body.as_str())));
        for (rest, body) in posts {
            let body = body.trim();
            if body.is_empty() {
                continue;
            }
            let agent = requests::author(rest) == Some(ready.id.as_str());
            match turns.last_mut() {
                Some(last) if last.agent == agent => {
                    last.text.push_str("\n\n");
                    last.text.push_str(body);
                }
                _ => turns.push(Turn { agent, text: body.to_owned() }),
            }
        }
        if turns.first().is_none_or(|t| t.agent) {
            turns.insert(0, Turn { agent: false, text: String::new() });
        }
        turns[0].text = format!("{intro}\n\n{}", turns[0].text).trim_end().to_owned();
    }
    match turns.last_mut() {
        Some(last) if !last.agent => {
            last.text.push_str("\n\n");
            last.text.push_str(&ask);
        }
        _ => turns.push(Turn { agent: false, text: ask }),
    }
    turns
}

/// Posts a job's `answer` on `today`: as a reply in its thread when that is
/// on today (`in_thread`), else as the agent's entry with a link back to the thread.
/// `late`: what it says of a run late.
#[allow(clippy::too_many_arguments)]
fn post(journal: &PodJournal, today: &str, id: &str, name: &str, job: &Reminder, answer: &str, late: Option<&str>, in_thread: bool) -> io::Result<()> {
    let path = format!("{today}.md");
    let rest = format!("{} {JOB}", requests::by_new(id, name));
    for _ in 0..5 {
        let (text, expect) = match journal.store.read(&path)? {
            Some((bytes, rev)) => (String::from_utf8_lossy(&bytes).into_owned(), Expect::Rev(rev)),
            None => (String::new(), Expect::New),
        };
        let after = with_post(&text, today, &Local::now().format("%H:%M").to_string(), &rest, job, answer, late, in_thread);
        let Some(after) = after else { return Ok(()) };
        match journal.store.put(&path, after.as_bytes(), expect, None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => {
                println!("Posted the job “{}” on {today}", job.text);
                return Ok(());
            }
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other(format!("{path} kept changing")))
}

/// `text` (the day `today`) with the job's answer in: a reply at the end of
/// its thread if that is on today and `in_thread`, else an entry at the end
/// of the log. `late`, what it says of a run late, comes first in italics.
#[allow(clippy::too_many_arguments)]
pub fn with_post(text: &str, today: &str, stamp: &str, rest: &str, job: &Reminder, answer: &str, late: Option<&str>, in_thread: bool) -> Option<String> {
    let late_answer;
    let answer = match late {
        Some(late) => {
            late_answer = format!("_{late}_\n\n{answer}");
            late_answer.as_str()
        }
        None => answer,
    };
    let link = job.link.as_ref();
    if in_thread
        && let Some(link) = link.filter(|l| l.date == today)
        && let Some(anchor) = &link.anchor
        && let Some(i) = DayLog::parse(text).entries.iter().position(|e| e.created == anchor.replace('T', " "))
    {
        return daylog::append_reply_to(text, i, stamp, rest, &requests::reply_text(answer));
    }
    let back = link.map(|l| {
        let target = match &l.anchor {
            Some(anchor) => format!("{}.md#{anchor}", l.date),
            None => daylinks::day_target(&l.date),
        };
        format!(" ([context]({target}))")
    });
    let body = format!("**{}**{}\n\n{answer}", heading(&job.text), back.unwrap_or_default());
    daylog::append_entry_by(text, stamp, rest, &requests::reply_text(&body)).map(|added| format!("{text}{added}"))
}

/// The most characters of a job's words heading its post.
const HEADING_MOST: usize = 60;

/// What heads a job's post: its words' first sentence, without its full
/// stop, cut at a word with "…" past `HEADING_MOST`. The whole instruction
/// stays in the jobs list; posted at every run it buried the answer (the
/// developer's finding, 2026-11-11: the morning lesson opened with its
/// five sentences of instructions each morning).
fn heading(words: &str) -> String {
    let words = words.trim();
    let end = words.char_indices().find(|&(i, c)| matches!(c, '.' | '!' | '?' | '。') && words[i + c.len_utf8()..].chars().next().is_none_or(char::is_whitespace)).map_or(words.len(), |(i, _)| i);
    let first = words[..end].trim();
    if first.chars().count() <= HEADING_MOST {
        return first.to_owned();
    }
    let mut out = String::new();
    for word in first.split_whitespace() {
        if out.chars().count() + word.chars().count() + 1 > HEADING_MOST {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    format!("{}…", out.trim_end_matches([',', ';', ':']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, reminders::TIME).unwrap()
    }

    #[test]
    fn a_jobs_post_is_headed_by_its_first_sentence() {
        // The developer's morning lesson, 2026-11-11.
        assert_eq!(heading("Post a 10-minute morning lesson. Pick a random note (list_notes, read_note), then teach something. Under 700 words."), "Post a 10-minute morning lesson");
        assert_eq!(heading("Check the S&P"), "Check the S&P");
        assert_eq!(heading("Check whether the S&P 500 fell 1.5% or more since yesterday's close and tell me why"), "Check whether the S&P 500 fell 1.5% or more since…");
        assert_eq!(heading("지수 확인. 자세히."), "지수 확인");
    }

    #[test]
    fn a_job_is_due_once_for_its_time() {
        let text = "- [ ] 2026-11-06 23:35 Check the S&P\n- [ ] 2026-11-07 09:00 Later\n- [x] 2026-11-06 08:00 Done\n";
        let (due, note) = due(text, &BTreeSet::new(), at("2026-11-06 23:40"));
        assert_eq!(due.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Check the S&P"]);
        // Noted: not again, even if the list couldn't be written.
        let (again, note) = super::due(text, &note, at("2026-11-06 23:41"));
        assert!(again.is_empty() && note.len() == 1);
        // Gone from the list (ticked): the note lets go of it.
        let (_, note) = super::due("- [x] 2026-11-06 23:35 Check the S&P\n", &note, at("2026-11-06 23:42"));
        assert!(note.is_empty());
    }

    #[test]
    fn a_job_runs_for_its_latest_time_and_a_repeating_one_not_too_late() {
        let now = at("2026-11-21 08:00");
        // No repeat: its own time, however late.
        let once = job("- [ ] 2026-11-18 09:00 Book the dentist");
        assert_eq!(latest_time(&once, now), Some(at("2026-11-18 09:00")));
        assert!(!too_late(&once, at("2026-11-18 09:00"), now));
        // Every day at 09:00, missed for days: only yesterday's runs, and
        // that is 23 hours late, so not at all.
        let daily = job("- [ ] 2026-11-18 09:00 every day Check the S&P");
        assert_eq!(latest_time(&daily, now), Some(at("2026-11-20 09:00")));
        assert!(too_late(&daily, at("2026-11-20 09:00"), now));
        // At 20:00 it's 11 hours late: it runs.
        assert_eq!(latest_time(&daily, at("2026-11-21 20:00")), Some(at("2026-11-21 09:00")));
        assert!(!too_late(&daily, at("2026-11-21 09:00"), at("2026-11-21 20:00")));
    }

    #[test]
    fn a_late_run_says_when_it_was_due() {
        assert_eq!(late_words(at("2026-11-21 09:00"), at("2026-11-21 09:10")), None);
        assert_eq!(late_words(at("2026-11-21 09:00"), at("2026-11-21 11:32")).as_deref(), Some("Late: due 09:00, run at 11:32."));
        assert_eq!(late_words(at("2026-11-20 23:35"), at("2026-11-21 07:02")).as_deref(), Some("Late: due Nov 20, 23:35, run at 07:02."));
        let j = job("- [ ] 2026-11-21 09:00 Weather");
        let after = with_post("", "2026-11-21", "11:32", "by a1 job", &j, "Sunny.", Some("Late: due 09:00, run at 11:32."), true).unwrap();
        assert!(after.contains("**Weather**\n\n_Late: due 09:00, run at 11:32._\n\nSunny."), "{after}");
    }

    #[test]
    fn a_run_cut_runs_again_once_and_not_a_third_time() {
        let dir = tempfile::tempdir().unwrap();
        let run = ToRun { job: job("- [ ] 2026-11-21 09:00 every day Check the S&P ([context](../2026-11-20.md#19:39))"), at: at("2026-11-21 09:00"), tries: 1 };
        note_begun(dir.path(), &run).unwrap();
        // The next start: begun once, so once more, as it was.
        let again = cut_runs(dir.path()).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].job.text.as_str(), again[0].job.repeat, again[0].at, again[0].tries), ("Check the S&P", run.job.repeat, run.at, 1));
        assert_eq!(again[0].job.link, run.job.link);
        // Cut again: the start after lets it go.
        note_begun(dir.path(), &ToRun { tries: 2, ..again[0].clone() }).unwrap();
        assert!(cut_runs(dir.path()).unwrap().is_empty());
        assert!(!dir.path().join(RUNNING).exists());
        // A run that ends is no longer noted.
        note_begun(dir.path(), &run).unwrap();
        note_ended(dir.path(), &run.job).unwrap();
        assert!(cut_runs(dir.path()).unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_wake_is_told_what_was_taken_up_and_what_posted() {
        let board = Board::default();
        // No routine: nothing to wait for.
        assert!(board.wake(Duration::from_secs(5)).await.finished);
        board.live.store(true, Ordering::Relaxed);
        let board = Arc::new(board);
        let routine = tokio::spawn({
            let board = board.clone();
            async move {
                board.now.notified().await;
                let numbers = board.begin(&["Check the S&P".into(), "Weather".into()]);
                tokio::time::sleep(Duration::from_millis(50)).await;
                board.end(numbers[0], false);
                board.end(numbers[1], true);
            }
        });
        let woken = board.wake(Duration::from_secs(5)).await;
        routine.await.unwrap();
        assert!(woken.finished, "{woken:?}");
        assert_eq!(woken.taken, ["Check the S&P", "Weather"]);
        assert_eq!(woken.posted, ["Weather"]);
        // Nothing due: the next look ends the wait, with nothing taken.
        let routine = tokio::spawn({
            let board = board.clone();
            async move {
                board.now.notified().await;
                board.begin(&[]);
            }
        });
        let woken = board.wake(Duration::from_secs(5)).await;
        routine.await.unwrap();
        assert!(woken.finished && woken.taken.is_empty(), "{woken:?}");
        // A routine that doesn't look in time: not finished.
        let woken = board.wake(Duration::from_millis(50)).await;
        assert!(!woken.finished);
    }

    fn job(line: &str) -> Reminder {
        reminders::parse_line(line, 1).unwrap()
    }

    #[test]
    fn the_answer_goes_in_its_thread_on_today_else_on_today_with_a_link() {
        let day = "<!-- entry 19:39 -->\n// after the open, check the S&P\n<!-- reply 19:40 by a1 \"Iris\" -->\nI'll check at 23:35.\n<!-- entry 20:00 -->\nOther\n";
        let j = job("- [ ] 2026-11-06 23:35 Check the S&P ([context](../2026-11-06.md#19:39))");
        let after = with_post(day, "2026-11-06", "23:36", "by a1 \"Iris\" job", &j, "Down 1.2%.", None, true).unwrap();
        assert_eq!(
            after,
            "<!-- entry 19:39 -->\n// after the open, check the S&P\n<!-- reply 19:40 by a1 \"Iris\" -->\nI'll check at 23:35.\n<!-- reply 23:36 by a1 \"Iris\" job -->\nDown 1.2%.\n<!-- entry 20:00 -->\nOther\n"
        );
        // Asked on an earlier day: an entry on today, linked to the thread.
        let after = with_post("<!-- entry 08:00 -->\nMorning\n", "2026-11-07", "09:01", "by a1 \"Iris\" job", &j, "Up 0.4%.", None, true).unwrap();
        assert!(after.ends_with("<!-- entry 09:01 by a1 \"Iris\" job -->\n**Check the S&P** ([context](2026-11-06.md#19:39))\n\nUp 0.4%.\n"), "{after}");
        // No link: an entry, without one.
        let after = with_post("", "2026-11-07", "09:01", "by a1 job", &job("- [ ] 2026-11-07 09:00 Weather"), "Sunny.", None, true).unwrap();
        assert!(after.contains("**Weather**\n\nSunny."), "{after}");
    }

    #[test]
    fn a_repeating_job_is_told_how_its_earlier_posts_start() {
        let j = job("- [ ] 2026-11-30 07:30 every day Post a morning lesson. Pick a note, then teach. ([context](../2026-11-10.md#22:17))");
        let lesson = format!("**Note: Latency numbers**\n\n{}", "Tail latency in a fan-out. ".repeat(20));
        let day = with_post("<!-- entry 08:00 -->\nMorning\n", "2026-11-29", "07:31", "by a1 \"Ada\" job", &j, &lesson, None, true).unwrap();
        // Another job's post, and another agent's, aren't this job's.
        let other = job("- [ ] 2026-11-30 07:20 every day Check the S&P ([context](../2026-11-10.md#22:30))");
        let day = with_post(&day, "2026-11-29", "07:40", "by a1 \"Ada\" job", &other, "Down 1.2%.", None, true).unwrap();
        let day = with_post(&day, "2026-11-29", "07:41", "by a2 \"Iris\" job", &j, "Not mine.", None, true).unwrap();
        let posts = posts_of(&day, "a1", &j);
        assert_eq!(posts.len(), 1, "{posts:?}");
        // Without its heading, on one line, cut short.
        assert!(posts[0].starts_with("**Note: Latency numbers** Tail latency in a fan-out. Tail") && posts[0].ends_with('…'), "{posts:?}");
        assert_eq!(posts[0].chars().count(), BEFORE_START + 1);
        // In the run's words, after the job; none, nothing is said.
        let ready = Ready { id: "a1".into(), name: "Ada".into(), model: "m".into(), chat_model: "m".into(), decision_model: None, skills: Vec::new(), off: Vec::new(), character: None, keys: Default::default() };
        let turns = conversation(&ready, &j, None, &[("2026-11-29".into(), posts[0].clone())], None);
        assert!(turns[0].text.contains("on earlier days, the newest first, each one's start only:\n- 2026-11-29: **Note: Latency numbers** Tail"), "{}", turns[0].text);
        assert!(!conversation(&ready, &j, None, &[], None)[0].text.contains("earlier days"));
    }

    #[test]
    fn the_thread_then_the_job_go_to_the_model() {
        let ready = Ready { id: "a1".into(), name: "Iris".into(), model: "m".into(), chat_model: "m".into(), decision_model: None, skills: Vec::new(), off: Vec::new(), character: None, keys: Default::default() };
        let day = "<!-- entry 19:39 -->\n// after the open, check the S&P\n<!-- reply 19:40 by a1 \"Iris\" -->\nI'll check at 23:35.\n";
        let log = DayLog::parse(day);
        let j = job("- [ ] 2026-11-06 23:35 every weekday Check the S&P ([context](../2026-11-06.md#19:39))");
        let turns = conversation(&ready, &j, None, &[], Some(("2026-11-06", &log.entries[0])));
        assert_eq!(turns.iter().map(|t| t.agent).collect::<Vec<_>>(), [false, true, false]);
        assert!(turns[0].text.starts_with("Earlier, in my thread of 2026-11-06 at 19:39") && turns[0].text.ends_with("// after the open, check the S&P"));
        assert!(turns[2].text.contains("“Check the S&P”") && turns[2].text.contains("repeats every weekday"), "{}", turns[2].text);
        // No thread: the job alone.
        assert_eq!(conversation(&ready, &j, None, &[], None).len(), 1);
    }
}
