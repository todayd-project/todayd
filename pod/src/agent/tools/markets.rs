//! The markets tool as the agent calls it: the latest value and change of
//! stock indices, read by the core's `stocks` tool, which fills my day's
//! markets section (one tool, two callers: docs/areas/templates.md). Read
//! only; it takes symbols, never an address.

use std::io;

use serde_json::{Value, json};
use todayd_core::{
    settings,
    tools::{Context, stocks},
};

use super::{Bounds, Checked, Lands, Tool, fields, object};
use crate::server::PodJournal;

/// The most symbols one call reads.
const MAX_SYMBOLS: usize = 12;

pub struct ReadMarkets;

#[derive(Debug, PartialEq, Eq)]
pub struct MarketsCall {
    /// The symbols asked for; empty for those of my markets section.
    symbols: Vec<String>,
}

impl Tool for ReadMarkets {
    fn name(&self) -> &'static str {
        "read_markets"
    }
    fn lands(&self) -> Lands {
        Lands::Read
    }

    fn description(&self) -> &'static str {
        "Reads the latest value of stock indices and their change since the previous close, as my day's markets section lists them: the indices of that section, or the Yahoo Finance symbols given. Read only."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "symbols": { "type": "array", "items": { "type": "string" }, "description": "Yahoo Finance symbols, such as ^GSPC, ^IXIC, ^KS11 or AAPL; left out, the indices of my markets section." },
            }),
            &[],
        )
    }

    fn check(&self, input: &Value, _bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        Ok(Box::new(checked(input)?))
    }
}

/// `ReadMarkets`'s check, as its typed call.
fn checked(input: &Value) -> Result<MarketsCall, String> {
    let fields = fields(input, &["symbols"], "read_markets")?;
    let symbols = match fields.get("symbols") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list.iter().map(|s| stocks::symbol(s.as_str().unwrap_or_default())).collect::<Result<_, _>>()?,
        Some(_) => return Err("symbols is a list of symbols, as [\"^GSPC\", \"^IXIC\"]".into()),
    };
    if symbols.len() > MAX_SYMBOLS {
        return Err(format!("At most {MAX_SYMBOLS} symbols at a time"));
    }
    Ok(MarketsCall { symbols })
}

impl Checked for MarketsCall {
    fn label(&self) -> String {
        if self.symbols.is_empty() { "looked at the markets".into() } else { format!("looked at {}", self.symbols.join(", ")) }
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        // The section's own settings, or the symbols asked for in their place.
        let config = if self.symbols.is_empty() { settings::tool_config(journal.journal.root(), "stocks") } else { json!({ "symbols": self.symbols }) };
        // Run on the blocking pool, inside the pod's runtime.
        let found = tokio::runtime::Handle::current().block_on(stocks::quotes(Context::new(None).http(), &config));
        Ok(match found {
            Ok(lines) => lines,
            Err(e) => format!("The markets couldn't be read: {e}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_checked_and_none_means_the_sections() {
        assert_eq!(checked(&json!({})).unwrap().symbols, Vec::<String>::new());
        assert_eq!(checked(&json!({})).unwrap().label(), "looked at the markets");
        let call = checked(&json!({ "symbols": ["^GSPC", " AAPL "] })).unwrap();
        assert_eq!((call.symbols.clone(), call.label()), (vec!["^GSPC".to_owned(), "AAPL".to_owned()], "looked at ^GSPC, AAPL".to_owned()));
        let refused = |input: Value| checked(&input).err().unwrap_or_default();
        assert!(refused(json!({ "symbols": ["https://example.com/x"] })).contains("isn't a symbol"));
        assert!(refused(json!({ "symbols": ["../etc"] })).contains("isn't a symbol"));
        assert!(refused(json!({ "symbols": [""] })).contains("isn't a symbol"));
        assert!(refused(json!({ "symbols": "^GSPC" })).contains("a list"));
        assert!(refused(json!({ "symbols": vec!["A"; 13] })).contains("At most"));
        assert!(!refused(json!({ "url": "https://example.com" })).is_empty());
    }
}
