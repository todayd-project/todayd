//! Tool settings as settings shows them and as runs get them
//! (docs/areas/templates.md, "Tool settings"). Each tool declares its
//! settings (`Fill::settings`); this module checks values against the
//! declaration, stores them where it says (`.todayd.json` or secrets.json),
//! and fills in the defaults a run gets.

use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

use super::{Kind, Fill, Setting, find, secret_key};
use crate::journal::{Error, Result};
use crate::{secrets, settings, template};

/// One tool's group in settings.
#[derive(Debug, Serialize)]
pub struct Group {
    pub tool: &'static str,
    pub title: &'static str,
    /// The titles of the template's sections that use the tool (their
    /// heading, or their id when they have none), so I can tell which
    /// settings belong where.
    pub sections: Vec<String>,
    pub fields: Vec<Field>,
}

#[derive(Debug, Serialize)]
pub struct Field {
    #[serde(flatten)]
    pub setting: Setting,
    /// The value in `.todayd.json`, or the default when it isn't set or
    /// can't be used. Always `null` for a secret.
    pub value: Value,
    /// For a secret: how many lines are saved, 0 when it isn't set. The
    /// secret itself never leaves Rust.
    pub saved: Option<usize>,
    /// Why the value in `.todayd.json` isn't used, in plain words.
    pub problem: Option<String>,
}

