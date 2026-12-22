//! Actions sur les apps (niveau 4 du catalogue) et listes d'éléments du panneau. Le navigateur n'envoie qu'un
//! identifiant d'action et de cible : toutes les requêtes vers l'app sont composées ici, d'après une liste fermée.

use serde::Serialize;
use serde_json::{Value, json};

use crate::widgets::Request;

/// Durées de suspension proposées (secondes) ; `None` : jusqu'à réactivation.
pub const PAUSE_DURATIONS: [u32; 3] = [300, 1800, 3600];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Stopped,
    Paused,
    Ok,
    Error,
    /// Démarrage ou arrêt en cours : aucune opération proposée.
    Busy,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Nouvelle image disponible (conteneur Unraid) : seule condition de l'opération `update`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_s: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_c: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Op {
    pub action: &'static str,
    pub op: &'static str,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Toggle {
    pub action: String,
    pub on: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until_ms: Option<i64>,
    /// Suspension avec durée (Pi-hole) ; sinon un simple interrupteur.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timed: bool,
}

pub struct OpSpec {
    pub op: &'static str,
    pub from: &'static [State],
    pub confirm: bool,
}

pub enum Kind {
    /// État basculé depuis la tuile (blocage Pi-hole, vitesse réduite, pause des téléchargements).
    Toggle { timed: bool },
    /// Commande ponctuelle lancée depuis la tuile (rechercher les manquants, analyser la bibliothèque).
    Command,
    /// Opérations sur les éléments d'une liste (conteneurs, VM).
    Item { list: &'static str, ops: &'static [OpSpec] },
}

const POWER: &[OpSpec] = &[
    OpSpec {
        op: "start",
        from: &[State::Stopped],
        confirm: false,
    },
    OpSpec {
        op: "restart",
        from: &[State::Running],
        confirm: true,
    },
    OpSpec {
        op: "stop",
        from: &[State::Running],
        confirm: true,
    },
];

const UPDATE: &[OpSpec] = &[OpSpec {
    op: "update",
    from: &[State::Running, State::Stopped, State::Paused],
    confirm: true,
}];

const START_STOP: &[OpSpec] = &[
    OpSpec {
        op: "start",
        from: &[State::Stopped, State::Error],
        confirm: false,
    },
    OpSpec {
        op: "stop",
        from: &[State::Running],
        confirm: true,
    },
];

pub fn spec(app: &str, action: &str) -> Option<Kind> {
    match (app, action) {
        ("pihole", "pause_blocking") => Some(Kind::Toggle { timed: true }),
        ("transmission" | "qbittorrent", "alt_speed") | ("deluge" | "nzbget" | "sabnzbd", "pause_resume") => {
            Some(Kind::Toggle { timed: false })
        }
        ("sonarr" | "radarr" | "lidarr" | "bazarr", "search_missing")
        | ("jellyfin" | "plex" | "emby" | "navidrome", "library_scan")
        | ("speedtest-tracker", "run_test") => Some(Kind::Command),
        ("unraid", "container_power") => Some(Kind::Item {
            list: "containers",
            ops: POWER,
        }),
        ("unraid", "container_update") => Some(Kind::Item {
            list: "containers",
            ops: UPDATE,
        }),
        ("unraid" | "truenas", "vm_power") => Some(Kind::Item {
            list: "vms",
            ops: POWER,
        }),
        ("truenas", "app_power") => Some(Kind::Item {
            list: "apps",
            ops: START_STOP,
        }),
        _ => None,
    }
}

const UNRAID_CONTAINERS: &str = "query { docker { containers { id names state status isUpdateAvailable } } }";
const UNRAID_CONTAINERS_OLD: &str = "query { docker { containers { id names state status } } }";
const UNRAID_LOGS: &str =
    "query ($id: PrefixedID!) { docker { logs(id: $id, tail: 200) { lines { timestamp message } } } }";
const UNRAID_VMS: &str = "query { vms { domains { id name state } } }";
const UNRAID_DISKS: &str =
    "query { array { parities { name status temp } disks { name status temp } caches { name status temp } } }";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogLine {
    pub at: String,
    pub text: String,
}

