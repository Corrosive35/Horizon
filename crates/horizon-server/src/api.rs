use std::borrow::Cow;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::app::AppState;
use crate::auth;
use crate::brand::{self, Brand};
use crate::dashboard::{self, Audience};
use crate::db::{DbError, now_ms};
use crate::weather::Place;
use crate::{icons, oidc, security, users};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const USERNAME_MAX_CHARS: usize = 64;
const DISPLAY_NAME_MAX_CHARS: usize = 80;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/session", get(session))
        .route("/setup", post(setup))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .merge(dashboard::router())
        .merge(icons::router())
        .merge(brand::router())
        .merge(oidc::router())
        .merge(users::router())
        .merge(crate::live::router())
        .merge(crate::control::router())
        .merge(security::router())
        .merge(crate::transfer::router())
        .merge(crate::backups::router())
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "not_found", "Ressource introuvable.") })
        .layer(middleware::map_response(no_store_by_default))
}

async fn no_store_by_default(mut response: Response) -> Response {
    if !response.headers().contains_key(header::CACHE_CONTROL) {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    pub(crate) code: &'static str,
    message: Cow<'static, str>,
    /// Emplacement de l'erreur dans un fichier importé (« Accueil › Médias › Plex », « 12:5 »).
    at: Option<String>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            at: None,
        }
    }

    pub(crate) fn at(mut self, at: impl Into<String>) -> Self {
        self.at = Some(at.into());
        self
    }

    pub(crate) fn invalid(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub(crate) fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!("{detail}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Erreur interne du serveur, voir le journal.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = serde_json::json!({ "error": self.code, "message": self.message });
        if let Some(at) = self.at {
            body["at"] = at.into();
        }
        (self.status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        Self::internal(e)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(e: JsonRejection) -> Self {
        match e {
            JsonRejection::MissingJsonContentType(_) => Self::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "json_required",
                "Le corps de la requête doit être du JSON.",
            ),
            other => Self::invalid("invalid_json", format!("Requête illisible : {}", other.body_text())),
        }
    }
}

/// `Json` qui répond avec le format d'erreur d'Horizon. N'accepter que du JSON fait partie de la protection CSRF.
pub struct JsonBody<T>(pub T);

impl<T, S> FromRequest<S> for JsonBody<T>
where
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(v)| Self(v))
            .map_err(ApiError::from)
    }
}

/// Utilisateur connecté, sinon 401.
pub struct CurrentUser(pub UserView);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let unauthenticated = || ApiError::new(StatusCode::UNAUTHORIZED, "unauthenticated", "Connectez-vous.");
        let hash = auth::session_cookie_from(&parts.headers)
            .and_then(auth::hash_token)
            .ok_or_else(unauthenticated)?;
        state
            .db
            .call(move |conn| user_for_session(conn, &hash))
            .await?
            .map(Self)
            .ok_or_else(unauthenticated)
    }
}

/// Administrateur connecté, sinon 401 ou 403.
pub struct AdminUser(pub UserView);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        if !user.is_admin {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Réservé aux administrateurs.",
            ));
        }
        Ok(Self(user))
    }
}

/// Utilisateur connecté, ou visiteur si l'accès invité est ouvert ; sinon 401.
pub struct Viewer {
    pub user: Option<UserView>,
    pub audience: Audience,
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let hash = auth::session_cookie_from(&parts.headers).and_then(auth::hash_token);
        state
            .db
            .call(move |conn| {
                if let Some(hash) = hash
                    && let Some(user) = user_for_session(conn, &hash)?
                {
                    let audience = if user.is_admin {
                        Audience::Admin
                    } else {
                        Audience::Member {
                            user: user.id,
                            groups: users::group_ids(conn, user.id)?,
                        }
                    };
                    return Ok(Some(Self {
                        user: Some(user),
                        audience,
                    }));
                }
                Ok(users::guest_access(conn)?.then_some(Self {
                    user: None,
                    audience: Audience::Guest,
                }))
            })
            .await?
            .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "unauthenticated", "Connectez-vous."))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UserView {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    /// Faux pour un compte qui ne se connecte que par le fournisseur OpenID.
    pub has_password: bool,
    pub prefs: Prefs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: String,
    pub language: String,
    pub home_board: Option<i64>,
    pub weather: Option<Place>,
    /// `auto` : selon la région de l'appareil.
    pub temperature: String,
    /// Moteur proposé quand la recherche ne trouve aucune tuile ; absent : aucun.
    pub search: Option<String>,
}

/// Langues de l'interface ; le catalogue n'est écrit qu'en français et en anglais.
pub const LANGUAGES: &[&str] = &["fr", "en", "de", "es", "it", "nl", "pt"];
const SEARCH_ENGINES: &[&str] = &["duckduckgo", "google", "bing", "qwant", "startpage", "brave", "ecosia"];

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "auto".to_owned(),
            language: "auto".to_owned(),
            home_board: None,
            weather: None,
            temperature: "auto".to_owned(),
            search: None,
        }
    }
}

