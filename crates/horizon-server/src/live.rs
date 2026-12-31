//! Données vivantes du tableau de bord : statut des apps, widgets, météo, ressources du serveur. Rien n'est
//! interrogé en tâche de fond : le serveur rafraîchit ce qui a vieilli quand un navigateur le demande, et une seule
//! fois pour tous les navigateurs ouverts.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::{Method, header};
use axum::routing::get;
use axum::{Json, Router};
use reqwest::{Client, RequestBuilder, Url};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::actions::{self, Item, Kind, Toggle};
use crate::api::{ApiError, Viewer};
use crate::app::AppState;
use crate::catalog::{Api, Catalog, Refresh};
use crate::dashboard::{self, Appearance, Audience};
use crate::db::DbError;
use crate::feed;
use crate::net::{self, Pin, Trust};
use crate::rpc::Rpc;
use crate::system::{Resources, Sampler};
use crate::weather::{self, Place, Weather};
use crate::widgets::{self, Ctx, Request, Row, Stat};

const STATUS_TTL: Duration = Duration::from_secs(25);
/// Rythme des appels de la page sans widget rapide affiché.
const POLL: Duration = Duration::from_secs(30);
/// Marge sous le rythme d'un widget : la page revient à intervalle fixe, et la lecture précédente a pu finir un peu
/// après le début de son passage.
const EARLY: Duration = Duration::from_secs(3);
const WEATHER_TTL: Duration = Duration::from_secs(15 * 60);
const WEATHER_RETRY: Duration = Duration::from_secs(120);
const FORGET_AFTER: Duration = Duration::from_secs(3600);
const STATUS_TIMEOUT: Duration = Duration::from_secs(6);
pub(crate) const API_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_SMALL_BODY: usize = 64 * 1024;
const MAX_IMAGE: usize = 2 * 1024 * 1024;
const COMMAND_INTERVAL: Duration = Duration::from_secs(5 * 60);
const PARALLEL: usize = 8;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/live", get(live))
        .route("/weather/places", get(weather::search))
}

pub struct Live {
    status_client: Option<Client>,
    api_client: Option<Client>,
    statuses: Mutex<HashMap<i64, Cached<Status>>>,
    widgets: Mutex<HashMap<i64, TileCache>>,
    /// Jetons de session (Pi-hole, Nginx Proxy Manager, Deluge) et anti-CSRF (Transmission) réutilisés : certaines
    /// apps limitent le nombre de sessions.
    sessions: Mutex<HashMap<i64, (String, String, Instant)>>,
    refresh: tokio::sync::Mutex<()>,
    /// Chaque compte choisit son lieu : une entrée par lieu demandé.
    weather: Mutex<HashMap<String, WeatherCache>>,
    system: Sampler,
    /// Tuiles dont une action est en cours : une seule à la fois par app.
    busy: Mutex<HashSet<i64>>,
    /// Dernière commande réussie par tuile : une recherche ou un test de débit relancé en boucle sature l'app.
    commands: Mutex<HashMap<(i64, String), Instant>>,
}

struct Cached<T> {
    key: String,
    at: Instant,
    value: T,
}

/// Données d'une tuile : chaque widget a sa propre heure de lecture et son rythme.
struct TileCache {
    key: String,
    /// Faux après un refus d'identifiants : l'app n'est plus interrogée avant la prochaine modification de la tuile,
    /// pour ne pas déclencher ses bannissements (qBittorrent, Home Assistant…).
    retry: bool,
    seen: Instant,
    widgets: HashMap<String, (Instant, WidgetLive)>,
    /// Interrupteurs et éléments épinglés, lus au rythme normal.
    actions: Option<(Instant, ActionState)>,
}

fn expired(at: Instant, every: Duration, now: Instant) -> bool {
    now.saturating_duration_since(at) + EARLY >= every
}

impl TileCache {
    fn new(key: String, now: Instant) -> Self {
        Self {
            key,
            retry: true,
            seen: now,
            widgets: HashMap::new(),
            actions: None,
        }
    }

    /// Widgets à relire : jamais lus, ou plus vieux que leur rythme. Un widget en erreur est retenté au rythme normal :
    /// ni plus vite (app injoignable), ni plus lentement (un widget lent revient avec l'app).
    fn due(&self, widgets: &[String], pace: impl Fn(&str) -> Refresh, now: Instant) -> Vec<String> {
        widgets
            .iter()
            .filter(|w| match self.widgets.get(*w) {
                None => true,
                Some((at, live)) => {
                    let pace = if live.error.is_some() { Refresh::Normal } else { pace(w) };
                    expired(*at, pace.every(), now)
                }
            })
            .cloned()
            .collect()
    }

    fn actions_due(&self, now: Instant) -> bool {
        self.actions
            .as_ref()
            .is_none_or(|(at, _)| expired(*at, Refresh::Normal.every(), now))
    }
}

fn cached<'a>(cache: &'a HashMap<i64, TileCache>, t: &'a Target) -> Option<(&'a Integration, Option<&'a TileCache>)> {
    let i = t.integration.as_ref()?;
    Some((i, cache.get(&t.id).filter(|c| c.key == i.key)))
}

fn pace(catalog: &Catalog, app: &str, widget: &str) -> Refresh {
    catalog
        .get(app)
        .and_then(|a| a.widgets.iter().find(|w| w.id == widget))
        .map_or(Refresh::Normal, |w| w.refresh)
}

struct WeatherCache {
    fetched: Option<(Instant, Weather)>,
    tried: Instant,
}

impl Default for Live {
    fn default() -> Self {
        let client = |trust, timeout| {
            net::app_client(trust, timeout)
                .inspect_err(|e| tracing::warn!("Client HTTP indisponible : {e}"))
                .ok()
        };
        Self {
            status_client: client(Trust::Any, STATUS_TIMEOUT),
            api_client: client(Trust::Public, API_TIMEOUT),
            statuses: Mutex::default(),
            widgets: Mutex::default(),
            sessions: Mutex::default(),
            refresh: tokio::sync::Mutex::default(),
            weather: Mutex::default(),
            system: Sampler::default(),
            busy: Mutex::default(),
            commands: Mutex::default(),
        }
    }
}

impl Live {
    pub(crate) fn api_client(&self) -> Option<Client> {
        self.api_client.clone()
    }

    /// Après une action, la tuile est relue à la prochaine demande.
    pub(crate) fn forget(&self, tile: i64) {
        lock(&self.widgets).remove(&tile);
    }

    /// Après un import, les identifiants de tuiles peuvent désigner d'autres apps.
    pub(crate) fn forget_all(&self) {
        lock(&self.statuses).clear();
        lock(&self.widgets).clear();
        lock(&self.sessions).clear();
    }

    /// Chemin d'une affiche chez l'application, d'après sa clé. Seules celles des dernières données lues existent :
    /// le navigateur ne peut pas en demander une autre.
    pub(crate) fn poster(&self, tile: i64, key: &str) -> Option<String> {
        let cache = lock(&self.widgets);
        let widgets = cache.get(&tile)?.widgets.values();
        let row = widgets
            .flat_map(|(_, w)| &w.rows)
            .find(|r| r.poster.as_deref() == Some(key))?;
        Some(row.poster_path.clone())
    }

