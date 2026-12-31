use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{self, ApiError, CurrentUser, JsonBody, Site, UserView};
use crate::app::AppState;
use crate::db::{DbError, now_ms};
use crate::passkey::{self, Expected};
use crate::secrets::random;
use crate::{auth, oidc, totp};

const CEREMONY_TTL: Duration = Duration::from_secs(300);
const TOTP_SETUP_TTL: Duration = Duration::from_secs(600);
const PENDING_TTL: Duration = Duration::from_secs(300);
const PENDING_ATTEMPTS: u32 = 5;
const MAX_ENTRIES: usize = 1000;
const PASSKEY_NAME_MAX: usize = 60;
const CEREMONY_TIMEOUT_MS: u64 = 300_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/login/code", post(login_code))
        .route("/passkeys/login/options", post(passkey_login_options))
        .route("/passkeys/login", post(passkey_login))
        .route("/me/security", get(security))
        .route("/me/passkeys/options", post(passkey_options))
        .route("/me/passkeys", post(add_passkey))
        .route("/me/passkeys/{id}", delete(remove_passkey))
        .route("/me/totp/setup", post(totp_setup))
        .route("/me/totp", post(totp_enable).delete(totp_disable))
        .route("/me/recovery-codes", post(renew_recovery_codes))
}

enum Purpose {
    Login,
    Register(i64),
}

struct Ceremony {
    purpose: Purpose,
    rp_id: String,
    origin: String,
    expires: Instant,
}

struct Pending {
    user_id: i64,
    username: String,
    attempts: u32,
    expires: Instant,
}

#[derive(Default)]
struct Flows {
    ceremonies: HashMap<String, Ceremony>,
    pending: HashMap<String, Pending>,
    totp_setup: HashMap<i64, ([u8; totp::SECRET_LEN], Instant)>,
}

/// Étapes en cours, gardées en mémoire quelques minutes : défis des passkeys, connexions qui attendent leur second
/// facteur, activations TOTP. Un redémarrage les annule, il suffit de recommencer.
#[derive(Default)]
pub struct Ceremonies(Mutex<Flows>);

fn too_many() -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
        "Trop d'essais : réessayez dans quelques minutes.",
    )
}

fn random_text<const N: usize>() -> Result<String, ApiError> {
    Ok(B64.encode(random::<N>().map_err(ApiError::internal)?))
}

impl Ceremonies {
    fn lock(&self) -> MutexGuard<'_, Flows> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, purpose: Purpose, rp_id: String, origin: String) -> Result<String, ApiError> {
        let challenge = random_text::<32>()?;
        let now = Instant::now();
        let mut flows = self.lock();
        flows.ceremonies.retain(|_, c| c.expires > now);
        if flows.ceremonies.len() >= MAX_ENTRIES {
            return Err(too_many());
        }
        flows.ceremonies.insert(
            challenge.clone(),
            Ceremony {
                purpose,
                rp_id,
                origin,
                expires: now + CEREMONY_TTL,
            },
        );
        Ok(challenge)
    }

    fn finish(&self, challenge: &str) -> Option<Ceremony> {
        self.lock()
            .ceremonies
            .remove(challenge)
            .filter(|c| c.expires > Instant::now())
    }

    fn start_pending(&self, user_id: i64, username: &str) -> Result<String, ApiError> {
        let token = random_text::<32>()?;
        let now = Instant::now();
        let mut flows = self.lock();
        flows.pending.retain(|_, p| p.expires > now);
        if flows.pending.len() >= MAX_ENTRIES {
            return Err(too_many());
        }
        flows.pending.insert(
            token.clone(),
            Pending {
                user_id,
                username: username.to_owned(),
                attempts: 0,
                expires: now + PENDING_TTL,
            },
        );
        Ok(token)
    }

    fn pending(&self, token: &str) -> Option<(i64, String)> {
        let flows = self.lock();
        let p = flows.pending.get(token).filter(|p| p.expires > Instant::now())?;
        Some((p.user_id, p.username.clone()))
    }

    fn pending_failed(&self, token: &str) {
        let mut flows = self.lock();
        if let Some(p) = flows.pending.get_mut(token) {
            p.attempts += 1;
            if p.attempts >= PENDING_ATTEMPTS {
                flows.pending.remove(token);
            }
        }
    }

    fn end_pending(&self, token: &str) {
        self.lock().pending.remove(token);
    }
}

