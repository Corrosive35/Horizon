use std::collections::HashSet;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::api::{AdminUser, ApiError, CurrentUser, JsonBody};
use crate::app::AppState;
use crate::catalog::{self, Catalog};
use crate::db::DbError;

const BOARD_NAME_MAX: usize = 40;
const SECTION_NAME_MAX: usize = 60;
const TILE_NAME_MAX: usize = 80;
const DESCRIPTION_MAX: usize = 200;
const URL_MAX: usize = 2048;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/dashboard", get(get_dashboard))
        .route("/catalog", get(get_catalog))
        .route("/boards", post(create_board))
        .route("/boards/{id}", patch(rename_board).delete(delete_board))
        .route("/boards/{id}/layout", put(set_layout))
        .route("/sections", post(create_section))
        .route("/sections/{id}", patch(rename_section).delete(delete_section))
        .route("/tiles", post(create_tile))
        .route("/tiles/{id}", patch(update_tile).delete(delete_tile))
        .route("/appearance", put(set_appearance))
}

#[derive(Debug, Serialize)]
pub struct Dashboard {
    pub boards: Vec<Board>,
    pub appearance: Appearance,
}

#[derive(Debug, Serialize)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Serialize)]
pub struct Section {
    pub id: i64,
    pub name: String,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Serialize)]
pub struct Tile {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub description: String,
    pub app_id: Option<String>,
    pub icon: Option<String>,
    pub new_tab: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub background: String,
    pub accent: Option<String>,
    pub tile_size: String,
    pub show_clock: bool,
    pub show_greeting: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            background: "horizon".to_owned(),
            accent: None,
            tile_size: "medium".to_owned(),
            show_clock: true,
            show_greeting: true,
        }
    }
}

async fn get_dashboard(_: CurrentUser, State(state): State<AppState>) -> Result<Json<Dashboard>, ApiError> {
    Ok(Json(state.db.call(|conn| load(conn)).await?))
}

async fn get_catalog(_: CurrentUser, State(state): State<AppState>) -> Json<Vec<catalog::App>> {
    Json(state.catalog.apps().to_vec())
}

#[derive(Debug, Deserialize)]
struct NameRequest {
    name: String,
}

async fn create_board(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<NameRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = board_name(&req.name)?;
    mutate(&state, move |tx| {
        tx.execute(
            "INSERT INTO boards (name, position) VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM boards))",
            [name],
        )?;
        Ok(Ok(()))
    })
    .await
}

