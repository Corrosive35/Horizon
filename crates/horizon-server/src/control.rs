//! Panneau des apps et actions : réservés aux administrateurs. Chaque action est notée dans `action_log`. Les affiches
//! suivent la visibilité de leur tuile.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use reqwest::{Client, Url};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::{self, Item, Kind, LogLine, Toggle};
use crate::api::{AdminUser, ApiError, JsonBody, Viewer};
use crate::app::AppState;
use crate::catalog::App;
use crate::dashboard::{self, secret_context};
use crate::db::now_ms;
use crate::live::{self, Caller, Problem};
use crate::net::{self, Pin, Trust};
use crate::widgets::Request;

const LOG_KEEP: i64 = 200;
const LOG_SHOWN: i64 = 20;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tiles/{id}/lists/{list}", get(get_list))
        .route("/tiles/{id}/lists/{list}/{item}/logs", get(get_logs))
        .route("/tiles/{id}/poster/{key}", get(get_poster))
        .route("/tiles/{id}/suggestions", get(crate::discover::suggestions))
        .route("/tiles/{id}/actions", get(action_log))
        .route("/tiles/{id}/actions/{action}", post(run_action))
        .route("/tiles/{id}/favorites", put(set_favorites))
}

/// Connexion à l'app d'une tuile, ouverte pour une requête du panneau ou une action.
pub(crate) struct Link {
    pub(crate) app: App,
    pub(crate) root: Url,
    fields: HashMap<String, String>,
    key: String,
    client: Client,
    pin: Option<Arc<Pin>>,
    updated_ms: i64,
    actions: Vec<String>,
    favorites: Vec<String>,
}

impl Link {
    pub(crate) fn caller<'a>(&'a self, state: &'a AppState, tile: i64, action: bool) -> Caller<'a> {
        Caller {
            live: &state.live,
            client: self.client.clone(),
            api: self
                .app
                .api
                .as_ref()
                .expect("connexion ouverte seulement pour une app avec API"),
            root: &self.root,
            fields: &self.fields,
            tile,
            key: &self.key,
            pin: self.pin.as_ref(),
            action,
            rpc: tokio::sync::Mutex::default(),
        }
    }

    pub(crate) async fn finish(&self, state: &AppState, tile: i64) {
        if let Some(seen) = self.pin.as_ref().filter(|p| p.is_new()).and_then(|p| p.seen()) {
            live::save_pins(state, vec![(tile, self.updated_ms, seen)]).await;
        }
    }
}

fn not_connected() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "integration_missing",
        "Cette tuile n'est pas connectée à son application.",
    )
}

pub(crate) fn app_error(problem: &Problem) -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        problem.error,
        "L'application a refusé la demande ou n'a pas répondu.",
    )
}

pub(crate) async fn open(state: &AppState, tile: i64) -> Result<Link, ApiError> {
    type Row = (
        String,
        Option<String>,
        Option<String>,
        String,
        Vec<u8>,
        bool,
        Option<String>,
        i64,
        String,
        String,
    );
    let row: Option<Row> = state
        .db
        .call(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT t.url, t.app_id, t.probe_url, i.fields, i.secret, i.self_signed, i.tls_pin, i.updated_ms,
                            i.actions, i.favorites
                     FROM tiles t JOIN integrations i ON i.tile_id = t.id WHERE t.id = ?1",
                    [tile],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                        ))
                    },
                )
                .optional()?)
        })
        .await?;
    let (url, app_id, probe_url, clear, secret, self_signed, pin, updated_ms, actions, favorites) =
        row.ok_or_else(not_connected)?;
    let app = app_id
        .and_then(|id| state.catalog.get(&id).cloned())
        .filter(|a| a.api.is_some())
        .ok_or_else(not_connected)?;
    let root = live::app_root(&probe_url.unwrap_or(url), Some(&app.access.path)).ok_or_else(not_connected)?;
    let root = live::api_root(app.api.as_ref(), root);
    let mut fields: HashMap<String, String> = serde_json::from_str(&clear).unwrap_or_default();
    let secrets: HashMap<String, String> = state
        .secrets
        .open(&secret_context(tile), &secret)
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .ok_or_else(|| app_error(&Problem::new("secret_unreadable")))?;
    fields.extend(secrets);
    let pin = self_signed.then(|| Arc::new(Pin::new(pin.as_deref())));
    let client = match &pin {
        Some(pin) => net::app_client(Trust::Pinned(Arc::clone(pin)), live::API_TIMEOUT).ok(),
        None => state.live.api_client(),
    }
    .ok_or_else(|| app_error(&Problem::new("unreachable")))?;
    Ok(Link {
        key: live::integration_key(updated_ms, &root),
        app,
        root,
        fields,
        client,
        pin,
        updated_ms,
        actions: serde_json::from_str(&actions).unwrap_or_default(),
        favorites: serde_json::from_str(&favorites).unwrap_or_default(),
    })
}

