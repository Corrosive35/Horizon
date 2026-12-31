use serde_json::{Value, json};

use super::{Ctx, Label, Parser, Plan, Request, Stat, Tone, Unit, len, num, percent, text, ymd};

const ENTITIES_MAX: usize = 6;
const CERT_WARNING_DAYS: i64 = 14;
const NAMED_MAX: usize = 3;
const BINARY_UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
/// Notifications lues en une page : au-delà, la tuile affiche « 50+ ».
const GITHUB_PAGE: usize = 50;

const UNRAID_ARRAY: &str = "query { array { state capacity { kilobytes { used total } } } }";
const UNRAID_DISKS: &str = "query { array { disks { status temp } parities { status temp } } }";
const UNRAID_CONTAINERS: &str = "query { docker { containers { state isUpdateAvailable } } }";
const UNRAID_CONTAINERS_OLD: &str = "query { docker { containers { state } } }";
const UNRAID_NOTIFICATIONS: &str = "query { notifications { overview { unread { info warning alert } } } }";
const UNRAID_PARITY: &str = "query { array { parityCheckStatus { status progress errors } } }";
const UNRAID_UPS: &str =
    "query { upsDevices { name status battery { chargeLevel estimatedRuntime } power { loadPercentage } } }";
const UNRAID_SYSTEM: &str = "query { metrics { cpu { percentTotal } memory { percentTotal } } }";

fn get(path: impl Into<String>) -> Request {
    Request {
        path: path.into(),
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

/// Chemin d'une version récente de l'app, et celui d'avant, essayé quand le premier répond 404.
fn get_or(path: &str, older: &'static str) -> Request {
    Request {
        fallback: Some(older),
        ..get(path)
    }
}

/// Un widget de type liste n'a que des lignes (`lists::rows`).
fn no_stats(_: &[Value]) -> Option<Vec<Stat>> {
    Some(Vec::new())
}

/// Glances 5 sert `/api/5` ; Glances 4, encore répandu, `/api/4`.
fn glances(latest: &'static str, older: &'static str, parse: Parser) -> Option<Plan> {
    Some(Plan {
        requests: vec![Request {
            path: latest.to_owned(),
            fallback: Some(older),
            ..Request::default()
        }],
        parse,
    })
}

/// Lecture par appel RPC en `POST` : seule la méthode écrite ici part vers l'application.
fn rpc(path: &str, body: Value, parse: Parser) -> Option<Plan> {
    Some(Plan {
        requests: vec![post(path, body)],
        parse,
    })
}

/// Requête GraphQL avec un champ récent ; `older`, sans lui, sert aux versions plus anciennes de l'app.
fn graphql_or(query: &'static str, older: &'static str, parse: Parser) -> Option<Plan> {
    Some(Plan {
        requests: vec![Request {
            graphql: Some(query),
            older: Some(older),
            ..Request::default()
        }],
        parse,
    })
}

fn subsonic(method: &str) -> String {
    format!("/{method}?v=1.16.1&c=horizon&f=json")
}

fn one(path: impl Into<String>, parse: Parser) -> Option<Plan> {
    Some(Plan {
        requests: vec![get(path)],
        parse,
    })
}

fn graphql(query: &'static str, parse: Parser) -> Option<Plan> {
    Some(Plan {
        requests: vec![Request {
            graphql: Some(query),
            ..Request::default()
        }],
        parse,
    })
}

pub fn plan(app: &str, widget: &str, ctx: &Ctx) -> Option<Plan> {
    match (app, widget) {
        ("sonarr" | "radarr" | "lidarr", "queue") => one("/queue?pageSize=1", arr_queue),
        ("sonarr" | "radarr" | "lidarr", "calendar") => one(
            format!("/calendar?start={}&end={}", ymd(ctx.today), ymd(ctx.today + 7)),
            arr_calendar,
        ),
        ("sonarr" | "radarr" | "lidarr", "upcoming") => {
            let include = match app {
                "sonarr" => "&includeSeries=true",
                "lidarr" => "&includeArtist=true",
                _ => "",
            };
            one(
                format!(
                    "/calendar?start={}&end={}{include}",
                    ymd(ctx.today),
                    ymd(ctx.today + 14)
                ),
                no_stats,
            )
        }
        ("sonarr" | "radarr" | "lidarr", "missing") => one("/wanted/missing?pageSize=1&monitored=true", arr_missing),
        ("sonarr" | "radarr" | "prowlarr" | "lidarr", "health") => one("/health", arr_health),
        ("bazarr", "missing") => one("/badges", bazarr_missing),
        ("bazarr", "health") => one("/badges", bazarr_health),
        ("tautulli", "activity") => one("?cmd=get_activity", tautulli_activity),
        ("tautulli", "sessions") => one("?cmd=get_activity", no_stats),
        ("emby", "sessions") => one("/Sessions", no_stats),
        ("emby", "now_playing") => one("/Sessions", jellyfin_now_playing),
        ("emby", "library") => one("/Items/Counts", jellyfin_library),
        ("navidrome", "now_playing") => one(subsonic("getNowPlaying"), navidrome_now_playing),
        ("navidrome", "library") => one(subsonic("getScanStatus"), navidrome_library),
        ("grafana", "alerts") => one("/prometheus/grafana/api/v1/alerts", grafana_alerts),
        ("glances", "system") => glances("/5/quicklook", "/4/quicklook", glances_system),
        ("glances", "disks") => glances("/5/fs", "/4/fs", glances_disks),
        ("scrutiny", "disks") => one("/summary", scrutiny_disks),
        ("truenas", "pools") => rpc("pool.query", json!([]), truenas_pools),
        ("truenas", "alerts") => rpc("alert.list", json!([]), truenas_alerts),
        ("truenas", "apps") => rpc("app.query", json!([]), truenas_apps),
        ("frigate", "cameras") => one("/stats", frigate_cameras),
        ("frigate", "detectors") => one("/stats", frigate_detectors),
        ("frigate", "reviews") => one("/review/summary", frigate_reviews),
        ("speedtest-tracker", "latest") => one("/results/latest", speedtest_latest),
        ("traefik", "overview") => one("/overview", traefik_overview),
        ("proxmox-backup-server", "datastores") => one("/status/datastore-usage", pbs_datastores),
        ("proxmox-backup-server", "tasks") => one(
            format!(
                "/nodes/localhost/tasks?errors=1&limit=200&since={}",
                (ctx.today - 1) * 86_400
            ),
            pbs_tasks,
        ),
        ("mealie", "today") => one("/households/mealplans/today", mealie_today),
        ("mealie", "recipes") => one("/households/statistics", mealie_recipes),
        ("opnsense", "gateways") => one("/routes/gateway/status", opnsense_gateways),
        ("opnsense", "memory") => one("/diagnostics/system/system_resources", opnsense_memory),
        ("transmission", "transfer") => rpc("/rpc", json!({ "method": "session-stats" }), transmission_transfer),
        ("transmission", "torrents") => rpc("/rpc", json!({ "method": "session-stats" }), transmission_torrents),
        ("transmission", "downloads") => rpc(
            "/rpc",
            json!({ "method": "torrent-get", "arguments": { "fields": ["name", "status", "percentDone"] } }),
            no_stats,
        ),
        ("deluge", "transfer") => rpc("", deluge_update(), deluge_transfer),
        ("deluge", "torrents") => rpc("", deluge_update(), deluge_torrents),
        ("nzbget", "queue") => one("/status", nzbget_queue),
        ("nzbget", "disk") => one("/status", nzbget_disk),
        ("prowlarr", "indexers") => Some(Plan {
            requests: vec![get("/indexer"), get("/indexerstatus")],
            parse: prowlarr_indexers,
        }),
        ("jellyfin", "now_playing") => one("/Sessions?activeWithinSeconds=60", jellyfin_now_playing),
        ("jellyfin", "sessions") => one("/Sessions?activeWithinSeconds=60", no_stats),
        ("jellyfin", "library") => one("/Items/Counts", jellyfin_library),
        ("plex", "now_playing") => one("/status/sessions", plex_now_playing),
        ("plex", "sessions") => one("/status/sessions", no_stats),
        ("pihole", "summary") => Some(Plan {
            requests: vec![get("/stats/summary"), get("/dns/blocking")],
            parse: pihole_summary,
        }),
        ("pihole", "top_blocked") => one("/stats/top_domains?blocked=true&count=1", pihole_top_blocked),
        ("adguard-home", "summary") => Some(Plan {
            requests: vec![get("/stats"), get("/status")],
            parse: adguard_summary,
        }),
        ("uptime-kuma", "monitors") => one("", kuma_monitors),
        ("uptime-kuma", "certificates") => one("", kuma_certificates),
        ("sabnzbd", "queue") => one("?mode=queue&output=json", sabnzbd_queue),
        ("sabnzbd", "volume") => one("?mode=server_stats&output=json", sabnzbd_volume),
        ("qbittorrent", "transfer") => one("/transfer/info", qbittorrent_transfer),
        ("qbittorrent", "downloading") => one("/torrents/info?filter=downloading", qbittorrent_downloading),
        ("qbittorrent", "downloads") => one("/torrents/info?filter=downloading", no_stats),
        ("proxmox", "overview") => one("/cluster/resources", proxmox_overview),
        ("proxmox", "node") => one("/cluster/resources?type=node", proxmox_node),
        ("proxmox", "storage") => one("/cluster/resources?type=storage", proxmox_storage),
        ("portainer", "environments") => one("/endpoints", portainer_environments),
        ("portainer", "containers") => one("/endpoints", portainer_containers),
        ("nextcloud", "active_users") => one("?format=json", nextcloud_users),
        ("nextcloud", "storage") => one("?format=json", nextcloud_storage),
        ("nextcloud", "system") => one("?format=json", nextcloud_system),
        ("immich", "statistics") => one("/server/statistics", immich_statistics),
        ("immich", "storage") => one("/server/storage", immich_storage),
        ("paperless-ngx", "statistics") => one("/statistics/", paperless_statistics),
        ("seerr", "requests") => one("/request/count", seerr_requests),
        ("syncthing", "devices") => one("/system/connections", syncthing_devices),
        ("syncthing", "folders") => one("/db/completion", syncthing_folders),
        ("audiobookshelf", "libraries") => one("/libraries", audiobookshelf_libraries),
        ("audiobookshelf", "in_progress") => one("/me/items-in-progress", audiobookshelf_in_progress),
        ("authentik", "version") => one("/admin/version/", authentik_version),
        ("authentik", "users") => one("/core/users/?is_active=true&page_size=1", authentik_users),
        ("forgejo" | "gitea", "notifications") => one("/notifications/new", forge_notifications),
        ("forgejo" | "gitea", "pull_requests") => one(
            "/repos/issues/search?type=pulls&state=open&limit=50",
            forge_pull_requests,
        ),
        ("forgejo" | "gitea", "workflow") => repo_plan(ctx, "/actions/runs?limit=1", forge_workflow),
        ("github", "notifications") => one(format!("/notifications?per_page={GITHUB_PAGE}"), github_notifications),
        ("github", "pull_requests") => Some(Plan {
            requests: vec![
                get(github_search("is:pr is:open review-requested:@me")),
                get(github_search("is:pr is:open author:@me")),
            ],
            parse: github_pull_requests,
        }),
        ("github", "issues") => one(github_search("is:issue is:open assignee:@me"), github_issues),
        ("github", "workflow") => repo_plan(ctx, "/actions/runs?per_page=1", github_workflow),
        ("github", "repository") => repo_plan(ctx, "", github_repository),
        ("mailcow", "containers") => one("/get/status/containers", mailcow_containers),
        ("mailcow", "queue") => one("/get/mailq/all", mailcow_queue),
        ("mailcow", "quarantine") => one("/get/quarantine/all", mailcow_quarantine),
        ("mailcow", "mailboxes") => one("/get/mailbox/all", mailcow_mailboxes),
        ("mailcow", "spam") => one("/get/logs/rspamd-stats", mailcow_spam),
        ("mailcow", "bans") => one("/get/fail2ban", mailcow_bans),
        ("mailcow", "storage") => one("/get/status/vmail", mailcow_storage),
        ("mailcow", "syncjobs") => one("/get/syncjobs/all/no_log", mailcow_syncjobs),
        ("whats-up-docker", "updates") => one("/containers", wud_updates),
        ("beszel", "systems") => one(
            "/collections/systems/records?perPage=500&fields=status,info",
            beszel_systems,
        ),
        ("beszel", "alerts") => one(
            "/collections/alerts/records?filter=triggered%3Dtrue&perPage=1&fields=id",
            beszel_alerts,
        ),
        ("gotify", "messages") => one("/message?limit=100", gotify_messages),
        ("mail-in-a-box", "status") => rpc("/system/status", json!({}), miab_status),
        ("mailpit", "messages") => one("/info", mailpit_messages),
        ("nginx-proxy-manager", "proxy_hosts") => one("/reports/hosts", npm_hosts),
        ("nginx-proxy-manager", "certificates") => one("/nginx/certificates", npm_certificates),
        ("home-assistant", "entities") => Some(Plan {
            requests: entity_ids(ctx)
                .into_iter()
                .map(|id| get(format!("/states/{id}")))
                .collect(),
            parse: home_assistant_entities,
        }),
        ("unraid", "array") => graphql(UNRAID_ARRAY, unraid_array),
        ("unraid", "disks") => graphql(UNRAID_DISKS, unraid_disks),
        ("unraid", "containers") => graphql_or(UNRAID_CONTAINERS, UNRAID_CONTAINERS_OLD, unraid_containers),
        ("unraid", "notifications") => graphql(UNRAID_NOTIFICATIONS, unraid_notifications),
        ("unraid", "parity") => graphql(UNRAID_PARITY, unraid_parity),
        ("unraid", "system") => graphql(UNRAID_SYSTEM, unraid_system),
        ("unraid", "ups") => graphql(UNRAID_UPS, unraid_ups),
        ("slskd", "status") => one("/application", slskd_status),
        ("slskd", "transfers") => Some(Plan {
            requests: vec![get("/transfers/downloads"), get("/transfers/uploads")],
            parse: slskd_transfers,
        }),
        ("dockhand", "containers") => one("/dashboard/stats", dockhand_containers),
        ("arcane", "containers") => Some(Plan {
            requests: vec![
                get_or("/agents/0/containers/counts", "/environments/0/containers/counts"),
                get_or(
                    "/agents/0/images/updates/summary",
                    "/environments/0/image-updates/summary",
                ),
            ],
            parse: arcane_containers,
        }),
        ("komodo", "containers") => komodo("GetDockerContainersSummary", komodo_containers),
        ("komodo", "stacks") => komodo("GetStacksSummary", komodo_stacks),
        ("komodo", "servers") => komodo("GetServersSummary", komodo_servers),
        ("freshrss", "unread") => Some(Plan {
            requests: vec![
                get("/reader/api/0/unread-count?output=json"),
                get("/reader/api/0/subscription/list?output=json"),
            ],
            parse: freshrss_unread,
        }),
        ("miniflux", "unread") => one("/feeds/counters", miniflux_unread),
        ("karakeep", "bookmarks") => one("/users/me/stats", karakeep_bookmarks),
        ("komga", "library") => Some(Plan {
            requests: vec![
                get("/libraries"),
                post("/series/list?size=1", json!({})),
                post("/books/list?size=1", json!({})),
            ],
            parse: komga_library,
        }),
        ("kavita", "library") => one("/Stats/server/stats", kavita_library),
        ("ntfy", "latest") => Some(Plan {
            requests: topic(ctx)
                .map(|t| get(format!("/{t}/json?poll=1&since=latest")))
                .into_iter()
                .collect(),
            parse: no_stats,
        }),
        ("healthchecks", "checks") => one("/checks/", healthchecks_checks),
        ("gatus", "endpoints") => one("/endpoints/statuses", gatus_endpoints),
        ("backrest", "plans") => rpc("/GetSummaryDashboard", json!({}), backrest_plans),
        ("gluetun", "vpn") => Some(Plan {
            requests: vec![get_or("/vpn/status", "/openvpn/status"), get("/publicip/ip")],
            parse: gluetun_vpn,
        }),
        ("vikunja", "tasks") => Some(Plan {
            requests: vec![get_or(
                "/tasks?filter=done%3Dfalse&sort_by=due_date&order_by=asc&per_page=50",
                "/tasks/all?filter=done%3Dfalse&sort_by=due_date&order_by=asc&per_page=50",
            )],
            parse: no_stats,
        }),
        ("romm", "library") => one("/stats", romm_library),
        ("changedetection", "changes") => one("/watch", changedetection_changes),
        ("n8n", "executions") => one("/executions?limit=50", n8n_executions),
        ("n8n", "workflows") => one("/workflows?active=true&limit=250", n8n_workflows),
        ("ollama", "models") => one("/tags", ollama_models),
        ("ollama", "running") => one("/ps", no_stats),
        ("unit3d", "ratio") => one("/user", unit3d_ratio),
        ("unit3d", "transfer") => one("/user", unit3d_transfer),
        ("unit3d", "torrents") => one("/user", unit3d_torrents),
        ("unit3d", "account") => one("/user", unit3d_account),
        ("autobrr", "releases") => one("/release/stats", autobrr_releases),
        ("autobrr", "irc") => one("/irc", autobrr_irc),
        ("qui", "transfer") => one("/torrents/cross-instance?limit=1", qui_transfer),
        ("qui", "torrents") => one("/torrents/cross-instance?limit=1", qui_torrents),
        ("qui", "instances") => one("/instances", qui_instances),
        ("tdarr", "queue") => rpc("/cruddb", tdarr_statistics(), tdarr_queue),
        ("tdarr", "savings") => rpc("/cruddb", tdarr_statistics(), tdarr_savings),
        ("maintainerr", "reclaimable") => one("/storage-metrics", maintainerr_reclaimable),
        ("maintainerr", "cleaned") => one("/storage-metrics", maintainerr_cleaned),
        ("c411", "ratio") => one("/user/profile", c411_ratio),
        ("c411", "transfer") => one("/user/profile", c411_transfer),
        ("c411", "freeleech") => one("/user/profile", c411_freeleech),
        ("c411", "account") => one("/user/profile", c411_account),
        ("jellystat", "views") => one("/getViewsByLibraryType?days=30", jellystat_views),
        ("photoprism", "library") => one("/config", photoprism_library),
        ("calibre-web", "library") => one("/stats", calibre_web_library),
        ("kapowarr", "library") => one("/volumes/stats", kapowarr_library),
        ("wizarr", "invitations") => one("/status", wizarr_invitations),
        ("linkding", "bookmarks") => Some(Plan {
            requests: vec![get("/bookmarks/?limit=1"), get("/bookmarks/?limit=1&q=%21unread")],
            parse: linkding_bookmarks,
        }),
        ("bookstack", "content") => Some(Plan {
            requests: vec![get("/books?count=1"), get("/pages?count=1")],
            parse: bookstack_content,
        }),
        ("trilium", "notes") => one("/metrics?format=json", trilium_notes),
        ("tandoor", "today") => {
            let day = ymd(ctx.today);
            one(format!("/meal-plan/?from_date={day}&to_date={day}"), mealie_today)
        }
        ("tandoor", "recipes") => one("/recipe/?page_size=1", tandoor_recipes),
        ("grocy", "stock") => one("/stock/volatile", grocy_stock),
        ("homebox", "inventory") => one("/groups/statistics", homebox_inventory),
        ("homebridge", "status") => Some(Plan {
            requests: vec![get("/status/homebridge"), get("/status/homebridge/child-bridges")],
            parse: homebridge_status,
        }),
        ("evcc", "power") => one("/state", evcc_power),
        ("mainsail" | "fluidd", "printer") => one("/server/info", klipper_printer),
        ("mainsail" | "fluidd", "job") => one(
            "/printer/objects/query?print_stats&display_status&virtual_sdcard",
            klipper_job,
        ),
        ("octoprint", "job") => one("/job", octoprint_job),
        ("netdata", "alarms") => one("/info", netdata_alarms),
        ("prometheus", "targets") => one("/targets?state=active", prometheus_targets),
        ("prometheus", "alerts") => one("/alerts", prometheus_alerts),
        ("peanut", "ups") => one("/devices", peanut_ups),
        ("cup", "updates") => one("/json", cup_updates),
        ("kopia", "sources") => one("/sources", kopia_sources),
        ("technitium-dns", "stats") => one("/dashboard/stats/get?type=LastDay&utc=true", technitium_stats),
        ("netbird", "peers") => one("/peers", netbird_peers),
        ("jenkins", "jobs") => one("/json?tree=jobs%5Bname,color%5D", jenkins_jobs),
        _ => None,
    }
}

/// Identifiants d'entités Home Assistant saisis par l'administrateur (`domaine.objet`), validés avant de composer
/// un chemin.
fn entity_ids(ctx: &Ctx) -> Vec<String> {
    let raw = ctx.fields.get("entities").map_or("", String::as_str);
    raw.split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|id| {
            id.split_once('.').is_some_and(|(domain, object)| {
                [domain, object].iter().all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                })
            })
        })
        .take(ENTITIES_MAX)
        .map(str::to_owned)
        .collect()
}