/// Mot de passe correct, double authentification active : pas encore de session, un jeton pour l'étape suivante.
pub fn second_factor(state: &AppState, user_id: i64, username: &str) -> Result<Response, ApiError> {
    let token = state.ceremonies.start_pending(user_id, username)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "second_factor": { "token": token } })),
    )
        .into_response())
}

pub fn has_second_factor(conn: &Connection, user_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT totp_secret IS NOT NULL FROM users WHERE id = ?1",
        [user_id],
        |r| r.get(0),
    )
}

fn totp_context(user_id: i64) -> String {
    format!("totp:{user_id}")
}

fn wrong_password() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "wrong_password",
        "Mot de passe actuel incorrect.",
    )
}

/// Toute modification de la sécurité du compte redemande le mot de passe : une session volée ne suffit pas à
/// ajouter sa propre passkey ou à couper la double authentification.
pub(crate) async fn confirm_password(state: &AppState, me: &UserView, password: String) -> Result<(), ApiError> {
    if let Some(wait) = state.limiter.wait(&me.username) {
        return Err(api::retry_later(wait));
    }
    if password.len() > auth::PASSWORD_MAX_BYTES {
        return Err(wrong_password());
    }
    let id = me.id;
    let stored: Option<String> = state
        .db
        .call(move |conn| Ok(conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| r.get(0))?))
        .await?;
    let ok = tokio::task::spawn_blocking(move || auth::verify_password(stored.as_deref(), &password))
        .await
        .map_err(ApiError::internal)?;
    if !ok {
        state.limiter.failed(&me.username);
        return Err(wrong_password());
    }
    Ok(())
}

fn passkeys_unavailable() -> ApiError {
    ApiError::invalid(
        "passkey_unavailable",
        "Les passkeys demandent d'ouvrir Horizon par une adresse https:// avec un nom de domaine.",
    )
}

/// Origine de la page qui fait la requête, et le domaine des passkeys qui en découle.
fn page_origin(headers: &HeaderMap) -> Result<(String, String), ApiError> {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(passkeys_unavailable)?;
    let rp_id = passkey::relying_party(origin).ok_or_else(passkeys_unavailable)?;
    Ok((origin.to_owned(), rp_id))
}

fn same_origin(headers: &HeaderMap, ceremony: &Ceremony) -> bool {
    headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) == Some(ceremony.origin.as_str())
}

#[derive(Debug, Deserialize)]
struct CodeRequest {
    token: String,
    code: String,
}

enum CodeOutcome {
    Gone,
    Wrong,
    SignedIn(Box<UserView>, Site),
}

