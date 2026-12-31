use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{FromRequestParts, Path, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::api::{AdminUser, ApiError, CurrentUser, JsonBody, Viewer};
use crate::app::AppState;
use crate::catalog::{self, Catalog};
use crate::db::{DbError, now_ms};
use crate::secrets::Secrets;
use crate::{feed, users};

const BOARD_NAME_MAX: usize = 40;
const SITE_NAME_MAX: usize = 40;
const VEIL_MAX: u8 = 90;
const SECTION_NAME_MAX: usize = 60;
const TILE_NAME_MAX: usize = 80;
const DESCRIPTION_MAX: usize = 200;
const URL_MAX: usize = 2048;
const FIELD_MAX: usize = 2000;
const TILE_SPAN_MAX: u8 = 6;
const GRID_X_MAX: u16 = 99;
const BOARD_COLUMNS_MAX: u8 = 24;
const GRID_Y_MAX: u16 = 9999;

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
        .route("/visibility/{kind}/{id}", put(set_visibility))
}

/// Qui regarde le tableau de bord : détermine ce qui est envoyé au navigateur.
#[derive(Clone)]
pub enum Audience {
    Admin,
    Member { user: i64, groups: HashSet<i64> },
    Guest,
}

/// Compte connecté qui modifie le tableau de bord : un administrateur partout, un utilisateur dans ses propres sections
/// et dans sa disposition.
pub struct Editor {
    user: i64,
    audience: Audience,
}

impl Editor {
    /// (compte, administrateur, public) : le public sert à renvoyer le tableau tel que ce compte le voit.
    fn split(self) -> (i64, bool, Audience) {
        let admin = matches!(self.audience, Audience::Admin);
        (self.user, admin, self.audience)
    }
}

