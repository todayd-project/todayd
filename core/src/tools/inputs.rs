//! The inputs a template gives a tool or skill on its section's marker
//! (docs/areas/templates.md, "Inputs"): `key=value` words after
//! `plugin=<name>`, as `days=7` or `symbols=^N225,^KS11`. Every input has a
//! default, so a marker with none means what it always did.
//!
//! A tool declares its inputs (`Fill::inputs`); `lines`, how many lines the
//! section shows, is every section's. A value that fits takes the place
//! of the tool's setting of the same name for that section alone (two
//! markets sections, each with its own symbols). Secrets are never inputs:
//! a template travels with the journal.
//!
//! The template editor marks an input that doesn't fit (`problems`), and a
//! run leaves it out (`resolved`), so a template written by hand still
//! makes its day.

use serde::Serialize;
use serde_json::Value;

use super::Fill;
use crate::template::SECTION_LINES;

/// One input a tool declares.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Input {
    /// `[a-z][a-z0-9_]*`: the word before `=` on the marker.
    pub key: &'static str,
    /// What it is, in a line, for the agent and the template editor.
    pub help: &'static str,
    pub kind: InputKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum InputKind {
    /// A whole number from `min` to `max`.
    Number { min: u32, max: u32 },
    /// Words separated by commas, with no spaces: `^N225,^KS11`.
    List,
}

/// How many lines the section shows; any section's that names a tool or
/// skill.
pub const LINES: Input = Input { key: "lines", help: "How many lines the section shows before it folds, 1 to 50; 10 without it.", kind: InputKind::Number { min: 1, max: MAX_LINES } };
const MAX_LINES: u32 = 50;

/// Every input `tool` takes: its own, then `lines`.
pub fn of(tool: &dyn Fill) -> Vec<Input> {
    let mut inputs = tool.inputs();
    inputs.push(LINES);
    inputs
}

/// `value` as `input` takes it, or why it doesn't fit.
fn value(input: &Input, value: &str) -> Result<Value, String> {
    match input.kind {
        InputKind::Number { min, max } => value
            .parse::<u32>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .map(Value::from)
            .ok_or_else(|| format!("{} is a number from {min} to {max}", input.key)),
        InputKind::List => {
            let items: Vec<&str> = value.split(',').collect();
            if items.iter().any(|i| i.is_empty()) {
                return Err(format!("{} is a list with commas and no spaces, as a,b", input.key));
            }
            Ok(Value::from(items))
        }
    }
}

/// What is wrong with the inputs `given` to `tool`, each in words for the
/// template editor: one it doesn't take, a value that doesn't fit, one
/// given twice.
pub fn problems(tool: &dyn Fill, given: &[(String, String)]) -> Vec<String> {
    let takes = of(tool);
    let mut seen: Vec<&str> = Vec::new();
    let mut problems = Vec::new();
    for (key, text) in given {
        if seen.contains(&key.as_str()) {
            problems.push(format!("{key} is given twice"));
            continue;
        }
        seen.push(key);
        match takes.iter().find(|i| i.key == key) {
            None => {
                let known: Vec<&str> = takes.iter().map(|i| i.key).collect();
                problems.push(format!("{} takes no input named {key}; it takes {}", tool.title(), known.join(", ")));
            }
            Some(input) => {
                if let Err(why) = value(input, text).and_then(|v| tool.check_input(key, v)) {
                    problems.push(why);
                }
            }
        }
    }
    problems
}

/// The inputs `given` to `tool` that fit, as a run gets them: `config` (the
/// tool's settings) with each input in place of the setting of its name,
/// and the lines the section shows.
pub fn resolved(tool: &dyn Fill, given: &[(String, String)], mut config: Value) -> (Value, usize) {
    let mut lines = SECTION_LINES;
    let takes = of(tool);
    for (key, text) in given {
        let Some(input) = takes.iter().find(|i| i.key == key) else { continue };
        let Ok(value) = value(input, text).and_then(|v| tool.check_input(key, v)) else { continue };
        if key == LINES.key {
            lines = value.as_u64().map_or(lines, |n| n as usize);
        } else if let Some(map) = config.as_object_mut() {
            map.insert(key.clone(), value);
        } else {
            config = serde_json::json!({ key.as_str(): value });
        }
    }
    (config, lines)
}

/// The lines a section whose marker gives `given` shows: its `lines`, or
/// the usual.
pub fn lines(given: &[(String, String)]) -> usize {
    given.iter().find(|(key, _)| key == LINES.key).and_then(|(_, text)| value(&LINES, text).ok()).and_then(|v| v.as_u64()).map_or(SECTION_LINES, |n| n as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::find;
    use serde_json::json;

    fn given(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn a_tools_inputs_take_its_settings_place_for_one_section() {
        let stocks = find("stocks").unwrap();
        let settings = json!({ "symbols": ["^GSPC", "^IXIC"] });
        assert_eq!(resolved(&*stocks, &[], settings.clone()), (settings.clone(), SECTION_LINES));
        let (config, lines) = resolved(&*stocks, &given(&[("symbols", "^N225,^KS11"), ("lines", "4")]), settings.clone());
        assert_eq!((config, lines), (json!({ "symbols": ["^N225", "^KS11"] }), 4));
        // With no settings at all.
        assert_eq!(resolved(&*find("calendar").unwrap(), &given(&[("days", "7")]), Value::Null).0, json!({ "days": 7 }));
        // What doesn't fit is left out, and the rest still counts.
        let (config, lines) = resolved(&*stocks, &given(&[("symbols", "a,,b"), ("days", "7"), ("lines", "0"), ("lines", "12")]), settings.clone());
        assert_eq!((config, lines), (settings, 12));
    }

    #[test]
    fn inputs_that_dont_fit_are_said_in_words() {
        let calendar = find("calendar").unwrap();
        assert!(problems(&*calendar, &given(&[("days", "7"), ("lines", "15")])).is_empty());
        let found = problems(&*calendar, &given(&[("days", "0"), ("days", "3"), ("symbols", "x"), ("lines", "many")]));
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].contains("days is a number from 1 to"), "{found:?}");
        assert!(found[1].contains("given twice"), "{found:?}");
        assert!(found[2].contains("takes no input named symbols; it takes days, lines"), "{found:?}");
        assert!(found[3].contains("lines is a number from 1 to 50"), "{found:?}");
        // A tool with none of its own, and a skill, take `lines` only.
        for name in ["weekly-todo", "yesterday"] {
            let tool = find(name).unwrap();
            assert!(problems(&*tool, &given(&[("lines", "6")])).is_empty());
            assert_eq!(problems(&*tool, &given(&[("days", "2")])).len(), 1, "{name}");
        }
        // A symbol is checked by the tool itself.
        let stocks = find("stocks").unwrap();
        assert!(problems(&*stocks, &given(&[("symbols", "^GSPC,AAPL")])).is_empty());
        assert!(problems(&*stocks, &given(&[("symbols", "https://x.example/a")]))[0].contains("isn't a symbol"));
    }

    #[test]
    fn a_sections_lines() {
        assert_eq!(lines(&[]), SECTION_LINES);
        assert_eq!(lines(&given(&[("days", "7"), ("lines", "15")])), 15);
        assert_eq!(lines(&given(&[("lines", "999")])), SECTION_LINES);
    }
}