    pub(crate) fn begin(&self, tile: i64) -> bool {
        lock(&self.busy).insert(tile)
    }

    pub(crate) fn end(&self, tile: i64) {
        lock(&self.busy).remove(&tile);
    }

    pub(crate) fn command_due(&self, tile: i64, action: &str) -> bool {
        lock(&self.commands)
            .get(&(tile, action.to_owned()))
            .is_none_or(|at| at.elapsed() >= COMMAND_INTERVAL)
    }

    pub(crate) fn command_ran(&self, tile: i64, action: &str) {
        lock(&self.commands).insert((tile, action.to_owned()), Instant::now());
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub(crate) error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) http: Option<u16>,
}

impl Problem {
    pub(crate) fn new(error: &'static str) -> Self {
        Self { error, http: None }
    }

    /// Les erreurs propres à un endpoint n'empêchent pas d'interroger les autres widgets de l'app.
    fn stops_all(&self) -> bool {
        !matches!(self.error, "not_found" | "http_error" | "bad_response" | "too_large")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WidgetLive {
    id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stats: Vec<Stat>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rows: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Problem>,
}

impl WidgetLive {
    fn failed(id: &str, problem: Problem) -> Self {
        Self {
            id: id.to_owned(),
            stats: Vec::new(),
            rows: Vec::new(),
            error: Some(problem),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Favorite {
    list: String,
    item: Item,
}

#[derive(Debug, Clone, Default)]
struct ActionState {
    toggles: Vec<Toggle>,
    favorites: Vec<Favorite>,
}

/// `toggles` et `favorites` portent des actions : administrateurs seulement.
#[derive(Debug, Serialize)]
struct TileLive {
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    widgets: Option<Vec<WidgetLive>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    toggles: Option<Vec<Toggle>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    favorites: Option<Vec<Favorite>>,
}

#[derive(Debug, Serialize)]
struct LiveView {
    tiles: HashMap<i64, TileLive>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resources: Option<Resources>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weather: Option<Weather>,
    /// Délai avant le prochain appel utile de la page.
    next_ms: u64,
}

struct Target {
    id: i64,
    probe: Option<(Url, Option<String>)>,
    integration: Option<Integration>,
}

struct Integration {
    app_id: String,
    root: Url,
    fields: HashMap<String, String>,
    secret: Vec<u8>,
    widgets: Vec<String>,
    actions: Vec<String>,
    favorites: Vec<String>,
    self_signed: bool,
    pin: Option<String>,
    updated_ms: i64,
    key: String,
}

/// Clé de cache et de session d'une connexion : change dès que la tuile est enregistrée.
pub(crate) fn integration_key(updated_ms: i64, root: &Url) -> String {
    format!("{updated_ms}|{root}")
}

/// Racine de l'app : l'adresse sans le chemin d'accès du catalogue (`/admin/` pour Pi-hole, `/web` pour Plex), pour
/// qu'une app servie sous un sous-chemin garde son préfixe.
pub fn app_root(address: &str, access_path: Option<&str>) -> Option<Url> {
    let mut url = Url::parse(address).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    if let Some(access) = access_path.map(|p| p.trim_end_matches('/')).filter(|p| !p.is_empty()) {
        let path = format!("{}/", url.path().trim_end_matches('/'));
        if let Some(i) = path.find(&format!("{access}/")) {
            let root = path[..i].to_owned();
            url.set_path(&root);
        }
    }
    Some(url)
}

/// Racine de l'API : celle de l'app, sauf pour un service en ligne qui sert son API sur un autre domaine.
pub fn api_root(api: Option<&Api>, root: Url) -> Url {
    let Some(public) = api.and_then(|a| a.public.as_ref()) else {
        return root;
    };
    let host = root.host_str().map(|h| h.strip_prefix("www.").unwrap_or(h));
    match Url::parse(&public.url) {
        Ok(url) if host == Some(public.host.as_str()) => url,
        _ => root,
    }
}

pub fn join(root: &Url, path: &str) -> Option<Url> {
    Url::parse(&format!("{}{path}", root.as_str().trim_end_matches('/'))).ok()
}

async fn live(viewer: Viewer, State(state): State<AppState>) -> Result<Json<LiveView>, ApiError> {
    let catalog = Arc::clone(&state.catalog);
    let place = viewer.user.as_ref().and_then(|u| u.prefs.weather.clone());
    let admin = matches!(viewer.audience, Audience::Admin);
    let audience = viewer.audience;
    let (targets, appearance) = state.db.call(move |conn| targets(conn, &audience, &catalog)).await?;
    let live = Arc::clone(&state.live);
    let weather = {
        let _guard = live.refresh.lock().await;
        refresh(&state, &targets).await;
        match &place {
            Some(place) => live.weather(state.http.as_ref(), place).await,
            None => None,
        }
    };
    let resources = if appearance.show_resources {
        Some(live.system.snapshot(&state.config.data_dir).await)
    } else {
        None
    };

    let statuses = lock(&live.statuses);
    let cache = lock(&live.widgets);
    let tile_cache = |t| cached(&cache, t);
    let fast = targets.iter().filter_map(tile_cache).any(|(i, c)| {
        c.is_none_or(|c| c.retry)
            && i.widgets.iter().any(|w| {
                pace(&state.catalog, &i.app_id, w) == Refresh::Fast
                    && c.and_then(|c| c.widgets.get(w)).is_none_or(|(_, l)| l.error.is_none())
            })
    });
    let tiles = targets
        .iter()
        .filter_map(|t| {
            let status = t.probe.as_ref().and_then(|(url, _)| {
                statuses
                    .get(&t.id)
                    .filter(|c| c.key == url.as_str())
                    .map(|c| c.value.clone())
            });
            let (widgets, toggles, favorites) = match tile_cache(t) {
                Some((i, Some(c))) => {
                    let widgets = i
                        .widgets
                        .iter()
                        .filter_map(|w| c.widgets.get(w).map(|(_, l)| l.clone()))
                        .collect();
                    let actions = c.actions.as_ref().map(|(_, a)| a).filter(|_| admin);
                    let toggles = actions.filter(|a| !a.toggles.is_empty()).map(|a| a.toggles.clone());
                    let favorites = actions.filter(|a| !a.favorites.is_empty()).map(|a| a.favorites.clone());
                    (Some(widgets), toggles, favorites)
                }
                _ => (None, None, None),
            };
            (status.is_some() || widgets.is_some()).then_some((
                t.id,
                TileLive {
                    status,
                    widgets,
                    toggles,
                    favorites,
                },
            ))
        })
        .collect();
    let next = if fast { Refresh::Fast.every() } else { POLL };
    Ok(Json(LiveView {
        tiles,
        resources,
        weather,
        next_ms: u64::try_from(next.as_millis()).unwrap_or(30_000),
    }))
}

fn targets(conn: &Connection, audience: &Audience, catalog: &Catalog) -> Result<(Vec<Target>, Appearance), DbError> {
    let dashboard = dashboard::load(conn, audience)?;
    let visible: HashSet<i64> = dashboard
        .boards
        .iter()
        .flat_map(|b| &b.sections)
        .flat_map(|s| &s.tiles)
        .map(|t| t.id)
        .collect();
    let mut stmt = conn.prepare(
        "SELECT t.id, t.url, t.app_id, t.status_check, t.probe_url,
                i.fields, i.secret, i.widgets, i.self_signed, i.tls_pin, i.updated_ms, i.actions, i.favorites
         FROM tiles t LEFT JOIN integrations i ON i.tile_id = t.id",
    )?;
    let mut rows = stmt.query([])?;
    let mut targets = Vec::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if !visible.contains(&id) {
            continue;
        }
        let url: String = r.get(1)?;
        let app = r.get::<_, Option<String>>(2)?.and_then(|a| catalog.get(&a));
        let address = r.get::<_, Option<String>>(4)?.unwrap_or(url);
        let root = app_root(&address, app.map(|a| a.access.path.as_str()));
        let probe = match (r.get::<_, bool>(3)?, &root) {
            (true, Some(root)) => match app {
                Some(app) => join(root, &app.health.path).map(|u| (u, app.health.maintenance.clone())),
                None => Url::parse(&address).ok().map(|u| (u, None)),
            },
            _ => None,
        };
        let integration = match (app, root, r.get::<_, Option<Vec<u8>>>(6)?) {
            (Some(app), Some(root), Some(secret)) => {
                let updated_ms: i64 = r.get(10)?;
                let root = api_root(app.api.as_ref(), root);
                Some(Integration {
                    app_id: app.id.clone(),
                    key: integration_key(updated_ms, &root),
                    root,
                    fields: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                    secret,
                    widgets: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                    actions: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
                    favorites: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
                    self_signed: r.get(8)?,
                    pin: r.get(9)?,
                    updated_ms,
                })
            }
            _ => None,
        };
        targets.push(Target { id, probe, integration });
    }
    Ok((targets, dashboard.appearance))
}

enum Done {
    Status(i64, String, Status),
    Widgets {
        id: i64,
        key: String,
        fresh: Vec<WidgetLive>,
        actions: Option<ActionState>,
        retry: bool,
        pin: Option<(i64, String)>,
    },
}

async fn refresh(state: &AppState, targets: &[Target]) {
    let live = &state.live;
    let started = Instant::now();
    let limit = Arc::new(Semaphore::new(PARALLEL));
    let mut jobs: JoinSet<Done> = JoinSet::new();
    let mut ready = Vec::new();
    {
        let statuses = lock(&live.statuses);
        for t in targets {
            let (Some((url, maintenance)), Some(client)) = (&t.probe, &live.status_client) else {
                continue;
            };
            let key = url.to_string();
            if statuses
                .get(&t.id)
                .is_some_and(|c| c.key == key && c.at.elapsed() < STATUS_TTL)
            {
                continue;
            }
            let (id, url, maintenance, client) = (t.id, url.clone(), maintenance.clone(), client.clone());
            let limit = Arc::clone(&limit);
            jobs.spawn(async move {
                let _permit = limit.acquire_owned().await;
                Done::Status(id, key, probe(&client, url, maintenance.as_deref()).await)
            });
        }
    }
    {
        let cache = lock(&live.widgets);
        for t in targets {
            let Some(i) = &t.integration else { continue };
            let cached = cache.get(&t.id).filter(|c| c.key == i.key);
            if cached.is_some_and(|c| !c.retry) {
                continue;
            }
            let has_actions = !i.actions.is_empty() || !i.favorites.is_empty();
            let (due, read_actions) = match cached {
                Some(c) => (
                    c.due(&i.widgets, |w| pace(&state.catalog, &i.app_id, w), started),
                    has_actions && c.actions_due(started),
                ),
                None => (i.widgets.clone(), has_actions),
            };
            if due.is_empty() && !read_actions {
                continue;
            }
            let secrets: Option<HashMap<String, String>> = state
                .secrets
                .open(&dashboard::secret_context(t.id), &i.secret)
                .and_then(|plain| serde_json::from_slice(&plain).ok());
            let Some(secrets) = secrets else {
                let problem = Problem::new(if i.secret.is_empty() {
                    "secret_missing"
                } else {
                    "secret_unreadable"
                });
                ready.push(Done::Widgets {
                    id: t.id,
                    key: i.key.clone(),
                    fresh: i
                        .widgets
                        .iter()
                        .map(|w| WidgetLive::failed(w, problem.clone()))
                        .collect(),
                    actions: None,
                    retry: false,
                    pin: None,
                });
                continue;
            };
            let mut fields = i.fields.clone();
            fields.extend(secrets);
            let job = Job {
                id: t.id,
                app_id: i.app_id.clone(),
                root: i.root.clone(),
                fields,
                widgets: i.widgets.clone(),
                due,
                actions_due: read_actions,
                actions: i.actions.clone(),
                favorites: i.favorites.clone(),
                self_signed: i.self_signed,
                pin: i.pin.clone(),
                updated_ms: i.updated_ms,
                key: i.key.clone(),
            };
            let (live, catalog, limit) = (Arc::clone(live), Arc::clone(&state.catalog), Arc::clone(&limit));
            let http = state.http.clone();
            jobs.spawn(async move {
                let _permit = limit.acquire_owned().await;
                if catalog.get(&job.app_id).is_some_and(|a| a.is_feed()) {
                    job.run_feed(http.as_ref()).await
                } else {
                    job.run(&live, &catalog).await
                }
            });
        }
    }
    while let Some(done) = jobs.join_next().await {
        match done {
            Ok(done) => ready.push(done),
            Err(e) => tracing::warn!("Rafraîchissement interrompu : {e}"),
        }
    }

    let mut pins = Vec::new();
    {
        let (mut statuses, mut cache) = (lock(&live.statuses), lock(&live.widgets));
        for done in ready {
            match done {
                Done::Status(id, key, value) => {
                    statuses.insert(
                        id,
                        Cached {
                            key,
                            at: started,
                            value,
                        },
                    );
                }
                Done::Widgets {
                    id,
                    key,
                    fresh,
                    actions,
                    retry,
                    pin,
                } => {
                    pins.extend(pin.map(|(updated_ms, pin)| (id, updated_ms, pin)));
                    let tile = cache
                        .entry(id)
                        .and_modify(|c| {
                            if c.key != key {
                                *c = TileCache::new(key.clone(), started);
                            }
                        })
                        .or_insert_with(|| TileCache::new(key, started));
                    tile.retry = retry;
                    tile.seen = started;
                    for widget in fresh {
                        tile.widgets.insert(widget.id.clone(), (started, widget));
                    }
                    if let Some(actions) = actions {
                        tile.actions = Some((started, actions));
                    }
                }
            }
        }
        statuses.retain(|_, c| c.at.elapsed() < FORGET_AFTER);
        cache.retain(|_, c| c.seen.elapsed() < FORGET_AFTER);
    }
    save_pins(state, pins).await;
}

/// Mémorise l'empreinte d'un certificat auto-signé vu au premier contact, si la tuile n'a pas changé entre-temps.
pub(crate) async fn save_pins(state: &AppState, pins: Vec<(i64, i64, String)>) {
    if !pins.is_empty() {
        let saved = state
            .db
            .call(move |conn| {
                for (id, updated_ms, pin) in pins {
                    conn.execute(
                        "UPDATE integrations SET tls_pin = ?1 WHERE tile_id = ?2 AND updated_ms = ?3 AND tls_pin IS NULL",
                        rusqlite::params![pin, id, updated_ms],
                    )?;
                }
                Ok(())
            })
            .await;
        if let Err(e) = saved {
            tracing::warn!("Empreinte de certificat non enregistrée : {e}");
        }
    }
}

async fn probe(client: &Client, url: Url, maintenance: Option<&str>) -> Status {
    let started = Instant::now();
    let response = match client.get(url).send().await {
        Ok(r) => r,
        Err(e) => {
            return Status {
                state: "down",
                ms: None,
                code: None,
                error: Some(net::failure(&e)),
            };
        }
    };
    let ms = u64::try_from(started.elapsed().as_millis()).ok();
    let code = response.status().as_u16();
    let in_maintenance = match maintenance {
        Some(field) => read(response, MAX_SMALL_BODY)
            .await
            .ok()
            .and_then(|body| serde_json::from_slice::<Value>(&body).ok())
            .is_some_and(|v| v[field] == true),
        None => false,
    };
    let state = if in_maintenance {
        "maintenance"
    } else if code >= 500 {
        "down"
    } else {
        "up"
    };
    Status {
        state,
        ms,
        code: Some(code),
        error: None,
    }
}

/// Navidrome (API Subsonic), Tautulli et les API JSON-RPC (Deluge, NZBGet) répondent 200 même en cas d'erreur,
/// clé refusée comprise : l'erreur est dans le corps.
fn envelope_error(value: &Value) -> Option<&'static str> {
    // L'interface web de Deluge n'est qu'un client du démon : déconnectée, elle répond sans aucun chiffre.
    if value.get("id").is_some() && value["result"]["connected"] == false {
        return Some("daemon_disconnected");
    }
    // SABnzbd répond 200 même à une clé refusée.
    if value["status"] == false
        && let Some(error) = value["error"].as_str()
    {
        let error = error.to_lowercase();
        return Some(if error.contains("api key") {
            "auth_failed"
        } else {
            "bad_response"
        });
    }
    // Ancien protocole de Transmission : `result` vaut « success » ou le texte de l'erreur.
    if value.get("arguments").is_some() && value["result"].as_str().is_some_and(|r| r != "success") {
        return Some("bad_response");
    }
    if let Some(error) = value.get("error").filter(|e| e.get("code").is_some())
        && ["id", "jsonrpc", "version"].iter().any(|k| value.get(k).is_some())
    {
        let message = error["message"].as_str().unwrap_or_default().to_lowercase();
        return Some(if message.contains("not authenticated") {
            "auth_failed"
        } else {
            "bad_response"
        });
    }
    if let Some(subsonic) = value.get("subsonic-response").filter(|s| s["status"] == "failed") {
        let code = subsonic["error"]["code"].as_u64().unwrap_or_default();
        return Some(if matches!(code, 40..=44 | 50) {
            "auth_failed"
        } else {
            "bad_response"
        });
    }
    // Technitium répond 200 à un jeton refusé, ou qui n'a pas le droit demandé.
    let refused = |m: &str| m.to_lowercase().contains("access was denied");
    if value["status"] == "invalid-token" || value["errorMessage"].as_str().is_some_and(refused) {
        return Some("auth_failed");
    }
    // PhotoPrism donne à une clé refusée la configuration publique, où tous les totaux sont à zéro.
    if value["mode"] == "public" && value.get("count").is_some() {
        return Some("auth_failed");
    }
    let response = value.get("response").filter(|r| r["result"] == "error")?;
    let message = response["message"].as_str().unwrap_or_default().to_lowercase();
    Some(if message.contains("apikey") || message.contains("api key") {
        "auth_failed"
    } else {
        "bad_response"
    })
}

pub(crate) async fn read(mut response: reqwest::Response, cap: usize) -> Result<Vec<u8>, Problem> {
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| Problem::new(net::failure(&e)))? {
        if data.len() + chunk.len() > cap {
            return Err(Problem::new("too_large"));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub(crate) fn check(code: u16) -> Result<(), Problem> {
    match code {
        200..=299 => Ok(()),
        300..=399 => Err(Problem::new("redirected")),
        401 | 403 => Err(Problem::new("auth_failed")),
        404 => Err(Problem::new("not_found")),
        _ => Err(Problem {
            error: "http_error",
            http: Some(code),
        }),
    }
}

/// Remplace `{champ}` par sa valeur, en un seul passage : une valeur qui contient elle-même `{autre}` reste telle
/// quelle.
fn template(pattern: &str, fields: &HashMap<String, String>, json: bool) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}').and_then(|end| Some((end, fields.get(&after[..end])?))) {
            Some((end, value)) => {
                if json {
                    let quoted = Value::from(value.as_str()).to_string();
                    out.push_str(&quoted[1..quoted.len() - 1]);
                } else {
                    out.push_str(value);
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

struct Job {
    id: i64,
    app_id: String,
    root: Url,
    fields: HashMap<String, String>,
    widgets: Vec<String>,
    /// Widgets arrivés à échéance ; les autres ne sont relus que si leurs requêtes viennent d'être faites.
    due: Vec<String>,
    actions_due: bool,
    actions: Vec<String>,
    favorites: Vec<String>,
    self_signed: bool,
    pin: Option<String>,
    updated_ms: i64,
    key: String,
}

fn memo_key(request: &Request) -> String {
    let body = request.body.as_ref().map(Value::to_string).unwrap_or_default();
    format!("{}#{}#{body}", request.path, request.graphql.unwrap_or_default())
}

async fn fetch_once(
    caller: &Caller<'_>,
    memo: &mut HashMap<String, Result<Value, Problem>>,
    request: &Request,
) -> Result<Value, Problem> {
    let key = memo_key(request);
    if let Some(result) = memo.get(&key) {
        return result.clone();
    }
    let result = caller.fetch(request).await;
    memo.insert(key, result.clone());
    result
}

fn parsed(app: &str, widget: &str, plan: &widgets::Plan, bodies: &[Value], ctx: &Ctx) -> WidgetLive {
    let rows = match widgets::rows(app, widget) {
        Some(parse) => parse(bodies, ctx),
        None => Some(Vec::new()),
    };
    match ((plan.parse)(bodies), rows) {
        (Some(stats), Some(rows)) => WidgetLive {
            id: widget.to_owned(),
            stats,
            rows,
            error: None,
        },
        _ => WidgetLive::failed(widget, Problem::new("bad_response")),
    }
}

impl Job {
    async fn run_feed(self, http: Option<&Client>) -> Done {
        let feeds = self.fields.get(feed::FIELD).map_or("", String::as_str);
        let widget = match feed::fetch(http, feeds).await {
            Ok(rows) => WidgetLive {
                id: feed::WIDGET.to_owned(),
                stats: Vec::new(),
                rows,
                error: None,
            },
            Err(problem) => WidgetLive::failed(feed::WIDGET, problem),
        };
        Done::Widgets {
            id: self.id,
            key: self.key,
            fresh: vec![widget],
            actions: None,
            retry: true,
            pin: None,
        }
    }

    async fn run(self, live: &Live, catalog: &Catalog) -> Done {
        let done = |fresh, actions, retry, pin| Done::Widgets {
            id: self.id,
            key: self.key.clone(),
            fresh,
            actions,
            retry,
            pin,
        };
        let failed = |problem: Problem| -> Vec<WidgetLive> {
            self.widgets
                .iter()
                .map(|w| WidgetLive::failed(w, problem.clone()))
                .collect()
        };
        let Some(api) = catalog.get(&self.app_id).and_then(|a| a.api.as_ref()) else {
            return done(Vec::new(), None, false, None);
        };
        let pin = self.self_signed.then(|| Arc::new(Pin::new(self.pin.as_deref())));
        let client = match &pin {
            Some(pin) => net::app_client(Trust::Pinned(Arc::clone(pin)), API_TIMEOUT).ok(),
            None => live.api_client.clone(),
        };
        let Some(client) = client else {
            return done(failed(Problem::new("unreachable")), None, true, None);
        };
        let caller = Caller {
            live,
            client,
            api,
            root: &self.root,
            fields: &self.fields,
            tile: self.id,
            key: &self.key,
            pin: pin.as_ref(),
            action: false,
            rpc: tokio::sync::Mutex::default(),
        };
        let ctx = Ctx {
            fields: &self.fields,
            today: crate::db::now_ms().div_euclid(86_400_000),
        };

        let mut memo: HashMap<String, Result<Value, Problem>> = HashMap::new();
        let mut fresh = Vec::new();
        let mut stop: Option<Problem> = None;
        for widget in &self.due {
            let Some(plan) = widgets::plan(&self.app_id, widget, &ctx) else {
                continue;
            };
            if plan.requests.is_empty() {
                fresh.push(WidgetLive::failed(widget, Problem::new("no_entities")));
                continue;
            }
            let mut bodies = Vec::new();
            let mut problem = None;
            for request in &plan.requests {
                match fetch_once(&caller, &mut memo, request).await {
                    Ok(body) => bodies.push(body),
                    Err(p) => {
                        problem = Some(p);
                        break;
                    }
                }
            }
            match problem {
                Some(p) if p.stops_all() => {
                    stop = Some(p);
                    break;
                }
                Some(p) => fresh.push(WidgetLive::failed(widget, p)),
                None => fresh.push(parsed(&self.app_id, widget, &plan, &bodies, &ctx)),
            }
        }
        if let Some(problem) = &stop {
            // L'app ne répond plus ou refuse la clé : tous les widgets non relus le montrent, même ceux pas encore échus.
            let read: HashSet<String> = fresh.iter().map(|w| w.id.clone()).collect();
            fresh.extend(
                self.widgets
                    .iter()
                    .filter(|w| !read.contains(*w))
                    .map(|w| WidgetLive::failed(w, problem.clone())),
            );
        } else {
            for widget in self.widgets.iter().filter(|w| !self.due.contains(w)) {
                let Some(plan) = widgets::plan(&self.app_id, widget, &ctx) else {
                    continue;
                };
                let bodies: Option<Vec<Value>> = plan
                    .requests
                    .iter()
                    .map(|r| memo.get(&memo_key(r))?.as_ref().ok().cloned())
                    .collect();
                if let Some(bodies) = bodies.filter(|b| !b.is_empty()) {
                    fresh.push(parsed(&self.app_id, widget, &plan, &bodies, &ctx));
                }
            }
        }
        let actions = if stop.is_none() && self.actions_due {
            Some(self.read_actions(&caller, &mut memo).await)
        } else {
            None
        };
        let retry = stop.as_ref().is_none_or(|p| p.error != "auth_failed");
        let new_pin = pin
            .filter(|p| p.is_new())
            .and_then(|p| p.seen())
            .map(|p| (self.updated_ms, p));
        done(fresh, actions, retry, new_pin)
    }

    /// État des interrupteurs et éléments épinglés : affichés sur la tuile pour les administrateurs.
    async fn read_actions(
        &self,
        caller: &Caller<'_>,
        memo: &mut HashMap<String, Result<Value, Problem>>,
    ) -> ActionState {
        let mut data = ActionState::default();
        let now = crate::db::now_ms();
        for action in &self.actions {
            let Some((request, parse)) = actions::toggle_state(&self.app_id, action) else {
                continue;
            };
            if let Ok(body) = fetch_once(caller, memo, &request).await
                && let Some((on, until_ms)) = parse(&body, now)
            {
                data.toggles.push(Toggle {
                    action: action.clone(),
                    on,
                    until_ms,
                    timed: matches!(actions::spec(&self.app_id, action), Some(Kind::Toggle { timed: true })),
                });
            }
        }
        let mut lists: Vec<&str> = self
            .favorites
            .iter()
            .filter_map(|f| f.split_once(':').map(|(list, _)| list))
            .collect();
        lists.sort_unstable();
        lists.dedup();
        let mut found: HashMap<&str, Favorite> = HashMap::new();
        for list in lists {
            let Some(plan) = actions::list(&self.app_id, list) else {
                continue;
            };
            let Some(items) = fetch_once(caller, memo, &plan.request)
                .await
                .ok()
                .and_then(|body| (plan.parse)(&body))
            else {
                continue;
            };
            let items = actions::with_ops(&self.app_id, list, &self.actions, items);
            for favorite in &self.favorites {
                if let Some(name) = favorite.strip_prefix(list).and_then(|r| r.strip_prefix(':'))
                    && let Some(item) = items.iter().find(|i| i.name == name)
                {
                    found.insert(
                        favorite,
                        Favorite {
                            list: list.to_owned(),
                            item: item.clone(),
                        },
                    );
                }
            }
        }
        data.favorites = self.favorites.iter().filter_map(|f| found.remove(f.as_str())).collect();
        data
    }
}

pub(crate) struct Caller<'a> {
    pub(crate) live: &'a Live,
    pub(crate) client: Client,
    pub(crate) api: &'a Api,
    pub(crate) root: &'a Url,
    pub(crate) fields: &'a HashMap<String, String>,
    pub(crate) tile: i64,
    pub(crate) key: &'a str,
    pub(crate) pin: Option<&'a Arc<Pin>>,
    /// Requête d'action : la clé d'actions de la fiche remplace la clé de lecture quand elle est renseignée.
    pub(crate) action: bool,
    /// Connexion WebSocket ouverte au premier appel, partagée par les widgets de la tuile : une seule
    /// authentification par rafraîchissement.
    pub(crate) rpc: tokio::sync::Mutex<Option<Rpc>>,
}

impl Caller<'_> {
    pub(crate) async fn fetch(&self, request: &Request) -> Result<Value, Problem> {
        if self.api.kind == "websocket" {
            return self.call(request).await;
        }
        let result = match (self.fetch_at(&request.path, request).await, request.fallback) {
            (Err(p), Some(older)) if p.error == "not_found" => self.fetch_at(older, request).await,
            (result, _) => result,
        };
        match (result, request.older) {
            (Err(p), Some(older)) if p.error == "bad_response" => {
                let older = Request {
                    path: request.path.clone(),
                    graphql: Some(older),
                    body: request.body.clone(),
                    ..Request::default()
                };
                self.fetch_at(&older.path, &older).await
            }
            (result, _) => result,
        }
    }

    async fn fetch_at(&self, relative: &str, request: &Request) -> Result<Value, Problem> {
        let path = format!("{}{relative}", self.api.base.trim_end_matches('/'));
        let url = join(self.root, &path).ok_or_else(|| Problem::new("unreachable"))?;
        let session = self.api.auth == "session";
        let handshake = self.api.handshake.as_deref();
        for attempt in 0..2 {
            let token = if session {
                Some(self.session(attempt > 0).await?)
            } else {
                None
            };
            let builder = match (request.graphql, &request.body) {
                (Some(query), variables) => self
                    .client
                    .post(url.clone())
                    .json(&json!({ "query": query, "variables": variables })),
                (None, Some(body)) => self.client.post(url.clone()).json(body),
                (None, None) => match &request.form {
                    Some(form) => self
                        .client
                        .post(url.clone())
                        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                        .body(form.clone()),
                    None => self.client.get(url.clone()),
                },
            };
            let accept = if self.api.kind == "prometheus" {
                "text/plain"
            } else {
                "application/json"
            };
            let mut builder = self.authorize(builder, token.as_deref(), accept);
            if let Some(secs) = self.api.timeout {
                builder = builder.timeout(Duration::from_secs(secs));
            }
            if let Some(name) = handshake
                && let Some(id) = self.cached_session()
            {
                builder = builder.header(name, id);
            }
            let response = builder.send().await.map_err(|e| self.network(&e))?;
            let code = response.status().as_u16();
            if let Some(name) = handshake
                && code == 409
                && attempt == 0
            {
                let id = response.headers().get(name).and_then(|v| v.to_str().ok());
                self.remember(id.ok_or_else(|| Problem::new("bad_response"))?.to_owned());
                continue;
            }
            if session && attempt == 0 && matches!(code, 401 | 403) {
                lock(&self.live.sessions).remove(&self.tile);
                continue;
            }
            check(code)?;
            let body = read(response, MAX_BODY).await?;
            match self.decode(&body, request.graphql.is_some()) {
                Err(p) if session && attempt == 0 && p.error == "auth_failed" => {
                    lock(&self.live.sessions).remove(&self.tile);
                }
                result => return result,
            }
        }
        Err(Problem::new("auth_failed"))
    }

    /// Affiche d'une lecture en cours : seules les images sont relayées, SVG exclus.
    pub(crate) async fn image(&self, relative: &str) -> Result<(&'static str, Vec<u8>), Problem> {
        let path = format!("{}{relative}", self.api.base.trim_end_matches('/'));
        let url = join(self.root, &path).ok_or_else(|| Problem::new("unreachable"))?;
        let builder = self.authorize(self.client.get(url), None, "image/*");
        let response = builder.send().await.map_err(|e| self.network(&e))?;
        check(response.status().as_u16())?;
        let data = read(response, MAX_IMAGE).await?;
        match crate::icons::sniff(&data) {
            Some(mime) if mime != "image/svg+xml" => Ok((mime, data)),
            _ => Err(Problem::new("bad_response")),
        }
    }

    fn decode(&self, body: &[u8], graphql: bool) -> Result<Value, Problem> {
        if self.api.kind == "prometheus" {
            return Ok(Value::from(String::from_utf8_lossy(body).into_owned()));
        }
        if body.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        let value: Value = serde_json::from_slice(body).map_err(|_| Problem::new("bad_response"))?;
        if let Some(error) = envelope_error(&value) {
            return Err(Problem::new(error));
        }
        if graphql
            && value["data"].is_null()
            && let Some(errors) = value["errors"].as_array().filter(|e| !e.is_empty())
        {
            let denied = errors.iter().filter_map(|e| e["message"].as_str()).any(|m| {
                let m = m.to_lowercase();
                ["forbidden", "unauthorized", "permission"]
                    .iter()
                    .any(|w| m.contains(w))
            });
            return Err(Problem::new(if denied { "auth_failed" } else { "bad_response" }));
        }
        Ok(value)
    }

    async fn call(&self, request: &Request) -> Result<Value, Problem> {
        let mut slot = self.rpc.lock().await;
        let params = request.body.clone().unwrap_or_else(|| json!([]));
        let attempt = async {
            if slot.is_none() {
                *slot = Some(self.open_rpc().await?);
            }
            let rpc = slot.as_mut().ok_or_else(|| Problem::new("unreachable"))?;
            rpc.call(&request.path, params).await
        };
        let result = tokio::time::timeout(API_TIMEOUT, attempt)
            .await
            .unwrap_or_else(|_| Err(Problem::new("timeout")));
        if result
            .as_ref()
            .is_err_and(|p| matches!(p.error, "unreachable" | "timeout" | "too_large"))
        {
            *slot = None;
        }
        result.map_err(|p| {
            if self.pin.is_some_and(|pin| pin.changed()) {
                Problem::new("certificate_changed")
            } else {
                p
            }
        })
    }

    async fn open_rpc(&self) -> Result<Rpc, Problem> {
        let url = join(self.root, &self.api.base).ok_or_else(|| Problem::new("unreachable"))?;
        let trust = self.pin.map_or(Trust::Public, |pin| Trust::Pinned(Arc::clone(pin)));
        let mut rpc = Rpc::connect(&url, trust, MAX_BODY).await?;
        let (method, params) = self
            .api
            .login
            .as_deref()
            .and_then(|l| l.split_once(' '))
            .ok_or_else(|| Problem::new("bad_response"))?;
        let params = serde_json::from_str(&template(params, &self.login_fields(), true))
            .map_err(|_| Problem::new("bad_response"))?;
        let reply = rpc.call(method, params).await?;
        if reply["response_type"] != "SUCCESS" {
            return Err(Problem::new("auth_failed"));
        }
        Ok(rpc)
    }

    /// Pour une action, quand la clé d'actions est renseignée, chaque champ `action_<id>` rempli remplace `<id>` :
    /// chez TrueNAS, la clé d'actions appartient à un autre utilisateur que la clé de lecture.
    fn login_fields(&self) -> Cow<'_, HashMap<String, String>> {
        let filled = |id: &str| self.fields.get(id).is_some_and(|v| !v.is_empty());
        if !self.action || !self.api.action_key.as_deref().is_some_and(filled) {
            return Cow::Borrowed(self.fields);
        }
        let mut fields = self.fields.clone();
        for (id, value) in self.fields {
            if let Some(read) = id.strip_prefix("action_")
                && !value.is_empty()
            {
                fields.insert(read.to_owned(), value.clone());
            }
        }
        Cow::Owned(fields)
    }

    fn network(&self, e: &reqwest::Error) -> Problem {
        if self.pin.is_some_and(|pin| pin.changed()) {
            return Problem::new("certificate_changed");
        }
        Problem::new(net::failure(e))
    }

    /// Valeur du premier champ secret : la clé, dans tous les modes à clé unique.
    fn key_value(&self) -> &str {
        let action_key = self.api.action_key.as_deref();
        let filled = |id: &str| self.fields.get(id).map(String::as_str).filter(|v| !v.is_empty());
        if self.action
            && let Some(key) = action_key.and_then(filled)
        {
            return key;
        }
        self.api
            .fields
            .iter()
            .find(|f| f.secret && Some(f.id.as_str()) != action_key)
            .and_then(|f| filled(&f.id))
            .unwrap_or_default()
    }

    fn authorize(&self, builder: RequestBuilder, token: Option<&str>, accept: &str) -> RequestBuilder {
        let api = self.api;
        let mut b = builder.header(header::ACCEPT, accept);
        // Un en-tête peut porter une seconde clé (Komodo : clé et secret).
        for (name, value) in &api.extra_headers {
            b = b.header(name.as_str(), template(value, self.fields, false));
        }
        match api.auth.as_str() {
            // Clé facultative laissée vide (ntfy, Tdarr) : un en-tête vide serait refusé.
            "header" | "bearer" if self.key_value().is_empty() => b,
            "header" => b.header(api.header.as_deref().unwrap_or_default(), self.key_value()),
            "bearer" => b.bearer_auth(self.key_value()),
            "authorization" => b.header(
                header::AUTHORIZATION,
                template(api.format.as_deref().unwrap_or_default(), self.fields, false),
            ),
            "basic" => {
                let part = |role: &str| {
                    api.fields
                        .iter()
                        .find(|f| f.basic.as_deref() == Some(role))
                        .and_then(|f| self.fields.get(&f.id))
                        .map_or("", String::as_str)
                };
                let (user, password) = (part("username"), part("password"));
                if user.is_empty() && password.is_empty() {
                    b
                } else {
                    b.basic_auth(user, Some(password))
                }
            }
            "query" => b.query(&[(api.param.as_deref().unwrap_or_default(), self.key_value())]),
            "session" => match (token, &api.session) {
                (Some(token), Some(s)) => b.header(s.header.as_str(), format!("{}{token}", s.prefix)),
                _ => b,
            },
            _ => b,
        }
    }

    fn remember(&self, token: String) {
        lock(&self.live.sessions).insert(self.tile, (self.key.to_owned(), token, Instant::now()));
    }

    fn cached_session(&self) -> Option<String> {
        let renew_after = self.api.session.as_ref().and_then(|s| s.renew_after);
        lock(&self.live.sessions)
            .get(&self.tile)
            .filter(|(key, _, at)| key == self.key && renew_after.is_none_or(|s| at.elapsed() < Duration::from_secs(s)))
            .map(|(_, token, _)| token.clone())
    }

    async fn session(&self, renew: bool) -> Result<String, Problem> {
        if !renew && let Some(token) = self.cached_session() {
            return Ok(token);
        }
        let session = self.api.session.as_ref().ok_or_else(|| Problem::new("bad_response"))?;
        let (method, path) = session.login.split_once(' ').unwrap_or(("POST", "/"));
        let url = join(self.root, path).ok_or_else(|| Problem::new("unreachable"))?;
        let method = Method::from_bytes(method.as_bytes()).unwrap_or(Method::POST);
        let (content_type, body) = if session.form {
            let encoded: HashMap<String, String> = self
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), widgets::encode(v)))
                .collect();
            (
                "application/x-www-form-urlencoded",
                template(&session.body, &encoded, false),
            )
        } else {
            ("application/json", template(&session.body, self.fields, true))
        };
        let response = self
            .client
            .request(method, url)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::ACCEPT, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| self.network(&e))?;
        let code = response.status().as_u16();
        if matches!(code, 400 | 401 | 403 | 422) {
            return Err(Problem::new("auth_failed"));
        }
        check(code)?;
        let token = if let Some(name) = &session.cookie {
            // Deluge répond 200 même au mauvais mot de passe : seul le cookie prouve la connexion.
            response
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok()?.split(';').next()?.trim().split_once('='))
                .find(|(cookie, value)| cookie == name && !value.is_empty())
                .map(|(_, value)| value.to_owned())
                .ok_or_else(|| Problem::new("auth_failed"))?
        } else if let Some(prefix) = &session.line {
            let body = read(response, MAX_SMALL_BODY).await?;
            String::from_utf8_lossy(&body)
                .lines()
                .find_map(|l| l.strip_prefix(prefix.as_str()))
                .map(|token| token.trim().to_owned())
                .ok_or_else(|| Problem::new("bad_response"))?
        } else {
            let body = read(response, MAX_SMALL_BODY).await?;
            let value: Value = serde_json::from_slice(&body).map_err(|_| Problem::new("bad_response"))?;
            value
                .pointer(&format!("/{}", session.token.replace('.', "/")))
                .and_then(Value::as_str)
                .ok_or_else(|| Problem::new("bad_response"))?
                .to_owned()
        };
        self.remember(token.clone());
        Ok(token)
    }
}

