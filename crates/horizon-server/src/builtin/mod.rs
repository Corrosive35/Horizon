//! Widgets sans application : flux RSS, agenda, note, compte à rebours, infos du jour, donnée d'une API. Chacun a sa
//! fiche dans le catalogue (`builtin = true`) : saisie, chiffrement, cache et export sont ceux des applications.

mod feed;
mod ical;

use std::collections::{BTreeMap, HashMap};

use reqwest::{Client, Url};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::api::ApiError;
use crate::live::{MAX_BODY, Problem, read};
use crate::net;
use crate::widgets::{Label, ROWS_MAX, Row, Stat, Unit, ymd};

/// Seul widget de chaque fiche.
pub const WIDGET: &str = "main";

const FEEDS_MAX: usize = 8;
const AGENDA_DAYS: i64 = 14;

const HOLIDAYS: &str = "https://calendrier.api.gouv.fr/jours-feries/metropole.json";
const SCHOOL: &str =
    "https://data.education.gouv.fr/api/explore/v2.1/catalog/datasets/fr-en-calendrier-scolaire/records";
const TEMPO: &str = "https://www.api-couleur-tempo.fr/api/jourTempo";

#[derive(Debug, Default)]
pub struct Content {
    pub stats: Vec<Stat>,
    pub rows: Vec<Row>,
    pub text: Option<String>,
}

pub fn exists(app: &str) -> bool {
    matches!(app, "rss" | "agenda" | "note" | "countdown" | "day-info" | "json-api")
}

fn value<'a>(fields: &'a HashMap<String, String>, id: &str) -> &'a str {
    fields.get(id).map_or("", |v| v.trim())
}

fn lines(raw: &str) -> impl Iterator<Item = &str> {
    raw.lines().map(str::trim).filter(|l| !l.is_empty())
}

/// Adresse lue par le serveur ; `webcal://` est la forme donnée par la plupart des agendas.
fn address(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    let raw = match raw.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("webcal") => format!("https://{rest}"),
        _ => raw.to_owned(),
    };
    let url = Url::parse(&raw).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

/// `Nom: valeur`, en-tête d'authentification d'une API.
fn header(raw: &str) -> Option<(reqwest::header::HeaderName, reqwest::header::HeaderValue)> {
    let (name, value) = raw.split_once(':')?;
    let mut value = reqwest::header::HeaderValue::from_str(value.trim()).ok()?;
    value.set_sensitive(true);
    Some((name.trim().parse().ok()?, value))
}

/// Contrôle des valeurs saisies, avant leur enregistrement.
pub fn check(app: &str, clear: &BTreeMap<String, String>, secrets: &BTreeMap<String, String>) -> Result<(), ApiError> {
    let field = |id: &str| clear.get(id).map_or("", String::as_str);
    let addresses_ok = match app {
        "rss" => lines(field("feeds")).all(|l| address(l).is_some()),
        "agenda" => secrets.values().all(|v| address(v).is_some()),
        "json-api" => address(field("address")).is_some(),
        _ => true,
    };
    if !addresses_ok {
        return Err(ApiError::invalid(
            "url_invalid",
            "Adresse invalide : elle doit commencer par http:// ou https://.",
        ));
    }
    if app == "rss" && lines(field("feeds")).count() > FEEDS_MAX {
        return Err(ApiError::invalid(
            "feeds_too_many",
            format!("Un flux par ligne, {FEEDS_MAX} au plus."),
        ));
    }
    if secrets.get("header").is_some_and(|h| header(h).is_none()) {
        return Err(ApiError::invalid(
            "header_invalid",
            "En-tête invalide : écrivez-le sous la forme « Nom: valeur ».",
        ));
    }
    Ok(())
}