pub struct ListPlan {
    pub request: Request,
    pub parse: fn(&Value) -> Option<Vec<Item>>,
}

fn get(path: &str) -> Request {
    Request {
        path: path.to_owned(),
        ..Request::default()
    }
}

fn post(path: &str, body: Value) -> Request {
    Request {
        path: path.to_owned(),
        body: Some(body),
        ..Request::default()
    }
}

fn deluge(method: &str) -> Request {
    post("", json!({ "method": method, "params": [], "id": 1 }))
}

/// Requêtes d'une commande ; `read`, quand il existe, est lu d'abord et passé à `build`.
pub struct CommandPlan {
    pub read: Option<Request>,
    pub build: fn(Option<&Value>) -> Vec<Request>,
}

pub fn command(app: &str, action: &str) -> Option<CommandPlan> {
    let fixed = |build: fn(Option<&Value>) -> Vec<Request>| Some(CommandPlan { read: None, build });
    match (app, action) {
        ("sonarr", "search_missing") => fixed(|_| {
            vec![post(
                "/command",
                json!({ "name": "MissingEpisodeSearch", "monitored": true }),
            )]
        }),
        ("radarr", "search_missing") => fixed(|_| vec![post("/command", json!({ "name": "MissingMoviesSearch" }))]),
        ("lidarr", "search_missing") => fixed(|_| vec![post("/command", json!({ "name": "MissingAlbumSearch" }))]),
        ("bazarr", "search_missing") => Some(CommandPlan {
            read: Some(get("/system/tasks")),
            build: bazarr_searches,
        }),
        ("jellyfin" | "emby", "library_scan") => fixed(|_| vec![post("/Library/Refresh", json!({}))]),
        ("plex", "library_scan") => fixed(|_| vec![get("/library/sections/all/refresh")]),
        ("navidrome", "library_scan") => fixed(|_| vec![get("/startScan?v=1.16.1&c=horizon&f=json")]),
        ("speedtest-tracker", "run_test") => fixed(|_| vec![post("/speedtests/run", json!({}))]),
        _ => None,
    }
}

/// Bazarr ne crée ces tâches que si Sonarr ou Radarr est activé : en lancer une absente provoque une erreur.
fn bazarr_searches(tasks: Option<&Value>) -> Vec<Request> {
    let present: Vec<&str> = tasks
        .and_then(|t| t["data"].as_array())
        .map(|list| list.iter().filter_map(|t| t["job_id"].as_str()).collect())
        .unwrap_or_default();
    [
        "wanted_search_missing_subtitles_series",
        "wanted_search_missing_subtitles_movies",
    ]
    .into_iter()
    .filter(|id| present.contains(id))
    .map(|id| post("/system/tasks", json!({ "taskid": id })))
    .collect()
}

fn graphql(query: &'static str, body: Option<Value>) -> Request {
    Request {
        graphql: Some(query),
        body,
        ..Request::default()
    }
}

pub fn list(app: &str, list: &str) -> Option<ListPlan> {
    let plan = |query, parse| {
        Some(ListPlan {
            request: graphql(query, None),
            parse,
        })
    };
    match (app, list) {
        ("unraid", "containers") => Some(ListPlan {
            request: Request {
                older: Some(UNRAID_CONTAINERS_OLD),
                ..graphql(UNRAID_CONTAINERS, None)
            },
            parse: unraid_containers,
        }),
        ("unraid", "vms") => plan(UNRAID_VMS, unraid_vms),
        ("unraid", "disks") => plan(UNRAID_DISKS, unraid_disks),
        ("truenas", "apps") => Some(ListPlan {
            request: post("app.query", json!([])),
            parse: truenas_apps,
        }),
        ("truenas", "vms") => Some(ListPlan {
            request: post("vm.query", json!([])),
            parse: truenas_vms,
        }),
        _ => None,
    }
}

/// Journal d'un élément d'une liste : requête, puis lignes (date, texte), les plus récentes à la fin.
pub fn logs(app: &str, list: &str, id: &str) -> Option<Request> {
    match (app, list) {
        ("unraid", "containers") => Some(graphql(UNRAID_LOGS, Some(json!({ "id": id })))),
        _ => None,
    }
}