fn github_search(query: &str) -> String {
    format!("/search/issues?q={}&per_page=1", query.replace(' ', "+"))
}

fn komodo(read: &str, parse: Parser) -> Option<Plan> {
    rpc("/read", json!({ "type": read, "params": {} }), parse)
}

/// Sujet ntfy saisi par l'administrateur, validé avant de composer un chemin.
fn topic<'a>(ctx: &'a Ctx) -> Option<&'a str> {
    let topic = ctx.fields.get("topic")?.trim();
    let valid = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    ((1..=64).contains(&topic.len()) && topic.bytes().all(valid)).then_some(topic)
}

/// Sans dépôt suivi valable, le widget le signale au lieu d'interroger la forge.
fn repo_plan(ctx: &Ctx, path: &str, parse: Parser) -> Option<Plan> {
    match repository(ctx) {
        Some(repo) => one(format!("/repos/{repo}{path}"), parse),
        None => Some(Plan {
            requests: Vec::new(),
            parse: github_no_repository,
        }),
    }
}

/// Dépôt `propriétaire/nom`, ou son adresse complète, validé avant de composer un chemin.
fn repository(ctx: &Ctx) -> Option<String> {
    let raw = ctx.fields.get("repository")?.trim().trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);
    let (owner, name) = if raw.contains("://") {
        let (rest, name) = raw.rsplit_once('/')?;
        (rest.rsplit_once('/')?.1, name)
    } else {
        raw.split_once("github.com/").map_or(raw, |(_, r)| r).split_once('/')?
    };
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

fn state(fr: &'static str, en: &'static str, value_fr: &str, value_en: &str) -> Stat {
    Stat {
        value: json!({ "fr": value_fr, "en": value_en }),
        ..Stat::text(fr, en, "")
    }
}

/// Deux décimales, avec la virgule en français ; une division par zéro donne « ∞ ».
fn decimal(fr: &'static str, en: &'static str, value: f64) -> Stat {
    let value = if value.is_finite() {
        format!("{value:.2}")
    } else {
        "∞".to_owned()
    };
    state(fr, en, &value.replace('.', ","), &value)
}

fn named(label: &str, value: f64, unit: Unit) -> Stat {
    Stat {
        label: Label::Text(label.to_owned()),
        ..Stat::new("", "", value, unit)
    }
}

fn ratio(fr: &'static str, en: &'static str, part: usize, total: usize) -> Stat {
    Stat::text(fr, en, format!("{part}/{total}")).tone_if(part < total, Tone::Bad)
}

fn arr_queue(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("En file", "Queued", num(&r[0], "/totalRecords")?)])
}

fn arr_calendar(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("7 prochains jours", "Next 7 days", len(&r[0], "")?)])
}

fn arr_missing(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Manquants", "Missing", num(&r[0], "/totalRecords")?)])
}

fn arr_health(r: &[Value]) -> Option<Vec<Stat>> {
    let items = r[0].as_array()?;
    let errors = items.iter().filter(|i| text(i, "/type") == Some("error")).count();
    let stat = Stat::count("Alertes", "Alerts", items.len() as f64);
    Some(vec![if errors > 0 {
        stat.tone(Tone::Bad)
    } else {
        stat.tone_if(!items.is_empty(), Tone::Warn)
    }])
}

fn prowlarr_indexers(r: &[Value]) -> Option<Vec<Stat>> {
    let enabled = r[0].as_array()?.iter().filter(|i| i["enable"] == true).count();
    let failing = r[1].as_array()?.iter().filter(|s| !s["disabledTill"].is_null()).count();
    Some(vec![
        Stat::count("Actifs", "Enabled", enabled as f64),
        Stat::count("En échec", "Failing", failing as f64).tone_if(failing > 0, Tone::Bad),
    ])
}

fn bazarr_missing(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Épisodes", "Episodes", num(&r[0], "/episodes")?),
        Stat::count("Films", "Movies", num(&r[0], "/movies")?),
    ])
}

fn bazarr_health(r: &[Value]) -> Option<Vec<Stat>> {
    let providers = num(&r[0], "/providers")?;
    let issues = num(&r[0], "/status").unwrap_or(0.0);
    Some(vec![
        Stat::count("Fournisseurs en échec", "Failing providers", providers).tone_if(providers > 0.0, Tone::Bad),
        Stat::count("Problèmes", "Issues", issues).tone_if(issues > 0.0, Tone::Warn),
    ])
}

fn tautulli_activity(r: &[Value]) -> Option<Vec<Stat>> {
    let data = &r[0]["response"]["data"];
    let mut stats = vec![
        Stat::count("En lecture", "Playing", num(data, "/stream_count")?),
        Stat::count(
            "Transcodages",
            "Transcodes",
            num(data, "/stream_count_transcode").unwrap_or(0.0),
        ),
    ];
    if let Some(kbps) = num(data, "/wan_bandwidth").filter(|k| *k > 0.0) {
        stats.push(Stat::new(
            "Débit sortant",
            "WAN bandwidth",
            kbps * 1000.0 / 8.0,
            Unit::BytesPerSecond,
        ));
    }
    Some(stats)
}

fn subsonic_ok(v: &Value) -> Option<&Value> {
    let body = &v["subsonic-response"];
    (body["status"] == "ok").then_some(body)
}

fn navidrome_now_playing(r: &[Value]) -> Option<Vec<Stat>> {
    let entries = subsonic_ok(&r[0])?["nowPlaying"]["entry"]
        .as_array()
        .map_or(0, Vec::len);
    Some(vec![Stat::count("En écoute", "Playing", entries as f64)])
}

fn navidrome_library(r: &[Value]) -> Option<Vec<Stat>> {
    let scan = &subsonic_ok(&r[0])?["scanStatus"];
    let mut stats = vec![Stat::count("Titres", "Tracks", num(scan, "/count")?)];
    if let Some(folders) = num(scan, "/folderCount") {
        stats.push(Stat::count("Dossiers", "Folders", folders));
    }
    if scan["scanning"] == true {
        stats.push(state("Analyse", "Scan", "en cours", "running"));
    }
    Some(stats)
}

fn grafana_alerts(r: &[Value]) -> Option<Vec<Stat>> {
    let alerts = r[0]["data"]["alerts"].as_array()?;
    let states: Vec<String> = alerts
        .iter()
        .filter_map(|a| text(a, "/state"))
        .map(str::to_lowercase)
        .collect();
    let firing = states
        .iter()
        .filter(|s| s.starts_with("alerting") || *s == "firing")
        .count() as f64;
    let pending = states.iter().filter(|s| s.starts_with("pending")).count() as f64;
    Some(vec![
        Stat::count("Déclenchées", "Firing", firing).tone_if(firing > 0.0, Tone::Bad),
        Stat::count("En attente", "Pending", pending).tone_if(pending > 0.0, Tone::Warn),
    ])
}

fn glances_system(r: &[Value]) -> Option<Vec<Stat>> {
    let (cpu, mem) = (num(&r[0], "/cpu")?, num(&r[0], "/mem")?);
    Some(vec![
        Stat::new("Processeur", "CPU", cpu, Unit::Percent).tone_if(cpu >= 90.0, Tone::Warn),
        Stat::new("Mémoire", "Memory", mem, Unit::Percent).tone_if(mem >= 90.0, Tone::Warn),
    ])
}

/// En conteneur, Glances liste aussi les fichiers montés par Docker (`/etc/hosts`…) : un seul point par disque.
fn glances_disks(r: &[Value]) -> Option<Vec<Stat>> {
    let mut seen = std::collections::HashSet::new();
    let mut disks: Vec<(&str, f64)> = r[0]
        .as_array()?
        .iter()
        .filter_map(|d| Some((text(d, "/mnt_point")?, num(d, "/percent")?, text(d, "/device_name"))))
        .filter(|(mount, _, device)| !mount.starts_with("/etc/") && device.is_none_or(|d| seen.insert(d)))
        .map(|(mount, used, _)| (mount, used))
        .collect();
    disks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let stats: Vec<Stat> = disks
        .into_iter()
        .take(NAMED_MAX)
        .map(|(mount, used)| named(mount, used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn))
        .collect();
    (!stats.is_empty()).then_some(stats)
}

fn truenas_pools(r: &[Value]) -> Option<Vec<Stat>> {
    let pools = r[0].as_array()?;
    let unhealthy = pools.iter().filter(|p| p["healthy"] != true).count();
    let (size, allocated) = pools.iter().fold((0.0, 0.0), |(size, allocated), p| {
        (
            size + num(p, "/size").unwrap_or_default(),
            allocated + num(p, "/allocated").unwrap_or_default(),
        )
    });
    let mut stats = vec![
        Stat::count("Pools", "Pools", pools.len() as f64),
        Stat::count("En défaut", "Unhealthy", unhealthy as f64).tone_if(unhealthy > 0, Tone::Bad),
    ];
    if let Some(used) = percent(allocated, size) {
        stats.push(Stat::new("Utilisé", "Used", used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn));
    }
    Some(stats)
}

fn truenas_alerts(r: &[Value]) -> Option<Vec<Stat>> {
    let active: Vec<&Value> = r[0].as_array()?.iter().filter(|a| a["dismissed"] != true).collect();
    let critical = active
        .iter()
        .filter(|a| matches!(a["level"].as_str(), Some("ERROR" | "CRITICAL" | "ALERT" | "EMERGENCY")))
        .count();
    Some(vec![
        Stat::count("Alertes", "Alerts", active.len() as f64).tone_if(!active.is_empty(), Tone::Warn),
        Stat::count("Critiques", "Critical", critical as f64).tone_if(critical > 0, Tone::Bad),
    ])
}

fn truenas_apps(r: &[Value]) -> Option<Vec<Stat>> {
    let apps = r[0].as_array()?;
    let count = |states: &[&str]| {
        apps.iter()
            .filter(|a| a["state"].as_str().is_some_and(|s| states.contains(&s)))
            .count() as f64
    };
    let crashed = count(&["CRASHED"]);
    let updates = apps.iter().filter(|a| a["upgrade_available"] == true).count();
    let mut stats = vec![
        Stat::count("En marche", "Running", count(&["RUNNING"])),
        Stat::count("Arrêtées", "Stopped", count(&["STOPPED", "CRASHED"])).tone_if(crashed > 0.0, Tone::Bad),
    ];
    if updates > 0 {
        stats.push(Stat::count("Mises à jour", "Updates", updates as f64).tone(Tone::Warn));
    }
    Some(stats)
}

/// `device_status` est un champ de bits : 1 échec SMART, 2 échec selon les seuils de Scrutiny.
/// Frigate n'a pas d'indicateur « hors ligne » : une caméra dont le flux ne donne plus d'images est à 0 image/s.
fn frigate_cameras(r: &[Value]) -> Option<Vec<Stat>> {
    let cameras = r[0]["cameras"].as_object()?;
    let online = cameras
        .values()
        .filter(|c| num(c, "/camera_fps").is_some_and(|fps| fps >= 0.1))
        .count();
    let detection_off = cameras.values().filter(|c| c["detection_enabled"] == false).count();
    let mut stats = vec![ratio("En ligne", "Online", online, cameras.len())];
    if detection_off > 0 {
        stats.push(Stat::count("Détection coupée", "Detection off", detection_off as f64).tone(Tone::Warn));
    }
    Some(stats)
}

fn frigate_detectors(r: &[Value]) -> Option<Vec<Stat>> {
    let stats: Vec<Stat> = r[0]["detectors"]
        .as_object()?
        .iter()
        .filter_map(|(name, d)| {
            let speed = num(d, "/inference_speed")?;
            Some(Stat {
                label: Label::Text(name.clone()),
                ..Stat::text("", "", format!("{speed:.0} ms"))
            })
        })
        .take(NAMED_MAX)
        .collect();
    (!stats.is_empty()).then_some(stats)
}

/// Les éléments « vus » sont propres à chaque utilisateur depuis Frigate 0.16 : le compte d'Horizon ne voit jamais
/// rien, seuls les totaux ont un sens.
fn frigate_reviews(r: &[Value]) -> Option<Vec<Stat>> {
    let day = r[0].get("last24Hours")?;
    let total = |field: &str| num(day, &format!("/{field}")).unwrap_or_default();
    Some(vec![
        Stat::count("Alertes (24 h)", "Alerts (24 h)", total("total_alert")),
        Stat::count("Détections (24 h)", "Detections (24 h)", total("total_detection")),
    ])
}

fn scrutiny_disks(r: &[Value]) -> Option<Vec<Stat>> {
    let disks: Vec<&Value> = r[0]["data"]["summary"]
        .as_object()?
        .values()
        .filter(|d| d["device"]["archived"] != true)
        .collect();
    let failed = disks
        .iter()
        .filter(|d| num(d, "/device/device_status").is_some_and(|s| (s as u64) & 0b11 != 0))
        .count();
    let mut stats = vec![
        Stat::count("Disques", "Disks", disks.len() as f64),
        Stat::count("En échec", "Failing", failed as f64).tone_if(failed > 0, Tone::Bad),
    ];
    if let Some(hottest) = disks
        .iter()
        .filter_map(|d| num(d, "/smart/temp"))
        .filter(|t| *t > 0.0)
        .reduce(f64::max)
    {
        stats.push(Stat::new("Plus chaud", "Hottest", hottest, Unit::Celsius).tone_if(hottest >= 50.0, Tone::Warn));
    }
    Some(stats)
}

fn speedtest_latest(r: &[Value]) -> Option<Vec<Stat>> {
    let v = if r[0]["data"].is_object() { &r[0]["data"] } else { &r[0] };
    if text(v, "/status") == Some("failed") {
        return Some(vec![
            state("Dernier test", "Latest test", "échec", "failed").tone(Tone::Bad),
        ]);
    }
    let mut stats = vec![
        Stat::text("Descendant", "Download", text(v, "/download_bits_human")?)
            .tone_if(v["healthy"] == false, Tone::Warn),
        Stat::text("Montant", "Upload", text(v, "/upload_bits_human")?),
    ];
    if let Some(ping) = num(v, "/ping") {
        stats.push(Stat::text("Ping", "Ping", format!("{ping:.0} ms")));
    }
    Some(stats)
}

fn traefik_overview(r: &[Value]) -> Option<Vec<Stat>> {
    let http = &r[0]["http"];
    let sum = |field: &str| -> f64 {
        ["routers", "services", "middlewares"]
            .iter()
            .filter_map(|part| num(http, &format!("/{part}/{field}")))
            .sum()
    };
    let (errors, warnings) = (sum("errors"), sum("warnings"));
    let mut stats = vec![
        Stat::count("Routeurs", "Routers", num(http, "/routers/total")?),
        Stat::count("En erreur", "Errors", errors).tone_if(errors > 0.0, Tone::Bad),
    ];
    if warnings > 0.0 {
        stats.push(Stat::count("Avertissements", "Warnings", warnings).tone(Tone::Warn));
    }
    Some(stats)
}

fn pbs_datastores(r: &[Value]) -> Option<Vec<Stat>> {
    let stores = r[0]["data"].as_array()?;
    if stores.is_empty() {
        return Some(vec![Stat::count("Datastores", "Datastores", 0.0)]);
    }
    let stats = stores
        .iter()
        .take(NAMED_MAX)
        .filter_map(|d| {
            let name = text(d, "/store")?;
            let used = num(d, "/used")
                .zip(num(d, "/total"))
                .filter(|_| d["error"].is_null())
                .and_then(|(used, total)| percent(used, total));
            Some(match used {
                Some(used) => named(name, used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn),
                None => Stat {
                    label: Label::Text(name.to_owned()),
                    ..state("", "", "indisponible", "unavailable").tone(Tone::Bad)
                },
            })
        })
        .collect();
    Some(stats)
}

fn pbs_tasks(r: &[Value]) -> Option<Vec<Stat>> {
    let (mut failed, mut warned) = (0.0, 0.0);
    for task in r[0]["data"].as_array()? {
        match text(task, "/status") {
            None | Some("OK") => {}
            Some(s) if s.starts_with("WARNINGS") => warned += 1.0,
            Some(_) => failed += 1.0,
        }
    }
    Some(vec![
        Stat::count("Échecs depuis hier", "Failed since yesterday", failed).tone_if(failed > 0.0, Tone::Bad),
        Stat::count("Avertissements", "Warnings", warned).tone_if(warned > 0.0, Tone::Warn),
    ])
}

/// Mealie et Tandoor : une liste, ou une page (`items`, `results`).
fn mealie_today(r: &[Value]) -> Option<Vec<Stat>> {
    let lists = [&r[0], &r[0]["items"], &r[0]["results"]];
    let entries = lists.into_iter().find_map(Value::as_array)?;
    let names: Vec<&str> = entries
        .iter()
        .filter_map(|e| text(e, "/recipe/name").or_else(|| text(e, "/title")))
        .filter(|n| !n.trim().is_empty())
        .take(2)
        .collect();
    let mut stats = vec![Stat::count("Repas prévus", "Planned meals", entries.len() as f64)];
    if !names.is_empty() {
        stats.push(Stat::text("Au menu", "On the menu", names.join(" · ")));
    }
    Some(stats)
}

fn mealie_recipes(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Recettes", "Recipes", num(&r[0], "/totalRecipes")?)])
}

/// `none` : en ligne ; `down`, `force_down` : hors ligne ; `loss`, `delay`… : dégradée.
fn opnsense_gateways(r: &[Value]) -> Option<Vec<Stat>> {
    let statuses: Vec<&str> = r[0]["items"]
        .as_array()?
        .iter()
        .map(|g| text(g, "/status").unwrap_or("none"))
        .collect();
    let down = statuses.iter().filter(|s| s.contains("down")).count();
    let degraded = statuses.iter().filter(|s| **s != "none" && !s.contains("down")).count();
    let mut stats = vec![ratio("En ligne", "Online", statuses.len() - down, statuses.len())];
    if degraded > 0 {
        stats.push(Stat::count("Dégradées", "Degraded", degraded as f64).tone(Tone::Warn));
    }
    Some(stats)
}

fn opnsense_memory(r: &[Value]) -> Option<Vec<Stat>> {
    let memory = &r[0]["memory"];
    let used = percent(num(memory, "/used")?, num(memory, "/total")?)?;
    Some(vec![
        Stat::new("Utilisée", "Used", used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn),
    ])
}

/// Horizon parle le protocole historique de Transmission, compris de la 3.0 à la 4.x.
fn transmission_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let stats = &r[0]["arguments"];
    Some(vec![
        Stat::new("Réception", "Down", num(stats, "/downloadSpeed")?, Unit::BytesPerSecond),
        Stat::new("Envoi", "Up", num(stats, "/uploadSpeed")?, Unit::BytesPerSecond),
    ])
}

fn transmission_torrents(r: &[Value]) -> Option<Vec<Stat>> {
    let stats = &r[0]["arguments"];
    Some(vec![
        Stat::count("Actifs", "Active", num(stats, "/activeTorrentCount")?),
        Stat::count("En pause", "Paused", num(stats, "/pausedTorrentCount")?),
        Stat::count("Total", "Total", num(stats, "/torrentCount")?),
    ])
}

