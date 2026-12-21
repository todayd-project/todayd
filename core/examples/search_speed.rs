//! Measures how long a search takes on a journal, step by step, as the
//! app's `search` command runs them (docs/epics/done/search.md, Decisions,
//! 2026-12-22): the catch-up before it, the days, their snippets, the
//! notes, the articles, the reminders and the facts.
//!
//!     cargo run --release -p todayd-core --example search_speed -- <journal> [query]...
//!
//! On a journal made by `gen_journal` (with notes and articles), with no
//! query given, it asks for that journal's planted words. Reads the
//! journal; writes only an index in a temporary folder. Each query is run
//! five times and the middle time said, in ms.

use std::{path::Path, time::Instant};

use todayd_core::search::{self, Query, SearchIndex, more};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(root) = args.next() else {
        eprintln!("usage: search_speed <journal> [query]...");
        std::process::exit(2);
    };
    let root = Path::new(&root).canonicalize().expect("the journal's folder");
    let mut queries: Vec<String> = args.collect();
    if queries.is_empty() {
        queries = ["dentist", "remember the dentist", "tantivy renovation", "renovaton", "the", "st", "dentist next week", "회의", "what did we say about the renovation"].map(String::from).to_vec();
    }
    let tmp = tempfile::tempdir().expect("a temporary folder");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let began = Instant::now();
    let index = SearchIndex::open(tmp.path(), &root).expect("an index");
    let files = index.catch_up().expect("the journal indexed");
    println!("indexed {files} files in {:.1} s", began.elapsed().as_secs_f64());
    let began = Instant::now();
    index.catch_up().expect("caught up");
    println!("a catch-up with nothing changed: {} ms\n", began.elapsed().as_millis());
    drop(index);
    let began = Instant::now();
    let index = SearchIndex::open(tmp.path(), &root).expect("the index again");
    index.catch_up().expect("caught up");
    println!("opened again and caught up: {} ms\n", began.elapsed().as_millis());
    println!("{:>8} {:>6} {:>8} {:>6} {:>9} {:>10} {:>6} {:>7}  query", "catch-up", "days", "snippets", "notes", "articles", "reminders", "facts", "whole");
    for typed in &queries {
        let query = Query::parse(typed);
        let mut runs: Vec<[f64; 8]> = Vec::new();
        for _ in 0..5 {
            let mut took = [0.0; 8];
            let whole = Instant::now();
            let mut at = 0;
            macro_rules! time {
                ($step:expr) => {{
                    let began = Instant::now();
                    let got = $step;
                    took[at] = began.elapsed().as_secs_f64() * 1000.0;
                    at += 1;
                    got
                }};
            }
            time!(index.catch_up().expect("caught up"));
            let hits = time!(index.search(&query, &today, 30).expect("searched"));
            time!(search::show(&root, &hits, &query, &today));
            time!(index.notes(&query, 20).expect("the notes searched"));
            time!(index.articles(&query, 20).expect("the articles searched"));
            time!(more::reminders(&root, &query, chrono::Local::now().naive_local(), false, 20));
            time!(more::facts(&root, &query, false, 20));
            took[at] = whole.elapsed().as_secs_f64() * 1000.0;
            runs.push(took);
        }
        let middle = |step: usize| {
            let mut times: Vec<f64> = runs.iter().map(|run| run[step]).collect();
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        println!("{:>8.1} {:>6.1} {:>8.1} {:>6.1} {:>9.1} {:>10.1} {:>6.1} {:>7.1}  {typed}", middle(0), middle(1), middle(2), middle(3), middle(4), middle(5), middle(6), middle(7));
    }
}