pub fn unraid_logs(v: &Value) -> Option<Vec<LogLine>> {
    let lines = v.pointer("/data/docker/logs/lines")?.as_array()?;
    let read = |l: &Value| {
        Some(LogLine {
            at: l["timestamp"].as_str().unwrap_or_default().to_owned(),
            text: strip_ansi(l["message"].as_str()?),
        })
    };
    Some(lines.iter().filter_map(read).collect())
}

/// Couleurs du terminal (`ESC [ … m`) retirées : elles seraient illisibles dans le panneau.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next() == Some('[') {
                while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
            }
        } else if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

/// Lecture de l'état d'un interrupteur ; `now_ms` sert à convertir un minuteur en échéance.
pub type ToggleParser = fn(&Value, i64) -> Option<(bool, Option<i64>)>;

pub fn toggle_state(app: &str, action: &str) -> Option<(Request, ToggleParser)> {
    match (app, action) {
        ("pihole", "pause_blocking") => Some((get("/dns/blocking"), pihole_blocking)),
        ("transmission", "alt_speed") => Some((
            post("/rpc", json!({ "method": "session-get" })),
            transmission_normal_speed,
        )),
        ("qbittorrent", "alt_speed") => Some((get("/transfer/speedLimitsMode"), |v, _| Some((v.as_u64()? == 0, None)))),
        ("sabnzbd", "pause_resume") => Some((get("?mode=queue&output=json"), |v, _| {
            Some((!v["queue"]["paused"].as_bool()?, None))
        })),
        ("deluge", "pause_resume") => Some((deluge("core.is_session_paused"), |v, _| {
            Some((!v["result"].as_bool()?, None))
        })),
        ("nzbget", "pause_resume") => Some((get("/status"), |v, _| {
            Some((!v["result"]["DownloadPaused"].as_bool()?, None))
        })),
        _ => None,
    }
}

/// Noms notés au journal pour l'état normal et l'autre état.
pub fn toggle_ops(action: &str) -> (&'static str, &'static str) {
    match action {
        "alt_speed" => ("normal_speed", "slow_speed"),
        _ => ("resume", "pause"),
    }
}

/// `on` : état normal (blocage actif). `duration_s` ne sert qu'à suspendre.
pub fn toggle_request(app: &str, action: &str, on: bool, duration_s: Option<u32>) -> Option<Request> {
    match (app, action) {
        ("pihole", "pause_blocking") => {
            let mut body = json!({ "blocking": on });
            if let Some(seconds) = duration_s.filter(|_| !on) {
                body["timer"] = json!(seconds);
            }
            Some(post("/dns/blocking", body))
        }
        ("transmission", "alt_speed") => Some(post(
            "/rpc",
            json!({ "method": "session-set", "arguments": { "alt-speed-enabled": !on } }),
        )),
        ("qbittorrent", "alt_speed") => Some(Request {
            path: "/transfer/setSpeedLimitsMode".to_owned(),
            form: Some(format!("mode={}", u8::from(!on))),
            ..Request::default()
        }),
        ("sabnzbd", "pause_resume") => Some(get(if on {
            "?mode=resume&output=json"
        } else {
            "?mode=pause&output=json"
        })),
        ("deluge", "pause_resume") => Some(deluge(if on {
            "core.resume_session"
        } else {
            "core.pause_session"
        })),
        ("nzbget", "pause_resume") => Some(post(
            "",
            json!({ "method": if on { "resumedownload" } else { "pausedownload" }, "params": [] }),
        )),
        _ => None,
    }
}

