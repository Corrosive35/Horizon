//! Widgets de type liste : lectures en cours, téléchargements, sorties, tâches, dernières alertes.

use serde_json::Value;

use super::{Ctx, ROWS_MAX, Row, RowParser, encode, num, text, ymd};

/// Affiche demandée à l'application, en pixels : le double de la taille affichée, pour les écrans denses.
const POSTER: (u32, u32) = (80, 120);

pub fn rows(app: &str, widget: &str) -> Option<RowParser> {
    Some(match (app, widget) {
        ("plex", "sessions") => plex_sessions,
        ("tautulli", "sessions") => tautulli_sessions,
        ("jellyfin" | "emby", "sessions") => jellyfin_sessions,
        ("sonarr", "upcoming") => sonarr_upcoming,
        ("radarr", "upcoming") => radarr_upcoming,
        ("lidarr", "upcoming") => lidarr_upcoming,
        ("qbittorrent", "downloads") => qbittorrent_downloads,
        ("transmission", "downloads") => transmission_downloads,
        ("vikunja", "tasks") => vikunja_tasks,
        ("ntfy", "latest") => ntfy_latest,
        ("ollama", "running") => ollama_running,
        _ => return None,
    })
}

fn collect(items: &[Value], row: impl Fn(&Value) -> Option<Row>) -> Vec<Row> {
    items.iter().filter_map(row).take(ROWS_MAX).collect()
}

fn owned(v: &Value, ptr: &str) -> String {
    text(v, ptr).unwrap_or_default().trim().to_owned()
}

fn share(part: Option<f64>, total: Option<f64>) -> Option<f64> {
    super::percent(part?, total?)
}

/// « Série · S2 E3 », « Artiste · Titre » ou le titre seul.
fn media_title(series: &str, season: Option<f64>, episode: Option<f64>, title: &str) -> String {
    match (series.is_empty(), season, episode) {
        (true, _, _) => title.to_owned(),
        (false, Some(s), Some(e)) => format!("{series} · S{s} E{e}"),
        (false, _, _) if title.is_empty() => series.to_owned(),
        (false, _, _) => format!("{series} · {title}"),
    }
}

fn play_state(paused: bool) -> Option<&'static str> {
    Some(if paused { "paused" } else { "playing" })
}

fn plex_sessions(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let container = r[0].get("MediaContainer")?;
    let Some(items) = container["Metadata"].as_array() else {
        return Some(Vec::new());
    };
    Some(collect(items, |m| {
        let series = owned(m, "/grandparentTitle");
        let episode = text(m, "/type") == Some("episode");
        let number = |ptr| num(m, ptr).filter(|_| episode);
        let thumb = text(m, "/grandparentThumb").or_else(|| text(m, "/thumb"));
        let (width, height) = POSTER;
        let path = thumb.filter(|t| t.starts_with('/')).map(|t| {
            format!(
                "/photo/:/transcode?width={width}&height={height}&minSize=1&url={}",
                encode(t)
            )
        });
        Some(
            Row {
                detail: owned(m, "/User/title"),
                kind: play_state(text(m, "/Player/state") == Some("paused")),
                progress: share(num(m, "/viewOffset"), num(m, "/duration")),
                ..Row::new(media_title(
                    &series,
                    number("/parentIndex"),
                    number("/index"),
                    text(m, "/title")?,
                ))
            }
            .with_poster(path),
        )
    }))
}

