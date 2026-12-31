//! Connexion par un fournisseur OpenID Connect (Pocket ID, authentik, Keycloak…) : code d'autorisation avec PKCE, puis
//! jeton d'identité dont la signature est toujours vérifiée.
//!
//! Un compte existant n'est jamais associé d'après un nom ou une adresse électronique, que la personne peut souvent
//! changer chez le fournisseur : il l'est depuis Mon compte (mot de passe demandé) ou par un lien d'invitation.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64};
use reqwest::{Client, Url};
use ring::signature::{self, RsaPublicKeyComponents, UnparsedPublicKey};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::api::{self, AdminUser, ApiError, CurrentUser, JsonBody};
use crate::app::AppState;
use crate::db::{DbError, now_ms};
use crate::live::{self, Problem};
use crate::secrets::random;
use crate::widgets::encode;
use crate::{auth, security, users};

const FLOW_TTL: Duration = Duration::from_secs(600);
const MAX_FLOWS: usize = 1000;
const MAX_ANSWER: usize = 512 * 1024;
const NAME_MAX: usize = 40;
const FIELD_MAX: usize = 500;
const SUBJECT_MAX: usize = 255;
/// Écart toléré entre l'horloge du fournisseur et celle du serveur.
const CLOCK_SKEW_S: i64 = 120;
const COOKIE: &str = "horizon_sso";
const CALLBACK: &str = "api/oidc/callback";
const DISCOVERY: &str = "/.well-known/openid-configuration";
const SECRET_CONTEXT: &str = "oidc";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/oidc", get(settings).put(save_settings))
        .route("/oidc/start", post(start_login))
        .route("/oidc/callback", get(callback))
        .route("/me/oidc", post(start_link).delete(unlink))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    enabled: bool,
    /// Nom écrit sur le bouton de connexion.
    name: String,
    issuer: String,
    client_id: String,
    /// Une personne inconnue d'Horizon reçoit un compte à sa première connexion.
    create_accounts: bool,
    /// Groupe du fournisseur dont les membres sont administrateurs ; vide : aucun.
    admin_group: String,
    /// Les groupes du même nom suivent ceux du fournisseur.
    sync_groups: bool,
}

#[derive(Debug, Serialize)]
struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    has_secret: bool,
}

fn setting(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
}

fn store_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

fn load(conn: &Connection) -> rusqlite::Result<Settings> {
    let json = setting(conn, "oidc")?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

/// Nom du fournisseur si la connexion par ce service est activée.
pub fn label(conn: &Connection) -> rusqlite::Result<Option<String>> {
    let settings = load(conn)?;
    Ok(settings.enabled.then_some(settings.name))
}

pub fn is_linked(conn: &Connection, user_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM oidc_identities WHERE user_id = ?1 AND issuer = ?2)",
        params![user_id, load(conn)?.issuer],
        |r| r.get(0),
    )
}

/// Adresses publiées par le fournisseur.
#[derive(Debug, Clone, Deserialize)]
struct Provider {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    #[serde(default)]
    userinfo_endpoint: Option<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Vec<String>,
}

fn invalid(code: &'static str, message: &'static str) -> ApiError {
    ApiError::invalid(code, message)
}

fn turned_off() -> ApiError {
    invalid("sso_off", "La connexion par ce service n'est pas activée.")
}

fn web_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

/// L'adresse collée peut être celle du document de découverte, ou finir ou non par une barre oblique.
fn trimmed_issuer(raw: &str) -> &str {
    raw.trim()
        .trim_end_matches('/')
        .trim_end_matches(DISCOVERY)
        .trim_end_matches('/')
}

async fn discover(client: &Client, issuer: &str) -> Result<Provider, ApiError> {
    let unreachable = |p: Problem| match p.error {
        "certificate" => invalid(
            "sso_certificate",
            "Le certificat HTTPS du fournisseur n'est pas reconnu par le serveur Horizon.",
        ),
        "not_found" | "bad_response" | "redirected" => invalid(
            "sso_no_provider",
            "Aucun fournisseur OpenID à cette adresse : vérifiez l'adresse de l'émetteur.",
        ),
        _ => invalid("sso_unreachable", "Fournisseur injoignable depuis le serveur Horizon."),
    };
    let base = trimmed_issuer(issuer);
    let url = web_url(&format!("{base}{DISCOVERY}")).ok_or_else(|| {
        invalid(
            "url_invalid",
            "Adresse invalide : elle doit commencer par http:// ou https://.",
        )
    })?;
    let secure = url.scheme() == "https";
    let body = fetch(client.get(url)).await.map_err(unreachable)?;
    let provider: Provider = serde_json::from_value(body).map_err(|_| unreachable(Problem::new("bad_response")))?;
    if trimmed_issuer(&provider.issuer) != base {
        return Err(invalid(
            "sso_issuer",
            "Le fournisseur annonce une autre adresse d'émetteur : recopiez exactement celle qu'il affiche.",
        ));
    }
    // Un fournisseur en HTTPS qui renverrait le code et le secret vers une adresse en clair serait mal réglé.
    let endpoints = [
        Some(&provider.authorization_endpoint),
        Some(&provider.token_endpoint),
        Some(&provider.jwks_uri),
        provider.userinfo_endpoint.as_ref(),
    ];
    let sound = |raw: &String| web_url(raw).is_some_and(|u| !secure || u.scheme() == "https");
    if !endpoints.into_iter().flatten().all(sound) {
        return Err(unreachable(Problem::new("bad_response")));
    }
    Ok(provider)
}

