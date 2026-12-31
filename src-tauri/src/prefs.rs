//! Preferences of this computer rather than of a journal: the note's text
//! size, the colour theme and which day sections are hidden. They live in the app's config folder
//! (`state.json`, beside the last opened journal), so a laptop and, later, a
//! phone can each have their own; journal settings that other writers need
//! are in `.todayd.json` instead (settings.rs).
//!
//! The file belongs to the app. Reading never fails (missing or unusable
//! values give the defaults); writing changes one key and keeps the others.

use std::{fs, ops::RangeInclusive, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use todayd_core::journal::{Error, Result, atomic_write};

pub const FILE_NAME: &str = "state.json";

const TEXT_SIZE: &str = "text_size";
pub const THEME: &str = "theme";
const SECTION_VIEW: &str = "section_view";
/// The system's timer wakes the private pod for its jobs with the app
/// closed (app-driven jobs, WAKE-6).
pub const WAKE_CLOSED: &str = "wake_closed";
/// Times shown on the 12-hour clock, `5:00 pm` (the developer, 2026-11-22).
const CLOCK_12: &str = "clock_12";
/// The left pane kept open on a wide window, never hidden by itself (the
/// developer, 2026-11-22).
const PANE_PINNED: &str = "pane_pinned";
/// The day list folded to its latest days, and how many those are (the
/// developer, 2026-11-22).
const DAYS_FOLDED: &str = "days_folded";
const DAYS_SHOWN: &str = "days_shown";
/// The Notes pane's Recent list folded to its heading (the developer, 2026-12-02).
const RECENT_FOLDED: &str = "recent_folded";
/// Which of its three emojis each weekday shows on the week's plan, Sunday
/// first (the developer, 2026-12-27; `DAY_EMOJI` in `src/sections.ts`).
const DAY_EMOJI: &str = "day_emoji";
/// The city whose weather the day list's Today shows, as it was found: its
/// name and where it is (`todayd_core::weather::Place`). Set by `set_city`
/// (weather.rs), which looks the name up, not by `set`.
pub const WEATHER_PLACE: &str = "weather_place";
const DAYS_SHOWN_RANGE: RangeInclusive<u64> = 7..=365;
/// Two weeks (the developer, 2026-12-28: three filled the pane with more
/// than a day's use wants, and one, tried, was too few); 21 until then.
const DEFAULT_DAYS_SHOWN: u32 = 14;

/// Note text sizes offered, in CSS pixels.
const TEXT_SIZES: RangeInclusive<u64> = 14..=20;
/// 17 since 2026-12-28 (the developer: 16 read a bit small on the phone,
/// then the same for a computer); `prefs.ts` has the same.
const DEFAULT_TEXT_SIZE: u32 = 17;
const THEMES: [&str; 3] = ["system", "dark", "light"];
/// The colour sets, each with a dark and a light look (`src/colors.css`,
/// which has a block for each). The default is Paper (the developer,
/// 2026-12-17; Sunrise until then).
const PALETTE: &str = "palette";
const PALETTES: [&str; 5] = ["sunrise", "dusk", "slate", "sky", "paper"];
/// A new install is light, whatever the desktop or phone is set to: the page is what the app is,
/// and on a dark desktop the first look was grey on near-black (2026-12-25; it followed the
/// system until then). "Same as the desktop" is still a choice in settings.
const DEFAULT_THEME: &str = "light";
/// The language the app's own words are in: `en`, `ko`, or `system` (the device's: Korean on
/// one set to Korean, English on any other). The page words itself (`src/i18n.tsx`).
pub const LANGUAGE: &str = "language";
const LANGUAGES: [&str; 3] = ["system", "en", "ko"];
/// English until one is chosen (the developer, 2027-01-01), not the device's: a phone set to
/// Korean doesn't turn Korean by itself.
const DEFAULT_LANGUAGE: &str = "en";
const DEFAULT_PALETTE: &str = "paper";

/// Which day sections are hidden, on every day. "Show all" and "Hide all" set
/// the default, so it also covers sections that no day seen so far has.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SectionView {
    pub hidden_by_default: bool,
    /// The ids of the sections that differ from the default.
    pub except: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Prefs {
    /// The note's text size in CSS pixels (14 to 20).
    pub text_size: u32,
    /// `system` (follow the desktop), `dark` or `light`.
    pub theme: String,
    /// The colour set, one of `PALETTES` (the developer, 2026-11-22: more
    /// looks to change to).
    pub palette: String,
    /// The language of the app's own words: `system`, `en` or `ko`.
    pub language: String,
    /// A language has been chosen on this device. Until it has, the app asks, before anything
    /// else, at its start (`src/LanguagePick.tsx`).
    pub language_chosen: bool,
    pub section_view: SectionView,
    /// The private pod is woken for its jobs with the app closed, by a
    /// timer of the system's (on by default).
    pub wake_closed: bool,
    /// Times shown on the 12-hour clock (`5:00 pm`), not the 24-hour one
    /// (`17:00`). Only what is shown: files keep `HH:MM`.
    pub clock_12: bool,
    /// The left pane pinned: open at all times on a wide window, not hidden
    /// after the note is used, or by Esc. Unpinned, it hides as
    /// before. Pinned until the pin button says otherwise, so a new install
    /// starts with the pane open.
    pub pane_pinned: bool,
    /// The day list shows its latest `days_shown` days, the rest folded
    /// under a row "Earlier"; unfolded, every day. The fold is kept.
    pub days_folded: bool,
    /// How many days the folded list shows besides today (7 to 365).
    pub days_shown: u32,
    /// The Notes pane's Recent list is folded to its heading; kept.
    pub recent_folded: bool,
    /// Which of its three emojis each weekday shows on the week's plan: seven numbers from 0 to 2, Sunday first.
    pub day_emoji: Vec<u8>,
    /// The city whose weather Today's icon shows, as the weather service names it; empty for none.
    pub city: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { text_size: DEFAULT_TEXT_SIZE, theme: DEFAULT_THEME.into(), palette: DEFAULT_PALETTE.into(), language: DEFAULT_LANGUAGE.into(), language_chosen: false, section_view: SectionView::default(), wake_closed: true, clock_12: false, pane_pinned: true, days_folded: true, days_shown: DEFAULT_DAYS_SHOWN, recent_folded: false, day_emoji: vec![0; 7], city: String::new() }
    }
}