/// `follow` suit les redirections, fréquentes pour un flux ; `strict` ne les suit pas : il porte une clé.
pub async fn run(
    app: &str,
    fields: &HashMap<String, String>,
    follow: Option<&Client>,
    strict: Option<&Client>,
    today: i64,
) -> Result<Content, Problem> {
    let client = |c: Option<&Client>| c.cloned().ok_or_else(|| Problem::new("unreachable"));
    match app {
        "note" => Ok(Content {
            text: Some(value(fields, "text").to_owned()),
            ..Content::default()
        }),
        "countdown" => Ok(Content {
            rows: vec![Row {
                at: Some(value(fields, "date").to_owned()),
                all_day: true,
                ..Row::default()
            }],
            ..Content::default()
        }),
        "rss" => rss(&client(follow)?, value(fields, "feeds")).await,
        "agenda" => agenda(&client(follow)?, fields, today).await,
        "day-info" => day_info(&client(follow)?, fields, today).await,
        "json-api" => json_api(&client(strict)?, fields).await,
        _ => Err(Problem::new("bad_response")),
    }
}

async fn download(client: &Client, url: Url) -> Result<Vec<u8>, Problem> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| Problem::new(net::failure(&e)))?;
    crate::live::check(response.status().as_u16())?;
    read(response, MAX_BODY).await
}

/// Lit plusieurs sources à la fois. Une source en panne n'efface pas les autres ; l'erreur n'est montrée que si
/// aucune ne répond.
async fn gather<T, F>(client: &Client, urls: Vec<Url>, parse: F) -> Result<Vec<T>, Problem>
where
    F: Fn(&[u8]) -> Option<T>,
{
    let mut jobs = JoinSet::new();
    for url in urls {
        let client = client.clone();
        jobs.spawn(async move { download(&client, url).await });
    }
    let mut found = Vec::new();
    let mut problem = Problem::new("no_source");
    while let Some(done) = jobs.join_next().await {
        let Ok(body) = done else { continue };
        match body.map(|b| parse(&b)) {
            Ok(Some(value)) => found.push(value),
            Ok(None) => problem = Problem::new("bad_response"),
            Err(p) => problem = p,
        }
    }
    if found.is_empty() { Err(problem) } else { Ok(found) }
}

async fn rss(client: &Client, feeds: &str) -> Result<Content, Problem> {
    let urls = lines(feeds).filter_map(address).take(FEEDS_MAX).collect();
    let rows = gather(client, urls, feed::parse).await?.into_iter().flatten().collect();
    Ok(Content {
        rows,
        ..Content::default()
    })
}

async fn agenda(client: &Client, fields: &HashMap<String, String>, today: i64) -> Result<Content, Problem> {
    let urls = ["calendar_1", "calendar_2", "calendar_3"]
        .iter()
        .filter_map(|id| address(value(fields, id)))
        .collect();
    // La veille comprise : l'heure du serveur est en UTC, celle de la personne peut être en retard.
    let parse = |body: &[u8]| ical::parse(&String::from_utf8_lossy(body), today - 1, today + AGENDA_DAYS);
    let mut rows: Vec<Row> = gather(client, urls, parse).await?.into_iter().flatten().collect();
    rows.sort_by(|a, b| a.at.cmp(&b.at));
    rows.truncate(2 * ROWS_MAX);
    Ok(Content {
        rows,
        ..Content::default()
    })
}

async fn json(client: &Client, url: Url) -> Result<Value, Problem> {
    serde_json::from_slice(&download(client, url).await?).map_err(|_| Problem::new("bad_response"))
}

