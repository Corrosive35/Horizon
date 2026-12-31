use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{ApiError, CurrentUser, LANGUAGES};
use crate::app::AppState;

const PLACE_NAME_MAX: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl Place {
    pub fn is_valid(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty()
            && name.chars().count() <= PLACE_NAME_MAX
            && !name.chars().any(char::is_control)
            && (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Weather {
    pub place: String,
    pub temperature: f64,
    /// Code météo de l'OMM (0 ciel clair… 95 orage), traduit en icône par l'interface.
    pub code: i64,
    pub is_day: bool,
    pub min: f64,
    pub max: f64,
    /// Aujourd'hui et les trois jours suivants.
    pub days: Vec<Day>,
    /// Heures locales du lieu (`AAAA-MM-JJTHH:MM`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunrise: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub air: Option<Air>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Day {
    pub date: String,
    pub code: i64,
    pub min: f64,
    pub max: f64,
    /// Probabilité de pluie, en pourcentage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rain: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Air {
    /// Indice européen de qualité de l'air (0 à 20 : bon, plus de 100 : extrêmement mauvais).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aqi: Option<f64>,
    /// Grains par mètre cube, pour les pollens présents. Open-Meteo ne les donne qu'en Europe.
    pub pollens: BTreeMap<&'static str, f64>,
}

const POLLENS: [&str; 6] = ["alder", "birch", "grass", "mugwort", "olive", "ragweed"];

/// Prévisions d'Open-Meteo, service gratuit et sans clé : seules les coordonnées du lieu choisi lui sont envoyées.
pub async fn fetch(client: &Client, place: &Place) -> Option<Weather> {
    let at = |base: &str| -> Option<Url> {
        let mut url = Url::parse(base).ok()?;
        url.query_pairs_mut()
            .append_pair("latitude", &place.latitude.to_string())
            .append_pair("longitude", &place.longitude.to_string())
            .append_pair("timezone", "auto");
        Some(url)
    };
    let mut forecast = at("https://api.open-meteo.com/v1/forecast")?;
    forecast
        .query_pairs_mut()
        .append_pair("current", "temperature_2m,weather_code,is_day")
        .append_pair(
            "daily",
            "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset",
        )
        .append_pair("forecast_days", "4");
    let mut air = at("https://air-quality-api.open-meteo.com/v1/air-quality")?;
    let pollens = POLLENS.map(|p| format!("{p}_pollen")).join(",");
    air.query_pairs_mut()
        .append_pair("current", &format!("european_aqi,{pollens}"));
    let (forecast, air) = tokio::join!(json(client, forecast), json(client, air));
    let mut weather = parse(&forecast?, &place.name)?;
    weather.air = air.as_ref().and_then(parse_air);
    Some(weather)
}

async fn json(client: &Client, url: Url) -> Option<Value> {
    let response = client.get(url).send().await.ok()?;
    response.error_for_status().ok()?.json().await.ok()
}

fn parse(body: &Value, place: &str) -> Option<Weather> {
    let (current, daily) = (&body["current"], &body["daily"]);
    let first = |key: &str| daily[key][0].as_str().map(str::to_owned);
    let day = |i: usize| {
        Some(Day {
            date: daily["time"][i].as_str()?.to_owned(),
            code: daily["weather_code"][i].as_i64()?,
            min: daily["temperature_2m_min"][i].as_f64()?,
            max: daily["temperature_2m_max"][i].as_f64()?,
            rain: daily["precipitation_probability_max"][i].as_f64(),
        })
    };
    Some(Weather {
        place: place.to_owned(),
        temperature: current["temperature_2m"].as_f64()?,
        code: current["weather_code"].as_i64()?,
        is_day: current["is_day"].as_i64() != Some(0),
        min: daily["temperature_2m_min"][0].as_f64()?,
        max: daily["temperature_2m_max"][0].as_f64()?,
        days: (0..4).filter_map(day).collect(),
        sunrise: first("sunrise"),
        sunset: first("sunset"),
        air: None,
    })
}

fn parse_air(body: &Value) -> Option<Air> {
    let current = body.get("current")?;
    let air = Air {
        aqi: current["european_aqi"].as_f64(),
        pollens: POLLENS
            .into_iter()
            .filter_map(|p| Some((p, current[format!("{p}_pollen")].as_f64().filter(|v| *v > 0.0)?)))
            .collect(),
    };
    (air.aqi.is_some() || !air.pollens.is_empty()).then_some(air)
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    q: String,
    #[serde(default)]
    lang: String,
}

#[derive(Debug, Serialize)]
pub struct Found {
    #[serde(flatten)]
    place: Place,
    detail: String,
}

pub async fn search(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<Found>>, ApiError> {
    let name = query.q.trim();
    if name.chars().count() < 2 || name.chars().count() > PLACE_NAME_MAX {
        return Ok(Json(Vec::new()));
    }
    let client = state
        .http
        .clone()
        .ok_or_else(|| ApiError::internal("client HTTP indisponible"))?;
    let lang = LANGUAGES.iter().find(|l| **l == query.lang).unwrap_or(&"en");
    let mut url = Url::parse("https://geocoding-api.open-meteo.com/v1/search").map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("name", name)
        .append_pair("count", "6")
        .append_pair("language", lang)
        .append_pair("format", "json");
    let body: Value = async { client.get(url).send().await?.error_for_status()?.json().await }
        .await
        .map_err(|_| {
            ApiError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                "weather_unavailable",
                "Service météo injoignable depuis le serveur.",
            )
        })?;
    let found = body["results"]
        .as_array()
        .map(|results| {
            results
                .iter()
                .filter_map(|r| {
                    let detail = [&r["admin1"], &r["country"]]
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    Some(Found {
                        place: Place {
                            name: r["name"].as_str()?.to_owned(),
                            latitude: r["latitude"].as_f64()?,
                            longitude: r["longitude"].as_f64()?,
                        },
                        detail,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forecast_is_parsed() {
        let body = serde_json::json!({
            "current": { "temperature_2m": 7.4, "weather_code": 61, "is_day": 0 },
            "daily": {
                "time": ["2026-12-22", "2026-12-23"],
                "weather_code": [61, 3],
                "temperature_2m_max": [9.1, 10.0],
                "temperature_2m_min": [3.2, 5.5],
                "precipitation_probability_max": [100, null],
                "sunrise": ["2026-12-22T08:41", "2026-12-23T08:42"],
                "sunset": ["2026-12-22T16:56", "2026-12-23T16:57"]
            }
        });
        let w = parse(&body, "Rennes").unwrap();
        assert_eq!((w.code, w.is_day, w.min, w.max), (61, false, 3.2, 9.1));
        assert_eq!(w.days.len(), 2);
        assert_eq!((w.days[0].rain, w.days[1].rain), (Some(100.0), None));
        assert_eq!(w.sunset.as_deref(), Some("2026-12-22T16:56"));
        assert!(parse(&serde_json::json!({}), "x").is_none());
    }

    #[test]
    fn air_keeps_only_present_pollens() {
        let air = parse_air(&serde_json::json!({
            "current": { "european_aqi": 59, "grass_pollen": 0.0, "birch_pollen": 12.5, "olive_pollen": null }
        }))
        .unwrap();
        assert_eq!(air.aqi, Some(59.0));
        assert_eq!(air.pollens, BTreeMap::from([("birch", 12.5)]));
        assert_eq!(parse_air(&serde_json::json!({ "current": {} })), None);
    }

    #[test]
    fn places_are_validated() {
        let ok = Place {
            name: "Rennes".into(),
            latitude: 48.1,
            longitude: -1.68,
        };
        assert!(ok.is_valid());
        assert!(
            !Place {
                latitude: 91.0,
                ..ok.clone()
            }
            .is_valid()
        );
        assert!(!Place { name: " ".into(), ..ok }.is_valid());
    }
}