pub fn item_request(app: &str, action: &str, op: &str, id: &str) -> Option<Request> {
    if app == "truenas" {
        return truenas_item(action, op, id);
    }
    let query = match (app, action, op) {
        ("unraid", "container_power", "start") => "mutation ($id: PrefixedID!) { docker { start(id: $id) { id } } }",
        ("unraid", "container_power", "stop") => "mutation ($id: PrefixedID!) { docker { stop(id: $id) { id } } }",
        ("unraid", "container_power", "restart") => {
            "mutation ($id: PrefixedID!) { docker { restart(id: $id) { id } } }"
        }
        ("unraid", "vm_power", "start") => "mutation ($id: PrefixedID!) { vm { start(id: $id) } }",
        ("unraid", "vm_power", "stop") => "mutation ($id: PrefixedID!) { vm { stop(id: $id) } }",
        ("unraid", "vm_power", "restart") => "mutation ($id: PrefixedID!) { vm { reboot(id: $id) } }",
        ("unraid", "container_update", "update") => {
            "mutation ($id: PrefixedID!) { docker { updateContainer(id: $id) { id } } }"
        }
        _ => return None,
    };
    Some(graphql(query, Some(json!({ "id": id }))))
}

fn truenas_item(action: &str, op: &str, id: &str) -> Option<Request> {
    let vm = || id.parse::<i64>().ok().map(Value::from);
    let (method, target) = match (action, op) {
        ("app_power", "start") => ("app.start", Value::from(id)),
        ("app_power", "stop") => ("app.stop", Value::from(id)),
        ("vm_power", "start") => ("vm.start", vm()?),
        ("vm_power", "stop") => ("vm.stop", vm()?),
        ("vm_power", "restart") => ("vm.restart", vm()?),
        _ => return None,
    };
    Some(post(method, json!([target])))
}

/// Ajoute à chaque élément les opérations permises par les actions activées et par son état.
pub fn with_ops(app: &str, list: &str, enabled: &[String], mut items: Vec<Item>) -> Vec<Item> {
    for action in enabled {
        let Some(Kind::Item { list: l, ops }) = spec(app, action) else {
            continue;
        };
        let Some(action) = static_action(app, action) else {
            continue;
        };
        if l != list {
            continue;
        }
        for item in &mut items {
            let offered: Vec<Op> = ops
                .iter()
                .filter(|o| offered(o, item))
                .map(|o| Op {
                    action,
                    op: o.op,
                    confirm: o.confirm,
                })
                .collect();
            item.ops.extend(offered);
        }
    }
    items
}

/// L'identifiant d'action renvoyé au navigateur vient de cette liste, jamais de la requête.
fn static_action(app: &str, action: &str) -> Option<&'static str> {
    [
        "pause_blocking",
        "container_power",
        "container_update",
        "vm_power",
        "app_power",
    ]
    .into_iter()
    .find(|a| *a == action && spec(app, a).is_some())
}

fn offered(spec: &OpSpec, item: &Item) -> bool {
    spec.from.contains(&item.state) && (spec.op != "update" || item.update)
}

pub fn op_allowed(app: &str, action: &str, op: &str, item: &Item) -> bool {
    match spec(app, action) {
        Some(Kind::Item { ops, .. }) => ops.iter().any(|o| o.op == op && offered(o, item)),
        _ => false,
    }
}

/// État normal : vitesse réduite désactivée.
fn transmission_normal_speed(v: &Value, _: i64) -> Option<(bool, Option<i64>)> {
    Some((!v["arguments"]["alt-speed-enabled"].as_bool()?, None))
}

fn pihole_blocking(v: &Value, now_ms: i64) -> Option<(bool, Option<i64>)> {
    let on = v["blocking"].as_str()? == "enabled";
    let until = v["timer"].as_f64().map(|s| now_ms + (s * 1000.0) as i64);
    Some((on, until))
}

fn sorted(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by_key(|i| i.name.to_lowercase());
    items
}

fn unraid_containers(v: &Value) -> Option<Vec<Item>> {
    let all = v["data"]["docker"]["containers"].as_array()?;
    Some(sorted(
        all.iter()
            .filter_map(|c| {
                let name = c["names"][0].as_str()?.trim_start_matches('/');
                Some(Item {
                    id: c["id"].as_str()?.to_owned(),
                    name: name.to_owned(),
                    state: match c["state"].as_str()? {
                        "RUNNING" => State::Running,
                        "PAUSED" => State::Paused,
                        _ => State::Stopped,
                    },
                    detail: c["status"].as_str().map(str::to_owned),
                    update: c["isUpdateAvailable"].as_bool() == Some(true),
                    uptime_s: c["status"].as_str().and_then(docker_uptime),
                    temp_c: None,
                    ops: Vec::new(),
                })
            })
            .collect(),
    ))
}