/// Jours fériés et vacances scolaires (API publiques de l'État), couleur Tempo (service tiers, sans clé).
async fn day_info(client: &Client, fields: &HashMap<String, String>, today: i64) -> Result<Content, Problem> {
    let date = ymd(today);
    let zone = value(fields, "zone");
    let holidays = async {
        let url = Url::parse(HOLIDAYS).map_err(|_| Problem::new("bad_response"))?;
        json(client, url).await.map(|v| next_holiday(&v, &date))
    };
    let school = async {
        if zone.is_empty() || zone == "none" {
            return Ok(None);
        }
        let filter = format!("zones=\"{}\" and end_date>=\"{date}\"", zone_name(zone));
        let query = [("where", filter.as_str()), ("order_by", "start_date"), ("limit", "50")];
        let url = Url::parse_with_params(SCHOOL, query).map_err(|_| Problem::new("bad_response"))?;
        json(client, url).await.map(|v| next_break(&v))
    };
    let tempo = async {
        if value(fields, "tempo") != "yes" {
            return Ok(None);
        }
        let day = |name: &str| Url::parse(&format!("{TEMPO}/{name}")).map_err(|_| Problem::new("bad_response"));
        let (today, tomorrow) = (day("today")?, day("tomorrow")?);
        let (now, next) = tokio::join!(json(client, today), json(client, tomorrow));
        let color = |v: &Value| tempo_color(v["codeJour"].as_i64());
        Ok::<_, Problem>(Some(Row {
            detail: next.as_ref().map_or("unknown", color).to_owned(),
            kind: Some("tempo"),
            ..Row::new(now.as_ref().map(color).map_err(Clone::clone)?)
        }))
    };
    let mut problem = None;
    let mut rows = Vec::new();
    let (holidays, school, tempo) = tokio::join!(holidays, school, tempo);
    for result in [tempo, school, holidays] {
        match result {
            Ok(row) => rows.extend(row),
            Err(p) => problem = Some(p),
        }
    }
    match problem {
        Some(problem) if rows.is_empty() => Err(problem),
        _ => Ok(Content {
            rows,
            ..Content::default()
        }),
    }
}

fn zone_name(zone: &str) -> &'static str {
    match zone {
        "a" => "Zone A",
        "b" => "Zone B",
        "c" => "Zone C",
        _ => "Corse",
    }
}

fn tempo_color(code: Option<i64>) -> &'static str {
    match code {
        Some(1) => "blue",
        Some(2) => "white",
        Some(3) => "red",
        _ => "unknown",
    }
}

fn next_holiday(all: &Value, today: &str) -> Option<Row> {
    let (date, name) = all
        .as_object()?
        .iter()
        .filter(|(date, _)| date.as_str() >= today)
        .min_by_key(|(date, _)| date.as_str())?;
    Some(Row {
        kind: Some("holiday"),
        at: Some(date.clone()),
        all_day: true,
        ..Row::new(name.as_str()?)
    })
}

/// Le calendrier a une ligne par académie, et des dates propres aux enseignants.
fn next_break(body: &Value) -> Option<Row> {
    let found = body["results"]
        .as_array()?
        .iter()
        .filter(|r| r["population"] != "Enseignants")
        .min_by_key(|r| r["start_date"].as_str().unwrap_or("9"))?;
    Some(Row {
        kind: Some("school"),
        at: found["start_date"].as_str().map(str::to_owned),
        until: found["end_date"].as_str().map(str::to_owned),
        ..Row::new(found["description"].as_str()?)
    })
}

async fn json_api(client: &Client, fields: &HashMap<String, String>) -> Result<Content, Problem> {
    let url = address(value(fields, "address")).ok_or_else(|| Problem::new("bad_response"))?;
    let mut request = client.get(url).header(reqwest::header::ACCEPT, "application/json");
    if let Some((name, value)) = header(value(fields, "header")) {
        request = request.header(name, value);
    }
    let response = request.send().await.map_err(|e| Problem::new(net::failure(&e)))?;
    crate::live::check(response.status().as_u16())?;
    let data = read(response, MAX_BODY).await?;
    let body: Value = serde_json::from_slice(&data).map_err(|_| Problem::new("bad_response"))?;
    let (path, label) = (value(fields, "path"), value(fields, "label"));
    let stat = pick(&body, path, label, value(fields, "unit"));
    Ok(Content {
        stats: vec![stat.ok_or_else(|| Problem::new("not_found"))?],
        ..Content::default()
    })
}

