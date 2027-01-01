//! Journal settings, kept in `.todayd.json` in the journal folder so that
//! anything else writing to the journal (phone captures, agents) can read the
//! same values.
//!
//! The file is the user's as much as the day files are:
//! - it is created only when a setting is changed; a journal without it uses
//!   the defaults,
//! - reading never fails: a value that can't be used falls back to its
//!   default, with a warning for the settings panel,
//! - writing re-reads the file first and changes only the one key, so keys
//!   this version doesn't know and hand edits made while the app runs are
//!   kept; a file that isn't a JSON object is not overwritten.

use std::{fs, io, path::Path};

use chrono::Weekday;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::journal::{Error, Result, atomic_write};
use crate::template;

pub const FILE_NAME: &str = ".todayd.json";

const DAY_START: &str = "day_start";
const TEMPLATE: &str = "template";
const WEEK_START: &str = "week_start";
const PLUGINS: &str = "plugins";
const TRIGGERS: &str = "triggers";
const KEEP_PROMPTS: &str = "keep_prompts";
const DAY_SUMMARIES: &str = "day_summaries";
/// In `triggers`, the agent's name as it is now: a rename carries it along.
pub const NAME_TRIGGER: &str = "{name}";
/// The most triggers a journal may have.
const MAX_TRIGGERS: usize = 3;
/// Longest trigger, in characters.
const MAX_TRIGGER: usize = 30;
/// The journal's identity (journals epic): set where it is born, then kept.
const ID: &str = "id";
const NAME: &str = "name";
/// Longest journal name, in characters.
pub const MAX_NAME: usize = 60;

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Mon),
    ("tuesday", Weekday::Tue),
    ("wednesday", Weekday::Wed),
    ("thursday", Weekday::Thu),
    ("friday", Weekday::Fri),
    ("saturday", Weekday::Sat),
    ("sunday", Weekday::Sun),
];

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Settings {
    /// The hour (0-23, local time) at which a new day starts; 0 is midnight.
    pub day_start: u32,
    /// The active daily template's name (`.todayd/templates/<name>.md`), or
    /// `None`: new days get no sections. Set even if the template is broken;
    /// the problem is then in `template_problem`.
    pub template: Option<String>,
    /// Why new days get no sections from the active template (or from the
    /// `template` setting itself), in plain words with what to do about it.
    /// Shown under the template picker, apart from `warnings`.
    pub template_problem: Option<String>,
    /// The templates in the journal, for the picker.
    pub templates: Vec<String>,
    /// The first day of the week, `"monday"` to `"sunday"`, Sunday if not
    /// set: for the weekly todo, a search's "this week", and the day list's
    /// and the date picker's weeks.
    #[serde(serialize_with = "weekday_name")]
    pub week_start: Weekday,
    /// The journal's id, if it has one (`identity`).
    pub id: Option<String>,
    /// The journal's name, shared by every device; `None` if it has none.
    pub name: Option<String>,
    /// What starts a log that asks the agent (requests.rs, `Triggers`): one
    /// to three, `NAME_TRIGGER` for its name. `//`, its name and `Hey` by
    /// default (the developer, 2026-11-10).
    pub triggers: Vec<String>,
    /// Whether the pod keeps the prompts sent to the models for this
    /// journal, in `.todayd/prompts/` (`epics/beta-credits.md`, CRED-8):
    /// off unless set, for a developer who wants to read them.
    pub keep_prompts: bool,
    /// Whether the app shows past days' two words and summaries
    /// (`areas/day-log.md`): on unless set to `false`. Off, the day list
    /// says a day in counts (`daystats`); they are still written, as the
    /// agent's list of days reads them.
    pub day_summaries: bool,
    /// Problems found in the file, in plain words. Empty when all is well.
    pub warnings: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            day_start: 0,
            template: None,
            template_problem: None,
            templates: Vec::new(),
            week_start: Weekday::Sun,
            id: None,
            name: None,
            triggers: ["//", NAME_TRIGGER, "Hey"].map(str::to_owned).to_vec(),
            keep_prompts: false,
            day_summaries: true,
            warnings: Vec::new(),
        }
    }
}

