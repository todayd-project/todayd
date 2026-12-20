//! Logs proposed each night (epic proposals; `todayd_core::proposals`).
//!
//! Once a day has ended, its threads are matched to my notes by the
//! router's own judgement (`confirm`: the reasoning model, each note by
//! its summary and contents) and what matches is listed in the journal's
//! `.todayd/proposals.json`, a row a thread and a note with one line on
//! how the log bears on the note. No note's file is written: a row waits
//! for me, kept (`keep`: the log goes into the note's New with its line),
//! dropped (`drop`: a wrong match, told to the note's line) or left, and
//! gone after a week.
//!
//! The pod runs only while a device has it open or wakes it, so "each
//! night" is its first look after the day turned, and a day it slept
//! through is matched at its next start, up to a week back
//! (`CATCH_UP_DAYS`), the oldest first, one a look.
//!
//! A day is matched once, whole threads: not a thread kept out of
//! routing, one a workflow was planned in, a note that has the log
//! already or was made or changed from that thread by the agent, or a note I
//! dropped or took it out of before. And only against
//! the working set (`todayd_core::proposals::working_set`): the notes I
//! touched in the last 30 days, a hundred at most, not the archives.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, Mutex},
};

use chrono::NaiveDate;
use todayd_core::{
    journal, notes,
    proposals::{working_set, Proposal, Proposals, Seen, PATH, TIME, WORKING_DAYS},
    settings,
};

use super::{active_notes, add_new_line, confirm, log_decision, note_plan, shortlist, threads, Decision, Matched, RouteNote, State, Thread, QUIET, SHORTLIST_FROM, STATE, WRITER};
use crate::{
    agent::Agent,
    server::PodJournal,
    store::{Expect, Put},
};

/// The pairs I dropped (a thread and a note), in the journal's pod data:
/// never proposed again. Those of days no longer matched are pruned.
const DROPPED: &str = "notes-proposals-dropped.json";

/// How far back a day missed is still matched: the pod runs only while a
/// device has it open or wakes it, so the day that ended may be days old
/// by its next start (the developer, 2026-12-02: "the pod can be
/// inactive"). Only days after the last one matched: a journal's first
/// night matches yesterday alone, not a week of days at once.
const CATCH_UP_DAYS: u64 = 7;

/// The day to match now, if one is due: the oldest of the last
/// `CATCH_UP_DAYS` ended days that comes after the last day matched and
/// wasn't found to have nothing to ask (`skip`); yesterday alone for a
/// journal never matched.
fn due_day(done: &Proposals, ended: NaiveDate, skip: impl Fn(&str) -> bool) -> Option<NaiveDate> {
    let last = done.days.iter().max();
    (0..CATCH_UP_DAYS)
        .rev()
        .filter_map(|back| ended.checked_sub_days(chrono::Days::new(back)))
        .filter(|day| last.is_some() || *day == ended)
        .find(|day| {
            let day = day.format("%Y-%m-%d").to_string();
            last.is_none_or(|last| day > *last) && !skip(&day)
        })
}

/// When each log in a note's New was first seen there, by note and target
/// (`YYYY-MM-DD`), in the journal's pod data: what `sweep_new` counts a
/// week from.
const NEW_SEEN: &str = "notes-new-seen.json";

