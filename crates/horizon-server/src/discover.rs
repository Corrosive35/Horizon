//! Tuiles proposées à partir des conteneurs d'un serveur Unraid : lus par son API, sans accès au socket Docker.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use reqwest::Url;
use serde::Serialize;
use serde_json::Value;

use crate::api::{AdminUser, ApiError};
use crate::app::AppState;
use crate::catalog::{App, Catalog};
use crate::control::{app_error, open};
use crate::dashboard::{self, Audience};
use crate::live::Problem;
use crate::widgets::Request;

const CONTAINERS: &str =
    "query { docker { containers { names image webUiUrl ports { publicPort privatePort type } } } }";
const CONTAINERS_OLD: &str = "query { docker { containers { names image ports { publicPort privatePort type } } } }";

/// Images dont le nom ne contient pas l'identifiant de la fiche.
const ALIASES: &[(&str, &str)] = &[
    ("actual-server", "actual-budget"),
    ("adguardhome", "adguard-home"),
    ("calibre-web-automated", "calibre-web"),
    ("changedetection.io", "changedetection"),
    ("crafty-4", "crafty-controller"),
    ("dns-server", "technitium-dns"),
    ("element-web", "element"),
    ("jdownloader-2", "jdownloader"),
    ("jellyseerr", "seerr"),
    ("overseerr", "seerr"),
    ("nginxproxymanager", "nginx-proxy-manager"),
    ("pgadmin4", "pgadmin"),
    ("pms-docker", "plex"),
    ("pyload-ng", "pyload"),
    ("qobuzdlx.web", "qbdl-web"),
    ("rdtclient", "rdt-client"),
    ("recipes", "tandoor"),
    ("rtorrent-rutorrent", "rutorrent"),
    ("s-pdf", "stirling-pdf"),
    ("seafile-mc", "seafile"),
    ("transmission-openvpn", "transmission"),
    ("wud", "whats-up-docker"),
];

#[derive(Debug, PartialEq, Serialize)]
pub struct Suggestion {
    name: String,
    image: String,
    app_id: Option<String>,
    url: String,
}

pub async fn suggestions(
    _: AdminUser,
    State(state): State<AppState>,
    Path(tile): Path<i64>,
) -> Result<Json<Vec<Suggestion>>, ApiError> {
    let link = open(&state, tile).await?;
    if link.app.id != "unraid" {
        return Ok(Json(Vec::new()));
    }
    let request = Request {
        graphql: Some(CONTAINERS),
        older: Some(CONTAINERS_OLD),
        ..Request::default()
    };
    let body = link.caller(&state, tile, false).fetch(&request).await;
    link.finish(&state, tile).await;
    let body = body.map_err(|p| app_error(&p))?;
    let present = state
        .db
        .call(|conn| {
            let boards = dashboard::load(conn, &Audience::Admin)?.boards;
            let tiles = boards.into_iter().flat_map(|b| b.sections).flat_map(|s| s.tiles);
            Ok(tiles.map(|t| (t.app_id, t.url)).collect::<Vec<_>>())
        })
        .await?;
    let host = link.root.host_str().unwrap_or("localhost");
    find(&body, &state.catalog, host, &present)
        .map(Json)
        .ok_or_else(|| app_error(&Problem::new("bad_response")))
}

/// Conteneurs qui ont une interface web et pas encore de tuile (même application, ou même hôte et même port).
fn find(body: &Value, catalog: &Catalog, host: &str, present: &[(Option<String>, String)]) -> Option<Vec<Suggestion>> {
    let containers = body.pointer("/data/docker/containers")?.as_array()?;
    let apps: HashSet<&str> = present.iter().filter_map(|(app, _)| app.as_deref()).collect();
    let places: HashSet<(String, u16)> = present.iter().filter_map(|(_, url)| place(url)).collect();
    let mut found: Vec<Suggestion> = containers
        .iter()
        .filter_map(|c| {
            let image = c["image"].as_str()?;
            let app = recognize(image, catalog);
            let url = address(c, app, host)?;
            let known = app.is_some_and(|a| apps.contains(a.id.as_str())) || places.contains(&place(&url)?);
            (!known && !image.contains("corrosive35/horizon")).then(|| Suggestion {
                name: c["names"][0]
                    .as_str()
                    .unwrap_or(image)
                    .trim_start_matches('/')
                    .to_owned(),
                image: image.to_owned(),
                app_id: app.map(|a| a.id.clone()),
                url,
            })
        })
        .collect();
    found.sort_by_key(|s| (s.app_id.is_none(), s.name.to_lowercase()));
    Some(found)
}