/// Seul l'état de chaque torrent est demandé : la liste complète peut dépasser la taille de réponse admise.
fn deluge_update() -> Value {
    json!({ "method": "web.update_ui", "params": [["state"], {}], "id": 1 })
}

fn deluge_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let ui = &r[0]["result"];
    Some(vec![
        Stat::new(
            "Réception",
            "Down",
            num(ui, "/stats/download_rate")?,
            Unit::BytesPerSecond,
        ),
        Stat::new("Envoi", "Up", num(ui, "/stats/upload_rate")?, Unit::BytesPerSecond),
    ])
}

fn deluge_torrents(r: &[Value]) -> Option<Vec<Stat>> {
    let states = r[0]["result"]["filters"]["state"].as_array()?;
    let count = |name: &str| {
        states
            .iter()
            .find(|pair| pair[0] == name)
            .and_then(|pair| pair[1].as_f64())
            .unwrap_or(0.0)
    };
    let errors = count("Error");
    let mut stats = vec![
        Stat::count("En cours", "Downloading", count("Downloading")),
        Stat::count("En partage", "Seeding", count("Seeding")),
    ];
    if errors > 0.0 {
        stats.push(Stat::count("En erreur", "Errors", errors).tone(Tone::Bad));
    }
    Some(stats)
}

/// NZBGet donne les grandes valeurs en deux mots de 32 bits (`…Lo`, `…Hi`).
fn split64(v: &Value, name: &str) -> Option<f64> {
    Some(num(v, &format!("/{name}Hi"))? * 4_294_967_296.0 + num(v, &format!("/{name}Lo"))?)
}

fn nzbget_queue(r: &[Value]) -> Option<Vec<Stat>> {
    let status = &r[0]["result"];
    // `DownloadRate`, seul champ avant la version 24.2, ne dépasse pas 2 Go/s.
    let rate = split64(status, "DownloadRate").or_else(|| num(status, "/DownloadRate"))?;
    let mut stats = vec![
        Stat::new("Débit", "Speed", rate, Unit::BytesPerSecond),
        Stat::new("Restant", "Remaining", split64(status, "RemainingSize")?, Unit::Bytes),
    ];
    if status["DownloadPaused"] == true {
        stats.push(state("État", "State", "en pause", "paused").tone(Tone::Warn));
    }
    Some(stats)
}

fn nzbget_disk(r: &[Value]) -> Option<Vec<Stat>> {
    let status = &r[0]["result"];
    let free = split64(status, "FreeDiskSpace")?;
    let low = split64(status, "TotalDiskSpace")
        .and_then(|total| percent(free, total))
        .is_some_and(|share| share < 10.0);
    Some(vec![
        Stat::new("Espace libre", "Free space", free, Unit::Bytes).tone_if(low, Tone::Warn),
    ])
}

fn jellyfin_now_playing(r: &[Value]) -> Option<Vec<Stat>> {
    let playing = r[0]
        .as_array()?
        .iter()
        .filter(|s| s["NowPlayingItem"].is_object())
        .count();
    Some(vec![Stat::count("En lecture", "Playing", playing as f64)])
}

fn jellyfin_library(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    let mut stats = vec![
        Stat::count("Films", "Movies", num(v, "/MovieCount")?),
        Stat::count("Séries", "Series", num(v, "/SeriesCount")?),
    ];
    if let Some(songs) = num(v, "/SongCount").filter(|n| *n > 0.0) {
        stats.push(Stat::count("Titres", "Songs", songs));
    }
    Some(stats)
}

fn plex_now_playing(r: &[Value]) -> Option<Vec<Stat>> {
    let container = &r[0]["MediaContainer"];
    let mut stats = vec![Stat::count("En lecture", "Playing", num(container, "/size")?)];
    let transcodes = container["Metadata"].as_array().map_or(0, |items| {
        items.iter().filter(|m| m["TranscodeSession"].is_object()).count()
    });
    if transcodes > 0 {
        stats.push(Stat::count("Transcodages", "Transcodes", transcodes as f64));
    }
    Some(stats)
}

fn pihole_summary(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![
        Stat::count("Requêtes", "Queries", num(&r[0], "/queries/total")?),
        Stat::new(
            "Bloquées",
            "Blocked",
            num(&r[0], "/queries/percent_blocked")?,
            Unit::Percent,
        ),
    ];
    if text(&r[1], "/blocking").is_some_and(|b| b != "enabled") {
        stats.push(state("Blocage", "Blocking", "désactivé", "disabled").tone(Tone::Warn));
    }
    Some(stats)
}

fn pihole_top_blocked(r: &[Value]) -> Option<Vec<Stat>> {
    let domains = r[0]["domains"].as_array()?;
    let top = domains.first().and_then(|d| text(d, "/domain")).unwrap_or("—");
    Some(vec![Stat::text("Le plus bloqué", "Most blocked", top)])
}

fn adguard_summary(r: &[Value]) -> Option<Vec<Stat>> {
    let queries = num(&r[0], "/num_dns_queries")?;
    let blocked = num(&r[0], "/num_blocked_filtering")?;
    let mut stats = vec![
        Stat::count("Requêtes", "Queries", queries),
        Stat::new(
            "Bloquées",
            "Blocked",
            percent(blocked, queries).unwrap_or(0.0),
            Unit::Percent,
        ),
    ];
    if r[1]["protection_enabled"] == false {
        stats.push(state("Protection", "Protection", "désactivée", "disabled").tone(Tone::Warn));
    }
    Some(stats)
}

/// Valeurs d'une métrique au format texte de Prometheus, toutes étiquettes confondues.
fn metric(body: &str, name: &str) -> Vec<f64> {
    body.lines()
        .filter(|line| {
            line.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with('{') || rest.starts_with(' '))
        })
        .filter_map(|line| line.rsplit(' ').next()?.parse().ok())
        .collect()
}

fn kuma_monitors(r: &[Value]) -> Option<Vec<Stat>> {
    let statuses = metric(r[0].as_str()?, "monitor_status");
    let count = |code: f64| statuses.iter().filter(|s| **s == code).count();
    let (up, down, pending) = (count(1.0), count(0.0), count(2.0));
    let mut stats = vec![
        Stat::count("En ligne", "Up", up as f64),
        Stat::count("Hors ligne", "Down", down as f64).tone_if(down > 0, Tone::Bad),
    ];
    if pending > 0 {
        stats.push(Stat::count("En attente", "Pending", pending as f64).tone(Tone::Warn));
    }
    Some(stats)
}

fn kuma_certificates(r: &[Value]) -> Option<Vec<Stat>> {
    let days = metric(r[0].as_str()?, "monitor_cert_days_remaining");
    let soon = days.iter().filter(|d| **d < CERT_WARNING_DAYS as f64).count();
    Some(vec![
        Stat::count("Certificats", "Certificates", days.len() as f64),
        Stat::count("Moins de 14 jours", "Under 14 days", soon as f64).tone_if(soon > 0, Tone::Warn),
    ])
}

fn sabnzbd_queue(r: &[Value]) -> Option<Vec<Stat>> {
    let queue = &r[0]["queue"];
    let slots = num(queue, "/noofslots")?;
    let mut stats = vec![
        Stat::new(
            "Débit",
            "Speed",
            num(queue, "/kbpersec")? * 1024.0,
            Unit::BytesPerSecond,
        ),
        Stat::count("Éléments", "Items", slots),
    ];
    if text(queue, "/status") == Some("Paused") {
        stats.push(state("État", "State", "en pause", "paused").tone(Tone::Warn));
    } else if slots > 0.0
        && let Some(left) = text(queue, "/timeleft")
    {
        stats.push(Stat::text("Reste", "Left", left));
    }
    Some(stats)
}

fn sabnzbd_volume(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    Some(vec![
        Stat::new("Aujourd'hui", "Today", num(v, "/day")?, Unit::Bytes),
        Stat::new("Semaine", "Week", num(v, "/week")?, Unit::Bytes),
        Stat::new("Total", "Total", num(v, "/total")?, Unit::Bytes),
    ])
}

fn qbittorrent_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    let mut stats = vec![
        Stat::new("Réception", "Down", num(v, "/dl_info_speed")?, Unit::BytesPerSecond),
        Stat::new("Envoi", "Up", num(v, "/up_info_speed")?, Unit::BytesPerSecond),
    ];
    match text(v, "/connection_status") {
        Some("disconnected") => stats.push(state("Réseau", "Network", "déconnecté", "disconnected").tone(Tone::Bad)),
        Some("firewalled") => stats.push(state("Réseau", "Network", "filtré", "firewalled").tone(Tone::Warn)),
        _ => {}
    }
    Some(stats)
}

fn qbittorrent_downloading(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("En cours", "Active", len(&r[0], "")?)])
}

fn proxmox_overview(r: &[Value]) -> Option<Vec<Stat>> {
    let items = r[0]["data"].as_array()?;
    let tally = |kind: &str, active: &str| {
        let all: Vec<&Value> = items.iter().filter(|i| i["type"] == kind).collect();
        (all.iter().filter(|i| i["status"] == active).count(), all.len())
    };
    let (nodes_up, nodes) = tally("node", "online");
    let mut stats = vec![ratio("Nœuds", "Nodes", nodes_up, nodes)];
    for (kind, fr, en) in [("qemu", "VM", "VMs"), ("lxc", "Conteneurs", "Containers")] {
        let (running, total) = tally(kind, "running");
        if total > 0 {
            stats.push(Stat::text(fr, en, format!("{running}/{total}")));
        }
    }
    Some(stats)
}

fn proxmox_node(r: &[Value]) -> Option<Vec<Stat>> {
    let nodes: Vec<&Value> = r[0]["data"]
        .as_array()?
        .iter()
        .filter(|n| n["status"] == "online")
        .collect();
    let sum = |f: &dyn Fn(&Value) -> Option<f64>| nodes.iter().filter_map(|n| f(n)).sum::<f64>();
    let cpus = sum(&|n| num(n, "/maxcpu"));
    let busy = sum(&|n| Some(num(n, "/cpu")? * num(n, "/maxcpu")?));
    Some(vec![
        Stat::new("CPU", "CPU", percent(busy, cpus)?, Unit::Percent),
        Stat::new(
            "Mémoire",
            "Memory",
            percent(sum(&|n| num(n, "/mem")), sum(&|n| num(n, "/maxmem")))?,
            Unit::Percent,
        ),
    ])
}

fn proxmox_storage(r: &[Value]) -> Option<Vec<Stat>> {
    let mut seen = std::collections::HashSet::new();
    let (mut used, mut total) = (0.0, 0.0);
    for s in r[0]["data"].as_array()? {
        let shared = s["shared"] == 1;
        if s["status"] != "available" || (shared && !seen.insert(s["storage"].to_string())) {
            continue;
        }
        used += num(s, "/disk").unwrap_or(0.0);
        total += num(s, "/maxdisk").unwrap_or(0.0);
    }
    let used_pct = percent(used, total)?;
    Some(vec![
        Stat::new("Utilisé", "Used", used_pct, Unit::Percent).tone_if(used_pct >= 90.0, Tone::Warn),
        Stat::new("Libre", "Free", total - used, Unit::Bytes),
    ])
}

fn portainer_environments(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?;
    let up = all.iter().filter(|e| e["Status"] == 1).count();
    Some(vec![ratio("En ligne", "Online", up, all.len())])
}

fn portainer_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?;
    let sum = |field: &str| {
        all.iter()
            .filter_map(|e| num(e, &format!("/Snapshots/0/{field}")))
            .sum::<f64>()
    };
    let unhealthy = sum("UnhealthyContainerCount");
    let mut stats = vec![
        Stat::count("En marche", "Running", sum("RunningContainerCount")),
        Stat::count("Arrêtés", "Stopped", sum("StoppedContainerCount")),
    ];
    if unhealthy > 0.0 {
        stats.push(Stat::count("En mauvaise santé", "Unhealthy", unhealthy).tone(Tone::Bad));
    }
    Some(stats)
}

fn nextcloud_users(r: &[Value]) -> Option<Vec<Stat>> {
    let users = &r[0]["ocs"]["data"]["activeUsers"];
    Some(vec![
        Stat::count("5 dernières minutes", "Last 5 minutes", num(users, "/last5minutes")?),
        Stat::count("24 dernières heures", "Last 24 hours", num(users, "/last24hours")?),
    ])
}

fn nextcloud_storage(r: &[Value]) -> Option<Vec<Stat>> {
    let data = &r[0]["ocs"]["data"]["nextcloud"];
    let stats: Vec<Stat> = [
        num(data, "/system/freespace").map(|n| Stat::new("Libre", "Free", n, Unit::Bytes)),
        num(data, "/storage/num_files").map(|n| Stat::count("Fichiers", "Files", n)),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!stats.is_empty()).then_some(stats)
}

fn nextcloud_system(r: &[Value]) -> Option<Vec<Stat>> {
    let system = &r[0]["ocs"]["data"]["nextcloud"]["system"];
    let mut stats = Vec::new();
    if let Some(version) = text(system, "/version") {
        stats.push(Stat::text("Version", "Version", version));
    }
    if let (Some(total), Some(free)) = (num(system, "/mem_total"), num(system, "/mem_free")) {
        stats.extend(percent(total - free, total).map(|p| Stat::new("Mémoire", "Memory", p, Unit::Percent)));
    }
    if let Some(updates) = num(system, "/apps/num_updates_available") {
        stats.push(Stat::count("Mises à jour d'apps", "App updates", updates).tone_if(updates > 0.0, Tone::Warn));
    }
    (!stats.is_empty()).then_some(stats)
}

fn immich_statistics(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    Some(vec![
        Stat::count("Photos", "Photos", num(v, "/photos")?),
        Stat::count("Vidéos", "Videos", num(v, "/videos")?),
        Stat::new("Espace", "Size", num(v, "/usage")?, Unit::Bytes),
    ])
}

fn immich_storage(r: &[Value]) -> Option<Vec<Stat>> {
    let used = num(&r[0], "/diskUsagePercentage")?;
    Some(vec![
        Stat::new("Disque", "Disk", used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn),
        Stat::new("Libre", "Free", num(&r[0], "/diskAvailableRaw")?, Unit::Bytes),
    ])
}

fn paperless_statistics(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![Stat::count("Documents", "Documents", num(&r[0], "/documents_total")?)];
    if let Some(inbox) = num(&r[0], "/documents_inbox") {
        stats.push(Stat::count("À traiter", "Inbox", inbox));
    }
    Some(stats)
}

fn seerr_requests(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    let pending = num(v, "/pending")?;
    Some(vec![
        Stat::count("En attente", "Pending", pending).tone_if(pending > 0.0, Tone::Warn),
        Stat::count("En cours", "Processing", num(v, "/processing")?),
        Stat::count("Disponibles", "Available", num(v, "/available")?),
    ])
}

fn syncthing_devices(r: &[Value]) -> Option<Vec<Stat>> {
    let devices = r[0]["connections"].as_object()?;
    let connected = devices.values().filter(|d| d["connected"] == true).count();
    Some(vec![Stat::text(
        "Connectés",
        "Connected",
        format!("{connected}/{}", devices.len()),
    )])
}

fn syncthing_folders(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![Stat::new(
        "Synchronisé",
        "In sync",
        num(&r[0], "/completion")?,
        Unit::Percent,
    )];
    if let Some(need) = num(&r[0], "/needBytes").filter(|n| *n > 0.0) {
        stats.push(Stat::new("Reste", "Left", need, Unit::Bytes));
    }
    Some(stats)
}

fn audiobookshelf_libraries(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "Bibliothèques",
        "Libraries",
        len(&r[0], "/libraries")?,
    )])
}

fn audiobookshelf_in_progress(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "En cours",
        "In progress",
        len(&r[0], "/libraryItems")?,
    )])
}

fn authentik_version(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    let mut stats = vec![Stat::text("Version", "Version", text(v, "/version_current")?)];
    if v["outdated"] == true {
        let latest = text(v, "/version_latest").unwrap_or("?");
        stats.push(Stat::text("Mise à jour", "Update", latest).tone(Tone::Warn));
    }
    Some(stats)
}

fn authentik_users(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "Comptes actifs",
        "Active accounts",
        num(&r[0], "/pagination/count")?,
    )])
}

fn forge_notifications(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Non lues", "Unread", num(&r[0], "/new")?)])
}

fn forge_pull_requests(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Ouvertes", "Open", len(&r[0], "")?)])
}

fn github_notifications(r: &[Value]) -> Option<Vec<Stat>> {
    let unread = r[0].as_array()?.len();
    Some(vec![if unread >= GITHUB_PAGE {
        Stat::text("Non lues", "Unread", format!("{GITHUB_PAGE}+"))
    } else {
        Stat::count("Non lues", "Unread", unread as f64)
    }])
}

fn github_pull_requests(r: &[Value]) -> Option<Vec<Stat>> {
    let review = num(&r[0], "/total_count")?;
    Some(vec![
        Stat::count("À relire", "To review", review).tone_if(review > 0.0, Tone::Warn),
        Stat::count("Ouvertes", "Open", num(&r[1], "/total_count")?),
    ])
}

fn github_issues(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Assignés", "Assigned", num(&r[0], "/total_count")?)])
}

fn github_workflow(r: &[Value]) -> Option<Vec<Stat>> {
    let Some(run) = r[0].pointer("/workflow_runs/0") else {
        return Some(vec![state("Actions", "Actions", "aucune exécution", "no run")]);
    };
    let (fr, en, tone) = match (text(run, "/status")?, text(run, "/conclusion")) {
        ("completed", Some("success")) => ("réussie", "passed", Some(Tone::Good)),
        ("completed", Some("failure" | "timed_out" | "startup_failure")) => ("échouée", "failed", Some(Tone::Bad)),
        ("completed", Some("action_required")) => ("à valider", "awaiting approval", Some(Tone::Warn)),
        ("completed", Some("cancelled")) => ("annulée", "cancelled", None),
        ("completed", _) => ("terminée", "done", None),
        _ => ("en cours", "running", None),
    };
    let branch = text(run, "/head_branch").unwrap_or_default();
    Some(vec![Stat {
        label: Label::Text(format!("CI {branch}").trim_end().to_owned()),
        value: json!({ "fr": fr, "en": en }),
        unit: Unit::Text,
        tone,
    }])
}

fn github_repository(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Étoiles", "Stars", num(&r[0], "/stargazers_count")?),
        Stat::count(
            "Tickets et PR ouverts",
            "Open issues and PRs",
            num(&r[0], "/open_issues_count")?,
        ),
    ])
}

fn github_no_repository(_: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        state("Dépôt", "Repository", "à indiquer", "not set").tone(Tone::Warn),
    ])
}

/// UNIT3D écrit ses volumes en toutes lettres : « 1.5 TiB ».
fn unit3d_size(v: &Value, ptr: &str) -> Option<f64> {
    let (number, unit) = text(v, ptr)?.split_once([' ', '\u{a0}'])?;
    let power = BINARY_UNITS.iter().position(|u| *u == unit)?;
    Some(number.parse::<f64>().ok()? * 1024_f64.powi(power as i32))
}

fn unit3d_ratio(r: &[Value]) -> Option<Vec<Stat>> {
    let ratio = text(&r[0], "/ratio")?.parse().unwrap_or(f64::INFINITY);
    let mut stats = vec![decimal("Ratio", "Ratio", ratio)];
    if let Some(left) = unit3d_size(&r[0], "/buffer") {
        stats.push(Stat::new("Marge", "Buffer", left, Unit::Bytes).tone_if(left < 0.0, Tone::Bad));
    }
    Some(stats)
}

fn unit3d_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let up = unit3d_size(&r[0], "/uploaded")?;
    let down = unit3d_size(&r[0], "/downloaded")?;
    Some(vec![
        Stat::new("Envoyé", "Uploaded", up, Unit::Bytes),
        Stat::new("Reçu", "Downloaded", down, Unit::Bytes),
    ])
}

fn unit3d_torrents(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("En partage", "Seeding", num(&r[0], "/seeding")?),
        Stat::count("En cours", "Leeching", num(&r[0], "/leeching")?),
    ])
}