/// Valeur à l'emplacement `a.b.0.c` ; une liste donne son nombre d'éléments.
fn pick(body: &Value, path: &str, label: &str, unit: &str) -> Option<Stat> {
    let mut steps = path.split('.').map(str::trim).filter(|s| !s.is_empty());
    let found = steps.try_fold(body, |v, step| match v {
        Value::Array(list) => list.get(step.parse::<usize>().ok()?),
        _ => v.get(step),
    })?;
    let unit = match unit {
        "percent" => Unit::Percent,
        "bytes" => Unit::Bytes,
        "celsius" => Unit::Celsius,
        _ => Unit::Count,
    };
    let (value, unit) = match found {
        Value::Array(list) => (Value::from(list.len()), Unit::Count),
        Value::Number(_) => (found.clone(), unit),
        Value::String(s) => match s.trim().parse::<f64>() {
            Ok(n) if n.is_finite() => (Value::from(n), unit),
            _ => (Value::from(s.chars().take(100).collect::<String>()), Unit::Text),
        },
        Value::Bool(b) => (Value::from(if *b { "✓" } else { "✗" }), Unit::Text),
        _ => return None,
    };
    Some(Stat {
        label: Label::Text(label.to_owned()),
        value,
        unit,
        tone: None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn addresses_are_checked() {
        let calendar = address("webcal://a.example/x.ics").unwrap();
        assert_eq!(calendar.as_str(), "https://a.example/x.ics");
        assert!(address("file:///etc/passwd").is_none());
        assert!(address("exemple.fr/flux").is_none());
        let fields = |id: &str, value: &str| BTreeMap::from([(id.to_owned(), value.to_owned())]);
        let none = BTreeMap::new();
        let two = "https://a.example/1\n\nhttps://a.example/2";
        assert!(check("rss", &fields("feeds", two), &none).is_ok());
        assert!(check("rss", &fields("feeds", "ftp://a.example"), &none).is_err());
        let many = "https://a.example\n".repeat(FEEDS_MAX + 1);
        assert!(check("rss", &fields("feeds", &many), &none).is_err());
        let api = fields("address", "https://a.example");
        assert!(check("json-api", &api, &fields("header", "X-Api-Key: abc")).is_ok());
        assert!(check("json-api", &api, &fields("header", "abc")).is_err());
    }

    #[test]
    fn values_are_picked_in_json() {
        let body = json!({ "data": { "list": [{ "size": "12.5" }, {}], "name": "Tour", "on": true } });
        let value = |path: &str| pick(&body, path, "x", "bytes").map(|s| (s.value, s.unit));
        assert_eq!(value("data.list.0.size"), Some((json!(12.5), Unit::Bytes)));
        assert_eq!(value("data.list"), Some((json!(2), Unit::Count)));
        assert_eq!(value("data.name"), Some((json!("Tour"), Unit::Text)));
        assert_eq!(value("data.on"), Some((json!("✓"), Unit::Text)));
        assert_eq!(value("data.list.5"), None);
        assert_eq!(value("data"), None);
    }

    #[test]
    fn french_calendars() {
        let all = json!({ "2027-01-01": "1er janvier", "2026-12-25": "Jour de Noël", "2026-11-11": "11 novembre" });
        let row = next_holiday(&all, "2026-12-22").unwrap();
        assert_eq!(row.title, "Jour de Noël");
        assert_eq!(row.at.as_deref(), Some("2026-12-25"));
        let body = json!({ "results": [
            { "description": "Prérentrée", "population": "Enseignants", "start_date": "2026-08-30T22:00:00+00:00" },
            { "description": "Vacances de Noël", "population": "-", "start_date": "2026-12-18T23:00:00+00:00",
              "end_date": "2027-01-03T23:00:00+00:00" }
        ] });
        let row = next_break(&body).unwrap();
        assert_eq!(row.title, "Vacances de Noël");
        assert_eq!(row.until.as_deref(), Some("2027-01-03T23:00:00+00:00"));
        assert_eq!(tempo_color(Some(3)), "red");
        assert_eq!(tempo_color(Some(0)), "unknown");
    }
}
