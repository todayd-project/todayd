//! How well search finds what my notes say belongs together: every log a
//! note's document links is one I confirmed to be about that note's
//! subject, so the notes are a set of questions with known answers. Asked
//! by words alone, by the note's title: is each of its logs among the
//! first results? (Until epic links, a log was asked by its row's line in
//! New too; a proposal is no link now, and a link has no line.)
//!
//! Run on an index made `without_links`, it says how search did before
//! the notes' words were the logs' too, the number to beat when ranking,
//! recency or the words' forms change. Run on the journal's own index, a
//! title finds its logs by design, so only the gain is read from it.
//! Search by meaning isn't measured here: its vectors are the pod's.
//!
//! `cargo run --release -p todayd-core --example search_quality -- <journal>`

use super::{Kind, SearchIndex, links::Links, query::Query};
use crate::journal::Result;

/// One question: `query` should find `log`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub note: String,
    pub query: String,
    pub log: String,
    /// Its place among the results, from 1; `None` when it isn't in them.
    pub rank: Option<usize>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub asked: Vec<Asked>,
}

impl Report {
    /// How many were found among the first `k` results.
    pub fn within(&self, k: usize) -> usize {
        self.asked.iter().filter(|a| a.rank.is_some_and(|r| r <= k)).count()
    }

    /// The mean of 1/rank, 0 for one not found: 1.0 when every log is the first result.
    pub fn mean_reciprocal_rank(&self) -> f64 {
        if self.asked.is_empty() {
            return 0.0;
        }
        self.asked.iter().map(|a| a.rank.map_or(0.0, |r| 1.0 / r as f64)).sum::<f64>() / self.asked.len() as f64
    }
}

/// Asks `index` for every log `links` holds by its note's title, reading
/// the first `depth` results.
pub fn measure(index: &SearchIndex, links: &Links, today: &str, depth: usize) -> Result<Report> {
    let mut asked = Vec::new();
    let mut found: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (log, link) in links.all() {
        let query = link.title.clone();
        if query.trim().is_empty() {
            continue;
        }
        if !found.contains_key(&query) {
            let hits = index.search(&Query::parse(&format!("{query} ")), today, depth)?;
            let targets = hits.iter().filter(|h| h.kind == Kind::Entry).map(|h| crate::daylinks::entry_target(&h.date, &h.label)).collect();
            found.insert(query.clone(), targets);
        }
        let rank = found[&query].iter().position(|t| t == log).map(|i| i + 1);
        asked.push(Asked { note: link.title.clone(), query, log: log.to_owned(), rank });
    }
    asked.sort_by(|a, b| (&a.note, &a.log).cmp(&(&b.note, &b.log)));
    Ok(Report { asked })
}