fn unit3d_account(r: &[Value]) -> Option<Vec<Stat>> {
    let warned = num(&r[0], "/hit_and_runs")?;
    Some(vec![
        Stat::count("Points bonus", "Bonus points", num(&r[0], "/seedbonus")?),
        Stat::count("Hit and run", "Hit and runs", warned).tone_if(warned > 0.0, Tone::Warn),
    ])
}

fn autobrr_releases(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    Some(vec![
        Stat::count("Retenues", "Matched", num(v, "/filtered_count")?),
        Stat::count("Envoyées", "Pushed", num(v, "/push_approved_count")?),
        Stat::count("Refusées", "Rejected", num(v, "/push_rejected_count")?),
    ])
}

fn autobrr_irc(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?.iter();
    let networks: Vec<&Value> = all.filter(|n| n["enabled"] == true).collect();
    let up = networks.iter().filter(|n| n["connected"] == true).count();
    Some(vec![ratio("Réseaux IRC", "IRC networks", up, networks.len())])
}

fn qui_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let down = num(&r[0], "/stats/totalDownloadSpeed")?;
    let up = num(&r[0], "/stats/totalUploadSpeed")?;
    Some(vec![
        Stat::new("Réception", "Down", down, Unit::BytesPerSecond),
        Stat::new("Envoi", "Up", up, Unit::BytesPerSecond),
    ])
}

fn qui_torrents(r: &[Value]) -> Option<Vec<Stat>> {
    let v = r[0].get("stats")?;
    let errors = num(v, "/error")?;
    Some(vec![
        Stat::count("En cours", "Downloading", num(v, "/downloading")?),
        Stat::count("En partage", "Seeding", num(v, "/seeding")?),
        Stat::count("En erreur", "Errors", errors).tone_if(errors > 0.0, Tone::Bad),
    ])
}

fn qui_instances(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?.iter();
    let active: Vec<&Value> = all.filter(|i| i["isActive"] != false).collect();
    let up = active.iter().filter(|i| i["connected"] == true).count();
    Some(vec![ratio("Instances", "Instances", up, active.len())])
}

fn tdarr_statistics() -> Value {
    json!({ "data": { "collection": "StatisticsJSONDB", "mode": "getById", "docID": "statistics" } })
}

/// Somme de deux tableaux de Tdarr, l'un pour les conversions, l'autre pour les contrôles. Le compte « Viewable », sans
/// les bibliothèques désactivées, n'existe que dans les versions récentes.
fn tdarr_count(v: &Value, tables: [u8; 2]) -> Option<f64> {
    let count = |n: u8| {
        let visible = num(v, &format!("/table{n}ViewableCount")).filter(|c| *c > 0.0);
        visible.or_else(|| num(v, &format!("/table{n}Count")))
    };
    Some(count(tables[0])? + count(tables[1])?)
}

fn tdarr_queue(r: &[Value]) -> Option<Vec<Stat>> {
    let errors = tdarr_count(&r[0], [3, 6])?;
    Some(vec![
        Stat::count("En file", "Queued", tdarr_count(&r[0], [1, 4])?),
        Stat::count("En erreur", "Errors", errors).tone_if(errors > 0.0, Tone::Bad),
    ])
}

fn tdarr_savings(r: &[Value]) -> Option<Vec<Stat>> {
    let saved = num(&r[0], "/sizeDiff")? * 1e9;
    Some(vec![
        Stat::count("Traités", "Processed", tdarr_count(&r[0], [2, 5])?),
        Stat::new("Espace gagné", "Space saved", saved, Unit::Bytes),
    ])
}

fn maintainerr_reclaimable(r: &[Value]) -> Option<Vec<Stat>> {
    let size = num(&r[0], "/collectionSummary/activeSizeBytes")?;
    Some(vec![Stat::new("À libérer", "Reclaimable", size, Unit::Bytes)])
}

fn maintainerr_cleaned(r: &[Value]) -> Option<Vec<Stat>> {
    let handled = num(&r[0], "/cleanupTotals/itemsHandled")?;
    let mut stats = vec![Stat::count("Médias traités", "Items handled", handled)];
    if let Some(freed) = num(&r[0], "/cleanupTotals/bytesHandled") {
        stats.push(Stat::new("Espace libéré", "Space freed", freed, Unit::Bytes));
    }
    Some(stats)
}

fn c411_ratio(r: &[Value]) -> Option<Vec<Stat>> {
    let up = num(&r[0], "/transfer/uploaded/total")?;
    let down = num(&r[0], "/transfer/downloaded/total")?;
    let blocked = r[0].pointer("/download/allowed") == Some(&Value::Bool(false));
    let mut stats = vec![decimal("Ratio", "Ratio", up / down).tone_if(blocked, Tone::Bad)];
    if blocked {
        stats.push(state("Téléchargement", "Download", "bloqué", "blocked").tone(Tone::Bad));
    }
    Some(stats)
}

fn c411_transfer(r: &[Value]) -> Option<Vec<Stat>> {
    let up = num(&r[0], "/transfer/uploaded/total")?;
    let down = num(&r[0], "/transfer/downloaded/total")?;
    Some(vec![
        Stat::new("Envoyé", "Uploaded", up, Unit::Bytes),
        Stat::new("Reçu", "Downloaded", down, Unit::Bytes),
    ])
}

fn c411_freeleech(r: &[Value]) -> Option<Vec<Stat>> {
    let active = r[0].pointer("/freeleech/active")?.as_bool()?;
    let (fr, en) = if active {
        ("actif", "active")
    } else {
        ("inactif", "inactive")
    };
    let stat = state("Freeleech", "Freeleech", fr, en).tone_if(active, Tone::Good);
    Some(vec![stat])
}

fn c411_account(r: &[Value]) -> Option<Vec<Stat>> {
    let level = num(&r[0], "/level/level").map(|v| Stat::count("Niveau", "Level", v));
    let zen = num(&r[0], "/zen/balance").map(|v| Stat::count("Zen", "Zen", v));
    let stats: Vec<_> = level.into_iter().chain(zen).collect();
    (!stats.is_empty()).then_some(stats)
}

fn mailcow_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_object()?;
    let running = all.values().filter(|c| c["state"] == "running").count();
    Some(vec![ratio("Services actifs", "Services up", running, all.len())])
}

/// mailcow renvoie `{}` au lieu de `[]` pour une liste vide.
fn mailcow_list(v: &Value) -> Option<&[Value]> {
    match v {
        Value::Array(all) => Some(all),
        Value::Object(o) if o.is_empty() => Some(&[]),
        _ => None,
    }
}

fn mailcow_queue(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "En file",
        "Queued",
        mailcow_list(&r[0])?.len() as f64,
    )])
}

fn mailcow_quarantine(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "En quarantaine",
        "Quarantined",
        mailcow_list(&r[0])?.len() as f64,
    )])
}

fn mailcow_spam(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    Some(vec![
        Stat::count("Analysés", "Scanned", num(v, "/scanned")?),
        Stat::count("Spams", "Spam", num(v, "/spam_count")?),
        Stat::count("Rejetés", "Rejected", num(v, "/actions/reject").unwrap_or(0.0)),
    ])
}

fn mailcow_bans(r: &[Value]) -> Option<Vec<Stat>> {
    let v = r[0].as_object()?;
    let count = |key: &str| v.get(key).and_then(Value::as_array).map_or(0, Vec::len) as f64;
    let mut stats = vec![Stat::count("IP bannies", "Banned IPs", count("active_bans"))];
    let permanent = count("perm_bans");
    if permanent > 0.0 {
        stats.push(Stat::count("Définitivement", "Permanently", permanent));
    }
    Some(stats)
}

fn mailcow_storage(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    let used = text(v, "/used_percent")?
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse::<f64>()
        .ok()?;
    let mut stats = vec![Stat::new("Utilisé", "Used", used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn)];
    if let (Some(part), Some(total)) = (text(v, "/used"), text(v, "/total")) {
        stats.push(Stat::text("Occupé", "Occupied", format!("{part} / {total}")));
    }
    Some(stats)
}

fn mailcow_syncjobs(r: &[Value]) -> Option<Vec<Stat>> {
    let active: Vec<&Value> = mailcow_list(&r[0])?
        .iter()
        .filter(|j| num(j, "/active") == Some(1.0))
        .collect();
    let failed = active
        .iter()
        .filter(|j| num(j, "/success").is_some_and(|s| s != 1.0))
        .count() as f64;
    Some(vec![
        Stat::count("Synchronisations", "Sync jobs", active.len() as f64),
        Stat::count("En échec", "Failed", failed).tone_if(failed > 0.0, Tone::Bad),
    ])
}

fn wud_updates(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?;
    let updates = all.iter().filter(|c| c["updateAvailable"] == true).count() as f64;
    let failing = all.iter().filter(|c| c["error"]["message"].is_string()).count() as f64;
    let mut stats = vec![
        Stat::count("Conteneurs", "Containers", all.len() as f64),
        Stat::count("Mises à jour", "Updates", updates).tone_if(updates > 0.0, Tone::Warn),
    ];
    if failing > 0.0 {
        stats.push(Stat::count("Vérifications en échec", "Failed checks", failing).tone(Tone::Bad));
    }
    Some(stats)
}

/// Un serveur en pause n'est pas surveillé : il ne compte pas parmi ceux qui devraient répondre.
fn beszel_systems(r: &[Value]) -> Option<Vec<Stat>> {
    let watched: Vec<&Value> = r[0]["items"]
        .as_array()?
        .iter()
        .filter(|s| s["status"] != "paused")
        .collect();
    let up: Vec<&Value> = watched.iter().copied().filter(|s| s["status"] == "up").collect();
    let top = |key: &str| {
        up.iter()
            .filter_map(|s| num(s, &format!("/info/{key}")))
            .fold(0.0_f64, f64::max)
    };
    let (cpu, memory, disk) = (top("cpu"), top("mp"), top("dp"));
    Some(vec![
        ratio("En ligne", "Online", up.len(), watched.len()),
        Stat::new("Processeur max", "Top CPU", cpu, Unit::Percent).tone_if(cpu >= 90.0, Tone::Warn),
        Stat::new("Mémoire max", "Top memory", memory, Unit::Percent).tone_if(memory >= 90.0, Tone::Warn),
        Stat::new("Disque max", "Fullest disk", disk, Unit::Percent).tone_if(disk >= 90.0, Tone::Warn),
    ])
}

fn beszel_alerts(r: &[Value]) -> Option<Vec<Stat>> {
    let triggered = num(&r[0], "/totalItems")?;
    Some(vec![
        Stat::count("Alertes", "Alerts", triggered).tone_if(triggered > 0.0, Tone::Bad),
    ])
}

/// Gotify n'a pas d'état « lu » : les messages en attente sont ceux qu'on n'a pas encore supprimés.
fn gotify_messages(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0]["messages"].as_array()?;
    let high = all
        .iter()
        .filter(|m| num(m, "/priority").is_some_and(|p| p >= 8.0))
        .count() as f64;
    let count = if r[0]["paging"]["next"].is_string() {
        Stat::text("Messages", "Messages", format!("{}+", all.len()))
    } else {
        Stat::count("Messages", "Messages", all.len() as f64)
    };
    Some(vec![
        count,
        Stat::count("Priorité haute", "High priority", high).tone_if(high > 0.0, Tone::Bad),
    ])
}

fn miab_status(r: &[Value]) -> Option<Vec<Stat>> {
    let checks = r[0].as_array()?;
    let count = |kind: &str| checks.iter().filter(|c| c["type"] == kind).count() as f64;
    let (errors, warnings) = (count("error"), count("warning"));
    Some(vec![
        Stat::count("Erreurs", "Errors", errors).tone_if(errors > 0.0, Tone::Bad),
        Stat::count("Avertissements", "Warnings", warnings).tone_if(warnings > 0.0, Tone::Warn),
    ])
}

fn mailpit_messages(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Messages", "Messages", num(&r[0], "/Messages")?),
        Stat::count("Non lus", "Unread", num(&r[0], "/Unread")?),
    ])
}

fn mailcow_mailboxes(r: &[Value]) -> Option<Vec<Stat>> {
    let all = mailcow_list(&r[0])?;
    let fullest = all
        .iter()
        .filter_map(|m| num(m, "/percent_in_use"))
        .fold(0.0_f64, f64::max);
    Some(vec![
        Stat::count("Boîtes", "Mailboxes", all.len() as f64),
        Stat::new("Quota le plus rempli", "Fullest quota", fullest, Unit::Percent).tone_if(fullest >= 90.0, Tone::Warn),
    ])
}

fn npm_hosts(r: &[Value]) -> Option<Vec<Stat>> {
    let v = &r[0];
    Some(vec![
        Stat::count("Hôtes proxy", "Proxy hosts", num(v, "/proxy")?),
        Stat::count("Redirections", "Redirections", num(v, "/redirection")?),
    ])
}

fn npm_certificates(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?;
    let limit = ymd(crate::db::now_ms().div_euclid(86_400_000) + CERT_WARNING_DAYS);
    let soon = all
        .iter()
        .filter_map(|c| text(c, "/expires_on")?.get(..10))
        .filter(|date| *date < limit.as_str())
        .count();
    Some(vec![
        Stat::count("Certificats", "Certificates", all.len() as f64),
        Stat::count("Moins de 14 jours", "Under 14 days", soon as f64).tone_if(soon > 0, Tone::Warn),
    ])
}

fn home_assistant_entities(r: &[Value]) -> Option<Vec<Stat>> {
    r.iter()
        .map(|e| {
            let name = text(e, "/attributes/friendly_name").or_else(|| text(e, "/entity_id"))?;
            let value = text(e, "/state")?;
            let value = match text(e, "/attributes/unit_of_measurement") {
                Some(unit) => format!("{value} {unit}"),
                None => value.to_owned(),
            };
            Some(Stat {
                label: super::Label::Text(name.to_owned()),
                value: Value::from(value),
                unit: Unit::Text,
                tone: None,
            })
        })
        .collect()
}

fn unraid_array(r: &[Value]) -> Option<Vec<Stat>> {
    let array = &r[0]["data"]["array"];
    let state_stat = match text(array, "/state")? {
        "STARTED" => state("Array", "Array", "démarré", "started").tone(Tone::Good),
        "STOPPED" => state("Array", "Array", "arrêté", "stopped").tone(Tone::Warn),
        other => Stat::text("Array", "Array", other.to_lowercase().replace('_', " ")).tone(Tone::Bad),
    };
    let kb = &array["capacity"]["kilobytes"];
    let mut stats = vec![state_stat];
    if let Some(used) = percent(num(kb, "/used")?, num(kb, "/total")?) {
        stats.push(Stat::new("Utilisé", "Used", used, Unit::Percent).tone_if(used >= 90.0, Tone::Warn));
    }
    Some(stats)
}

fn unraid_disks(r: &[Value]) -> Option<Vec<Stat>> {
    let array = &r[0]["data"]["array"];
    let disks: Vec<&Value> = ["disks", "parities"]
        .iter()
        .filter_map(|k| array[*k].as_array())
        .flatten()
        .filter(|d| d["status"] != "DISK_NP")
        .collect();
    let faulty = disks.iter().filter(|d| d["status"] != "DISK_OK").count();
    let mut stats = vec![
        Stat::count("Disques", "Disks", disks.len() as f64),
        Stat::count("Anomalies", "Faults", faulty as f64).tone_if(faulty > 0, Tone::Bad),
    ];
    if let Some(hottest) = disks.iter().filter_map(|d| num(d, "/temp")).reduce(f64::max) {
        stats.push(Stat::new("Plus chaud", "Hottest", hottest, Unit::Celsius).tone_if(hottest >= 50.0, Tone::Warn));
    }
    Some(stats)
}

fn unraid_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0]["data"]["docker"]["containers"].as_array()?;
    let running = all.iter().filter(|c| c["state"] == "RUNNING").count();
    let updates = all.iter().filter(|c| c["isUpdateAvailable"] == true).count();
    let mut stats = vec![
        Stat::count("En marche", "Running", running as f64),
        Stat::count("Arrêtés", "Stopped", (all.len() - running) as f64),
    ];
    if updates > 0 {
        stats.push(Stat::count("Mises à jour", "Updates", updates as f64).tone(Tone::Warn));
    }
    Some(stats)
}

fn unraid_notifications(r: &[Value]) -> Option<Vec<Stat>> {
    let unread = &r[0]["data"]["notifications"]["overview"]["unread"];
    let (alert, warning) = (num(unread, "/alert")?, num(unread, "/warning")?);
    Some(vec![
        Stat::count("Alertes", "Alerts", alert).tone_if(alert > 0.0, Tone::Bad),
        Stat::count("Avertissements", "Warnings", warning).tone_if(warning > 0.0, Tone::Warn),
        Stat::count("Infos", "Info", num(unread, "/info")?),
    ])
}

fn unraid_parity(r: &[Value]) -> Option<Vec<Stat>> {
    let check = &r[0]["data"]["array"]["parityCheckStatus"];
    let errors = num(check, "/errors").unwrap_or(0.0);
    let status = match text(check, "/status")? {
        "RUNNING" => state("Parité", "Parity", "en cours", "running"),
        "PAUSED" => state("Parité", "Parity", "en pause", "paused").tone(Tone::Warn),
        "COMPLETED" if errors > 0.0 => state("Parité", "Parity", "erreurs", "errors").tone(Tone::Bad),
        "COMPLETED" => state("Parité", "Parity", "valide", "valid").tone(Tone::Good),
        "FAILED" => state("Parité", "Parity", "échoué", "failed").tone(Tone::Bad),
        "CANCELLED" => state("Parité", "Parity", "annulé", "cancelled").tone(Tone::Warn),
        _ => state("Parité", "Parity", "jamais vérifiée", "never checked"),
    };
    let mut stats = vec![status];
    match text(check, "/status")? {
        "RUNNING" | "PAUSED" => {
            if let Some(progress) = num(check, "/progress") {
                stats.push(Stat::new("Avancement", "Progress", progress, Unit::Percent));
            }
        }
        "COMPLETED" | "FAILED" => stats.push(Stat::count("Erreurs", "Errors", errors).tone_if(errors > 0.0, Tone::Bad)),
        _ => {}
    }
    Some(stats)
}

fn unraid_system(r: &[Value]) -> Option<Vec<Stat>> {
    let metrics = &r[0]["data"]["metrics"];
    Some(vec![
        Stat::new("CPU", "CPU", num(metrics, "/cpu/percentTotal")?, Unit::Percent),
        Stat::new(
            "Mémoire",
            "Memory",
            num(metrics, "/memory/percentTotal")?,
            Unit::Percent,
        ),
    ])
}

/// Réponses enregistrées d'après la documentation de chaque app (les formes exactes restent à confirmer sur des
/// instances réelles, voir le catalogue).
/// Forgejo donne l'issue dans `status` ; Gitea, comme GitHub, dans `conclusion`.
fn forge_workflow(r: &[Value]) -> Option<Vec<Stat>> {
    let Some(run) = r[0].pointer("/workflow_runs/0") else {
        return Some(vec![state("Actions", "Actions", "aucune exécution", "no run")]);
    };
    let status = text(run, "/conclusion")
        .filter(|c| !c.is_empty())
        .or_else(|| text(run, "/status"))?;
    let (fr, en, tone) = match status {
        "success" => ("réussie", "passed", Some(Tone::Good)),
        "failure" => ("échouée", "failed", Some(Tone::Bad)),
        "blocked" => ("à valider", "awaiting approval", Some(Tone::Warn)),
        "cancelled" => ("annulée", "cancelled", None),
        "skipped" => ("ignorée", "skipped", None),
        _ => ("en cours", "running", None),
    };
    let branch = text(run, "/prettyref").or_else(|| text(run, "/head_branch"));
    let branch = branch.unwrap_or_default();
    Some(vec![Stat {
        label: Label::Text(format!("CI {branch}").trim_end().to_owned()),
        value: json!({ "fr": fr, "en": en }),
        unit: Unit::Text,
        tone,
    }])
}

