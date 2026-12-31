use std::convert::Infallible;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Router, middleware};
use tower::ServiceExt;

use crate::auth::LoginLimiter;
use crate::catalog::Catalog;
use crate::config::Config;
use crate::db::Db;
use crate::live::Live;
use crate::oidc;
use crate::secrets::Secrets;
use crate::security::Ceremonies;
use crate::{api, icons, web};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub index_html: Option<Arc<str>>,
    pub catalog: Arc<Catalog>,
    pub http: Option<reqwest::Client>,
    pub limiter: Arc<LoginLimiter>,
    pub secrets: Arc<Secrets>,
    pub live: Arc<Live>,
    pub ceremonies: Arc<Ceremonies>,
    pub sso: Arc<oidc::Flows>,
}

impl AppState {
    pub fn new(config: Config, db: Db, secrets: Secrets) -> Self {
        let index_html = web::render_index(&config.base_path).map(Arc::from);
        // Le catalogue est compilé dans le binaire et vérifié par les tests : une erreur ici est un bug de build.
        let catalog = Catalog::load().expect("catalogue embarqué invalide");
        let http = icons::http_client()
            .inspect_err(|e| tracing::warn!("Client HTTP indisponible, pas de récupération de favicon : {e}"))
            .ok();
        Self {
            config: Arc::new(config),
            db,
            index_html,
            catalog: Arc::new(catalog),
            http,
            limiter: Arc::default(),
            secrets: Arc::new(secrets),
            live: Arc::default(),
            ceremonies: Arc::default(),
            sso: Arc::default(),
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