#[derive(Debug, Serialize)]
struct ListView {
    items: Vec<Item>,
    /// Noms épinglés sur la tuile, pour cette liste.
    favorites: Vec<String>,
}

async fn read_list(state: &AppState, link: &Link, tile: i64, list: &str) -> Result<ListView, ApiError> {
    let plan = actions::list(&link.app.id, list)
        .filter(|_| link.app.lists.iter().any(|l| l.id == list))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Liste inconnue pour cette application.",
            )
        })?;
    let body = link
        .caller(state, tile, false)
        .fetch(&plan.request)
        .await
        .map_err(|p| app_error(&p))?;
    let items = (plan.parse)(&body).ok_or_else(|| app_error(&Problem::new("bad_response")))?;
    let prefix = format!("{list}:");
    Ok(ListView {
        items: actions::with_ops(&link.app.id, list, &link.actions, items),
        favorites: link
            .favorites
            .iter()
            .filter_map(|f| f.strip_prefix(&prefix).map(str::to_owned))
            .collect(),
    })
}

async fn get_list(
    _: AdminUser,
    State(state): State<AppState>,
    Path((tile, list)): Path<(i64, String)>,
) -> Result<Json<ListView>, ApiError> {
    let link = open(&state, tile).await?;
    let view = read_list(&state, &link, tile, &list).await;
    link.finish(&state, tile).await;
    view.map(Json)
}

/// Dernières lignes du journal d'un conteneur. Elles peuvent contenir des secrets : administrateurs seulement.
async fn get_logs(
    _: AdminUser,
    State(state): State<AppState>,
    Path((tile, list, item)): Path<(i64, String, String)>,
) -> Result<Json<Vec<LogLine>>, ApiError> {
    let link = open(&state, tile).await?;
    let request = actions::logs(&link.app.id, &list, &item).ok_or_else(not_connected)?;
    let body = link.caller(&state, tile, false).fetch(&request).await;
    link.finish(&state, tile).await;
    let lines = actions::unraid_logs(&body.map_err(|p| app_error(&p))?);
    lines.map(Json).ok_or_else(|| app_error(&Problem::new("bad_response")))
}

async fn get_poster(
    viewer: Viewer,
    State(state): State<AppState>,
    Path((tile, key)): Path<(i64, String)>,
) -> Result<Response, ApiError> {
    let visible = state
        .db
        .call(move |conn| {
            let boards = dashboard::load(conn, &viewer.audience)?.boards;
            let mut tiles = boards.iter().flat_map(|b| &b.sections).flat_map(|s| &s.tiles);
            Ok(tiles.any(|t| t.id == tile))
        })
        .await?;
    let path = state
        .live
        .poster(tile, &key)
        .filter(|_| visible)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Affiche introuvable."))?;
    let link = open(&state, tile).await?;
    let (mime, data) = link
        .caller(&state, tile, false)
        .image(&path)
        .await
        .map_err(|p| app_error(&p))?;
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "private, max-age=86400, immutable"),
    ];
    Ok((headers, data).into_response())
}

#[derive(Debug, Deserialize)]
struct ActionRequest {
    #[serde(default)]
    op: Option<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    on: Option<bool>,
    #[serde(default)]
    duration_s: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
struct ActionResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    toggle: Option<Toggle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    list: Option<ListView>,
}

struct Outcome {
    op: String,
    target: Option<String>,
    result: Result<ActionResult, ApiError>,
}

