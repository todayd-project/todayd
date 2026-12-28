//! The weather where I am, for the icon by Today in the day list: a sun on a
//! clear day, a cloud with rain under it when it rains (the developer,
//! 2026-12-28). The city is typed once in settings and found once (`find`);
//! after that only its coordinates are asked about (`now`).
//!
//! Asked of Open-Meteo, which needs no key and finds a city by its name
//! (`docs/areas/settings.md`, Weather). The device asks, not the pod, and
//! nothing is asked until a city is set. Nothing is written to the journal.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::journal::{Error, Result};

/// Where a city's name is looked up.
pub const GEOCODING: &str = "https://geocoding-api.open-meteo.com/v1/search";
/// Where the weather at a place is asked.
pub const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";

/// How long an answer is shown before the weather is asked again.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// How long an old answer still stands in while asking fails; after it, no weather (the plain sun).
const KEPT: Duration = Duration::from_secs(3 * 60 * 60);
/// A city's name as typed: one line of at most this many characters.
const NAME_MOST: usize = 80;

/// A city found: its name as the service has it ("Lisbon, Portugal"), and where it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// What the sky is doing, as few kinds as there are icons for (`SKY_ICONS` in `src/weather.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

impl Sky {
    /// The kind of a WMO weather code, as Open-Meteo gives one; `None` for a code it doesn't list.
    pub fn of(code: u64) -> Option<Self> {
        Some(match code {
            0 | 1 => Self::Clear,
            2 => Self::PartlyCloudy,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            51..=57 => Self::Drizzle,
            61..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Thunder,
            _ => return None,
        })
    }

    fn words(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::PartlyCloudy => "Partly cloudy",
            Self::Cloudy => "Cloudy",
            Self::Fog => "Fog",
            Self::Drizzle => "Drizzle",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Thunder => "Thunderstorm",
        }
    }
}

/// The weather now at a place: which icon, and a line for the icon's tooltip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Weather {
    pub sky: Sky,
    /// After sunset there: a moon in the sun's place.
    pub night: bool,
    /// "Rain, 12°C in Lisbon, Portugal".
    pub said: String,
}

/// The city typed, as it is looked up: one line, trimmed. An error for none or too long a name.
fn typed(city: &str) -> Result<&str> {
    let city = city.trim();
    if city.is_empty() || city.chars().count() > NAME_MOST || city.contains(['\n', '\r']) {
        return Err(Error::new("invalid", "Type a city's name"));
    }
    Ok(city)
}

/// The first place in a geocoding answer.
fn place_in(body: &Value) -> Option<Place> {
    let found = body.get("results")?.get(0)?;
    let name = found.get("name")?.as_str()?;
    let country = found.get("country").and_then(Value::as_str).filter(|country| !country.is_empty() && *country != name);
    Some(Place { name: country.map_or_else(|| name.to_owned(), |country| format!("{name}, {country}")), latitude: found.get("latitude")?.as_f64()?, longitude: found.get("longitude")?.as_f64()? })
}

/// The weather in a forecast answer's `current`.
fn weather_in(body: &Value, place: &Place) -> Option<Weather> {
    let current = body.get("current")?;
    let sky = Sky::of(current.get("weather_code")?.as_u64()?)?;
    let night = current.get("is_day").and_then(Value::as_u64) == Some(0);
    let said = match current.get("temperature_2m").and_then(Value::as_f64) {
        // Rounded towards a whole degree; `+ 0.0` so a little under zero isn't "-0".
        Some(degrees) => format!("{}, {}°C in {}", sky.words(), degrees.round() + 0.0, place.name),
        None => format!("{} in {}", sky.words(), place.name),
    };
    Some(Weather { sky, night, said })
}

/// The JSON a service answers `url` with.
async fn ask(http: &reqwest::Client, url: Url) -> Result<Value> {
    let failed = |e: reqwest::Error| Error::new("io", format!("The weather service couldn't be reached: {}", e.without_url()));
    let answer = http.get(url).send().await.map_err(failed)?;
    if !answer.status().is_success() {
        return Err(Error::new("io", format!("The weather service answered {}", answer.status())));
    }
    serde_json::from_str(&answer.text().await.map_err(failed)?).map_err(|_| Error::new("io", "The weather service's answer couldn't be read"))
}