/// The preferences in the config folder `dir`.
pub fn read(dir: &Path) -> Prefs {
    let map = read_map(dir);
    let defaults = Prefs::default();
    Prefs {
        text_size: map.get(TEXT_SIZE).and_then(text_size).unwrap_or(defaults.text_size),
        theme: map.get(THEME).and_then(theme).unwrap_or(defaults.theme),
        palette: map.get(PALETTE).and_then(palette).unwrap_or(defaults.palette),
        language: map.get(LANGUAGE).and_then(language).unwrap_or(defaults.language),
        language_chosen: map.get(LANGUAGE).and_then(language).is_some(),
        section_view: map.get(SECTION_VIEW).and_then(section_view).unwrap_or(defaults.section_view),
        wake_closed: map.get(WAKE_CLOSED).and_then(Value::as_bool).unwrap_or(defaults.wake_closed),
        clock_12: map.get(CLOCK_12).and_then(Value::as_bool).unwrap_or(defaults.clock_12),
        pane_pinned: map.get(PANE_PINNED).and_then(Value::as_bool).unwrap_or(defaults.pane_pinned),
        days_folded: map.get(DAYS_FOLDED).and_then(Value::as_bool).unwrap_or(defaults.days_folded),
        days_shown: map.get(DAYS_SHOWN).and_then(days_shown).unwrap_or(defaults.days_shown),
        recent_folded: map.get(RECENT_FOLDED).and_then(Value::as_bool).unwrap_or(defaults.recent_folded),
        day_emoji: map.get(DAY_EMOJI).and_then(day_emoji).unwrap_or(defaults.day_emoji),
        city: map.get(WEATHER_PLACE).and_then(|place| place.get("name")?.as_str().map(String::from)).unwrap_or(defaults.city),
    }
}

/// Changes one preference and returns them all as they now are.
pub fn set(dir: &Path, key: &str, value: Value) -> Result<Prefs> {
    let valid = match key {
        TEXT_SIZE => text_size(&value).is_some(),
        THEME => theme(&value).is_some(),
        PALETTE => palette(&value).is_some(),
        LANGUAGE => language(&value).is_some(),
        SECTION_VIEW => section_view(&value).is_some(),
        WAKE_CLOSED | CLOCK_12 | PANE_PINNED | DAYS_FOLDED | RECENT_FOLDED => value.is_boolean(),
        DAYS_SHOWN => days_shown(&value).is_some(),
        DAY_EMOJI => day_emoji(&value).is_some(),
        _ => return Err(Error::new("invalid", format!("Unknown preference: {key}"))),
    };
    if !valid {
        return Err(Error::new("invalid", format!("Not a valid {key}: {value}")));
    }
    set_value(dir, key, value)?;
    Ok(read(dir))
}