async fn login_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<CodeRequest>,
) -> Result<Response, ApiError> {
    let expired = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "second_factor_expired",
            "Délai dépassé : reconnectez-vous.",
        )
    };
    let (user_id, username) = state.ceremonies.pending(&req.token).ok_or_else(expired)?;
    if let Some(wait) = state.limiter.wait(&username) {
        return Err(api::retry_later(wait));
    }
    let session = auth::new_session_token().map_err(ApiError::internal)?;
    let session_hash = session.hash;
    let secrets = state.secrets.clone();
    let code = req.code.chars().take(64).collect::<String>();
    let outcome = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let row: Option<(Option<Vec<u8>>, Option<i64>)> = tx
                .query_row(
                    "SELECT totp_secret, totp_last_step FROM users WHERE id = ?1 AND disabled = 0",
                    [user_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((Some(sealed), last_step)) = row else {
                return Ok(CodeOutcome::Gone);
            };
            let accepted = if totp::looks_like_code(&code) {
                let step = secrets
                    .open(&totp_context(user_id), &sealed)
                    .and_then(|secret| totp::verify(&secret, &code, now_ms(), last_step));
                if let Some(step) = step {
                    tx.execute(
                        "UPDATE users SET totp_last_step = ?1 WHERE id = ?2",
                        params![step, user_id],
                    )?;
                }
                step.is_some()
            } else if let Some(hash) = totp::recovery_hash(&code) {
                tx.execute(
                    "DELETE FROM recovery_codes WHERE user_id = ?1 AND code_hash = ?2",
                    params![user_id, hash.as_slice()],
                )? == 1
            } else {
                false
            };
            if !accepted {
                return Ok(CodeOutcome::Wrong);
            }
            let now = now_ms();
            tx.execute(
                "UPDATE users SET last_login_ms = ?1 WHERE id = ?2",
                params![now, user_id],
            )?;
            api::insert_session(&tx, &session_hash, user_id, now)?;
            let user = api::user_for_session(&tx, &session_hash)?;
            let site = Site::load(&tx)?;
            tx.commit()?;
            Ok(user.map_or(CodeOutcome::Gone, |u| CodeOutcome::SignedIn(Box::new(u), site)))
        })
        .await?;
    match outcome {
        CodeOutcome::Gone => {
            state.ceremonies.end_pending(&req.token);
            Err(expired())
        }
        CodeOutcome::Wrong => {
            state.limiter.failed(&username);
            state.ceremonies.pending_failed(&req.token);
            tracing::warn!("Code de double authentification refusé pour « {username} ».");
            Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "invalid_code",
                "Code incorrect.",
            ))
        }
        CodeOutcome::SignedIn(user, site) => {
            state.ceremonies.end_pending(&req.token);
            state.limiter.succeeded(&username);
            Ok(api::signed_in(&state, &headers, &session.cookie_value, *user, site))
        }
    }
}

async fn passkey_login_options(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(_): JsonBody<serde::de::IgnoredAny>,
) -> Result<Json<Value>, ApiError> {
    let (origin, rp_id) = page_origin(&headers)?;
    let challenge = state.ceremonies.start(Purpose::Login, rp_id.clone(), origin)?;
    Ok(Json(json!({
        "challenge": challenge,
        "rpId": rp_id,
        "userVerification": "required",
        "timeout": CEREMONY_TIMEOUT_MS,
    })))
}

#[derive(Debug, Deserialize)]
struct AssertionRequest {
    id: String,
    client_data: String,
    authenticator_data: String,
    signature: String,
    #[serde(default)]
    user_handle: Option<String>,
}

async fn passkey_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<AssertionRequest>,
) -> Result<Response, ApiError> {
    let refused = |reason: &str| {
        tracing::warn!("Connexion par passkey refusée : {reason}.");
        ApiError::new(StatusCode::UNAUTHORIZED, "passkey_invalid", "Passkey non reconnue.")
    };
    let decode = |s: &str| B64.decode(s).map_err(|_| refused("encodage invalide"));
    let id = decode(&req.id)?;
    let client_data = decode(&req.client_data)?;
    let auth_data = decode(&req.authenticator_data)?;
    let sig = decode(&req.signature)?;
    let handle = match req.user_handle.as_deref().filter(|h| !h.is_empty()) {
        Some(h) => Some(decode(h)?),
        None => None,
    };
    let challenge = passkey::challenge_of(&client_data).ok_or_else(|| refused("clientDataJSON illisible"))?;
    let ceremony = state
        .ceremonies
        .finish(&challenge)
        .ok_or_else(|| refused("défi inconnu ou expiré"))?;
    if !matches!(ceremony.purpose, Purpose::Login) || !same_origin(&headers, &ceremony) {
        return Err(refused("cérémonie inattendue"));
    }
    let session = auth::new_session_token().map_err(ApiError::internal)?;
    let session_hash = session.hash;
    let result = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let row = tx
                .query_row(
                    "SELECT p.id, p.user_id, p.public_key, p.rp_id, p.sign_count, u.passkey_handle, u.username
                     FROM passkeys p JOIN users u ON u.id = p.user_id
                     WHERE p.credential_id = ?1 AND u.disabled = 0",
                    [&id],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Vec<u8>>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, u32>(4)?,
                            r.get::<_, Option<Vec<u8>>>(5)?,
                            r.get::<_, String>(6)?,
                        ))
                    },
                )
                .optional()?;
            let Some((passkey_id, user_id, public_key, rp_id, count, user_handle, username)) = row else {
                return Ok(Err("passkey inconnue"));
            };
            if rp_id != ceremony.rp_id {
                return Ok(Err("domaine différent de celui de l'enregistrement"));
            }
            if handle.is_some() && handle != user_handle {
                return Ok(Err("compte différent"));
            }
            let expected = Expected {
                challenge: &challenge,
                origin: &ceremony.origin,
                rp_id: &rp_id,
            };
            let count = match passkey::verify_assertion(&client_data, &auth_data, &sig, &expected, &public_key, count) {
                Ok(count) => count,
                Err(reason) => return Ok(Err(reason)),
            };
            let now = now_ms();
            tx.execute(
                "UPDATE passkeys SET sign_count = ?1, last_used_ms = ?2 WHERE id = ?3",
                params![count, now, passkey_id],
            )?;
            tx.execute(
                "UPDATE users SET last_login_ms = ?1 WHERE id = ?2",
                params![now, user_id],
            )?;
            api::insert_session(&tx, &session_hash, user_id, now)?;
            let user = api::user_for_session(&tx, &session_hash)?;
            let site = Site::load(&tx)?;
            tx.commit()?;
            Ok(user.map(|u| (u, site, username)).ok_or("compte introuvable"))
        })
        .await?;
    let (user, site, username) = result.map_err(refused)?;
    state.limiter.succeeded(&username);
    Ok(api::signed_in(&state, &headers, &session.cookie_value, user, site))
}