async fn fetch(request: reqwest::RequestBuilder) -> Result<Value, Problem> {
    let response = request
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| Problem::new(crate::net::failure(&e)))?;
    live::check(response.status().as_u16())?;
    let body = live::read(response, MAX_ANSWER).await?;
    serde_json::from_slice(&body).map_err(|_| Problem::new("bad_response"))
}

/// Client sans redirection : le secret et les codes ne partent que vers l'adresse publiée.
fn client(state: &AppState) -> Result<Client, ApiError> {
    state
        .live
        .api_client()
        .ok_or_else(|| ApiError::internal("client HTTP indisponible"))
}

async fn settings(_: AdminUser, State(state): State<AppState>) -> Result<Json<SettingsView>, ApiError> {
    let view = state.db.call(|conn| Ok(view(conn)?)).await?;
    Ok(Json(view))
}

fn view(conn: &Connection) -> rusqlite::Result<SettingsView> {
    Ok(SettingsView {
        settings: load(conn)?,
        has_secret: setting(conn, "oidc_secret")?.is_some(),
    })
}

#[derive(Debug, Deserialize)]
struct SettingsRequest {
    #[serde(flatten)]
    settings: Settings,
    /// Absent : le secret enregistré est gardé. Vide : il est effacé (client public).
    #[serde(default)]
    client_secret: Option<String>,
}

async fn save_settings(
    AdminUser(me): AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<SettingsRequest>,
) -> Result<Json<SettingsView>, ApiError> {
    let mut s = req.settings;
    for field in [&mut s.name, &mut s.issuer, &mut s.client_id, &mut s.admin_group] {
        *field = field.trim().to_owned();
        if field.chars().count() > FIELD_MAX || field.chars().any(char::is_control) {
            return Err(invalid("field_invalid", "Valeur de connexion invalide."));
        }
    }
    if s.enabled && (s.name.is_empty() || s.issuer.is_empty() || s.client_id.is_empty()) {
        return Err(invalid("field_required", "Renseignez tous les champs de connexion."));
    }
    if s.name.chars().count() > NAME_MAX {
        return Err(invalid("field_invalid", "Valeur de connexion invalide."));
    }
    // Un fournisseur injoignable ou mal recopié ne s'active pas : le bouton de connexion ne mènerait nulle part.
    if s.enabled {
        s.issuer = discover(&client(&state)?, &s.issuer).await?.issuer;
    }
    let keep = req.client_secret.is_none();
    let secret = req.client_secret.map(|c| c.trim().to_owned());
    if secret.as_ref().is_some_and(|c| c.len() > FIELD_MAX) {
        return Err(invalid("field_invalid", "Valeur de connexion invalide."));
    }
    let sealed = match secret.filter(|c| !c.is_empty()).as_deref() {
        Some(clear) => Some(
            state
                .secrets
                .seal(SECRET_CONTEXT, clear.as_bytes())
                .map(|blob| STANDARD.encode(blob))
                .map_err(ApiError::internal)?,
        ),
        None => None,
    };
    let json = serde_json::to_string(&s).map_err(ApiError::internal)?;
    let view = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            store_setting(&tx, "oidc", &json)?;
            match sealed {
                Some(sealed) => store_setting(&tx, "oidc_secret", &sealed)?,
                None if !keep => {
                    tx.execute("DELETE FROM settings WHERE key = 'oidc_secret'", [])?;
                }
                None => {}
            }
            let view = view(&tx)?;
            tx.commit()?;
            Ok(view)
        })
        .await?;
    tracing::info!("Connexion par un fournisseur OpenID réglée par « {} ».", me.username);
    Ok(Json(view))
}

enum Purpose {
    Login,
    /// Compte invité qui n'a pas encore de mot de passe : empreinte du jeton de son lien.
    Invite([u8; 32]),
    /// Association demandée depuis Mon compte, mot de passe vérifié.
    Link(i64),
}

/// Connexion en cours, entre le départ vers le fournisseur et son retour.
struct Flow {
    purpose: Purpose,
    provider: Provider,
    redirect_uri: String,
    nonce: String,
    verifier: String,
    /// Empreinte du cookie posé au départ : le retour doit venir du même navigateur.
    browser: [u8; 32],
    expires: Instant,
}

#[derive(Default)]
pub struct Flows(Mutex<HashMap<String, Flow>>);