/// The settings of the journal at `root`.
pub fn read(root: &Path) -> Settings {
    let mut settings = Settings {
        templates: template::list(root),
        ..Settings::default()
    };
    let map = match read_map(root) {
        Ok(Some(map)) => map,
        Ok(None) => return settings,
        Err(e) => {
            settings.warnings.push(e.message);
            return settings;
        }
    };
    if let Some(value) = map.get(DAY_START) {
        match day_start(value) {
            Some(hour) => settings.day_start = hour,
            None => settings.warnings.push(format!(
                "{DAY_START} in {FILE_NAME} should be a whole hour from 0 to 23, not {value}; using midnight"
            )),
        }
    }
    match map.get(TEMPLATE) {
        None | Some(Value::Null) => {}
        Some(Value::String(name)) => {
            settings.template_problem = template::load(root, name).err();
            settings.template = Some(name.clone());
        }
        Some(value) => {
            settings.template_problem = Some(format!(
                "{TEMPLATE} in {FILE_NAME} should be a template name, not {value}: pick a template above"
            ))
        }
    }
    settings.id = map.get(ID).and_then(Value::as_str).filter(|id| is_id(id)).map(str::to_owned);
    settings.name = map.get(NAME).and_then(Value::as_str).and_then(|name| check_name(name).ok());
    if let Some(value) = map.get(WEEK_START) {
        match week_start(value) {
            Some(day) => settings.week_start = day,
            None => settings.warnings.push(format!(
                "{WEEK_START} in {FILE_NAME} should be a day name such as \"monday\", not {value}; using monday"
            )),
        }
    }
    if let Some(value) = map.get(TRIGGERS) {
        match triggers(value) {
            Some(list) => settings.triggers = list,
            None => settings.warnings.push(format!(
                "{TRIGGERS} in {FILE_NAME} should be one to three words, not {value}; using //, the agent's name and Hey"
            )),
        }
    }
    match map.get(KEEP_PROMPTS) {
        None | Some(Value::Null) => {}
        Some(Value::Bool(on)) => settings.keep_prompts = *on,
        Some(value) => settings.warnings.push(format!("{KEEP_PROMPTS} in {FILE_NAME} should be true or false, not {value}; not keeping them")),
    }
    match map.get(DAY_SUMMARIES) {
        None | Some(Value::Null) => {}
        Some(Value::Bool(on)) => settings.day_summaries = *on,
        Some(value) => settings.warnings.push(format!("{DAY_SUMMARIES} in {FILE_NAME} should be true or false, not {value}; keeping them on")),
    }
    settings
}

/// `plugins.<name>` for one tool, or `null`. A problem with it shows as
/// that section's error, and under the tool in settings
/// (tools/config.rs).
pub fn tool_config(root: &Path, name: &str) -> Value {
    let map = read_map(root).ok().flatten().unwrap_or_default();
    map.get(PLUGINS).and_then(|tools| tools.get(name)).cloned().unwrap_or(Value::Null)
}

/// Sets one setting and returns the settings as they now are. Unknown keys
/// and invalid values are refused (`kind: "invalid"`), as is a file that
/// can't be read as a JSON object. A `null` template removes the key: no
/// active template.
pub fn set(root: &Path, key: &str, value: Value) -> Result<Settings> {
    let valid = match key {
        DAY_START => day_start(&value).is_some(),
        // Picked from the list, so only an existing template is accepted,
        // or the starter, which is created when picked.
        TEMPLATE => match value.as_str() {
            Some(template::STARTER) => {
                template::create_starter(root)?;
                true
            }
            Some(name) => template::list(root).iter().any(|t| t == name),
            None => value.is_null(),
        },
        WEEK_START => week_start(&value).is_some(),
        NAME => value.as_str().is_some_and(|name| check_name(name).is_ok()),
        TRIGGERS => triggers(&value).is_some(),
        KEEP_PROMPTS | DAY_SUMMARIES => value.is_boolean() || value.is_null(),
        _ => return Err(Error::new("invalid", format!("Unknown setting {key}"))),
    };
    if !valid {
        return Err(Error::new("invalid", format!("{value} is not a valid {key}")));
    }
    // Read again right before writing: the file may have been edited by hand.
    let mut map = read_map(root)?.unwrap_or_default();
    if value.is_null() {
        map.shift_remove(key);
    } else if key == TRIGGERS {
        map.insert(key.to_owned(), Value::from(triggers(&value).unwrap_or_default()));
    } else if key == NAME {
        map.insert(key.to_owned(), Value::String(check_name(value.as_str().unwrap_or_default())?));
    } else {
        map.insert(key.to_owned(), value);
    }
    write_map(root, &map)?;
    Ok(read(root))
}