#[derive(Debug, Serialize)]
pub(crate) struct SecurityView {
    /// Le compte est associé à une identité du fournisseur OpenID activé.
    sso_linked: bool,
    totp: bool,
    recovery_codes: i64,
    passkeys: Vec<PasskeyRow>,
}

#[derive(Debug, Serialize)]
struct PasskeyRow {
    id: i64,
    name: String,
    created_ms: i64,
    last_used_ms: Option<i64>,
}

pub(crate) fn load_security(conn: &Connection, user_id: i64) -> Result<SecurityView, DbError> {
    let passkeys = conn
        .prepare("SELECT id, name, created_ms, last_used_ms FROM passkeys WHERE user_id = ?1 ORDER BY created_ms, id")?
        .query_map([user_id], |r| {
            Ok(PasskeyRow {
                id: r.get(0)?,
                name: r.get(1)?,
                created_ms: r.get(2)?,
                last_used_ms: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(SecurityView {
        sso_linked: oidc::is_linked(conn, user_id)?,
        totp: has_second_factor(conn, user_id)?,
        recovery_codes: conn.query_row(
            "SELECT COUNT(*) FROM recovery_codes WHERE user_id = ?1",
            [user_id],
            |r| r.get(0),
        )?,
        passkeys,
    })
}

async fn security(CurrentUser(me): CurrentUser, State(state): State<AppState>) -> Result<Json<SecurityView>, ApiError> {
    Ok(Json(state.db.call(move |conn| load_security(conn, me.id)).await?))
}

#[derive(Debug, Deserialize)]
struct PasswordConfirm {
    password: String,
}

async fn passkey_options(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<Value>, ApiError> {
    let (origin, rp_id) = page_origin(&headers)?;
    confirm_password(&state, &me, req.password).await?;
    let fresh = random::<16>().map_err(ApiError::internal)?;
    let (id, rp) = (me.id, rp_id.clone());
    let (handle, existing) = state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE users SET passkey_handle = ?1 WHERE id = ?2 AND passkey_handle IS NULL",
                params![fresh.as_slice(), id],
            )?;
            let handle: Vec<u8> =
                conn.query_row("SELECT passkey_handle FROM users WHERE id = ?1", [id], |r| r.get(0))?;
            let existing: Vec<Vec<u8>> = conn
                .prepare("SELECT credential_id FROM passkeys WHERE user_id = ?1 AND rp_id = ?2")?
                .query_map(params![id, rp], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            Ok((handle, existing))
        })
        .await?;
    let challenge = state
        .ceremonies
        .start(Purpose::Register(me.id), rp_id.clone(), origin)?;
    Ok(Json(json!({
        "challenge": challenge,
        "rp": { "id": rp_id, "name": "Horizon" },
        "user": { "id": B64.encode(handle), "name": me.username, "displayName": me.display_name },
        "pubKeyCredParams": passkey::ALGORITHMS.iter().map(|alg| json!({ "type": "public-key", "alg": alg })).collect::<Vec<_>>(),
        "authenticatorSelection": { "residentKey": "required", "requireResidentKey": true, "userVerification": "required" },
        "attestation": "none",
        "excludeCredentials": existing.iter().map(|id| json!({ "type": "public-key", "id": B64.encode(id) })).collect::<Vec<_>>(),
        "timeout": CEREMONY_TIMEOUT_MS,
    })))
}

#[derive(Debug, Deserialize)]
struct NewPasskeyRequest {
    name: String,
    id: String,
    client_data: String,
    attestation: String,
}

async fn add_passkey(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<NewPasskeyRequest>,
) -> Result<Json<SecurityView>, ApiError> {
    let name = req.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > PASSKEY_NAME_MAX || name.chars().any(char::is_control) {
        return Err(ApiError::invalid(
            "passkey_name_invalid",
            format!("Donnez à la passkey un nom de {PASSKEY_NAME_MAX} caractères au plus."),
        ));
    }
    let refused = |reason: &str| {
        tracing::warn!("Passkey refusée pour « {} » : {reason}.", me.username);
        ApiError::invalid("passkey_invalid", "Passkey refusée : recommencez.")
    };
    let decode = |s: &str| B64.decode(s).map_err(|_| refused("encodage invalide"));
    let (id, client_data, attestation) = (decode(&req.id)?, decode(&req.client_data)?, decode(&req.attestation)?);
    let challenge = passkey::challenge_of(&client_data).ok_or_else(|| refused("clientDataJSON illisible"))?;
    let ceremony = state
        .ceremonies
        .finish(&challenge)
        .ok_or_else(|| refused("défi inconnu ou expiré"))?;
    if !matches!(ceremony.purpose, Purpose::Register(user) if user == me.id) || !same_origin(&headers, &ceremony) {
        return Err(refused("cérémonie inattendue"));
    }
    let expected = Expected {
        challenge: &challenge,
        origin: &ceremony.origin,
        rp_id: &ceremony.rp_id,
    };
    let credential = passkey::verify_registration(&client_data, &attestation, &expected).map_err(refused)?;
    if credential.id != id {
        return Err(refused("identifiant différent"));
    }
    let user_id = me.id;
    let view = state
        .db
        .call(move |conn| {
            let known: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM passkeys WHERE credential_id = ?1)",
                [&credential.id],
                |r| r.get(0),
            )?;
            if known {
                return Ok(None);
            }
            conn.execute(
                "INSERT INTO passkeys (user_id, credential_id, public_key, rp_id, sign_count, name, created_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    user_id,
                    credential.id,
                    credential.public_key,
                    ceremony.rp_id,
                    credential.sign_count,
                    name,
                    now_ms()
                ],
            )?;
            Ok(Some(load_security(conn, user_id)?))
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "passkey_exists",
                "Cette passkey est déjà enregistrée.",
            )
        })?;
    tracing::info!("Passkey ajoutée pour « {} ».", me.username);
    Ok(Json(view))
}