fn unraid_ups(r: &[Value]) -> Option<Vec<Stat>> {
    let Some(ups) = r[0].pointer("/data/upsDevices")?.as_array()?.first() else {
        return Some(vec![state("Onduleur", "UPS", "absent", "none")]);
    };
    let status = text(ups, "/status")?;
    let lower = status.to_lowercase();
    let (fr, en, tone) = match lower.as_str() {
        "online" => ("sur secteur", "on mains", Tone::Good),
        "on battery" => ("sur batterie", "on battery", Tone::Bad),
        "low battery" => ("batterie faible", "low battery", Tone::Bad),
        _ => (status, status, Tone::Warn),
    };
    let mut stats = vec![state("Onduleur", "UPS", fr, en).tone(tone)];
    if let Some(charge) = num(ups, "/battery/chargeLevel") {
        stats.push(Stat::new("Batterie", "Battery", charge, Unit::Percent).tone_if(charge < 50.0, Tone::Warn));
    }
    if let Some(runtime) = num(ups, "/battery/estimatedRuntime").filter(|s| *s > 0.0) {
        stats.push(Stat::text(
            "Autonomie",
            "Runtime",
            format!("{} min", (runtime / 60.0).round()),
        ));
    }
    if let Some(load) = num(ups, "/power/loadPercentage") {
        stats.push(Stat::new("Charge", "Load", load, Unit::Percent).tone_if(load >= 80.0, Tone::Warn));
    }
    Some(stats)
}

fn slskd_status(r: &[Value]) -> Option<Vec<Stat>> {
    let app = &r[0];
    let online = app.pointer("/server/isLoggedIn")?.as_bool()?;
    let (fr, en, tone) = if online {
        ("connecté", "connected", Tone::Good)
    } else {
        ("déconnecté", "disconnected", Tone::Bad)
    };
    let mut stats = vec![state("Soulseek", "Soulseek", fr, en).tone(tone)];
    if let Some(files) = num(app, "/shares/files") {
        stats.push(Stat::count("Fichiers partagés", "Shared files", files));
    }
    if app.pointer("/version/isUpdateAvailable") == Some(&Value::Bool(true)) {
        stats.push(state("Mise à jour", "Update", "disponible", "available").tone(Tone::Warn));
    }
    Some(stats)
}

/// Transferts groupés par utilisateur puis par dossier ; `state` combine plusieurs mots (« Completed, Succeeded »).
fn slskd_transfers(r: &[Value]) -> Option<Vec<Stat>> {
    let files = |v: &Value| -> Option<Vec<(String, f64)>> {
        let mut all = Vec::new();
        for user in v.as_array()? {
            for directory in user["directories"].as_array().into_iter().flatten() {
                for file in directory["files"].as_array().into_iter().flatten() {
                    let state = text(file, "/state").unwrap_or_default().to_owned();
                    all.push((state, num(file, "/averageSpeed").unwrap_or(0.0)));
                }
            }
        }
        Some(all)
    };
    let (down, up) = (files(&r[0])?, files(&r[1])?);
    let active = |list: &[(String, f64)]| list.iter().filter(|(s, _)| s.contains("InProgress")).count() as f64;
    let queued = down
        .iter()
        .filter(|(s, _)| s.contains("Queued") || s.contains("Requested"))
        .count() as f64;
    let speed: f64 = down
        .iter()
        .filter(|(s, _)| s.contains("InProgress"))
        .map(|(_, v)| v)
        .sum();
    let mut stats = vec![
        Stat::count("Téléchargements", "Downloads", active(&down)),
        Stat::count("Envois", "Uploads", active(&up)),
    ];
    if queued > 0.0 {
        stats.push(Stat::count("En attente", "Queued", queued));
    }
    if speed > 0.0 {
        stats.push(Stat::new("Réception", "Download", speed, Unit::BytesPerSecond));
    }
    Some(stats)
}

fn updates(count: f64) -> Stat {
    Stat::count("Mises à jour", "Updates", count).tone_if(count > 0.0, Tone::Warn)
}

fn running(up: f64, total: f64) -> Stat {
    Stat::text("En marche", "Running", format!("{up}/{total}"))
}

fn dockhand_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let environments = r[0].as_array()?;
    let sum = |ptr| environments.iter().filter_map(|e| num(e, ptr)).sum::<f64>();
    Some(vec![
        running(sum("/containers/running"), sum("/containers/total")),
        updates(sum("/containers/pendingUpdates")),
    ])
}

fn arcane_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let containers = &r[0]["data"];
    Some(vec![
        running(
            num(containers, "/runningContainers")?,
            num(containers, "/totalContainers")?,
        ),
        updates(num(&r[1], "/data/imagesWithUpdates").unwrap_or(0.0)),
    ])
}

fn komodo_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let unhealthy = num(&r[0], "/unhealthy").unwrap_or(0.0);
    let mut stats = vec![running(num(&r[0], "/running")?, num(&r[0], "/total")?)];
    if unhealthy > 0.0 {
        stats.push(Stat::count("En mauvaise santé", "Unhealthy", unhealthy).tone(Tone::Bad));
    }
    Some(stats)
}

fn komodo_stacks(r: &[Value]) -> Option<Vec<Stat>> {
    let (up, total) = (num(&r[0], "/running")?, num(&r[0], "/total")?);
    let bad = num(&r[0], "/unhealthy").unwrap_or(0.0);
    Some(vec![
        Stat::text("Stacks", "Stacks", format!("{up}/{total}")).tone_if(bad > 0.0, Tone::Bad),
    ])
}

fn komodo_servers(r: &[Value]) -> Option<Vec<Stat>> {
    let total = num(&r[0], "/total")? - num(&r[0], "/disabled").unwrap_or(0.0);
    let bad = num(&r[0], "/unhealthy").unwrap_or(0.0);
    Some(vec![
        Stat::text("Serveurs", "Servers", format!("{}/{total}", total - bad)).tone_if(bad > 0.0, Tone::Bad),
    ])
}

fn unread(count: f64) -> Stat {
    Stat::count("Non lus", "Unread", count)
}

fn freshrss_unread(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        unread(num(&r[0], "/max")?),
        Stat::count("Flux", "Feeds", len(&r[1], "/subscriptions")?),
    ])
}

fn miniflux_unread(r: &[Value]) -> Option<Vec<Stat>> {
    let feeds = r[0].get("unreads")?.as_object()?;
    Some(vec![unread(feeds.values().filter_map(Value::as_f64).sum())])
}

fn karakeep_bookmarks(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Favoris", "Bookmarks", num(&r[0], "/numBookmarks")?),
        Stat::count("Préférés", "Favourites", num(&r[0], "/numFavorites").unwrap_or(0.0)),
    ])
}

fn komga_library(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Bibliothèques", "Libraries", len(&r[0], "")?),
        Stat::count("Séries", "Series", num(&r[1], "/totalElements")?),
        Stat::count("Livres", "Books", num(&r[2], "/totalElements")?),
    ])
}

fn kavita_library(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Séries", "Series", num(&r[0], "/seriesCount")?),
        Stat::count("Fichiers", "Files", num(&r[0], "/totalFiles")?),
    ])
}

fn healthchecks_checks(r: &[Value]) -> Option<Vec<Stat>> {
    let checks = r[0]["checks"].as_array()?;
    let count = |status: &str| checks.iter().filter(|c| c["status"] == status).count() as f64;
    let (down, late) = (count("down"), count("grace"));
    let mut stats = vec![
        Stat::count("À l'heure", "Up", count("up")),
        Stat::count("En échec", "Down", down).tone_if(down > 0.0, Tone::Bad),
    ];
    if late > 0.0 {
        stats.push(Stat::count("En retard", "Late", late).tone(Tone::Warn));
    }
    Some(stats)
}

fn gatus_endpoints(r: &[Value]) -> Option<Vec<Stat>> {
    let endpoints = r[0].as_array()?;
    let up = endpoints
        .iter()
        .filter(|e| {
            let last = e["results"].as_array().and_then(|results| results.last());
            last.is_some_and(|result| result["success"] == true)
        })
        .count();
    Some(vec![ratio("En ligne", "Up", up, endpoints.len())])
}

/// Les entiers 64 bits arrivent en chaînes (protobuf en JSON) ; `status` commence par la dernière sauvegarde.
fn backrest_plans(r: &[Value]) -> Option<Vec<Stat>> {
    let Some(plans) = r[0].get("planSummaries") else {
        return Some(vec![Stat::count("Plans", "Plans", 0.0)]);
    };
    let plans = plans.as_array()?;
    let failing = plans
        .iter()
        .filter(|p| text(p, "/recentBackups/status/0") == Some("STATUS_ERROR"))
        .count() as f64;
    let sum = |ptr| plans.iter().filter_map(|p| num(p, ptr)).sum::<f64>();
    let failed = sum("/backupsFailed30days");
    Some(vec![
        Stat::count("Plans en échec", "Failing plans", failing).tone_if(failing > 0.0, Tone::Bad),
        Stat::count("Échecs (30 j)", "Failures (30 d)", failed).tone_if(failed > 0.0, Tone::Warn),
        Stat::new(
            "Ajoutés (30 j)",
            "Added (30 d)",
            sum("/bytesAddedLast30days"),
            Unit::Bytes,
        ),
    ])
}

fn gluetun_vpn(r: &[Value]) -> Option<Vec<Stat>> {
    let (fr, en, tone) = match text(&r[0], "/status")? {
        "running" => ("connecté", "connected", Tone::Good),
        _ => ("arrêté", "stopped", Tone::Bad),
    };
    let mut stats = vec![state("VPN", "VPN", fr, en).tone(tone)];
    if let Some(country) = text(&r[1], "/country").filter(|c| !c.is_empty()) {
        stats.push(Stat::text("Pays", "Country", country));
    }
    if let Some(ip) = text(&r[1], "/public_ip").filter(|ip| !ip.is_empty()) {
        stats.push(Stat::text("IP", "IP", ip));
    }
    Some(stats)
}

fn romm_library(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![
        Stat::count("Jeux", "Games", num(&r[0], "/ROMS")?),
        Stat::count("Plateformes", "Platforms", num(&r[0], "/PLATFORMS")?),
    ];
    if let Some(size) = num(&r[0], "/TOTAL_FILESIZE_BYTES").or_else(|| num(&r[0], "/FILESIZE")) {
        stats.push(Stat::new("Taille", "Size", size, Unit::Bytes));
    }
    Some(stats)
}

fn changedetection_changes(r: &[Value]) -> Option<Vec<Stat>> {
    let watches = r[0].as_object()?;
    let changed = watches
        .values()
        .filter(|w| num(w, "/last_changed").is_some_and(|t| t > 0.0) && w["viewed"] != true)
        .count() as f64;
    Some(vec![
        Stat::count("Changements", "Changes", changed).tone_if(changed > 0.0, Tone::Warn),
        Stat::count("Pages suivies", "Watched pages", watches.len() as f64),
    ])
}

fn n8n_executions(r: &[Value]) -> Option<Vec<Stat>> {
    let executions = r[0]["data"].as_array()?;
    let failed = executions
        .iter()
        .filter(|e| matches!(text(e, "/status"), Some("error" | "crashed")))
        .count() as f64;
    Some(vec![
        Stat::count("Échecs (50 dernières)", "Failures (last 50)", failed).tone_if(failed > 0.0, Tone::Bad),
    ])
}

fn n8n_workflows(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count(
        "Workflows actifs",
        "Active workflows",
        len(&r[0], "/data")?,
    )])
}

fn ollama_models(r: &[Value]) -> Option<Vec<Stat>> {
    let models = r[0]["models"].as_array()?;
    let size: f64 = models.iter().filter_map(|m| num(m, "/size")).sum();
    Some(vec![
        Stat::count("Modèles", "Models", models.len() as f64),
        Stat::new("Taille", "Size", size, Unit::Bytes),
    ])
}

fn jellystat_views(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![
        Stat::count("Films (30 j)", "Movies (30 d)", num(&r[0], "/Movie")?),
        Stat::count("Séries (30 j)", "Shows (30 d)", num(&r[0], "/Series")?),
    ];
    let songs = num(&r[0], "/Audio").unwrap_or_default();
    if songs > 0.0 {
        stats.push(Stat::count("Musique (30 j)", "Music (30 d)", songs));
    }
    Some(stats)
}

fn photoprism_library(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Photos", "Photos", num(&r[0], "/count/photos")?),
        Stat::count("Vidéos", "Videos", num(&r[0], "/count/videos")?),
        Stat::count("Albums", "Albums", num(&r[0], "/count/albums")?),
    ])
}

fn calibre_web_library(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Livres", "Books", num(&r[0], "/books")?),
        Stat::count("Auteurs", "Authors", num(&r[0], "/authors")?),
        Stat::count("Séries", "Series", num(&r[0], "/series")?),
    ])
}

fn kapowarr_library(r: &[Value]) -> Option<Vec<Stat>> {
    let stats = &r[0]["result"];
    Some(vec![
        Stat::count("Volumes", "Volumes", num(stats, "/volumes")?),
        Stat::count("Numéros", "Issues", num(stats, "/downloaded_issues")?),
        Stat::new("Taille", "Size", num(stats, "/total_file_size")?, Unit::Bytes),
    ])
}

fn wizarr_invitations(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Utilisateurs", "Users", num(&r[0], "/users")?),
        Stat::count("Invitations en attente", "Pending invitations", num(&r[0], "/pending")?),
    ])
}

fn linkding_bookmarks(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Favoris", "Bookmarks", num(&r[0], "/count")?),
        Stat::count("Non lus", "Unread", num(&r[1], "/count")?),
    ])
}

fn bookstack_content(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Livres", "Books", num(&r[0], "/total")?),
        Stat::count("Pages", "Pages", num(&r[1], "/total")?),
    ])
}

fn trilium_notes(r: &[Value]) -> Option<Vec<Stat>> {
    let mut stats = vec![Stat::count("Notes", "Notes", num(&r[0], "/database/activeNotes")?)];
    if let Some(size) = num(&r[0], "/statistics/databaseSizeBytes") {
        stats.push(Stat::new("Base", "Database", size, Unit::Bytes));
    }
    Some(stats)
}

fn tandoor_recipes(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("Recettes", "Recipes", num(&r[0], "/count")?)])
}

/// `overdue` : date de durabilité dépassée ; `expired` : date limite dépassée. Un produit n'est que dans une liste.
fn grocy_stock(r: &[Value]) -> Option<Vec<Stat>> {
    let past = len(&r[0], "/overdue_products")? + len(&r[0], "/expired_products")?;
    let missing = len(&r[0], "/missing_products")?;
    Some(vec![
        Stat::count("À consommer", "Due soon", len(&r[0], "/due_products")?),
        Stat::count("Date dépassée", "Past date", past).tone_if(past > 0.0, Tone::Bad),
        Stat::count("Manquants", "Missing", missing).tone_if(missing > 0.0, Tone::Warn),
    ])
}

fn homebox_inventory(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![
        Stat::count("Objets", "Items", num(&r[0], "/totalItems")?),
        Stat::count("Lieux", "Locations", num(&r[0], "/totalLocations")?),
        Stat::count("Sous garantie", "Under warranty", num(&r[0], "/totalWithWarranty")?),
    ])
}

fn homebridge_status(r: &[Value]) -> Option<Vec<Stat>> {
    let (fr, en, tone) = match text(&r[0], "/status")? {
        "down" => ("arrêté", "down", Tone::Bad),
        "pending" => ("démarrage", "starting", Tone::Warn),
        _ => ("en marche", "running", Tone::Good),
    };
    let mut stats = vec![state("Homebridge", "Homebridge", fr, en).tone(tone)];
    let children = r[1].as_array()?;
    if !children.is_empty() {
        let up = children.iter().filter(|c| c["status"] == "ok").count();
        stats.push(ratio("Passerelles filles", "Child bridges", up, children.len()));
    }
    Some(stats)
}

/// Puissance en watts, en kilowatts à partir de 1 000. L'ajout de zéro évite « -0 W ».
fn power(fr: &'static str, en: &'static str, watts: f64) -> Stat {
    if watts.abs() < 1000.0 {
        let value = format!("{} W", watts.round() + 0.0);
        return state(fr, en, &value, &value);
    }
    let value = format!("{:.1} kW", watts / 1000.0);
    state(fr, en, &value.replace('.', ","), &value)
}

/// Les anciennes versions d'evcc placent l'état sous `result`, et la puissance du réseau dans `gridPower`.
fn evcc_power(r: &[Value]) -> Option<Vec<Stat>> {
    let site = r[0].get("result").unwrap_or(&r[0]);
    let mut stats = Vec::new();
    if let Some(solar) = num(site, "/pvPower") {
        stats.push(power("Solaire", "Solar", solar));
    }
    if let Some(grid) = num(site, "/grid/power").or_else(|| num(site, "/gridPower")) {
        stats.push(power("Réseau", "Grid", grid));
    }
    stats.push(power("Maison", "Home", num(site, "/homePower")?));
    let points = site["loadpoints"].as_array()?;
    let charging = points.iter().filter_map(|p| num(p, "/chargePower")).sum();
    stats.push(power("Recharge", "Charging", charging));
    Some(stats)
}

/// Moonraker répond même quand Klipper, donc l'imprimante, est éteint.
fn klipper_printer(r: &[Value]) -> Option<Vec<Stat>> {
    let (fr, en, tone) = match text(&r[0], "/result/klippy_state")? {
        "ready" => ("prête", "ready", Tone::Good),
        "startup" => ("démarrage", "starting", Tone::Warn),
        "disconnected" => ("éteinte", "off", Tone::Warn),
        "shutdown" => ("arrêt d'urgence", "shut down", Tone::Bad),
        _ => ("erreur", "error", Tone::Bad),
    };
    Some(vec![state("Imprimante", "Printer", fr, en).tone(tone)])
}

fn klipper_job(r: &[Value]) -> Option<Vec<Stat>> {
    let status = r[0].pointer("/result/status")?;
    let printing = text(status, "/print_stats/state")?;
    let (fr, en) = match printing {
        "printing" => ("en cours", "printing"),
        "paused" => ("en pause", "paused"),
        "complete" => ("terminée", "complete"),
        "cancelled" => ("annulée", "cancelled"),
        "error" => ("en erreur", "failed"),
        _ => ("aucune", "none"),
    };
    let mut stats = vec![state("Impression", "Print", fr, en).tone_if(printing == "error", Tone::Bad)];
    let progress = num(status, "/display_status/progress").or_else(|| num(status, "/virtual_sdcard/progress"));
    if let Some(progress) = progress.filter(|_| matches!(printing, "printing" | "paused")) {
        stats.push(Stat::new("Avancement", "Progress", progress * 100.0, Unit::Percent));
    }
    Some(stats)
}

/// `state` est une phrase en anglais, « Offline after error » par exemple.
fn octoprint_job(r: &[Value]) -> Option<Vec<Stat>> {
    let raw = text(&r[0], "/state")?;
    let lower = raw.to_lowercase();
    let is = |start: &str| lower.starts_with(start);
    let (fr, en, tone) = if is("printing") {
        ("impression", "printing", Tone::Good)
    } else if is("operational") {
        ("prête", "ready", Tone::Good)
    } else if is("paus") {
        ("en pause", "paused", Tone::Warn)
    } else if is("offline") {
        ("éteinte", "off", Tone::Warn)
    } else {
        (raw, raw, Tone::Warn)
    };
    let mut stats = vec![state("Imprimante", "Printer", fr, en).tone(tone)];
    if is("printing") || is("paus") {
        if let Some(done) = num(&r[0], "/progress/completion") {
            stats.push(Stat::new("Avancement", "Progress", done, Unit::Percent));
        }
        if let Some(left) = num(&r[0], "/progress/printTimeLeft") {
            stats.push(Stat::text("Reste", "Left", format!("{} min", (left / 60.0).round())));
        }
    }
    Some(stats)
}

fn netdata_alarms(r: &[Value]) -> Option<Vec<Stat>> {
    let critical = num(&r[0], "/alarms/critical")?;
    let warning = num(&r[0], "/alarms/warning")?;
    Some(vec![
        Stat::count("Critiques", "Critical", critical).tone_if(critical > 0.0, Tone::Bad),
        Stat::count("Avertissements", "Warnings", warning).tone_if(warning > 0.0, Tone::Warn),
    ])
}