/// Who a journal is (journals epic): an id made where the journal was born
/// (a device or a pod), and the name every device shows. A folder opened
/// in the app has none until it is connected to a pod or put on one.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Identity {
    pub id: String,
    pub name: String,
}

/// The identity of the journal at `root`, if it has an id. A journal with
/// an id and no usable name is named after its folder.
pub fn identity(root: &Path) -> Option<Identity> {
    let map = read_map(root).ok()??;
    let id = map.get(ID)?.as_str().filter(|id| is_id(id))?.to_owned();
    let name = map.get(NAME).and_then(Value::as_str).and_then(|name| check_name(name).ok());
    let folder = || root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some(Identity { id, name: name.unwrap_or_else(folder) })
}

/// Gives the journal at `root` this identity, keeping everything else in
/// `.todayd.json` (creating it if there is none). The id and name go
/// first, so a person opening the file sees whose it is.
pub fn set_identity(root: &Path, identity: &Identity) -> Result<()> {
    if !is_id(&identity.id) {
        return Err(Error::new("invalid", format!("{} is not a journal id", identity.id)));
    }
    let name = check_name(&identity.name)?;
    let mut map = Map::new();
    map.insert(ID.to_owned(), Value::String(identity.id.clone()));
    map.insert(NAME.to_owned(), Value::String(name));
    for (key, value) in read_map(root)?.unwrap_or_default() {
        if key != ID && key != NAME {
            map.insert(key, value);
        }
    }
    write_map(root, &map)
}

/// The journal name in the text of a `.todayd.json`, if it has a valid
/// one: the pod checks a rename against its other journals, and names a
/// journal restored from its storage so.
pub fn name_in(text: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(text).ok()?;
    value.get(NAME)?.as_str().and_then(|name| check_name(name).ok())
}

/// Whether two journal names are the same to a person: ignoring case and
/// the spaces around them. Journals on one pod have different names.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The id in a `.todayd.json`'s text, if it has a valid one: the pod checks
/// an upload keeps its journal's.
pub fn id_in(text: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(text).ok()?;
    value.get(ID)?.as_str().filter(|id| is_id(id)).map(str::to_owned)
}

/// A new journal id: `j_` and 16 random hex characters.
pub fn new_id() -> io::Result<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("No random bytes: {e}")))?;
    Ok(format!("j_{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Whether `id` looks like a journal id. It names folders on the pod and
/// on devices, so nothing else is accepted.
pub fn is_id(id: &str) -> bool {
    id.strip_prefix("j_").is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// A folder name for a journal called `name`: characters a folder can't
/// have replaced, no leading dot (hidden), never empty. The caller adds a
/// number if it is taken.
pub fn folder_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { '-' } else { c }).collect();
    let safe = safe.trim_start_matches('.').trim();
    if safe.is_empty() { "journal".to_owned() } else { safe.to_owned() }
}

/// A journal name as kept: trimmed, one line, 1 to 60 characters.
pub fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::new("invalid", format!("A journal's name is one line of 1 to {MAX_NAME} characters")));
    }
    Ok(name.to_owned())
}

