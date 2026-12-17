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
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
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
}

pub struct OpSpec {
    pub op: &'static str,
    pub from: &'static [State],
    pub confirm: bool,
}

pub enum Kind {
    /// État basculé depuis la tuile (blocage Pi-hole).
    Toggle,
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

pub fn spec(app: &str, action: &str) -> Option<Kind> {
    match (app, action) {
        ("pihole", "pause_blocking") => Some(Kind::Toggle),
        ("unraid", "container_power") => Some(Kind::Item {
            list: "containers",
            ops: POWER,
        }),
        ("unraid", "vm_power") => Some(Kind::Item {
            list: "vms",
            ops: POWER,
        }),
        _ => None,
    }
}

const UNRAID_CONTAINERS: &str = "query { docker { containers { id names state status } } }";
const UNRAID_VMS: &str = "query { vms { domains { id name state } } }";
const UNRAID_DISKS: &str =
    "query { array { parities { name status temp } disks { name status temp } caches { name status temp } } }";

pub struct ListPlan {
    pub request: Request,
    pub parse: fn(&Value) -> Option<Vec<Item>>,
}

fn graphql(query: &'static str, body: Option<Value>) -> Request {
    Request {
        path: String::new(),
        graphql: Some(query),
        body,
        fallback: None,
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
        ("unraid", "containers") => plan(UNRAID_CONTAINERS, unraid_containers),
        ("unraid", "vms") => plan(UNRAID_VMS, unraid_vms),
        ("unraid", "disks") => plan(UNRAID_DISKS, unraid_disks),
        _ => None,
    }
}

/// Lecture de l'état d'un interrupteur ; `now_ms` sert à convertir un minuteur en échéance.
pub type ToggleParser = fn(&Value, i64) -> Option<(bool, Option<i64>)>;

pub fn toggle_state(app: &str, action: &str) -> Option<(Request, ToggleParser)> {
    match (app, action) {
        ("pihole", "pause_blocking") => Some((
            Request {
                path: "/dns/blocking".to_owned(),
                graphql: None,
                body: None,
                fallback: None,
            },
            pihole_blocking,
        )),
        _ => None,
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
            Some(Request {
                path: "/dns/blocking".to_owned(),
                graphql: None,
                body: Some(body),
                fallback: None,
            })
        }
        _ => None,
    }
}

pub fn item_request(app: &str, action: &str, op: &str, id: &str) -> Option<Request> {
    let query = match (app, action, op) {
        ("unraid", "container_power", "start") => "mutation ($id: PrefixedID!) { docker { start(id: $id) { id } } }",
        ("unraid", "container_power", "stop") => "mutation ($id: PrefixedID!) { docker { stop(id: $id) { id } } }",
        ("unraid", "container_power", "restart") => {
            "mutation ($id: PrefixedID!) { docker { restart(id: $id) { id } } }"
        }
        ("unraid", "vm_power", "start") => "mutation ($id: PrefixedID!) { vm { start(id: $id) } }",
        ("unraid", "vm_power", "stop") => "mutation ($id: PrefixedID!) { vm { stop(id: $id) } }",
        ("unraid", "vm_power", "restart") => "mutation ($id: PrefixedID!) { vm { reboot(id: $id) } }",
        _ => return None,
    };
    Some(graphql(query, Some(json!({ "id": id }))))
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
            item.ops
                .extend(ops.iter().filter(|o| o.from.contains(&item.state)).map(|o| Op {
                    action,
                    op: o.op,
                    confirm: o.confirm,
                }));
        }
    }
    items
}

/// L'identifiant d'action renvoyé au navigateur vient de cette liste, jamais de la requête.
fn static_action(app: &str, action: &str) -> Option<&'static str> {
    ["pause_blocking", "container_power", "vm_power"]
        .into_iter()
        .find(|a| *a == action && spec(app, a).is_some())
}

pub fn op_allowed(app: &str, action: &str, op: &str, state: State) -> bool {
    match spec(app, action) {
        Some(Kind::Item { ops, .. }) => ops.iter().any(|o| o.op == op && o.from.contains(&state)),
        _ => false,
    }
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
                    ops: Vec::new(),
                })
            })
            .collect(),
    ))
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
            let temp = d["temp"].as_i64().map(|t| format!("{t} °C"));
            let ok = status == "DISK_OK";
            items.push(Item {
                id: name.to_owned(),
                name: name.to_owned(),
                state: if ok { State::Ok } else { State::Error },
                detail: if ok {
                    temp
                } else {
                    Some(status.trim_start_matches("DISK_").to_lowercase())
                },
                ops: Vec::new(),
            });
        }
    }
    Some(items)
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
    fn unraid_lists_and_allowed_operations() {
        let containers = json!({ "data": { "docker": { "containers": [
            { "id": "c:2", "names": ["/sonarr"], "state": "EXITED", "status": "Exited (0) 2 hours ago" },
            { "id": "c:1", "names": ["/plex"], "state": "RUNNING", "status": "Up 3 days" },
        ] } } });
        let items = (list("unraid", "containers").unwrap().parse)(&containers).unwrap();
        let items = with_ops("unraid", "containers", &["container_power".to_owned()], items);
        assert_eq!(items[0].name, "plex");
        let ops: Vec<&str> = items[0].ops.iter().map(|o| o.op).collect();
        assert_eq!(ops, ["restart", "stop"]);
        assert!(items[0].ops.iter().all(|o| o.confirm));
        assert_eq!(items[1].ops.len(), 1);
        assert!(!items[1].ops[0].confirm);

        let fresh = (list("unraid", "containers").unwrap().parse)(&containers).unwrap();
        let none = with_ops("unraid", "containers", &["vm_power".to_owned()], fresh);
        assert!(none.iter().all(|i| i.ops.is_empty()));
        assert!(op_allowed("unraid", "container_power", "start", State::Stopped));
        assert!(!op_allowed("unraid", "container_power", "start", State::Running));
        assert!(!op_allowed("unraid", "container_power", "remove", State::Stopped));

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
        assert_eq!(
            (disks[1].state, disks[1].detail.as_deref()),
            (State::Error, Some("dsbl"))
        );
    }
}