/// A value stored in the file, for keys outside the preferences (the last journal).
pub fn value(dir: &Path, key: &str) -> Option<Value> {
    read_map(dir).remove(key)
}

/// Stores one value in the file, keeping every other key.
pub fn set_value(dir: &Path, key: &str, value: Value) -> Result<()> {
    let mut map = read_map(dir);
    map.insert(key.to_string(), value);
    fs::create_dir_all(dir)?;
    atomic_write(&dir.join(FILE_NAME), Value::Object(map).to_string().as_bytes())?;
    Ok(())
}

/// The file's keys; empty if it is missing or isn't a JSON object.
fn read_map(dir: &Path) -> Map<String, Value> {
    match fs::read_to_string(dir.join(FILE_NAME)).map(|text| serde_json::from_str(&text)) {
        Ok(Ok(Value::Object(map))) => map,
        _ => Map::new(),
    }
}

fn days_shown(value: &Value) -> Option<u32> {
    value.as_u64().filter(|d| DAYS_SHOWN_RANGE.contains(d)).map(|d| d as u32)
}

fn day_emoji(value: &Value) -> Option<Vec<u8>> {
    let picks: Vec<u8> = serde_json::from_value(value.clone()).ok()?;
    (picks.len() == 7 && picks.iter().all(|pick| *pick < 3)).then_some(picks)
}

fn text_size(value: &Value) -> Option<u32> {
    value.as_u64().filter(|s| TEXT_SIZES.contains(s)).map(|s| s as u32)
}

fn theme(value: &Value) -> Option<String> {
    value.as_str().filter(|t| THEMES.contains(t)).map(String::from)
}

fn language(value: &Value) -> Option<String> {
    value.as_str().filter(|l| LANGUAGES.contains(l)).map(String::from)
}

fn palette(value: &Value) -> Option<String> {
    value.as_str().filter(|p| PALETTES.contains(p)).map(String::from)
}