impl Prefs {
    pub fn parse(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_default()
    }

    pub fn is_valid(&self) -> bool {
        let search = self.search.as_deref();
        matches!(self.theme.as_str(), "auto" | "light" | "dark")
            && (self.language == "auto" || LANGUAGES.contains(&self.language.as_str()))
            && matches!(self.temperature.as_str(), "auto" | "celsius" | "fahrenheit")
            && self.weather.as_ref().is_none_or(Place::is_valid)
            && search.is_none_or(|engine| SEARCH_ENGINES.contains(&engine))
    }
}

/// Ce que la page de connexion a besoin de savoir, visible sans compte.
#[derive(Debug, Serialize)]
pub struct Site {
    guest_access: bool,
    brand: Brand,
    /// Nom du fournisseur OpenID, quand la connexion par ce service est activée.
    sso: Option<String>,
}

impl Site {
    pub fn load(conn: &rusqlite::Connection) -> Result<Self, DbError> {
        Ok(Self {
            guest_access: users::guest_access(conn)?,
            brand: brand::load(conn)?,
            sso: oidc::label(conn)?,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct SessionView {
    pub version: &'static str,
    pub needs_setup: bool,
    #[serde(flatten)]
    pub site: Site,
    pub user: Option<UserView>,
}

async fn health() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "status": "ok", "version": VERSION })),
    )
}

async fn session(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<SessionView>, ApiError> {
    let token_hash = auth::session_cookie_from(&headers).and_then(auth::hash_token);
    let view = state
        .db
        .call(move |conn| {
            let needs_setup = user_count(conn)? == 0;
            let user = match token_hash {
                Some(hash) => user_for_session(conn, &hash)?,
                None => None,
            };
            Ok(SessionView {
                version: VERSION,
                needs_setup,
                site: Site::load(conn)?,
                user,
            })
        })
        .await?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize)]
struct SetupRequest {
    username: String,
    #[serde(default)]
    display_name: Option<String>,
    password: String,
}

async fn setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<SetupRequest>,
) -> Result<Response, ApiError> {
    let username = validate_username(&req.username)?;
    let display_name = validate_display_name(req.display_name.as_deref(), &username)?;
    validate_password(&req.password)?;

    let password = req.password;
    let password_hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)?;
    let token = auth::new_session_token().map_err(ApiError::internal)?;
    let token_hash = token.hash;

    let (user, site) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            // Vérifié dans la transaction : deux assistants ouverts en même temps ne créent qu'un administrateur.
            if user_count(&tx)? > 0 {
                return Ok(None);
            }
            let now = now_ms();
            tx.execute(
                "INSERT INTO users (username, display_name, password_hash, is_admin, created_ms, last_login_ms)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4)",
                params![username, display_name, password_hash, now],
            )?;
            let id = tx.last_insert_rowid();
            users::personal_group(&tx, id)?;
            users::sync_admin_group(&tx)?;
            insert_session(&tx, &token_hash, id, now)?;
            let site = Site::load(&tx)?;
            tx.commit()?;
            let user = UserView {
                id,
                username,
                display_name,
                is_admin: true,
                has_password: true,
                prefs: Prefs::default(),
            };
            Ok(Some((user, site)))
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "already_setup",
                "Horizon est déjà configuré : connectez-vous.",
            )
        })?;

    tracing::info!("Compte administrateur « {} » créé.", user.username);
    Ok(signed_in(&state, &headers, &token.cookie_value, user, site))
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<LoginRequest>,
) -> Result<Response, ApiError> {
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Identifiant ou mot de passe incorrect.",
        )
    };
    let username = req.username.trim().to_owned();
    if let Some(wait) = state.limiter.wait(&username) {
        let mut response = retry_later(wait).into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from(wait.as_secs() + 1));
        return Ok(response);
    }
    if req.password.len() > auth::PASSWORD_MAX_BYTES {
        return Err(invalid());
    }

    let lookup = username.clone();
    let found = state
        .db
        .call(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT id, username, display_name, password_hash, is_admin, disabled, prefs,
                            totp_secret IS NOT NULL
                     FROM users WHERE username = ?1",
                    [lookup],
                    |row| {
                        Ok((
                            UserView {
                                id: row.get(0)?,
                                username: row.get(1)?,
                                display_name: row.get(2)?,
                                is_admin: row.get(4)?,
                                has_password: true,
                                prefs: Prefs::parse(&row.get::<_, String>(6)?),
                            },
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, bool>(5)?,
                            row.get::<_, bool>(7)?,
                        ))
                    },
                )
                .optional()?)
        })
        .await?;

    let password = req.password;
    let (user, stored_hash, disabled, two_factor) = match found {
        Some((user, hash, disabled, two_factor)) => (Some(user), hash, disabled, two_factor),
        None => (None, None, false, false),
    };
    let ok = tokio::task::spawn_blocking(move || auth::verify_password(stored_hash.as_deref(), &password))
        .await
        .map_err(ApiError::internal)?;
    let Some(user) = user.filter(|_| ok) else {
        state.limiter.failed(&username);
        tracing::warn!("Échec de connexion pour « {username} ».");
        return Err(invalid());
    };
    // Le compteur d'échecs n'est remis à zéro qu'une fois le second facteur passé : sinon, retaper le bon mot de
    // passe offrirait de nouveaux essais de code sans attente.
    if two_factor && !disabled {
        return security::second_factor(&state, user.id, &user.username);
    }
    state.limiter.succeeded(&username);
    if disabled {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "account_disabled",
            "Ce compte est désactivé.",
        ));
    }

    let token = auth::new_session_token().map_err(ApiError::internal)?;
    let token_hash = token.hash;
    let user_id = user.id;
    let site = state
        .db
        .call(move |conn| {
            let now = now_ms();
            conn.execute("DELETE FROM sessions WHERE expires_ms <= ?1", [now])?;
            insert_session(conn, &token_hash, user_id, now)?;
            conn.execute(
                "UPDATE users SET last_login_ms = ?1 WHERE id = ?2",
                params![now, user_id],
            )?;
            Site::load(conn)
        })
        .await?;
    Ok(signed_in(&state, &headers, &token.cookie_value, user, site))
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(_): JsonBody<serde::de::IgnoredAny>,
) -> Result<Response, ApiError> {
    if let Some(hash) = auth::session_cookie_from(&headers).and_then(auth::hash_token) {
        state
            .db
            .call(move |conn| {
                conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash.as_slice()])?;
                Ok(())
            })
            .await?;
    }
    let cookie = auth::clear_session_cookie(&state.config.base_path, auth::is_https(&headers));
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

