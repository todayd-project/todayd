//! The catalog of model credits (docs/epics/beta-credits.md, CRED-2): the
//! models on todayd's keys with their list prices, the markup, a credit's
//! worth, the defaults and the promise's days. Kept by the control plane
//! (`GET /catalog`, set by `todayd-control catalog-set`) and read by a
//! sandbox at its start, so a price or a default changes with no new image.
//!
//! What the catalog says is the operator's, so a pod takes it as said:
//! the measured image only checks that it is well formed and keeps to the
//! models it knows how to call.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    /// What a credit is worth, in US dollars: 0.1 (until 2026-11-27, 0.001).
    pub credit: f64,
    /// What is charged over the list price: 0 none, 0.2 a fifth more.
    pub markup: f64,
    /// A web search's list price, in US dollars.
    pub search: f64,
    /// The models on credits: a model the image knows but isn't here
    /// (Fable) is on a person's own key only.
    pub models: Vec<Rate>,
    pub defaults: Defaults,
    /// The promise's N: the longest any provider on the catalog keeps a
    /// call for its abuse checks, in days.
    pub days: u32,
    /// The most credits a pod spends in a minute (CRED-3), so one person
    /// can't take the providers' rate limits from everyone: a request past
    /// it is refused until the minute is over, an answer running finishes.
    #[serde(default = "per_minute")]
    pub per_minute: f64,
}

/// A minute's credits until I set another: $2, some forty answers.
fn per_minute() -> f64 {
    20.0
}

/// A model's list price, in US dollars per million tokens. Writing to a
/// cache is priced from `input`, as the pod does on a person's own key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub id: String,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// What it may be picked for on todayd's keys, as `Defaults` names the
    /// agent's three models (`answer`, `converse`, `decide`); empty: for
    /// any it can do (the developer, 2026-12-01: Haiku answers and
    /// converses, Helium only answers).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

impl Rate {
    /// What a call's tokens cost at this list price, in US dollars, as the
    /// pod prices them on a person's own key (`model::Usage::cost`):
    /// writing to the cache at 1.25 times the input, for an hour twice.
    pub fn usd(&self, input: u64, output: u64, cache_write: u64, cache_write_1h: u64, cache_read: u64) -> f64 {
        let tokens = |n: u64, per_million: f64| n as f64 * per_million / 1e6;
        let hour = cache_write_1h.min(cache_write);
        tokens(input, self.input) + tokens(output, self.output) + tokens(cache_write - hour, self.input * 1.25) + tokens(hour, self.input * 2.0) + tokens(cache_read, self.cache_read)
    }
}

/// The agent's three models, as a rate's `roles` and `Defaults` name them.
pub const ANSWER: &str = "answer";
pub const CONVERSE: &str = "converse";
pub const DECIDE: &str = "decide";

/// What "Recommended" is, for each of the agent's three models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Defaults {
    pub answer: String,
    pub converse: String,
    pub decide: String,
}

/// The most a markup is: ten times the list price.
const MAX_MARKUP: f64 = 10.0;

impl Catalog {
    /// The catalog until I set one (the developer, 2026-11-27): a credit
    /// $0.10, no markup, $10 (100 credits) granted; Helium answers, Haiku converses,
    /// Decision 2 decides; Google's 55 days while it is on. Prices as
    /// `pod/src/agent/model.rs` has them.
    pub fn first() -> Self {
        let rate = |id: &str, input, output, cache_read, roles: &[&str]| Rate { id: id.into(), input, output, cache_read, roles: roles.iter().map(|r| (*r).to_owned()).collect() };
        Self {
            credit: 0.1,
            markup: 0.0,
            search: 0.005,
            // Opus and Sonnet are on a person's own key only (the developer, 2026-12-01).
            models: vec![
                rate("gemini-helium", 1.5, 7.5, 0.075, &[ANSWER]),
                rate("claude-haiku-5-5", 0.10, 0.50, 0.01, &[ANSWER, CONVERSE]),
                rate("gemini-decision-2", 0.10, 0.0, 0.10, &[DECIDE]),
            ],
            defaults: Defaults { answer: "gemini-helium".into(), converse: "claude-haiku-5-5".into(), decide: "gemini-decision-2".into() },
            days: 55,
            per_minute: per_minute(),
        }
    }

