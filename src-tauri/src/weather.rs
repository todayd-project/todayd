//! The weather by Today in the day list: the city typed in settings, looked
//! up once and kept with this device's preferences, and the weather there
//! now (`todayd_core::weather`, `docs/areas/settings.md`, Weather). The
//! device asks the weather service itself; nothing is asked with no city.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, State};
use todayd_core::{
    journal::Result,
    weather::{self, Latest, Place, Weather},
};

use crate::{config_dir, prefs};

/// The app's one asker of the weather, and its last answer.
pub struct Sky {
    http: reqwest::Client,
    latest: Latest,
}

impl Default for Sky {
    fn default() -> Self {
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).user_agent("todayd").build().expect("a plain client");
        Self { http, latest: Latest::default() }
    }
}

/// The city set on this device, if one is.
fn place(dir: &std::path::Path) -> Option<Place> {
    serde_json::from_value(prefs::value(dir, prefs::WEATHER_PLACE)?).ok()
}

/// Sets the city whose weather Today shows: the name is looked up, and the
/// place found is kept. An empty name sets none. Resolves with the
/// preferences, `city` as the service names it; an unknown name is an error
/// and changes nothing.
#[tauri::command]
pub async fn set_city(app: AppHandle, sky: State<'_, Sky>, city: String) -> Result<prefs::Prefs> {
    let dir = config_dir(&app)?;
    let found = if city.trim().is_empty() { Value::Null } else { json!(weather::find(&sky.http, weather::GEOCODING, &city).await?) };
    prefs::set_value(&dir, prefs::WEATHER_PLACE, found)?;
    Ok(prefs::read(&dir))
}

/// The weather now in the city set; `None` with no city, or while the
/// service can't be asked and its last answer is too old (the plain sun).
#[tauri::command]
pub async fn weather(app: AppHandle, sky: State<'_, Sky>) -> Result<Option<Weather>> {
    let Some(place) = place(&config_dir(&app)?) else { return Ok(None) };
    Ok(sky.latest.weather(&sky.http, weather::FORECAST, &place, Instant::now()).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn the_place_kept_is_read_back_or_none() {
        let dir = TempDir::new().unwrap();
        assert_eq!(place(dir.path()), None);
        let harbour = Place { name: "Port Example, Freedonia".into(), latitude: 12.5, longitude: -34.25 };
        prefs::set_value(dir.path(), prefs::WEATHER_PLACE, json!(harbour)).unwrap();
        assert_eq!(place(dir.path()), Some(harbour));
        assert_eq!(prefs::read(dir.path()).city, "Port Example, Freedonia");
        // Cleared, or not a place: none, and no city.
        for other in [Value::Null, json!("Port Example"), json!({"name": "Port Example"})] {
            prefs::set_value(dir.path(), prefs::WEATHER_PLACE, other).unwrap();
            assert_eq!(place(dir.path()), None);
        }
    }
}