impl Flows {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Flow>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, state: String, flow: Flow) -> Result<(), ApiError> {
        let now = Instant::now();
        let mut flows = self.lock();
        flows.retain(|_, f| f.expires > now);
        if flows.len() >= MAX_FLOWS {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_attempts",
                "Trop d'essais : réessayez dans quelques minutes.",
            ));
        }
        flows.insert(state, flow);
        Ok(())
    }

    fn finish(&self, state: &str) -> Option<Flow> {
        self.lock().remove(state).filter(|f| f.expires > Instant::now())
    }
}

fn random_text() -> Result<String, ApiError> {
    Ok(B64.encode(random::<32>().map_err(ApiError::internal)?))
}

#[derive(Debug, Deserialize)]
struct StartRequest {
    /// Jeton d'un lien d'invitation, quand la personne choisit ce service plutôt qu'un mot de passe.
    #[serde(default)]
    invite: Option<String>,
}

async fn start_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<StartRequest>,
) -> Result<Response, ApiError> {
    let purpose = match req.invite {
        Some(token) => Purpose::Invite(auth::hash_token(&token).ok_or_else(users::invalid_link)?),
        None => Purpose::Login,
    };
    start(&state, &headers, purpose).await
}

#[derive(Debug, Deserialize)]
struct PasswordConfirm {
    password: String,
}

async fn start_link(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Response, ApiError> {
    security::confirm_password(&state, &me, req.password).await?;
    start(&state, &headers, Purpose::Link(me.id)).await
}

/// Sans mot de passe, un compte ne peut pas être dissocié : `confirm_password` le refuse, et il resterait sans accès.
async fn unlink(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<security::SecurityView>, ApiError> {
    security::confirm_password(&state, &me, req.password).await?;
    let view = state
        .db
        .call(move |conn| {
            conn.execute("DELETE FROM oidc_identities WHERE user_id = ?1", [me.id])?;
            security::load_security(conn, me.id)
        })
        .await?;
    Ok(Json(view))
}

async fn start(state: &AppState, headers: &HeaderMap, purpose: Purpose) -> Result<Response, ApiError> {
    let settings = state.db.call(|conn| Ok(load(conn)?)).await?;
    if !settings.enabled {
        return Err(turned_off());
    }
    // L'adresse de retour part de la page ouverte par la personne ; le fournisseur refuse celles qu'il ne connaît pas.
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(web_url)
        .ok_or_else(|| invalid("sso_origin", "Ouvrez Horizon dans un navigateur pour vous connecter."))?;
    let redirect_uri = format!(
        "{}{}{CALLBACK}",
        origin.origin().ascii_serialization(),
        state.config.base_path
    );
    let provider = discover(&client(state)?, &settings.issuer).await?;
    let (key, nonce, verifier, browser) = (random_text()?, random_text()?, random_text()?, random_text()?);
    let mut url = Url::parse(&provider.authorization_endpoint).map_err(ApiError::internal)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &settings.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", &scopes(&provider))
        .append_pair("state", &key)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &B64.encode(Sha256::digest(verifier.as_bytes())))
        .append_pair("code_challenge_method", "S256");
    state.sso.start(
        key,
        Flow {
            purpose,
            provider,
            redirect_uri,
            nonce,
            verifier,
            browser: Sha256::digest(browser.as_bytes()).into(),
            expires: Instant::now() + FLOW_TTL,
        },
    )?;
    let cookie = flow_cookie(state, headers, &browser, FLOW_TTL.as_secs());
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "url": String::from(url) })),
    )
        .into_response())
}

/// Demander une portée inconnue fait échouer toute la connexion chez certains fournisseurs (Keycloak).
fn scopes(provider: &Provider) -> String {
    let known = &provider.scopes_supported;
    let wanted = ["profile", "email", "groups"]
        .into_iter()
        .filter(|s| known.iter().any(|k| k == s) || (known.is_empty() && *s != "groups"));
    ["openid"].into_iter().chain(wanted).collect::<Vec<_>>().join(" ")
}

fn flow_cookie(state: &AppState, headers: &HeaderMap, value: &str, max_age_s: u64) -> HeaderValue {
    let secure = if auth::is_https(headers) { "; Secure" } else { "" };
    let path = &state.config.base_path;
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Path={path}{CALLBACK}; Max-Age={max_age_s}; HttpOnly; SameSite=Lax{secure}"
    ))
    .expect("cookie composé de caractères ASCII validés")
}

fn flow_cookie_from(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value)
}

