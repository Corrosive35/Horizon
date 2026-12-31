use std::collections::HashSet;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::api::{self, AdminUser, ApiError, CurrentUser, JsonBody, Prefs, SessionView, Site, UserView, VERSION};
use crate::app::AppState;
use crate::auth::{self, SessionToken};
use crate::db::{Db, DbError, now_ms};
use crate::security;

const LINK_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const GROUP_NAME_MAX: usize = 40;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list_users).post(create_user))
        .route("/users/{id}", patch(update_user).delete(delete_user))
        .route("/users/{id}/link", post(new_link))
        .route("/users/{id}/security", delete(reset_security))
        .route("/groups", post(create_group))
        .route("/groups/{id}", patch(rename_group).delete(delete_group))
        .route("/guest-access", put(set_guest_access))
        .route("/invites/{token}", get(invite_info).post(accept_invite))
        .route("/me", patch(update_me))
        .route("/me/password", post(change_password))
}

pub fn guest_access(conn: &Connection) -> rusqlite::Result<bool> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = 'guest_access'", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(value.as_deref() == Some("1"))
}

/// Groupe personnel du compte, créé s'il manque. Son nom part de l'identifiant ; un groupe du même nom le décale.
pub(crate) fn personal_group(conn: &Connection, user_id: i64) -> rusqlite::Result<i64> {
    let existing = conn
        .query_row("SELECT id FROM user_groups WHERE owner_id = ?1", [user_id], |r| {
            r.get(0)
        })
        .optional()?;
    let id = match existing {
        Some(id) => id,
        None => {
            let username: String =
                conn.query_row("SELECT username FROM users WHERE id = ?1", [user_id], |r| r.get(0))?;
            let base: String = username.chars().take(GROUP_NAME_MAX - 4).collect();
            let mut name = base.clone();
            let taken = |name: &str| {
                conn.query_row("SELECT 1 FROM user_groups WHERE name = ?1", [name], |_| Ok(()))
                    .optional()
                    .map(|found| found.is_some())
            };
            for n in 2.. {
                if !taken(&name)? {
                    break;
                }
                name = format!("{base} {n}");
            }
            conn.execute(
                "INSERT INTO user_groups (name, owner_id) VALUES (?1, ?2)",
                params![name, user_id],
            )?;
            conn.last_insert_rowid()
        }
    };
    conn.execute(
        "INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?1, ?2)",
        params![id, user_id],
    )?;
    Ok(id)
}

pub fn group_ids(conn: &Connection, user_id: i64) -> rusqlite::Result<HashSet<i64>> {
    conn.prepare("SELECT group_id FROM group_members WHERE user_id = ?1")?
        .query_map([user_id], |r| r.get(0))?
        .collect()
}

#[derive(Debug, Serialize)]
struct UsersView {
    users: Vec<UserRow>,
    groups: Vec<GroupRow>,
    guest_access: bool,
    /// Lien qui vient d'être créé : le jeton n'est stocké que haché, c'est la seule fois où il est visible.
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<LinkView>,
}

#[derive(Debug, Serialize)]
struct UserRow {
    id: i64,
    username: String,
    display_name: String,
    is_admin: bool,
    disabled: bool,
    has_password: bool,
    two_factor: bool,
    passkeys: i64,
    /// Compte associé à une identité du fournisseur OpenID.
    sso: bool,
    last_login_ms: Option<i64>,
    link_expires_ms: Option<i64>,
    groups: Vec<i64>,
}

#[derive(Debug, Serialize)]
struct GroupRow {
    id: i64,
    name: String,
    members: i64,
    /// Groupe personnel de ce compte.
    owner_id: Option<i64>,
    admins: bool,
}

#[derive(Debug, Serialize)]
struct LinkView {
    user_id: i64,
    kind: &'static str,
    token: String,
    expires_ms: i64,
}

