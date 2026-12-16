use std::convert::Infallible;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Router, middleware};
use tower::ServiceExt;

use crate::config::Config;
use crate::db::Db;
use crate::{api, web};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub index_html: Option<Arc<str>>,
}

impl AppState {
    pub fn new(config: Config, db: Db) -> Self {
        let index_html = web::render_index(&config.base_path).map(Arc::from);
        Self {
            config: Arc::new(config),
            db,
            index_html,
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api", api::router())
        .fallback(web::serve)
        .layer(middleware::map_response(security_headers))
        .with_state(state)
}

async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    response
}

/// Le préfixe est retiré avant le routage : le reste du serveur ignore tout du sous-chemin, sauf pour le cookie et
/// la balise `<base>`.
pub async fn dispatch(router: Router, base_path: Arc<str>, mut req: Request) -> Result<Response, Infallible> {
    if &*base_path == "/" {
        return router.oneshot(req).await;
    }
    let prefix = base_path.trim_end_matches('/');
    let path = req.uri().path();

    let Some(rest) = path.strip_prefix(prefix) else {
        if path == "/" {
            return Ok(Redirect::temporary(&base_path).into_response());
        }
        return Ok(not_found());
    };
    if rest.is_empty() {
        let target = match req.uri().query() {
            Some(q) => format!("{base_path}?{q}"),
            None => base_path.to_string(),
        };
        return Ok(Redirect::permanent(&target).into_response());
    }
    if !rest.starts_with('/') {
        return Ok(not_found());
    }

    let path_and_query = match req.uri().query() {
        Some(q) => format!("{rest}?{q}"),
        None => rest.to_owned(),
    };
    let mut parts = req.uri().clone().into_parts();
    match path_and_query.parse() {
        Ok(pq) => parts.path_and_query = Some(pq),
        Err(_) => return Ok(StatusCode::BAD_REQUEST.into_response()),
    }
    match Uri::from_parts(parts) {
        Ok(uri) => *req.uri_mut() = uri,
        Err(_) => return Ok(StatusCode::BAD_REQUEST.into_response()),
    }
    router.oneshot(req).await
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Body::from("Introuvable : Horizon est servi sous un sous-chemin."),
    )
        .into_response()
}