/// Retour du fournisseur. Une page, pas un appel de l'interface : tout finit par une redirection vers l'accueil, qui
/// lit le résultat après le `#`.
async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let home = &state.config.base_path;
    let (target, session) = match finish(&state, &headers, &query).await {
        Ok(Some(session)) => (home.clone(), Some(session)),
        Ok(None) => (format!("{home}#sso=linked"), None),
        Err(code) => (format!("{home}#sso={code}"), None),
    };
    let mut response = StatusCode::SEE_OTHER.into_response();
    let h = response.headers_mut();
    h.insert(header::LOCATION, HeaderValue::from_str(&target).expect("adresse ASCII"));
    h.append(header::SET_COOKIE, flow_cookie(&state, &headers, "", 0));
    if let Some(session) = session {
        let https = auth::is_https(&headers);
        h.append(
            header::SET_COOKIE,
            auth::set_session_cookie(&session, &state.config.base_path, https),
        );
    }
    response
}

/// Renvoie la session ouverte, rien pour une simple association, ou le code d'erreur traduit par l'interface.
async fn finish(
    state: &AppState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Result<Option<String>, &'static str> {
    let refused = |reason: &str| {
        tracing::warn!("Connexion OpenID refusée : {reason}.");
        "sso_failed"
    };
    let internal = |e: DbError| {
        tracing::error!("{e}");
        "sso_failed"
    };
    let flow = query
        .get("state")
        .and_then(|key| state.sso.finish(key))
        .ok_or("sso_expired")?;
    let browser: Option<[u8; 32]> = flow_cookie_from(headers).map(|c| Sha256::digest(c.as_bytes()).into());
    if browser != Some(flow.browser) {
        return Err("sso_expired");
    }
    if let Some(error) = query.get("error") {
        let shown: String = error.chars().filter(|c| c.is_ascii_graphic()).take(60).collect();
        tracing::warn!("Le fournisseur OpenID a répondu « {shown} ».");
        return Err(if error == "access_denied" {
            "sso_denied"
        } else {
            "sso_failed"
        });
    }
    let code = query.get("code").ok_or_else(|| refused("code absent"))?;

    let (settings, sealed) = state
        .db
        .call(|conn| Ok((load(conn)?, setting(conn, "oidc_secret")?)))
        .await
        .map_err(internal)?;
    if !settings.enabled || settings.issuer != flow.provider.issuer {
        return Err("sso_expired");
    }
    let secret = match sealed {
        Some(sealed) => STANDARD
            .decode(sealed)
            .ok()
            .and_then(|blob| state.secrets.open(SECRET_CONTEXT, &blob))
            .and_then(|clear| String::from_utf8(clear).ok())
            .ok_or_else(|| refused("secret du client illisible (secret.key remplacé ?)"))?,
        None => String::new(),
    };
    let client = client(state).map_err(|_| "sso_failed")?;
    let identity = identify(&client, &settings, &secret, &flow, code)
        .await
        .map_err(|e| refused(&e))?;

    let signed_in = match flow.purpose {
        Purpose::Link(_) => auth::session_cookie_from(headers).and_then(auth::hash_token),
        _ => None,
    };
    let session = auth::new_session_token().map_err(|e| refused(&e))?;
    let session_hash = session.hash;
    let outcome = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let outcome = match flow.purpose {
                Purpose::Link(user) => {
                    let current = signed_in.map(|hash| api::user_for_session(&tx, &hash)).transpose()?;
                    if current.flatten().map(|u| u.id) == Some(user) {
                        link(&tx, &identity, user)?.map(|()| None)
                    } else {
                        Err("sso_expired")
                    }
                }
                Purpose::Invite(hash) => accept_invite(&tx, &identity, &hash)?.map(Some),
                Purpose::Login => find_or_create(&tx, &settings, &identity)?.map(Some),
            };
            let outcome = match outcome {
                Ok(Some(user)) => open_session(&tx, &settings, &identity, user, &session_hash)?.map(Some),
                Ok(None) => Ok(None),
                Err(code) => Err(code),
            };
            if outcome.is_ok() {
                tx.commit()?;
            }
            Ok(outcome)
        })
        .await
        .map_err(internal)?;
    match outcome {
        Ok(Some(username)) => {
            tracing::info!("« {username} » connecté par le fournisseur OpenID.");
            Ok(Some(session.cookie_value))
        }
        Ok(None) => Ok(None),
        Err(code) => {
            tracing::warn!("Connexion OpenID refusée : {code}.");
            Err(code)
        }
    }
}

/// Personne reconnue par le fournisseur.
#[derive(Debug, Default, PartialEq)]
struct Identity {
    issuer: String,
    subject: String,
    username: Option<String>,
    display_name: Option<String>,
    /// En minuscules. Vide aussi quand le fournisseur ne transmet pas les groupes : un droit non confirmé est retiré.
    groups: HashSet<String>,
}