/// Every secret a tool declares, as its key in secrets.json with a name
/// for people ("Calendar: Calendar addresses"): what a device syncs with
/// its pod (SYNC-6). Nothing else in secrets.json (the pod's token) syncs.
pub fn secret_keys() -> Vec<(String, String)> {
    super::all()
        .iter()
        .flat_map(|tool| {
            tool
                .settings()
                .into_iter()
                .filter(|s| s.secret)
                .map(|s| (secret_key(tool.name(), s.key), format!("{}: {}", tool.title(), s.label)))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A group for each tool that has settings, whether or not the active
/// template names it: the agent reads my calendar and the markets through
/// the same settings (the developer, 2026-11-12: with no calendar section
/// there was nowhere to give the address). A group says which of the
/// template's sections use it, none when no section does. The debug
/// builds' demo is listed only while the template names it.
pub fn groups(root: &Path, secrets_dir: &Path) -> Vec<Group> {
    let template = settings::read(root).template.and_then(|name| template::load(root, &name).ok());
    let sections = template.as_ref().map_or(&[][..], |t| &t.sections[..]);
    super::all()
        .into_iter()
        .filter_map(|tool| {
            let config = settings::tool_config(root, tool.name());
            let fields: Vec<Field> =
                tool.settings().into_iter().map(|s| field(&*tool, s, &config, secrets_dir)).collect();
            let sections: Vec<String> = sections
                .iter()
                .filter(|s| s.fields.runs.as_deref() == Some(tool.name()))
                .map(|s| match s.heading.trim_start_matches('#').trim() {
                    "" => s.fields.id.clone(),
                    title => title.to_owned(),
                })
                .collect();
            let listed = !fields.is_empty() && (tool.name() != "demo-stream" || !sections.is_empty());
            listed.then(|| Group { tool: tool.name(), title: tool.title(), sections, fields })
        })
        .collect()
}

fn field(tool: &dyn Fill, setting: Setting, config: &Value, secrets_dir: &Path) -> Field {
    if setting.secret {
        let saved = secrets::get(secrets_dir, &secret_key(tool.name(), setting.key))
            .map_or(0, |text| text.lines().filter(|l| !l.trim().is_empty()).count());
        return Field { setting, value: Value::Null, saved: Some(saved), problem: None };
    }
    let (value, problem) = match config.get(setting.key) {
        None | Some(Value::Null) => (setting.default.clone(), None),
        Some(stored) => match checked(tool, &setting, stored.clone()) {
            Ok(_) => (stored.clone(), None),
            Err(m) => (
                setting.default.clone(),
                Some(format!("plugins.{}.{} in {}: {m}; using the default", tool.name(), setting.key, settings::FILE_NAME)),
            ),
        },
    };
    Field { setting, value, saved: None, problem }
}

/// Sets the setting `key` of `tool` to `value`, after checking it; `null`,
/// or an empty list, removes it, so the default applies. A list may be
/// given as text, one item per line, as the settings field sends it.
pub fn set(root: &Path, secrets_dir: &Path, tool: &str, key: &str, value: Value) -> Result<()> {
    let invalid = |m: String| Error::new("invalid", m);
    let tool = find(tool).ok_or_else(|| invalid(format!("Unknown tool '{tool}'")))?;
    let setting = tool
        .settings()
        .into_iter()
        .find(|s| s.key == key)
        .ok_or_else(|| invalid(format!("{} has no setting {key}", tool.name())))?;
    let value = match value {
        Value::String(text) if setting.kind == Kind::Lines => text.lines().map(|l| Value::String(l.to_owned())).collect(),
        value => value,
    };
    let value = match value {
        Value::Null => Value::Null,
        value => match checked(&*tool, &setting, value).map_err(invalid)? {
            Value::Array(items) if items.is_empty() => Value::Null,
            value => value,
        },
    };
    if !setting.secret {
        return settings::set_tool_value(root, tool.name(), key, value);
    }
    let name = secret_key(tool.name(), key);
    match value {
        Value::Null => secrets::remove(secrets_dir, &name)?,
        Value::Array(items) => {
            let lines: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            secrets::set(secrets_dir, &name, &lines.join("\n"))?;
        }
        value => secrets::set(secrets_dir, &name, &value.to_string())?,
    }
    Ok(())
}

/// `config` (`plugins.<name>` in `.todayd.json`) with the declared default
/// of each ordinary setting it doesn't have. A config that isn't an object
/// is left for the tool to report.
pub fn with_defaults(tool: &dyn Fill, config: Value) -> Value {
    let mut map = match config {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        other => return other,
    };
    for setting in tool.settings() {
        if !setting.secret && !setting.default.is_null() && map.get(setting.key).is_none_or(Value::is_null) {
            map.insert(setting.key.to_owned(), setting.default);
        }
    }
    Value::Object(map)
}

/// The kind's check, then the tool's own: the value to store, tidied
/// (list items trimmed, blank ones dropped), or why it can't be used.
fn checked(tool: &dyn Fill, setting: &Setting, value: Value) -> std::result::Result<Value, String> {
    let label = setting.label;
    let value = match (setting.kind, value) {
        (Kind::Lines, Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::trim))
            .filter(|item| item != &Some(""))
            .map(|item| item.map(|s| Value::String(s.to_owned())))
            .collect::<Option<Value>>()
            .ok_or_else(|| format!("{label} should be a list of text"))?,
        (Kind::Lines, _) => return Err(format!("{label} should be a list of text")),
        (Kind::Bool, value @ Value::Bool(_)) | (Kind::Number, value @ Value::Number(_)) => value,
        (Kind::Bool, _) => return Err(format!("{label} should be true or false")),
        (Kind::Number, _) => return Err(format!("{label} should be a number")),
    };
    tool.check(setting.key, value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::NAMES;
    use serde_json::json;
    use std::{collections::HashSet, fs};
    use tempfile::TempDir;

    /// A journal with an active template, and a config folder.
    fn setup(template: &str) -> (TempDir, TempDir) {
        let (journal, config) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let templates = journal.path().join(template::DIR);
        fs::create_dir_all(&templates).unwrap();
        fs::write(templates.join("t.md"), template).unwrap();
        fs::write(journal.path().join(settings::FILE_NAME), r#"{"template": "t"}"#).unwrap();
        (journal, config)
    }

    const TEMPLATE: &str = "\
<!-- section a plugin=stocks -->
## Markets
<!-- section b plugin=weekly-todo -->
<!-- section c plugin=calendar -->
<!-- section d plugin=stocks -->
<!-- section e plugin=no-such-tool -->
<!-- section f -->
";

    fn journal_file(dir: &TempDir) -> Value {
        serde_json::from_str(&fs::read_to_string(dir.path().join(settings::FILE_NAME)).unwrap()).unwrap()
    }

    #[test]
    fn every_tool_with_settings_has_a_group_whatever_the_template_names() {
        let (journal, config) = setup(TEMPLATE);
        let groups = groups(journal.path(), config.path());
        let names: Vec<_> = groups.iter().map(|g| g.tool).collect();
        // The weekly todo has no settings, and an unknown tool has no group.
        assert_eq!(names, ["calendar", "stocks"]);
        assert_eq!(groups[1].sections, ["Markets", "d"], "headings, else ids");
        assert_eq!(groups[1].fields[0].value, json!(["^GSPC", "^IXIC", "^DJI"]), "the default");

        // No template: the agent still reads the calendar and the markets.
        fs::write(journal.path().join(settings::FILE_NAME), "{}").unwrap();
        let groups = super::groups(journal.path(), config.path());
        assert_eq!(groups.iter().map(|g| g.tool).collect::<Vec<_>>(), ["calendar", "stocks"]);
        assert!(groups.iter().all(|g| g.sections.is_empty()));
    }

    #[test]
    fn an_ordinary_setting_goes_to_the_journal() {
        let (journal, config) = setup(TEMPLATE);
        set(journal.path(), config.path(), "stocks", "symbols", json!("^GSPC\n\n  ^N225 \n")).unwrap();
        assert_eq!(journal_file(&journal), json!({"template": "t", "plugins": {"stocks": {"symbols": ["^GSPC", "^N225"]}}}));
        assert_eq!(groups(journal.path(), config.path())[1].fields[0].value, json!(["^GSPC", "^N225"]));

        for bad in [json!(3), json!([1]), json!(true)] {
            assert_eq!(set(journal.path(), config.path(), "stocks", "symbols", bad).unwrap_err().kind, "invalid");
        }
        assert_eq!(set(journal.path(), config.path(), "stocks", "colour", json!("x")).unwrap_err().kind, "invalid");
        assert_eq!(set(journal.path(), config.path(), "nope", "symbols", json!([])).unwrap_err().kind, "invalid");
        assert_eq!(journal_file(&journal)["plugins"]["stocks"]["symbols"], json!(["^GSPC", "^N225"]));

        // Clearing the list removes it, and the default applies again.
        set(journal.path(), config.path(), "stocks", "symbols", json!("  \n")).unwrap();
        assert_eq!(journal_file(&journal), json!({"template": "t"}));
        assert!(!config.path().join(secrets::FILE_NAME).exists());
    }

    #[test]
    fn a_secret_stays_on_this_computer_and_is_only_counted() {
        let (journal, config) = setup(TEMPLATE);
        let text = "webcal://cal.test/a.ics\nhttps://cal.test/private-b/basic.ics";
        set(journal.path(), config.path(), "calendar", "ics_urls", json!(text)).unwrap();
        assert_eq!(
            secrets::get(config.path(), "calendar.ics_urls").as_deref(),
            Some("https://cal.test/a.ics\nhttps://cal.test/private-b/basic.ics"),
            "webcal read as https"
        );
        assert_eq!(journal_file(&journal), json!({"template": "t"}), "nothing in the journal");

        let groups = groups(journal.path(), config.path());
        let field = &groups[0].fields[0];
        assert_eq!((field.saved, &field.value), (Some(2), &Value::Null));
        let sent = serde_json::to_string(&groups).unwrap();
        assert!(!sent.contains("cal.test"), "the page never gets an address: {sent}");

        let refused = set(journal.path(), config.path(), "calendar", "ics_urls", json!("ftp://cal.test/c")).unwrap_err();
        assert_eq!(refused.kind, "invalid");
        assert!(secrets::get(config.path(), "calendar.ics_urls").is_some(), "a refused value changes nothing");
        set(journal.path(), config.path(), "calendar", "ics_urls", Value::Null).unwrap();
        assert_eq!(secrets::get(config.path(), "calendar.ics_urls"), None);
        assert_eq!(super::groups(journal.path(), config.path())[0].fields[0].saved, Some(0));
    }

    #[test]
    fn a_hand_edited_value_that_cant_be_used_is_reported() {
        let (journal, config) = setup(TEMPLATE);
        fs::write(journal.path().join(settings::FILE_NAME), r#"{"template": "t", "plugins": {"stocks": {"symbols": "^GSPC"}}}"#)
            .unwrap();
        let field = &groups(journal.path(), config.path())[1].fields[0];
        assert_eq!(field.value, json!(["^GSPC", "^IXIC", "^DJI"]));
        assert!(field.problem.as_deref().unwrap().starts_with("plugins.stocks.symbols in .todayd.json"));
    }

    #[test]
    fn a_run_gets_the_defaults_of_what_isnt_set() {
        let stocks = find("stocks").unwrap();
        assert_eq!(with_defaults(&*stocks, Value::Null), json!({"symbols": ["^GSPC", "^IXIC", "^DJI"]}));
        assert_eq!(
            with_defaults(&*stocks, json!({"symbols": ["^N225"], "mine": 1})),
            json!({"symbols": ["^N225"], "mine": 1})
        );
        assert_eq!(with_defaults(&*stocks, json!(3)), json!(3), "left for the tool to report");
        // A secret is never put into the config.
        assert_eq!(with_defaults(&*find("calendar").unwrap(), Value::Null), json!({}));
    }

    #[test]
    fn every_declaration_is_usable() {
        for name in NAMES.iter().chain(cfg!(debug_assertions).then_some(&"demo-stream")) {
            let tool = find(name).unwrap();
            let settings = tool.settings();
            let keys: HashSet<_> = settings.iter().map(|s| s.key).collect();
            assert_eq!(keys.len(), settings.len(), "{name}: keys are unique");
            for s in &settings {
                assert!(!s.label.is_empty() && !s.help.is_empty(), "{name}.{}", s.key);
                assert!(!(s.secret && !s.default.is_null()), "{name}.{}: a secret has no default", s.key);
                if !s.default.is_null() {
                    assert_eq!(checked(&*tool, s, s.default.clone()).as_ref(), Ok(&s.default), "{name}.{}", s.key);
                }
            }
        }
    }
}