/// The city of that name, asked of the service at `geocoding` (`GEOCODING`).
pub async fn find(http: &reqwest::Client, geocoding: &str, city: &str) -> Result<Place> {
    let city = typed(city)?;
    let url = Url::parse_with_params(geocoding, [("name", city), ("count", "1"), ("language", "en"), ("format", "json")]).map_err(|e| Error::new("io", e.to_string()))?;
    place_in(&ask(http, url).await?).ok_or_else(|| Error::new("not_found", format!("No city found by the name {city}")))
}

/// The weather now at `place`, asked of the service at `forecast` (`FORECAST`).
pub async fn now(http: &reqwest::Client, forecast: &str, place: &Place) -> Result<Weather> {
    let url = Url::parse_with_params(forecast, [("latitude", place.latitude.to_string()), ("longitude", place.longitude.to_string()), ("current", "weather_code,is_day,temperature_2m".to_owned())]).map_err(|e| Error::new("io", e.to_string()))?;
    weather_in(&ask(http, url).await?, place).ok_or_else(|| Error::new("io", "The weather service's answer couldn't be read"))
}

/// The last answer, kept so the service is asked at most every half hour
/// however often the app asks, and so a failure shows the answer before it
/// for a while and not nothing.
#[derive(Default)]
pub struct Latest {
    held: Mutex<Option<(Instant, Place, Weather)>>,
}