async fn run_action(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path((tile, action)): Path<(i64, String)>,
    JsonBody(req): JsonBody<ActionRequest>,
) -> Result<Json<ActionResult>, ApiError> {
    let link = open(&state, tile).await?;
    let Some(action) = link.actions.iter().find(|a| **a == action).cloned() else {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "action_disabled",
            "Cette action n'est pas activée pour cette tuile.",
        ));
    };
    let kind = actions::spec(&link.app.id, &action).ok_or_else(|| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "action_disabled",
            "Cette action n'est pas activée pour cette tuile.",
        )
    })?;
    if !state.live.begin(tile) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "action_busy",
            "Une action est déjà en cours sur cette application.",
        ));
    }
    let outcome = match kind {
        Kind::Toggle { timed } => toggle(&state, &link, tile, &action, timed, &req).await,
        Kind::Command => command(&state, &link, tile, &action).await,
        Kind::Item { list, .. } => item(&state, &link, tile, &action, list, &req).await,
    };
    state.live.end(tile);
    state.live.forget(tile);
    link.finish(&state, tile).await;

    let error = outcome.result.as_ref().err().map(|e| e.code.to_owned());
    let (op, target) = (outcome.op, outcome.target);
    let logged = state
        .db
        .call(move |conn| {
            conn.execute(
                "INSERT INTO action_log (at_ms, user_id, tile_id, action, op, target, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![now_ms(), user.id, tile, action, op, target, error],
            )?;
            conn.execute(
                "DELETE FROM action_log WHERE tile_id = ?1 AND id NOT IN
                 (SELECT id FROM action_log WHERE tile_id = ?1 ORDER BY id DESC LIMIT ?2)",
                params![tile, LOG_KEEP],
            )?;
            Ok(())
        })
        .await;
    if let Err(e) = logged {
        tracing::warn!("Action non journalisée : {e}");
    }
    outcome.result.map(Json)
}

fn invalid(code: &'static str, message: &'static str) -> ApiError {
    ApiError::invalid(code, message)
}

async fn toggle(state: &AppState, link: &Link, tile: i64, action: &str, timed: bool, req: &ActionRequest) -> Outcome {
    let app = &link.app.id;
    let on = req.on.unwrap_or(true);
    let duration = req.duration_s.filter(|_| !on && timed);
    let (normal, other) = actions::toggle_ops(action);
    let op = match (on, duration) {
        (true, _) => normal.to_owned(),
        (false, Some(s)) => format!("{other}:{s}"),
        (false, None) => other.to_owned(),
    };
    let outcome = |result| Outcome {
        op: op.clone(),
        target: None,
        result,
    };
    if req.on.is_none() || duration.is_some_and(|d| !actions::PAUSE_DURATIONS.contains(&d)) {
        return outcome(Err(invalid("action_invalid", "Paramètres de l'action invalides.")));
    }
    let (Some(request), Some((read, parse))) = (
        actions::toggle_request(app, action, on, duration),
        actions::toggle_state(app, action),
    ) else {
        return outcome(Err(invalid("action_invalid", "Paramètres de l'action invalides.")));
    };
    if let Err(p) = link.caller(state, tile, true).fetch(&request).await {
        return outcome(Err(app_error(&p)));
    }
    let toggle = match link.caller(state, tile, false).fetch(&read).await {
        Ok(body) => parse(&body, now_ms()).map(|(on, until_ms)| Toggle {
            action: action.to_owned(),
            on,
            until_ms,
            timed,
        }),
        Err(_) => None,
    };
    outcome(Ok(ActionResult { toggle, list: None }))
}

async fn command(state: &AppState, link: &Link, tile: i64, action: &str) -> Outcome {
    let mut outcome = Outcome {
        op: action.to_owned(),
        target: None,
        result: Err(invalid("action_invalid", "Paramètres de l'action invalides.")),
    };
    let Some(plan) = actions::command(&link.app.id, action) else {
        return outcome;
    };
    if !state.live.command_due(tile, action) {
        outcome.result = Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "command_recent",
            "Cette commande a déjà été lancée il y a moins de 5 minutes.",
        ));
        return outcome;
    }
    let read = match &plan.read {
        Some(request) => match link.caller(state, tile, false).fetch(request).await {
            Ok(body) => Some(body),
            Err(p) => {
                outcome.result = Err(app_error(&p));
                return outcome;
            }
        },
        None => None,
    };
    let requests = (plan.build)(read.as_ref());
    if requests.is_empty() {
        outcome.result = Err(ApiError::new(
            StatusCode::CONFLICT,
            "nothing_to_run",
            "L'application n'a rien à lancer pour cette commande.",
        ));
        return outcome;
    }
    for request in &requests {
        if let Err(p) = link.caller(state, tile, true).fetch(request).await {
            outcome.result = Err(app_error(&p));
            return outcome;
        }
    }
    state.live.command_ran(tile, action);
    outcome.result = Ok(ActionResult::default());
    outcome
}

