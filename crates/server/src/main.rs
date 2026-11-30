mod api;
mod assets;
mod auth;
mod mqtt;
mod state;
mod system;
mod tls;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use clap::Parser;
use jiff::Timestamp;
use sprinklrs_core::scheduler::{IrrigationEngine, SensorInputs};
use sprinklrs_core::storage::Store;
use sprinklrs_core::weather::{fetch_open_meteo, WeatherDecision};
use sprinklrs_hardware::sensors::{build_sensor_driver, SensorReadings};
use sprinklrs_hardware::simulator::DryRunDriver;
use sprinklrs_hardware::{HardwareConfig, ValveDriver};
use sprinklrs_updater::UpdateState;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::state::AppState;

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

    /// Optional override for number of 8-station 74HC595 OSPi boards (1..=9).
    /// When omitted, uses the value saved in Settings (default: 1 board = 8 stations).
    #[arg(long, env = "SPRINKLRS_BOARDS")]
    boards: Option<usize>,

    /// Optional fine-grained read-only GitHub PAT for private repo release updates.
    #[arg(long, env = "SPRINKLRS_GITHUB_TOKEN")]
    github_token: Option<String>,

    /// Reset all administrator accounts and active sessions so the web UI returns to first-run setup, then exit.
    #[arg(long, default_value_t = false)]
    reset_admin: bool,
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

/// Sends a lightweight `sd_notify` datagram when running under systemd (`Type=notify` / `WatchdogSec`).
#[cfg(unix)]
fn sd_notify(msg: &str) {
    if let Ok(path) = std::env::var("NOTIFY_SOCKET") {
        if let Ok(sock) = std::os::unix::net::UnixDatagram::unbound() {
            let _ = sock.send_to(msg.as_bytes(), path);
        }
    }
}

#[cfg(not(unix))]
fn sd_notify(_msg: &str) {}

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

async fn run_engine_loop(state: Arc<AppState>) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    let mut tick_count: u64 = 0;

    loop {
        interval.tick().await;
        tick_count += 1;

        let now_utc = Timestamp::now();
        let now_mono = Instant::now();

        let sensor_readings = state
            .sensors
            .lock()
            .map(|mut s| s.poll(now_mono))
            .unwrap_or_default();
        if let Ok(mut last) = state.last_sensor_readings.lock() {
            *last = sensor_readings;
        }
        let weather_decision = state
            .weather_cache
            .read()
            .await
            .as_ref()
            .map(|w| w.today_decision)
            .unwrap_or_else(WeatherDecision::default);

        let outcome = {
            let mut engine = state.engine.lock().expect("engine mutex poisoned");
            engine.tick(
                now_utc,
                now_mono,
                weather_decision,
                SensorInputs::from(sensor_readings),
                1,
            )
        };

        state.apply_desired_zones(&outcome.desired_active_zones);

        if !outcome.completed_runs.is_empty() {
            if let Ok(store) = state.store.lock() {
                for run in &outcome.completed_runs {
                    let _ = store.insert_run_log(run);
                }
            }
        }

        if !outcome.events.is_empty() {
            for (level, category, message) in &outcome.events {
                state.record_event(level, category, message);
            }
        }
        if !outcome.safety_trips.is_empty() {
            for trip in &outcome.safety_trips {
                // Zone flow anomalies are already added to `outcome.events` inside scheduler.
                if !matches!(
                    trip,
                    sprinklrs_core::safety::SafetyTrip::ZoneFlowLow { .. }
                        | sprinklrs_core::safety::SafetyTrip::ZoneFlowHigh { .. }
                ) {
                    state.record_event("error", "safety", trip.to_string());
                }
            }
        }

        // Notify systemd watchdog and periodically refresh OSPi shift registers every 10 seconds
        // (recovers cleanly from any 24VAC inductive EMI disturbance).
        if tick_count % 10 == 0 {
            sd_notify("WATCHDOG=1");
            if let Ok(mut drv) = state.driver.lock() {
                let _ = drv.refresh();
            }
        }

        // Check deferred binary swap once valves are idle
        state.try_apply_deferred_update().await;

        // Broadcast live snapshot every second while active/queued, or every 5s when idle
        let has_activity = !outcome.desired_active_zones.is_empty()
            || !outcome.completed_runs.is_empty()
            || !outcome.safety_trips.is_empty();
        if has_activity || tick_count % 5 == 0 {
            state.broadcast_snapshot();
        }
    }
}

async fn run_weather_loop(state: Arc<AppState>) {
    let mut interval = tokio::time::interval(Duration::from_secs(3600));
    loop {
        interval.tick().await;
        let (policy, tz) = state
            .engine
            .lock()
            .map(|e| {
                let s = e.settings();
                (s.weather.clone(), s.timezone.clone())
            })
            .unwrap_or_else(|_| (Default::default(), None));
        if !policy.enabled {
            continue;
        }
        match fetch_open_meteo(&policy, tz.as_deref()).await {
            Ok(snap) => {
                *state.weather_cache.write().await = Some(snap.clone());
                if let Ok(mut eng) = state.engine.lock() {
                    eng.set_weather_snapshot(Some(snap.clone()));
                }
                if let Ok(store) = state.store.lock() {
                    let _ = store.save_weather_cache(&snap);
                }
                state.broadcast_snapshot();
            }
            Err(err) => {
                warn!(%err, "background Open-Meteo weather refresh failed (keeping cached forecast)");
                state.record_event(
                    "warn",
                    "weather",
                    format!("Open-Meteo refresh failed: {err}"),
                );
            }
        }
    }
}

