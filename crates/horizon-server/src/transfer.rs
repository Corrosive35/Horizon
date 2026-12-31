use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{AdminUser, ApiError};
use crate::app::AppState;
use crate::catalog::Catalog;
use crate::control::valid_favorites;
use crate::dashboard::{self, Access, Appearance, Audience, Dashboard, IntegrationRequest, TileRequest};
use crate::db::{DbError, now_ms, utc_date};
use crate::icons;
use crate::secrets::Secrets;
use crate::users::group_name;

const FORMAT: u32 = 1;
const IMPORT_MAX_BYTES: usize = 32 * 1024 * 1024;
const HEADER: &str = "# Configuration Horizon : tableaux, tuiles, icônes et apparence.\n\
                      # Les clés des applications et les comptes n'y figurent pas.\n";

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/config",
        get(export).post(import).layer(DefaultBodyLimit::max(IMPORT_MAX_BYTES)),
    )
}

#[derive(Debug, Serialize, Deserialize)]
struct ConfigFile {
    /// Version du format, pour qu'un ancien Horizon refuse un fichier qu'il ne comprend pas.
    horizon: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appearance: Option<Appearance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    #[serde(default)]
    boards: Vec<BoardFile>,
    /// Icônes envoyées, en base64, par identifiant (`upload:<id>` dans les tuiles).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    icons: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BoardFile {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    columns: Option<u8>,
    #[serde(default = "everyone", skip_serializing_if = "is_everyone")]
    visibility: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    #[serde(default)]
    sections: Vec<SectionFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SectionFile {
    #[serde(default)]
    name: String,
    #[serde(default = "everyone", skip_serializing_if = "is_everyone")]
    visibility: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    #[serde(default)]
    tiles: Vec<TileFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct TileFile {
    name: String,
    url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    new_tab: bool,
    /// Absent : sonde activée pour une app du catalogue, comme à la création d'une tuile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    probe_url: Option<String>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    width: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<u8>,
    /// Case dans la grille de la section ; absente : la tuile se place à la suite.
    #[serde(default, rename = "column", skip_serializing_if = "Option::is_none")]
    x: Option<u16>,
    #[serde(default, rename = "row", skip_serializing_if = "Option::is_none")]
    y: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon_slot: Option<u8>,
    #[serde(default = "everyone", skip_serializing_if = "is_everyone")]
    visibility: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    integration: Option<IntegrationFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct IntegrationFile {
    /// Champs non secrets ; une clé ajoutée ici à la main est chiffrée à l'import comme une saisie.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    widgets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    favorites: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    self_signed: bool,
}

fn everyone() -> String {
    "everyone".to_owned()
}

fn is_everyone(v: &str) -> bool {
    v == "everyone"
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn one() -> u8 {
    1
}

fn is_one(v: &u8) -> bool {
    *v == 1
}

async fn export(_: AdminUser, State(state): State<AppState>) -> Result<Response, ApiError> {
    let file = state.db.call(build_export).await?;
    let yaml = serde_saphyr::to_string(&file).map_err(ApiError::internal)?;
    let name = format!("horizon-{}.yaml", utc_date(now_ms()));
    Ok((
        [
            (header::CONTENT_TYPE, "application/yaml; charset=utf-8".to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        format!("{HEADER}{yaml}"),
    )
        .into_response())
}

fn build_export(conn: &mut Connection) -> Result<ConfigFile, DbError> {
    let d = dashboard::load(conn, &Audience::Admin)?;
    let groups = d.groups.unwrap_or_default();
    let names: HashMap<i64, &str> = groups.iter().map(|g| (g.id, g.name.as_str())).collect();
    let access = |a: Option<Access>| match a {
        Some(a) if a.visibility == "groups" => (
            a.visibility,
            a.groups
                .iter()
                .filter_map(|id| names.get(id).map(|n| (*n).to_owned()))
                .collect(),
        ),
        Some(a) => (a.visibility, Vec::new()),
        None => (everyone(), Vec::new()),
    };
    let mut uploads = BTreeSet::new();
    let mut boards = Vec::new();
    for b in d.boards {
        let mut sections = Vec::new();
        for s in b.sections {
            let mut tiles = Vec::new();
            for t in s.tiles {
                if let Some(id) = t.icon.as_deref().and_then(|i| i.strip_prefix("upload:")) {
                    uploads.insert(id.to_owned());
                }
                let (visibility, groups) = access(t.access);
                tiles.push(TileFile {
                    status: (t.status != t.app_id.is_some()).then_some(t.status),
                    name: t.name,
                    url: t.url,
                    description: t.description,
                    app: t.app_id,
                    icon: t.icon,
                    new_tab: t.new_tab,
                    probe_url: t.probe_url,
                    width: t.width,
                    height: t.height,
                    x: t.x,
                    y: t.y,
                    icon_slot: t.icon_slot,
                    visibility,
                    groups,
                    integration: t.integration.map(|i| IntegrationFile {
                        fields: i.fields,
                        widgets: i.widgets,
                        actions: i.actions,
                        favorites: i.favorites,
                        self_signed: i.self_signed,
                    }),
                });
            }
            let (visibility, groups) = access(s.access);
            sections.push(SectionFile {
                name: s.name,
                visibility,
                groups,
                tiles,
            });
        }
        let (visibility, groups) = access(b.access);
        boards.push(BoardFile {
            name: b.name,
            columns: b.columns,
            visibility,
            groups,
            sections,
        });
    }
    let look = [&d.appearance.logo, &d.appearance.wallpaper];
    uploads.extend(
        look.into_iter()
            .flatten()
            .filter_map(|i| i.strip_prefix("upload:").map(str::to_owned)),
    );
    let mut icons = BTreeMap::new();
    for id in uploads {
        let data: Option<Vec<u8>> = conn
            .query_row("SELECT data FROM icons WHERE id = ?1", [&id], |r| r.get(0))
            .optional()?;
        if let Some(data) = data {
            icons.insert(id, B64.encode(data));
        }
    }
    Ok(ConfigFile {
        horizon: FORMAT,
        appearance: Some(d.appearance),
        // Groupes personnels et groupe des administrateurs existent partout : seulement là où une visibilité les cite.
        groups: groups
            .into_iter()
            .filter(|g| !g.personal && !g.admins)
            .map(|g| g.name)
            .collect(),
        boards,
        icons,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    /// Les tableaux actuels sont supprimés, l'apparence remplacée.
    Replace,
    /// Les tableaux du fichier s'ajoutent après les tableaux actuels.
    Merge,
}

#[derive(Debug, Deserialize)]
struct ImportQuery {
    mode: Mode,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Debug, Default, Serialize)]
struct Summary {
    boards: i64,
    sections: i64,
    tiles: i64,
    icons: i64,
    new_groups: Vec<String>,
    /// Connexions aux apps dont la clé est à saisir de nouveau.
    keys_needed: i64,
    current_boards: i64,
}

#[derive(Debug, Serialize)]
struct ImportView {
    summary: Summary,
    #[serde(skip_serializing_if = "Option::is_none")]
    dashboard: Option<Dashboard>,
}

enum Failure {
    Db(DbError),
    Invalid(ApiError),
}

impl From<DbError> for Failure {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.into())
    }
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Self::Invalid(e)
    }
}

async fn import(
    _: AdminUser,
    State(state): State<AppState>,
    Query(query): Query<ImportQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<ImportView>, ApiError> {
    // Un type application/yaml impose une requête préalable CORS : un autre site ne peut pas forger cet envoi.
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !declared.starts_with("application/yaml") {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "yaml_required",
            "Le fichier envoyé doit être un export YAML d'Horizon.",
        ));
    }
    let unreadable = || ApiError::invalid("yaml_invalid", "Fichier YAML illisible.");
    let text = std::str::from_utf8(&body).map_err(|_| unreadable())?;
    let file: ConfigFile = serde_saphyr::from_str(text).map_err(|e| match e.location() {
        Some(l) => unreadable().at(format!("{}:{}", l.line(), l.column())),
        None => unreadable(),
    })?;
    if file.horizon != FORMAT {
        return Err(ApiError::invalid(
            "config_version",
            "Ce fichier vient d'une version d'Horizon plus récente : mettez Horizon à jour.",
        ));
    }
    if file.boards.is_empty() {
        return Err(ApiError::invalid(
            "config_empty",
            "Ce fichier ne contient aucun tableau.",
        ));
    }
    let appearance = match query.mode {
        Mode::Replace => file.appearance.clone().map(Appearance::validated).transpose()?,
        Mode::Merge => None,
    };
    let catalog = Arc::clone(&state.catalog);
    let secrets = Arc::clone(&state.secrets);
    let (summary, dashboard) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let summary = match apply(&tx, &catalog, &secrets, file, appearance, query.mode) {
                Ok(summary) => summary,
                Err(Failure::Invalid(e)) => return Ok(Err(e)),
                Err(Failure::Db(e)) => return Err(e),
            };
            if query.dry_run {
                return Ok(Ok((summary, None)));
            }
            let dashboard = dashboard::load(&tx, &Audience::Admin)?;
            tx.commit()?;
            Ok(Ok((summary, Some(dashboard))))
        })
        .await??;
    if dashboard.is_some() {
        state.live.forget_all();
        tracing::info!(
            "Configuration importée : {} tableau(x), {} tuile(s).",
            summary.boards,
            summary.tiles
        );
    }
    Ok(Json(ImportView { summary, dashboard }))
}

/// Tout passe par les mêmes validations que l'interface ; la première erreur annule l'import entier.
fn apply(
    tx: &Transaction,
    catalog: &Catalog,
    secrets: &Secrets,
    file: ConfigFile,
    appearance: Option<Appearance>,
    mode: Mode,
) -> Result<Summary, Failure> {
    let mut summary = Summary {
        current_boards: tx.query_row("SELECT COUNT(*) FROM boards", [], |r| r.get(0))?,
        ..Summary::default()
    };

    let mut uploads: HashMap<String, String> = HashMap::new();
    for (key, text) in &file.icons {
        let at = format!("icons › {key}");
        let encoded: String = text.split_whitespace().collect();
        let data = B64
            .decode(encoded)
            .map_err(|_| ApiError::invalid("icon_invalid", "Icône illisible.").at(&at))?;
        let look = file.appearance.as_ref();
        let wallpaper = look.and_then(|a| a.wallpaper.as_deref()?.strip_prefix("upload:")) == Some(key);
        let max = if wallpaper {
            icons::MAX_WALLPAPER_BYTES
        } else {
            icons::MAX_ICON_BYTES
        };
        if data.len() > max {
            return Err(ApiError::invalid("icon_too_large", "Image trop lourde.").at(at).into());
        }
        let content_type = icons::sniff(&data).ok_or_else(|| {
            ApiError::invalid(
                "icon_invalid",
                "Format d'image non reconnu : PNG, JPEG, GIF, WebP, ICO ou SVG sans script.",
            )
            .at(&at)
        })?;
        let id = hex::encode(Sha256::digest(&data));
        tx.execute(
            "INSERT OR IGNORE INTO icons (id, content_type, data) VALUES (?1, ?2, ?3)",
            params![id, content_type, data],
        )?;
        uploads.insert(key.clone(), id);
        summary.icons += 1;
    }

    // Groupes retrouvés par leur nom, avec la même comparaison que la base (COLLATE NOCASE : ASCII seulement).
    let mut groups: HashMap<String, i64> = tx
        .prepare("SELECT name, id FROM user_groups")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?.to_ascii_lowercase(), r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let referenced = file.groups.iter().chain(file.boards.iter().flat_map(|b| {
        b.groups.iter().chain(
            b.sections
                .iter()
                .flat_map(|s| s.groups.iter().chain(s.tiles.iter().flat_map(|t| t.groups.iter()))),
        )
    }));
    for raw in referenced {
        let name = group_name(raw).map_err(|e| e.at(raw.trim()))?;
        if let Entry::Vacant(slot) = groups.entry(name.to_ascii_lowercase()) {
            tx.execute("INSERT INTO user_groups (name) VALUES (?1)", [&name])?;
            slot.insert(tx.last_insert_rowid());
            summary.new_groups.push(name);
        }
    }
    let group_ids = |names: &[String]| -> Vec<i64> {
        names
            .iter()
            .filter_map(|n| groups.get(&n.trim().to_ascii_lowercase()).copied())
            .collect()
    };

    // Les sections des utilisateurs ne sont pas dans le fichier : elles passent sur le premier tableau importé.
    let mut old_boards = Vec::new();
    if mode == Mode::Replace {
        old_boards = tx
            .prepare("SELECT id FROM boards")?
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<_, _>>()?;
        tx.execute("DELETE FROM sections WHERE owner_id IS NULL", [])?;
        if let Some(mut a) = appearance {
            for image in [&mut a.logo, &mut a.wallpaper] {
                let id = image.as_deref().and_then(|i| uploads.get(i.strip_prefix("upload:")?));
                *image = id.map(|id| format!("upload:{id}"));
            }
            if a.background == "image" && a.wallpaper.is_none() {
                a.background = Appearance::default().background;
            }
            dashboard::save_appearance(tx, &a)?;
        }
    }
    let first_position: i64 = tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM boards", [], |r| r.get(0))?;
    for (board_position, board) in (first_position..).zip(file.boards) {
        let path = board.name.trim().to_owned();
        let name = dashboard::board_name(&board.name).map_err(|e| e.at(&path))?;
        if !dashboard::valid_columns(board.columns) {
            return Err(ApiError::invalid("layout_invalid", "Disposition invalide.")
                .at(&path)
                .into());
        }
        tx.execute(
            "INSERT INTO boards (name, position, columns) VALUES (?1, ?2, ?3)",
            params![name, board_position, board.columns],
        )?;
        let board_id = tx.last_insert_rowid();
        set_access(tx, "board", board_id, &board.visibility, group_ids(&board.groups)).map_err(|e| e.at(&path))?;
        summary.boards += 1;

        for (section_position, section) in (0i64..).zip(board.sections) {
            let path = match section.name.trim() {
                "" => path.clone(),
                name => format!("{path} › {name}"),
            };
            let name = dashboard::section_name(&section.name).map_err(|e| e.at(&path))?;
            tx.execute(
                "INSERT INTO sections (board_id, name, position) VALUES (?1, ?2, ?3)",
                params![board_id, name, section_position],
            )?;
            let section_id = tx.last_insert_rowid();
            set_access(
                tx,
                "section",
                section_id,
                &section.visibility,
                group_ids(&section.groups),
            )
            .map_err(|e| e.at(&path))?;
            summary.sections += 1;

            for tile in section.tiles {
                let path = format!("{path} › {}", tile.name.trim());
                let groups = group_ids(&tile.groups);
                if import_tile(tx, catalog, secrets, section_id, tile, groups, &uploads).map_err(|e| e.at(&path))? {
                    summary.keys_needed += 1;
                }
                summary.tiles += 1;
            }
        }
    }
    if mode == Mode::Replace {
        let first: Option<i64> = tx
            .query_row(
                "SELECT id FROM boards WHERE position >= ?1 ORDER BY position, id LIMIT 1",
                [first_position],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(board) = first {
            let after: i64 = tx.query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM sections WHERE board_id = ?1",
                [board],
                |r| r.get(0),
            )?;
            tx.execute(
                "UPDATE sections SET board_id = ?1, position = position + ?2 WHERE owner_id IS NOT NULL",
                params![board, after],
            )?;
        }
        for board in old_boards {
            tx.execute("DELETE FROM boards WHERE id = ?1", [board])?;
        }
    }
    Ok(summary)
}

fn set_access(
    tx: &Transaction,
    kind: &'static str,
    id: i64,
    visibility: &str,
    groups: Vec<i64>,
) -> Result<(), Failure> {
    let access = dashboard::validate_access(visibility, groups)?;
    dashboard::apply_access(tx, kind, id, access)??;
    Ok(())
}

/// Renvoie vrai si la connexion à l'app attend sa clé.
fn import_tile(
    tx: &Transaction,
    catalog: &Catalog,
    secrets: &Secrets,
    section_id: i64,
    tile: TileFile,
    groups: Vec<i64>,
    uploads: &HashMap<String, String>,
) -> Result<bool, Failure> {
    if !dashboard::valid_cell(tile.x, tile.y, tile.width, tile.height, tile.icon_slot) {
        return Err(ApiError::invalid("layout_invalid", "Disposition invalide.").into());
    }
    let icon = match tile.icon.as_deref().and_then(|i| i.strip_prefix("upload:")) {
        Some(key) => uploads.get(key).map(|id| format!("upload:{id}")).or(tile.icon),
        None => tile.icon,
    };
    let favorites = tile
        .integration
        .as_ref()
        .map(|i| i.favorites.clone())
        .unwrap_or_default();
    let app = tile.app.as_deref().and_then(|id| catalog.get(id));
    let request = TileRequest {
        section_id,
        name: tile.name,
        url: tile.url,
        description: tile.description,
        app_id: tile.app.clone(),
        icon,
        new_tab: tile.new_tab,
        visibility: Some(tile.visibility),
        groups,
        status: tile.status,
        probe_url: tile.probe_url,
        integration: tile.integration.map(|i| IntegrationRequest {
            fields: i.fields.into_iter().collect(),
            widgets: i.widgets,
            actions: i.actions,
            self_signed: i.self_signed,
            forget: Vec::new(),
        }),
    };
    let valid = dashboard::validate_tile(request, catalog)?;
    let id = dashboard::insert_tile(tx, secrets, valid, true)??;
    tx.execute(
        "UPDATE tiles SET width = ?1, height = ?2, x = ?3, y = ?4, icon_slot = ?5 WHERE id = ?6",
        params![tile.width, tile.height, tile.x, tile.y, tile.icon_slot, id],
    )?;
    if let Some(app) = app
        && !favorites.is_empty()
    {
        let favorites = valid_favorites(app, favorites)?;
        let json = serde_json::to_string(&favorites).map_err(|e| DbError::Task(e.to_string()))?;
        tx.execute(
            "UPDATE integrations SET favorites = ?1 WHERE tile_id = ?2",
            params![json, id],
        )?;
    }
    let missing: Option<bool> = tx
        .query_row(
            "SELECT length(secret) = 0 FROM integrations WHERE tile_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(missing.unwrap_or(false))
}

impl Failure {
    fn at(self, at: &str) -> Self {
        match self {
            Self::Invalid(e) => Self::Invalid(e.at(at)),
            db => db,
        }
    }
}
