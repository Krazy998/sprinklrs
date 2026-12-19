use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use sprinklrs_core::model::{ControllerSnapshot, PersistedRuntimeState, ZoneId};
use sprinklrs_core::scheduler::IrrigationEngine;
use sprinklrs_core::storage::Store;
use sprinklrs_core::weather::WeatherSnapshot;
use sprinklrs_hardware::sensors::{SensorDriver, SensorReadings};
use sprinklrs_hardware::{HardwareConfig, ValveDriver};
use sprinklrs_updater::{ReleaseInfo, UpdateState, UpdaterConfig};
use tokio::sync::{broadcast, RwLock};
use tracing::{error, info, warn};

pub struct AppState {
    pub started_at: Instant,
    pub dry_run: bool,
    pub tls_active: bool,
    pub data_dir: PathBuf,
    pub hw_config: Mutex<HardwareConfig>,
    pub github_token: Option<String>,
    pub driver: Mutex<Box<dyn ValveDriver>>,
    pub sensors: Mutex<Box<dyn SensorDriver>>,
    pub last_sensor_readings: Mutex<SensorReadings>,
    pub engine: Mutex<IrrigationEngine>,
    pub store: Mutex<Store>,
    pub weather_cache: RwLock<Option<WeatherSnapshot>>,
    pub update_state: RwLock<UpdateState>,
    pub latest_release: RwLock<Option<ReleaseInfo>>,
    pub staged_update: RwLock<Option<(String, PathBuf)>>,
    pub ws_tx: broadcast::Sender<ControllerSnapshot>,
    pub mqtt_connected: AtomicBool,
    pub mqtt_last_error: RwLock<Option<String>>,
}

impl AppState {
    pub fn updater_config(&self) -> UpdaterConfig {
        UpdaterConfig {
            github_token: self.github_token.clone(),
            ..UpdaterConfig::default()
        }
    }

    pub fn total_zones(&self) -> usize {
        self.hw_config.lock().map(|c| c.total_zones()).unwrap_or(8)
    }

    pub fn current_snapshot(&self) -> ControllerSnapshot {
        let active_zones = self
            .driver
            .lock()
            .map(|drv| drv.active_zones())
            .unwrap_or_default();
        let total_pulses = self
            .last_sensor_readings
            .lock()
            .map(|r| r.total_pulses)
            .unwrap_or(0);
        let engine = self.engine.lock().expect("engine mutex poisoned");
        let mut snap = engine.snapshot(Timestamp::now(), self.dry_run, active_zones);
        if snap.flow_sensor_enabled {
            snap.flow_total_pulses = total_pulses;
        }
        snap
    }

    pub fn broadcast_snapshot(&self) {
        let snap = self.current_snapshot();
        let _ = self.ws_tx.send(snap);
    }

    pub fn record_event(&self, level: &str, category: &str, message: impl AsRef<str>) {
        if let Ok(store) = self.store.lock() {
            let _ = store.append_event(level, category, message.as_ref());
        }
    }

    /// Persists paused (Standby) and rain_delay_until to SQLite so reboots never lose them.
    pub fn persist_runtime_state(&self) {
        let rt = self
            .engine
            .lock()
            .map(|e| PersistedRuntimeState {
                paused: e.is_paused(),
                rain_delay_until: e.rain_delay_until(),
            })
            .unwrap_or_default();
        if let Ok(store) = self.store.lock() {
            let _ = store.save_runtime_state(&rt);
        }
    }

    pub fn apply_desired_zones(&self, desired: &[ZoneId]) {
        if let Ok(mut drv) = self.driver.lock() {
            let current = drv.active_zones();
            if current != desired {
                if let Err(err) = drv.apply_zones(desired) {
                    error!(%err, ?desired, "failed to apply desired zones to hardware driver");
                }
            }
        }
    }

    pub fn emergency_all_off(&self) {
        let logs = {
            let mut engine = self.engine.lock().expect("engine mutex poisoned");
            engine.emergency_stop_all(Timestamp::now())
        };
        if let Ok(mut drv) = self.driver.lock() {
            if let Err(err) = drv.emergency_all_off() {
                error!(%err, "failed to execute hardware emergency_all_off");
            }
        }
        if !logs.is_empty() {
            if let Ok(store) = self.store.lock() {
                for log in &logs {
                    let _ = store.insert_run_log(log);
                }
            }
        }
        self.broadcast_snapshot();
    }

    /// Schedules a clean delayed restart when running under systemd (`NOTIFY_SOCKET` present).
    /// Returns `true` if an automatic restart was scheduled, `false` if running standalone.
    pub fn schedule_systemd_restart(self: &Arc<Self>, reason: &'static str) -> bool {
        if std::env::var_os("NOTIFY_SOCKET").is_none() {
            return false;
        }
        let st = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let idle = st
                .driver
                .lock()
                .map(|d| d.active_zones().is_empty())
                .unwrap_or(false);
            if idle {
                info!(reason, "restarting under systemd");
                st.emergency_all_off();
                std::process::exit(75);
            } else {
                warn!(
                    reason,
                    "deferred automatic systemd restart because valves are currently active"
                );
            }
        });
        true
    }

    /// Checks whether a verified staged update is waiting for valves to become idle,
    /// and if all valves are idle, performs the atomic binary swap so systemd can restart cleanly.
    pub async fn try_apply_deferred_update(self: &Arc<Self>) {
        let active_count = self
            .driver
            .lock()
            .map(|d| d.active_zones().len())
            .unwrap_or(1);
        if active_count > 0 {
            return;
        }

        let staged = self.staged_update.write().await.take();
        let Some((version, staged_path)) = staged else {
            return;
        };

        let Ok(current_bin) = std::env::current_exe() else {
            warn!("could not resolve current executable path for update swap");
            return;
        };

        match sprinklrs_updater::swap::atomic_swap_binary(
            &current_bin,
            &staged_path,
            active_count,
            env!("CARGO_PKG_VERSION"),
        ) {
            Ok(backup) => {
                info!(
                    %version,
                    backup = %backup.display(),
                    "atomic binary swap completed while valves idle; ready for restart"
                );
                *self.update_state.write().await = UpdateState::ReadyToRestart { version };

                // When supervised by systemd (`Type=notify`, `Restart=on-failure`), exit cleanly
                // after flushing the HTTP response so systemd brings up the new binary automatically.
                let _ = self.schedule_systemd_restart("launch updated binary");
            }
            Err(err) => {
                error!(%err, "atomic binary swap failed");
                *self.update_state.write().await = UpdateState::Failed {
                    reason: err.to_string(),
                };
            }
        }
    }
}