/// Docker ne donne que son texte d'état (« Up 3 days (healthy) ») : durée approchée, comme lui.
fn docker_uptime(status: &str) -> Option<u64> {
    let span = status.strip_prefix("Up ")?.split(" (").next()?.trim();
    if span == "Less than a second" {
        return Some(0);
    }
    let (count, unit) = match span.strip_prefix("About ") {
        Some(unit) => (1, unit.trim_start_matches("an ").trim_start_matches("a ")),
        None => {
            let (count, unit) = span.split_once(' ')?;
            (count.parse::<u64>().ok()?, unit)
        }
    };
    let seconds = match unit.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 3_600,
        "day" => 86_400,
        "week" => 604_800,
        "month" => 2_592_000,
        "year" => 31_536_000,
        _ => return None,
    };
    Some(count * seconds)
}

fn unraid_vms(v: &Value) -> Option<Vec<Item>> {
    let all = v["data"]["vms"]["domains"].as_array()?;
    Some(sorted(
        all.iter()
            .filter_map(|d| {
                Some(Item {
                    id: d["id"].as_str()?.to_owned(),
                    name: d["name"].as_str()?.to_owned(),
                    state: match d["state"].as_str()? {
                        "RUNNING" | "IDLE" => State::Running,
                        "PAUSED" | "PMSUSPENDED" => State::Paused,
                        "CRASHED" => State::Error,
                        _ => State::Stopped,
                    },
                    detail: None,
                    update: false,
                    uptime_s: None,
                    temp_c: None,
                    ops: Vec::new(),
                })
            })
            .collect(),
    ))
}

fn unraid_disks(v: &Value) -> Option<Vec<Item>> {
    let array = &v["data"]["array"];
    let mut items = Vec::new();
    for group in ["parities", "disks", "caches"] {
        for d in array[group].as_array()? {
            let (Some(name), Some(status)) = (d["name"].as_str(), d["status"].as_str()) else {
                continue;
            };
            if status == "DISK_NP" {
                continue;
            }
            let temp_c = d["temp"].as_i64();
            let ok = status == "DISK_OK";
            items.push(Item {
                id: name.to_owned(),
                name: name.to_owned(),
                state: if ok { State::Ok } else { State::Error },
                detail: if ok {
                    temp_c.map(|t| format!("{t} °C"))
                } else {
                    Some(status.trim_start_matches("DISK_").to_lowercase())
                },
                update: false,
                uptime_s: None,
                temp_c,
                ops: Vec::new(),
            });
        }
    }
    Some(items)
}

fn truenas_apps(v: &Value) -> Option<Vec<Item>> {
    Some(sorted(
        v.as_array()?
            .iter()
            .filter_map(|a| {
                Some(Item {
                    id: a["name"].as_str()?.to_owned(),
                    name: a["name"].as_str()?.to_owned(),
                    state: match a["state"].as_str()? {
                        "RUNNING" => State::Running,
                        "STOPPED" => State::Stopped,
                        "CRASHED" => State::Error,
                        _ => State::Busy,
                    },
                    detail: a["human_version"].as_str().map(str::to_owned),
                    update: false,
                    uptime_s: None,
                    temp_c: None,
                    ops: Vec::new(),
                })
            })
            .collect(),
    ))
}