/// Sets `plugins.<tool>.<key>` to `value`, already checked by the caller
/// (tools/config.rs); `null` removes it, and then a tool or `plugins`
/// object left empty. Everything else in the file is kept as it is. A
/// `plugins` or tool entry that isn't an object is not overwritten.
pub fn set_tool_value(root: &Path, tool: &str, key: &str, value: Value) -> Result<()> {
    let not_object = |what: String| Error::new("invalid", format!("{what} in {FILE_NAME} is not an object; fix it by hand first"));
    let mut map = read_map(root)?.unwrap_or_default();
    let tools = map.entry(PLUGINS).or_insert_with(|| Value::Object(Map::new()));
    let tools = tools.as_object_mut().ok_or_else(|| not_object(PLUGINS.to_owned()))?;
    let own = tools.entry(tool).or_insert_with(|| Value::Object(Map::new()));
    let own = own.as_object_mut().ok_or_else(|| not_object(format!("{PLUGINS}.{tool}")))?;
    if value.is_null() {
        own.shift_remove(key);
    } else {
        own.insert(key.to_owned(), value);
    }
    if own.is_empty() {
        tools.shift_remove(tool);
    }
    if tools.is_empty() {
        map.shift_remove(PLUGINS);
    }
    write_map(root, &map)
}

fn write_map(root: &Path, map: &Map<String, Value>) -> Result<()> {
    let mut text = serde_json::to_string_pretty(map).map_err(|e| Error::new("io", e.to_string()))?;
    text.push('\n');
    Ok(atomic_write(&root.join(FILE_NAME), text.as_bytes())?)
}

