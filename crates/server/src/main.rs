mod api;
mod assets;
mod mqtt;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use clap::Parser;
use sprinklrs_core::storage::Store;
use sprinklrs_hardware::simulator::DryRunDriver;
use sprinklrs_hardware::{HardwareConfig, ValveDriver};
use tokio::net::TcpListener;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "sprinklrs",
    version,
    about = "Ultra-lightweight Rust sprinkler controller for Raspberry Pi 4 (OSPi)"
)]
struct Cli {
    /// Address and port to bind the HTTP/WebSocket server.
    #[arg(long, env = "SPRINKLRS_BIND", default_value = "0.0.0.0:8080")]
    bind: SocketAddr,

    /// Directory for SQLite database and runtime state.
    #[arg(long, env = "SPRINKLRS_DATA_DIR", default_value = "./data")]
    data_dir: PathBuf,

    /// Run with an in-memory Dry-Run simulator instead of driving OSPi GPIO pins.
    #[arg(long, env = "SPRINKLRS_DRY_RUN", default_value_t = false)]
    dry_run: bool,

    /// Number of 8-station 74HC595 OSPi boards (main board + chained expansion boards).
    #[arg(long, env = "SPRINKLRS_BOARDS", default_value_t = 1)]
    boards: usize,
}

pub struct AppState {
    pub dry_run: bool,
    pub driver: Mutex<Box<dyn ValveDriver>>,
    pub store: Mutex<Store>,
}

fn build_driver(dry_run: bool, config: HardwareConfig) -> anyhow::Result<Box<dyn ValveDriver>> {
    if dry_run {
        return Ok(Box::new(DryRunDriver::new(&config)));
    }

    #[cfg(target_os = "linux")]
    {
        let driver = sprinklrs_hardware::ospi::OspiDriver::new(config).context(
            "failed to initialize OSPi 74HC595 GPIO driver (use --dry-run on non-Pi hosts)",
        )?;
        Ok(Box::new(driver))
    }

    #[cfg(not(target_os = "linux"))]
    {
        anyhow::bail!("OSPi GPIO driver requires Linux; pass --dry-run on this platform")
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    std::fs::create_dir_all(&cli.data_dir)
        .with_context(|| format!("failed to create data directory {}", cli.data_dir.display()))?;
    let db_path = cli.data_dir.join("sprinklrs.db");
    let store = Store::open(&db_path)
        .with_context(|| format!("failed to open SQLite database at {}", db_path.display()))?;

    let hw_config = HardwareConfig {
        num_boards: cli.boards.max(1),
        ..HardwareConfig::default()
    };
    let driver = build_driver(cli.dry_run, hw_config)?;

    let state = Arc::new(AppState {
        dry_run: cli.dry_run,
        driver: Mutex::new(driver),
        store: Mutex::new(store),
    });

    info!(
        version = env!("CARGO_PKG_VERSION"),
        bind = %cli.bind,
        dry_run = cli.dry_run,
        boards = cli.boards,
        mqtt_prefix = mqtt::DEFAULT_DISCOVERY_PREFIX,
        mqtt_base_topic = mqtt::DEFAULT_BASE_TOPIC,
        updater_repo = sprinklrs_updater::GITHUB_REPO,
        "starting sprinklrs server"
    );

    let app = api::router(Arc::clone(&state));
    let listener = TcpListener::bind(cli.bind)
        .await
        .with_context(|| format!("failed to bind {}", cli.bind))?;

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP server error")?;

    // Explicit fail-safe shutoff before process exit (in addition to `Drop` guard).
    warn!("shutdown signal received: de-energizing all valves");
    if let Ok(mut drv) = state.driver.lock() {
        let _ = drv.emergency_all_off();
    }

    Ok(())
}
