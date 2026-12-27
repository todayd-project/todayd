//! The open journal's search index (docs/epics/search.md, SRCH-4): opened,
//! and caught up with the day files, in the background when the journal
//! opens. It lives in the app's cache folder by the journal's key, never in
//! the journal, and is rebuilt there whenever it is missing or unusable.
//!
//! With a pod that has a model, also search by meaning
//! (docs/epics/done/search-by-meaning.md): this computer's copy of the pod's
//! vectors, beside the index, brought up to date in the background, and a
//! query embedded by the pod. In a local journal with search by meaning
//! switched on, the vectors and the query's are this computer's own
//! (meaning.rs). Without either, search is by words only.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use todayd_core::{
    search::Only,
    attest::measure::{self, ms},
    journal::{self, Result},
    search::{
        self, Found, Kind, Located, Query, SearchIndex, Span, meaning,
        more::{self, ArticleFound, FactFound, PlanFound, ReminderFound, NoteFound},
    },
    settings,
    sync::state,
};

use crate::AppState;

/// The journal whose index is open or opening, and the index once open;
/// its vectors once copied from the pod, and when they last were.
struct Slot {
    root: PathBuf,
    index: Option<Arc<SearchIndex>>,
    vectors: Option<Arc<meaning::Vectors>>,
    copied: Option<Instant>,
    copying: bool,
    /// When the pod last failed to embed a query: for `MEANING_OFF`, no
    /// search waits on it again (offline, the pod down, no model). Not a
    /// query that only took long (`Asked::Slow`).
    failed: Option<Instant>,
}

/// After the pod failed to embed a query, how long searches go by words
/// alone without asking it: a pod that refused or couldn't be reached would
/// only fail again.
const MEANING_OFF: Duration = Duration::from_secs(30);

/// How long a copy of the vectors is taken as current before a search by
/// meaning brings it up to date again (in the background).
const COPY_EVERY: Duration = Duration::from_secs(30);
/// The results found by meaning alone a search shows, at most (2026-11-07,
/// the developer: tighter, after loose ones filled the list on the phone).
const MAX_RELATED: usize = 3;
/// How long a search waits for the pod to embed its query. The view shows
/// the words at once and mixes the meaning in when it comes, so a long wait
/// costs nothing: the pod embeds one piece at a time, and a query behind a
/// full piece of a journal's own embedding waits up to 18 s
/// (docs/epics/private-pod-memory.md, PM-18; it was 2 s, and a miss turned
/// meaning off for `MEANING_OFF`). Under the pod's own 20 s for a model
/// that was asleep, plus the embedding.
const QUERY_WAIT: Duration = Duration::from_secs(20);
/// The client's own limit for the same, past `QUERY_WAIT`, so a query
/// that is only slow is ended here as `Asked::Slow`, not as the pod being
/// out of reach (which a private pod's session also takes as a doubt).
const QUERY_WAIT_CLIENT: Duration = Duration::from_secs(30);
/// The most notes' sections and reminders a search gives, each: the view
/// shows the first few and "more" (TOP-7).
const MAX_MORE: usize = 20;

#[derive(Default)]
pub(crate) struct Search(Mutex<Option<Slot>>);

/// Opens the index of the journal at `root` in the background, in place of
/// the one open. The same journal's is kept (a journal is opened twice on
/// start in development).
pub(crate) fn open(app: &AppHandle, root: &Path) {
    let search = app.state::<Search>();
    let mut slot = search.0.lock().unwrap();
    if slot.as_ref().is_some_and(|slot| slot.root == root) {
        return;
    }
    *slot = None;
    let dir = match app.path().app_cache_dir() {
        Ok(cache) => cache.join("search").join(state::key(root)),
        Err(e) => return eprintln!("todayd: no cache folder for the search index: {e}"),
    };
    *slot = Some(Slot { root: root.to_owned(), index: None, vectors: None, copied: None, copying: false, failed: None });
    copy_vectors(app, root, &mut slot);
    let app = app.clone();
    let root = root.to_owned();
    std::thread::spawn(move || {
        let index = match SearchIndex::open(&dir, &root) {
            Ok(index) => Arc::new(index),
            Err(e) => return eprintln!("todayd: could not open the search index: {}", e.message),
        };
        // In place before catching up, so a search during a first build
        // shows what is there so far.
        match app.state::<Search>().0.lock().unwrap().as_mut() {
            Some(slot) if slot.root == root => slot.index = Some(index.clone()),
            _ => return,
        }
        if let Err(e) = index.catch_up() {
            eprintln!("todayd: could not bring the search index up to date: {}", e.message);
        }
        // The search view, if open, stops saying it is getting ready.
        let _ = app.emit("search-ready", ());
    });
}

