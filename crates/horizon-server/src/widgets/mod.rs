//! Widgets d'apps : chaque widget est une ou plusieurs requêtes `GET` (ou une requête GraphQL en lecture) et une
//! fonction qui réduit les réponses à quelques valeurs affichables sur la tuile.

mod apps;
mod lists;

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub use apps::plan;
pub use lists::rows;

/// Lignes affichées au plus par une liste.
pub const ROWS_MAX: usize = 20;

pub struct Ctx<'a> {
    pub fields: &'a HashMap<String, String>,
    /// Jours écoulés depuis le 1er janvier 1970 (UTC).
    pub today: i64,
}

#[derive(Default)]
pub struct Request {
    /// Chemin relatif à `api.base`, requête comprise.
    pub path: String,
    pub graphql: Option<&'static str>,
    /// Variables GraphQL, ou corps JSON d'un `POST` REST (actions).
    pub body: Option<Value>,
    /// Chemin de la version précédente de l'API, essayé quand le premier répond 404.
    pub fallback: Option<&'static str>,
    /// Requête GraphQL sans les champs récents, essayée quand une version plus ancienne de l'app refuse la première.
    pub older: Option<&'static str>,
    /// Corps `application/x-www-form-urlencoded` d'un `POST` : qBittorrent refuse tout corps JSON.
    pub form: Option<String>,
}

/// Les réponses arrivent dans l'ordre des requêtes ; une réponse texte (Prometheus) est une chaîne JSON.
pub type Parser = fn(&[Value]) -> Option<Vec<Stat>>;

pub struct Plan {
    pub requests: Vec<Request>,
    pub parse: Parser,
}

pub fn supported(app: &str, widget: &str) -> bool {
    plan(
        app,
        widget,
        &Ctx {
            fields: &HashMap::new(),
            today: 0,
        },
    )
    .is_some()
}

/// Fonction qui réduit les réponses d'un widget de type liste.
pub type RowParser = fn(&[Value], &Ctx) -> Option<Vec<Row>>;

/// Ligne d'une liste affichée sur la tuile : lecture en cours, article, événement…
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Row {
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
    /// De 0 à 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Date telle que la source l'écrit : le navigateur la convertit dans le fuseau et la langue de la personne.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Fuseau de `at` et `until` quand ils n'en portent pas (agendas).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    /// Clé de l'affiche, servie par `/api/tiles/{id}/poster/{clé}` : le navigateur ne connaît ni l'adresse ni la clé
    /// de l'application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(skip)]
    pub poster_path: String,
}

impl Row {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    pub fn with_poster(mut self, path: Option<String>) -> Self {
        if let Some(path) = path {
            self.poster = Some(hex::encode(&Sha256::digest(path.as_bytes())[..8]));
            self.poster_path = path;
        }
        self
    }
}

/// Encode une valeur placée dans une adresse.
pub fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Stat {
    pub label: Label,
    pub value: Value,
    pub unit: Unit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(untagged)]
pub enum Label {
    Localized { fr: &'static str, en: &'static str },
    Text(String),
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Count,
    Percent,
    Bytes,
    BytesPerSecond,
    Celsius,
    Text,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Good,
    Warn,
    Bad,
}

impl Stat {
    pub fn new(fr: &'static str, en: &'static str, value: f64, unit: Unit) -> Self {
        Self {
            label: Label::Localized { fr, en },
            value: Value::from(value),
            unit,
            tone: None,
        }
    }

    pub fn count(fr: &'static str, en: &'static str, value: f64) -> Self {
        Self::new(fr, en, value, Unit::Count)
    }

    pub fn text(fr: &'static str, en: &'static str, value: impl Into<String>) -> Self {
        Self {
            label: Label::Localized { fr, en },
            value: Value::from(value.into()),
            unit: Unit::Text,
            tone: None,
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }

    pub fn tone_if(self, condition: bool, tone: Tone) -> Self {
        if condition { self.tone(tone) } else { self }
    }
}

/// Nombre à l'emplacement `ptr`, qu'il soit écrit comme un nombre ou comme une chaîne.
fn num(v: &Value, ptr: &str) -> Option<f64> {
    let x = v.pointer(ptr)?;
    x.as_f64().or_else(|| x.as_str()?.trim().parse().ok())
}

fn len(v: &Value, ptr: &str) -> Option<f64> {
    Some(v.pointer(ptr)?.as_array()?.len() as f64)
}

fn text<'a>(v: &'a Value, ptr: &str) -> Option<&'a str> {
    v.pointer(ptr)?.as_str()
}

fn percent(part: f64, total: f64) -> Option<f64> {
    (total > 0.0).then(|| (part / total * 100.0).clamp(0.0, 100.0))
}

/// Date civile (année, mois, jour) d'un nombre de jours depuis l'époque Unix (algorithme de H. Hinnant).
pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// L'inverse de `civil`.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn ymd(days: i64) -> String {
    let (year, month, day) = civil(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Instant UTC au format ISO 8601, depuis des secondes Unix.
pub fn stamp(secs: i64) -> String {
    let rest = secs.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        ymd(secs.div_euclid(86_400)),
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(11_016), "2000-02-29");
        assert_eq!(ymd(20_804), "2026-12-17");
        assert_eq!(ymd(-1), "1969-12-31");
        for days in [-1, 0, 11_016, 20_804, 30_000] {
            let (y, m, d) = civil(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn numbers_are_read_from_numbers_or_strings() {
        let v = serde_json::json!({ "a": { "n": 3, "s": " 4.5 ", "x": "abc" }, "l": [1, 2] });
        assert_eq!(num(&v, "/a/n"), Some(3.0));
        assert_eq!(num(&v, "/a/s"), Some(4.5));
        assert_eq!(num(&v, "/a/x"), None);
        assert_eq!(len(&v, "/l"), Some(2.0));
        assert_eq!(percent(1.0, 0.0), None);
    }

    #[test]
    fn values_are_encoded_for_urls() {
        assert_eq!(encode("/library/1?a=é"), "%2Flibrary%2F1%3Fa%3D%C3%A9");
    }
}
