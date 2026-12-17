use std::process::ExitCode;
use std::sync::Arc;

use axum::ServiceExt;
use horizon_server::api::VERSION;
use horizon_server::app::{self, AppState};
use horizon_server::config::Config;
use horizon_server::db::{Db, utc_date};
use horizon_server::secrets::Secrets;
use horizon_server::{backups, health, storage, users};
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("healthcheck") => return health::run(&config),
        Some("reset-admin") => return reset_admin(&config, std::env::args().nth(2)),
        Some("version" | "--version" | "-V") => {
            println!("horizon {VERSION}");
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("Commande inconnue : « {other} ». Commandes : healthcheck, version, reset-admin.");
            return ExitCode::FAILURE;
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_new(&config.log).unwrap_or_else(|_| EnvFilter::new("info")))
        .with_target(false)
        .init();

    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            tracing::error!("Démarrage impossible : {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config) -> Result<(), String> {
    storage::prepare_data_dir(&config.data_dir)?;
    let db_path = config.data_dir.join("horizon.sqlite");
    let db = Db::open(&db_path).map_err(|e| format!("Base {} : {e}", db_path.display()))?;

    let needs_setup = db
        .call(|conn| Ok(conn.query_row("SELECT COUNT(*) = 0 FROM users", [], |r| r.get::<_, bool>(0))?))
        .await
        .map_err(|e| e.to_string())?;

    let secrets = Secrets::load_or_create(&config.data_dir)?;
    tokio::spawn(backups::run_daily(db.clone(), config.data_dir.join(backups::DIR)));
    let port = config.port;
    let base_path: Arc<str> = Arc::from(config.base_path.as_str());
    let state = AppState::new(config, db, secrets);
    if state.index_html.is_none() {
        tracing::warn!("Interface absente du binaire : seule l'API répondra.");
    }
    let router = app::router(state);
    let dispatch_base = Arc::clone(&base_path);
    let service = tower::service_fn(move |req| app::dispatch(router.clone(), Arc::clone(&dispatch_base), req));

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .map_err(|e| format!("Port {port} indisponible : {e}"))?;
    tracing::info!("Horizon {VERSION} prêt sur le port {port}.");
    if needs_setup {
        tracing::info!(
            "Premier lancement : ouvrez http://<adresse-du-serveur>:{port}{base_path} pour créer le compte \
             administrateur."
        );
    }

    axum::serve(listener, service.into_make_service())
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| format!("Serveur arrêté : {e}"))?;
    tracing::info!("Horizon arrêté.");
    Ok(())
}

fn reset_admin(config: &Config, username: Option<String>) -> ExitCode {
    let db_path = config.data_dir.join("horizon.sqlite");
    if !db_path.exists() {
        eprintln!(
            "Aucune base dans {} : Horizon n'a pas encore été lancé ici.",
            config.data_dir.display()
        );
        return ExitCode::FAILURE;
    }
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("Démarrage impossible : {e}");
            return ExitCode::FAILURE;
        }
    };
    let recovery = Db::open(&db_path)
        .map_err(|e| format!("Base {} : {e}", db_path.display()))
        .and_then(|db| runtime.block_on(users::recover_admin(&db, username)));
    match recovery {
        Ok(r) => {
            let path = format!("{}#invite={}", config.base_path, r.token);
            println!(
                "Compte « {} » : réactivé, double authentification et passkeys retirées.",
                r.username
            );
            println!(
                "Pour choisir un nouveau mot de passe, ouvrez l'adresse d'Horizon suivie de ce lien (valable jusqu'au {}, \
                 une seule fois) :",
                utc_date(r.expires_ms)
            );
            println!();
            println!("  {path}");
            println!();
            println!("Par exemple : http://192.168.1.10:{}{path}", config.port);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