impl Latest {
    /// The weather at `place` as of `at`: the answer held while it is fresh,
    /// else a new one; when asking fails, the one held if it is of this
    /// place and not too old, else `None`.
    pub async fn weather(&self, http: &reqwest::Client, forecast: &str, place: &Place, at: Instant) -> Option<Weather> {
        let held = self.held.lock().unwrap().clone().filter(|(_, of, _)| of == place);
        let age = |asked: Instant| at.saturating_duration_since(asked);
        if let Some((asked, _, weather)) = &held && age(*asked) < FRESH {
            return Some(weather.clone());
        }
        match now(http, forecast, place).await {
            Ok(weather) => {
                *self.held.lock().unwrap() = Some((at, place.clone(), weather.clone()));
                Some(weather)
            }
            Err(_) => held.filter(|(asked, _, _)| age(*asked) < KEPT).map(|(_, _, weather)| weather),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn harbour() -> Place {
        Place { name: "Port Example, Freedonia".into(), latitude: 12.5, longitude: -34.25 }
    }

    /// A local address answering every request with `status` and `body`.
    fn serve(status: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        format!("http://{addr}/v1")
    }

    #[test]
    fn every_listed_code_has_a_sky() {
        let kinds = [(0, Sky::Clear), (1, Sky::Clear), (2, Sky::PartlyCloudy), (3, Sky::Cloudy), (45, Sky::Fog), (48, Sky::Fog), (51, Sky::Drizzle), (57, Sky::Drizzle), (61, Sky::Rain), (67, Sky::Rain), (71, Sky::Snow), (77, Sky::Snow), (80, Sky::Rain), (82, Sky::Rain), (85, Sky::Snow), (86, Sky::Snow), (95, Sky::Thunder), (99, Sky::Thunder)];
        for (code, sky) in kinds {
            assert_eq!(Sky::of(code), Some(sky), "{code}");
        }
        // A code the service doesn't list is no weather, not a guess.
        assert_eq!((Sky::of(4), Sky::of(100)), (None, None));
    }

    #[test]
    fn a_place_is_the_first_found_with_its_country() {
        let body = json!({"results": [{"name": "Port Example", "country": "Freedonia", "latitude": 12.5, "longitude": -34.25}, {"name": "Port Example", "country": "Elsewhere", "latitude": 1.0, "longitude": 2.0}]});
        assert_eq!(place_in(&body), Some(harbour()));
        // A city state is named once.
        let alone = json!({"results": [{"name": "Freedonia", "country": "Freedonia", "latitude": 1.0, "longitude": 2.0}]});
        assert_eq!(place_in(&alone).unwrap().name, "Freedonia");
        // The service leaves `results` out when it finds nothing.
        assert_eq!(place_in(&json!({"generationtime_ms": 0.5})), None);
    }

    #[test]
    fn the_weather_says_sky_degrees_and_place() {
        let rain = weather_in(&json!({"current": {"weather_code": 63, "is_day": 1, "temperature_2m": 11.6}}), &harbour()).unwrap();
        assert_eq!(rain, Weather { sky: Sky::Rain, night: false, said: "Rain, 12°C in Port Example, Freedonia".into() });
        let night = weather_in(&json!({"current": {"weather_code": 0, "is_day": 0, "temperature_2m": -0.3}}), &harbour()).unwrap();
        assert_eq!((night.sky, night.night, night.said.as_str()), (Sky::Clear, true, "Clear, 0°C in Port Example, Freedonia"));
        let bare = weather_in(&json!({"current": {"weather_code": 3}}), &harbour()).unwrap();
        assert_eq!((bare.night, bare.said.as_str()), (false, "Cloudy in Port Example, Freedonia"));
        assert_eq!(weather_in(&json!({"current": {"weather_code": 4}}), &harbour()), None);
        assert_eq!(weather_in(&json!({"error": true}), &harbour()), None);
    }

    #[tokio::test]
    async fn a_city_is_found_or_said_not_to_be() {
        let http = reqwest::Client::new();
        let found = serve("200 OK", r#"{"results":[{"name":"Port Example","country":"Freedonia","latitude":12.5,"longitude":-34.25}]}"#);
        assert_eq!(find(&http, &found, "  port example ").await.unwrap(), harbour());
        let none = find(&http, &serve("200 OK", "{}"), "Nowhereville").await.unwrap_err();
        assert_eq!((none.kind, none.message.as_str()), ("not_found", "No city found by the name Nowhereville"));
        assert_eq!(find(&http, &serve("503 Service Unavailable", ""), "Port Example").await.unwrap_err().kind, "io");
        // Nothing typed, or more than a name: refused before the service is asked.
        for city in ["", "   ", "a\nb", &"x".repeat(81)] {
            assert_eq!(find(&http, "http://127.0.0.1:1/v1", city).await.unwrap_err().kind, "invalid", "{city:?}");
        }
    }

    #[tokio::test]
    async fn the_last_answer_is_kept_half_an_hour_and_stands_in_for_three() {
        let http = reqwest::Client::new();
        let good = serve("200 OK", r#"{"current":{"weather_code":71,"is_day":1,"temperature_2m":-2.0}}"#);
        let down = serve("503 Service Unavailable", "");
        let latest = Latest::default();
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_secs(minutes * 60);
        // Nothing held and the service down: no weather.
        assert_eq!(latest.weather(&http, &down, &harbour(), start).await, None);
        let snow = latest.weather(&http, &good, &harbour(), start).await.unwrap();
        assert_eq!((snow.sky, snow.said.as_str()), (Sky::Snow, "Snow, -2°C in Port Example, Freedonia"));
        // Fresh: not asked again (the service that is down would give nothing).
        assert_eq!(latest.weather(&http, &down, &harbour(), after(29)).await, Some(snow.clone()));
        // Past half an hour it is asked; a failure shows the answer before it, for three hours.
        assert_eq!(latest.weather(&http, &down, &harbour(), after(31)).await, Some(snow.clone()));
        assert_eq!(latest.weather(&http, &down, &harbour(), after(181)).await, None);
        // Another city's answer never stands in.
        let inland = Place { name: "Inland".into(), latitude: 1.0, longitude: 2.0 };
        assert_eq!(latest.weather(&http, &down, &inland, after(1)).await, None);
        assert_eq!(latest.weather(&http, &good, &inland, after(1)).await.unwrap().said, "Snow, -2°C in Inland");
    }
}