    /// Why it can't be used, if it can't: a number out of its range, a
    /// model twice, a default not on it.
    pub fn check(&self) -> Result<(), String> {
        let price = |n: f64| n.is_finite() && n >= 0.0;
        if !(self.credit.is_finite() && self.credit > 0.0) {
            return Err("A credit is worth more than nothing".into());
        }
        if !(price(self.markup) && self.markup <= MAX_MARKUP) {
            return Err(format!("A markup is from 0 to {MAX_MARKUP}"));
        }
        if !price(self.search) {
            return Err("A search's price is a number of dollars".into());
        }
        if !(self.per_minute.is_finite() && self.per_minute > 0.0) {
            return Err("A minute's credits are more than none".into());
        }
        if self.days > 3650 {
            return Err("The days kept are at most ten years".into());
        }
        for (i, m) in self.models.iter().enumerate() {
            if m.id.is_empty() || m.id.len() > 64 || !m.id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)) {
                return Err(format!("A model's id isn't one: {:?}", m.id));
            }
            if !(price(m.input) && price(m.output) && price(m.cache_read)) {
                return Err(format!("{}'s prices are numbers of dollars", m.id));
            }
            if self.models[..i].iter().any(|n| n.id == m.id) {
                return Err(format!("{} is on it twice", m.id));
            }
            if let Some(role) = m.roles.iter().find(|r| ![ANSWER, CONVERSE, DECIDE].contains(&r.as_str())) {
                return Err(format!("{}'s role {role:?} isn't answer, converse or decide", m.id));
            }
        }
        for (id, role) in [(&self.defaults.answer, ANSWER), (&self.defaults.converse, CONVERSE), (&self.defaults.decide, DECIDE)] {
            if self.rate(id).is_none() {
                return Err(format!("The default {id} isn't on it"));
            }
            if self.offers(id, role).is_none() {
                return Err(format!("The default {id} isn't for {role}"));
            }
        }
        Ok(())
    }

    /// The model `id`'s rate, if it is on credits.
    pub fn rate(&self, id: &str) -> Option<&Rate> {
        self.models.iter().find(|m| m.id == id)
    }

    /// The model `id`'s rate, if it may be picked for `role` on todayd's
    /// keys (`ANSWER`, `CONVERSE`, `DECIDE`).
    pub fn offers(&self, id: &str, role: &str) -> Option<&Rate> {
        self.rate(id).filter(|m| m.roles.is_empty() || m.roles.iter().any(|r| r == role))
    }

    /// What `usd` at list price is in credits, the markup on it.
    pub fn credits(&self, usd: f64) -> f64 {
        usd * (1.0 + self.markup) / self.credit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_catalog_holds() {
        let first = Catalog::first();
        first.check().unwrap();
        assert!((first.credits(0.06) - 0.6).abs() < 1e-9);
        assert_eq!(first.rate("claude-fable-5-1"), None);
        // Helium answers only; Haiku answers and converses; Opus isn't on credits.
        assert!(first.offers("gemini-helium", ANSWER).is_some() && first.offers("gemini-helium", CONVERSE).is_none());
        assert!(first.offers("claude-haiku-5-5", ANSWER).is_some() && first.offers("claude-haiku-5-5", CONVERSE).is_some());
        assert!(first.offers("gemini-decision-2", DECIDE).is_some() && first.rate("claude-opus-5-5").is_none());
    }

    #[test]
    fn a_rate_without_roles_is_for_any_and_one_set_before_roles_still_reads() {
        let old: Rate = serde_json::from_str(r#"{"id":"claude-sonnet-5-5","input":2.0,"output":10.0,"cache_read":0.1}"#).unwrap();
        let mut c = Catalog::first();
        c.models.push(old);
        assert!(c.offers("claude-sonnet-5-5", CONVERSE).is_some());
        assert!(!serde_json::to_string(&c.models[3]).unwrap().contains("roles"));
    }

    #[test]
    fn a_catalog_out_of_range_is_refused() {
        let with = |f: fn(&mut Catalog)| {
            let mut c = Catalog::first();
            f(&mut c);
            c.check().unwrap_err()
        };
        assert_eq!(with(|c| c.credit = 0.0), "A credit is worth more than nothing");
        assert_eq!(with(|c| c.markup = -0.1), "A markup is from 0 to 10");
        assert_eq!(with(|c| c.markup = f64::NAN), "A markup is from 0 to 10");
        assert_eq!(with(|c| c.defaults.answer = "claude-fable-5-1".into()), "The default claude-fable-5-1 isn't on it");
        assert_eq!(with(|c| c.models.push(c.models[0].clone())), "gemini-helium is on it twice");
        assert_eq!(with(|c| c.models[1].output = f64::INFINITY), "claude-haiku-5-5's prices are numbers of dollars");
        assert_eq!(with(|c| c.models[0].roles = vec!["think".into()]), "gemini-helium's role \"think\" isn't answer, converse or decide");
        assert_eq!(with(|c| c.defaults.converse = "gemini-helium".into()), "The default gemini-helium isn't for converse");
    }

    #[test]
    fn a_markup_is_charged_on_the_list_price() {
        let mut c = Catalog::first();
        c.markup = 0.2;
        assert!((c.credits(0.05) - 0.6).abs() < 1e-9);
    }
}