fn prometheus_targets(r: &[Value]) -> Option<Vec<Stat>> {
    let targets = r[0].pointer("/data/activeTargets")?.as_array()?;
    let up = targets.iter().filter(|t| t["health"] == "up").count();
    Some(vec![ratio("Cibles en ligne", "Targets up", up, targets.len())])
}

fn prometheus_alerts(r: &[Value]) -> Option<Vec<Stat>> {
    let alerts = r[0].pointer("/data/alerts")?.as_array()?;
    let firing = alerts.iter().filter(|a| a["state"] == "firing").count() as f64;
    Some(vec![
        Stat::count("Alertes", "Alerts", firing).tone_if(firing > 0.0, Tone::Bad),
    ])
}

/// `ups.status` réunit plusieurs codes de NUT : `OL CHRG` (sur secteur, en charge), `OB DISCHRG` (sur batterie), `LB`
/// (batterie faible). De plusieurs onduleurs, celui qui n'est plus sur secteur est montré.
fn peanut_ups(r: &[Value]) -> Option<Vec<Stat>> {
    let devices = r[0].as_array()?;
    let has = |ups: &Value, code: &str| text(ups, "/ups.status").is_some_and(|s| s.split(' ').any(|c| c == code));
    let Some(ups) = devices.iter().find(|u| !has(u, "OL")).or_else(|| devices.first()) else {
        return Some(vec![state("Onduleur", "UPS", "absent", "none")]);
    };
    let (fr, en, tone) = if has(ups, "LB") {
        ("batterie faible", "low battery", Tone::Bad)
    } else if has(ups, "OB") {
        ("sur batterie", "on battery", Tone::Bad)
    } else if has(ups, "OL") {
        ("sur secteur", "on mains", Tone::Good)
    } else {
        ("inconnu", "unknown", Tone::Warn)
    };
    let mut stats = vec![state("Onduleur", "UPS", fr, en).tone(tone)];
    if let Some(charge) = num(ups, "/battery.charge") {
        stats.push(Stat::new("Batterie", "Battery", charge, Unit::Percent).tone_if(charge < 50.0, Tone::Warn));
    }
    if let Some(runtime) = num(ups, "/battery.runtime").filter(|s| *s > 0.0) {
        let minutes = (runtime / 60.0).round();
        stats.push(Stat::text("Autonomie", "Runtime", format!("{minutes} min")));
    }
    if let Some(load) = num(ups, "/ups.load") {
        stats.push(Stat::new("Charge", "Load", load, Unit::Percent).tone_if(load >= 80.0, Tone::Warn));
    }
    Some(stats)
}

fn cup_updates(r: &[Value]) -> Option<Vec<Stat>> {
    let updates = num(&r[0], "/metrics/updates_available")?;
    let mut stats = vec![
        Stat::count("Images", "Images", num(&r[0], "/metrics/monitored_images")?),
        Stat::count("Mises à jour", "Updates", updates).tone_if(updates > 0.0, Tone::Warn),
    ];
    let failing = num(&r[0], "/metrics/unknown").unwrap_or_default();
    if failing > 0.0 {
        stats.push(Stat::count("Vérifications en échec", "Failed checks", failing).tone(Tone::Bad));
    }
    Some(stats)
}

fn kopia_sources(r: &[Value]) -> Option<Vec<Stat>> {
    let sources = r[0]["sources"].as_array()?;
    let failing = sources
        .iter()
        .filter(|s| num(s, "/lastSnapshot/stats/errorCount").is_some_and(|n| n > 0.0))
        .count() as f64;
    let never = sources.iter().filter(|s| s["lastSnapshot"].is_null()).count() as f64;
    let mut stats = vec![
        Stat::count("Sources", "Sources", sources.len() as f64),
        Stat::count("En erreur", "With errors", failing).tone_if(failing > 0.0, Tone::Bad),
    ];
    if never > 0.0 {
        stats.push(Stat::count("Jamais sauvegardées", "Never backed up", never).tone(Tone::Warn));
    }
    Some(stats)
}

fn technitium_stats(r: &[Value]) -> Option<Vec<Stat>> {
    let stats = r[0].pointer("/response/stats")?;
    let queries = num(stats, "/totalQueries")?;
    let blocked = percent(num(stats, "/totalBlocked")?, queries).unwrap_or_default();
    Some(vec![
        Stat::count("Requêtes", "Queries", queries),
        Stat::new("Bloquées", "Blocked", blocked, Unit::Percent),
        Stat::count("Clients", "Clients", num(stats, "/totalClients")?),
    ])
}

/// Un téléphone éteint n'est pas une panne : pas de couleur d'alerte.
fn netbird_peers(r: &[Value]) -> Option<Vec<Stat>> {
    let peers = r[0].as_array()?;
    let connected = peers.iter().filter(|p| p["connected"] == true).count();
    let expired = peers.iter().filter(|p| p["login_expired"] == true).count() as f64;
    let mut stats = vec![Stat::text(
        "Connectées",
        "Connected",
        format!("{connected}/{}", peers.len()),
    )];
    if expired > 0.0 {
        stats.push(Stat::count("Connexions expirées", "Expired logins", expired).tone(Tone::Warn));
    }
    Some(stats)
}