/// Brings this computer's copy of the pod's vectors up to date in the
/// background, unless it is already under way or was done lately.
fn copy_vectors(app: &AppHandle, root: &Path, slot: &mut Option<Slot>) {
    let Some(s) = slot.as_mut().filter(|s| s.root == root) else { return };
    if s.copying || s.copied.is_some_and(|at| at.elapsed() < COPY_EVERY) {
        return;
    }
    s.copying = true;
    let (app, root) = (app.clone(), root.to_owned());
    tauri::async_runtime::spawn(async move {
        let copied = match (crate::pod::client_of(&app, &root).await, app.path().app_cache_dir()) {
            (Some(client), Ok(cache)) => {
                let dir = cache.join("vectors").join(state::key(&root));
                meaning::mirror(&client, &dir, &root).await.unwrap_or_else(|e| {
                    eprintln!("todayd: could not copy the pod's vectors: {}", e.message);
                    None
                })
            }
            _ => None,
        };
        if let Some(s) = app.state::<Search>().0.lock().unwrap().as_mut().filter(|s| s.root == root) {
            s.copying = false;
            s.copied = Some(Instant::now());
            if copied.is_some() {
                s.vectors = copied;
            }
        }
    });
}

/// Closes the open journal's index.
pub(crate) fn close(app: &AppHandle) {
    *app.state::<Search>().0.lock().unwrap() = None;
}

/// The open journal's index, once open.
fn open_index(state: &AppState, open: &Search) -> Result<(journal::Journal, Option<Arc<SearchIndex>>)> {
    let journal = state.journal()?;
    let index = open.0.lock().unwrap().as_ref().filter(|slot| slot.root == journal.root()).and_then(|slot| slot.index.clone());
    Ok((journal, index))
}

/// Whether the open journal's index is built: false while it opens or
/// builds for the first time (the `search-ready` event follows).
#[tauri::command(async)]
pub(crate) fn search_ready(state: State<AppState>, open: State<Search>) -> Result<bool> {
    Ok(open_index(&state, &open)?.1.is_some_and(|index| index.ready()))
}

/// How many words the search box suggests.
const WORDS_SUGGESTED: usize = 6;

/// The words I am likely to type next in the search box, for its text so
/// far (`SearchIndex::hints`): mine, those that go with the words already
/// typed first, then those searched before. Suggested under the box, no
/// search run.
#[tauri::command(async)]
pub(crate) fn search_hints(app: AppHandle, state: State<AppState>, open: State<Search>, typed: &str) -> Result<Vec<String>> {
    let (journal, index) = open_index(&state, &open)?;
    let Some(index) = index else { return Ok(Vec::new()) };
    let today = journal::today(settings::read(journal.root()).day_start);
    let searched = search::recent::list(&crate::config_dir(&app)?);
    index.hints(typed, &searched, &today, WORDS_SUGGESTED)
}

#[derive(Serialize)]
pub(crate) struct Results {
    /// False while the index is still being built: `found` may miss days.
    ready: bool,
    found: Vec<Found>,
    /// Notes' sections and reminders with the words (TOP-7), shown over
    /// and under the days' results.
    notes: Vec<NoteFound>,
    reminders: Vec<ReminderFound>,
    /// Rows of the weeks' plans with the words (docs/areas/plan.md), shown after the reminders.
    plans: Vec<PlanFound>,
    /// Facts I had the agent memorize (memory.rs, `FACTS`) with every
    /// word, shown first; with all kinds only.
    facts: Vec<FactFound>,
    /// The articles kept from the web with the words (epic `reader.md`),
    /// one row each: a kind of their own, shown after my own writing.
    articles: Vec<ArticleFound>,
    /// The time said in the query, if read as one: the chip over the results.
    when: Option<Said>,
    /// The query's words, without the time said: what `search_locate`
    /// highlights in an opened result.
    words: String,
    /// Whether the query reads as a question or a phrase, not a word or
    /// two looked up (`Query::asks`): the page asks the agent for an
    /// answer only then. Said by the search by words; false elsewhere.
    asks: bool,
}

