//! Widgets d'apps : chaque widget est une ou plusieurs requêtes `GET` (ou une requête GraphQL en lecture) et une
//! fonction qui réduit les réponses à quelques valeurs affichables sur la tuile.

mod apps;

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

pub use apps::plan;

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

/// Date civile `AAAA-MM-JJ` d'un nombre de jours depuis l'époque Unix (algorithme de H. Hinnant).
pub fn ymd(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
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
}
