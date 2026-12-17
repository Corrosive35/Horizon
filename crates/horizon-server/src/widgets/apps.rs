use serde_json::{Value, json};

use super::{Ctx, Parser, Plan, Request, Stat, Tone, Unit, len, num, percent, text, ymd};

const ENTITIES_MAX: usize = 6;
const CERT_WARNING_DAYS: i64 = 14;

const UNRAID_ARRAY: &str = "query { array { state capacity { kilobytes { used total } } } }";
const UNRAID_DISKS: &str = "query { array { disks { status temp } parities { status temp } } }";
const UNRAID_CONTAINERS: &str = "query { docker { containers { state } } }";
const UNRAID_SYSTEM: &str = "query { metrics { cpu { percentTotal } memory { percentTotal } } }";

fn get(path: impl Into<String>) -> Request {
    Request {
        path: path.into(),
        graphql: None,
        body: None,
    }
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
            path: String::new(),
            graphql: Some(query),
            body: None,
        }],
        parse,
    })
}

pub fn plan(app: &str, widget: &str, ctx: &Ctx) -> Option<Plan> {
    match (app, widget) {
        ("sonarr" | "radarr", "queue") => one("/queue?pageSize=1", arr_queue),
        ("sonarr" | "radarr", "calendar") => one(
            format!("/calendar?start={}&end={}", ymd(ctx.today), ymd(ctx.today + 7)),
            arr_calendar,
        ),
        ("sonarr" | "radarr", "missing") => one("/wanted/missing?pageSize=1&monitored=true", arr_missing),
        ("sonarr" | "radarr" | "prowlarr", "health") => one("/health", arr_health),
        ("prowlarr", "indexers") => Some(Plan {
            requests: vec![get("/indexer"), get("/indexerstatus")],
            parse: prowlarr_indexers,
        }),
        ("jellyfin", "now_playing") => one("/Sessions?activeWithinSeconds=60", jellyfin_now_playing),
        ("jellyfin", "library") => one("/Items/Counts", jellyfin_library),
        ("plex", "now_playing") => one("/status/sessions", plex_now_playing),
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
        ("mailcow", "containers") => one("/get/status/containers", mailcow_containers),
        ("mailcow", "queue") => one("/get/mailq/all", mailcow_queue),
        ("mailcow", "quarantine") => one("/get/quarantine/all", mailcow_quarantine),
        ("mailcow", "mailboxes") => one("/get/mailbox/all", mailcow_mailboxes),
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
        ("unraid", "containers") => graphql(UNRAID_CONTAINERS, unraid_containers),
        ("unraid", "system") => graphql(UNRAID_SYSTEM, unraid_system),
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

fn state(fr: &'static str, en: &'static str, value_fr: &str, value_en: &str) -> Stat {
    Stat {
        value: json!({ "fr": value_fr, "en": value_en }),
        ..Stat::text(fr, en, "")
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

fn mailcow_containers(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_object()?;
    let running = all.values().filter(|c| c["state"] == "running").count();
    Some(vec![ratio("Services actifs", "Services up", running, all.len())])
}

fn mailcow_queue(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("En file", "Queued", len(&r[0], "")?)])
}

fn mailcow_quarantine(r: &[Value]) -> Option<Vec<Stat>> {
    Some(vec![Stat::count("En quarantaine", "Quarantined", len(&r[0], "")?)])
}

fn mailcow_mailboxes(r: &[Value]) -> Option<Vec<Stat>> {
    let all = r[0].as_array()?;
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
    Some(vec![
        Stat::count("En marche", "Running", running as f64),
        Stat::count("Arrêtés", "Stopped", (all.len() - running) as f64),
    ])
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
#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn run(app: &str, widget: &str, responses: &[Value]) -> Vec<(String, Value)> {
        let fields = HashMap::from([("entities".to_owned(), "sensor.salon, light.cuisine".to_owned())]);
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
        assert_eq!(value(&run("unraid", "containers", &[containers]), "Stopped"), 1.0);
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
        let boxes = json!([{ "percent_in_use": "12" }, { "percent_in_use": 95 }]);
        assert_eq!(value(&run("mailcow", "mailboxes", &[boxes]), "Fullest quota"), 95.0);
        let states = [
            json!({ "entity_id": "sensor.salon", "state": "21.5", "attributes": { "friendly_name": "Salon", "unit_of_measurement": "°C" } }),
            json!({ "entity_id": "light.cuisine", "state": "on", "attributes": {} }),
        ];
        let ha = run("home-assistant", "entities", &states);
        assert_eq!(value(&ha, "Salon"), "21.5 °C");
        assert_eq!(value(&ha, "light.cuisine"), "on");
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
}