fn tautulli_sessions(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let items = r[0]["response"]["data"]["sessions"].as_array()?;
    Some(collect(items, |s| {
        let episode = text(s, "/media_type") == Some("episode");
        let number = |ptr| num(s, ptr).filter(|_| episode);
        let thumb = [text(s, "/grandparent_thumb"), text(s, "/thumb")]
            .into_iter()
            .flatten()
            .find(|t| t.starts_with('/'));
        let (width, height) = POSTER;
        let path = thumb.map(|t| {
            format!(
                "?cmd=pms_image_proxy&width={width}&height={height}&fallback=poster&img={}",
                encode(t)
            )
        });
        Some(
            Row {
                detail: owned(s, "/friendly_name"),
                kind: play_state(text(s, "/state") == Some("paused")),
                progress: num(s, "/progress_percent"),
                ..Row::new(media_title(
                    &owned(s, "/grandparent_title"),
                    number("/parent_media_index"),
                    number("/media_index"),
                    text(s, "/title")?,
                ))
            }
            .with_poster(path),
        )
    }))
}

fn jellyfin_sessions(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    Some(collect(r[0].as_array()?, |s| {
        let item = s.get("NowPlayingItem").filter(|i| i.is_object())?;
        let episode = text(item, "/Type") == Some("Episode");
        let number = |ptr| num(item, ptr).filter(|_| episode);
        let parent = text(item, "/SeriesName").or_else(|| text(item, "/AlbumArtist"));
        let id = text(item, "/SeriesId")
            .or_else(|| text(item, "/AlbumId"))
            .or_else(|| text(item, "/Id"))
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        let path = id.map(|id| format!("/Items/{id}/Images/Primary?maxHeight={}&quality=80", POSTER.1));
        Some(
            Row {
                detail: owned(s, "/UserName"),
                kind: play_state(s["PlayState"]["IsPaused"] == true),
                progress: share(num(s, "/PlayState/PositionTicks"), num(item, "/RunTimeTicks")),
                ..Row::new(media_title(
                    parent.unwrap_or_default(),
                    number("/ParentIndexNumber"),
                    number("/IndexNumber"),
                    text(item, "/Name")?,
                ))
            }
            .with_poster(path),
        )
    }))
}

fn sonarr_upcoming(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let mut rows = collect(r[0].as_array()?, |e| {
        Some(Row {
            detail: owned(e, "/title"),
            at: text(e, "/airDateUtc").map(str::to_owned),
            ..Row::new(media_title(
                text(e, "/series/title")?,
                num(e, "/seasonNumber"),
                num(e, "/episodeNumber"),
                "",
            ))
        })
    });
    rows.sort_by(|a, b| a.at.cmp(&b.at));
    Some(rows)
}

/// Un film a jusqu'à trois dates : la prochaine est celle qui l'a mis au calendrier.
fn radarr_upcoming(r: &[Value], ctx: &Ctx) -> Option<Vec<Row>> {
    let today = ymd(ctx.today);
    let mut rows = collect(r[0].as_array()?, |m| {
        let (kind, at) = [
            ("cinema", "/inCinemas"),
            ("digital", "/digitalRelease"),
            ("physical", "/physicalRelease"),
        ]
        .into_iter()
        .filter_map(|(kind, ptr)| Some((kind, text(m, ptr)?.get(..10)?)))
        .filter(|(_, date)| *date >= today.as_str())
        .min_by_key(|(_, date)| *date)?;
        Some(Row {
            kind: Some(kind),
            at: Some(at.to_owned()),
            all_day: true,
            ..Row::new(text(m, "/title")?)
        })
    });
    rows.sort_by(|a, b| a.at.cmp(&b.at));
    Some(rows)
}

fn lidarr_upcoming(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let mut rows = collect(r[0].as_array()?, |a| {
        Some(Row {
            at: text(a, "/releaseDate").and_then(|d| d.get(..10)).map(str::to_owned),
            all_day: true,
            ..Row::new(media_title(
                text(a, "/artist/artistName").unwrap_or_default(),
                None,
                None,
                text(a, "/title")?,
            ))
        })
    });
    rows.sort_by(|a, b| a.at.cmp(&b.at));
    Some(rows)
}

fn qbittorrent_downloads(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    Some(collect(r[0].as_array()?, |t| {
        Some(Row {
            progress: num(t, "/progress").map(|p| p * 100.0),
            ..Row::new(text(t, "/name")?)
        })
    }))
}