fn section_view(value: &Value) -> Option<SectionView> {
    serde_json::from_value(value.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn defaults_without_a_file_or_with_bad_values() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read(dir.path()), Prefs::default());
        // A new install is light, in Paper; one that chose to follow the system still does.
        assert_eq!((Prefs::default().theme.as_str(), Prefs::default().palette.as_str()), ("light", "paper"));
        fs::write(dir.path().join(FILE_NAME), r#"{"theme": "system"}"#).unwrap();
        assert_eq!(read(dir.path()).theme, "system");
        fs::write(dir.path().join(FILE_NAME), r#"{"text_size": 99, "theme": "pink", "section_view": "markets"}"#).unwrap();
        assert_eq!(read(dir.path()), Prefs::default());
        fs::write(dir.path().join(FILE_NAME), "not json").unwrap();
        assert_eq!(read(dir.path()), Prefs::default());
    }

    #[test]
    fn the_language_is_english_until_one_is_chosen() {
        let dir = TempDir::new().unwrap();
        // None chosen yet: English, and the app asks.
        assert_eq!((read(dir.path()).language.as_str(), read(dir.path()).language_chosen), ("en", false));
        for language in ["ko", "en", "system"] {
            let prefs = set(dir.path(), LANGUAGE, json!(language)).unwrap();
            assert_eq!((prefs.language.as_str(), prefs.language_chosen), (language, true));
        }
        // Another preference set doesn't count as a language chosen.
        let other = TempDir::new().unwrap();
        assert!(!set(other.path(), THEME, json!("dark")).unwrap().language_chosen);
        // A language the app has no words in is not taken, sent now or found saved.
        assert!(set(dir.path(), LANGUAGE, json!("fr")).is_err());
        fs::write(dir.path().join(FILE_NAME), r#"{"language": "fr"}"#).unwrap();
        assert_eq!((read(dir.path()).language.as_str(), read(dir.path()).language_chosen), ("en", false));
    }

    #[test]
    fn the_text_is_17_until_set_and_from_14_to_20() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read(dir.path()).text_size, 17);
        for size in [14, 20] {
            assert_eq!(set(dir.path(), TEXT_SIZE, json!(size)).unwrap().text_size, size);
        }
        // A size no longer offered, saved before or sent now: not taken.
        for size in [13, 21] {
            assert!(set(dir.path(), TEXT_SIZE, json!(size)).is_err(), "{size}");
            fs::write(dir.path().join(FILE_NAME), format!(r#"{{"text_size": {size}}}"#)).unwrap();
            assert_eq!(read(dir.path()).text_size, 17, "{size}");
        }
    }

    #[test]
    fn set_keeps_other_keys() {
        let dir = TempDir::new().unwrap();
        set_value(dir.path(), "last_journal", json!("/home/me/My Journal")).unwrap();
        let prefs = set(dir.path(), THEME, json!("light")).unwrap();
        assert_eq!(prefs, Prefs { text_size: 17, theme: "light".into(), palette: "paper".into(), language: "en".into(), language_chosen: false, section_view: SectionView::default(), wake_closed: true, clock_12: false, pane_pinned: true, days_folded: true, days_shown: 14, recent_folded: false, day_emoji: vec![0; 7], city: String::new() });
        // A weekday's emoji is one of its three.
        assert_eq!(set(dir.path(), DAY_EMOJI, json!([0, 2, 1, 0, 0, 0, 1])).unwrap().day_emoji, [0, 2, 1, 0, 0, 0, 1]);
        assert!(set(dir.path(), DAY_EMOJI, json!([0, 3, 0, 0, 0, 0, 0])).is_err());
        assert!(set(dir.path(), DAY_EMOJI, json!([0, 1])).is_err());
        assert!(set(dir.path(), CLOCK_12, json!(true)).unwrap().clock_12);
        assert_eq!(set(dir.path(), PALETTE, json!("dusk")).unwrap().palette, "dusk");
        assert!(set(dir.path(), PALETTE, json!("neon")).is_err());
        // The pane is pinned until it is unpinned, and a later start reads it unpinned.
        assert!(read(dir.path()).pane_pinned);
        assert!(!set(dir.path(), PANE_PINNED, json!(false)).unwrap().pane_pinned && !read(dir.path()).pane_pinned);
        assert!(set(dir.path(), PANE_PINNED, json!(true)).unwrap().pane_pinned);
        assert!(set(dir.path(), PANE_PINNED, json!("yes")).is_err());
        // The day list's fold, and how many days it shows: kept within its bounds.
        assert!(!set(dir.path(), DAYS_FOLDED, json!(false)).unwrap().days_folded);
        // Recent's fold is kept, and read back by a later start.
        assert!(set(dir.path(), RECENT_FOLDED, json!(true)).unwrap().recent_folded && read(dir.path()).recent_folded);
        assert!(set(dir.path(), RECENT_FOLDED, json!(1)).is_err());
        assert_eq!(set(dir.path(), DAYS_SHOWN, json!(30)).unwrap().days_shown, 30);
        assert!(set(dir.path(), DAYS_SHOWN, json!(3)).is_err() && set(dir.path(), DAYS_SHOWN, json!(1000)).is_err());
        assert!(!set(dir.path(), WAKE_CLOSED, json!(false)).unwrap().wake_closed);
        let prefs = set(dir.path(), TEXT_SIZE, json!(20)).unwrap();
        assert_eq!(prefs.text_size, 20);
        let prefs = set(dir.path(), SECTION_VIEW, json!({"hidden_by_default": true, "except": ["markets"]})).unwrap();
        assert_eq!(prefs.section_view, SectionView { hidden_by_default: true, except: vec!["markets".into()] });
        assert_eq!(prefs.text_size, 20);
        assert_eq!(value(dir.path(), "last_journal"), Some(json!("/home/me/My Journal")));
        // The city is the name of the place found; it is set by its own command, which looks it up.
        set_value(dir.path(), WEATHER_PLACE, json!({"name": "Port Example, Freedonia", "latitude": 12.5, "longitude": -34.25})).unwrap();
        assert_eq!(read(dir.path()).city, "Port Example, Freedonia");
        assert!(set(dir.path(), WEATHER_PLACE, json!("Port Example")).is_err());
        set_value(dir.path(), WEATHER_PLACE, Value::Null).unwrap();
        assert_eq!(read(dir.path()).city, "");
    }

    #[test]
    fn set_refuses_bad_values() {
        let dir = TempDir::new().unwrap();
        assert!(set(dir.path(), TEXT_SIZE, json!(11)).is_err());
        assert!(set(dir.path(), THEME, json!("pink")).is_err());
        assert!(set(dir.path(), SECTION_VIEW, json!({"hidden_by_default": true, "except": [1]})).is_err());
        assert!(set(dir.path(), "font", json!("Comic Sans")).is_err());
        assert!(!dir.path().join(FILE_NAME).exists());
    }
}