/// The day each journal's News were last swept: once a day is enough.
static SWEPT: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// A log left in a note's New a week goes from it, whoever put it there,
/// as a log proposed and left a week does (the developer, 2026-12-03:
/// "their behavior should be the same": mine by →N and the agent's alike
/// disappear after a week). It stays in its day, and →N brings it back; an
/// update to a merged log is skipped, its log still the note's. Counted
/// from the day the pod first saw the row (when it was put there isn't in
/// the file), so the rows there when this was built have a week from then.
/// Not a correction to the note's matching: time passed, nobody said it
/// was wrong (`summaries::dropped`).
fn sweep_new(journal: &PodJournal, notes: &[RouteNote], today: NaiveDate) -> io::Result<()> {
    let path = journal.data_dir().join(NEW_SEEN);
    let mut seen: BTreeMap<String, BTreeMap<String, String>> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = seen.clone();
    seen.retain(|name, _| notes.iter().any(|t| t.name == *name));
    let today_s = today.format("%Y-%m-%d").to_string();
    for t in notes {
        let file = notes::path(&t.name);
        let Some((bytes, _)) = journal.store.read(&file)? else { continue };
        let rows = notes::new_items(&String::from_utf8_lossy(&bytes));
        let of = seen.entry(t.name.clone()).or_default();
        of.retain(|target, _| rows.iter().any(|r| r.target == *target));
        let old: Vec<String> = rows
            .iter()
            .filter(|r| {
                let since = of.entry(r.target.clone()).or_insert_with(|| today_s.clone());
                journal::parse_date(since).is_ok_and(|day| (today - day).num_days() >= todayd_core::proposals::KEEP_DAYS)
            })
            .map(|r| r.target.clone())
            .collect();
        if old.is_empty() {
            continue;
        }
        crate::agent::summaries::dropped(journal, &t.name, &old);
        for _ in 0..5 {
            let Some((bytes, rev)) = journal.store.read(&file)? else { break };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let after = old.iter().fold(text.clone(), |text, target| notes::without_new(&text, target).unwrap_or(text));
            if after == text {
                break;
            }
            match journal.store.put(&file, after.as_bytes(), Expect::Rev(rev), None, WRITER)? {
                Put::Stored(_) | Put::Merged(_) => break,
                Put::Moved(_) | Put::BaseMissing(_) => continue,
            }
        }
        of.retain(|target, _| !old.contains(target));
    }
    seen.retain(|_, of| !of.is_empty());
    if seen != before {
        journal::atomic_write(&path, &serde_json::to_vec(&seen).map_err(io::Error::other)?)?;
    }
    Ok(())
}

/// The nights a day's matching is tried again when every call to the
/// model failed, before it is given up on.
const MOST_TRIES: u32 = 3;

/// Failed tries of a day's matching, by journal and day.
static TRIES: Mutex<BTreeMap<(String, String), u32>> = Mutex::new(BTreeMap::new());

/// The days that had nothing to put to the model (no notes, no day, no
/// thread to ask about), by journal: remembered here and not in the
/// journal's file, which is written only for a day the model was asked
/// about. A journal I don't keep notes in is never written for this; a
/// pod started again looks once more, at no call.
static NOTHING: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

fn nothing_to_ask(journal: &PodJournal, day: &str) {
    NOTHING.lock().unwrap_or_else(|e| e.into_inner()).insert((journal.id().to_owned(), day.to_owned()));
}

fn read(journal: &PodJournal) -> io::Result<(Proposals, Option<u64>)> {
    Ok(match journal.store.read(PATH)? {
        Some((bytes, rev)) => (Proposals::parse(&bytes), Some(rev)),
        None => (Proposals::default(), None),
    })
}