async fn identify(
    client: &Client,
    settings: &Settings,
    secret: &str,
    flow: &Flow,
    code: &str,
) -> Result<Identity, String> {
    let step = |name: &'static str| move |p: Problem| format!("{name} : {}", p.error);
    let provider = &flow.provider;
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", flow.redirect_uri.as_str()),
        ("code_verifier", flow.verifier.as_str()),
    ];
    let methods = &provider.token_endpoint_auth_methods_supported;
    let basic = !secret.is_empty() && (methods.is_empty() || methods.iter().any(|m| m == "client_secret_basic"));
    if !basic {
        form.push(("client_id", &settings.client_id));
        if !secret.is_empty() {
            form.push(("client_secret", secret));
        }
    }
    let body: Vec<String> = form.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
    let mut request = client
        .post(&provider.token_endpoint)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body.join("&"));
    if basic {
        request = request.basic_auth(encode(&settings.client_id), Some(encode(secret)));
    }
    let tokens = fetch(request).await.map_err(step("échange du code"))?;
    let id_token = tokens["id_token"].as_str().ok_or("jeton d'identité absent")?;
    let keys = fetch(client.get(&provider.jwks_uri))
        .await
        .map_err(step("clés du fournisseur"))?;
    let expected = Expected {
        issuer: &provider.issuer,
        client_id: &settings.client_id,
        secret,
        nonce: &flow.nonce,
        now_s: now_ms().div_euclid(1000),
    };
    let mut claims = verify(id_token, &keys, &expected)?;
    // Authelia et Pocket ID ne mettent pas toujours le nom et les groupes dans le jeton d'identité.
    if let (Some(url), Some(token)) = (&provider.userinfo_endpoint, tokens["access_token"].as_str())
        && let Ok(Value::Object(more)) = fetch(client.get(url).bearer_auth(token)).await
        && more.get("sub") == claims.get("sub")
    {
        for (name, value) in more {
            claims.entry(name).or_insert(value);
        }
    }
    Ok(identity(&provider.issuer, &claims))
}

fn identity(issuer: &str, claims: &Map<String, Value>) -> Identity {
    let text = |name: &str| claims.get(name).and_then(Value::as_str).map(str::trim);
    let local = |mail: &str| mail.split('@').next().unwrap_or_default().to_owned();
    let username = text("preferred_username")
        .map(|n| if n.contains('@') { local(n) } else { n.to_owned() })
        .filter(|n| !n.is_empty())
        .or_else(|| text("email").map(local))
        .map(|n| n.split_whitespace().collect::<Vec<_>>().join("-"));
    let groups = match claims.get("groups") {
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(one)) => vec![one.as_str()],
        _ => Vec::new(),
    };
    Identity {
        issuer: issuer.to_owned(),
        subject: text("sub").unwrap_or_default().to_owned(),
        username: username.and_then(|n| api::validate_username(&n).ok()),
        display_name: text("name").filter(|n| !n.is_empty()).map(str::to_owned),
        // Keycloak écrit les groupes comme des chemins, « /famille ».
        groups: groups
            .into_iter()
            .map(|g| g.trim().trim_start_matches('/').to_lowercase())
            .filter(|g| !g.is_empty())
            .collect(),
    }
}

struct Expected<'a> {
    issuer: &'a str,
    client_id: &'a str,
    secret: &'a str,
    nonce: &'a str,
    now_s: i64,
}

fn verify(token: &str, keys: &Value, expected: &Expected) -> Result<Map<String, Value>, &'static str> {
    let mut parts = token.split('.');
    let (Some(head), Some(body), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err("jeton d'identité illisible");
    };
    let decode = |part: &str| {
        B64.decode(part.trim_end_matches('='))
            .map_err(|_| "jeton d'identité illisible")
    };
    let header: Value = serde_json::from_slice(&decode(head)?).map_err(|_| "jeton d'identité illisible")?;
    if header.get("crit").is_some() {
        return Err("jeton d'identité avec une extension inconnue");
    }
    let message = &token.as_bytes()[..head.len() + 1 + body.len()];
    check_signature(&header, keys, expected.secret, message, &decode(sig)?)?;

    let claims: Map<String, Value> =
        serde_json::from_slice(&decode(body)?).map_err(|_| "jeton d'identité illisible")?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    if text("iss") != Some(expected.issuer) {
        return Err("émetteur différent");
    }
    let audiences: Vec<&str> = match claims.get("aud") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !audiences.contains(&expected.client_id) {
        return Err("jeton destiné à une autre application");
    }
    if text("azp").is_some_and(|azp| azp != expected.client_id) {
        return Err("jeton destiné à une autre application");
    }
    let expires = claims.get("exp").and_then(Value::as_f64).unwrap_or_default() as i64;
    if expires + CLOCK_SKEW_S < expected.now_s {
        return Err("jeton d'identité périmé (horloges décalées ?)");
    }
    if text("nonce") != Some(expected.nonce) {
        return Err("jeton d'une autre connexion");
    }
    if text("sub").is_none_or(|s| s.trim().is_empty() || s.len() > SUBJECT_MAX) {
        return Err("identifiant de la personne absent");
    }
    Ok(claims)
}