impl FromRequestParts<AppState> for Editor {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let viewer = Viewer::from_request_parts(parts, state).await?;
        match viewer.user {
            Some(user) => Ok(Self {
                user: user.id,
                audience: viewer.audience,
            }),
            None => Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "Connectez-vous.",
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Access {
    pub visibility: String,
    pub groups: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct GroupRef {
    pub id: i64,
    pub name: String,
    /// Groupe personnel d'un compte : il porte son identifiant et disparaît avec lui.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub admins: bool,
}

#[derive(Debug, Serialize)]
pub struct Dashboard {
    pub boards: Vec<Board>,
    pub appearance: Appearance,
    /// Administrateurs seulement, comme les champs `access`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<GroupRef>>,
}

#[derive(Debug, Serialize)]
pub struct Board {
    pub id: i64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u8>,
    pub sections: Vec<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
}

#[derive(Debug, Serialize)]
pub struct Section {
    pub id: i64,
    pub name: String,
    pub tiles: Vec<Tile>,
    /// Celui qui regarde peut renommer la section, la supprimer, y ajouter et modifier des tuiles.
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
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
    pub status: bool,
    pub width: u8,
    pub height: Option<u8>,
    pub x: Option<u16>,
    pub y: Option<u16>,
    pub icon_slot: Option<u8>,
    /// Administrateurs seulement, comme `access` et `integration`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integration: Option<IntegrationView>,
}

/// Les champs secrets ne quittent jamais le serveur : l'interface sait seulement qu'ils sont enregistrés.
#[derive(Debug, Clone, Serialize)]
pub struct IntegrationView {
    pub fields: BTreeMap<String, String>,
    pub widgets: Vec<String>,
    pub actions: Vec<String>,
    pub favorites: Vec<String>,
    pub self_signed: bool,
    pub pinned: bool,
    /// Connexion importée sans ses clés : elles sont à saisir dans la tuile.
    pub missing_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub background: String,
    pub accent: Option<String>,
    pub tile_size: String,
    pub show_clock: bool,
    pub show_greeting: bool,
    pub show_resources: bool,
    /// Nom affiché à la place d'« Horizon ».
    pub name: Option<String>,
    /// Images envoyées, sous la forme `upload:<id>`.
    pub logo: Option<String>,
    pub wallpaper: Option<String>,
    /// Voile de la couleur du thème posé sur l'image de fond, en pourcentage.
    pub veil: u8,
}

impl Appearance {
    pub(crate) fn validated(mut self) -> Result<Self, ApiError> {
        self.name = self.name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        let name_ok = self
            .name
            .as_deref()
            .is_none_or(|n| n.chars().count() <= SITE_NAME_MAX && !n.chars().any(char::is_control));
        let image_ok = |image: &Option<String>| {
            let id = image.as_deref().map(|i| i.strip_prefix("upload:").unwrap_or_default());
            id.is_none_or(crate::icons::valid_upload_id)
        };
        let accent_ok = self
            .accent
            .as_deref()
            .is_none_or(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()));
        if !matches!(
            self.background.as_str(),
            "horizon" | "dawn" | "ocean" | "forest" | "plain" | "image"
        ) || !matches!(self.tile_size.as_str(), "small" | "medium" | "large")
            || !(accent_ok && name_ok && image_ok(&self.logo) && image_ok(&self.wallpaper))
            || (self.background == "image" && self.wallpaper.is_none())
            || self.veil > VEIL_MAX
        {
            return Err(ApiError::invalid(
                "appearance_invalid",
                "Réglages d'apparence invalides.",
            ));
        }
        Ok(self)
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            background: "horizon".to_owned(),
            accent: None,
            tile_size: "medium".to_owned(),
            show_clock: true,
            show_greeting: true,
            show_resources: false,
            name: None,
            logo: None,
            wallpaper: None,
            veil: 40,
        }
    }
}

async fn get_dashboard(viewer: Viewer, State(state): State<AppState>) -> Result<Json<Dashboard>, ApiError> {
    Ok(Json(state.db.call(move |conn| load(conn, &viewer.audience)).await?))
}

#[derive(Debug, Serialize)]
struct CatalogView {
    apps: Vec<catalog::App>,
    sites: Vec<catalog::Site>,
}

async fn get_catalog(_: CurrentUser, State(state): State<AppState>) -> Json<CatalogView> {
    Json(CatalogView {
        apps: state.catalog.apps().to_vec(),
        sites: state.catalog.sites().to_vec(),
    })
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
    mutate(&state, Audience::Admin, move |tx| {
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
    mutate(&state, Audience::Admin, move |tx| {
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
    mutate(&state, Audience::Admin, move |tx| {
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

/// Section d'un administrateur : partagée. Section d'un utilisateur : à lui, visible de son seul groupe personnel.
async fn create_section(
    editor: Editor,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<CreateSectionRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = section_name(&req.name)?;
    let (user, admin, audience) = editor.split();
    let groups = match &audience {
        Audience::Member { groups, .. } => groups.clone(),
        _ => HashSet::new(),
    };
    mutate(&state, audience, move |tx| {
        if !exists(tx, "SELECT 1 FROM boards WHERE id = ?1", req.board_id)? {
            return Ok(Err(not_found("board")));
        }
        if !admin && !board_allowed(tx, req.board_id, &groups)? {
            return Ok(Err(not_found("board")));
        }
        let owner = (!admin).then_some(user);
        tx.execute(
            "INSERT INTO sections (board_id, name, position, owner_id)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(position), -1) + 1 FROM sections WHERE board_id = ?1), ?3)",
            params![req.board_id, name, owner],
        )?;
        let id = tx.last_insert_rowid();
        match owner {
            Some(owner) => {
                let group = users::personal_group(tx, owner)?;
                apply_access(tx, "section", id, ("groups".to_owned(), vec![group]))
            }
            None => Ok(Ok(())),
        }
    })
    .await
}

async fn rename_section(
    editor: Editor,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<NameRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let name = section_name(&req.name)?;
    let (user, admin, audience) = editor.split();
    mutate(&state, audience, move |tx| {
        if let Err(e) = may_edit(tx, admin, user, id)? {
            return Ok(Err(e));
        }
        tx.execute("UPDATE sections SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(Ok(()))
    })
    .await
}

async fn delete_section(
    editor: Editor,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Dashboard>, ApiError> {
    let (user, admin, audience) = editor.split();
    mutate(&state, audience, move |tx| {
        if let Err(e) = may_edit(tx, admin, user, id)? {
            return Ok(Err(e));
        }
        tx.execute("DELETE FROM sections WHERE id = ?1", [id])?;
        Ok(Ok(()))
    })
    .await
}

/// Un administrateur modifie toutes les sections ; un utilisateur, seulement les siennes.
fn may_edit(tx: &Transaction, admin: bool, user: i64, section: i64) -> Result<Result<(), ApiError>, DbError> {
    let owner: Option<Option<i64>> = tx
        .query_row("SELECT owner_id FROM sections WHERE id = ?1", [section], |r| r.get(0))
        .optional()?;
    Ok(match owner {
        None => Err(not_found("section")),
        Some(_) if admin => Ok(()),
        Some(Some(owner)) if owner == user => Ok(()),
        Some(_) => Err(shared_item()),
    })
}

fn shared_item() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "shared_item",
        "Cet élément est partagé : seul un administrateur peut le modifier.",
    )
}

fn board_allowed(tx: &Transaction, board: i64, groups: &HashSet<i64>) -> rusqlite::Result<bool> {
    let visibility: String = tx.query_row("SELECT visibility FROM boards WHERE id = ?1", [board], |r| r.get(0))?;
    Ok(visibility != "groups"
        || !ids(tx, "SELECT group_id FROM board_groups WHERE board_id = ?1", board)?.is_disjoint(groups))
}

#[derive(Debug, Deserialize)]
pub(crate) struct TileRequest {
    pub(crate) section_id: i64,
    pub(crate) name: String,
    pub(crate) url: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) app_id: Option<String>,
    #[serde(default)]
    pub(crate) icon: Option<String>,
    #[serde(default = "default_new_tab")]
    pub(crate) new_tab: bool,
    #[serde(default)]
    pub(crate) visibility: Option<String>,
    #[serde(default)]
    pub(crate) groups: Vec<i64>,
    /// Absent : activé pour une app du catalogue.
    #[serde(default)]
    pub(crate) status: Option<bool>,
    #[serde(default)]
    pub(crate) probe_url: Option<String>,
    /// Absent : la tuile n'interroge pas l'API de l'app (et une connexion existante est supprimée).
    #[serde(default)]
    pub(crate) integration: Option<IntegrationRequest>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct IntegrationRequest {
    /// Un champ secret laissé vide garde la valeur enregistrée.
    #[serde(default)]
    pub(crate) fields: HashMap<String, String>,
    #[serde(default)]
    pub(crate) widgets: Vec<String>,
    /// Actions activées ; toutes sont désactivées par défaut.
    #[serde(default)]
    pub(crate) actions: Vec<String>,
    #[serde(default)]
    pub(crate) self_signed: bool,
    /// Champs secrets facultatifs dont la valeur enregistrée est à effacer.
    #[serde(default)]
    pub(crate) forget: Vec<String>,
}

fn default_new_tab() -> bool {
    true
}

struct ValidIntegration {
    clear: BTreeMap<String, String>,
    secrets: BTreeMap<String, String>,
    secret_ids: Vec<(String, bool)>,
    forget: Vec<String>,
    widgets: Vec<String>,
    actions: Vec<String>,
    self_signed: bool,
}

/// Lie un chiffré à sa tuile : recopié ailleurs dans la base, il ne se déchiffre plus.
pub(crate) fn secret_context(tile_id: i64) -> String {
    format!("integration:{tile_id}")
}

pub(crate) struct ValidTile {
    section_id: i64,
    name: String,
    url: String,
    description: String,
    app_id: Option<String>,
    icon: Option<String>,
    new_tab: bool,
    access: Option<(String, Vec<i64>)>,
    status: bool,
    probe_url: Option<String>,
    integration: Option<ValidIntegration>,
}

impl ValidTile {
    /// Tuile d'un utilisateur : un simple lien. Statut, adresse interne et connexion à une API feraient appeler par le
    /// serveur des adresses choisies par quelqu'un qui n'est pas administrateur.
    fn link_only(self) -> Self {
        Self {
            status: false,
            probe_url: None,
            integration: None,
            access: None,
            ..self
        }
    }
}

fn valid_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    let ok = url.len() <= URL_MAX
        && reqwest::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host());
    ok.then(|| url.to_owned())
}

fn valid_field(field: &catalog::Field, value: &str) -> bool {
    let multiline = field.input.as_deref() == Some("multiline");
    let printable = |c: char| !c.is_control() || (multiline && matches!(c, '\n' | '\t'));
    value.chars().count() <= FIELD_MAX && value.chars().all(printable)
}

fn validate_integration(req: IntegrationRequest, app: Option<&catalog::App>) -> Result<ValidIntegration, ApiError> {
    let Some((app, api)) = app.and_then(|a| Some((a, a.api.as_ref()?))) else {
        return Err(ApiError::invalid(
            "integration_unavailable",
            "Cette application ne propose pas de données à afficher.",
        ));
    };
    let mut widgets: Vec<String> = Vec::new();
    for id in req.widgets {
        if !app.widgets.iter().any(|w| w.id == id) {
            return Err(ApiError::invalid(
                "widget_unknown",
                "Information inconnue pour cette application.",
            ));
        }
        if !widgets.contains(&id) {
            widgets.push(id);
        }
    }
    if widgets.is_empty() {
        return Err(ApiError::invalid(
            "widgets_required",
            "Choisissez au moins une information à afficher.",
        ));
    }
    let mut actions: Vec<String> = Vec::new();
    for id in req.actions {
        if !app.actions.iter().any(|a| a.id == id) {
            return Err(ApiError::invalid(
                "action_unknown",
                "Action inconnue pour cette application.",
            ));
        }
        if !actions.contains(&id) {
            actions.push(id);
        }
    }
    let (mut clear, mut secrets, mut secret_ids) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
    for field in &api.fields {
        let value = req
            .fields
            .get(&field.id)
            .map(|v| v.trim().replace("\r\n", "\n"))
            .unwrap_or_default();
        if !valid_field(field, &value) {
            return Err(ApiError::invalid("field_invalid", "Valeur de connexion invalide."));
        }
        if field.secret {
            secret_ids.push((field.id.clone(), field.optional));
            if !value.is_empty() {
                secrets.insert(field.id.clone(), value);
            }
        } else if !value.is_empty() {
            clear.insert(field.id.clone(), value);
        } else if !field.optional {
            return Err(ApiError::invalid(
                "field_required",
                "Renseignez tous les champs de connexion.",
            ));
        }
    }
    if app.is_feed() {
        feed::check(clear.get(feed::FIELD).map_or("", String::as_str))?;
    }
    Ok(ValidIntegration {
        clear,
        secrets,
        secret_ids,
        forget: req.forget,
        widgets,
        actions,
        self_signed: req.self_signed,
    })
}

/// `same_app` : les secrets déjà enregistrés ne sont repris que pour la même application. `imported` : une clé
/// obligatoire peut manquer (un export n'en contient pas), le chiffré reste alors vide jusqu'à sa saisie.
fn save_integration(
    tx: &Transaction,
    secrets: &Secrets,
    tile_id: i64,
    same_app: bool,
    imported: bool,
    integration: Option<ValidIntegration>,
) -> Result<Result<(), ApiError>, DbError> {
    let Some(integration) = integration else {
        tx.execute("DELETE FROM integrations WHERE tile_id = ?1", [tile_id])?;
        return Ok(Ok(()));
    };
    let context = secret_context(tile_id);
    let previous: Option<Vec<u8>> = if same_app {
        tx.query_row("SELECT secret FROM integrations WHERE tile_id = ?1", [tile_id], |r| {
            r.get(0)
        })
        .optional()?
    } else {
        None
    };
    let mut values: BTreeMap<String, String> = previous
        .and_then(|blob| secrets.open(&context, &blob))
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .unwrap_or_default();
    values.retain(|id, _| integration.secret_ids.iter().any(|(s, _)| s == id) && !integration.forget.contains(id));
    values.extend(integration.secrets);
    let missing = integration
        .secret_ids
        .iter()
        .any(|(id, optional)| !optional && !values.contains_key(id));
    let sealed = if missing && imported {
        Vec::new()
    } else if missing {
        return Ok(Err(ApiError::invalid(
            "field_required",
            "Renseignez tous les champs de connexion.",
        )));
    } else {
        let plain = serde_json::to_vec(&values).map_err(|e| DbError::Task(e.to_string()))?;
        match secrets.seal(&context, &plain) {
            Ok(sealed) => sealed,
            Err(e) => return Ok(Err(ApiError::internal(e))),
        }
    };
    let clear = serde_json::to_string(&integration.clear).map_err(|e| DbError::Task(e.to_string()))?;
    let widgets = serde_json::to_string(&integration.widgets).map_err(|e| DbError::Task(e.to_string()))?;
    let actions = serde_json::to_string(&integration.actions).map_err(|e| DbError::Task(e.to_string()))?;
    tx.execute(
        "INSERT INTO integrations (tile_id, fields, secret, widgets, actions, self_signed, tls_pin, updated_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)
         ON CONFLICT (tile_id) DO UPDATE SET fields = excluded.fields, secret = excluded.secret,
           widgets = excluded.widgets, actions = excluded.actions, self_signed = excluded.self_signed,
           tls_pin = NULL, updated_ms = MAX(excluded.updated_ms, integrations.updated_ms + 1)",
        params![
            tile_id,
            clear,
            sealed,
            widgets,
            actions,
            integration.self_signed,
            now_ms()
        ],
    )?;
    if !same_app {
        tx.execute("UPDATE integrations SET favorites = '[]' WHERE tile_id = ?1", [tile_id])?;
    }
    Ok(Ok(()))
}

pub(crate) fn validate_tile(req: TileRequest, catalog: &Catalog) -> Result<ValidTile, ApiError> {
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
    let url_error = || {
        ApiError::invalid(
            "url_invalid",
            "Adresse invalide : elle doit commencer par http:// ou https://.",
        )
    };
    let app_id = req.app_id.filter(|id| !id.is_empty());
    let app = match app_id.as_deref() {
        Some(id) => Some(
            catalog
                .get(id)
                .ok_or_else(|| ApiError::invalid("app_unknown", "Application inconnue du catalogue."))?,
        ),
        None => None,
    };
    let integration = req.integration.map(|i| validate_integration(i, app)).transpose()?;
    // Sans adresse, une tuile RSS ouvre le site de son premier flux.
    let feeds = integration.as_ref().filter(|_| app.is_some_and(|a| a.is_feed()));
    let site = feeds.and_then(|i| feed::site(i.clear.get(feed::FIELD)?));
    let url = match site.filter(|_| req.url.trim().is_empty()) {
        Some(site) => site,
        None => valid_url(&req.url).ok_or_else(url_error)?,
    };
    let probe_url = match req.probe_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(raw) => Some(valid_url(raw).ok_or_else(url_error)?),
        None => None,
    };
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
    let access = req.visibility.map(|v| validate_access(&v, req.groups)).transpose()?;
    Ok(ValidTile {
        section_id: req.section_id,
        name,
        url,
        description,
        status: req.status.unwrap_or(app_id.is_some()),
        app_id,
        icon,
        new_tab: req.new_tab,
        access,
        probe_url,
        integration,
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
    editor: Editor,
    State(state): State<AppState>,
    JsonBody(req): JsonBody<TileRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let (user, admin, audience) = editor.split();
    let mut t = validate_tile(req, &state.catalog)?;
    if !admin {
        t = t.link_only();
    }
    let secrets = Arc::clone(&state.secrets);
    mutate(&state, audience, move |tx| {
        if let Err(e) = may_edit(tx, admin, user, t.section_id)? {
            return Ok(Err(e));
        }
        Ok(insert_tile(tx, &secrets, t, false)?.map(|_| ()))
    })
    .await
}

pub(crate) fn insert_tile(
    tx: &Transaction,
    secrets: &Secrets,
    t: ValidTile,
    imported: bool,
) -> Result<Result<i64, ApiError>, DbError> {
    if !exists(tx, "SELECT 1 FROM sections WHERE id = ?1", t.section_id)? {
        return Ok(Err(not_found("section")));
    }
    if upload_missing(tx, t.icon.as_deref())? {
        return Ok(Err(ApiError::invalid("icon_invalid", "Icône introuvable.")));
    }
    tx.execute(
        "INSERT INTO tiles (section_id, position, name, url, description, app_id, icon, new_tab, status_check, probe_url)
         VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM tiles WHERE section_id = ?1), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![t.section_id, t.name, t.url, t.description, t.app_id, t.icon, t.new_tab, t.status, t.probe_url],
    )?;
    let id = tx.last_insert_rowid();
    if let Err(e) = save_integration(tx, secrets, id, false, imported, t.integration)? {
        return Ok(Err(e));
    }
    if let Some(access) = t.access
        && let Err(e) = apply_access(tx, "tile", id, access)?
    {
        return Ok(Err(e));
    }
    Ok(Ok(id))
}

async fn update_tile(
    editor: Editor,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    JsonBody(req): JsonBody<TileRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let (user, admin, audience) = editor.split();
    let mut t = validate_tile(req, &state.catalog)?;
    if !admin {
        t = t.link_only();
    }
    let secrets = Arc::clone(&state.secrets);
    mutate(&state, audience, move |tx| {
        let current: Option<(i64, Option<String>)> = tx
            .query_row("SELECT section_id, app_id FROM tiles WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((current_section, current_app)) = current else {
            return Ok(Err(not_found("tile")));
        };
        for section in [current_section, t.section_id] {
            if let Err(e) = may_edit(tx, admin, user, section)? {
                return Ok(Err(e));
            }
        }
        if !exists(tx, "SELECT 1 FROM sections WHERE id = ?1", t.section_id)? {
            return Ok(Err(not_found("section")));
        }
        if upload_missing(tx, t.icon.as_deref())? {
            return Ok(Err(ApiError::invalid("icon_invalid", "Icône introuvable.")));
        }
        tx.execute(
            "UPDATE tiles SET name = ?1, url = ?2, description = ?3, app_id = ?4, icon = ?5, new_tab = ?6,
             status_check = ?7, probe_url = ?8 WHERE id = ?9",
            params![
                t.name,
                t.url,
                t.description,
                t.app_id,
                t.icon,
                t.new_tab,
                t.status,
                t.probe_url,
                id
            ],
        )?;
        if let Err(e) = save_integration(tx, &secrets, id, current_app == t.app_id, false, t.integration)? {
            return Ok(Err(e));
        }
        if current_section != t.section_id {
            tx.execute(
                "UPDATE tiles SET section_id = ?1, x = NULL, y = NULL,
                 position = (SELECT COALESCE(MAX(position), -1) + 1 FROM tiles WHERE section_id = ?1) WHERE id = ?2",
                params![t.section_id, id],
            )?;
        }
        match t.access {
            Some(access) => apply_access(tx, "tile", id, access),
            None => Ok(Ok(())),
        }
    })
    .await
}

async fn delete_tile(
    editor: Editor,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Dashboard>, ApiError> {
    let (user, admin, audience) = editor.split();
    mutate(&state, audience, move |tx| {
        let section: Option<i64> = tx
            .query_row("SELECT section_id FROM tiles WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let Some(section) = section else {
            return Ok(Err(not_found("tile")));
        };
        if let Err(e) = may_edit(tx, admin, user, section)? {
            return Ok(Err(e));
        }
        tx.execute("DELETE FROM tiles WHERE id = ?1", [id])?;
        Ok(Ok(()))
    })
    .await
}

#[derive(Debug, Deserialize)]
struct LayoutRequest {
    sections: Vec<LayoutSection>,
    #[serde(default)]
    columns: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct LayoutSection {
    id: i64,
    tiles: Vec<LayoutTile>,
}

#[derive(Debug, Deserialize)]
struct LayoutTile {
    id: i64,
    x: Option<u16>,
    y: Option<u16>,
    width: u8,
    height: Option<u8>,
    #[serde(default)]
    icon_slot: Option<u8>,
}

impl LayoutTile {
    fn is_valid(&self) -> bool {
        valid_cell(self.x, self.y, self.width, self.height, self.icon_slot)
    }
}

/// Une icône garde la taille 1 × auto : c'est celle qu'elle retrouve quand on l'agrandit.
pub(crate) fn valid_cell(x: Option<u16>, y: Option<u16>, width: u8, height: Option<u8>, icon_slot: Option<u8>) -> bool {
    let span = 1..=TILE_SPAN_MAX;
    let placed = match (x, y) {
        (Some(x), Some(y)) => x <= GRID_X_MAX && y <= GRID_Y_MAX,
        (None, None) => true,
        _ => false,
    };
    let icon = icon_slot.is_none_or(|s| s < 4 && width == 1 && height.is_none());
    placed && icon && span.contains(&width) && height.is_none_or(|h| span.contains(&h))
}

pub(crate) fn valid_columns(columns: Option<u8>) -> bool {
    columns.is_none_or(|c| (1..=BOARD_COLUMNS_MAX).contains(&c))
}

/// Disposition complète d'un tableau : ordre des sections, case et taille des tuiles. Le client envoie tout ce qu'il
/// affiche : si cela ne correspond plus à la base (autre onglet, autre administrateur), rien n'est appliqué. Celle
/// d'un administrateur est la disposition partagée ; celle d'un utilisateur ne vaut que pour lui.
async fn set_layout(
    editor: Editor,
    State(state): State<AppState>,
    Path(board_id): Path<i64>,
    JsonBody(req): JsonBody<LayoutRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    if !valid_columns(req.columns) || !req.sections.iter().flat_map(|s| &s.tiles).all(LayoutTile::is_valid) {
        return Err(ApiError::invalid("layout_invalid", "Disposition invalide."));
    }
    let (user, admin, audience) = editor.split();
    if !admin {
        let mine = audience.clone();
        return mutate(&state, audience, move |tx| {
            save_own_layout(tx, user, &mine, board_id, &req)
        })
        .await;
    }
    mutate(&state, Audience::Admin, move |tx| {
        if !exists(tx, "SELECT 1 FROM boards WHERE id = ?1", board_id)? {
            return Ok(Err(not_found("board")));
        }
        if let Some(columns) = req.columns {
            tx.execute("UPDATE boards SET columns = ?1 WHERE id = ?2", params![columns, board_id])?;
        }
        let sections: HashSet<i64> = ids(tx, "SELECT id FROM sections WHERE board_id = ?1 AND owner_id IS NULL", board_id)?;
        let tiles: HashSet<i64> = ids(
            tx,
            "SELECT t.id FROM tiles t JOIN sections s ON s.id = t.section_id WHERE s.board_id = ?1 AND s.owner_id IS NULL",
            board_id,
        )?;
        if !same_items(&sections, &tiles, &req) {
            return Ok(Err(layout_outdated()));
        }
        for (section_pos, section) in (0i64..).zip(&req.sections) {
            tx.execute(
                "UPDATE sections SET position = ?1 WHERE id = ?2",
                params![section_pos, section.id],
            )?;
            for (tile_pos, tile) in (0i64..).zip(&section.tiles) {
                tx.execute(
                    "UPDATE tiles SET section_id = ?1, position = ?2, x = ?3, y = ?4, width = ?5, height = ?6, icon_slot = ?7
                     WHERE id = ?8",
                    params![section.id, tile_pos, tile.x, tile.y, tile.width, tile.height, tile.icon_slot, tile.id],
                )?;
            }
        }
        Ok(Ok(()))
    })
    .await
}

/// Les tuiles des sections partagées restent dans leur section ; les siennes passent d'une de ses sections à l'autre.
fn save_own_layout(
    tx: &Transaction,
    user: i64,
    audience: &Audience,
    board_id: i64,
    req: &LayoutRequest,
) -> Result<Result<(), ApiError>, DbError> {
    let Some(board) = load(tx, audience)?.boards.into_iter().find(|b| b.id == board_id) else {
        return Ok(Err(not_found("board")));
    };
    let home: HashMap<i64, i64> = board
        .sections
        .iter()
        .flat_map(|s| s.tiles.iter().map(move |t| (t.id, s.id)))
        .collect();
    let own: HashSet<i64> = board.sections.iter().filter(|s| s.editable).map(|s| s.id).collect();
    let sections: HashSet<i64> = board.sections.iter().map(|s| s.id).collect();
    if !same_items(&sections, &home.keys().copied().collect(), req) {
        return Ok(Err(layout_outdated()));
    }
    let moved_out = req.sections.iter().any(|s| {
        s.tiles
            .iter()
            .any(|t| home[&t.id] != s.id && !(own.contains(&home[&t.id]) && own.contains(&s.id)))
    });
    if moved_out {
        return Ok(Err(shared_item()));
    }
    if let Some(columns) = req.columns {
        tx.execute(
            "INSERT INTO user_board_layout (user_id, board_id, columns) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, board_id) DO UPDATE SET columns = excluded.columns",
            params![user, board_id, columns],
        )?;
    }
    for (section_pos, section) in (0i64..).zip(&req.sections) {
        tx.execute(
            "INSERT INTO user_section_layout (user_id, section_id, position) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, section_id) DO UPDATE SET position = excluded.position",
            params![user, section.id, section_pos],
        )?;
        for (tile_pos, t) in (0i64..).zip(&section.tiles) {
            if own.contains(&section.id) {
                tx.execute(
                    "UPDATE tiles SET section_id = ?1, position = ?2, x = ?3, y = ?4, width = ?5, height = ?6, icon_slot = ?7
                     WHERE id = ?8",
                    params![section.id, tile_pos, t.x, t.y, t.width, t.height, t.icon_slot, t.id],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO user_tile_layout (user_id, tile_id, x, y, width, height, icon_slot)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT (user_id, tile_id) DO UPDATE SET x = excluded.x, y = excluded.y, width = excluded.width,
                       height = excluded.height, icon_slot = excluded.icon_slot",
                    params![user, t.id, t.x, t.y, t.width, t.height, t.icon_slot],
                )?;
            }
        }
    }
    Ok(Ok(()))
}

fn same_items(sections: &HashSet<i64>, tiles: &HashSet<i64>, req: &LayoutRequest) -> bool {
    let wanted_sections: Vec<i64> = req.sections.iter().map(|s| s.id).collect();
    let wanted_tiles: Vec<i64> = req.sections.iter().flat_map(|s| s.tiles.iter().map(|t| t.id)).collect();
    let same = |current: &HashSet<i64>, wanted: &[i64]| {
        wanted.len() == current.len() && wanted.iter().copied().collect::<HashSet<_>>() == *current
    };
    same(sections, &wanted_sections) && same(tiles, &wanted_tiles)
}

fn layout_outdated() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "layout_outdated",
        "Le tableau a changé entre-temps : rechargez la page.",
    )
}

async fn set_appearance(
    _: AdminUser,
    State(state): State<AppState>,
    JsonBody(a): JsonBody<Appearance>,
) -> Result<Json<Dashboard>, ApiError> {
    let a = a.validated()?;
    mutate(&state, Audience::Admin, move |tx| {
        for image in [&a.logo, &a.wallpaper] {
            if upload_missing(tx, image.as_deref())? {
                return Ok(Err(ApiError::invalid("icon_invalid", "Image introuvable.")));
            }
        }
        save_appearance(tx, &a)?;
        Ok(Ok(()))
    })
    .await
}

pub(crate) fn load_appearance(conn: &Connection) -> rusqlite::Result<Appearance> {
    let json: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = 'appearance'", [], |r| r.get(0))
        .optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

/// Une image remplacée disparaît de la base, sauf si une tuile s'en sert : un fond pèse autant que mille icônes.
pub(crate) fn save_appearance(tx: &Transaction, a: &Appearance) -> Result<(), DbError> {
    let before = load_appearance(tx)?;
    for old in [before.logo, before.wallpaper].into_iter().flatten() {
        if a.logo.as_ref() != Some(&old) && a.wallpaper.as_ref() != Some(&old) {
            tx.execute(
                "DELETE FROM icons WHERE 'upload:' || id = ?1 AND NOT EXISTS (SELECT 1 FROM tiles WHERE icon = ?1)",
                [old],
            )?;
        }
    }
    let json = serde_json::to_string(a).map_err(|e| DbError::Task(e.to_string()))?;
    tx.execute(
        "INSERT INTO settings (key, value) VALUES ('appearance', ?1)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [json],
    )?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct AccessRequest {
    visibility: String,
    #[serde(default)]
    groups: Vec<i64>,
}

async fn set_visibility(
    _: AdminUser,
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, i64)>,
    JsonBody(req): JsonBody<AccessRequest>,
) -> Result<Json<Dashboard>, ApiError> {
    let kind = match kind.as_str() {
        "board" => "board",
        "section" => "section",
        "tile" => "tile",
        _ => {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Élément introuvable.",
            ));
        }
    };
    let access = validate_access(&req.visibility, req.groups)?;
    mutate(&state, Audience::Admin, move |tx| {
        let sql = format!("SELECT 1 FROM {kind}s WHERE id = ?1");
        if !exists(tx, &sql, id)? {
            return Ok(Err(not_found(kind)));
        }
        apply_access(tx, kind, id, access)
    })
    .await
}

pub(crate) fn validate_access(visibility: &str, mut groups: Vec<i64>) -> Result<(String, Vec<i64>), ApiError> {
    match visibility {
        "everyone" | "public" => Ok((visibility.to_owned(), Vec::new())),
        "groups" if !groups.is_empty() => {
            groups.sort_unstable();
            groups.dedup();
            Ok(("groups".to_owned(), groups))
        }
        "groups" => Err(ApiError::invalid("groups_required", "Choisissez au moins un groupe.")),
        _ => Err(ApiError::invalid("visibility_invalid", "Visibilité invalide.")),
    }
}

/// `kind` vient toujours d'une liste fermée (board, section, tile) : il peut composer le nom de la table.
pub(crate) fn apply_access(
    tx: &Transaction,
    kind: &'static str,
    id: i64,
    (visibility, groups): (String, Vec<i64>),
) -> Result<Result<(), ApiError>, DbError> {
    for group in &groups {
        if !exists(tx, "SELECT 1 FROM user_groups WHERE id = ?1", *group)? {
            return Ok(Err(ApiError::invalid("group_unknown", "Groupe introuvable.")));
        }
    }
    tx.execute(
        &format!("UPDATE {kind}s SET visibility = ?1 WHERE id = ?2"),
        params![visibility, id],
    )?;
    tx.execute(&format!("DELETE FROM {kind}_groups WHERE {kind}_id = ?1"), [id])?;
    for group in groups {
        tx.execute(
            &format!("INSERT INTO {kind}_groups ({kind}_id, group_id) VALUES (?1, ?2)"),
            params![id, group],
        )?;
    }
    Ok(Ok(()))
}

/// Applique une modification puis renvoie le tableau de bord complet : l'interface remplace son état d'un bloc.
async fn mutate<F>(state: &AppState, audience: Audience, f: F) -> Result<Json<Dashboard>, ApiError>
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
            let dashboard = load(&tx, &audience)?;
            tx.commit()?;
            Ok(Ok(dashboard))
        })
        .await??;
    Ok(Json(dashboard))
}

pub(crate) fn load(conn: &Connection, audience: &Audience) -> Result<Dashboard, DbError> {
    let groups_of = |kind: &str| -> Result<HashMap<i64, Vec<i64>>, DbError> {
        let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
        let sql = format!("SELECT {kind}_id, group_id FROM {kind}_groups ORDER BY group_id");
        for row in conn
            .prepare(&sql)?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        {
            let (item, group) = row?;
            map.entry(item).or_default().push(group);
        }
        Ok(map)
    };
    let (board_groups, section_groups, tile_groups) = (groups_of("board")?, groups_of("section")?, groups_of("tile")?);
    let access = |visibility: String, map: &HashMap<i64, Vec<i64>>, id: i64| {
        Some(Access {
            visibility,
            groups: map.get(&id).cloned().unwrap_or_default(),
        })
    };
    let me = match audience {
        Audience::Member { user, .. } => Some(*user),
        _ => None,
    };

    let mut boards: Vec<Board> = conn
        .prepare("SELECT id, name, visibility, columns FROM boards ORDER BY position, id")?
        .query_map([], |r| {
            let id = r.get(0)?;
            Ok(Board {
                id,
                name: r.get(1)?,
                columns: r.get(3)?,
                sections: Vec::new(),
                access: access(r.get(2)?, &board_groups, id),
            })
        })?
        .collect::<Result<_, _>>()?;
    // (tableau, rang, propriétaire, section)
    let mut sections: Vec<(i64, i64, Option<i64>, Section)> = conn
        .prepare("SELECT board_id, id, name, visibility, owner_id, position FROM sections ORDER BY position, id")?
        .query_map([], |r| {
            let id = r.get(1)?;
            let owner: Option<i64> = r.get(4)?;
            Ok((
                r.get(0)?,
                r.get(5)?,
                owner,
                Section {
                    id,
                    name: r.get(2)?,
                    tiles: Vec::new(),
                    editable: match audience {
                        Audience::Admin => true,
                        Audience::Member { user, .. } => owner == Some(*user),
                        Audience::Guest => false,
                    },
                    access: access(r.get(3)?, &section_groups, id),
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    // Les sections des utilisateurs restent à eux : un administrateur ne les voit pas sur son tableau.
    if matches!(audience, Audience::Admin) {
        sections.retain(|(_, _, owner, _)| owner.is_none());
    }
    let mut tiles: Vec<(i64, Tile)> = conn
        .prepare(
            "SELECT section_id, id, name, url, description, app_id, icon, new_tab, visibility, status_check, probe_url,
                    width, height, x, y, icon_slot
             FROM tiles ORDER BY position, id",
        )?
        .query_map([], |r| {
            let id = r.get(1)?;
            Ok((
                r.get(0)?,
                Tile {
                    id,
                    name: r.get(2)?,
                    url: r.get(3)?,
                    description: r.get(4)?,
                    app_id: r.get(5)?,
                    icon: r.get(6)?,
                    new_tab: r.get(7)?,
                    status: r.get(9)?,
                    probe_url: r.get(10)?,
                    width: r.get(11)?,
                    height: r.get(12)?,
                    x: r.get(13)?,
                    y: r.get(14)?,
                    icon_slot: r.get(15)?,
                    access: access(r.get(8)?, &tile_groups, id),
                    integration: None,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;

    if let Some(user) = me {
        apply_own_layout(conn, user, &mut boards, &mut sections, &mut tiles)?;
    }

    if matches!(audience, Audience::Admin) {
        let mut integrations: HashMap<i64, IntegrationView> = conn
            .prepare(
                "SELECT tile_id, fields, widgets, self_signed, tls_pin IS NOT NULL, actions, favorites, length(secret) = 0
                 FROM integrations",
            )?
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    IntegrationView {
                        fields: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default(),
                        widgets: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
                        actions: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                        favorites: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                        self_signed: r.get(3)?,
                        pinned: r.get(4)?,
                        missing_secret: r.get(7)?,
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;
        for (_, tile) in &mut tiles {
            tile.integration = integrations.remove(&tile.id);
        }
    }
    for (section_id, tile) in tiles {
        if let Some((_, _, _, s)) = sections.iter_mut().find(|(_, _, _, s)| s.id == section_id) {
            s.tiles.push(tile);
        }
    }
    for (board_id, _, _, section) in sections {
        if let Some(b) = boards.iter_mut().find(|b| b.id == board_id) {
            b.sections.push(section);
        }
    }
    let appearance = load_appearance(conn)?;

    if matches!(audience, Audience::Admin) {
        let groups = conn
            .prepare(
                "SELECT id, name, owner_id IS NOT NULL, admins FROM user_groups
                 ORDER BY admins DESC, owner_id IS NOT NULL, name COLLATE NOCASE",
            )?
            .query_map([], |r| {
                Ok(GroupRef {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    personal: r.get(2)?,
                    admins: r.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        return Ok(Dashboard {
            boards,
            appearance,
            groups: Some(groups),
        });
    }

    // Un utilisateur garde ses sections vides, et au moins un tableau où en créer.
    let mut fallback = None;
    for board in &mut boards {
        let board_access = board.access.take();
        if fallback.is_none() && me.is_some() && allowed(audience, [&board_access, &None, &None]) {
            fallback = Some(board.id);
        }
        board.sections.retain_mut(|section| {
            let section_access = section.access.take();
            section.tiles.retain_mut(|tile| {
                tile.probe_url = None;
                let tile_access = tile.access.take();
                allowed(audience, [&board_access, &section_access, &tile_access])
            });
            !section.tiles.is_empty()
                || (section.editable && allowed(audience, [&board_access, &section_access, &None]))
        });
    }
    let fallback = fallback.filter(|_| boards.iter().all(|b| b.sections.is_empty()));
    boards.retain(|b| !b.sections.is_empty() || Some(b.id) == fallback);
    Ok(Dashboard {
        boards,
        appearance,
        groups: None,
    })
}

/// Disposition propre à l'utilisateur : colonnes, ordre des sections, cases des tuiles qu'il ne possède pas. Celles
/// de ses propres sections sont dans `tiles` : c'est la disposition que voient les autres membres de son groupe.
fn apply_own_layout(
    conn: &Connection,
    user: i64,
    boards: &mut [Board],
    sections: &mut [(i64, i64, Option<i64>, Section)],
    tiles: &mut [(i64, Tile)],
) -> Result<(), DbError> {
    let columns: HashMap<i64, Option<u8>> = conn
        .prepare("SELECT board_id, columns FROM user_board_layout WHERE user_id = ?1")?
        .query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for board in boards {
        if let Some(c) = columns.get(&board.id) {
            board.columns = *c;
        }
    }
    let order: HashMap<i64, i64> = conn
        .prepare("SELECT section_id, position FROM user_section_layout WHERE user_id = ?1")?
        .query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (_, position, _, section) in sections.iter_mut() {
        if let Some(p) = order.get(&section.id) {
            *position = *p;
        }
    }
    sections.sort_by_key(|(_, position, _, _)| *position);
    let own: HashSet<i64> = sections
        .iter()
        .filter(|(_, _, owner, _)| *owner == Some(user))
        .map(|(_, _, _, s)| s.id)
        .collect();
    type Cell = (Option<u16>, Option<u16>, u8, Option<u8>, Option<u8>);
    let cells: HashMap<i64, Cell> = conn
        .prepare("SELECT tile_id, x, y, width, height, icon_slot FROM user_tile_layout WHERE user_id = ?1")?
        .query_map([user], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
        })?
        .collect::<Result<_, _>>()?;
    for (section_id, tile) in tiles {
        if !own.contains(section_id)
            && let Some(&(x, y, width, height, icon_slot)) = cells.get(&tile.id)
        {
            (tile.x, tile.y, tile.width, tile.height, tile.icon_slot) = (x, y, width, height, icon_slot);
        }
    }
    Ok(())
}

/// Un niveau « groups » restreint tout ce qu'il contient ; un visiteur ne voit que ce qu'un niveau a rendu public.
fn allowed(audience: &Audience, levels: [&Option<Access>; 3]) -> bool {
    let levels = levels.iter().filter_map(|a| a.as_ref());
    match audience {
        Audience::Admin => true,
        Audience::Member { groups, .. } => levels
            .into_iter()
            .all(|a| a.visibility != "groups" || a.groups.iter().any(|g| groups.contains(g))),
        Audience::Guest => {
            let levels: Vec<&Access> = levels.collect();
            levels.iter().all(|a| a.visibility != "groups") && levels.iter().any(|a| a.visibility == "public")
        }
    }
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

pub(crate) fn board_name(raw: &str) -> Result<String, ApiError> {
    clean(raw, BOARD_NAME_MAX, true).ok_or_else(|| {
        ApiError::invalid(
            "board_name_invalid",
            format!("Le nom du tableau doit faire entre 1 et {BOARD_NAME_MAX} caractères."),
        )
    })
}

pub(crate) fn section_name(raw: &str) -> Result<String, ApiError> {
    clean(raw, SECTION_NAME_MAX, false).ok_or_else(|| {
        ApiError::invalid(
            "section_name_invalid",
            format!("Le nom de la section doit faire au plus {SECTION_NAME_MAX} caractères."),
        )
    })
}