#[derive(Serialize)]
pub(crate) struct Said {
    /// The phrase as typed (`last march`).
    phrase: String,
    /// The days it covers (`March 2026`).
    days: String,
}

/// The best `limit` entries and sections with every word of `query` (the
/// last word also as the start of a word, unless the query ends in a
/// space), with their snippets and where they match in the file. With
/// `dates`, a phrase that names a time (`last march`, `지난주`) limits
/// them to its days instead of being searched as words. The index catches
/// up with the day files first (a few ms), so what was just saved, synced
/// or edited in another editor is found; not during a first build, which
/// is under way. `only`: one kind of result (days, notes, reminders, or
/// entries holding a link or an image), or all; with links or images and
/// nothing typed, the latest entries holding one.
#[tauri::command(async)]
pub(crate) fn search(app: AppHandle, state: State<AppState>, open: State<Search>, query: &str, dates: bool, limit: usize, only: Option<Only>) -> Result<Results> {
    let (journal, index) = open_index(&state, &open)?;
    let Some(index) = index else {
        return Ok(Results { ready: false, found: Vec::new(), notes: Vec::new(), reminders: Vec::new(), plans: Vec::new(), facts: Vec::new(), articles: Vec::new(), when: None, words: query.to_owned(), asks: false });
    };
    let ready = index.ready();
    if ready {
        index.catch_up()?;
    }
    let settings = settings::read(journal.root());
    let today = journal::today(settings.day_start);
    // The articles with nothing typed: the latest, those waiting first.
    if only == Some(Only::Articles) && query.trim().is_empty() {
        return Ok(Results { ready, found: Vec::new(), notes: Vec::new(), reminders: Vec::new(), plans: Vec::new(), facts: Vec::new(), articles: more::latest_articles(journal.root(), MAX_MORE), when: None, words: String::new(), asks: false });
    }
    if let Some(kind) = only.filter(|_| Only::holds(only) && query.trim().is_empty()) {
        return Ok(Results { ready, found: search::latest(journal.root(), kind, &today, limit), notes: Vec::new(), reminders: Vec::new(), plans: Vec::new(), facts: Vec::new(), articles: Vec::new(), when: None, words: String::new(), asks: false });
    }
    let parsed = if dates { Query::with_dates(query, journal::parse_date(&today)?, settings.week_start) } else { Query::parse(query) };
    let hits = if Only::days(only) { index.search(&parsed, &today, fetched(limit, only))? } else { Vec::new() };
    let when = parsed.when.as_ref().map(|when| Said { phrase: query[when.phrase.clone()].to_owned(), days: when.label() });
    let words = parsed.when.as_ref().map_or_else(|| query.to_owned(), |when| Query::without(query, when));
    let (notes, reminders, facts, articles) = beyond_days(&index, &parsed, only, crate::twelve_hour(&app))?;
    let plans = plans_found(&index, &parsed, only, &today);
    let found = search::holding(journal.root(), search::show(journal.root(), &hits, &parsed, &today), only, limit);
    Ok(Results { ready, found, notes, reminders, plans, facts, articles, when, words, asks: search::Query::asks(query) })
}