async fn item(state: &AppState, link: &Link, tile: i64, action: &str, list: &str, req: &ActionRequest) -> Outcome {
    let op = req.op.clone().unwrap_or_default();
    let mut outcome = Outcome {
        op: op.clone(),
        target: None,
        result: Err(invalid("action_invalid", "Paramètres de l'action invalides.")),
    };
    let Some(target) = req.target.as_deref() else {
        return outcome;
    };
    let current = match read_list(state, link, tile, list).await {
        Ok(view) => view,
        Err(e) => {
            outcome.result = Err(e);
            return outcome;
        }
    };
    let Some(item) = current.items.iter().find(|i| i.id == target) else {
        outcome.result = Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "item_missing",
            "Cet élément n'existe plus : la liste a été rechargée.",
        ));
        return outcome;
    };
    outcome.target = Some(item.name.clone());
    if !actions::op_allowed(&link.app.id, action, &op, item) {
        outcome.result = Err(ApiError::new(
            StatusCode::CONFLICT,
            "action_not_allowed",
            "Action impossible dans l'état actuel de cet élément.",
        ));
        return outcome;
    }
    let Some(request): Option<Request> = actions::item_request(&link.app.id, action, &op, &item.id) else {
        return outcome;
    };
    if let Err(p) = link.caller(state, tile, true).fetch(&request).await {
        outcome.result = Err(app_error(&p));
        return outcome;
    }
    outcome.result = read_list(state, link, tile, list).await.map(|view| ActionResult {
        toggle: None,
        list: Some(view),
    });
    outcome
}

#[derive(Debug, Serialize)]
struct LogEntry {
    at_ms: i64,
    user: Option<String>,
    action: String,
    op: String,
    target: Option<String>,
    error: Option<String>,
}

async fn action_log(
    _: AdminUser,
    State(state): State<AppState>,
    Path(tile): Path<i64>,
) -> Result<Json<Vec<LogEntry>>, ApiError> {
    let entries = state
        .db
        .call(move |conn| {
            Ok(conn
                .prepare(
                    "SELECT l.at_ms, u.display_name, l.action, l.op, l.target, l.error
                     FROM action_log l LEFT JOIN users u ON u.id = l.user_id
                     WHERE l.tile_id = ?1 ORDER BY l.id DESC LIMIT ?2",
                )?
                .query_map(params![tile, LOG_SHOWN], |r| {
                    Ok(LogEntry {
                        at_ms: r.get(0)?,
                        user: r.get(1)?,
                        action: r.get(2)?,
                        op: r.get(3)?,
                        target: r.get(4)?,
                        error: r.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(entries))
}

#[derive(Debug, Deserialize)]
struct FavoritesRequest {
    favorites: Vec<String>,
}

pub(crate) fn valid_favorites(app: &crate::catalog::App, requested: Vec<String>) -> Result<Vec<String>, ApiError> {
    let mut favorites: Vec<String> = Vec::new();
    for favorite in requested {
        let valid = favorite.split_once(':').is_some_and(|(list, name)| {
            app.lists.iter().any(|l| l.id == list)
                && !name.is_empty()
                && name.chars().count() <= 200
                && !name.chars().any(char::is_control)
        });
        if !valid {
            return Err(invalid("favorite_invalid", "Élément épinglé invalide."));
        }
        if !favorites.contains(&favorite) {
            favorites.push(favorite);
        }
    }
    Ok(favorites)
}

async fn set_favorites(
    _: AdminUser,
    State(state): State<AppState>,
    Path(tile): Path<i64>,
    JsonBody(req): JsonBody<FavoritesRequest>,
) -> Result<Json<Value>, ApiError> {
    let app_id: Option<String> = state
        .db
        .call(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT t.app_id FROM tiles t JOIN integrations i ON i.tile_id = t.id WHERE t.id = ?1",
                    [tile],
                    |r| r.get(0),
                )
                .optional()?
                .flatten())
        })
        .await?;
    let app = app_id
        .and_then(|id| state.catalog.get(&id).cloned())
        .ok_or_else(not_connected)?;
    let favorites = valid_favorites(&app, req.favorites)?;
    let json = serde_json::to_string(&favorites).map_err(ApiError::internal)?;
    state
        .db
        .call(move |conn| {
            conn.execute(
                "UPDATE integrations SET favorites = ?1, updated_ms = MAX(?2, updated_ms + 1) WHERE tile_id = ?3",
                params![json, now_ms(), tile],
            )?;
            Ok(())
        })
        .await?;
    state.live.forget(tile);
    Ok(Json(serde_json::json!({ "favorites": favorites })))
}