impl Live {
    async fn weather(&self, client: Option<&Client>, place: &Place) -> Option<Weather> {
        let key = format!("{}|{}|{}", place.name, place.latitude, place.longitude);
        let (due, cached) = {
            let cache = lock(&self.weather);
            match cache.get(&key) {
                Some(c) => {
                    let fresh = c.fetched.as_ref().is_some_and(|(at, _)| at.elapsed() < WEATHER_TTL);
                    (
                        !fresh && c.tried.elapsed() >= WEATHER_RETRY,
                        c.fetched.as_ref().map(|(_, w)| w.clone()),
                    )
                }
                None => (true, None),
            }
        };
        if !due {
            return cached;
        }
        let fetched = match client {
            Some(client) => weather::fetch(client, place).await,
            None => None,
        };
        let now = Instant::now();
        let mut cache = lock(&self.weather);
        cache.retain(|_, c| c.tried.elapsed() < 4 * WEATHER_TTL);
        let previous = cache
            .remove(&key)
            .and_then(|c| c.fetched)
            .filter(|(at, _)| at.elapsed() < 4 * WEATHER_TTL);
        let kept = fetched.map(|w| (now, w)).or(previous);
        let result = kept.as_ref().map(|(_, w)| w.clone());
        cache.insert(
            key,
            WeatherCache {
                fetched: kept,
                tried: now,
            },
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_widget_is_read_at_its_own_pace() {
        let now = Instant::now() + Duration::from_secs(1000);
        let ago = |s| now - Duration::from_secs(s);
        let ok = |id: &str| WidgetLive {
            id: id.to_owned(),
            stats: Vec::new(),
            rows: Vec::new(),
            error: None,
        };
        let down = |id: &str| WidgetLive::failed(id, Problem::new("unreachable"));
        let mut cache = TileCache::new("k".to_owned(), ago(400));
        for (id, age, live) in [
            ("transfer", 8, ok("transfer")),
            ("torrents", 30, ok("torrents")),
            ("library", 100, ok("library")),
            ("calendar", 298, ok("calendar")),
            ("speed", 30, down("speed")),
            ("disks", 61, down("disks")),
        ] {
            cache.widgets.insert(id.to_owned(), (ago(age), live));
        }
        let pace = |w: &str| match w {
            "transfer" | "speed" => Refresh::Fast,
            "library" | "calendar" | "disks" => Refresh::Slow,
            _ => Refresh::Normal,
        };
        let all: Vec<String> = ["transfer", "torrents", "library", "calendar", "speed", "disks", "new"]
            .map(String::from)
            .into();
        assert_eq!(
            cache.due(&all, pace, now),
            ["transfer", "calendar", "disks", "new"],
            "rapide à 10 s, lent à 5 min, erreur retentée à 1 min, ni avant ni après"
        );
        assert!(cache.actions_due(now));
        cache.actions = Some((ago(20), ActionState::default()));
        assert!(!cache.actions_due(now));
    }

    #[test]
    fn catalog_widgets_carry_their_pace() {
        let catalog = Catalog::load().unwrap();
        assert_eq!(pace(&catalog, "transmission", "transfer"), Refresh::Fast);
        assert_eq!(pace(&catalog, "transmission", "torrents"), Refresh::Normal);
        assert_eq!(pace(&catalog, "jellyfin", "library"), Refresh::Slow);
        assert_eq!(pace(&catalog, "inconnue", "x"), Refresh::Normal);
    }

    #[test]
    fn errors_inside_a_200_response_are_recognized() {
        let subsonic = |code| json!({ "subsonic-response": { "status": "failed", "error": { "code": code } } });
        assert_eq!(envelope_error(&subsonic(44)), Some("auth_failed"));
        assert_eq!(envelope_error(&subsonic(70)), Some("bad_response"));
        let ok = json!({ "subsonic-response": { "status": "ok", "nowPlaying": {} } });
        assert_eq!(envelope_error(&ok), None);
        let tautulli = json!({ "response": { "result": "error", "message": "Invalid apikey", "data": {} } });
        assert_eq!(envelope_error(&tautulli), Some("auth_failed"));
        assert_eq!(envelope_error(&json!({ "response": { "result": "success" } })), None);
        assert_eq!(envelope_error(&json!([1, 2])), None);
        let technitium = json!({ "status": "error", "errorMessage": "Access was denied." });
        assert_eq!(envelope_error(&technitium), Some("auth_failed"));
        assert_eq!(
            envelope_error(&json!({ "status": "invalid-token" })),
            Some("auth_failed")
        );
        let photoprism = |mode| json!({ "mode": mode, "count": { "photos": 0 } });
        assert_eq!(envelope_error(&photoprism("public")), Some("auth_failed"));
        assert_eq!(envelope_error(&photoprism("user")), None);
        let deluge = |message| json!({ "result": null, "error": { "message": message, "code": 1 }, "id": 1 });
        assert_eq!(envelope_error(&deluge("Not authenticated")), Some("auth_failed"));
        assert_eq!(envelope_error(&deluge("Unknown method")), Some("bad_response"));
        assert_eq!(envelope_error(&json!({ "result": true, "error": null, "id": 1 })), None);
        let offline = json!({ "id": 1, "error": null, "result": { "connected": false, "stats": {} } });
        assert_eq!(envelope_error(&offline), Some("daemon_disconnected"));
    }

    #[test]
    fn github_api_is_served_on_its_own_domain() {
        let catalog = Catalog::load().unwrap();
        let api = catalog.get("github").and_then(|a| a.api.as_ref());
        let root = |u: &str| api_root(api, app_root(u, Some("/")).unwrap()).to_string();
        assert_eq!(root("https://github.com/"), "https://api.github.com/");
        assert_eq!(root("https://www.github.com/octocat"), "https://api.github.com/");
        assert_eq!(root("http://127.0.0.1:9000/"), "http://127.0.0.1:9000/");
        let sonarr = catalog.get("sonarr").and_then(|a| a.api.as_ref());
        assert_eq!(
            api_root(sonarr, app_root("https://github.com/", Some("/")).unwrap()).as_str(),
            "https://github.com/"
        );
    }

    #[test]
    fn app_root_strips_the_catalog_access_path() {
        let root = |u, p| app_root(u, p).unwrap().to_string();
        assert_eq!(root("http://pi.lan/admin/", Some("/admin/")), "http://pi.lan/");
        assert_eq!(
            root("http://pi.lan/administration/", Some("/admin/")),
            "http://pi.lan/administration/"
        );
        assert_eq!(
            root("http://plex:32400/web/index.html#!/", Some("/web")),
            "http://plex:32400/"
        );
        assert_eq!(root("https://ex.com/sonarr/?x=1", Some("/")), "https://ex.com/sonarr/");
        let base = app_root("https://ex.com/sonarr/", Some("/")).unwrap();
        assert_eq!(join(&base, "/ping").unwrap().as_str(), "https://ex.com/sonarr/ping");
        let sab = app_root("http://nas:8080/sabnzbd/", Some("/sabnzbd/")).unwrap();
        assert_eq!(
            join(&sab, "/sabnzbd/api?mode=queue").unwrap().as_str(),
            "http://nas:8080/sabnzbd/api?mode=queue"
        );
    }

    #[test]
    fn templates_substitute_once_and_escape_json() {
        let fields = HashMap::from([
            ("email".to_owned(), "a@b.fr".to_owned()),
            ("password".to_owned(), "p\"{email}".to_owned()),
        ]);
        assert_eq!(
            template(r#"{"identity": "{email}", "secret": "{password}"}"#, &fields, true),
            r#"{"identity": "a@b.fr", "secret": "p\"{email}"}"#
        );
        assert_eq!(
            template("token {missing} {email}", &fields, false),
            "token {missing} a@b.fr"
        );
    }

    #[test]
    fn http_codes_are_classified() {
        assert!(check(204).is_ok());
        assert_eq!(check(302).unwrap_err().error, "redirected");
        assert_eq!(check(403).unwrap_err().error, "auth_failed");
        let e = check(502).unwrap_err();
        assert_eq!((e.error, e.http), ("http_error", Some(502)));
        assert!(!Problem::new("not_found").stops_all());
        assert!(Problem::new("timeout").stops_all());
    }
}