/// `search`, mixed with search by meaning: the words (without a time
/// said) embedded by the pod, compared with this computer's copy of the
/// vectors, the two lists merged by rank; a result with none of the words
/// is `related`. In a local journal the model is this computer's, if it is
/// switched on (`meaning::query`). Words only, as `search`, when the journal
/// has neither, the pod no model, or the query can't be embedded in time
/// (`meaning` false).
#[tauri::command]
pub(crate) async fn search_meaning(app: AppHandle, state: State<'_, AppState>, open: State<'_, Search>, query: String, dates: bool, limit: usize, only: Option<Only>) -> Result<Meant> {
    let (journal, index) = open_index(&state, &open)?;
    let root = journal.root().to_owned();
    let vectors = {
        let mut slot = open.0.lock().unwrap();
        copy_vectors(&app, &root, &mut slot);
        slot.as_ref().filter(|s| !s.failed.is_some_and(|at| at.elapsed() < MEANING_OFF)).and_then(|s| s.vectors.clone())
    };
    let Some(index) = index else {
        return Ok(Meant { results: Results { ready: false, found: Vec::new(), notes: Vec::new(), reminders: Vec::new(), plans: Vec::new(), facts: Vec::new(), articles: Vec::new(), when: None, words: query, asks: false }, meaning: false });
    };
    let ready = index.ready();
    if ready {
        index.catch_up()?;
    }
    let settings = settings::read(&root);
    let today = journal::today(settings.day_start);
    let parsed = if dates { Query::with_dates(&query, journal::parse_date(&today)?, settings.week_start) } else { Query::parse(&query) };
    if !Only::days(only) {
        // Notes or reminders alone: by words, as `search` (notes by
        // meaning come with the days' query to the pod).
        let (notes, reminders, facts, articles) = beyond_days(&index, &parsed, only, crate::twelve_hour(&app))?;
        let plans = plans_found(&index, &parsed, only, &today);
        let when = parsed.when.as_ref().map(|when| Said { phrase: query[when.phrase.clone()].to_owned(), days: when.label() });
        let words = parsed.when.as_ref().map_or_else(|| query.clone(), |when| Query::without(&query, when));
        return Ok(Meant { results: Results { ready, found: Vec::new(), notes, reminders, plans, facts, articles, when, words, asks: false }, meaning: false });
    }
    let limit_shown = limit;
    let limit = fetched(limit, only);
    let began = Instant::now();
    let words_hits = index.search(&parsed, &today, limit)?;
    let when = parsed.when.as_ref().map(|when| Said { phrase: query[when.phrase.clone()].to_owned(), days: when.label() });
    let words = parsed.when.as_ref().map_or_else(|| query.clone(), |when| Query::without(&query, when));
    let words_took = began.elapsed();
    let client = crate::pod::client_of(&app, &root).await;
    let client_took = began.elapsed() - words_took;
    // The pod's part of a search, if it was asked: how long its answer took.
    let mut pod_took = None;
    // A local journal with search by meaning on: this computer's own model
    // embeds the query, and the vectors are those it keeps (meaning.rs).
    let here = if crate::local::is_local(&app, &root) && !words.trim().is_empty() { crate::meaning::query(&app, &root, words.trim(), MAX_MORE).await } else { None };
    let meant = match (here, vectors, client) {
        (Some((vectors, vector, notes)), ..) => Some((vectors.search(&vector, &today, parsed.when.as_ref(), limit)?, notes)),
        (None, Some(vectors), Some(client)) if !words.trim().is_empty() => match timed(&mut pod_took, in_time(QUERY_WAIT, client.embed_query(words.trim(), QUERY_WAIT_CLIENT))).await {
            Asked::Got(q) if q.model == vectors.profile.id => Some((vectors.search(&q.vector, &today, parsed.when.as_ref(), limit)?, q.notes)),
            Asked::Got(_) => None,
            Asked::Slow => {
                eprintln!("todayd: the pod didn't embed a search within {} s: by words this time", QUERY_WAIT.as_secs());
                None
            }
            Asked::Failed(e) => {
                eprintln!("todayd: no search by meaning for a while: {}", e.message);
                if let Some(s) = open.0.lock().unwrap().as_mut().filter(|s| s.root == root) {
                    s.failed = Some(Instant::now());
                }
                None
            }
        },
        _ => None,
    };
    let found = match &meant {
        Some((meant, _)) => meaning::show_mixed(&root, &meaning::mix(&words_hits, meant, limit, MAX_RELATED), &parsed, &today),
        None => search::show(&root, &words_hits, &parsed, &today),
    };
    let found = search::holding(&root, found, only, limit_shown);
    let (mut notes, reminders, facts, articles) = beyond_days(&index, &parsed, only, crate::twelve_hour(&app))?;
    let plans = plans_found(&index, &parsed, only, &today);
    if let Some((_, meant_notes)) = &meant
        && parsed.when.is_none()
        && Only::notes(only)
    {
        notes = more::with_meaning(&root, notes, meant_notes, &parsed, MAX_MORE, MAX_RELATED);
    }
    if let (Some(pod_took), Ok(dir)) = (pod_took, crate::config_dir(&app)) {
        measured(&dir, meant.is_some(), words_took, client_took, pod_took, began.elapsed());
    }
    Ok(Meant { results: Results { ready, found, notes, reminders, plans, facts, articles, when, words, asks: false }, meaning: meant.is_some() })
}

