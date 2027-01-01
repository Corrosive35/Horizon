use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::backups;

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_dashboard.sql"),
    include_str!("../migrations/0003_users.sql"),
    include_str!("../migrations/0004_live.sql"),
    include_str!("../migrations/0005_actions.sql"),
    include_str!("../migrations/0006_tile_size.sql"),
    include_str!("../migrations/0007_tile_position.sql"),
    include_str!("../migrations/0008_strong_auth.sql"),
    include_str!("../migrations/0009_board_columns.sql"),
    include_str!("../migrations/0010_tile_icon_slot.sql"),
    include_str!("../migrations/0011_user_spaces.sql"),
    include_str!("../migrations/0012_admin_group.sql"),
    include_str!("../migrations/0013_user_weather.sql"),
    include_str!("../migrations/0014_rss_tile.sql"),
    include_str!("../migrations/0015_oidc.sql"),
    include_str!("../migrations/0016_repair_weather.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("erreur SQLite : {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("la base a été créée par une version plus récente d'Horizon (schéma {found}, maximum connu {supported})")]
    TooNew { found: usize, supported: usize },
    #[error("tâche SQLite interrompue : {0}")]
    Task(String),
    #[error("fichier : {0}")]
    Io(#[from] std::io::Error),
}

/// Une seule connexion partagée : un tableau de bord écrit peu, et SQLite sérialise de toute façon les écritures.
#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

impl Db {
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        let current = schema_version(&conn)?;
        if current > 0
            && current < MIGRATIONS.len()
            && let Some(data_dir) = path.parent()
        {
            let dir = data_dir.join(backups::DIR);
            std::fs::create_dir_all(&dir)?;
            let target = dir.join(backups::schema_name(current));
            if !target.exists() {
                backups::copy_to(&conn, &target)?;
                tracing::info!("Copie de la base avant sa mise à jour : {}", target.display());
            }
        }
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, DbError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn)?;
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    pub async fn call<T, F>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(&mut Connection) -> Result<T, DbError> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || {
            // Une panique pendant une transaction l'a déjà annulée (drop de `Transaction`) : la connexion reste saine.
            let mut guard = conn.lock().unwrap_or_else(PoisonError::into_inner);
            f(&mut guard)
        })
        .await
        .map_err(|e| DbError::Task(e.to_string()))?
    }
}

fn schema_version(conn: &Connection) -> Result<usize, DbError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(usize::try_from(current).unwrap_or(usize::MAX))
}

fn migrate(conn: &mut Connection) -> Result<(), DbError> {
    let current = schema_version(conn)?;
    if current > MIGRATIONS.len() {
        return Err(DbError::TooNew {
            found: current,
            supported: MIGRATIONS.len(),
        });
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(
            None,
            "user_version",
            i64::try_from(index + 1).expect("nombre de migrations"),
        )?;
        tx.commit()?;
        tracing::info!("Base de données : schéma {} appliqué.", index + 1);
    }
    Ok(())
}

/// Date UTC « AAAA-MM-JJ » (algorithme civil_from_days de Howard Hinnant).
pub fn utc_date(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Prefs;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let dir = std::env::temp_dir().join(format!("horizon-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.sqlite");
        let _ = std::fs::remove_file(&path);

        drop(Db::open(&path).unwrap());
        let db = Db::open(&path).unwrap();
        let version: i64 =
            db.0.lock()
                .unwrap()
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
        assert_eq!(usize::try_from(version).unwrap(), MIGRATIONS.len());

        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(951_782_400_000), "2000-02-29");
        assert_eq!(utc_date(1_797_534_166_312), "2026-12-17");
        assert_eq!(utc_date(-1), "1969-12-31");
    }

    #[test]
    fn an_upgrade_starts_with_a_copy_of_the_base() {
        let dir = std::env::temp_dir().join(format!("horizon-db-upgrade-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("horizon.sqlite");
        let old = MIGRATIONS.len() - 1;
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..old] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", i64::try_from(old).unwrap())
            .unwrap();
        conn.execute("INSERT INTO boards (name, position) VALUES ('Avant', 1)", [])
            .unwrap();
        drop(conn);

        drop(Db::open(&path).unwrap());
        let copy = Connection::open(dir.join(backups::DIR).join(backups::schema_name(old))).unwrap();
        assert_eq!(schema_version(&copy).unwrap(), old);
        let boards: i64 = copy
            .query_row("SELECT COUNT(*) FROM boards WHERE name = 'Avant'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(boards, 1);
        drop(copy);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_shared_weather_place_reaches_every_account_with_its_preferences() {
        let mut conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..12] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 12).unwrap();
        conn.execute_batch(
            r#"INSERT INTO users (id, username, display_name, password_hash, is_admin, prefs, created_ms) VALUES
                 (1, 'a', 'A', 'x', 1, '{"theme":"dark","language":"en","home_board":1}', 1), (2, 'b', 'B', 'x', 0, '{}', 1);
               INSERT OR REPLACE INTO settings (key, value) VALUES
                 ('appearance', '{"weather":{"name":"Oslo","latitude":59.91,"longitude":10.75}}');"#,
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let prefs = |id: i64| -> Prefs {
            let json: String = conn
                .query_row("SELECT prefs FROM users WHERE id = ?1", [id], |r| r.get(0))
                .unwrap();
            Prefs::parse(&json)
        };
        let first = prefs(1);
        assert_eq!((first.theme.as_str(), first.language.as_str()), ("dark", "en"));
        assert_eq!(first.home_board, Some(1));
        assert_eq!(first.weather.unwrap().name, "Oslo");
        assert_eq!(prefs(2).weather.unwrap().name, "Oslo");
    }

    #[test]
    fn rss_tiles_get_an_address_and_retired_tiles_go() {
        let mut conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..13] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 13).unwrap();
        conn.execute_batch(
            r#"INSERT INTO sections (id, board_id, name, position) VALUES (1, 1, '', 0);
               INSERT INTO tiles (id, section_id, position, name, url, app_id) VALUES
                 (1, 1, 0, 'Flux', '', 'rss'), (2, 1, 1, 'Note', '', 'note'), (3, 1, 2, 'Lien', 'http://a/', NULL);
               INSERT INTO integrations (tile_id, fields, secret, updated_ms) VALUES
                 (1, '{"feeds": "https://moi:secret@a.example/rss.xml\nhttps://b.example/"}', x'00', 1);"#,
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let urls: String = conn
            .query_row("SELECT group_concat(url, ' ') FROM tiles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(urls, "https://a.example/ http://a/");
    }

    #[test]
    fn newer_schema_is_refused() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", i64::try_from(MIGRATIONS.len()).unwrap() + 1)
            .unwrap();
        assert!(matches!(Db::init(conn), Err(DbError::TooNew { .. })));
    }
}
