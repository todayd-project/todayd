//! A journal's own records (`epics/beta-credits.md`, CRED-8): its usage,
//! and its prompts where it is set to keep them, kept in the journal
//! itself so they go wherever it goes (the developer, 2026-11-27: a pod
//! deleted and replaced while testing took My Journal's usage with it).
//!
//! Today's are written in the pod's data, a folder per journal in
//! `agent/today/` (`usage.jsonl`, and prompts.rs's file), kept with the
//! pod's other files. A finished day, and at a session's end the day so
//! far, goes into the journal as a part written once, named by its first
//! line's time: `.todayd/usage/<day>/<time>.jsonl` (packed with its month,
//! synced to every device) and `.todayd/prompts/<day>/<time>.jsonl` (kept
//! apart in the store and out of a sandbox's folder, synced to computers
//! only, `DAYS` days). A call for no journal (a key's check) stays in the
//! pod's `agent/usage.jsonl`.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use super::Agent;
use crate::{server::PodJournal, store::{Expect, Put}};

/// Today's records, a folder per journal, in the agent's folder of the pod's data.
pub const TODAY: &str = "today";
/// Today's usage of a journal, in its folder of `TODAY`.
pub const USAGE_TODAY: &str = "usage.jsonl";
/// Where a journal keeps its usage.
pub const USAGE: &str = ".todayd/usage/";
use todayd_core::sync::paths::PROMPTS;

/// Who writes the parts, as the store keeps it.
const WRITER: &str = "agent";
/// How often finished days are put into the journal and the setting read.
const EVERY: Duration = Duration::from_secs(600);

/// Today's usage file of `journal` in the agent's folder `dir`.
pub fn usage_today(dir: &Path, journal: &str) -> PathBuf {
    dir.join(TODAY).join(journal).join(USAGE_TODAY)
}

/// Once, the records of before CRED-8 in the agent's folder `dir`: each
/// line of the pod's `usage.jsonl` that is a journal's goes to that
/// journal's today's, to go into it as parts; the prompts log of then,
/// the pod's and of every journal together, is deleted (the developer,
/// 2026-11-27: no journal keeps its prompts until set to).
pub fn convert_once(dir: &Path) -> io::Result<()> {
    let old = dir.join("prompts");
    if old.is_dir() {
        fs::remove_dir_all(&old)?;
    }
    let path = dir.join(super::USAGE);
    let Ok(text) = fs::read_to_string(&path) else { return Ok(()) };
    let mut theirs: BTreeMap<String, String> = BTreeMap::new();
    let mut mine = String::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match serde_json::from_str::<serde_json::Value>(line).ok().and_then(|v| v["journal"].as_str().filter(|j| !j.is_empty()).map(str::to_owned)) {
            Some(journal) => {
                let lines = theirs.entry(journal).or_default();
                lines.push_str(line);
                lines.push('\n');
            }
            None => {
                mine.push_str(line);
                mine.push('\n');
            }
        }
    }
    if theirs.is_empty() {
        return Ok(());
    }
    for (journal, lines) in &theirs {
        let today = usage_today(dir, journal);
        fs::create_dir_all(today.parent().expect("in a folder"))?;
        let mut all = fs::read_to_string(&today).unwrap_or_default();
        all.insert_str(0, lines);
        todayd_core::journal::atomic_write(&today, all.as_bytes())?;
    }
    todayd_core::journal::atomic_write(&path, mine.as_bytes())?;
    eprintln!("The usage of {} journals moved to their own records", theirs.len());
    Ok(())
}

/// Every file of the prompts log, oldest first: the parts in each journal
/// under `journals` (`<journal>/.todayd/prompts/<day>/`), then those in
/// the pod's `data`, cut or today's. For `replay-draft`.
pub fn prompt_files(data: &Path, journals: &Path) -> Vec<PathBuf> {
    let files = |dir: PathBuf| -> Vec<PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    let mut kept: Vec<(String, PathBuf)> = Vec::new();
    for journal in files(journals.to_owned()) {
        for day in files(journal.join(PROMPTS)) {
            for part in files(day.clone()).into_iter().filter(|p| p.extension().is_some_and(|x| x == "jsonl")) {
                let key = format!("{}/{}", day.file_name().unwrap_or_default().to_string_lossy(), part.file_name().unwrap_or_default().to_string_lossy());
                kept.push((key, part));
            }
        }
    }
    for journal in files(data.join("agent").join(TODAY)) {
        for (day, time, part) in super::prompts::cut_parts(journal.parent().expect("in today"), &journal.file_name().unwrap_or_default().to_string_lossy()) {
            kept.push((format!("{day}/{time}.jsonl"), part));
        }
        let today = journal.join(super::prompts::TODAY);
        if today.exists() {
            kept.push(("9999".into(), today));
        }
    }
    kept.sort();
    kept.into_iter().map(|(_, p)| p).collect()
}