/// How long a search waits for its answer: one call to the conversation
/// model of a few sentences, about 2 s; past this the results stand alone.
const ANSWER_WAIT: Duration = Duration::from_secs(12);

/// The answer to `query` read by the pod's conversation model from the
/// results the search shows (`shown`, in their order, by where each is in
/// the journal: no text is sent), with links to those it was read from
/// (docs/epics/search-answers.md, ASK-4). `None` when they don't answer
/// it. In a journal with no pod, the error `no_pod`, at which the page only
/// offers the ask on today. When it can't be asked (offline, no key or credits, a wait
/// past `ANSWER_WAIT`), the error, whose words the search page says in the
/// answer's place; the results stand either way.
#[tauri::command]
pub(crate) async fn search_answer(app: AppHandle, state: State<'_, AppState>, query: String, shown: Vec<todayd_core::sync::api::Shown>) -> Result<Option<String>> {
    if query.trim().is_empty() || shown.is_empty() {
        return Ok(None);
    }
    let root = state.journal()?.root().to_owned();
    // A journal with no pod has no model of its own to read the results with: the page offers the ask on today, which the program picked for this computer answers, and says nothing of a pod.
    if !crate::pod::has_pod(&crate::config_dir(&app)?, &root) {
        return Err(journal::Error::new("no_pod", "This journal has no pod").into());
    }
    // Why it couldn't be asked is said in the answer's place (the developer, 2026-12-12: credits run out looked like no answer).
    let Some(client) = crate::pod::client_of(&app, &root).await else { return Err(journal::Error::new("unreachable", "The pod can't be reached").into()) };
    // The device's clock: what "latest" and "next week" are counted from.
    let ask = todayd_core::sync::api::SearchAsk { query: query.trim().to_owned(), now: chrono::Local::now().format("%Y-%m-%d %a %H:%M").to_string(), shown };
    match client.search_answer(&ask, ANSWER_WAIT).await {
        Ok(answer) => Ok(answer.answer),
        Err(e) => Err(e.into()),
    }
}

/// What came of asking the pod for something within a wait.
#[derive(Debug)]
enum Asked<T> {
    Got(T),
    /// The wait ran out: the pod is there, only busy (its own embedding of
    /// a journal ahead of the query). Asked again at the next search.
    Slow,
    /// It refused or couldn't be reached: offline, asleep, no model (`503`),
    /// the device's access gone.
    Failed(journal::Error),
}

/// `asking`'s answer, and in `took` how long it was waited for.
async fn timed<T>(took: &mut Option<Duration>, asking: impl std::future::Future<Output = T>) -> T {
    let began = Instant::now();
    let got = asking.await;
    *took = Some(began.elapsed());
    got
}

/// Keeps where a search by meaning's time went, with the private pod's
/// other measurements (`attest::measure`): the words on this computer, the
/// way to the pod (its session asked of the host again, past its 30 s), the
/// pod's answer (the query embedded), and the whole. Times only, never the
/// words searched.
fn measured(dir: &Path, meaning: bool, words: Duration, client: Duration, pod: Duration, total: Duration) {
    let fields = serde_json::json!({ "meaning": meaning, "words_ms": ms(words), "client_ms": ms(client), "pod_ms": ms(pod), "total_ms": ms(total) });
    let line = format!("a search by meaning in {} ms: the words {} ms, the way to the pod {} ms, its answer {} ms", ms(total), ms(words), ms(client), ms(pod));
    measure::record(dir, "search", fields, &line);
}

async fn in_time<T>(wait: Duration, asking: impl std::future::Future<Output = Result<T>>) -> Asked<T> {
    match tokio::time::timeout(wait, asking).await {
        Ok(Ok(got)) => Asked::Got(got),
        Ok(Err(e)) => Asked::Failed(e),
        Err(_) => Asked::Slow,
    }
}

/// The notes' sections, the reminders, the facts and the articles `query`
/// finds (TOP-7; epic `reader.md`), those `only` shows: the notes and the
/// articles in `index`, the reminders and the facts in their files.
fn beyond_days(index: &SearchIndex, query: &Query, only: Option<Only>, twelve: bool) -> Result<(Vec<NoteFound>, Vec<ReminderFound>, Vec<FactFound>, Vec<ArticleFound>)> {
    let root = index.root();
    let now = chrono::Local::now().naive_local();
    let notes = if Only::notes(only) { index.notes(query, MAX_MORE)? } else { Vec::new() };
    let reminders = if Only::reminders(only) { more::reminders(root, query, now, twelve, MAX_MORE) } else { Vec::new() };
    let facts = if only.is_none() { more::facts(root, query, false, MAX_MORE) } else { Vec::new() };
    // By words only: an article isn't embedded, so search by meaning leaves them as they are.
    let articles = if Only::articles(only) { index.articles(query, MAX_MORE)? } else { Vec::new() };
    Ok((notes, reminders, facts, articles))
}

