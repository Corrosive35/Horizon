use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::{Client, Url};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{AdminUser, ApiError, CurrentUser, JsonBody, Viewer};
use crate::app::AppState;

pub const MAX_ICON_BYTES: usize = 512 * 1024;
/// Image de fond : l'interface la réduit à la taille d'un grand écran avant l'envoi.
pub const MAX_WALLPAPER_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGE_BYTES: usize = 1024 * 1024;
const MAX_CANDIDATES: usize = 5;
/// Un SVG ouvert directement dans un onglet ne doit rien pouvoir exécuter, même s'il a échappé au filtre.
const ICON_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/icons", post(upload))
        .route(
            "/wallpapers",
            post(upload_wallpaper).layer(DefaultBodyLimit::max(MAX_WALLPAPER_BYTES + 1024)),
        )
        .route("/icons/{id}", get(serve_upload))
        .route("/icons/catalog/{file}", get(serve_catalog))
        .route("/favicon", post(favicon))
}

pub fn http_client() -> Result<Client, String> {
    crate::net::builder(crate::net::Trust::Public)?
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::limited(4))
        .build()
        .map_err(|e| e.to_string())
}

pub fn valid_upload_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Le type vient du contenu, jamais de l'en-tête annoncé.
pub fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if data.len() > 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if data.starts_with(&[0, 0, 1, 0]) {
        return Some("image/x-icon");
    }
    let lower = std::str::from_utf8(data)
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    let looks_svg = ["<svg", "<?xml", "<!--"].iter().any(|p| lower.starts_with(p)) && lower.contains("<svg");
    let active = [
        "<script",
        "javascript:",
        "<foreignobject",
        "<iframe",
        "<embed",
        "<object",
    ]
    .iter()
    .any(|p| lower.contains(p))
        || has_event_handler(&lower);
    (looks_svg && !active).then_some("image/svg+xml")
}

fn has_event_handler(lower: &str) -> bool {
    let b = lower.as_bytes();
    (1..b.len().saturating_sub(2)).any(|i| {
        (b[i - 1].is_ascii_whitespace() || b[i - 1] == b'/') && b[i] == b'o' && b[i + 1] == b'n' && {
            let rest = &b[i + 2..];
            let n = rest.iter().take_while(|c| c.is_ascii_alphabetic()).count();
            n > 0 && rest[n..].iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'=')
        }
    })
}

#[derive(Debug, Serialize)]
struct IconRef {
    icon: String,
}

async fn upload(
    _: CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<IconRef>, ApiError> {
    let content_type = check_image(&headers, &body, MAX_ICON_BYTES)?;
    Ok(Json(IconRef {
        icon: store(&state, body.to_vec(), content_type).await?,
    }))
}

async fn upload_wallpaper(
    _: AdminUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<IconRef>, ApiError> {
    let content_type = check_image(&headers, &body, MAX_WALLPAPER_BYTES)?;
    Ok(Json(IconRef {
        icon: store(&state, body.to_vec(), content_type).await?,
    }))
}

fn check_image(headers: &HeaderMap, body: &[u8], max: usize) -> Result<&'static str, ApiError> {
    // Un type image/* impose une requête préalable CORS : un autre site ne peut pas forger cet envoi.
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !declared.starts_with("image/") {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "image_required",
            "Le fichier envoyé doit être une image.",
        ));
    }
    if body.len() > max {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "icon_too_large",
            "Image trop lourde.",
        ));
    }
    sniff(body).ok_or_else(|| {
        ApiError::invalid(
            "icon_invalid",
            "Format d'image non reconnu : PNG, JPEG, GIF, WebP, ICO ou SVG sans script.",
        )
    })
}

async fn store(state: &AppState, data: Vec<u8>, content_type: &'static str) -> Result<String, ApiError> {
    let id = hex::encode(Sha256::digest(&data));
    let key = id.clone();
    state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT OR IGNORE INTO icons (id, content_type, data) VALUES (?1, ?2, ?3)",
                params![key, content_type, data],
            )?;
            Ok(())
        })
        .await?;
    Ok(format!("upload:{id}"))
}

