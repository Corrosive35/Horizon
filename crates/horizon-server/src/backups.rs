use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::Connection;
use serde::Serialize;

use crate::api::{AdminUser, ApiError};
use crate::app::AppState;
use crate::db::{Db, DbError, now_ms, utc_date};

/// Sous-dossier du dossier de données.
pub const DIR: &str = "backups";
pub const DAILY_KEPT: usize = 7;
const SCHEMA_KEPT: usize = 3;
const CHECK_EVERY: Duration = Duration::from_secs(3600);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/backups", get(list))
        .route("/backups/snapshot", get(snapshot))
        .route("/backups/{name}", get(download))
}

pub fn daily_name(date: &str) -> String {
    format!("horizon-{date}.sqlite")
}

pub fn schema_name(version: usize) -> String {
    format!("horizon-schema-{version}.sqlite")
}

enum Kind {
    Daily,
    Schema(usize),
}

fn kind(name: &str) -> Option<Kind> {
    let stem = name.strip_prefix("horizon-")?.strip_suffix(".sqlite")?;
    if let Some(version) = stem.strip_prefix("schema-") {
        return version.parse().ok().map(Kind::Schema);
    }
    let b = stem.as_bytes();
    let date = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    date.then_some(Kind::Daily)
}

/// Copie cohérente même pendant des écritures ; le fichier n'apparaît sous son nom qu'une fois complet.
pub fn copy_to(conn: &Connection, target: &Path) -> Result<(), DbError> {
    let partial = target.with_extension("partial");
    let _ = std::fs::remove_file(&partial);
    conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
    std::fs::rename(&partial, target)?;
    Ok(())
}

/// Une copie par jour (UTC), vérifiée toutes les heures pour qu'un serveur rarement redémarré en ait aussi.
pub async fn run_daily(db: Db, dir: PathBuf) {
    loop {
        let target = dir.clone();
        if let Err(e) = db.call(move |conn| daily_copy(conn, &target)).await {
            tracing::warn!("Copie automatique de la base impossible : {e}");
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

fn daily_copy(conn: &Connection, dir: &Path) -> Result<(), DbError> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join(daily_name(&utc_date(now_ms())));
    if !target.exists() {
        copy_to(conn, &target)?;
        tracing::info!("Copie de la base : {}", target.display());
    }
    prune(dir)?;
    Ok(())
}

pub fn prune(dir: &Path) -> std::io::Result<()> {
    let (mut daily, mut schema) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir)? {
        let Ok(name) = entry?.file_name().into_string() else {
            continue;
        };
        match kind(&name) {
            Some(Kind::Daily) => daily.push(name),
            Some(Kind::Schema(version)) => schema.push((version, name)),
            None => {}
        }
    }
    daily.sort_unstable_by(|a, b| b.cmp(a));
    schema.sort_unstable_by(|a, b| b.cmp(a));
    let old = daily
        .into_iter()
        .skip(DAILY_KEPT)
        .chain(schema.into_iter().skip(SCHEMA_KEPT).map(|(_, name)| name));
    for name in old {
        std::fs::remove_file(dir.join(name))?;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct BackupFile {
    name: String,
    size: u64,
    modified_ms: i64,
    /// Copie faite avant une mise à jour du schéma de la base.
    before_upgrade: bool,
}

#[derive(Debug, Serialize)]
struct BackupsView {
    backups: Vec<BackupFile>,
    daily_kept: usize,
}

async fn list(_: AdminUser, State(state): State<AppState>) -> Result<Json<BackupsView>, ApiError> {
    let dir = state.config.data_dir.join(DIR);
    let mut backups = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<BackupFile>> {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Some(kind) = kind(&name) else { continue };
            let meta = entry.metadata()?;
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            found.push(BackupFile {
                name,
                size: meta.len(),
                modified_ms,
                before_upgrade: matches!(kind, Kind::Schema(_)),
            });
        }
        Ok(found)
    })
    .await
    .map_err(ApiError::internal)?
    .map_err(ApiError::internal)?;
    backups.sort_unstable_by_key(|b| std::cmp::Reverse(b.modified_ms));
    Ok(Json(BackupsView {
        backups,
        daily_kept: DAILY_KEPT,
    }))
}

async fn download(
    _: AdminUser,
    State(state): State<AppState>,
    UrlPath(name): UrlPath<String>,
) -> Result<Response, ApiError> {
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "not_found", "Copie introuvable.");
    if kind(&name).is_none() {
        return Err(missing());
    }
    let path = state.config.data_dir.join(DIR).join(&name);
    let data = tokio::task::spawn_blocking(move || std::fs::read(path))
        .await
        .map_err(ApiError::internal)?
        .map_err(|_| missing())?;
    Ok(attachment(&name, data))
}

async fn snapshot(_: AdminUser, State(state): State<AppState>) -> Result<Response, ApiError> {
    let dir = state.config.data_dir.join(DIR);
    let suffix = crate::secrets::random::<8>().map_err(ApiError::internal)?;
    let temporary = dir.join(format!(".instantane-{}.sqlite", hex::encode(suffix)));
    let data = state
        .db
        .call(move |conn| {
            std::fs::create_dir_all(&dir)?;
            copy_to(conn, &temporary)?;
            let data = std::fs::read(&temporary);
            std::fs::remove_file(&temporary)?;
            Ok(data?)
        })
        .await?;
    let now = now_ms();
    let minutes = now.div_euclid(60_000).rem_euclid(1440);
    let name = format!(
        "horizon-{}-{:02}{:02}.sqlite",
        utc_date(now),
        minutes / 60,
        minutes % 60
    );
    Ok(attachment(&name, data))
}

fn attachment(name: &str, data: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/vnd.sqlite3".to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        data,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_horizon_copies_are_recognised() {
        assert!(matches!(kind("horizon-2026-12-17.sqlite"), Some(Kind::Daily)));
        assert!(matches!(kind("horizon-schema-8.sqlite"), Some(Kind::Schema(8))));
        for name in [
            "horizon.sqlite",
            "horizon-2026-12-1.sqlite",
            "horizon-2026_12_17.sqlite",
            "horizon-schema-x.sqlite",
            "../horizon-2026-12-17.sqlite",
            "horizon-2026-12-17.sqlite.partial",
        ] {
            assert!(kind(name).is_none(), "{name}");
        }
    }

    #[test]
    fn pruning_keeps_the_latest_copies() {
        let dir = std::env::temp_dir().join(format!("horizon-backups-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for day in 1..=10 {
            std::fs::write(dir.join(daily_name(&format!("2026-12-{day:02}"))), b"x").unwrap();
        }
        for version in 1..=5 {
            std::fs::write(dir.join(schema_name(version)), b"x").unwrap();
        }
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        prune(&dir).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "horizon-2026-12-04.sqlite",
                "horizon-2026-12-05.sqlite",
                "horizon-2026-12-06.sqlite",
                "horizon-2026-12-07.sqlite",
                "horizon-2026-12-08.sqlite",
                "horizon-2026-12-09.sqlite",
                "horizon-2026-12-10.sqlite",
                "horizon-schema-3.sqlite",
                "horizon-schema-4.sqlite",
                "horizon-schema-5.sqlite",
                "notes.txt",
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