async fn remove_passkey(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    Path(passkey_id): Path<i64>,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<SecurityView>, ApiError> {
    confirm_password(&state, &me, req.password).await?;
    let user_id = me.id;
    let view = state
        .db
        .call(move |conn| {
            let removed = conn.execute(
                "DELETE FROM passkeys WHERE id = ?1 AND user_id = ?2",
                params![passkey_id, user_id],
            )?;
            (removed == 1).then(|| load_security(conn, user_id)).transpose()
        })
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Passkey introuvable."))?;
    Ok(Json(view))
}

#[derive(Debug, Serialize)]
struct TotpSetup {
    secret: String,
    uri: String,
    qr_svg: String,
}

async fn totp_setup(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<TotpSetup>, ApiError> {
    confirm_password(&state, &me, req.password).await?;
    let id = me.id;
    if state.db.call(move |conn| Ok(has_second_factor(conn, id)?)).await? {
        return Err(totp_already_enabled());
    }
    let secret = totp::new_secret().map_err(ApiError::internal)?;
    let uri = totp::otpauth_uri(&secret, &me.username);
    let qr_svg = totp::qr_svg(&uri).map_err(ApiError::internal)?;
    state
        .ceremonies
        .lock()
        .totp_setup
        .insert(me.id, (secret, Instant::now() + TOTP_SETUP_TTL));
    Ok(Json(TotpSetup {
        secret: totp::base32(&secret),
        uri,
        qr_svg,
    }))
}

fn totp_already_enabled() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "totp_already_enabled",
        "La double authentification est déjà active.",
    )
}

