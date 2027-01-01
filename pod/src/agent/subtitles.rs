//! Day subtitles on a schedule (the day-subtitle guide, `core/guides/day-subtitle.md`):
//! when a new day starts, each earlier day with a log and no subtitle gets
//! one, the latest first, written by the conversation model (the developer,
//! 2026-11-05), and with it its summary: a sentence or two, shown on
//! hovering the day in the list (the developer, 2026-11-06). Days missed
//! while the pod was down are caught up the same way. A day that has both
//! is never touched here; one with a subtitle and no summary gets its
//! summary only. Asked in a thread, the agent can give a day another
//! subtitle (`set_subtitle`).
//!
//! The day is given to the model whole, with the skill's instructions
//! but the paragraph about its tool (offered no tools, a model told of one
//! once wrote the call as text, and it became the subtitle: the
//! developer's finding, 2026-11-06), and its answer is the two words: no
//! tool round. An answer that isn't plain words is a failure, and a day
//! whose subtitle isn't plain words counts as having none, so it gets
//! another. The skill turned off, or no key, writes nothing; the journal's
//! day summaries hidden (`day_summaries` in its settings) changes nothing
//! here, as the agent's list of days reads them. The prompt,
//! the answer's reading and which days want one are the core's
//! (`todayd_core::subtitles`), which a local journal's routine shares.

use std::{collections::HashSet, io, sync::Arc, time::Duration};

use chrono::NaiveDate;
use todayd_core::{daylog::DayLog, journal, settings, subtitles as lines};

use super::{
    Agent, Ready,
    model::{self, Ask, Turn},
    tools,
};
use crate::server::PodJournal;

/// How often the pod looks for days without a subtitle: a new day is seen
/// within this.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
/// The skill's name, which turns it on and off.
pub const SKILL: &str = lines::SKILL;

/// Gives the journal's past days their subtitles, now and at every new day.
/// Runs until the pod stops or the journal is removed.
pub async fn write_subtitles(agent: Arc<Agent>, journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    // Days whose subtitle failed today: tried again tomorrow.
    let mut failed: (String, HashSet<NaiveDate>) = (String::new(), HashSet::new());
    loop {
        look(&agent, &journal, &mut failed).await;
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                // A change may be a day's first entry; the look is cheap.
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}

/// The earlier days with a log and no subtitle, the latest first.
fn missing(journal: &PodJournal, today: NaiveDate) -> io::Result<Vec<(NaiveDate, String)>> {
    let mut days = Vec::new();
    for item in std::fs::read_dir(journal.journal.root())? {
        let item = item?;
        let Some(date) = item.file_name().to_str().and_then(|n| n.strip_suffix(".md")).and_then(|d| journal::parse_date(d).ok()) else { continue };
        if date >= today || !item.file_type()?.is_file() {
            continue;
        }
        let Some((bytes, _)) = journal.store.read(&format!("{}.md", date.format("%Y-%m-%d")))? else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if lines::wanted(&DayLog::parse(&text)).is_some() {
            days.push((date, text));
        }
    }
    days.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    Ok(days)
}

async fn look(agent: &Arc<Agent>, journal: &Arc<PodJournal>, failed: &mut (String, HashSet<NaiveDate>)) {
    let Ok(Some(ready)) = agent.ready() else { return };
    if !ready.skills.iter().any(|s| s.name == SKILL) {
        return;
    }
    let today = journal::today(settings::read(journal.journal.root()).day_start);
    if failed.0 != today {
        *failed = (today.clone(), HashSet::new());
    }
    let Ok(today) = journal::parse_date(&today) else { return };
    let days = {
        let journal = journal.clone();
        match tokio::task::spawn_blocking(move || missing(&journal, today)).await {
            Ok(Ok(days)) => days,
            Ok(Err(e)) => return eprintln!("Could not look for days without a subtitle: {e}"),
            Err(e) => return eprintln!("Could not look for days without a subtitle: {e}"),
        }
    };
    let days: Vec<_> = days.into_iter().filter(|(d, _)| !failed.1.contains(d)).collect();
    for (date, text) in days {
        // A good subtitle stays: only its summary is added.
        let keep = lines::wanted(&DayLog::parse(&text)) == Some(true);
        match subtitle(agent, journal, &ready, today, date, &text).await {
            Ok((words, summary)) => {
                let (journal, w, s) = (journal.clone(), (!keep).then(|| words.clone()), summary.clone());
                match tokio::task::spawn_blocking(move || tools::subtitle::set_lines(&journal, date, w.as_deref(), Some(&s))).await {
                    Ok(Ok(_)) if keep => println!("Gave {date} its summary"),
                    Ok(Ok(_)) => println!("Gave {date} the subtitle “{words}”"),
                    Ok(Err(e)) => eprintln!("Could not write {date}'s subtitle: {e}"),
                    Err(e) => eprintln!("Could not write {date}'s subtitle: {e}"),
                }
            }
            Err(why) => {
                eprintln!("Could not make {date}'s subtitle: {why}");
                failed.1.insert(date);
            }
        }
    }
}

/// Asks the conversation model for `date`'s subtitle and summary, from its
/// file `text`.
async fn subtitle(agent: &Agent, journal: &Arc<PodJournal>, ready: &Ready, today: NaiveDate, date: NaiveDate, text: &str) -> Result<(String, String), String> {
    // The conversation model, with no tools: two words need none.
    let ready = Ready { model: ready.chat_model.clone(), ..ready.clone() };
    let ask_text = lines::request(date, text);
    let system = lines::system(&ready.name);
    let scope = tools::Scope::new(journal.clone(), today, Vec::new(), None).with_item(&date.format("%Y-%m-%d").to_string());
    let ask = Ask { system: &system, context: &[], messages: model::messages(&[Turn { agent: false, text: ask_text.clone() }]), tools: &[], max_tokens: 2_000, effort: "low", answer_now: false, long_cache: false, once: false };
    let answer = agent.ask(&ready, "subtitle", ask, |_| {}, &scope).await.map_err(|f| f.0)?;
    let why = match lines::two_lines(&answer) {
        Ok(found) => return Ok(found),
        Err(why) => why,
    };
    // Once more, told what was wrong.
    let turns = [Turn { agent: false, text: ask_text }, Turn { agent: true, text: answer }, Turn { agent: false, text: lines::again(&why) }];
    let ask = Ask { system: &system, context: &[], messages: model::messages(&turns), tools: &[], max_tokens: 2_000, effort: "low", answer_now: false, long_cache: false, once: false };
    let answer = agent.ask(&ready, "subtitle", ask, |_| {}, &scope).await.map_err(|f| f.0)?;
    lines::two_lines(&answer)
}