pub(crate) fn retry_later(wait: Duration) -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
        format!("Trop d'essais : réessayez dans {} s.", wait.as_secs() + 1),
    )
}

pub(crate) fn signed_in(
    state: &AppState,
    headers: &HeaderMap,
    cookie_value: &str,
    user: UserView,
    site: Site,
) -> Response {
    let cookie = auth::set_session_cookie(cookie_value, &state.config.base_path, auth::is_https(headers));
    let view = SessionView {
        version: VERSION,
        needs_setup: false,
        site,
        user: Some(user),
    };
    (
        [
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, "no-store".parse().expect("valeur fixe")),
        ],
        Json(view),
    )
        .into_response()
}

pub(crate) fn user_count(conn: &rusqlite::Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
}

pub(crate) fn user_for_session(
    conn: &rusqlite::Connection,
    token_hash: &[u8; 32],
) -> Result<Option<UserView>, DbError> {
    Ok(conn
        .query_row(
            "SELECT u.id, u.username, u.display_name, u.is_admin, u.prefs, u.password_hash IS NOT NULL
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_ms > ?2 AND u.disabled = 0",
            params![token_hash.as_slice(), now_ms()],
            |row| {
                Ok(UserView {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    display_name: row.get(2)?,
                    is_admin: row.get(3)?,
                    has_password: row.get(5)?,
                    prefs: Prefs::parse(&row.get::<_, String>(4)?),
                })
            },
        )
        .optional()?)
}

pub(crate) fn insert_session(
    conn: &rusqlite::Connection,
    token_hash: &[u8; 32],
    user_id: i64,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_ms, expires_ms) VALUES (?1, ?2, ?3, ?4)",
        params![token_hash.as_slice(), user_id, now, now + auth::SESSION_TTL_MS],
    )?;
    Ok(())
}

pub(crate) fn validate_username(raw: &str) -> Result<String, ApiError> {
    let username = raw.trim();
    if username.is_empty() {
        return Err(ApiError::invalid("username_required", "Choisissez un identifiant."));
    }
    if username.chars().count() > USERNAME_MAX_CHARS {
        return Err(ApiError::invalid(
            "username_too_long",
            format!("L'identifiant ne doit pas dépasser {USERNAME_MAX_CHARS} caractères."),
        ));
    }
    if username.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::invalid(
            "username_invalid",
            "L'identifiant ne doit pas contenir d'espace.",
        ));
    }
    Ok(username.to_owned())
}

pub(crate) fn validate_display_name(raw: Option<&str>, username: &str) -> Result<String, ApiError> {
    let name = raw.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(username);
    if name.chars().count() > DISPLAY_NAME_MAX_CHARS || name.chars().any(char::is_control) {
        return Err(ApiError::invalid(
            "display_name_invalid",
            format!("Le nom affiché doit faire au plus {DISPLAY_NAME_MAX_CHARS} caractères, sans caractère spécial."),
        ));
    }
    Ok(name.to_owned())
}

pub(crate) fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < auth::PASSWORD_MIN_CHARS {
        return Err(ApiError::invalid(
            "password_too_short",
            format!(
                "Le mot de passe doit faire au moins {} caractères.",
                auth::PASSWORD_MIN_CHARS
            ),
        ));
    }
    if password.len() > auth::PASSWORD_MAX_BYTES {
        return Err(ApiError::invalid("password_too_long", "Le mot de passe est trop long."));
    }
    Ok(())
}