fn place(url: &str) -> Option<(String, u16)> {
    let url = Url::parse(url).ok()?;
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?))
}

/// Application du catalogue, d'après le nom de l'image sans son dépôt ni sa version.
fn recognize<'a>(image: &str, catalog: &'a Catalog) -> Option<&'a App> {
    let path = image.split('@').next()?;
    let last = path.rsplit('/').next()?;
    let name = last.split(':').next()?.to_ascii_lowercase();
    if let Some((_, id)) = ALIASES.iter().find(|(alias, _)| *alias == name) {
        return catalog.get(id);
    }
    let owner = path.rsplit('/').nth(1).unwrap_or_default().to_ascii_lowercase();
    // `vaultwarden/server`, `ghcr.io/goauthentik/server` : l'image a un nom générique, le dépôt dit l'application.
    let names = [name.as_str(), owner.as_str(), owner.trim_start_matches("go")];
    let candidates = if matches!(name.as_str(), "server" | "app" | "web" | "core") {
        &names[1..]
    } else {
        &names[..1]
    };
    candidates.iter().find_map(|n| catalog.get(n))
}

fn address(container: &Value, app: Option<&App>, host: &str) -> Option<String> {
    if let Some(url) = container["webUiUrl"].as_str().filter(|u| !u.contains('['))
        && Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
    {
        return Some(url.to_owned());
    }
    // Sans adresse connue, seul le port habituel de l'application est sûr.
    let app = app?;
    let port = container["ports"].as_array()?.iter().find_map(|p| {
        let same = p["privatePort"].as_u64() == Some(u64::from(app.access.port));
        p["publicPort"].as_u64().filter(|_| same)
    })?;
    Some(format!("{}://{host}:{port}{}", app.access.scheme, app.access.path))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn images_are_matched_with_the_catalog() {
        let catalog = Catalog::load().unwrap();
        let id = |image: &str| recognize(image, &catalog).map(|a| a.id.clone());
        for (image, app) in [
            ("lscr.io/linuxserver/plex", "plex"),
            ("lscr.io/linuxserver/nextcloud:latest", "nextcloud"),
            ("haugene/transmission-openvpn:latest", "transmission"),
            ("vaultwarden/server:latest", "vaultwarden"),
            ("ghcr.io/goauthentik/server:2026.10", "authentik"),
            ("codeberg.org/forgejo/forgejo:17@sha256:abc", "forgejo"),
            ("ghcr.io/seerr-team/seerr", "seerr"),
        ] {
            assert_eq!(id(image).as_deref(), Some(app), "{image}");
        }
        assert_eq!(id("postgres:18"), None);
        assert_eq!(id("data.forgejo.org/forgejo/runner:12"), None);
    }

    #[test]
    fn containers_become_suggestions() {
        let catalog = Catalog::load().unwrap();
        let body = json!({ "data": { "docker": { "containers": [
            { "names": ["/Plex"], "image": "lscr.io/linuxserver/plex", "webUiUrl": "http://192.168.1.2:32400/web" },
            { "names": ["/Sonarr"], "image": "lscr.io/linuxserver/sonarr", "webUiUrl": null,
              "ports": [{ "privatePort": 8989, "publicPort": 18989, "type": "TCP" }] },
            { "names": ["/base"], "image": "postgres:18", "ports": [] },
            { "names": ["/outil"], "image": "moi/outil", "webUiUrl": "http://192.168.1.2:9000/" },
            { "names": ["/deja"], "image": "moi/deja", "webUiUrl": "http://192.168.1.2:9001/" }
        ] } } });
        let present = [
            (Some("plex".to_owned()), "https://plex.exemple.fr".to_owned()),
            (None, "http://192.168.1.2:9001/accueil".to_owned()),
        ];
        let found = find(&body, &catalog, "192.168.1.2", &present).unwrap();
        let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Sonarr", "outil"]);
        assert_eq!(found[0].url, "http://192.168.1.2:18989/");
        assert_eq!(found[1].app_id, None);
    }
}
