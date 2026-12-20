//! Measures search by words against what my notes hold (`search::quality`):
//! each log a note's document links asked for by the note's title, on an index of the logs' own words alone and on one with the notes'
//! words too.
//!
//!     cargo run --release -p todayd-core --example search_quality -- <journal> [depth]
//!
//! Reads the journal; writes only two indexes in a temporary folder.

use std::path::Path;

use todayd_core::search::{
    SearchIndex,
    links::Links,
    quality::{Report, measure},
};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(root) = args.next() else {
        eprintln!("usage: search_quality <journal> [depth]");
        std::process::exit(2);
    };
    let depth: usize = args.next().and_then(|d| d.parse().ok()).unwrap_or(20);
    let root = Path::new(&root).canonicalize().expect("the journal's folder");
    let tmp = tempfile::tempdir().expect("a temporary folder");
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let links = Links::read(&root);
    let logs = links.all().count();
    println!("{logs} logs linked by notes; the first {depth} results read, by words alone, by the note's title\n");
    for (name, plain) in [("the logs' own words", true), ("with the notes' words", false)] {
        let index = SearchIndex::open(&tmp.path().join(if plain { "plain" } else { "linked" }), &root).expect("an index");
        let index = if plain { index.without_links() } else { index };
        index.catch_up().expect("the days indexed");
        let report = measure(&index, &links, &today, depth).expect("searched");
        say(name, &report, depth);
        if plain {
            missed(&report);
        }
        println!();
    }
}

fn say(what: &str, report: &Report, depth: usize) {
    let n = report.asked.len();
    if n == 0 {
        println!("  {what}: nothing to ask");
        return;
    }
    let pct = |k: usize| 100.0 * report.within(k) as f64 / n as f64;
    println!("  {what}: {n} asked; first {:.0}%, in 5 {:.0}%, in {depth} {:.0}%; mean 1/rank {:.2}", pct(1), pct(5), pct(depth), report.mean_reciprocal_rank());
}

/// The notes whose logs search missed most, the worst first.
fn missed(report: &Report) {
    let mut by_note: std::collections::BTreeMap<&str, (usize, usize)> = std::collections::BTreeMap::new();
    for a in &report.asked {
        let n = by_note.entry(&a.note).or_default();
        n.1 += 1;
        if a.rank.is_none() {
            n.0 += 1;
        }
    }
    let mut worst: Vec<(&str, (usize, usize))> = by_note.into_iter().filter(|(_, (missed, _))| *missed > 0).collect();
    worst.sort_by(|a, b| b.1.0.cmp(&a.1.0));
    for (note, (missed, of)) in worst.into_iter().take(8) {
        println!("      {missed} of {of} not found: {note}");
    }
}