/// The journals with today's records in the agent's folder `dir`.
pub fn with_today(dir: &Path) -> Vec<String> {
    fs::read_dir(dir.join(TODAY)).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

/// The journal's day as a part's path has it, from a line's `time`
/// (`2026-11-27 09:30:05`): the day and `09-30-05`.
fn day_and_time(time: &str) -> Option<(&str, String)> {
    (time.len() >= 19).then(|| (&time[..10], time[11..19].replace(':', "-")))
}

/// Every usage line of the journal at `root` from day `from` on: its
/// parts, then today's from `today` (the pod's data). Read from the
/// folder: a usage part is text, in it like a day.
pub fn usage_lines(root: &Path, today: &Path, from: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut days: Vec<PathBuf> = fs::read_dir(root.join(USAGE)).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(|d| d >= from)).map(|e| e.path()).collect();
    days.sort();
    for day in days {
        let mut parts: Vec<PathBuf> = fs::read_dir(&day).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect();
        parts.sort();
        for part in parts {
            if let Ok(text) = fs::read_to_string(&part) {
                lines.extend(text.lines().map(str::to_owned));
            }
        }
    }
    if let Ok(text) = fs::read_to_string(today) {
        lines.extend(text.lines().map(str::to_owned));
    }
    lines
}

/// Puts `bytes` into the journal as the part `<folder><day>/<time>.jsonl`,
/// under another name if that is taken by other bytes. Its path.
fn put_part(journal: &PodJournal, folder: &str, day: &str, time: &str, bytes: &[u8]) -> io::Result<String> {
    for n in 0.. {
        let path = if n == 0 { format!("{folder}{day}/{time}.jsonl") } else { format!("{folder}{day}/{time}-{n}.jsonl") };
        match journal.store.put(&path, bytes, Expect::New, None, WRITER)? {
            Put::Stored(_) => return Ok(path),
            _ => continue,
        }
    }
    unreachable!("some name is free")
}

/// Puts what the pod's data holds for `journal` into it as parts: a day
/// before today's, and today's too when `all` (a session's end, or its
/// start, for what an earlier one left). Blocks.
pub fn flush(agent: &Agent, journal: &PodJournal, all: bool) -> io::Result<()> {
    let id = journal.id();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    // The usage, under the lock its lines are added with.
    {
        let _guard = agent.lock.lock().unwrap();
        let path = usage_today(&agent.dir, id);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let mut days: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut left = String::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let time = serde_json::from_str::<serde_json::Value>(line).ok().and_then(|v| v["time"].as_str().map(str::to_owned)).unwrap_or_default();
            match day_and_time(&time) {
                Some((day, at)) if all || day < today.as_str() => {
                    let (_, part) = days.entry(day.to_owned()).or_insert_with(|| (at, String::new()));
                    part.push_str(line);
                    part.push('\n');
                }
                Some(_) => {
                    left.push_str(line);
                    left.push('\n');
                }
                // A line with no time can't be put on a day: it goes.
                None => {}
            }
        }
        for (day, (time, part)) in &days {
            put_part(journal, USAGE, day, time, part.as_bytes())?;
        }
        if !days.is_empty() {
            if left.is_empty() {
                fs::remove_file(&path)?;
            } else {
                todayd_core::journal::atomic_write(&path, left.as_bytes())?;
            }
        }
    }
    // The prompts, if it keeps them: today's cut at an end, then every cut part put in.
    if all && agent.prompts.keeps(id) {
        agent.prompts.cut(Some(id));
    }
    for (day, time, part) in super::prompts::cut_parts(&agent.dir.join(TODAY), id) {
        let bytes = fs::read(&part)?;
        let put = put_part(journal, PROMPTS, &day, &time, &bytes)?;
        eprintln!("prompts kept in {put} of {}: {} bytes", journal.info().name, bytes.len());
        fs::remove_file(&part)?;
    }
    Ok(())
}

/// Reads the journal's `keep_prompts` and acts on it: the prompts kept
/// from now on, or none and its parts deleted; the parts older than the
/// days kept deleted.
pub fn look(agent: &Agent, journal: &PodJournal) -> io::Result<()> {
    let keeps = todayd_core::settings::read(journal.journal.root()).keep_prompts && agent.prompts.days() > 0;
    agent.prompts.set_keeping(journal.id(), keeps);
    let first = if keeps { (chrono::Local::now().date_naive() - chrono::Days::new(u64::from(agent.prompts.days() - 1))).format("%Y-%m-%d").to_string() } else { "9999".into() };
    for file in journal.store.list()?.files.into_iter().filter(|f| !f.deleted && f.path.starts_with(PROMPTS)) {
        let day = file.path[PROMPTS.len()..].split('/').next().unwrap_or_default();
        if day < first.as_str() {
            journal.store.delete(&file.path, file.rev, WRITER)?;
        }
    }
    Ok(())
}

/// A journal's records kept, while the pod runs: at its start what an
/// earlier session left goes in, then every `EVERY` the setting is read
/// and finished days go in. A session's end puts the rest in (`Pod::end`).
pub async fn keep(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    agent.journal_at(journal.id(), journal.journal.root());
    {
        // The pod's data is all here by now (a sandbox's is read back before its journals start).
        let a = agent.clone();
        let converted = tokio::task::spawn_blocking(move || {
            let _guard = a.lock.lock().unwrap();
            convert_once(&a.dir)
        })
        .await;
        if let Ok(Err(e)) = converted {
            eprintln!("Could not move the usage to the journals' own records: {e}");
        }
    }
    let mut all = true;
    loop {
        let (a, j) = (agent.clone(), journal.clone());
        let done = tokio::task::spawn_blocking(move || look(&a, &j).and_then(|()| flush(&a, &j, all))).await;
        match done {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("Could not keep the records of {}: {e}", journal.id()),
            Err(e) => eprintln!("The records of {} failed: {e}", journal.id()),
        }
        all = false;
        tokio::time::sleep(EVERY).await;
    }
}