/// Jenkins donne l'état d'un job par une couleur, suivie de `_anime` pendant un build ; un dossier n'en a pas.
fn jenkins_jobs(r: &[Value]) -> Option<Vec<Stat>> {
    let jobs = r[0]["jobs"].as_array()?;
    let colors: Vec<&str> = jobs.iter().filter_map(|j| text(j, "/color")).collect();
    let count = |test: fn(&str) -> bool| colors.iter().filter(|c| test(c)).count() as f64;
    let failing = count(|c| c.starts_with("red"));
    let unstable = count(|c| c.starts_with("yellow"));
    let mut stats = vec![
        Stat::count("Jobs", "Jobs", colors.len() as f64),
        Stat::count("En échec", "Failing", failing).tone_if(failing > 0.0, Tone::Bad),
    ];
    if unstable > 0.0 {
        stats.push(Stat::count("Instables", "Unstable", unstable).tone(Tone::Warn));
    }
    stats.push(Stat::count("En cours", "Running", count(|c| c.ends_with("_anime"))));
    Some(stats)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn run(app: &str, widget: &str, responses: &[Value]) -> Vec<(String, Value)> {
        let fields = HashMap::from([
            ("entities".to_owned(), "sensor.salon, light.cuisine".to_owned()),
            (
                "repository".to_owned(),
                "https://github.com/octocat/hello-world".to_owned(),
            ),
        ]);
        let plan = plan(
            app,
            widget,
            &Ctx {
                fields: &fields,
                today: 0,
            },
        )
        .expect("widget connu");
        assert_eq!(plan.requests.len(), responses.len(), "{app}/{widget}");
        (plan.parse)(responses)
            .unwrap_or_else(|| panic!("{app}/{widget} : réponse non comprise"))
            .into_iter()
            .map(|s| {
                let label = match s.label {
                    super::super::Label::Localized { en, .. } => en.to_owned(),
                    super::super::Label::Text(t) => t,
                };
                (label, s.value)
            })
            .collect()
    }

    fn value(stats: &[(String, Value)], label: &str) -> Value {
        stats
            .iter()
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("{label} absent de {stats:?}"))
            .1
            .clone()
    }

    #[test]
    fn arr_apps() {
        let queue = run("sonarr", "queue", &[json!({ "totalRecords": 3, "records": [] })]);
        assert_eq!(value(&queue, "Queued"), 3.0);
        let calendar = run("radarr", "calendar", &[json!([{ "title": "A" }, { "title": "B" }])]);
        assert_eq!(value(&calendar, "Next 7 days"), 2.0);
        let health = run("prowlarr", "health", &[json!([{ "type": "warning", "message": "x" }])]);
        assert_eq!(value(&health, "Alerts"), 1.0);
        let indexers = run(
            "prowlarr",
            "indexers",
            &[
                json!([{ "enable": true }, { "enable": true }, { "enable": false }]),
                json!([{ "indexerId": 1, "disabledTill": "2026-12-17T10:00:00Z" }]),
            ],
        );
        assert_eq!(value(&indexers, "Enabled"), 2.0);
        assert_eq!(value(&indexers, "Failing"), 1.0);
        let plan = plan(
            "sonarr",
            "calendar",
            &Ctx {
                fields: &HashMap::new(),
                today: 20_804,
            },
        )
        .unwrap();
        assert_eq!(plan.requests[0].path, "/calendar?start=2026-12-17&end=2026-12-24");
    }

    #[test]
    fn media_apps() {
        let sessions = json!([{ "UserName": "a", "NowPlayingItem": { "Name": "Film" } }, { "UserName": "b" }]);
        assert_eq!(value(&run("jellyfin", "now_playing", &[sessions]), "Playing"), 1.0);
        let counts = json!({ "MovieCount": 120, "SeriesCount": 14, "EpisodeCount": 900, "SongCount": 0 });
        let library = run("jellyfin", "library", &[counts]);
        assert_eq!(library.len(), 2);
        let plex = json!({ "MediaContainer": { "size": 2, "Metadata": [{ "TranscodeSession": {} }, {}] } });
        let plex = run("plex", "now_playing", &[plex]);
        assert_eq!(value(&plex, "Transcodes"), 1.0);
        let seerr = run(
            "seerr",
            "requests",
            &[json!({ "total": 9, "pending": 2, "approved": 3, "processing": 1, "available": 4 })],
        );
        assert_eq!(value(&seerr, "Pending"), 2.0);
        let abs = run("audiobookshelf", "in_progress", &[json!({ "libraryItems": [{}, {}] })]);
        assert_eq!(value(&abs, "In progress"), 2.0);
    }

    #[test]
    fn network_apps() {
        let summary = json!({ "queries": { "total": 1000, "blocked": 150, "percent_blocked": 15.0 } });
        let pihole = run(
            "pihole",
            "summary",
            &[summary, json!({ "blocking": "disabled", "timer": 120 })],
        );
        assert_eq!(value(&pihole, "Blocked"), 15.0);
        assert_eq!(
            value(&pihole, "Blocking"),
            json!({ "fr": "désactivé", "en": "disabled" })
        );
        let top = run(
            "pihole",
            "top_blocked",
            &[json!({ "domains": [{ "domain": "ads.example", "count": 9 }] })],
        );
        assert_eq!(value(&top, "Most blocked"), "ads.example");
        let adguard = run(
            "adguard-home",
            "summary",
            &[
                json!({ "num_dns_queries": 200, "num_blocked_filtering": 50 }),
                json!({ "protection_enabled": true }),
            ],
        );
        assert_eq!(value(&adguard, "Blocked"), 25.0);
        assert_eq!(adguard.len(), 2);
        let npm = run(
            "nginx-proxy-manager",
            "proxy_hosts",
            &[json!({ "proxy": 12, "redirection": 1, "stream": 0, "dead": 0 })],
        );
        assert_eq!(value(&npm, "Proxy hosts"), 12.0);
        let certs = json!([{ "expires_on": "2001-01-01 00:00:00" }, { "expires_on": "2999-01-01T00:00:00.000Z" }]);
        assert_eq!(
            value(&run("nginx-proxy-manager", "certificates", &[certs]), "Under 14 days"),
            1.0
        );
    }

    #[test]
    fn monitoring_and_downloads() {
        let metrics = "# HELP monitor_status x\nmonitor_status{monitor_name=\"a\"} 1\nmonitor_status{monitor_name=\"b\"} 0\n\
                       monitor_status_other 5\nmonitor_cert_days_remaining{monitor_name=\"a\"} 7\n";
        let kuma = run("uptime-kuma", "monitors", &[Value::from(metrics)]);
        assert_eq!(value(&kuma, "Up"), 1.0);
        assert_eq!(value(&kuma, "Down"), 1.0);
        assert_eq!(
            value(
                &run("uptime-kuma", "certificates", &[Value::from(metrics)]),
                "Under 14 days"
            ),
            1.0
        );
        let sab = json!({ "queue": { "status": "Downloading", "kbpersec": "1024.5", "noofslots": 2, "timeleft": "0:10:00" } });
        let sab = run("sabnzbd", "queue", &[sab]);
        assert_eq!(value(&sab, "Speed"), 1024.5 * 1024.0);
        assert_eq!(value(&sab, "Left"), "0:10:00");
        let qbit = run(
            "qbittorrent",
            "transfer",
            &[json!({ "dl_info_speed": 2048, "up_info_speed": 512, "connection_status": "connected" })],
        );
        assert_eq!(qbit.len(), 2);
    }

    #[test]
    fn server_apps() {
        let resources = json!({ "data": [
            { "type": "node", "status": "online", "cpu": 0.5, "maxcpu": 4, "mem": 4, "maxmem": 16 },
            { "type": "node", "status": "offline" },
            { "type": "qemu", "status": "running" }, { "type": "qemu", "status": "stopped" },
        ]});
        let overview = run("proxmox", "overview", std::slice::from_ref(&resources));
        assert_eq!(value(&overview, "Nodes"), "1/2");
        assert_eq!(value(&overview, "VMs"), "1/2");
        let node = run("proxmox", "node", &[resources]);
        assert_eq!(value(&node, "CPU"), 50.0);
        assert_eq!(value(&node, "Memory"), 25.0);
        let storage = json!({ "data": [
            { "storage": "local", "status": "available", "shared": 0, "disk": 50, "maxdisk": 100 },
            { "storage": "nas", "status": "available", "shared": 1, "disk": 10, "maxdisk": 100 },
            { "storage": "nas", "status": "available", "shared": 1, "disk": 10, "maxdisk": 100 },
        ]});
        assert_eq!(value(&run("proxmox", "storage", &[storage]), "Used"), 30.0);
        let endpoints = json!([{ "Status": 1, "Snapshots": [{ "RunningContainerCount": 5, "StoppedContainerCount": 1, "UnhealthyContainerCount": 1 }] }]);
        assert_eq!(
            value(
                &run("portainer", "containers", std::slice::from_ref(&endpoints)),
                "Unhealthy"
            ),
            1.0
        );
        assert_eq!(value(&run("portainer", "environments", &[endpoints]), "Online"), "1/1");
        let array = json!({ "data": { "array": { "state": "STARTED", "capacity": { "kilobytes": { "used": "250", "total": "1000", "free": "750" } } } } });
        assert_eq!(value(&run("unraid", "array", &[array]), "Used"), 25.0);
        let disks = json!({ "data": { "array": {
            "disks": [{ "status": "DISK_OK", "temp": 35 }, { "status": "DISK_DSBL", "temp": null }, { "status": "DISK_NP" }],
            "parities": [{ "status": "DISK_OK", "temp": 41 }] } } });
        let disks = run("unraid", "disks", &[disks]);
        assert_eq!(value(&disks, "Disks"), 3.0);
        assert_eq!(value(&disks, "Faults"), 1.0);
        assert_eq!(value(&disks, "Hottest"), 41.0);
        let containers =
            json!({ "data": { "docker": { "containers": [{ "state": "RUNNING" }, { "state": "EXITED" }] } } });
        let stats = run("unraid", "containers", &[containers]);
        assert_eq!(value(&stats, "Stopped"), 1.0);
        assert!(
            stats.iter().all(|(l, _)| l != "Updates"),
            "rien à signaler sans mise à jour"
        );
        let outdated = json!({ "data": { "docker": { "containers": [
            { "state": "RUNNING", "isUpdateAvailable": true }, { "state": "RUNNING", "isUpdateAvailable": false }] } } });
        assert_eq!(value(&run("unraid", "containers", &[outdated]), "Updates"), 1.0);
        let notifications = json!({ "data": { "notifications": { "overview": { "unread": { "info": 4, "warning": 1, "alert": 0 } } } } });
        let stats = run("unraid", "notifications", &[notifications]);
        assert_eq!(
            (value(&stats, "Alerts"), value(&stats, "Warnings")),
            (json!(0.0), json!(1.0))
        );
        let parity = |status: &str, progress: Value, errors: Value| json!({ "data": { "array": { "parityCheckStatus": { "status": status, "progress": progress, "errors": errors } } } });
        let running = run("unraid", "parity", &[parity("RUNNING", json!(37), Value::Null)]);
        assert_eq!(value(&running, "Progress"), 37.0);
        let done = run("unraid", "parity", &[parity("COMPLETED", json!(100), json!(2))]);
        assert_eq!(value(&done, "Parity")["en"], "errors");
        assert_eq!(value(&done, "Errors"), 2.0);
        let never = run("unraid", "parity", &[parity("NEVER_RUN", Value::Null, Value::Null)]);
        assert_eq!(never.len(), 1);
    }

    #[test]
    fn files_and_other_apps() {
        let info = json!({ "ocs": { "data": {
            "nextcloud": { "system": { "version": "31.0.2", "mem_total": 1000, "mem_free": 250, "freespace": 5000 },
                           "storage": { "num_files": 42 } },
            "activeUsers": { "last5minutes": 1, "last1hour": 2, "last24hours": 3 } } } });
        assert_eq!(
            value(&run("nextcloud", "system", std::slice::from_ref(&info)), "Memory"),
            75.0
        );
        assert_eq!(
            value(&run("nextcloud", "storage", std::slice::from_ref(&info)), "Files"),
            42.0
        );
        assert_eq!(value(&run("nextcloud", "active_users", &[info]), "Last 24 hours"), 3.0);
        let immich = json!({ "photos": 10, "videos": 2, "usage": 1_000_000 });
        assert_eq!(value(&run("immich", "statistics", &[immich]), "Videos"), 2.0);
        let paperless = json!({ "documents_total": 50, "documents_inbox": null });
        assert_eq!(run("paperless-ngx", "statistics", &[paperless]).len(), 1);
        let devices = json!({ "connections": { "A": { "connected": true }, "B": { "connected": false } } });
        assert_eq!(value(&run("syncthing", "devices", &[devices]), "Connected"), "1/2");
        let version = json!({ "version_current": "2025.10.1", "version_latest": "2025.12.0", "outdated": true });
        assert_eq!(value(&run("authentik", "version", &[version]), "Update"), "2025.12.0");
        assert_eq!(
            value(&run("gitea", "notifications", &[json!({ "new": 4 })]), "Unread"),
            4.0
        );
        let mailcow = json!({ "postfix-mailcow": { "state": "running" }, "dovecot-mailcow": { "state": "exited" } });
        assert_eq!(value(&run("mailcow", "containers", &[mailcow]), "Services up"), "1/2");
        let boxes = json!([{ "percent_in_use": "12" }, { "percent_in_use": 95 }, { "percent_in_use": "- " }]);
        assert_eq!(value(&run("mailcow", "mailboxes", &[boxes]), "Fullest quota"), 95.0);
        assert_eq!(
            value(&run("mailcow", "queue", &[json!({})]), "Queued"),
            0.0,
            "file vide : {{}}"
        );
        assert_eq!(
            value(&run("mailcow", "quarantine", &[json!([{ "id": 1 }])]), "Quarantined"),
            1.0
        );
        assert!(mailcow_queue(&[json!({ "type": "error" })]).is_none());
        let rspamd = json!({ "scanned": 1200, "spam_count": 85, "ham_count": 1115, "actions": { "reject": 40, "no action": 1100 } });
        let spam = run("mailcow", "spam", &[rspamd]);
        assert_eq!(
            (value(&spam, "Spam"), value(&spam, "Rejected")),
            (json!(85.0), json!(40.0))
        );
        assert!(mailcow_spam(&[json!({})]).is_none(), "Rspamd injoignable");
        let bans = run(
            "mailcow",
            "bans",
            &[json!({ "ban_time": 1800, "active_bans": [{ "ip": "203.0.113.7" }] })],
        );
        assert_eq!((value(&bans, "Banned IPs"), bans.len()), (json!(1.0), 1));
        let vmail = json!({ "disk": "/dev/sda1", "used": "13G", "total": "20G", "used_percent": "66%" });
        let storage = run("mailcow", "storage", &[vmail]);
        assert_eq!(
            (value(&storage, "Used"), value(&storage, "Occupied")),
            (json!(66.0), json!("13G / 20G"))
        );
        let jobs = json!([
            { "active": 1, "success": 1 }, { "active": "1", "success": 0 }, { "active": 1, "success": null }, { "active": 0, "success": 0 },
        ]);
        let jobs = run("mailcow", "syncjobs", &[jobs]);
        assert_eq!(
            (value(&jobs, "Sync jobs"), value(&jobs, "Failed")),
            (json!(3.0), json!(1.0))
        );

        let containers = json!([
            { "name": "plex", "updateAvailable": true, "result": { "tag": "1.41.4" } },
            { "name": "sonarr", "updateAvailable": false },
            { "name": "old", "updateAvailable": false, "error": { "message": "Registry unreachable" } },
        ]);
        let wud = run("whats-up-docker", "updates", &[containers]);
        assert_eq!(
            (value(&wud, "Containers"), value(&wud, "Updates")),
            (json!(3.0), json!(1.0))
        );
        assert_eq!(value(&wud, "Failed checks"), 1.0);
        assert_eq!(
            run("whats-up-docker", "updates", &[json!([{ "updateAvailable": false }])]).len(),
            2
        );

        let systems = json!({ "page": 1, "totalItems": 4, "items": [
            { "status": "up", "info": { "cpu": 12.5, "mp": 40.1, "dp": 91.0 } },
            { "status": "up", "info": { "cpu": 55.0, "mp": 20.0, "dp": 30.0 } },
            { "status": "down", "info": { "cpu": 99.0, "mp": 99.0, "dp": 99.0 } },
            { "status": "paused", "info": {} },
        ] });
        let beszel = run("beszel", "systems", &[systems]);
        assert_eq!(value(&beszel, "Online"), "2/3");
        assert_eq!(
            (value(&beszel, "Top CPU"), value(&beszel, "Fullest disk")),
            (json!(55.0), json!(91.0))
        );
        let alerts = run(
            "beszel",
            "alerts",
            &[json!({ "page": 1, "perPage": 1, "totalItems": 2, "items": [{ "id": "a" }] })],
        );
        assert_eq!(value(&alerts, "Alerts"), 2.0);

        let page = |next: bool| {
            let mut v = json!({ "paging": { "size": 2, "limit": 100 }, "messages": [
                { "id": 9, "title": "Sauvegarde échouée", "priority": 8 }, { "id": 8, "title": "OK", "priority": 2 }] });
            if next {
                v["paging"]["next"] = json!("/message?limit=100&since=8");
            }
            v
        };
        let gotify = run("gotify", "messages", &[page(false)]);
        assert_eq!(
            (value(&gotify, "Messages"), value(&gotify, "High priority")),
            (json!(2.0), json!(1.0))
        );
        assert_eq!(value(&run("gotify", "messages", &[page(true)]), "Messages"), "2+");

        let checks = json!([
            { "type": "heading", "text": "System", "extra": [] },
            { "type": "ok", "text": "SSH disallows password-based login.", "extra": [] },
            { "type": "error", "text": "The IP address is listed in the Spamhaus ZEN blocklist.", "extra": [] },
            { "type": "warning", "text": "There are 3 software packages that can be updated.", "extra": [] },
            { "type": "warning", "text": "The SSL certificate expires in 12 days.", "extra": [] },
        ]);
        let miab = run("mail-in-a-box", "status", &[checks]);
        assert_eq!(
            (value(&miab, "Errors"), value(&miab, "Warnings")),
            (json!(1.0), json!(2.0))
        );

        let info = json!({ "Version": "v1.27.0", "Messages": 42, "Unread": 5, "Tags": {} });
        let mailpit = run("mailpit", "messages", &[info]);
        assert_eq!(
            (value(&mailpit, "Messages"), value(&mailpit, "Unread")),
            (json!(42.0), json!(5.0))
        );
        let states = [
            json!({ "entity_id": "sensor.salon", "state": "21.5", "attributes": { "friendly_name": "Salon", "unit_of_measurement": "°C" } }),
            json!({ "entity_id": "light.cuisine", "state": "on", "attributes": {} }),
        ];
        let ha = run("home-assistant", "entities", &states);
        assert_eq!(value(&ha, "Salon"), "21.5 °C");
        assert_eq!(value(&ha, "light.cuisine"), "on");
    }

    #[test]
    fn second_wave_media_apps() {
        let lidarr = run("lidarr", "missing", &[json!({ "totalRecords": 12, "records": [] })]);
        assert_eq!(value(&lidarr, "Missing"), 12.0);
        let badges = json!({ "episodes": 4, "movies": 1, "providers": 1, "status": 0, "announcements": 0 });
        assert_eq!(
            value(&run("bazarr", "missing", std::slice::from_ref(&badges)), "Episodes"),
            4.0
        );
        assert_eq!(value(&run("bazarr", "health", &[badges]), "Failing providers"), 1.0);
        let activity = json!({ "response": { "result": "success", "data": {
            "stream_count": "2", "stream_count_transcode": 1, "wan_bandwidth": 8000, "sessions": [] } } });
        let tautulli = run("tautulli", "activity", &[activity]);
        assert_eq!(value(&tautulli, "Playing"), 2.0);
        assert_eq!(value(&tautulli, "WAN bandwidth"), 1_000_000.0);
        let sessions = json!([{ "UserName": "a", "NowPlayingItem": { "Name": "Film" } }]);
        assert_eq!(value(&run("emby", "now_playing", &[sessions]), "Playing"), 1.0);
        let playing = json!({ "subsonic-response": { "status": "ok", "nowPlaying": { "entry": [{}, {}] } } });
        assert_eq!(value(&run("navidrome", "now_playing", &[playing]), "Playing"), 2.0);
        let idle = json!({ "subsonic-response": { "status": "ok", "nowPlaying": {} } });
        assert_eq!(value(&run("navidrome", "now_playing", &[idle]), "Playing"), 0.0);
        let scan = json!({ "subsonic-response": { "status": "ok", "scanStatus": {
            "scanning": true, "count": 5120, "folderCount": 310 } } });
        let library = run("navidrome", "library", &[scan]);
        assert_eq!(value(&library, "Tracks"), 5120.0);
        assert_eq!(value(&library, "Scan"), json!({ "fr": "en cours", "en": "running" }));
        let path = plan(
            "navidrome",
            "library",
            &Ctx {
                fields: &HashMap::new(),
                today: 0,
            },
        )
        .unwrap();
        assert_eq!(path.requests[0].path, "/getScanStatus?v=1.16.1&c=horizon&f=json");
    }

    #[test]
    fn second_wave_monitoring_apps() {
        let alerts = json!({ "status": "success", "data": { "alerts": [
            { "state": "Alerting" }, { "state": "Alerting (NoData)" }, { "state": "Pending" }, { "state": "Normal" }] } });
        let grafana = run("grafana", "alerts", &[alerts]);
        assert_eq!(value(&grafana, "Firing"), 2.0);
        assert_eq!(value(&grafana, "Pending"), 1.0);
        let quicklook = json!({ "cpu": 12.5, "mem": 93.1, "swap": 0.0 });
        assert_eq!(value(&run("glances", "system", &[quicklook]), "Memory"), 93.1);
        let fs = json!([
            { "device_name": "/dev/sda1", "mnt_point": "/", "percent": 41.0 },
            { "device_name": "/dev/sda1", "mnt_point": "/etc/hosts", "percent": 41.0 },
            { "device_name": "/dev/md1", "mnt_point": "/mnt/disk1", "percent": 88.0 },
            { "device_name": "/dev/sda1", "mnt_point": "/data", "percent": 41.0 }]);
        let disks = run("glances", "disks", &[fs]);
        assert_eq!(
            disks,
            vec![("/mnt/disk1".to_owned(), json!(88.0)), ("/".to_owned(), json!(41.0))]
        );
        let glances = plan(
            "glances",
            "disks",
            &Ctx {
                fields: &HashMap::new(),
                today: 0,
            },
        )
        .unwrap();
        assert_eq!(
            (glances.requests[0].path.as_str(), glances.requests[0].fallback),
            ("/5/fs", Some("/4/fs"))
        );
        let summary = json!({ "success": true, "data": { "summary": {
            "a": { "device": { "device_status": 0, "archived": false }, "smart": { "temp": 34 } },
            "b": { "device": { "device_status": 2, "archived": false }, "smart": { "temp": 52 } },
            "c": { "device": { "device_status": 8, "archived": false } },
            "d": { "device": { "device_status": 1, "archived": true }, "smart": { "temp": 60 } } } } });
        let scrutiny = run("scrutiny", "disks", &[summary]);
        assert_eq!(value(&scrutiny, "Disks"), 3.0);
        assert_eq!(value(&scrutiny, "Failing"), 1.0);
        assert_eq!(value(&scrutiny, "Hottest"), 52.0);
        let result = json!({ "data": { "status": "completed", "healthy": true, "ping": 11.42,
            "download_bits_human": "912.4 Mbps", "upload_bits_human": "301.7 Mbps" } });
        let speed = run("speedtest-tracker", "latest", &[result]);
        assert_eq!(value(&speed, "Download"), "912.4 Mbps");
        assert_eq!(value(&speed, "Ping"), "11 ms");
        let failed = run(
            "speedtest-tracker",
            "latest",
            &[json!({ "data": { "status": "failed" } })],
        );
        assert_eq!(value(&failed, "Latest test"), json!({ "fr": "échec", "en": "failed" }));
    }

    #[test]
    fn second_wave_network_and_server_apps() {
        let overview = json!({ "http": {
            "routers": { "total": 42, "warnings": 0, "errors": 1 },
            "services": { "total": 40, "warnings": 2, "errors": 0 },
            "middlewares": { "total": 5, "warnings": 0, "errors": 0 } } });
        let traefik = run("traefik", "overview", &[overview]);
        assert_eq!(value(&traefik, "Routers"), 42.0);
        assert_eq!(value(&traefik, "Errors"), 1.0);
        assert_eq!(value(&traefik, "Warnings"), 2.0);
        let gateways = json!({ "status": "ok", "items": [
            { "name": "WAN", "status": "none" }, { "name": "LTE", "status": "down" }, { "name": "VPN", "status": "loss" }] });
        let opnsense = run("opnsense", "gateways", &[gateways]);
        assert_eq!(value(&opnsense, "Online"), "2/3");
        assert_eq!(value(&opnsense, "Degraded"), 1.0);
        let memory =
            json!({ "memory": { "total": 8_000_000_000_u64, "used": 2_000_000_000_u64, "total_frmt": "7629" } });
        assert_eq!(value(&run("opnsense", "memory", &[memory]), "Used"), 25.0);
        let stores = json!({ "data": [
            { "store": "main", "total": 1000, "used": 950, "avail": 50 },
            { "store": "usb", "error": "unable to open chunk store" }] });
        let pbs = run("proxmox-backup-server", "datastores", &[stores]);
        assert_eq!(value(&pbs, "main"), 95.0);
        assert_eq!(value(&pbs, "usb"), json!({ "fr": "indisponible", "en": "unavailable" }));
        let tasks = json!({ "data": [
            { "upid": "a", "status": "WARNINGS: 2" }, { "upid": "b", "status": "verify failed" }, { "upid": "c" }] });
        let pbs = run("proxmox-backup-server", "tasks", &[tasks]);
        assert_eq!(value(&pbs, "Failed since yesterday"), 1.0);
        assert_eq!(value(&pbs, "Warnings"), 1.0);
        let since = plan(
            "proxmox-backup-server",
            "tasks",
            &Ctx {
                fields: &HashMap::new(),
                today: 20_804,
            },
        )
        .unwrap();
        assert!(since.requests[0].path.ends_with("&since=1797379200"));
        let today = json!([
            { "entryType": "lunch", "title": "", "recipe": { "name": "Gratin dauphinois" } },
            { "entryType": "dinner", "title": "Restes", "recipe": null }]);
        let mealie = run("mealie", "today", &[today]);
        assert_eq!(value(&mealie, "Planned meals"), 2.0);
        assert_eq!(value(&mealie, "On the menu"), "Gratin dauphinois · Restes");
        assert_eq!(
            value(&run("mealie", "recipes", &[json!({ "totalRecipes": 87 })]), "Recipes"),
            87.0
        );
    }

    #[test]
    fn download_clients_over_rpc() {
        let stats = json!({ "result": "success", "arguments": { "activeTorrentCount": 3, "pausedTorrentCount": 1,
            "torrentCount": 12, "downloadSpeed": 2_500_000, "uploadSpeed": 400_000 } });
        assert_eq!(
            value(&run("transmission", "transfer", std::slice::from_ref(&stats)), "Down"),
            2_500_000.0
        );
        assert_eq!(value(&run("transmission", "torrents", &[stats]), "Total"), 12.0);
        let transmission = plan(
            "transmission",
            "torrents",
            &Ctx {
                fields: &HashMap::new(),
                today: 0,
            },
        )
        .unwrap();
        assert_eq!(
            transmission.requests[0].body,
            Some(json!({ "method": "session-stats" }))
        );
        let ui = json!({ "id": 1, "error": null, "result": { "connected": true,
            "stats": { "download_rate": 1024.0, "upload_rate": 2048.0 },
            "filters": { "state": [["All", 9], ["Downloading", 2], ["Seeding", 6], ["Error", 1]] },
            "torrents": { "abc": { "state": "Seeding" } } } });
        assert_eq!(
            value(&run("deluge", "transfer", std::slice::from_ref(&ui)), "Up"),
            2048.0
        );
        let deluge = run("deluge", "torrents", &[ui]);
        assert_eq!(value(&deluge, "Seeding"), 6.0);
        assert_eq!(value(&deluge, "Errors"), 1.0);
        let status = json!({ "version": "1.1", "result": { "DownloadRateLo": 3_000_000, "DownloadRateHi": 0,
            "DownloadRate": 3_000_000, "RemainingSizeLo": 0, "RemainingSizeHi": 1, "RemainingSizeMB": 4096,
            "DownloadPaused": true, "FreeDiskSpaceLo": 0, "FreeDiskSpaceHi": 2,
            "TotalDiskSpaceLo": 0, "TotalDiskSpaceHi": 100 } });
        let queue = run("nzbget", "queue", std::slice::from_ref(&status));
        assert_eq!(value(&queue, "Remaining"), 4_294_967_296.0);
        assert_eq!(value(&queue, "State"), json!({ "fr": "en pause", "en": "paused" }));
        let disk = run("nzbget", "disk", &[status]);
        assert_eq!(disk, vec![("Free space".to_owned(), json!(8_589_934_592.0))]);
        let old = json!({ "version": "1.1", "result": { "DownloadRate": 1000, "RemainingSizeLo": 5,
            "RemainingSizeHi": 0, "DownloadPaused": false } });
        assert_eq!(value(&run("nzbget", "queue", &[old]), "Speed"), 1000.0);
    }

    #[test]
    fn truenas_pools_alerts_and_apps() {
        let pools = json!([
            { "name": "tank", "status": "ONLINE", "healthy": true, "size": 8_000, "allocated": 6_000 },
            { "name": "fast", "status": "DEGRADED", "healthy": false, "size": 2_000, "allocated": 1_200 },
        ]);
        let stats = run("truenas", "pools", &[pools]);
        assert_eq!(value(&stats, "Pools"), 2.0);
        assert_eq!(value(&stats, "Unhealthy"), 1.0);
        assert_eq!(value(&stats, "Used"), 72.0);
        let alerts = json!([
            { "level": "WARNING", "dismissed": false, "formatted": "Mise à jour disponible" },
            { "level": "CRITICAL", "dismissed": false, "formatted": "Pool fast dégradé" },
            { "level": "CRITICAL", "dismissed": true, "formatted": "Ancienne alerte" },
        ]);
        let stats = run("truenas", "alerts", &[alerts]);
        assert_eq!(
            (value(&stats, "Alerts"), value(&stats, "Critical")),
            (2.0.into(), 1.0.into())
        );
        let apps = json!([
            { "name": "plex", "state": "RUNNING", "upgrade_available": true },
            { "name": "immich", "state": "RUNNING", "upgrade_available": false },
            { "name": "old", "state": "STOPPED", "upgrade_available": false },
        ]);
        let stats = run("truenas", "apps", &[apps]);
        assert_eq!(stats.len(), 3);
        assert_eq!(
            (value(&stats, "Running"), value(&stats, "Stopped")),
            (2.0.into(), 1.0.into())
        );
        assert_eq!(value(&stats, "Updates"), 1.0);
    }

    #[test]
    fn frigate_cameras_detectors_and_reviews() {
        let stats = json!({
            "cameras": {
                "entree": { "camera_fps": 5.1, "detection_enabled": true },
                "jardin": { "camera_fps": 0.0, "detection_enabled": true, "pid": null },
                "garage": { "camera_fps": 4.9, "detection_enabled": false },
            },
            "detectors": { "coral": { "inference_speed": 8.62, "pid": 120 } },
        });
        let cameras = run("frigate", "cameras", std::slice::from_ref(&stats));
        assert_eq!(value(&cameras, "Online"), "2/3");
        assert_eq!(value(&cameras, "Detection off"), 1.0);
        let all_on = json!({ "cameras": { "entree": { "camera_fps": 5.0, "detection_enabled": true } } });
        assert_eq!(run("frigate", "cameras", &[all_on]).len(), 1);
        assert_eq!(
            run("frigate", "detectors", &[stats]),
            vec![("coral".to_owned(), json!("9 ms"))]
        );
        let summary = json!({ "last24Hours": { "reviewed_alert": 3, "total_alert": 4, "reviewed_detection": null,
            "total_detection": null }, "2026-12-17": { "total_alert": 1 } });
        let reviews = run("frigate", "reviews", &[summary]);
        assert_eq!(
            (value(&reviews, "Alerts (24 h)"), value(&reviews, "Detections (24 h)")),
            (4.0.into(), 0.0.into())
        );
    }

    #[test]
    fn entity_ids_are_validated() {
        let fields = HashMap::from([(
            "entities".to_owned(),
            "sensor.ok, ../../api, light.Cuisine, switch.prise_1\nbad".to_owned(),
        )]);
        let ids = entity_ids(&Ctx {
            fields: &fields,
            today: 0,
        });
        assert_eq!(ids, ["sensor.ok", "switch.prise_1"]);
    }

    #[test]
    fn github_widgets() {
        let page = Value::from(vec![json!({}); GITHUB_PAGE]);
        assert_eq!(
            value(&run("github", "notifications", &[json!([{}, {}])]), "Unread"),
            2.0
        );
        assert_eq!(value(&run("github", "notifications", &[page]), "Unread"), "50+");
        let prs = run(
            "github",
            "pull_requests",
            &[json!({ "total_count": 2 }), json!({ "total_count": 5 })],
        );
        assert_eq!(
            (value(&prs, "To review"), value(&prs, "Open")),
            (json!(2.0), json!(5.0))
        );
        let runs = |status: &str, conclusion: Value| json!({ "workflow_runs": [{ "status": status, "conclusion": conclusion, "head_branch": "main" }] });
        let ci = run("github", "workflow", &[runs("completed", json!("failure"))]);
        assert_eq!(value(&ci, "CI main"), json!({ "fr": "échouée", "en": "failed" }));
        let ci = run("github", "workflow", &[runs("in_progress", Value::Null)]);
        assert_eq!(value(&ci, "CI main")["en"], "running");
        let repo = run(
            "github",
            "repository",
            &[json!({ "stargazers_count": 12, "open_issues_count": 3 })],
        );
        assert_eq!(value(&repo, "Stars"), 12.0);

        let plan_with = |repo: &str| {
            let fields = HashMap::from([("repository".to_owned(), repo.to_owned())]);
            plan(
                "github",
                "workflow",
                &Ctx {
                    fields: &fields,
                    today: 0,
                },
            )
            .unwrap()
            .requests
            .into_iter()
            .map(|r| r.path)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            plan_with(" octocat/Hello-World.git "),
            ["/repos/octocat/Hello-World/actions/runs?per_page=1"]
        );
        for bad in ["", "octocat", "../x", "a/b/c", "a/b?x=1", "a/.."] {
            assert!(plan_with(bad).is_empty(), "{bad}");
        }
        let missing = plan(
            "github",
            "repository",
            &Ctx {
                fields: &HashMap::new(),
                today: 0,
            },
        )
        .unwrap();
        assert_eq!((missing.parse)(&[]).unwrap()[0].tone, Some(Tone::Warn));
    }

    #[test]
    fn unit3d_account_is_read_from_texts() {
        let user = [json!({
            "uploaded": "1.5 TiB", "downloaded": "512 GiB", "ratio": "3", "buffer": "-2 GiB",
            "seeding": 42, "leeching": 1, "seedbonus": "1234.00", "hit_and_runs": 2,
        })];
        let ratio = run("unit3d", "ratio", &user);
        assert_eq!(value(&ratio, "Ratio")["fr"], "3,00");
        assert_eq!(value(&ratio, "Buffer"), -2_147_483_648.0);
        let transfer = run("unit3d", "transfer", &user);
        assert_eq!(value(&transfer, "Uploaded"), 1_649_267_441_664.0);
        assert_eq!(value(&run("unit3d", "torrents", &user), "Seeding"), 42.0);
        assert_eq!(value(&run("unit3d", "account", &user), "Bonus points"), 1234.0);
        let unlimited = run("unit3d", "ratio", &[json!({ "ratio": "∞", "buffer": "∞" })]);
        assert_eq!((unlimited.len(), &unlimited[0].1["en"]), (1, &json!("∞")));
    }

    #[test]
    fn download_and_cleanup_tools() {
        let stats = json!({ "filtered_count": 9, "push_approved_count": 5, "push_rejected_count": 4 });
        assert_eq!(value(&run("autobrr", "releases", &[stats]), "Pushed"), 5.0);
        let networks = json!([
            { "enabled": true, "connected": true },
            { "enabled": true, "connected": false },
            { "enabled": false, "connected": false },
        ]);
        assert_eq!(value(&run("autobrr", "irc", &[networks]), "IRC networks"), "1/2");

        let torrents = json!({ "stats": {
            "downloading": 2, "seeding": 30, "error": 1, "totalDownloadSpeed": 1000, "totalUploadSpeed": 500,
        } });
        let transfer = run("qui", "transfer", std::slice::from_ref(&torrents));
        assert_eq!(value(&transfer, "Up"), 500.0);
        assert_eq!(value(&run("qui", "torrents", &[torrents]), "Seeding"), 30.0);
        let instances = json!([{ "isActive": true, "connected": true }, { "isActive": false, "connected": false }]);
        assert_eq!(value(&run("qui", "instances", &[instances]), "Instances"), "1/1");

        let statistics = json!({
            "table1Count": "10", "table1ViewableCount": 4, "table4Count": 1, "table2Count": 7, "table5Count": 3,
            "table3Count": 0, "table6Count": 0, "sizeDiff": 12.5,
        });
        let queue = run("tdarr", "queue", std::slice::from_ref(&statistics));
        assert_eq!(value(&queue, "Queued"), 5.0);
        assert_eq!(value(&queue, "Errors"), 0.0);
        let savings = run("tdarr", "savings", &[statistics]);
        assert_eq!(value(&savings, "Space saved"), 12_500_000_000.0);

        let metrics = json!({
            "collectionSummary": { "activeSizeBytes": 2048 },
            "cleanupTotals": { "itemsHandled": 3 },
        });
        let reclaimable = run("maintainerr", "reclaimable", std::slice::from_ref(&metrics));
        assert_eq!(value(&reclaimable, "Reclaimable"), 2048.0);
        assert_eq!(run("maintainerr", "cleaned", &[metrics]).len(), 1);
    }

    #[test]
    fn libraries_and_notes() {
        let body = json!({ "Audio": 0, "Movie": 12, "Series": 30, "Other": 1 });
        let views = run("jellystat", "views", &[body]);
        assert_eq!((views.len(), value(&views, "Shows (30 d)")), (2, json!(30.0)));
        let body = json!({ "mode": "user", "count": { "photos": 900, "videos": 40, "albums": 7 } });
        assert_eq!(value(&run("photoprism", "library", &[body]), "Photos"), 900.0);
        let body = json!({ "books": 210, "authors": 90, "categories": 12, "series": 31 });
        assert_eq!(value(&run("calibre-web", "library", &[body]), "Series"), 31.0);
        let body = json!({ "error": null, "result": {
            "volumes": 4, "monitored": 3, "issues": 80, "downloaded_issues": 62, "total_file_size": 2048,
        } });
        assert_eq!(value(&run("kapowarr", "library", &[body]), "Issues"), 62.0);
        let body = json!({ "users": 5, "invites": 9, "pending": 2, "expired": 1 });
        assert_eq!(
            value(&run("wizarr", "invitations", &[body]), "Pending invitations"),
            2.0
        );
        let page = |count: u32| json!({ "count": count, "next": null, "results": [] });
        assert_eq!(
            value(&run("linkding", "bookmarks", &[page(120), page(8)]), "Unread"),
            8.0
        );
        assert_eq!(value(&run("tandoor", "recipes", &[page(64)]), "Recipes"), 64.0);
        let total = |total: u32| json!({ "data": [], "total": total });
        assert_eq!(
            value(&run("bookstack", "content", &[total(6), total(140)]), "Pages"),
            140.0
        );
        let body = json!({ "database": { "activeNotes": 512 }, "statistics": { "databaseSizeBytes": 4096 } });
        assert_eq!(value(&run("trilium", "notes", &[body]), "Database"), 4096.0);
    }

    #[test]
    fn household_apps() {
        let body = json!({ "count": 1, "results": [{ "title": "", "recipe": { "name": "Tarte aux pommes" } }] });
        let today = run("tandoor", "today", &[body]);
        assert_eq!(value(&today, "On the menu"), "Tarte aux pommes");
        let body = json!({ "due_products": [{}, {}], "overdue_products": [{}], "expired_products": [{}],
            "missing_products": [] });
        let stock = run("grocy", "stock", &[body]);
        assert_eq!(value(&stock, "Due soon"), 2.0);
        assert_eq!(value(&stock, "Past date"), 2.0);
        let body = json!({ "totalItems": 48, "totalLocations": 6, "totalWithWarranty": 11, "totalItemPrice": 950.5 });
        assert_eq!(value(&run("homebox", "inventory", &[body]), "Under warranty"), 11.0);
        let children = json!([{ "status": "ok" }, { "status": "down" }]);
        let homebridge = run("homebridge", "status", &[json!({ "status": "ok" }), children]);
        assert_eq!(value(&homebridge, "Homebridge")["en"], "running");
        assert_eq!(value(&homebridge, "Child bridges"), "1/2");

        let site = json!({ "pvPower": 3240.0, "grid": { "power": -0.4 }, "homePower": 410,
            "loadpoints": [{ "chargePower": 1500 }, { "chargePower": 900 }] });
        let evcc = run("evcc", "power", std::slice::from_ref(&site));
        assert_eq!(value(&evcc, "Solar"), json!({ "fr": "3,2 kW", "en": "3.2 kW" }));
        assert_eq!(value(&evcc, "Grid")["en"], "0 W");
        assert_eq!(value(&evcc, "Charging")["en"], "2.4 kW");
        let older = json!({ "result": { "gridPower": 300, "homePower": 300, "loadpoints": [] } });
        assert_eq!(value(&run("evcc", "power", &[older]), "Grid")["en"], "300 W");
    }

    #[test]
    fn printers() {
        let body = json!({ "result": { "klippy_connected": false, "klippy_state": "disconnected" } });
        assert_eq!(value(&run("mainsail", "printer", &[body]), "Printer")["fr"], "éteinte");
        let job = |state: &str| {
            json!({ "result": { "status": {
                "print_stats": { "state": state }, "display_status": { "progress": 0.42 },
            } } })
        };
        let printing = run("fluidd", "job", &[job("printing")]);
        assert_eq!(value(&printing, "Progress"), 42.0);
        assert_eq!(run("fluidd", "job", &[job("standby")]).len(), 1);
        let body = json!({ "state": "Printing", "progress": { "completion": 23.5, "printTimeLeft": 912 } });
        let octoprint = run("octoprint", "job", &[body]);
        assert_eq!(value(&octoprint, "Progress"), 23.5);
        assert_eq!(value(&octoprint, "Left"), "15 min");
        let body = json!({ "state": "Offline after error", "progress": { "completion": null } });
        assert_eq!(value(&run("octoprint", "job", &[body]), "Printer")["en"], "off");
    }

    #[test]
    fn monitoring_and_network() {
        let body = json!({ "alarms": { "normal": 90, "warning": 2, "critical": 1 } });
        assert_eq!(value(&run("netdata", "alarms", &[body]), "Critical"), 1.0);
        let body = json!({ "data": { "activeTargets": [{ "health": "up" }, { "health": "down" }] } });
        assert_eq!(value(&run("prometheus", "targets", &[body]), "Targets up"), "1/2");
        let body = json!({ "data": { "alerts": [{ "state": "firing" }, { "state": "pending" }] } });
        assert_eq!(value(&run("prometheus", "alerts", &[body]), "Alerts"), 1.0);

        let body = json!([
            { "ups.status": "OL CHRG", "battery.charge": 100 },
            { "ups.status": "OB DISCHRG", "battery.charge": 71, "battery.runtime": 1260, "ups.load": 18 }
        ]);
        let ups = run("peanut", "ups", &[body]);
        assert_eq!(value(&ups, "UPS")["en"], "on battery");
        assert_eq!(value(&ups, "Runtime"), "21 min");
        assert_eq!(run("peanut", "ups", &[json!([])]).len(), 1);

        let body = json!({ "metrics": { "monitored_images": 20, "updates_available": 3, "unknown": 1 } });
        let cup = run("cup", "updates", &[body]);
        assert_eq!((value(&cup, "Updates"), cup.len()), (json!(3.0), 3));
        let body = json!({ "sources": [
            { "lastSnapshot": { "stats": { "errorCount": 2 } } },
            { "lastSnapshot": { "stats": { "errorCount": 0 } } },
            { "status": "IDLE" }
        ] });
        let kopia = run("kopia", "sources", &[body]);
        assert_eq!(value(&kopia, "With errors"), 1.0);
        assert_eq!(value(&kopia, "Never backed up"), 1.0);

        let stats = json!({ "totalQueries": 200, "totalBlocked": 30, "totalClients": 6 });
        let body = json!({ "status": "ok", "response": { "stats": stats } });
        assert_eq!(value(&run("technitium-dns", "stats", &[body]), "Blocked"), 15.0);
        let body =
            json!([{ "connected": true, "login_expired": false }, { "connected": false, "login_expired": true }]);
        let netbird = run("netbird", "peers", &[body]);
        assert_eq!(value(&netbird, "Connected"), "1/2");
        assert_eq!(value(&netbird, "Expired logins"), 1.0);
        let body = json!({ "jobs": [{ "color": "red_anime" }, { "color": "blue" }, { "name": "dossier" }] });
        let jenkins = run("jenkins", "jobs", &[body]);
        assert_eq!(
            (value(&jenkins, "Jobs"), value(&jenkins, "Failing")),
            (json!(2.0), json!(1.0))
        );
        assert_eq!(value(&jenkins, "Running"), 1.0);
    }

    #[test]
    fn c411_profile() {
        let profile = |down: i64, allowed: bool| {
            json!({
                "transfer": { "uploaded": { "total": 150 }, "downloaded": { "total": down } },
                "download": { "allowed": allowed },
                "freeleech": { "active": true },
                "level": { "level": 12 },
                "zen": { "balance": 3400 },
            })
        };
        let ratio = run("c411", "ratio", &[profile(100, true)]);
        assert_eq!(ratio.len(), 1);
        assert_eq!(value(&ratio, "Ratio"), json!({ "fr": "1,50", "en": "1.50" }));
        assert_eq!(value(&run("c411", "ratio", &[profile(0, true)]), "Ratio")["fr"], "∞");
        let blocked = run("c411", "ratio", &[profile(400, false)]);
        assert_eq!(value(&blocked, "Download")["en"], "blocked");
        let transfer = run("c411", "transfer", &[profile(100, true)]);
        assert_eq!(value(&transfer, "Downloaded"), 100.0);
        let freeleech = run("c411", "freeleech", &[profile(100, true)]);
        assert_eq!(value(&freeleech, "Freeleech")["fr"], "actif");
        let account = run("c411", "account", &[profile(100, true)]);
        assert_eq!(
            (value(&account, "Level"), value(&account, "Zen")),
            (json!(12.0), json!(3400.0))
        );
    }

    #[test]
    fn repositories_are_read_from_a_name_or_an_address() {
        let repo = |raw: &str| {
            let fields = HashMap::from([("repository".to_owned(), raw.to_owned())]);
            repository(&Ctx {
                fields: &fields,
                today: 0,
            })
        };
        for raw in [
            "octo/hello",
            "https://github.com/octo/hello.git",
            "github.com/octo/hello/",
            "https://git.exemple.fr/forge/octo/hello",
        ] {
            assert_eq!(repo(raw).as_deref(), Some("octo/hello"), "{raw}");
        }
        assert_eq!(repo("octo"), None);
        assert_eq!(repo("octo/../admin"), None);
        assert_eq!(repo("https://git.exemple.fr/octo/.."), None);
    }

    #[test]
    fn forge_runs_and_ups() {
        let body = json!({ "workflow_runs": [{ "status": "failure", "prettyref": "dev" }] });
        let forgejo = run("forgejo", "workflow", &[body]);
        assert_eq!(value(&forgejo, "CI dev"), json!({ "fr": "échouée", "en": "failed" }));
        let body =
            json!({ "workflow_runs": [{ "status": "completed", "conclusion": "success", "head_branch": "main" }] });
        let gitea = run("gitea", "workflow", &[body]);
        assert_eq!(value(&gitea, "CI main"), json!({ "fr": "réussie", "en": "passed" }));

        let body = json!({ "data": { "upsDevices": [{
            "status": "On Battery", "battery": { "chargeLevel": 80, "estimatedRuntime": 1500 },
            "power": { "loadPercentage": 25 }
        }] } });
        let ups = run("unraid", "ups", &[body]);
        assert_eq!(value(&ups, "UPS"), json!({ "fr": "sur batterie", "en": "on battery" }));
        assert_eq!(value(&ups, "Runtime"), "25 min");
        let none = json!({ "data": { "upsDevices": [] } });
        assert_eq!(run("unraid", "ups", &[none]).len(), 1);
    }

    #[test]
    fn slskd_counts_active_transfers() {
        let app = json!({
            "server": { "isConnected": true, "isLoggedIn": true }, "version": { "isUpdateAvailable": true },
            "shares": { "files": 1200 }
        });
        let status = run("slskd", "status", &[app]);
        assert_eq!(value(&status, "Shared files"), 1200.0);
        assert_eq!(value(&status, "Update")["en"], "available");
        let down = json!([{ "username": "a", "directories": [{ "files": [
            { "state": "InProgress", "averageSpeed": 1000.0 },
            { "state": "Queued, Remotely", "averageSpeed": 0 },
            { "state": "Completed, Succeeded", "averageSpeed": 5000.0 }
        ] }] }]);
        let transfers = run("slskd", "transfers", &[down, json!([])]);
        assert_eq!(value(&transfers, "Downloads"), 1.0);
        assert_eq!(value(&transfers, "Uploads"), 0.0);
        assert_eq!(value(&transfers, "Queued"), 1.0);
        assert_eq!(value(&transfers, "Download"), 1000.0);
    }

    #[test]
    fn container_managers() {
        let body = json!([
            { "containers": { "running": 3, "total": 4, "pendingUpdates": 1 } },
            { "containers": { "running": 2, "total": 2 } }
        ]);
        let dockhand = run("dockhand", "containers", &[body]);
        assert_eq!(value(&dockhand, "Running"), "5/6");
        assert_eq!(value(&dockhand, "Updates"), 1.0);
        let counts = json!({ "success": true, "data": { "runningContainers": 7, "totalContainers": 9 } });
        let updates = json!({ "success": true, "data": { "imagesWithUpdates": 2 } });
        let arcane = run("arcane", "containers", &[counts, updates]);
        assert_eq!(value(&arcane, "Running"), "7/9");
        assert_eq!(value(&arcane, "Updates"), 2.0);
        let body = json!({ "total": 5, "healthy": 3, "unhealthy": 1, "disabled": 1 });
        assert_eq!(value(&run("komodo", "servers", &[body]), "Servers"), "3/4");
        let summary = [json!({ "total": 5, "running": 4, "unhealthy": 1 })];
        assert_eq!(value(&run("komodo", "stacks", &summary), "Stacks"), "4/5");
        assert_eq!(value(&run("komodo", "containers", &summary), "Unhealthy"), 1.0);
    }

    #[test]
    fn reading_apps() {
        let feeds = json!({ "subscriptions": [{}, {}] });
        let freshrss = run("freshrss", "unread", &[json!({ "max": "42" }), feeds]);
        assert_eq!(value(&freshrss, "Unread"), 42.0);
        assert_eq!(value(&freshrss, "Feeds"), 2.0);
        let body = json!({ "reads": { "1": 9 }, "unreads": { "1": 3, "2": 4 } });
        assert_eq!(value(&run("miniflux", "unread", &[body]), "Unread"), 7.0);
        let body = json!({ "numBookmarks": 10, "numFavorites": 2 });
        assert_eq!(value(&run("karakeep", "bookmarks", &[body]), "Bookmarks"), 10.0);
        let page = |total: u32| json!({ "totalElements": total });
        let komga = run("komga", "library", &[json!([{}, {}]), page(30), page(400)]);
        assert_eq!(value(&komga, "Books"), 400.0);
        let body = json!({ "seriesCount": 12, "totalFiles": 340 });
        assert_eq!(value(&run("kavita", "library", &[body]), "Files"), 340.0);
        let body = json!({ "PLATFORMS": 4, "ROMS": 90, "TOTAL_FILESIZE_BYTES": 1024 });
        assert_eq!(value(&run("romm", "library", &[body]), "Games"), 90.0);
    }

    #[test]
    fn alerts_and_backups() {
        let body = json!({ "checks": [{ "status": "up" }, { "status": "down" }, { "status": "grace" }] });
        let checks = run("healthchecks", "checks", &[body]);
        assert_eq!(value(&checks, "Down"), 1.0);
        assert_eq!(value(&checks, "Late"), 1.0);
        let body = json!([
            { "results": [{ "success": false }, { "success": true }] },
            { "results": [{ "success": true }, { "success": false }] }
        ]);
        assert_eq!(value(&run("gatus", "endpoints", &[body]), "Up"), "1/2");
        let body = json!({ "planSummaries": [{
            "backupsFailed30days": "2", "bytesAddedLast30days": "2048",
            "recentBackups": { "status": ["STATUS_ERROR", "STATUS_SUCCESS"] }
        }] });
        let backrest = run("backrest", "plans", &[body]);
        assert_eq!(value(&backrest, "Failing plans"), 1.0);
        assert_eq!(value(&backrest, "Added (30 d)"), 2048.0);
        assert_eq!(run("backrest", "plans", &[json!({})]).len(), 1);
        let ip = json!({ "public_ip": "203.0.113.7", "country": "Suisse" });
        let gluetun = run("gluetun", "vpn", &[json!({ "status": "running" }), ip]);
        assert_eq!(value(&gluetun, "Country"), "Suisse");
        let body = json!({ "a": { "last_changed": 1, "viewed": false }, "b": { "last_changed": 0 } });
        assert_eq!(value(&run("changedetection", "changes", &[body]), "Changes"), 1.0);
        let body = json!({ "data": [{ "status": "success" }, { "status": "error" }] });
        assert_eq!(value(&run("n8n", "executions", &[body]), "Failures (last 50)"), 1.0);
        let body = json!({ "models": [{ "size": 100 }, { "size": 50 }] });
        assert_eq!(value(&run("ollama", "models", &[body]), "Size"), 150.0);
    }
}