async fn serve_upload(_: Viewer, State(state): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "not_found", "Icône introuvable.");
    if !valid_upload_id(&id) {
        return Err(not_found());
    }
    let icon = state
        .db
        .call(move |conn| {
            Ok(conn
                .query_row("SELECT content_type, data FROM icons WHERE id = ?1", [id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .optional()?)
        })
        .await?
        .ok_or_else(not_found)?;
    Ok(image_response(&icon.0, icon.1, "private, max-age=31536000, immutable"))
}

#[derive(Debug, Deserialize)]
struct ThemeQuery {
    #[serde(default)]
    theme: String,
}

async fn serve_catalog(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(query): Query<ThemeQuery>,
) -> Result<Response, ApiError> {
    let dark = query.theme == "dark";
    let data = file
        .strip_suffix(".svg")
        .and_then(|name| state.catalog.themed_icon(name, dark))
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Icône introuvable."))?;
    Ok(image_response(
        "image/svg+xml",
        data.into_owned(),
        "public, max-age=86400",
    ))
}

pub(crate) fn image_response(content_type: &str, data: Vec<u8>, cache: &'static str) -> Response {
    let mut response = data.into_response();
    let h = response.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(content_type) {
        h.insert(header::CONTENT_TYPE, ct);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(ICON_CSP));
    response
}

#[derive(Debug, Deserialize)]
struct FaviconRequest {
    url: String,
}

#[derive(Debug, Serialize)]
struct FaviconResponse {
    name: Option<String>,
    icon: Option<String>,
}

/// Rien trouvé n'est pas une erreur : l'interface garde alors l'initiale du nom.
async fn favicon(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<FaviconRequest>,
) -> Result<Json<FaviconResponse>, ApiError> {
    let url = Url::parse(req.url.trim())
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or_else(|| {
            ApiError::invalid(
                "url_invalid",
                "Adresse invalide : elle doit commencer par http:// ou https://.",
            )
        })?;
    let Some(client) = state.http.clone() else {
        return Ok(Json(FaviconResponse { name: None, icon: None }));
    };
    let host = url.host_str().map(str::to_owned);
    let (title, found) = discover(&client, url).await;
    let name = title.map(|t| short_title(&t, host.as_deref()));
    let icon = match found {
        Some((data, content_type)) => Some(store(&state, data, content_type).await?),
        None => None,
    };
    Ok(Json(FaviconResponse { name, icon }))
}

async fn discover(client: &Client, url: Url) -> (Option<String>, Option<(Vec<u8>, &'static str)>) {
    let mut title = None;
    let mut candidates = Vec::new();
    let base = match fetch(client, url.clone(), MAX_PAGE_BYTES, true).await {
        Ok((final_url, body)) => {
            let html = String::from_utf8_lossy(&body);
            title = page_title(&html);
            candidates.extend(icon_links(&html).iter().filter_map(|href| final_url.join(href).ok()));
            final_url
        }
        Err(e) => {
            tracing::debug!("Favicon : page inaccessible ({e}).");
            url
        }
    };
    candidates.extend(base.join("/favicon.ico").ok());
    for candidate in candidates
        .into_iter()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .take(MAX_CANDIDATES)
    {
        if let Ok((_, data)) = fetch(client, candidate, MAX_ICON_BYTES, false).await
            && let Some(content_type) = sniff(&data)
        {
            return (title, Some((data, content_type)));
        }
    }
    (title, None)
}

async fn fetch(client: &Client, url: Url, cap: usize, truncate: bool) -> Result<(Url, Vec<u8>), String> {
    let mut response = client.get(url).send().await.map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let final_url = response.url().clone();
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url().to_string())? {
        if data.len() + chunk.len() > cap {
            if truncate {
                break;
            }
            return Err("réponse trop volumineuse".to_owned());
        }
        data.extend_from_slice(&chunk);
    }
    Ok((final_url, data))
}

pub fn page_title(html: &str) -> Option<String> {
    // Minuscules ASCII seulement : les positions d'octets restent valables dans `html`.
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let close = open_end + lower[open_end..].find("</title")?;
    let text = decode_entities(&html[open_end..close])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then(|| text.chars().take(80).collect())
}

/// Les titres de page mêlent nom du site et slogan : on garde le segment qui ressemble au domaine, sinon le premier.
pub fn short_title(title: &str, host: Option<&str>) -> String {
    let mut joined = title.to_owned();
    for separator in [" · ", " | ", " - ", " — ", " – ", " • ", " :: "] {
        joined = joined.replace(separator, "\u{1f}");
    }
    let parts: Vec<&str> = joined
        .split('\u{1f}')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let site = host.map(|h| squash(h.trim_start_matches("www.").split('.').next().unwrap_or(h)));
    site.and_then(|site| parts.iter().find(|p| squash(p) == site))
        .or(parts.first())
        .map_or_else(|| title.to_owned(), |p| (*p).to_owned())
}

/// Liens d'icônes de la page, du plus prometteur au moins prometteur.
pub fn icon_links(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<(u8, String)> = Vec::new();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("<link") {
        let start = from + pos;
        let Some(len) = lower[start..].find('>') else { break };
        from = start + len;
        let attrs = parse_attrs(&html[start..start + len]);
        let get = |name: &str| attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        let rel = get("rel").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = get("href")
            .map(decode_entities)
            .filter(|h| !h.is_empty() && !h.starts_with("data:"))
        else {
            continue;
        };
        let rels: Vec<&str> = rel.split_whitespace().collect();
        let score = if rels.contains(&"apple-touch-icon") || rels.contains(&"apple-touch-icon-precomposed") {
            3
        } else if rels.contains(&"icon") {
            let large = get("sizes")
                .and_then(|s| s.split(['x', 'X']).next()?.parse::<u32>().ok())
                .is_some_and(|size| size >= 96);
            if large || href.to_ascii_lowercase().ends_with(".svg") {
                2
            } else {
                1
            }
        } else {
            continue;
        };
        found.push((score, href));
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(_, href)| href).collect()
}

fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    let b = tag.as_bytes();
    let mut attrs = Vec::new();
    let mut i = b.iter().position(u8::is_ascii_whitespace).unwrap_or(b.len());
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        if i == name_start {
            break;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let quote = b[i];
                let start = i + 1;
                i = start;
                while i < b.len() && b[i] != quote {
                    i += 1;
                }
                value = tag[start..i].to_owned();
                i += 1;
            } else {
                let start = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = tag[start..i].to_owned();
            }
        }
        attrs.push((name, value));
    }
    attrs
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_title_and_best_icons() {
        let html = r#"<html><head><TITLE> Mon  service &amp; co </TITLE>
            <link rel="stylesheet" href="/a.css">
            <link rel="shortcut icon" href="/favicon.ico">
            <link rel=icon sizes="192x192" href='/icon-192.png'>
            <link href="/apple.png" rel="apple-touch-icon">
            <link rel="mask-icon" href="/mask.svg"></head></html>"#;
        assert_eq!(page_title(html).as_deref(), Some("Mon service & co"));
        assert_eq!(icon_links(html), vec!["/apple.png", "/icon-192.png", "/favicon.ico"]);
    }

    #[test]
    fn titles_are_shortened_to_the_site_name() {
        let github = "GitHub · Change is constant. GitHub keeps you ahead. · GitHub";
        assert_eq!(short_title(github, Some("github.com")), "GitHub");
        assert_eq!(short_title("Accueil | Le Monde", Some("www.lemonde.fr")), "Le Monde");
        assert_eq!(short_title("Dashboard - Sonarr", Some("192.168.1.10")), "Dashboard");
        assert_eq!(short_title("Jellyfin", None), "Jellyfin");
    }

    #[test]
    fn sniffing_rejects_active_svg_and_html() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(
            sniff(br#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0"/></svg>"#),
            Some("image/svg+xml")
        );
        assert_eq!(sniff(b"<svg><script>alert(1)</script></svg>"), None);
        assert_eq!(sniff(b"<svg onload=\"alert(1)\"></svg>"), None);
        assert_eq!(sniff(b"<svg><a href=\"javascript:x\"/></svg>"), None);
        assert_eq!(sniff(b"<html><body>pas une image</body></html>"), None);
    }
}