/// `HS256` (authentik sans clé de signature) se vérifie avec le secret du client et lui seul : une clé publique n'y
/// sert jamais, sans quoi n'importe qui pourrait signer avec.
fn check_signature(header: &Value, keys: &Value, secret: &str, message: &[u8], sig: &[u8]) -> Result<(), &'static str> {
    let alg = header["alg"].as_str().unwrap_or_default();
    if alg == "HS256" && !secret.is_empty() {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        return ring::hmac::verify(&key, message, sig).map_err(|_| "signature invalide");
    }
    let family = match alg {
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => "RSA",
        "ES256" | "ES384" => "EC",
        "EdDSA" | "Ed25519" => "OKP",
        _ => return Err("algorithme de signature refusé"),
    };
    let kid = header.get("kid").and_then(Value::as_str);
    let keys = keys["keys"].as_array().map(Vec::as_slice).unwrap_or_default();
    let candidates = keys.iter().filter(|k| {
        let same_id = match (kid, k.get("kid").and_then(Value::as_str)) {
            (Some(wanted), Some(found)) => wanted == found,
            _ => true,
        };
        k["kty"] == family && k.get("use").is_none_or(|u| u == "sig") && same_id
    });
    for key in candidates {
        if verified(alg, key, message, sig).is_some() {
            return Ok(());
        }
    }
    Err("signature invalide")
}

fn verified(alg: &str, key: &Value, message: &[u8], sig: &[u8]) -> Option<()> {
    let part = |name: &str| B64.decode(key[name].as_str()?.trim_end_matches('=')).ok();
    if let Some(params) = match alg {
        "RS256" => Some(&signature::RSA_PKCS1_2048_8192_SHA256),
        "RS384" => Some(&signature::RSA_PKCS1_2048_8192_SHA384),
        "RS512" => Some(&signature::RSA_PKCS1_2048_8192_SHA512),
        "PS256" => Some(&signature::RSA_PSS_2048_8192_SHA256),
        "PS384" => Some(&signature::RSA_PSS_2048_8192_SHA384),
        "PS512" => Some(&signature::RSA_PSS_2048_8192_SHA512),
        _ => None,
    } {
        let (n, e) = (part("n")?, part("e")?);
        return RsaPublicKeyComponents { n, e }.verify(params, message, sig).ok();
    }
    if matches!(alg, "EdDSA" | "Ed25519") {
        return UnparsedPublicKey::new(&signature::ED25519, part("x")?)
            .verify(message, sig)
            .ok();
    }
    let (params, curve, size): (&dyn signature::VerificationAlgorithm, _, _) = match alg {
        "ES256" => (&signature::ECDSA_P256_SHA256_FIXED, "P-256", 32),
        _ => (&signature::ECDSA_P384_SHA384_FIXED, "P-384", 48),
    };
    let (x, y) = (part("x")?, part("y")?);
    if key["crv"] != curve || x.len() != size || y.len() != size {
        return None;
    }
    let point = [&[4u8][..], &x, &y].concat();
    UnparsedPublicKey::new(params, point).verify(message, sig).ok()
}

type Checked<T> = Result<Result<T, &'static str>, DbError>;

fn linked_user(tx: &Transaction, identity: &Identity) -> rusqlite::Result<Option<i64>> {
    tx.query_row(
        "SELECT user_id FROM oidc_identities WHERE issuer = ?1 AND subject = ?2",
        [&identity.issuer, &identity.subject],
        |r| r.get(0),
    )
    .optional()
}

/// Une personne chez le fournisseur ne sert qu'à un compte ; un compte change de personne en s'associant de nouveau.
fn link(tx: &Transaction, identity: &Identity, user: i64) -> Checked<()> {
    if linked_user(tx, identity)?.is_some_and(|other| other != user) {
        return Ok(Err("sso_taken"));
    }
    tx.execute(
        "INSERT OR REPLACE INTO oidc_identities (issuer, subject, user_id, created_ms) VALUES (?1, ?2, ?3, ?4)",
        params![identity.issuer, identity.subject, user, now_ms()],
    )?;
    Ok(Ok(()))
}

/// Seul un compte qui n'a pas encore de mot de passe accepte son invitation ainsi : un lien de réinitialisation
/// intercepté ne doit pas permettre d'y associer sa propre identité.
fn accept_invite(tx: &Transaction, identity: &Identity, link_hash: &[u8; 32]) -> Checked<i64> {
    let user: Option<i64> = tx
        .query_row(
            "SELECT u.id FROM password_links l JOIN users u ON u.id = l.user_id
             WHERE l.token_hash = ?1 AND l.expires_ms > ?2 AND l.kind = 'invite' AND u.password_hash IS NULL",
            params![link_hash.as_slice(), now_ms()],
            |r| r.get(0),
        )
        .optional()?;
    let Some(user) = user else {
        return Ok(Err("link_invalid"));
    };
    if let Err(code) = link(tx, identity, user)? {
        return Ok(Err(code));
    }
    tx.execute("DELETE FROM password_links WHERE user_id = ?1", [user])?;
    Ok(Ok(user))
}