/// The file's top-level object, or `None` if there is no file.
fn read_map(root: &Path) -> Result<Option<Map<String, Value>>> {
    let path = root.join(FILE_NAME);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        // An atomic write would replace a link with a regular file.
        Ok(_) => return Err(Error::new("invalid", format!("{FILE_NAME} is not a regular file"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let text = fs::read_to_string(&path)?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        Ok(_) => Err(Error::new("invalid", format!("{FILE_NAME} is not a JSON object"))),
        Err(e) => Err(Error::new("invalid", format!("{FILE_NAME} can't be read: {e}"))),
    }
}

fn day_start(value: &Value) -> Option<u32> {
    value.as_u64().filter(|h| *h < 24).map(|h| h as u32)
}

/// One to three triggers, each trimmed, one word (no spaces, but
/// `NAME_TRIGGER`, which is any name), none twice in any case.
fn triggers(value: &Value) -> Option<Vec<String>> {
    let list: Vec<String> = value.as_array()?.iter().map(|t| t.as_str().map(|t| t.trim().to_owned())).collect::<Option<_>>()?;
    let word = |t: &String| !t.is_empty() && t.chars().count() <= MAX_TRIGGER && !t.contains(char::is_whitespace) && !t.contains("<!--");
    let twice = list.iter().enumerate().any(|(i, t)| list[..i].iter().any(|u| u.to_lowercase() == t.to_lowercase()));
    (!list.is_empty() && list.len() <= MAX_TRIGGERS && list.iter().all(word) && !twice).then_some(list)
}

fn week_start(value: &Value) -> Option<Weekday> {
    let name = value.as_str()?;
    WEEKDAYS.iter().find(|(n, _)| *n == name).map(|(_, day)| *day)
}

fn weekday_name<S: Serializer>(day: &Weekday, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    let (name, _) = WEEKDAYS.iter().find(|(_, d)| d == day).expect("every weekday is listed");
    serializer.serialize_str(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn file(dir: &TempDir) -> std::path::PathBuf {
        dir.path().join(FILE_NAME)
    }

    #[test]
    fn a_journal_without_the_file_uses_defaults_and_creates_nothing() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read(dir.path()), Settings::default());
        assert!(!file(&dir).exists());
    }

    #[test]
    fn set_creates_the_file_and_keeps_unknown_keys() {
        let dir = TempDir::new().unwrap();
        let settings = set(dir.path(), DAY_START, json!(4)).unwrap();
        assert_eq!(settings.day_start, 4);
        assert_eq!(read(dir.path()).day_start, 4);

        // A hand edit made while the app runs survives the next change.
        fs::write(file(&dir), r#"{"zz_later": {"x": 1}, "day_start": 4, "a_note": "mine"}"#).unwrap();
        set(dir.path(), DAY_START, json!(5)).unwrap();
        let text = fs::read_to_string(file(&dir)).unwrap();
        let saved: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved, json!({"zz_later": {"x": 1}, "day_start": 5, "a_note": "mine"}));
        assert!(text.find("zz_later").unwrap() < text.find("a_note").unwrap(), "key order kept");
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE_NAME], "no temp file left");
    }

    #[test]
    fn bad_values_fall_back_with_a_warning() {
        let dir = TempDir::new().unwrap();
        for bad in [r#"{"day_start": 24}"#, r#"{"day_start": "4"}"#, r#"{"day_start": -1}"#, r#"{"day_start": 4.5}"#] {
            fs::write(file(&dir), bad).unwrap();
            let settings = read(dir.path());
            assert_eq!(settings.day_start, 0, "{bad}");
            assert_eq!(settings.warnings.len(), 1, "{bad}");
        }
    }

    #[test]
    fn the_old_new_entry_pause_is_kept_and_no_longer_set() {
        // `new_entry_after` went on 2026-11-08: a journal's file may still have it.
        let dir = TempDir::new().unwrap();
        fs::write(file(&dir), r#"{"new_entry_after": 0}"#).unwrap();
        assert!(read(dir.path()).warnings.is_empty());
        assert_eq!(set(dir.path(), "new_entry_after", json!(15)).unwrap_err().kind, "invalid");
        set(dir.path(), DAY_START, json!(4)).unwrap();
        assert!(fs::read_to_string(file(&dir)).unwrap().contains("new_entry_after"));
    }

    #[test]
    fn a_broken_file_is_reported_and_never_overwritten() {
        let dir = TempDir::new().unwrap();
        for broken in ["{ day_start: 4", "[4]"] {
            fs::write(file(&dir), broken).unwrap();
            let settings = read(dir.path());
            assert_eq!((settings.day_start, settings.warnings.len()), (0, 1), "{broken}");
            assert_eq!(set(dir.path(), DAY_START, json!(4)).unwrap_err().kind, "invalid");
            assert_eq!(fs::read_to_string(file(&dir)).unwrap(), broken);
        }
    }

    #[test]
    fn the_template_is_one_from_the_folder_and_null_clears_it() {
        let dir = TempDir::new().unwrap();
        let templates = dir.path().join(template::DIR);
        fs::create_dir_all(&templates).unwrap();
        fs::write(templates.join("workday.md"), "<!-- section a -->\n# A\n").unwrap();

        let settings = read(dir.path());
        assert_eq!((settings.template, settings.templates), (None, vec!["workday".to_owned()]));
        assert_eq!(set(dir.path(), TEMPLATE, json!("weekend")).unwrap_err().kind, "invalid");
        assert_eq!(set(dir.path(), TEMPLATE, json!(3)).unwrap_err().kind, "invalid");
        assert!(!templates.join("default.md").exists());
        let settings = set(dir.path(), TEMPLATE, json!("workday")).unwrap();
        assert_eq!((settings.template.as_deref(), settings.template_problem), (Some("workday"), None));

        // Broken or removed after it was picked: still named, with its
        // problem apart from the file's warnings.
        fs::write(templates.join("workday.md"), "<!-- section a -->\n<!-- section a -->\n").unwrap();
        let settings = read(dir.path());
        assert_eq!(settings.template.as_deref(), Some("workday"));
        assert!(settings.template_problem.is_some() && settings.warnings.is_empty());
        fs::remove_file(templates.join("workday.md")).unwrap();
        assert!(read(dir.path()).template_problem.is_some());

        set(dir.path(), DAY_START, json!(4)).unwrap();
        let settings = set(dir.path(), TEMPLATE, json!(null)).unwrap();
        assert_eq!((settings.template, settings.template_problem), (None, None));
        let saved: Value = serde_json::from_str(&fs::read_to_string(file(&dir)).unwrap()).unwrap();
        assert_eq!(saved, json!({"day_start": 4}));
    }

    #[test]
    fn one_to_three_triggers_ask_the_agent() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read(dir.path()).triggers, ["//", NAME_TRIGGER, "Hey"]);
        assert_eq!(set(dir.path(), TRIGGERS, json!([" // ", "{name}"])).unwrap().triggers, ["//", NAME_TRIGGER]);
        for bad in [json!([]), json!(["a", "b", "c", "d"]), json!(["hey you"]), json!(["Hey", "hey"]), json!([""]), json!("//"), json!(null)] {
            assert_eq!(set(dir.path(), TRIGGERS, bad.clone()).unwrap_err().kind, "invalid", "{bad}");
        }
        fs::write(file(&dir), r#"{"triggers": "//"}"#).unwrap();
        let settings = read(dir.path());
        assert_eq!((settings.triggers.len(), settings.warnings.len()), (3, 1));
    }

    /// Day summaries are on until turned off, and a value that is neither is a warning.
    #[test]
    fn day_summaries_are_on_until_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path()).day_summaries);
        assert!(!set(dir.path(), DAY_SUMMARIES, json!(false)).unwrap().day_summaries);
        assert!(set(dir.path(), DAY_SUMMARIES, json!(true)).unwrap().day_summaries);
        assert_eq!(set(dir.path(), DAY_SUMMARIES, json!("off")).unwrap_err().kind, "invalid");
        fs::write(file(&dir), r#"{"day_summaries": "off"}"#).unwrap();
        let settings = read(dir.path());
        assert_eq!((settings.day_summaries, settings.warnings.len()), (true, 1));
    }

    #[test]
    fn the_week_starts_on_a_named_day() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read(dir.path()).week_start, Weekday::Sun);
        assert_eq!(set(dir.path(), WEEK_START, json!("monday")).unwrap().week_start, Weekday::Mon);
        for bad in [json!("Sunday"), json!("sun"), json!(0), json!(null)] {
            assert_eq!(set(dir.path(), WEEK_START, bad).unwrap_err().kind, "invalid");
        }
        let sent = serde_json::to_value(read(dir.path())).unwrap();
        assert_eq!(sent["week_start"], "monday");
        fs::write(file(&dir), r#"{"week_start": "funday"}"#).unwrap();
        let settings = read(dir.path());
        assert_eq!((settings.week_start, settings.warnings.len()), (Weekday::Sun, 1));
    }

    #[test]
    fn a_tool_gets_its_own_config_or_null() {
        let dir = TempDir::new().unwrap();
        assert_eq!(tool_config(dir.path(), "stocks"), Value::Null);
        fs::write(file(&dir), r#"{"plugins": {"stocks": {"symbols": ["^GSPC"]}, "calendar": 3}}"#).unwrap();
        assert_eq!(tool_config(dir.path(), "stocks"), json!({"symbols": ["^GSPC"]}));
        assert_eq!(tool_config(dir.path(), "plan"), Value::Null);
        fs::write(file(&dir), "not json").unwrap();
        assert_eq!(tool_config(dir.path(), "stocks"), Value::Null);
    }

    #[test]
    fn a_tool_value_changes_only_its_own_key() {
        let dir = TempDir::new().unwrap();
        set_tool_value(dir.path(), "stocks", "symbols", json!(["^N225"])).unwrap();
        let saved = || serde_json::from_str::<Value>(&fs::read_to_string(file(&dir)).unwrap()).unwrap();
        assert_eq!(saved(), json!({"plugins": {"stocks": {"symbols": ["^N225"]}}}));

        fs::write(file(&dir), r#"{"template": "t", "plugins": {"stocks": {"symbols": ["^N225"], "mine": 1}, "other": {"a": 2}}}"#).unwrap();
        set_tool_value(dir.path(), "stocks", "symbols", json!(["^GSPC", "^N225"])).unwrap();
        assert_eq!(saved()["plugins"]["stocks"], json!({"symbols": ["^GSPC", "^N225"], "mine": 1}));
        set_tool_value(dir.path(), "stocks", "symbols", Value::Null).unwrap();
        set_tool_value(dir.path(), "stocks", "mine", Value::Null).unwrap();
        assert_eq!(saved(), json!({"template": "t", "plugins": {"other": {"a": 2}}}), "an emptied tool is removed");
        set_tool_value(dir.path(), "other", "a", Value::Null).unwrap();
        assert_eq!(saved(), json!({"template": "t"}));
        // Removing what isn't there changes nothing.
        set_tool_value(dir.path(), "stocks", "symbols", Value::Null).unwrap();
        assert_eq!(saved(), json!({"template": "t"}));

        for odd in [r#"{"plugins": [1]}"#, r#"{"plugins": {"stocks": "x"}}"#] {
            fs::write(file(&dir), odd).unwrap();
            assert_eq!(set_tool_value(dir.path(), "stocks", "symbols", json!([])).unwrap_err().kind, "invalid");
            assert_eq!(fs::read_to_string(file(&dir)).unwrap(), odd);
        }
    }

    #[test]
    fn unknown_keys_and_invalid_values_are_refused() {
        let dir = TempDir::new().unwrap();
        assert_eq!(set(dir.path(), "colour", json!("red")).unwrap_err().kind, "invalid");
        for bad in [json!(24), json!("4"), json!(null)] {
            assert_eq!(set(dir.path(), DAY_START, bad).unwrap_err().kind, "invalid");
        }
        assert!(!file(&dir).exists());
    }

    #[test]
    fn a_journal_has_an_identity_once_given_one_and_keeps_its_other_settings() {
        let dir = TempDir::new().unwrap();
        assert_eq!(identity(dir.path()), None);
        fs::write(file(&dir), "{\"template\": \"t\", \"day_start\": 4}").unwrap();
        let id = new_id().unwrap();
        assert!(is_id(&id) && id != new_id().unwrap());
        set_identity(dir.path(), &Identity { id: id.clone(), name: " Work ".into() }).unwrap();
        assert_eq!(identity(dir.path()), Some(Identity { id: id.clone(), name: "Work".into() }));
        let text = fs::read_to_string(file(&dir)).unwrap();
        assert!(text.starts_with(&format!("{{\n  \"id\": \"{id}\",\n  \"name\": \"Work\",\n  \"template\"")), "{text}");
        assert_eq!(id_in(text.as_bytes()), Some(id.clone()));
        assert_eq!(read(dir.path()).day_start, 4);

        // Renaming goes through `set`; the id can't.
        assert_eq!(set(dir.path(), NAME, json!("  Personal ")).unwrap().name.as_deref(), Some("Personal"));
        for bad in [json!(""), json!("two\nlines"), json!("x".repeat(61)), json!(null)] {
            assert_eq!(set(dir.path(), NAME, bad).unwrap_err().kind, "invalid");
        }
        assert_eq!(set(dir.path(), ID, json!(new_id().unwrap())).unwrap_err().kind, "invalid");
        assert_eq!(read(dir.path()).id.as_deref(), Some(id.as_str()));
    }

    #[test]
    fn an_id_is_exactly_j_and_sixteen_lowercase_hex() {
        for bad in ["", "j_", "j_0123456789abcde", "j_0123456789abcdef0", "j_0123456789ABCDEF", "x_0123456789abcdef", "j_../../etc/pas"] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(is_id("j_0123456789abcdef"));
        // A name falls back to the folder's when missing or unusable.
        let dir = TempDir::new().unwrap();
        fs::write(file(&dir), r#"{"id": "j_0123456789abcdef", "name": ""}"#).unwrap();
        let name = dir.path().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(identity(dir.path()).unwrap().name, name);
        assert_eq!(id_in(br#"{"id": "nope"}"#), None);
    }
}
