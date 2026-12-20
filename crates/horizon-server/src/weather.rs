use axum::Json;
use axum::extract::{Query, State};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{ApiError, CurrentUser};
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
}

/// Prévisions d'Open-Meteo, service gratuit et sans clé : seules les coordonnées du lieu choisi lui sont envoyées.
pub async fn fetch(client: &Client, place: &Place) -> Option<Weather> {
    let mut url = Url::parse("https://api.open-meteo.com/v1/forecast").ok()?;
    url.query_pairs_mut()
        .append_pair("latitude", &place.latitude.to_string())
        .append_pair("longitude", &place.longitude.to_string())
        .append_pair("current", "temperature_2m,weather_code,is_day")
        .append_pair("daily", "temperature_2m_max,temperature_2m_min")
        .append_pair("timezone", "auto")
        .append_pair("forecast_days", "1");
    let body: Value = client
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    parse(&body, &place.name)
}

fn parse(body: &Value, place: &str) -> Option<Weather> {
    let current = &body["current"];
    Some(Weather {
        place: place.to_owned(),
        temperature: current["temperature_2m"].as_f64()?,
        code: current["weather_code"].as_i64()?,
        is_day: current["is_day"].as_i64() != Some(0),
        min: body["daily"]["temperature_2m_min"][0].as_f64()?,
        max: body["daily"]["temperature_2m_max"][0].as_f64()?,
    })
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
    let mut url = Url::parse("https://geocoding-api.open-meteo.com/v1/search").map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("name", name)
        .append_pair("count", "6")
        .append_pair("language", if query.lang == "en" { "en" } else { "fr" })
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
            "daily": { "temperature_2m_max": [9.1], "temperature_2m_min": [3.2] }
        });
        let w = parse(&body, "Rennes").unwrap();
        assert_eq!((w.code, w.is_day, w.min, w.max), (61, false, 3.2, 9.1));
        assert!(parse(&serde_json::json!({}), "x").is_none());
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
