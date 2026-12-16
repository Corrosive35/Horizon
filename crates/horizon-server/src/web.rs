use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

use crate::app::AppState;

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

const BASE_TAG: &str = r#"<base href="/" />"#;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                   img-src 'self' data: blob: https: http:; connect-src 'self'; object-src 'none'; base-uri 'self'";

pub fn render_index(base_path: &str) -> Option<String> {
    let file = Assets::get("index.html")?;
    let html = String::from_utf8_lossy(&file.data);
    if !html.contains(BASE_TAG) {
        tracing::error!("index.html ne contient pas {BASE_TAG} : le sous-chemin ne fonctionnera pas.");
    }
    Some(html.replacen(BASE_TAG, &format!(r#"<base href="{base_path}" />"#), 1))
}

pub async fn serve(State(state): State<AppState>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');

    if !path.is_empty()
        && path != "index.html"
        && let Some(file) = Assets::get(path)
    {
        let etag = format!("\"{}\"", hex::encode(file.metadata.sha256_hash()));
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        let not_modified = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str());
        let mut response = if not_modified {
            StatusCode::NOT_MODIFIED.into_response()
        } else {
            let mut r = Body::from(file.data.into_owned()).into_response();
            if let Ok(mime) = HeaderValue::from_str(file.metadata.mimetype()) {
                r.headers_mut().insert(header::CONTENT_TYPE, mime);
            }
            r
        };
        let h = response.headers_mut();
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
        if let Ok(etag) = HeaderValue::from_str(&etag) {
            h.insert(header::ETAG, etag);
        }
        return response;
    }

    // Un fichier absent ne doit pas recevoir la page HTML : le navigateur afficherait une erreur de type MIME.
    let last_segment = path.rsplit('/').next().unwrap_or_default();
    if last_segment.contains('.') && path != "index.html" {
        return (StatusCode::NOT_FOUND, "Fichier introuvable.").into_response();
    }

    match &state.index_html {
        Some(html) => (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP)),
            ],
            html.to_string(),
        )
            .into_response(),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Interface non compilée : lancez « npm ci && npm run build » dans web/, puis recompilez le serveur.",
        )
            .into_response(),
    }
}