fn find_or_create(tx: &Transaction, settings: &Settings, identity: &Identity) -> Checked<i64> {
    if let Some(user) = linked_user(tx, identity)? {
        return Ok(Ok(user));
    }
    if !settings.create_accounts || api::user_count(tx)? == 0 {
        return Ok(Err("sso_unknown"));
    }
    let Some(username) = &identity.username else {
        return Ok(Err("sso_no_username"));
    };
    let taken = tx
        .query_row("SELECT 1 FROM users WHERE username = ?1", [username], |_| Ok(()))
        .optional()?
        .is_some();
    if taken {
        return Ok(Err("sso_username_taken"));
    }
    let display_name =
        api::validate_display_name(identity.display_name.as_deref(), username).unwrap_or_else(|_| username.clone());
    tx.execute(
        "INSERT INTO users (username, display_name, password_hash, is_admin, created_ms) VALUES (?1, ?2, NULL, 0, ?3)",
        params![username, display_name, now_ms()],
    )?;
    let user = tx.last_insert_rowid();
    users::personal_group(tx, user)?;
    Ok(link(tx, identity, user)?.map(|()| user))
}

fn open_session(
    tx: &Transaction,
    settings: &Settings,
    identity: &Identity,
    user: i64,
    session_hash: &[u8; 32],
) -> Checked<String> {
    let (username, disabled): (String, bool) =
        tx.query_row("SELECT username, disabled FROM users WHERE id = ?1", [user], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if disabled {
        return Ok(Err("account_disabled"));
    }
    apply_groups(tx, settings, identity, user)?;
    let now = now_ms();
    tx.execute("DELETE FROM sessions WHERE expires_ms <= ?1", [now])?;
    tx.execute("UPDATE users SET last_login_ms = ?1 WHERE id = ?2", params![now, user])?;
    api::insert_session(tx, session_hash, user, now)?;
    Ok(Ok(username))
}

/// Droits et groupes donnés par le fournisseur, relus à chaque connexion.
fn apply_groups(tx: &Transaction, settings: &Settings, identity: &Identity, user: i64) -> Result<(), DbError> {
    if !settings.admin_group.is_empty() {
        let member = identity.groups.contains(&settings.admin_group.to_lowercase());
        let (is_admin, has_password): (bool, bool) = tx.query_row(
            "SELECT is_admin, password_hash IS NOT NULL FROM users WHERE id = ?1",
            [user],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if member && !is_admin {
            tx.execute("UPDATE users SET is_admin = 1 WHERE id = ?1", [user])?;
            // Un administrateur gère les sections partagées : les siennes le deviennent.
            tx.execute("UPDATE sections SET owner_id = NULL WHERE owner_id = ?1", [user])?;
        }
        // Un administrateur qui a un mot de passe Horizon l'est par décision locale : le fournisseur ne l'écarte pas.
        if !member && is_admin && !has_password && users::other_active_admins(tx, user)? > 0 {
            tx.execute("UPDATE users SET is_admin = 0 WHERE id = ?1", [user])?;
        }
        users::sync_admin_group(tx)?;
    }
    if settings.sync_groups {
        let shared: Vec<(i64, String)> = tx
            .prepare("SELECT id, name FROM user_groups WHERE owner_id IS NULL AND admins = 0")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (group, name) in shared {
            if identity.groups.contains(&name.to_lowercase()) {
                tx.execute(
                    "INSERT OR IGNORE INTO group_members (group_id, user_id, oidc) VALUES (?1, ?2, 1)",
                    [group, user],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM group_members WHERE group_id = ?1 AND user_id = ?2 AND oidc = 1",
                    [group, user],
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: Expected = Expected {
        issuer: "https://id.example.com",
        client_id: "horizon",
        secret: "secret-du-client",
        nonce: "n-1",
        now_s: 1_000_000,
    };

    fn claims() -> Value {
        json!({ "iss": "https://id.example.com", "aud": ["horizon"], "exp": 1_000_300, "nonce": "n-1", "sub": "u-1" })
    }

    fn hs256(claims: &Value, secret: &str) -> String {
        let part = |v: &Value| B64.encode(v.to_string());
        let message = format!("{}.{}", part(&json!({ "alg": "HS256" })), part(claims));
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        let sig = B64.encode(ring::hmac::sign(&key, message.as_bytes()));
        format!("{message}.{sig}")
    }

    #[test]
    fn claims_are_checked() {
        let run = |c: &Value| verify(&hs256(c, "secret-du-client"), &json!({}), &EXPECTED);
        assert_eq!(run(&claims()).unwrap()["sub"], "u-1");
        for (name, value) in [
            ("iss", json!("https://autre.example.com")),
            ("aud", json!("autre")),
            ("azp", json!("autre")),
            ("exp", json!(999_000)),
            ("nonce", json!("n-2")),
            ("nonce", Value::Null),
            ("sub", json!(" ")),
        ] {
            let mut bad = claims();
            bad[name] = value;
            assert!(run(&bad).is_err(), "{name}");
        }
    }

    #[test]
    fn signatures_are_required() {
        let good = hs256(&claims(), "secret-du-client");
        assert!(verify(&hs256(&claims(), "autre"), &json!({}), &EXPECTED).is_err());
        // Client public : aucun secret, donc aucun jeton HS256 ne peut être accepté.
        let public = Expected { secret: "", ..EXPECTED };
        assert!(verify(&hs256(&claims(), ""), &json!({}), &public).is_err());
        let unsigned = format!(
            "{}.{}.",
            B64.encode(r#"{"alg":"none"}"#),
            good.split('.').nth(1).unwrap()
        );
        assert!(verify(&unsigned, &json!({}), &EXPECTED).is_err());
    }

    #[test]
    fn rsa_signatures_are_verified() {
        let n = "poiJgk81L9pEBH6yo9y-tAwOLAfTB7mZ_N6dZNjgsTZIFxkyLdksP33EyfzItYymOkcxT_jvQrfebNwXGppp89GIAxoQ\
             rUR58HFzlR77fyEi3tOr_pOBRCr_yYUv4Go2uBGAS-8at3tvdAD1pyPxA9amBXakKyuX815TJsCHbcQXwGoxOAd3AXpV\
             qHHzJ_OmJezFodJ3xPknFpxMlTDPsSh6Zcwsugzz5ew1mL7BgDZzRiE65Mvr3wL_l1H_yVKjewwbRauMKXJaaNRU_3gd\
             Veq3M2vxciSHzWj3Xh7whes7ALb7fFrq1BnvVmIzlkiA4OYio4Onht3tla2gDBkdIw";
        let sig = B64
            .decode(
                "BXlvM7e686Ff7eEN29WlJKpbgMdkDHVz-4fd9Nm8Bc-nMqXsvpLj75g2QCJijht7XcRVAyDZXeSBYf0NkF-L6hde2SES\
             bDlJ54a6SbbppGYWY_jrSfbEo_wh_FVCQTN5qaghI3q0Eq_sMu7JtJnfUGCyAs7rISupByH3qIJ23h9XhpHyj4EtKIrM\
             -T2iwB4tFb7WVk_0MH91NmNTy3R0vN5856S59JqVGmHkJzCsgU4eLy34kNYeYrbeCbB6Oj1Om66zPhC0Xh7c7LG9YJW9\
             LSzxDGDEAWyoFkuXGWFK6nssdJVkAR-zEGGLo7YbVj0Pto4JoonivmFfoXdz9XIIVQ",
            )
            .unwrap();
        let keys = |kid: &str, usage: &str| json!({ "keys": [{ "kty": "RSA", "kid": kid, "use": usage, "n": n, "e": "AQAB" }] });
        let head = json!({ "alg": "RS256", "kid": "a" });
        let check = |head: &Value, keys: &Value, message: &[u8]| check_signature(head, keys, "", message, &sig);
        let message = b"eyJhbGciOiJSUzI1NiJ9.e30";
        assert!(check(&head, &keys("a", "sig"), message).is_ok());
        assert!(check(&json!({ "alg": "RS256" }), &keys("a", "sig"), message).is_ok());
        assert!(check(&head, &keys("b", "sig"), message).is_err());
        assert!(check(&head, &keys("a", "enc"), message).is_err());
        assert!(check(&head, &keys("a", "sig"), b"eyJhbGciOiJSUzI1NiJ9.e31").is_err());
    }

    #[test]
    fn people_are_described_by_their_claims() {
        let who = |v: Value| identity("i", v.as_object().unwrap());
        let tom = who(json!({ "sub": "1", "preferred_username": "tom", "name": "Tom", "groups": ["/Famille", " "] }));
        assert_eq!(tom.username.as_deref(), Some("tom"));
        assert_eq!(tom.groups, HashSet::from(["famille".to_owned()]));
        let lea = who(json!({ "sub": "2", "email": "lea.b@example.com" }));
        assert_eq!(lea.username.as_deref(), Some("lea.b"));
        assert_eq!(
            who(json!({ "sub": "3", "preferred_username": "Jean Paul" }))
                .username
                .as_deref(),
            Some("Jean-Paul")
        );
        assert_eq!(who(json!({ "sub": "4" })).username, None);
    }

    #[test]
    fn issuers_and_scopes() {
        for raw in [
            "https://id.example.com",
            " https://id.example.com/ ",
            "https://id.example.com/.well-known/openid-configuration",
        ] {
            assert_eq!(trimmed_issuer(raw), "https://id.example.com");
        }
        let provider = |supported: &[&str]| -> Provider {
            serde_json::from_value(
                json!({ "issuer": "i", "authorization_endpoint": "a", "token_endpoint": "t",
                "jwks_uri": "j", "scopes_supported": supported }),
            )
            .unwrap()
        };
        assert_eq!(scopes(&provider(&[])), "openid profile email");
        assert_eq!(
            scopes(&provider(&["openid", "groups", "profile"])),
            "openid profile groups"
        );
    }
}