fn truenas_vms(v: &Value) -> Option<Vec<Item>> {
    Some(sorted(
        v.as_array()?
            .iter()
            .filter_map(|m| {
                Some(Item {
                    id: m["id"].as_i64()?.to_string(),
                    name: m["name"].as_str()?.to_owned(),
                    state: match m["status"]["state"].as_str()? {
                        "RUNNING" => State::Running,
                        "STOPPED" => State::Stopped,
                        "SUSPENDED" => State::Paused,
                        _ => State::Error,
                    },
                    detail: None,
                    update: false,
                    uptime_s: None,
                    temp_c: None,
                    ops: Vec::new(),
                })
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pihole_blocking_state_and_requests() {
        let (request, parse) = toggle_state("pihole", "pause_blocking").unwrap();
        assert_eq!(request.path, "/dns/blocking");
        assert_eq!(
            parse(&json!({ "blocking": "enabled", "timer": null }), 0),
            Some((true, None))
        );
        assert_eq!(
            parse(&json!({ "blocking": "disabled", "timer": 120.5 }), 1_000),
            Some((false, Some(121_500)))
        );
        let pause = toggle_request("pihole", "pause_blocking", false, Some(1800)).unwrap();
        assert_eq!(pause.body, Some(json!({ "blocking": false, "timer": 1800 })));
        let resume = toggle_request("pihole", "pause_blocking", true, Some(1800)).unwrap();
        assert_eq!(resume.body, Some(json!({ "blocking": true })));
    }

    #[test]
    fn simple_toggles_and_commands() {
        let (read, parse) = toggle_state("transmission", "alt_speed").unwrap();
        assert_eq!(read.body, Some(json!({ "method": "session-get" })));
        let turtle = json!({ "result": "success", "arguments": { "alt-speed-enabled": true } });
        assert_eq!(parse(&turtle, 0), Some((false, None)));
        let slow = toggle_request("transmission", "alt_speed", false, None).unwrap();
        assert_eq!(slow.body.unwrap()["arguments"]["alt-speed-enabled"], true);
        let (_, parse) = toggle_state("deluge", "pause_resume").unwrap();
        assert_eq!(
            parse(&json!({ "result": true, "error": null, "id": 1 }), 0),
            Some((false, None))
        );
        let resume = toggle_request("deluge", "pause_resume", true, None).unwrap();
        assert_eq!(resume.body.unwrap()["method"], "core.resume_session");
        let (read, parse) = toggle_state("nzbget", "pause_resume").unwrap();
        assert_eq!((read.path.as_str(), read.body), ("/status", None));
        assert_eq!(
            parse(&json!({ "result": { "DownloadPaused": false } }), 0),
            Some((true, None))
        );
        let pause = toggle_request("nzbget", "pause_resume", false, None).unwrap();
        assert_eq!(pause.body, Some(json!({ "method": "pausedownload", "params": [] })));
        assert!(matches!(
            spec("nzbget", "pause_resume"),
            Some(Kind::Toggle { timed: false })
        ));
        assert_eq!(toggle_ops("alt_speed"), ("normal_speed", "slow_speed"));

        let (read, parse) = toggle_state("qbittorrent", "alt_speed").unwrap();
        assert_eq!(read.path, "/transfer/speedLimitsMode");
        assert_eq!(parse(&json!(1), 0), Some((false, None)));
        let slow = toggle_request("qbittorrent", "alt_speed", false, None).unwrap();
        assert_eq!(
            (slow.path.as_str(), slow.form.as_deref(), slow.body),
            ("/transfer/setSpeedLimitsMode", Some("mode=1"), None)
        );
        let (_, parse) = toggle_state("sabnzbd", "pause_resume").unwrap();
        assert_eq!(parse(&json!({ "queue": { "paused": true } }), 0), Some((false, None)));
        assert_eq!(
            toggle_request("sabnzbd", "pause_resume", true, None).unwrap().path,
            "?mode=resume&output=json"
        );

        let sonarr = (command("sonarr", "search_missing").unwrap().build)(None);
        assert_eq!(
            sonarr[0].body,
            Some(json!({ "name": "MissingEpisodeSearch", "monitored": true }))
        );
        let radarr = (command("radarr", "search_missing").unwrap().build)(None);
        assert_eq!(radarr[0].body, Some(json!({ "name": "MissingMoviesSearch" })));
        let plex = (command("plex", "library_scan").unwrap().build)(None);
        assert_eq!(
            (plex[0].path.as_str(), &plex[0].body),
            ("/library/sections/all/refresh", &None)
        );
        assert_eq!(
            (command("jellyfin", "library_scan").unwrap().build)(None)[0].path,
            "/Library/Refresh"
        );

        let lidarr = command("lidarr", "search_missing").unwrap();
        let requests = (lidarr.build)(None);
        assert_eq!(requests[0].body, Some(json!({ "name": "MissingAlbumSearch" })));
        let bazarr = command("bazarr", "search_missing").unwrap();
        assert_eq!(bazarr.read.as_ref().map(|r| r.path.as_str()), Some("/system/tasks"));
        let tasks =
            json!({ "data": [{ "job_id": "wanted_search_missing_subtitles_movies" }, { "job_id": "update_series" }] });
        let requests = (bazarr.build)(Some(&tasks));
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].body,
            Some(json!({ "taskid": "wanted_search_missing_subtitles_movies" }))
        );
        assert!((bazarr.build)(Some(&json!({ "data": [] }))).is_empty());
        let scan = (command("navidrome", "library_scan").unwrap().build)(None);
        assert_eq!(
            (scan[0].path.as_str(), &scan[0].body),
            ("/startScan?v=1.16.1&c=horizon&f=json", &None)
        );
        assert!(command("emby", "restart").is_none());
    }

    #[test]
    fn unraid_lists_and_allowed_operations() {
        let containers = json!({ "data": { "docker": { "containers": [
            { "id": "c:2", "names": ["/sonarr"], "state": "EXITED", "status": "Exited (0) 2 hours ago" },
            { "id": "c:1", "names": ["/plex"], "state": "RUNNING", "status": "Up 3 days" },
        ] } } });
        let items = (list("unraid", "containers").unwrap().parse)(&containers).unwrap();
        let items = with_ops("unraid", "containers", &["container_power".to_owned()], items);
        assert_eq!(items[0].name, "plex");
        assert_eq!((items[0].uptime_s, items[1].uptime_s), (Some(3 * 86_400), None));
        let ops: Vec<&str> = items[0].ops.iter().map(|o| o.op).collect();
        assert_eq!(ops, ["restart", "stop"]);
        assert!(items[0].ops.iter().all(|o| o.confirm));
        assert_eq!(items[1].ops.len(), 1);
        assert!(!items[1].ops[0].confirm);

        let fresh = (list("unraid", "containers").unwrap().parse)(&containers).unwrap();
        let none = with_ops("unraid", "containers", &["vm_power".to_owned()], fresh);
        assert!(none.iter().all(|i| i.ops.is_empty()));
        assert!(op_allowed("unraid", "container_power", "start", &none[1]));
        assert!(!op_allowed("unraid", "container_power", "start", &none[0]));
        assert!(!op_allowed("unraid", "container_power", "remove", &none[1]));
        assert!(
            !op_allowed("unraid", "container_update", "update", &none[0]),
            "sans nouvelle image"
        );

        let outdated = json!({ "data": { "docker": { "containers": [
            { "id": "c:1", "names": ["/plex"], "state": "RUNNING", "status": "Up", "isUpdateAvailable": true },
            { "id": "c:2", "names": ["/sonarr"], "state": "RUNNING", "status": "Up", "isUpdateAvailable": false },
        ] } } });
        let enabled = ["container_power".to_owned(), "container_update".to_owned()];
        let items = with_ops(
            "unraid",
            "containers",
            &enabled,
            (list("unraid", "containers").unwrap().parse)(&outdated).unwrap(),
        );
        let ops: Vec<&str> = items[0].ops.iter().map(|o| o.op).collect();
        assert_eq!(ops, ["restart", "stop", "update"]);
        assert!(items[1].ops.iter().all(|o| o.op != "update"));
        assert!(op_allowed("unraid", "container_update", "update", &items[0]));
        let update = item_request("unraid", "container_update", "update", "c:1").unwrap();
        assert!(update.graphql.unwrap().contains("updateContainer(id: $id)"));
        assert!(list("unraid", "containers").unwrap().request.older.is_some());

        let request = item_request("unraid", "vm_power", "restart", "vm:9").unwrap();
        assert!(request.graphql.unwrap().contains("reboot(id: $id)"));
        assert_eq!(request.body, Some(json!({ "id": "vm:9" })));
        assert!(item_request("unraid", "container_power", "remove", "c:1").is_none());

        let disks = json!({ "data": { "array": {
            "parities": [{ "name": "parity", "status": "DISK_OK", "temp": 38 }],
            "disks": [{ "name": "disk1", "status": "DISK_DSBL", "temp": null }, { "name": "disk2", "status": "DISK_NP" }],
            "caches": [{ "name": "cache", "status": "DISK_OK", "temp": null }] } } });
        let disks = (list("unraid", "disks").unwrap().parse)(&disks).unwrap();
        assert_eq!(disks.len(), 3);
        assert_eq!(disks[0].detail.as_deref(), Some("38 °C"));
        assert_eq!(disks[0].temp_c, Some(38));
        assert_eq!(
            (disks[1].state, disks[1].detail.as_deref()),
            (State::Error, Some("dsbl"))
        );
    }

    #[test]
    fn docker_uptime_reads_the_status_text() {
        assert_eq!(docker_uptime("Up 3 days (healthy)"), Some(3 * 86_400));
        assert_eq!(docker_uptime("Up About an hour"), Some(3_600));
        assert_eq!(docker_uptime("Up About a minute"), Some(60));
        assert_eq!(docker_uptime("Up 1 second"), Some(1));
        assert_eq!(docker_uptime("Up Less than a second"), Some(0));
        assert_eq!(docker_uptime("Up 2 weeks (Paused)"), Some(2 * 604_800));
        assert_eq!(docker_uptime("Exited (0) 2 hours ago"), None);
        assert_eq!(docker_uptime("Up"), None);
    }

    #[test]
    fn truenas_apps_and_vms() {
        let apps = json!([
            { "name": "plex", "state": "RUNNING", "human_version": "1.41.3_1.2.0" },
            { "name": "immich", "state": "DEPLOYING" },
            { "name": "nextcloud", "state": "CRASHED" },
        ]);
        let plan = list("truenas", "apps").unwrap();
        assert_eq!(plan.request.path, "app.query");
        let items = with_ops(
            "truenas",
            "apps",
            &["app_power".to_owned()],
            (plan.parse)(&apps).unwrap(),
        );
        let summary: Vec<(&str, State, Vec<&str>)> = items
            .iter()
            .map(|i| (i.name.as_str(), i.state, i.ops.iter().map(|o| o.op).collect()))
            .collect();
        assert_eq!(
            summary,
            [
                ("immich", State::Busy, vec![]),
                ("nextcloud", State::Error, vec!["start"]),
                ("plex", State::Running, vec!["stop"]),
            ]
        );
        assert!(!op_allowed("truenas", "app_power", "restart", &items[2]));
        let stop = item_request("truenas", "app_power", "stop", "plex").unwrap();
        assert_eq!((stop.path.as_str(), stop.body), ("app.stop", Some(json!(["plex"]))));

        let vms = json!([{ "id": 3, "name": "HomeAssistant", "status": { "state": "STOPPED" } }]);
        let items = (list("truenas", "vms").unwrap().parse)(&vms).unwrap();
        assert_eq!((items[0].id.as_str(), items[0].state), ("3", State::Stopped));
        let restart = item_request("truenas", "vm_power", "restart", "3").unwrap();
        assert_eq!((restart.path.as_str(), restart.body), ("vm.restart", Some(json!([3]))));
        assert!(item_request("truenas", "vm_power", "start", "abc").is_none());
        assert!(item_request("truenas", "app_power", "restart", "plex").is_none());
    }

    #[test]
    fn container_logs_lose_their_colors() {
        assert!(logs("unraid", "containers", "abc:1").is_some());
        assert!(logs("unraid", "vms", "abc:1").is_none());
        let body = json!({ "data": { "docker": { "logs": { "lines": [
            { "timestamp": "2026-12-22T10:00:00Z", "message": "\u{1b}[32mINFO\u{1b}[0m prêt" }, { "timestamp": null }
        ] } } } });
        let lines = unraid_logs(&body).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "INFO prêt");
    }
}