/// `status` 4 : en cours de téléchargement, 3 : en attente.
fn transmission_downloads(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let torrents = r[0].pointer("/arguments/torrents")?.as_array()?;
    Some(collect(torrents, |t| {
        num(t, "/status").filter(|s| matches!(*s as i64, 3 | 4))?;
        Some(Row {
            progress: num(t, "/percentDone").map(|p| p * 100.0),
            ..Row::new(text(t, "/name")?)
        })
    }))
}

/// Vikunja date les tâches sans échéance de l'an 1.
fn vikunja_tasks(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    Some(collect(r[0].as_array()?, |t| {
        Some(Row {
            at: Some(text(t, "/due_date").filter(|d| !d.starts_with("0001"))?.to_owned()),
            ..Row::new(text(t, "/title")?)
        })
    }))
}

/// Un sujet sans message répond par un corps vide.
fn ntfy_latest(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    let m = &r[0];
    if m.is_null() {
        return Some(Vec::new());
    }
    let message = owned(m, "/message");
    let title = owned(m, "/title");
    let high = num(m, "/priority").is_some_and(|p| p >= 4.0);
    let (title, detail) = if title.is_empty() {
        (message, String::new())
    } else {
        (title, message)
    };
    Some(vec![Row {
        detail,
        kind: high.then_some("high"),
        at: num(m, "/time").map(|s| super::stamp(s as i64)),
        ..Row::new(title)
    }])
}