async fn rename_board(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<NameRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = board_name(&req.name)?;
    mutate(&state, move |tx| {
        let changed = tx.execute("UPDATE boards SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(found(changed, "board"))
    })
    .await
}

async fn delete_board(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Dashboard>, ApiError> {
    mutate(&state, move |tx| {
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM boards", [], |r| r.get(0))?;
        if count <= 1 {
            return Ok(Err(ApiError::new(
                StatusCode::CONFLICT,
                "last_board",
                "Impossible de supprimer le dernier tableau.",
            )));
        }
        let changed = tx.execute("DELETE FROM boards WHERE id = ?1", [id])?;
        Ok(found(changed, "board"))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct CreateSectionRequest {
    board_id: i64,
    #[serde(default)]
    name: String,
}

async fn create_section(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<CreateSectionRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = section_name(&req.name)?;
    mutate(&state, move |tx| {
        if !exists(tx, "SELECT 1 FROM boards WHERE id = ?1", req.board_id)? {
            return Ok(Err(not_found("board")));
        }
        tx.execute(
            "INSERT INTO sections (board_id, name, position)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(position), -1) + 1 FROM sections WHERE board_id = ?1))",
            params![req.board_id, name],
        )?;
        Ok(Ok(()))
    })
    .await
}

async fn rename_section(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<NameRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = section_name(&req.name)?;
    mutate(&state, move |tx| {
        let changed = tx.execute("UPDATE sections SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(found(changed, "section"))
    })
    .await
}

async fn delete_section(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Dashboard>, ApiError> {
    mutate(&state, move |tx| {
        let changed = tx.execute("DELETE FROM sections WHERE id = ?1", [id])?;
        Ok(found(changed, "section"))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct TileRequest {
    section_id: i64,
    name: String,
    url: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default = "default_new_tab")]
    new_tab: bool,
}

fn default_new_tab() -> bool {
    true
}

struct ValidTile {
    section_id: i64,
    name: String,
    url: String,
    description: String,
    app_id: Option<String>,
    icon: Option<String>,
    new_tab: bool,
}

fn validate_tile(req: TileRequest, catalog: &Catalog) -> Result<ValidTile, ApiError> {
    let name = clean(&req.name, TILE_NAME_MAX, true).ok_or_else(|| {
        ApiError::invalid(
            "tile_name_invalid",
            format!("Le nom doit faire entre 1 et {TILE_NAME_MAX} caractères."),
        )
    })?;
    let description = clean(&req.description, DESCRIPTION_MAX, false).ok_or_else(|| {
        ApiError::invalid(
            "description_invalid",
            format!("La description doit faire au plus {DESCRIPTION_MAX} caractères."),
        )
    })?;
    let url = req.url.trim().to_owned();
    let url_ok = url.len() <= URL_MAX
        && reqwest::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host());
    if !url_ok {
        return Err(ApiError::invalid(
            "url_invalid",
            "Adresse invalide : elle doit commencer par http:// ou https://.",
        ));
    }
    let app_id = req.app_id.filter(|id| !id.is_empty());
    if app_id.as_deref().is_some_and(|id| !catalog.contains(id)) {
        return Err(ApiError::invalid("app_unknown", "Application inconnue du catalogue."));
    }
    let icon = req.icon.filter(|i| !i.is_empty());
    let icon_ok = match icon.as_deref() {
        None => true,
        Some(i) => match i.split_once(':') {
            Some(("catalog", name)) => catalog.icon(name).is_some(),
            Some(("upload", id)) => crate::icons::valid_upload_id(id),
            _ => false,
        },
    };
    if !icon_ok {
        return Err(ApiError::invalid("icon_invalid", "Icône introuvable."));
    }
    Ok(ValidTile {
        section_id: req.section_id,
        name,
        url,
        description,
        app_id,
        icon,
        new_tab: req.new_tab,
    })
}

fn upload_missing(tx: &Transaction, icon: Option<&str>) -> rusqlite::Result<bool> {
    match icon.and_then(|i| i.strip_prefix("upload:")) {
        Some(id) => Ok(tx
            .query_row("SELECT 1 FROM icons WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_none()),
        None => Ok(false),
    }
}

async fn create_tile(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<TileRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let t = validate_tile(req, &state.catalog)?;
    mutate(&state, move |tx| {
        if !exists(tx, "SELECT 1 FROM sections WHERE id = ?1", t.section_id)? {
            return Ok(Err(not_found("section")));
        }
        if upload_missing(tx, t.icon.as_deref())? {
            return Ok(Err(ApiError::invalid("icon_invalid", "Icône introuvable.")));
        }
        tx.execute(
            "INSERT INTO tiles (section_id, position, name, url, description, app_id, icon, new_tab)
             VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM tiles WHERE section_id = ?1), ?2, ?3, ?4, ?5, ?6, ?7)",
            params![t.section_id, t.name, t.url, t.description, t.app_id, t.icon, t.new_tab],
        )?;
        Ok(Ok(()))
    })
    .await
}

async fn update_tile(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<TileRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let t = validate_tile(req, &state.catalog)?;
    mutate(&state, move |tx| {
        let current: Option<i64> = tx
            .query_row("SELECT section_id FROM tiles WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let Some(current_section) = current else {
            return Ok(Err(not_found("tile")));
        };
        if !exists(tx, "SELECT 1 FROM sections WHERE id = ?1", t.section_id)? {
            return Ok(Err(not_found("section")));
        }
        if upload_missing(tx, t.icon.as_deref())? {
            return Ok(Err(ApiError::invalid("icon_invalid", "Icône introuvable.")));
        }
        tx.execute(
            "UPDATE tiles SET name = ?1, url = ?2, description = ?3, app_id = ?4, icon = ?5, new_tab = ?6 WHERE id = ?7",
            params![t.name, t.url, t.description, t.app_id, t.icon, t.new_tab, id],
        )?;
        if current_section != t.section_id {
            tx.execute(
                "UPDATE tiles SET section_id = ?1,
                 position = (SELECT COALESCE(MAX(position), -1) + 1 FROM tiles WHERE section_id = ?1) WHERE id = ?2",
                params![t.section_id, id],
            )?;
        }
        Ok(Ok(()))
    })
    .await
}

async fn delete_tile(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Dashboard>, ApiError> {
    mutate(&state, move |tx| {
        let changed = tx.execute("DELETE FROM tiles WHERE id = ?1", [id])?;
        Ok(found(changed, "tile"))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct LayoutRequest {
    sections: Vec<LayoutSection>,
}

#[derive(Debug, Deserialize)]
struct LayoutSection {
    id: i64,
    tiles: Vec<i64>,
}

/// Ordre complet des sections et des tuiles d'un tableau. Le client envoie tout ce qu'il affiche : si cela ne
/// correspond plus à la base (autre onglet, autre administrateur), rien n'est appliqué.
async fn set_layout(
    _: AdminUser,
    State(state): State<AppState>,
    Path(board_id): Path<i64>,
    JsonBody(req): JsonBody<LayoutRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    mutate(&state, move |tx| {
        if !exists(tx, "SELECT 1 FROM boards WHERE id = ?1", board_id)? {
            return Ok(Err(not_found("board")));
        }
        let sections: HashSet<i64> = ids(tx, "SELECT id FROM sections WHERE board_id = ?1", board_id)?;
        let tiles: HashSet<i64> = ids(
            tx,
            "SELECT t.id FROM tiles t JOIN sections s ON s.id = t.section_id WHERE s.board_id = ?1",
            board_id,
        )?;
        let wanted_sections: Vec<i64> = req.sections.iter().map(|s| s.id).collect();
        let wanted_tiles: Vec<i64> = req.sections.iter().flat_map(|s| s.tiles.iter().copied()).collect();
        let same = |current: &HashSet<i64>, wanted: &[i64]| {
            wanted.len() == current.len() && wanted.iter().copied().collect::<HashSet<_>>() == *current
        };
        if !same(&sections, &wanted_sections) || !same(&tiles, &wanted_tiles) {
            return Ok(Err(ApiError::new(
                StatusCode::CONFLICT,
                "layout_outdated",
                "Le tableau a changé entre-temps : rechargez la page.",
            )));
        }
        for (section_pos, section) in (0i64..).zip(&req.sections) {
            tx.execute(
                "UPDATE sections SET position = ?1 WHERE id = ?2",
                params![section_pos, section.id],
            )?;
            for (tile_pos, tile) in (0i64..).zip(&section.tiles) {
                tx.execute(
                    "UPDATE tiles SET section_id = ?1, position = ?2 WHERE id = ?3",
                    params![section.id, tile_pos, tile],
                )?;
            }
        }
        Ok(Ok(()))
    })
    .await
}

async fn set_appearance(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(a): JsonBody<Appearance>,
) -> Result<Json<Dashboard>, ApiError> {
    let accent_ok = a
        .accent
        .as_deref()
        .is_none_or(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()));
    if !matches!(a.background.as_str(), "horizon" | "dawn" | "ocean" | "forest" | "plain")
        || !matches!(a.tile_size.as_str(), "small" | "medium" | "large")
        || !accent_ok
    {
        return Err(ApiError::invalid(
            "appearance_invalid",
            "Réglages d'apparence invalides.",
        ));
    }
    let json = serde_json::to_string(&a).map_err(ApiError::internal)?;
    mutate(&state, move |tx| {
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('appearance', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        Ok(Ok(()))
    })
    .await
}

/// Applique une modification puis renvoie le tableau de bord complet : l'interface remplace son état d'un bloc.
async fn mutate<F>(state: &AppState, f: F) -> Result<Json<Dashboard>, ApiError>
where
    F: FnOnce(&Transaction) -> Result<Result<(), ApiError>, DbError> + Send + 'static,
{
    let dashboard = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if let Err(e) = f(&tx)? {
                return Ok(Err(e));
            }
            let dashboard = load(&tx)?;
            tx.commit()?;
            Ok(Ok(dashboard))
        })
        .await??;
    Ok(Json(dashboard))
}

fn load(conn: &Connection) -> Result<Dashboard, DbError> {
    let mut boards: Vec<Board> = conn
        .prepare("SELECT id, name FROM boards ORDER BY position, id")?
        .query_map([], |r| {
            Ok(Board {
                id: r.get(0)?,
                name: r.get(1)?,
                sections: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut sections: Vec<(i64, Section)> = conn
        .prepare("SELECT board_id, id, name FROM sections ORDER BY position, id")?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Section {
                    id: r.get(1)?,
                    name: r.get(2)?,
                    tiles: Vec::new(),
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let tiles: Vec<(i64, Tile)> = conn
        .prepare(
            "SELECT section_id, id, name, url, description, app_id, icon, new_tab FROM tiles ORDER BY position, id",
        )?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                Tile {
                    id: r.get(1)?,
                    name: r.get(2)?,
                    url: r.get(3)?,
                    description: r.get(4)?,
                    app_id: r.get(5)?,
                    icon: r.get(6)?,
                    new_tab: r.get(7)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;

    for (section_id, tile) in tiles {
        if let Some((_, s)) = sections.iter_mut().find(|(_, s)| s.id == section_id) {
            s.tiles.push(tile);
        }
    }
    for (board_id, section) in sections {
        if let Some(b) = boards.iter_mut().find(|b| b.id == board_id) {
            b.sections.push(section);
        }
    }
    let appearance = conn
        .query_row("SELECT value FROM settings WHERE key = 'appearance'", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    Ok(Dashboard { boards, appearance })
}

fn exists(tx: &Transaction, sql: &str, id: i64) -> rusqlite::Result<bool> {
    Ok(tx.query_row(sql, [id], |_| Ok(())).optional()?.is_some())
}

fn ids(tx: &Transaction, sql: &str, id: i64) -> rusqlite::Result<HashSet<i64>> {
    tx.prepare(sql)?.query_map([id], |r| r.get(0))?.collect()
}

fn found(changed: usize, what: &'static str) -> Result<(), ApiError> {
    if changed == 0 { Err(not_found(what)) } else { Ok(()) }
}

fn not_found(what: &'static str) -> ApiError {
    let message = match what {
        "board" => "Tableau introuvable.",
        "section" => "Section introuvable.",
        _ => "Tuile introuvable.",
    };
    ApiError::new(StatusCode::NOT_FOUND, "not_found", message)
}

fn clean(raw: &str, max: usize, required: bool) -> Option<String> {
    let s = raw.trim();
    let ok = !(required && s.is_empty()) && s.chars().count() <= max && !s.chars().any(char::is_control);
    ok.then(|| s.to_owned())
}

fn board_name(raw: &str) -> Result<String, ApiError> {
    clean(raw, BOARD_NAME_MAX, true).ok_or_else(|| {
        ApiError::invalid(
            "board_name_invalid",
            format!("Le nom du tableau doit faire entre 1 et {BOARD_NAME_MAX} caractères."),
        )
    })
}

fn section_name(raw: &str) -> Result<String, ApiError> {
    clean(raw, SECTION_NAME_MAX, false).ok_or_else(|| {
        ApiError::invalid(
            "section_name_invalid",
            format!("Le nom de la section doit faire au plus {SECTION_NAME_MAX} caractères."),
        )
    })
}