async fn run_updater_loop(state: Arc<AppState>) {
    // Wait briefly after boot before first remote GitHub check
    tokio::time::sleep(Duration::from_secs(60)).await;
    let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
    loop {
        interval.tick().await;
        let _ = api::perform_update_check(&state).await;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Install unified pure-Rust/ring crypto provider for rustls (shared by reqwest & MQTT TLS).
    let _ = rustls::crypto::ring::default_provider().install_default();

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

    if cli.reset_admin {
        let (users_removed, sessions_removed) = store
            .reset_all_users_and_sessions()
            .context("failed to reset administrator accounts")?;
        info!(
            db = %db_path.display(),
            users_removed,
            sessions_removed,
            "administrator credentials reset; open the web UI to create a new admin account"
        );
        return Ok(());
    }

    let mut settings = store.load_settings()?;
    if let Some(cli_boards) = cli.boards {
        settings.num_boards = cli_boards.clamp(1, 9);
        store.save_settings(&settings)?;
    }
    let num_boards = settings.num_boards.clamp(1, 9);
    let hw_config = HardwareConfig {
        num_boards,
        ..HardwareConfig::default()
    };
    let zones = store.ensure_default_zones(hw_config.total_zones())?;
    let programs = store.list_programs()?;
    let cached_weather = store.load_weather_cache()?;
    let persisted_rt = store.load_runtime_state()?;

    let tls_acceptor = if settings.tls.enabled {
        Some(
            tls::build_tls_acceptor(&settings.tls, &cli.data_dir)
                .context("failed to initialize HTTPS TLS acceptor")?,
        )
    } else {
        None
    };
    let tls_active = tls_acceptor.is_some();

    let driver = build_driver(cli.dry_run, hw_config.clone())?;
    let sensors = build_sensor_driver(cli.dry_run, &settings.sensors);
    let mut engine = IrrigationEngine::new(zones, programs, settings);
    engine.set_weather_snapshot(cached_weather.clone());
    if persisted_rt.paused {
        engine.pause();
    }
    if let Some(until) = persisted_rt.rain_delay_until {
        if until > Timestamp::now() {
            engine.set_rain_delay(Some(until));
        }
    }
    let (ws_tx, _) = broadcast::channel(64);

    let state = Arc::new(AppState {
        started_at: Instant::now(),
        dry_run: cli.dry_run,
        tls_active,
        data_dir: cli.data_dir.clone(),
        hw_config: Mutex::new(hw_config),
        github_token: cli.github_token.clone(),
        driver: Mutex::new(driver),
        sensors: Mutex::new(sensors),
        last_sensor_readings: Mutex::new(SensorReadings::default()),
        engine: Mutex::new(engine),
        store: Mutex::new(store),
        weather_cache: RwLock::new(cached_weather),
        update_state: RwLock::new(UpdateState::Idle),
        latest_release: RwLock::new(None),
        staged_update: RwLock::new(None),
        ws_tx,
        mqtt_connected: AtomicBool::new(false),
        mqtt_last_error: RwLock::new(None),
    });

    info!(
        version = env!("CARGO_PKG_VERSION"),
        bind = %cli.bind,
        scheme = if tls_active { "https" } else { "http" },
        dry_run = cli.dry_run,
        boards = num_boards,
        mqtt_prefix = mqtt::DEFAULT_DISCOVERY_PREFIX,
        mqtt_base_topic = mqtt::DEFAULT_BASE_TOPIC,
        updater_repo = sprinklrs_updater::GITHUB_REPO,
        "starting sprinklrs server"
    );
    state.record_event(
        "info",
        "system",
        format!(
            "sprinklrs v{} started ({}, {} board{}, {})",
            env!("CARGO_PKG_VERSION"),
            if tls_active { "HTTPS" } else { "HTTP" },
            num_boards,
            if num_boards == 1 { "" } else { "s" },
            if cli.dry_run { "dry-run" } else { "OSPi GPIO" }
        ),
    );

    // Spawn background controller tasks
    tokio::spawn(run_engine_loop(Arc::clone(&state)));
    tokio::spawn(run_weather_loop(Arc::clone(&state)));
    tokio::spawn(run_updater_loop(Arc::clone(&state)));
    tokio::spawn(mqtt::run_mqtt_bridge(Arc::clone(&state)));

    let app = api::router(Arc::clone(&state));
    let listener = TcpListener::bind(cli.bind)
        .await
        .with_context(|| format!("failed to bind {}", cli.bind))?;

    sd_notify("READY=1");

    if let Some(acceptor) = tls_acceptor {
        tls::serve_https(listener, app, acceptor, shutdown_signal())
            .await
            .context("HTTPS server error")?;
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .context("HTTP server error")?;
    }

    // Explicit fail-safe shutoff before process exit (in addition to `Drop` guard).
    warn!("shutdown signal received: de-energizing all valves");
    state.emergency_all_off();

    Ok(())
}