fn load_users(conn: &Connection) -> Result<UsersView, DbError> {
    let mut users: Vec<UserRow> = conn
        .prepare(
            "SELECT u.id, u.username, u.display_name, u.is_admin, u.disabled, u.password_hash IS NOT NULL,
                    u.last_login_ms,
                    (SELECT MAX(expires_ms) FROM password_links l WHERE l.user_id = u.id AND l.expires_ms > ?1),
                    u.totp_secret IS NOT NULL,
                    (SELECT COUNT(*) FROM passkeys p WHERE p.user_id = u.id),
                    EXISTS (SELECT 1 FROM oidc_identities o WHERE o.user_id = u.id)
             FROM users u ORDER BY u.username COLLATE NOCASE",
        )?
        .query_map([now_ms()], |r| {
            Ok(UserRow {
                id: r.get(0)?,
                username: r.get(1)?,
                display_name: r.get(2)?,
                is_admin: r.get(3)?,
                disabled: r.get(4)?,
                has_password: r.get(5)?,
                two_factor: r.get(8)?,
                passkeys: r.get(9)?,
                sso: r.get(10)?,
                last_login_ms: r.get(6)?,
                link_expires_ms: r.get(7)?,
                groups: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let members: Vec<(i64, i64)> = conn
        .prepare("SELECT user_id, group_id FROM group_members ORDER BY group_id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (user_id, group_id) in members {
        if let Some(u) = users.iter_mut().find(|u| u.id == user_id) {
            u.groups.push(group_id);
        }
    }
    let groups = conn
        .prepare(
            "SELECT g.id, g.name, (SELECT COUNT(*) FROM group_members m WHERE m.group_id = g.id), g.owner_id, g.admins
             FROM user_groups g ORDER BY g.admins DESC, g.owner_id IS NOT NULL, g.name COLLATE NOCASE",
        )?
        .query_map([], |r| {
            Ok(GroupRow {
                id: r.get(0)?,
                name: r.get(1)?,
                members: r.get(2)?,
                owner_id: r.get(3)?,
                admins: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(UsersView {
        users,
        groups,
        guest_access: guest_access(conn)?,
        link: None,
    })
}

/// Modification réservée aux administrateurs : renvoie la liste complète, plus le lien éventuellement créé.
async fn admin_change<F>(state: &AppState, f: F) -> Result<Json<UsersView>, ApiError>
where
    F: FnOnce(&Transaction) -> Result<Result<Option<LinkView>, ApiError>, DbError> + Send + 'static,
{
    let view = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let link = match f(&tx)? {
                Ok(link) => link,
                Err(e) => return Ok(Err(e)),
            };
            let mut view = load_users(&tx)?;
            view.link = link;
            tx.commit()?;
            Ok(Ok(view))
        })
        .await??;
    Ok(Json(view))
}

async fn list_users(_: AdminUser, State(state): State<AppState>) -> Result<Json<UsersView>, ApiError> {
    Ok(Json(state.db.call(|conn| load_users(conn)).await?))
}

#[derive(Debug, Deserialize)]
struct CreateUserRequest {
    username: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    is_admin: bool,
    #[serde(default)]
    groups: Vec<i64>,
}

async fn create_user(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<CreateUserRequest>,
) -> Result<Json<UsersView>, ApiError> {
    let username = api::validate_username(&req.username)?;
    let display_name = api::validate_display_name(req.display_name.as_deref(), &username)?;
    let token = auth::new_session_token().map_err(ApiError::internal)?;
    admin_change(&state, move |tx| {
        let taken = tx
            .query_row("SELECT 1 FROM users WHERE username = ?1", [&username], |_| Ok(()))
            .optional()?
            .is_some();
        if taken {
            return Ok(Err(conflict("username_taken", "Cet identifiant est déjà utilisé.")));
        }
        tx.execute(
            "INSERT INTO users (username, display_name, password_hash, is_admin, created_ms)
             VALUES (?1, ?2, NULL, ?3, ?4)",
            params![username, display_name, req.is_admin, now_ms()],
        )?;
        let id = tx.last_insert_rowid();
        personal_group(tx, id)?;
        if let Err(e) = set_groups(tx, id, &req.groups)? {
            return Ok(Err(e));
        }
        Ok(Ok(Some(create_link(tx, id, "invite", token)?)))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct UpdateUserRequest {
    display_name: String,
    is_admin: bool,
    disabled: bool,
    groups: Vec<i64>,
}

async fn update_user(
    AdminUser(me): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<UpdateUserRequest>,
) -> Result<Json<UsersView>, ApiError> {
    admin_change(&state, move |tx| {
        let Some(target) = target(tx, id)? else {
            return Ok(Err(user_not_found()));
        };
        let display_name = match api::validate_display_name(Some(&req.display_name), &target.username) {
            Ok(name) => name,
            Err(e) => return Ok(Err(e)),
        };
        if id == me.id && req.disabled {
            return Ok(Err(conflict(
                "self_disable",
                "Vous ne pouvez pas désactiver votre propre compte.",
            )));
        }
        if target.active_admin && (!req.is_admin || req.disabled) && other_active_admins(tx, id)? == 0 {
            return Ok(Err(last_admin()));
        }
        tx.execute(
            "UPDATE users SET display_name = ?1, is_admin = ?2, disabled = ?3 WHERE id = ?4",
            params![display_name, req.is_admin, req.disabled, id],
        )?;
        if req.disabled {
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            tx.execute("DELETE FROM password_links WHERE user_id = ?1", [id])?;
        }
        // Un administrateur gère les sections partagées : les siennes le deviennent, toujours visibles de son groupe.
        if req.is_admin {
            tx.execute("UPDATE sections SET owner_id = NULL WHERE owner_id = ?1", [id])?;
        }
        if let Err(e) = set_groups(tx, id, &req.groups)? {
            return Ok(Err(e));
        }
        Ok(Ok(None))
    })
    .await
}

async fn delete_user(
    AdminUser(me): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<UsersView>, ApiError> {
    admin_change(&state, move |tx| {
        if id == me.id {
            return Ok(Err(conflict(
                "self_delete",
                "Vous ne pouvez pas supprimer votre propre compte.",
            )));
        }
        let Some(target) = target(tx, id)? else {
            return Ok(Err(user_not_found()));
        };
        if target.active_admin && other_active_admins(tx, id)? == 0 {
            return Ok(Err(last_admin()));
        }
        tx.execute("DELETE FROM users WHERE id = ?1", [id])?;
        Ok(Ok(None))
    })
    .await
}

/// Compte dont le téléphone ou la clé de sécurité est perdu : retire double authentification, codes de secours et
/// passkeys. Le mot de passe reste le même.
async fn reset_security(
    AdminUser(admin): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<UsersView>, ApiError> {
    let view = admin_change(&state, move |tx| {
        if target(tx, id)?.is_none() {
            return Ok(Err(user_not_found()));
        }
        security::clear_second_factor(tx, id)?;
        tx.execute("DELETE FROM passkeys WHERE user_id = ?1", [id])?;
        Ok(Ok(None))
    })
    .await?;
    tracing::info!("Sécurité du compte {id} réinitialisée par « {} ».", admin.username);
    Ok(view)
}

async fn new_link(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<UsersView>, ApiError> {
    let token = auth::new_session_token().map_err(ApiError::internal)?;
    admin_change(&state, move |tx| {
        let Some(target) = target(tx, id)? else {
            return Ok(Err(user_not_found()));
        };
        if target.disabled {
            return Ok(Err(conflict("user_disabled", "Réactivez d'abord ce compte.")));
        }
        let kind = if target.has_password { "reset" } else { "invite" };
        Ok(Ok(Some(create_link(tx, id, kind, token)?)))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct GroupRequest {
    name: String,
}

async fn create_group(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<GroupRequest>,
) -> Result<Json<UsersView>, ApiError> {
    let name = group_name(&req.name)?;
    admin_change(&state, move |tx| {
        if group_taken(tx, &name, None)? {
            return Ok(Err(conflict("group_exists", "Ce groupe existe déjà.")));
        }
        tx.execute("INSERT INTO user_groups (name) VALUES (?1)", [name])?;
        Ok(Ok(None))
    })
    .await
}

async fn rename_group(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<GroupRequest>,
) -> Result<Json<UsersView>, ApiError> {
    let name = group_name(&req.name)?;
    admin_change(&state, move |tx| {
        if admin_group(tx, id)? {
            return Ok(Err(admin_group_fixed()));
        }
        if group_taken(tx, &name, Some(id))? {
            return Ok(Err(conflict("group_exists", "Ce groupe existe déjà.")));
        }
        if tx.execute("UPDATE user_groups SET name = ?1 WHERE id = ?2", params![name, id])? == 0 {
            return Ok(Err(group_not_found()));
        }
        Ok(Ok(None))
    })
    .await
}

async fn delete_group(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<UsersView>, ApiError> {
    admin_change(&state, move |tx| {
        let personal = tx
            .query_row(
                "SELECT 1 FROM user_groups WHERE id = ?1 AND owner_id IS NOT NULL",
                [id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if personal {
            return Ok(Err(conflict(
                "group_personal",
                "Un groupe personnel disparaît avec son compte, pas avant.",
            )));
        }
        if admin_group(tx, id)? {
            return Ok(Err(admin_group_fixed()));
        }
        if tx.execute("DELETE FROM user_groups WHERE id = ?1", [id])? == 0 {
            return Ok(Err(group_not_found()));
        }
        Ok(Ok(None))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct GuestRequest {
    enabled: bool,
}

async fn set_guest_access(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<GuestRequest>,
) -> Result<Json<UsersView>, ApiError> {
    admin_change(&state, move |tx| {
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('guest_access', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [if req.enabled { "1" } else { "0" }],
        )?;
        Ok(Ok(None))
    })
    .await
}

#[derive(Debug, Serialize)]
struct InviteInfo {
    kind: String,
    username: String,
    display_name: String,
}

async fn invite_info(State(state): State<AppState>, Path(token): Path<String>) -> Result<Json<InviteInfo>, ApiError> {
    let hash = auth::hash_token(&token).ok_or_else(invalid_link)?;
    state
        .db
        .call(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT l.kind, u.username, u.display_name FROM password_links l JOIN users u ON u.id = l.user_id
                     WHERE l.token_hash = ?1 AND l.expires_ms > ?2 AND u.disabled = 0",
                    params![hash.as_slice(), now_ms()],
                    |r| {
                        Ok(InviteInfo {
                            kind: r.get(0)?,
                            username: r.get(1)?,
                            display_name: r.get(2)?,
                        })
                    },
                )
                .optional()?)
        })
        .await?
        .map(Json)
        .ok_or_else(invalid_link)
}

#[derive(Debug, Deserialize)]
struct PasswordRequest {
    password: String,
}

/// Le lien est à usage unique : le mot de passe est enregistré, les anciennes sessions coupées, l'utilisateur
/// connecté sur cet appareil.
async fn accept_invite(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<PasswordRequest>,
) -> Result<Response, ApiError> {
    let link_hash = auth::hash_token(&token).ok_or_else(invalid_link)?;
    api::validate_password(&req.password)?;
    let password = req.password;
    let password_hash = tokio::task::spawn_blocking(move || auth::hash_password(&password))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)?;
    let session = auth::new_session_token().map_err(ApiError::internal)?;
    let session_hash = session.hash;

    let (user, site, two_factor) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let user = tx
                .query_row(
                    "SELECT u.id, u.username, u.display_name, u.is_admin, u.prefs
                     FROM password_links l JOIN users u ON u.id = l.user_id
                     WHERE l.token_hash = ?1 AND l.expires_ms > ?2 AND u.disabled = 0",
                    params![link_hash.as_slice(), now_ms()],
                    |r| {
                        Ok(UserView {
                            id: r.get(0)?,
                            username: r.get(1)?,
                            display_name: r.get(2)?,
                            is_admin: r.get(3)?,
                            has_password: true,
                            prefs: Prefs::parse(&r.get::<_, String>(4)?),
                        })
                    },
                )
                .optional()?;
            let Some(user) = user else { return Ok(None) };
            let now = now_ms();
            tx.execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                params![password_hash, user.id],
            )?;
            tx.execute("DELETE FROM password_links WHERE user_id = ?1", [user.id])?;
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [user.id])?;
            let two_factor = security::has_second_factor(&tx, user.id)?;
            if !two_factor {
                tx.execute(
                    "UPDATE users SET last_login_ms = ?1 WHERE id = ?2",
                    params![now, user.id],
                )?;
                api::insert_session(&tx, &session_hash, user.id, now)?;
            }
            let site = Site::load(&tx)?;
            tx.commit()?;
            Ok(Some((user, site, two_factor)))
        })
        .await?
        .ok_or_else(invalid_link)?;
    tracing::info!("Mot de passe défini pour « {} ».", user.username);
    // Un lien de réinitialisation intercepté ne doit pas contourner la double authentification.
    if two_factor {
        return security::second_factor(&state, user.id, &user.username);
    }
    state.limiter.succeeded(&user.username);
    Ok(api::signed_in(&state, &headers, &session.cookie_value, user, site))
}

#[derive(Debug, Deserialize)]
struct MeRequest {
    display_name: String,
    prefs: Prefs,
}

async fn update_me(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    JsonBody(mut req): JsonBody<MeRequest>,
) -> Result<Json<SessionView>, ApiError> {
    let display_name = api::validate_display_name(Some(&req.display_name), &me.username)?;
    if !req.prefs.is_valid() {
        return Err(ApiError::invalid("prefs_invalid", "Préférences invalides."));
    }
    if let Some(place) = &mut req.prefs.weather {
        place.name = place.name.trim().to_owned();
    }
    let prefs_json = serde_json::to_string(&req.prefs).map_err(ApiError::internal)?;
    let site = state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE users SET display_name = ?1, prefs = ?2 WHERE id = ?3",
                params![display_name, prefs_json, me.id],
            )?;
            Site::load(conn)
        })
        .await?;
    Ok(Json(SessionView {
        version: VERSION,
        needs_setup: false,
        site,
        user: Some(UserView {
            display_name: api::validate_display_name(Some(&req.display_name), &me.username)?,
            prefs: req.prefs,
            ..me
        }),
    }))
}

#[derive(Debug, Deserialize)]
struct ChangePasswordRequest {
    current: String,
    new: String,
}

/// Les autres appareils sont déconnectés ; la session en cours est conservée.
async fn change_password(
    CurrentUser(me): CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(req): JsonBody<ChangePasswordRequest>,
) -> Result<Response, ApiError> {
    api::validate_password(&req.new)?;
    let id = me.id;
    let stored: Option<String> = state
        .db
        .call(move |conn| Ok(conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| r.get(0))?))
        .await?;
    let current = req.current;
    let new = req.new;
    let new_hash = tokio::task::spawn_blocking(move || {
        auth::verify_password(stored.as_deref(), &current).then(|| auth::hash_password(&new))
    })
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "wrong_password",
            "Mot de passe actuel incorrect.",
        )
    })?
    .map_err(ApiError::internal)?;
    let keep = auth::session_cookie_from(&headers)
        .and_then(auth::hash_token)
        .unwrap_or_default();
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                params![new_hash, id],
            )?;
            tx.execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND token_hash != ?2",
                params![id, keep.as_slice()],
            )?;
            tx.execute("DELETE FROM password_links WHERE user_id = ?1", [id])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

struct Target {
    username: String,
    disabled: bool,
    has_password: bool,
    active_admin: bool,
}

fn target(tx: &Transaction, id: i64) -> rusqlite::Result<Option<Target>> {
    tx.query_row(
        "SELECT username, is_admin, disabled, password_hash IS NOT NULL FROM users WHERE id = ?1",
        [id],
        |r| {
            let (is_admin, disabled, has_password): (bool, bool, bool) = (r.get(1)?, r.get(2)?, r.get(3)?);
            Ok(Target {
                username: r.get(0)?,
                disabled,
                has_password,
                active_admin: is_admin && !disabled && has_password,
            })
        },
    )
    .optional()
}

/// Un administrateur invité qui n'a pas encore choisi son mot de passe ne compte pas : il ne peut pas se connecter.
pub(crate) fn other_active_admins(tx: &Transaction, id: i64) -> rusqlite::Result<i64> {
    tx.query_row(
        "SELECT COUNT(*) FROM users WHERE is_admin = 1 AND disabled = 0 AND password_hash IS NOT NULL AND id != ?1",
        [id],
        |r| r.get(0),
    )
}

pub struct Recovery {
    pub username: String,
    pub token: String,
    pub expires_ms: i64,
}

/// Recours quand plus aucun administrateur ne peut se connecter (`horizon reset-admin` dans le conteneur) : le
/// compte est réactivé, son second facteur et ses passkeys retirés, et un lien de réinitialisation créé.
pub async fn recover_admin(db: &Db, username: Option<String>) -> Result<Recovery, String> {
    let token = auth::new_session_token()?;
    let outcome = db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let admins: Vec<(i64, String, bool)> = tx
                .prepare("SELECT id, username, password_hash IS NOT NULL FROM users WHERE is_admin = 1 ORDER BY id")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?;
            let names = admins.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
            let chosen = match username.as_deref().map(str::trim) {
                _ if admins.is_empty() => {
                    return Ok(Err(
                        "Aucun administrateur : ouvrez Horizon dans le navigateur pour le créer.".to_owned(),
                    ));
                }
                Some(wanted) => admins.iter().find(|(_, name, _)| name.eq_ignore_ascii_case(wanted)),
                None if admins.len() == 1 => admins.first(),
                None => {
                    return Ok(Err(format!(
                        "Plusieurs administrateurs ({names}) : indiquez lequel, par exemple « horizon reset-admin {} ».",
                        admins[0].1
                    )));
                }
            };
            let Some((id, name, has_password)) = chosen.cloned() else {
                let wanted = username.as_deref().unwrap_or_default().trim();
                return Ok(Err(format!(
                    "« {wanted} » n'est pas un compte administrateur. Administrateurs : {names}."
                )));
            };
            tx.execute("UPDATE users SET disabled = 0 WHERE id = ?1", [id])?;
            security::clear_second_factor(&tx, id)?;
            tx.execute("DELETE FROM passkeys WHERE user_id = ?1", [id])?;
            let kind = if has_password { "reset" } else { "invite" };
            let link = create_link(&tx, id, kind, token)?;
            tx.commit()?;
            Ok(Ok(Recovery {
                username: name,
                token: link.token,
                expires_ms: link.expires_ms,
            }))
        })
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(r) = &outcome {
        tracing::info!("Compte « {} » débloqué en ligne de commande.", r.username);
    }
    outcome
}

fn create_link(tx: &Transaction, user_id: i64, kind: &'static str, token: SessionToken) -> rusqlite::Result<LinkView> {
    let expires_ms = now_ms() + LINK_TTL_MS;
    tx.execute("DELETE FROM password_links WHERE user_id = ?1", [user_id])?;
    tx.execute(
        "INSERT INTO password_links (token_hash, user_id, kind, expires_ms) VALUES (?1, ?2, ?3, ?4)",
        params![token.hash.as_slice(), user_id, kind, expires_ms],
    )?;
    Ok(LinkView {
        user_id,
        kind,
        token: token.cookie_value,
        expires_ms,
    })
}

fn set_groups(tx: &Transaction, user_id: i64, groups: &[i64]) -> Result<Result<(), ApiError>, DbError> {
    for group in groups {
        let exists = tx
            .query_row("SELECT 1 FROM user_groups WHERE id = ?1", [group], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Ok(Err(group_not_found()));
        }
    }
    // Un groupe donné par le fournisseur OpenID le reste : il partira avec lui.
    let provided: HashSet<i64> = tx
        .prepare("SELECT group_id FROM group_members WHERE user_id = ?1 AND oidc = 1")?
        .query_map([user_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    tx.execute("DELETE FROM group_members WHERE user_id = ?1", [user_id])?;
    for group in groups.iter().collect::<HashSet<_>>() {
        tx.execute(
            "INSERT INTO group_members (group_id, user_id, oidc) VALUES (?1, ?2, ?3)",
            params![group, user_id, provided.contains(group)],
        )?;
    }
    personal_group(tx, user_id)?;
    sync_admin_group(tx)?;
    Ok(Ok(()))
}

/// Le groupe des administrateurs suit `is_admin` : ce qu'on y coche à la main ne compte pas.
pub(crate) fn sync_admin_group(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM group_members WHERE group_id IN (SELECT id FROM user_groups WHERE admins = 1)
         AND user_id NOT IN (SELECT id FROM users WHERE is_admin = 1)",
        [],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO group_members (group_id, user_id)
         SELECT g.id, u.id FROM user_groups g, users u WHERE g.admins = 1 AND u.is_admin = 1",
        [],
    )?;
    Ok(())
}

fn admin_group(tx: &Transaction, id: i64) -> rusqlite::Result<bool> {
    Ok(tx
        .query_row("SELECT 1 FROM user_groups WHERE id = ?1 AND admins = 1", [id], |_| {
            Ok(())
        })
        .optional()?
        .is_some())
}

fn admin_group_fixed() -> ApiError {
    conflict(
        "group_admins",
        "Le groupe des administrateurs suit les comptes administrateurs : il ne se renomme ni ne se supprime.",
    )
}

fn group_taken(tx: &Transaction, name: &str, except: Option<i64>) -> rusqlite::Result<bool> {
    Ok(tx
        .query_row(
            "SELECT 1 FROM user_groups WHERE name = ?1 AND id != ?2",
            params![name, except.unwrap_or(-1)],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub(crate) fn group_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > GROUP_NAME_MAX || name.chars().any(char::is_control) {
        return Err(ApiError::invalid(
            "group_name_invalid",
            format!("Le nom du groupe doit faire entre 1 et {GROUP_NAME_MAX} caractères."),
        ));
    }
    Ok(name.to_owned())
}

fn conflict(code: &'static str, message: &'static str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

fn last_admin() -> ApiError {
    conflict("last_admin", "Il faut garder au moins un administrateur actif.")
}

fn user_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "Utilisateur introuvable.")
}

fn group_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "Groupe introuvable.")
}

pub(crate) fn invalid_link() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "link_invalid",
        "Ce lien n'est plus valable : demandez-en un nouveau à l'administrateur.",
    )
}