#[derive(Debug, Serialize)]
struct RecoveryCodesView {
    recovery_codes: Vec<String>,
    security: SecurityView,
}

fn store_recovery_codes(conn: &Connection, user_id: i64, codes: &[String]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM recovery_codes WHERE user_id = ?1", [user_id])?;
    for code in codes {
        let hash = totp::recovery_hash(code).expect("code généré au bon format");
        conn.execute(
            "INSERT INTO recovery_codes (user_id, code_hash) VALUES (?1, ?2)",
            params![user_id, hash.as_slice()],
        )?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct EnableTotpRequest {
    code: String,
}

async fn totp_enable(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<EnableTotpRequest>,
) -> Result<Json<RecoveryCodesView>, ApiError> {
    let secret = state
        .ceremonies
        .lock()
        .totp_setup
        .get(&me.id)
        .filter(|(_, expires)| *expires > Instant::now())
        .map(|(secret, _)| *secret)
        .ok_or_else(|| ApiError::invalid("totp_setup_expired", "Délai dépassé : recommencez l'activation."))?;
    let step = totp::verify(&secret, &req.code, now_ms(), None)
        .ok_or_else(|| ApiError::invalid("invalid_code", "Code incorrect."))?;
    let sealed = state
        .secrets
        .seal(&totp_context(me.id), &secret)
        .map_err(ApiError::internal)?;
    let codes = totp::new_recovery_codes().map_err(ApiError::internal)?;
    let (user_id, stored) = (me.id, codes.clone());
    let security = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let changed = tx.execute(
                "UPDATE users SET totp_secret = ?1, totp_last_step = ?2 WHERE id = ?3 AND totp_secret IS NULL",
                params![sealed, step, user_id],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            store_recovery_codes(&tx, user_id, &stored)?;
            let view = load_security(&tx, user_id)?;
            tx.commit()?;
            Ok(Some(view))
        })
        .await?
        .ok_or_else(totp_already_enabled)?;
    state.ceremonies.lock().totp_setup.remove(&me.id);
    tracing::info!("Double authentification activée pour « {} ».", me.username);
    Ok(Json(RecoveryCodesView {
        recovery_codes: codes,
        security,
    }))
}

async fn totp_disable(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<SecurityView>, ApiError> {
    confirm_password(&state, &me, req.password).await?;
    let user_id = me.id;
    let view = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            clear_second_factor(&tx, user_id)?;
            let view = load_security(&tx, user_id)?;
            tx.commit()?;
            Ok(view)
        })
        .await?;
    tracing::info!("Double authentification désactivée pour « {} ».", me.username);
    Ok(Json(view))
}

pub fn clear_second_factor(conn: &Connection, user_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET totp_secret = NULL, totp_last_step = NULL WHERE id = ?1",
        [user_id],
    )?;
    conn.execute("DELETE FROM recovery_codes WHERE user_id = ?1", [user_id])?;
    Ok(())
}

async fn renew_recovery_codes(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<PasswordConfirm>,
) -> Result<Json<RecoveryCodesView>, ApiError> {
    confirm_password(&state, &me, req.password).await?;
    let codes = totp::new_recovery_codes().map_err(ApiError::internal)?;
    let (user_id, stored) = (me.id, codes.clone());
    let security = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if !has_second_factor(&tx, user_id)? {
                return Ok(None);
            }
            store_recovery_codes(&tx, user_id, &stored)?;
            let view = load_security(&tx, user_id)?;
            tx.commit()?;
            Ok(Some(view))
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "totp_disabled",
                "Activez d'abord la double authentification.",
            )
        })?;
    Ok(Json(RecoveryCodesView {
        recovery_codes: codes,
        security,
    }))
}