fn ollama_running(r: &[Value], _: &Ctx) -> Option<Vec<Row>> {
    Some(collect(r[0]["models"].as_array()?, |m| {
        Some(Row {
            detail: owned(m, "/details/parameter_size"),
            ..Row::new(text(m, "/name")?)
        })
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use super::*;

    fn run(app: &str, widget: &str, body: Value) -> Vec<Row> {
        let fields = HashMap::new();
        let ctx = Ctx {
            fields: &fields,
            today: 20_804,
        };
        assert!(crate::widgets::supported(app, widget), "{app}/{widget}");
        rows(app, widget).unwrap()(&[body], &ctx).unwrap()
    }

    #[test]
    fn plex_sessions_show_title_person_and_progress() {
        let body = json!({ "MediaContainer": { "size": 2, "Metadata": [
            { "type": "episode", "title": "Le retour", "grandparentTitle": "Severance", "parentIndex": 2, "index": 3,
              "duration": 4000, "viewOffset": 1000, "thumb": "/library/metadata/9/thumb/1",
              "grandparentThumb": "/library/metadata/1/thumb/2",
              "User": { "title": "Léa" }, "Player": { "state": "paused" } },
            { "type": "movie", "title": "Dune", "thumb": "https://ailleurs.example/x.jpg",
              "User": { "title": "Tom" }, "Player": { "state": "playing" } }
        ] } });
        let rows = run("plex", "sessions", body);
        assert_eq!(rows[0].title, "Severance · S2 E3");
        assert_eq!((rows[0].detail.as_str(), rows[0].kind), ("Léa", Some("paused")));
        assert_eq!(rows[0].progress, Some(25.0));
        assert!(
            rows[0]
                .poster_path
                .ends_with("&url=%2Flibrary%2Fmetadata%2F1%2Fthumb%2F2")
        );
        assert_eq!(rows[0].poster.as_ref().map(String::len), Some(16));
        assert_eq!((rows[1].title.as_str(), rows[1].progress), ("Dune", None));
        assert_eq!(rows[1].poster, None);
        let idle = json!({ "MediaContainer": { "size": 0 } });
        assert!(run("plex", "sessions", idle).is_empty());
        let sent = serde_json::to_value(&rows[0]).unwrap();
        assert!(sent.get("poster_path").is_none());
    }

    #[test]
    fn tautulli_and_jellyfin_sessions() {
        let body = json!({ "response": { "data": { "sessions": [
            { "media_type": "track", "title": "Titre", "grandparent_title": "Artiste", "friendly_name": "Léa",
              "progress_percent": "40", "state": "playing", "thumb": "/library/metadata/5/thumb/1" }
        ] } } });
        let rows = run("tautulli", "sessions", body);
        assert_eq!(rows[0].title, "Artiste · Titre");
        assert_eq!(rows[0].progress, Some(40.0));
        assert!(rows[0].poster_path.starts_with("?cmd=pms_image_proxy&"));

        let body = json!([
            { "UserName": "Tom" },
            { "UserName": "Léa", "PlayState": { "PositionTicks": 50, "IsPaused": false },
              "NowPlayingItem": { "Type": "Movie", "Name": "Dune", "Id": "abc123", "RunTimeTicks": 100 } },
            { "UserName": "Zoé", "PlayState": {},
              "NowPlayingItem": { "Type": "Movie", "Name": "Piège", "Id": "../../Users" } }
        ]);
        let rows = run("jellyfin", "sessions", body);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].title.as_str(), rows[0].progress), ("Dune", Some(50.0)));
        assert!(rows[0].poster_path.starts_with("/Items/abc123/Images/Primary?"));
        assert_eq!(rows[1].poster, None);
    }

    #[test]
    fn upcoming_releases_are_sorted() {
        let body = json!([
            { "title": "B", "seasonNumber": 1, "episodeNumber": 2, "airDateUtc": "2026-12-20T20:00:00Z",
              "series": { "title": "Série" } },
            { "title": "A", "seasonNumber": 1, "episodeNumber": 1, "airDateUtc": "2026-12-18T20:00:00Z",
              "series": { "title": "Série" } }
        ]);
        let rows = run("sonarr", "upcoming", body);
        assert_eq!(rows[0].title, "Série · S1 E1");
        assert_eq!(rows[0].detail, "A");
        let body = json!([
            { "title": "Dune", "inCinemas": "2026-09-01T00:00:00Z", "digitalRelease": "2026-12-19T00:00:00Z" }
        ]);
        let rows = run("radarr", "upcoming", body);
        assert_eq!(rows[0].kind, Some("digital"));
        assert_eq!(rows[0].at.as_deref(), Some("2026-12-19"));
        let body = json!([
            { "title": "Album", "releaseDate": "2026-12-19T00:00:00Z", "artist": { "artistName": "Artiste" } }
        ]);
        let rows = run("lidarr", "upcoming", body);
        assert_eq!(rows[0].title, "Artiste · Album");
    }

    #[test]
    fn downloads_tasks_and_alerts() {
        let body = json!({ "result": "success", "arguments": { "torrents": [
            { "name": "fini", "status": 6, "percentDone": 1 },
            { "name": "en cours", "status": 4, "percentDone": 0.5 }
        ] } });
        let rows = run("transmission", "downloads", body);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].title.as_str(), rows[0].progress), ("en cours", Some(50.0)));
        let body = json!([{ "name": "iso", "progress": 0.25 }]);
        let rows = run("qbittorrent", "downloads", body);
        assert_eq!(rows[0].progress, Some(25.0));
        let body = json!([
            { "title": "Sans date", "due_date": "0001-01-01T00:00:00Z" },
            { "title": "Facture", "due_date": "2026-12-24T10:00:00Z" }
        ]);
        let rows = run("vikunja", "tasks", body);
        assert_eq!(rows.len(), 1);
        assert!(run("ntfy", "latest", Value::Null).is_empty());
        let body = json!({ "time": 1_797_465_600, "event": "message", "priority": 5, "message": "Disque plein" });
        let rows = run("ntfy", "latest", body);
        assert_eq!((rows[0].title.as_str(), rows[0].kind), ("Disque plein", Some("high")));
        assert_eq!(rows[0].at.as_deref(), Some("2026-12-17T00:00:00Z"));
    }
}