/// Changes the journal's proposals: read, changed, and written at the rev
/// read, again if another write came between. Nothing is written when
/// `change` leaves them as they were. Gives what `change` answered.
fn change<T>(journal: &PodJournal, change: impl Fn(&mut Proposals) -> T) -> io::Result<T> {
    for _ in 0..5 {
        let (before, rev) = read(journal)?;
        let mut after = before.clone();
        let answer = change(&mut after);
        if after == before {
            return Ok(answer);
        }
        match journal.store.put(PATH, &after.to_json(), rev.map_or(Expect::New, Expect::Rev), None, WRITER)? {
            Put::Stored(_) | Put::Merged(_) => return Ok(answer),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Err(io::Error::other("The proposals kept changing under the write"))
}

fn dropped(journal: &PodJournal) -> BTreeSet<(String, String)> {
    std::fs::read(journal.data_dir().join(DROPPED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The journal's today and the day that just ended.
fn days(journal: &PodJournal) -> io::Result<(NaiveDate, NaiveDate)> {
    let today = journal::parse_date(&journal::today(settings::read(journal.journal.root()).day_start)).map_err(|e| io::Error::other(e.message))?;
    Ok((today, today.pred_opt().unwrap_or(today)))
}

/// Each active note's file name with the logs it has (`notes::linked_or_proposed`),
/// and the day threads the agent made or changed its document from (`changes::day_threads`).
/// Not a note that is a copy of a file kept elsewhere (`Meta::source`, the
/// project's docs mirrored into my journal): it is written again whole
/// when that file changes, so a log put in its New would be lost, and nothing
/// is proposed to it (the developer's first morning, 2026-12-02: two of
/// twelve proposals were for such copies, each doubling one for a note of
/// my own).
pub(super) fn held(journal: &PodJournal, notes: &[RouteNote]) -> io::Result<BTreeMap<String, Vec<String>>> {
    let mut held = BTreeMap::new();
    for t in notes {
        if let Some((bytes, _)) = journal.store.read(&notes::path(&t.name))? {
            let text = String::from_utf8_lossy(&bytes);
            if notes::meta(&text).source.is_none() {
                let mut logs = notes::linked_or_proposed(&text);
                // And a thread the agent changed the document from, which the document doesn't link.
                for target in crate::agent::changes::day_threads(journal, &t.name) {
                    if !logs.contains(&target) {
                        logs.push(target);
                    }
                }
                held.insert(t.name.clone(), logs);
            }
        }
    }
    Ok(held)
}

/// The working set among the notes of `held` (active, mine): those I
/// touched since `WORKING_DAYS` before `today`, read from their files as
/// the app's Recent reads them (the document's `updated` day, its thread's
/// last comment, the latest log put in its New).
pub(super) fn working(journal: &PodJournal, held: &BTreeMap<String, Vec<String>>, today: NaiveDate) -> io::Result<BTreeSet<String>> {
    let mut seen = Vec::new();
    for name in held.keys() {
        let Some((bytes, _)) = journal.store.read(&notes::path(name))? else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let comment = journal.store.read(&notes::threads_path(name))?.and_then(|(b, _)| todayd_core::proposals::last_comment(&String::from_utf8_lossy(&b)));
        let log = notes::new_items(&text).iter().filter_map(|l| l.target.get(..10).map(str::to_owned)).max();
        seen.push(Seen { name: name.clone(), title: name.clone(), updated: notes::meta(&text).updated, comment, log, ..Seen::default() });
    }
    let since = today - chrono::Days::new(WORKING_DAYS as u64);
    Ok(working_set(seen, &since.format("%Y-%m-%d").to_string()).into_iter().collect())
}

/// The night's look: the rows that have waited a week go, and those with
/// nothing left to wait for; then, once, the day that ended is matched.
pub(super) async fn look(agent: &Arc<Agent>, journal: &Arc<PodJournal>) -> io::Result<()> {
    let (today, yesterday) = days(journal)?;
    // Once a day, and at the pod's start: the logs left in a note's New a week go.
    let today_s = today.format("%Y-%m-%d").to_string();
    if SWEPT.lock().unwrap_or_else(|e| e.into_inner()).get(journal.id()) != Some(&today_s) {
        let j = journal.clone();
        tokio::task::spawn_blocking(move || sweep_new(&j, &active_notes(&j)?, today)).await.map_err(io::Error::other)??;
        SWEPT.lock().unwrap_or_else(|e| e.into_inner()).insert(journal.id().to_owned(), today_s);
    }
    let (now, _) = read(journal)?;
    // One day a look, the oldest missed first: the next look takes the next.
    let nothing = |day: &str| NOTHING.lock().unwrap_or_else(|e| e.into_inner()).contains(&(journal.id().to_owned(), day.to_owned()));
    let pick = if agent.ready()?.is_some() { due_day(&now, yesterday, nothing) } else { None };
    let due = pick.is_some();
    if now.rows.is_empty() && !due {
        return Ok(());
    }
    let ended = pick.unwrap_or(yesterday);
    let day = ended.format("%Y-%m-%d").to_string();
    let j = journal.clone();
    let (notes, held, set) = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let notes = active_notes(&j)?;
        let held = held(&j, &notes)?;
        let set = working(&j, &held, today)?;
        Ok((notes, held, set))
    })
    .await
    .map_err(io::Error::other)??;
    // A row whose note is gone or archived, or whose log the note has by
    // now (I pressed →N meanwhile), waits for nothing.
    let settle = |p: &mut Proposals| p.settle(today, |r| held.get(&r.note).is_none_or(|logs| logs.contains(&r.thread)));
    if !due {
        return change(journal, settle);
    }
    eprintln!("todayd: matching {day} in {}: {} of {} notes are in the working set", journal.id(), set.len(), held.len());
    let day_file = if set.is_empty() { None } else { journal.store.read(&format!("{day}.md"))? };
    let Some((bytes, _)) = day_file else {
        nothing_to_ask(journal, &day);
        return change(journal, settle);
    };
    let all = threads(&String::from_utf8_lossy(&bytes), ended);
    // Still being written, minutes into the next day: at a later look.
    let at = chrono::Local::now().naive_local();
    if ended == yesterday && all.iter().any(|t| at - t.last < QUIET) {
        return change(journal, settle);
    }
    let planned = crate::agent::workflows::planned_threads(journal);
    let mut gone = dropped(journal);
    let kept = gone.len();
    gone.retain(|(thread, _)| thread.get(..10).is_some_and(|d| (ended - journal::parse_date(d).unwrap_or(ended)).num_days() < 14));
    if gone.len() != kept {
        journal::atomic_write(&journal.data_dir().join(DROPPED), &serde_json::to_vec(&gone).map_err(io::Error::other)?)?;
    }
    // What →N already judged of these threads: a note it put one in is
    // never proposed for it again, should I have taken it out.
    let routed = State::read(&journal.data_dir().join(STATE));
    let (mut rows, mut asked_any, mut failed) = (Vec::new(), 0, 0);
    let mut described: Option<Vec<Vec<f32>>> = None;
    for thread in all {
        if thread.notopics || planned.contains(&thread.target) {
            continue;
        }
        let was_routed = |name: &str| routed.threads.get(&thread.target).is_some_and(|seen| seen.routed.iter().any(|n| n == name));
        let mut ask: Vec<&RouteNote> = notes
            .iter()
            .filter(|t| set.contains(&t.name) && held.get(&t.name).is_some_and(|logs| !logs.contains(&thread.target)))
            .filter(|t| !gone.contains(&(thread.target.clone(), t.name.clone())) && !was_routed(&t.name))
            .filter(|t| !now.rows.iter().any(|r| r.thread == thread.target && r.note == t.name))
            .collect();
        if ask.len() > SHORTLIST_FROM {
            match shortlist(agent, &notes, &ask.iter().map(|t| t.name.clone()).collect::<Vec<_>>(), &thread, &mut described).await {
                Ok(list) => ask.retain(|t| list.contains(&t.name)),
                Err(e) => {
                    eprintln!("todayd: shortlisting a thread's notes for the night failed: {e}");
                    failed += 1;
                    asked_any += 1;
                    continue;
                }
            }
        }
        if ask.is_empty() {
            continue;
        }
        asked_any += 1;
        let judge: Vec<usize> = (0..thread.posts.len()).collect();
        let holding: Vec<&RouteNote> = notes.iter().filter(|t| held.get(&t.name).is_some_and(|logs| logs.contains(&thread.target))).collect();
        let names: Vec<String> = ask.iter().map(|t| t.name.clone()).collect();
        let verdict = match confirm(agent, journal, today, &thread, &ask, &judge, &holding).await {
            Ok(v) => v,
            Err(why) => {
                eprintln!("todayd: matching a thread to notes for the night failed: {why}");
                log_decision(journal, Decision { target: thread.target.clone(), by: "night", judged: judge.iter().map(|i| i + 1).collect(), asked: names, error: Some(why), ..Decision::default() });
                failed += 1;
                continue;
            }
        };
        let mut matched = Vec::new();
        for (name, posts, why) in &verdict.matched {
            matched.push(Matched { note: name.clone(), posts: posts.iter().map(|i| i + 1).collect(), why: why.clone() });
            // The line it gave; without one, why it matched.
            let line = verdict.lines.get(name).cloned().unwrap_or_else(|| notes::fit_line(why));
            rows.push((proposal(&thread, name, line, at.format(TIME).to_string()), verdict.plans.get(name).cloned().unwrap_or_default()));
        }
        log_decision(journal, Decision { target: thread.target.clone(), by: "night", judged: judge.iter().map(|i| i + 1).collect(), asked: names, matched, close: verdict.close, ..Decision::default() });
    }
    // The model away for every thread: the day is tried again, a few looks.
    let key = (journal.id().to_owned(), day.clone());
    if asked_any > 0 && failed == asked_any {
        let mut tries = TRIES.lock().unwrap_or_else(|e| e.into_inner());
        let n = tries.entry(key.clone()).or_insert(0);
        *n += 1;
        if *n < MOST_TRIES {
            drop(tries);
            return change(journal, settle);
        }
    }
    TRIES.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
    if asked_any == 0 {
        nothing_to_ask(journal, &day);
        return change(journal, settle);
    }
    for (row, plan) in &rows {
        // How it would be merged, should I keep it (`note_plan`: its card's "would …").
        if let Err(e) = note_plan(journal, &row.note, &row.thread, plan) {
            eprintln!("todayd: could not keep a proposed log's plan: {e}");
        }
    }
    change(journal, |p| {
        settle(p);
        for (row, _) in &rows {
            p.add(row.clone());
        }
        p.note_done(&day);
    })
}

fn proposal(thread: &Thread, note: &str, line: String, proposed: String) -> Proposal {
    Proposal { thread: thread.target.clone(), note: note.to_owned(), words: thread.label.clone(), line, proposed }
}

/// I kept the log proposed for `note` from `thread`: the log goes
/// into the note's New with its line, as one the agent's matching found.
/// `false` when no such proposal waits (kept or dropped on another device).
pub fn keep(journal: &PodJournal, note: &str, thread: &str) -> io::Result<bool> {
    let Some(row) = read(journal)?.0.rows.into_iter().find(|r| r.note == note && r.thread == thread) else { return Ok(false) };
    crate::agent::summaries::matched(journal, note, thread);
    add_new_line(journal, note, &row.words, thread, &row.line)?;
    // Its merge may leave it out: the matching chose it, not I.
    super::update_merged(journal, note, |m| {
        m.proposed.insert(thread.to_owned());
    })?;
    change(journal, |p| p.take(note, thread).is_some())?;
    Ok(true)
}

/// I dropped the log proposed for `note` from `thread`: a wrong
/// match, told to the note's line, and never proposed again.
pub fn drop_row(journal: &PodJournal, note: &str, thread: &str) -> io::Result<bool> {
    let Some(row) = change(journal, |p| p.take(note, thread))? else { return Ok(false) };
    let mut gone = dropped(journal);
    gone.insert((thread.to_owned(), note.to_owned()));
    journal::atomic_write(&journal.data_dir().join(DROPPED), &serde_json::to_vec(&gone).map_err(io::Error::other)?)?;
    crate::agent::summaries::wrong(journal, note, thread, &row.words);
    // Its plan was kept for a merge that won't come.
    super::update_merged(journal, note, |m| {
        m.plans.remove(thread);
        m.proposed.remove(thread);
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_missed_is_caught_up_a_week_back_after_the_last_one_matched() {
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        let due = |done: &[&str], ended: &str, skip: &[&str]| {
            let mut p = Proposals::default();
            for d in done {
                p.note_done(d);
            }
            due_day(&p, day(ended), |d| skip.contains(&d)).map(|d| d.format("%Y-%m-%d").to_string())
        };
        // Never matched: yesterday alone, not the week before it.
        assert_eq!(due(&[], "2026-12-02", &[]).as_deref(), Some("2026-12-02"));
        // Matched yesterday: nothing due.
        assert_eq!(due(&["2026-12-01", "2026-12-02"], "2026-12-02", &[]), None);
        // The pod slept through three days: the oldest first, then the next.
        assert_eq!(due(&["2026-12-01"], "2026-12-04", &[]).as_deref(), Some("2026-12-02"));
        assert_eq!(due(&["2026-12-01", "2026-12-02"], "2026-12-04", &[]).as_deref(), Some("2026-12-03"));
        // A day with nothing to ask is passed over.
        assert_eq!(due(&["2026-12-01"], "2026-12-04", &["2026-12-02"]).as_deref(), Some("2026-12-03"));
        // Away a month: the last seven days, no further back.
        assert_eq!(due(&["2026-11-01"], "2026-12-04", &[]).as_deref(), Some("2026-11-28"));
    }
}