/// The rows of the weeks' plans `query` finds, if `only` shows them: read from their files.
fn plans_found(index: &SearchIndex, query: &Query, only: Option<Only>, today: &str) -> Vec<PlanFound> {
    if Only::plan(only) { more::plans(index.root(), query, today, MAX_MORE) } else { Vec::new() }
}

/// How many days' results to ask the index for: more when they are then
/// limited to entries holding a link or an image, so `limit` are left.
fn fetched(limit: usize, only: Option<Only>) -> usize {
    if Only::holds(only) { (limit * 8).min(400) } else { limit }
}

#[derive(Serialize)]
pub(crate) struct Meant {
    #[serde(flatten)]
    results: Results,
    /// Search by meaning was mixed in.
    meaning: bool,
}

/// The days a typed date names (the day list's "Go to date"), when all of
/// `text` is one: `mar 14`, `last friday`, `2025-03`.
#[derive(Serialize)]
pub(crate) struct DateRange {
    from: String,
    to: String,
}

#[tauri::command]
pub(crate) fn read_date(state: State<AppState>, text: &str) -> Result<Option<DateRange>> {
    let settings = settings::read(state.journal()?.root());
    let today = journal::parse_date(&journal::today(settings.day_start))?;
    Ok(search::find_whole(text, today, settings.week_start).map(|when| DateRange { from: when.from.to_string(), to: when.to.to_string() }))
}

/// Where a result opened from search is in its day as the editor has it
/// (`text`), and where `query` matches in it, to scroll to and highlight.
#[tauri::command(async)]
pub(crate) fn search_locate(text: &str, kind: Kind, ordinal: u64, query: &str) -> Option<Located> {
    search::locate(text, kind, ordinal, &Query::parse(query))
}

/// Where `query` matches in `text`, a note's document opened from search
/// (TOP-7), to highlight.
#[tauri::command(async)]
pub(crate) fn search_spans(text: &str, query: &str) -> Vec<Span> {
    search::spans(text, &Query::parse(query))
}

/// This computer's recent searches, the newest first (SRCH-3).
#[tauri::command(async)]
pub(crate) fn recent_searches(app: AppHandle) -> Result<Vec<String>> {
    Ok(search::recent::list(&crate::config_dir(&app)?))
}

/// Remembers a search a result was opened from; resolves with them all.
#[tauri::command(async)]
pub(crate) fn record_search(app: AppHandle, query: &str) -> Result<Vec<String>> {
    Ok(search::recent::record(&crate::config_dir(&app)?, query)?)
}

/// Forgets one recent search; resolves with those left.
#[tauri::command(async)]
pub(crate) fn forget_search(app: AppHandle, query: &str) -> Result<Vec<String>> {
    Ok(search::recent::forget(&crate::config_dir(&app)?, query)?)
}

/// Forgets all the recent searches.
#[tauri::command(async)]
pub(crate) fn clear_searches(app: AppHandle) -> Result<()> {
    Ok(search::recent::clear(&crate::config_dir(&app)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PM-18: a query that only took long is not the pod failing; one that
    /// refused or couldn't reach the pod is, and turns meaning off a while.
    #[tokio::test]
    async fn a_wait_that_ran_out_is_slow_not_failed() {
        let wait = Duration::from_millis(20);
        assert!(matches!(in_time(wait, async { Ok(7) }).await, Asked::Got(7)));
        assert!(matches!(in_time(wait, std::future::pending::<Result<()>>()).await, Asked::Slow));
        let offline = async { Err::<(), _>(journal::Error::new("offline", "Could not reach the pod")) };
        assert!(matches!(in_time(wait, offline).await, Asked::Failed(e) if e.kind == "offline"));
        // The client's own limit is past the wait, so a slow pod ends here.
        assert!(QUERY_WAIT_CLIENT > QUERY_WAIT);
    }
}
