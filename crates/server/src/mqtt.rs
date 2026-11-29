//! Home Assistant MQTT Auto-Discovery and LWT availability bridge.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use rumqttc::{AsyncClient, Event, Incoming, LastWill, MqttOptions, QoS};
use serde_json::json;
use sprinklrs_core::model::{ControllerSnapshot, MqttSettings, ZoneConfig, ZoneId, ZoneRole};
use sprinklrs_updater::UpdateState;
use tracing::{debug, info, warn};

use crate::state::AppState;

pub const DEFAULT_DISCOVERY_PREFIX: &str = "homeassistant";
pub const DEFAULT_BASE_TOPIC: &str = "sprinklrs";

fn device_block() -> serde_json::Value {
    json!({
        "identifiers": ["sprinklrs_controller"],
        "name": "sprinklrs Irrigation Controller",
        "manufacturer": "Krazy998",
        "model": "OSPi Rust Controller",
        "sw_version": env!("CARGO_PKG_VERSION"),
    })
}

async fn publish_discovery(
    client: &AsyncClient,
    cfg: &MqttSettings,
    zones: &[ZoneConfig],
) -> Result<(), rumqttc::ClientError> {
    let pref = &cfg.discovery_prefix;
    let base = &cfg.base_topic;
    let avail = format!("{base}/availability");
    let dev = device_block();

    // 1. Native `valve` entities for every enabled standard zone
    for z in zones {
        if !z.enabled || z.role != ZoneRole::Standard {
            continue;
        }
        let id = z.id.0;
        let payload = json!({
            "name": z.name,
            "unique_id": format!("sprinklrs_zone_{id}"),
            "device": dev,
            "availability_topic": avail,
            "state_topic": format!("{base}/zone/{id}/state"),
            "command_topic": format!("{base}/cmd/zone/{id}"),
            "payload_open": "OPEN",
            "payload_close": "CLOSE",
            "state_open": "open",
            "state_closed": "closed",
            "device_class": "water",
            "reports_position": false,
        });
        client
            .publish(
                format!("{pref}/valve/sprinklrs/zone_{id}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 2. Switches: System Pause & Rain Delay
    for (slug, name) in [
        ("system_pause", "System Pause"),
        ("rain_delay", "Rain Delay"),
    ] {
        let payload = json!({
            "name": name,
            "unique_id": format!("sprinklrs_{slug}"),
            "device": dev,
            "availability_topic": avail,
            "state_topic": format!("{base}/switch/{slug}/state"),
            "command_topic": format!("{base}/cmd/switch/{slug}"),
            "payload_on": "ON",
            "payload_off": "OFF",
        });
        client
            .publish(
                format!("{pref}/switch/sprinklrs/{slug}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 3. Buttons: Emergency All-Off, Skip Zone, Check Updates
    for (slug, name, icon) in [
        ("emergency_stop", "Emergency All-Off", "mdi:alert-octagon"),
        ("skip_zone", "Skip Active Zone", "mdi:skip-next"),
        ("check_update", "Check Firmware Updates", "mdi:update"),
    ] {
        let payload = json!({
            "name": name,
            "unique_id": format!("sprinklrs_{slug}"),
            "device": dev,
            "availability_topic": avail,
            "command_topic": format!("{base}/cmd/button/{slug}"),
            "payload_press": "PRESS",
            "icon": icon,
        });
        client
            .publish(
                format!("{pref}/button/sprinklrs/{slug}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 4. Numbers: Rain Delay Hours & Quick-Run Minutes
    for (slug, name, min, max, unit) in [
        ("rain_delay_hours", "Rain Delay Hours", 0, 168, "h"),
        (
            "quick_run_minutes",
            "Default Quick-Run Minutes",
            1,
            120,
            "min",
        ),
    ] {
        let payload = json!({
            "name": name,
            "unique_id": format!("sprinklrs_{slug}"),
            "device": dev,
            "availability_topic": avail,
            "state_topic": format!("{base}/number/{slug}/state"),
            "command_topic": format!("{base}/cmd/number/{slug}"),
            "min": min,
            "max": max,
            "step": 1,
            "unit_of_measurement": unit,
        });
        client
            .publish(
                format!("{pref}/number/sprinklrs/{slug}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 5. Sensors: Weather ETo Scale %, Flow Rate L/min, Active Remaining Seconds
    for (slug, name, unit, state_class) in [
        ("weather_scale", "Weather ETo Scale", "%", "measurement"),
        ("flow_rate", "Water Flow Rate", "L/min", "measurement"),
        (
            "active_remaining",
            "Active Zone Remaining",
            "s",
            "measurement",
        ),
    ] {
        let payload = json!({
            "name": name,
            "unique_id": format!("sprinklrs_{slug}"),
            "device": dev,
            "availability_topic": avail,
            "state_topic": format!("{base}/sensor/{slug}/state"),
            "unit_of_measurement": unit,
            "state_class": state_class,
        });
        client
            .publish(
                format!("{pref}/sensor/sprinklrs/{slug}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 6. Binary Sensors: Rain, Soil Moisture, Leak/Burst Alarm
    for (slug, name, dev_class) in [
        ("rain_sensor", "Rain Sensor", "moisture"),
        ("soil_wet", "Soil Moisture Wet", "moisture"),
        ("leak_alarm", "Leak / Burst Alarm", "problem"),
    ] {
        let payload = json!({
            "name": name,
            "unique_id": format!("sprinklrs_{slug}"),
            "device": dev,
            "availability_topic": avail,
            "state_topic": format!("{base}/binary_sensor/{slug}/state"),
            "payload_on": "ON",
            "payload_off": "OFF",
            "device_class": dev_class,
        });
        client
            .publish(
                format!("{pref}/binary_sensor/sprinklrs/{slug}/config"),
                QoS::AtLeastOnce,
                true,
                payload.to_string(),
            )
            .await?;
    }

    // 7. Firmware `update` entity
    let update_payload = json!({
        "name": "Firmware",
        "unique_id": "sprinklrs_firmware_update",
        "device": dev,
        "availability_topic": avail,
        "state_topic": format!("{base}/update/state"),
        "command_topic": format!("{base}/cmd/update/install"),
        "payload_install": "INSTALL",
        "entity_category": "config",
    });
    client
        .publish(
            format!("{pref}/update/sprinklrs/firmware/config"),
            QoS::AtLeastOnce,
            true,
            update_payload.to_string(),
        )
        .await?;

    Ok(())
}

async fn publish_state(
    client: &AsyncClient,
    base: &str,
    zones: &[ZoneConfig],
    snap: &ControllerSnapshot,
    quick_run_mins: u16,
    update_state: &UpdateState,
) {
    for z in zones {
        if !z.enabled || z.role != ZoneRole::Standard {
            continue;
        }
        let open = snap.active_zones.contains(&z.id);
        let _ = client
            .publish(
                format!("{base}/zone/{}/state", z.id.0),
                QoS::AtLeastOnce,
                true,
                if open { "open" } else { "closed" },
            )
            .await;
    }

    let rain_delay_on = snap
        .rain_delay_until
        .map(|u| u > Utc::now())
        .unwrap_or(false);
    let rain_delay_hrs = snap
        .rain_delay_until
        .map(|u| (u - Utc::now()).num_hours().max(0))
        .unwrap_or(0);
    let active_remaining = snap
        .queue
        .iter()
        .find(|q| q.state == sprinklrs_core::model::QueueItemState::Running)
        .map(|q| q.remaining_secs)
        .unwrap_or(0);

    let latest_version = match update_state {
        UpdateState::Available { latest, .. } => latest.trim_start_matches('v').to_string(),
        UpdateState::Downloading { version }
        | UpdateState::DeferredValvesActive { version }
        | UpdateState::ReadyToRestart { version } => version.trim_start_matches('v').to_string(),
        _ => snap.version.clone(),
    };

    let pairs: Vec<(String, String)> = vec![
        (
            format!("{base}/switch/system_pause/state"),
            if snap.paused { "ON" } else { "OFF" }.into(),
        ),
        (
            format!("{base}/switch/rain_delay/state"),
            if rain_delay_on { "ON" } else { "OFF" }.into(),
        ),
        (
            format!("{base}/number/rain_delay_hours/state"),
            rain_delay_hrs.to_string(),
        ),
        (
            format!("{base}/number/quick_run_minutes/state"),
            quick_run_mins.to_string(),
        ),
        (
            format!("{base}/sensor/weather_scale/state"),
            snap.weather_scale_pct.to_string(),
        ),
        (
            format!("{base}/sensor/flow_rate/state"),
            format!("{:.2}", snap.flow_rate_lpm),
        ),
        (
            format!("{base}/sensor/active_remaining/state"),
            active_remaining.to_string(),
        ),
        (
            format!("{base}/binary_sensor/rain_sensor/state"),
            if snap.rain_sensor_active { "ON" } else { "OFF" }.into(),
        ),
        (
            format!("{base}/binary_sensor/soil_wet/state"),
            if snap.soil_wet { "ON" } else { "OFF" }.into(),
        ),
        (
            format!("{base}/binary_sensor/leak_alarm/state"),
            if snap.leak_alarm { "ON" } else { "OFF" }.into(),
        ),
        (
            format!("{base}/update/state"),
            json!({
                "installed_version": snap.version,
                "latest_version": latest_version,
                "title": "sprinklrs",
                "in_progress": matches!(update_state, UpdateState::Downloading { .. }),
            })
            .to_string(),
        ),
    ];

    for (topic, payload) in pairs {
        let _ = client.publish(topic, QoS::AtMostOnce, true, payload).await;
    }
}

async fn handle_command(state: &Arc<AppState>, base: &str, topic: &str, payload: &str) {
    let Some(rel) = topic.strip_prefix(&format!("{base}/cmd/")) else {
        return;
    };
    let cmd = payload.trim();
    debug!(rel, cmd, "received MQTT command");

    if let Some(id_str) = rel.strip_prefix("zone/") {
        if let Ok(zone_num) = id_str.parse::<u16>() {
            let zone_id = ZoneId(zone_num);
            if cmd.eq_ignore_ascii_case("OPEN") {
                let mut eng = state.engine.lock().expect("engine lock");
                let secs = (eng.settings().default_quick_run_mins as u32) * 60;
                eng.enqueue_manual(zone_id, secs.max(60));
            } else if cmd.eq_ignore_ascii_case("CLOSE") {
                let logs = {
                    let mut eng = state.engine.lock().expect("engine lock");
                    eng.stop_zone(zone_id, Utc::now())
                };
                if let Ok(store) = state.store.lock() {
                    for l in &logs {
                        let _ = store.insert_run_log(l);
                    }
                }
            }
            state.broadcast_snapshot();
        }
        return;
    }

    match rel {
        "switch/system_pause" => {
            if let Ok(mut eng) = state.engine.lock() {
                if cmd.eq_ignore_ascii_case("ON") {
                    eng.pause();
                } else {
                    eng.resume();
                }
            }
            state.broadcast_snapshot();
        }
        "switch/rain_delay" => {
            if let Ok(mut eng) = state.engine.lock() {
                if cmd.eq_ignore_ascii_case("ON") {
                    eng.set_rain_delay(Some(Utc::now() + chrono::Duration::hours(24)));
                } else {
                    eng.set_rain_delay(None);
                }
            }
            state.broadcast_snapshot();
        }
        "button/emergency_stop" => {
            state.emergency_all_off();
        }
        "button/skip_zone" => {
            let log = state
                .engine
                .lock()
                .ok()
                .and_then(|mut e| e.skip_current(Utc::now()));
            if let Some(l) = log {
                if let Ok(store) = state.store.lock() {
                    let _ = store.insert_run_log(&l);
                }
            }
            state.broadcast_snapshot();
        }
        "number/rain_delay_hours" => {
            if let Ok(hrs) = cmd.parse::<f64>() {
                let h = hrs.round().clamp(0.0, 168.0) as i64;
                if let Ok(mut eng) = state.engine.lock() {
                    eng.set_rain_delay(if h > 0 {
                        Some(Utc::now() + chrono::Duration::hours(h))
                    } else {
                        None
                    });
                }
                state.broadcast_snapshot();
            }
        }
        "number/quick_run_minutes" => {
            if let Ok(mins) = cmd.parse::<f64>() {
                let m = mins.round().clamp(1.0, 120.0) as u16;
                if let Ok(mut eng) = state.engine.lock() {
                    let mut s = eng.settings().clone();
                    s.default_quick_run_mins = m;
                    eng.set_settings(s.clone());
                    if let Ok(store) = state.store.lock() {
                        let _ = store.save_settings(&s);
                    }
                }
                state.broadcast_snapshot();
            }
        }
        "button/check_update" => {
            let st = Arc::clone(state);
            tokio::spawn(async move {
                let _ = crate::api::perform_update_check(&st).await;
            });
        }
        "update/install" => {
            let st = Arc::clone(state);
            tokio::spawn(async move {
                let _ = crate::api::perform_update_install(&st).await;
            });
        }
        _ => {}
    }
}

/// Runs the background Home Assistant MQTT Auto-Discovery bridge loop.
pub async fn run_mqtt_bridge(state: Arc<AppState>) {
    loop {
        let cfg = {
            state
                .engine
                .lock()
                .map(|e| e.settings().mqtt.clone())
                .unwrap_or_default()
        };

        if !cfg.enabled || cfg.host.trim().is_empty() {
            state.mqtt_connected.store(false, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }

        let mut opts = MqttOptions::new(&cfg.client_id, &cfg.host, cfg.port);
        opts.set_keep_alive(Duration::from_secs(30));
        opts.set_last_will(LastWill::new(
            format!("{}/availability", cfg.base_topic),
            "offline",
            QoS::AtLeastOnce,
            true,
        ));
        if let (Some(user), Some(pass)) = (&cfg.username, &cfg.password) {
            if !user.is_empty() {
                opts.set_credentials(user, pass);
            }
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 64);
        let mut rx = state.ws_tx.subscribe();
        let base = cfg.base_topic.clone();

        info!(host = %cfg.host, port = cfg.port, base = %base, "connecting to Home Assistant MQTT broker");

        loop {
            tokio::select! {
                ev = eventloop.poll() => {
                    match ev {
                        Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                            state.mqtt_connected.store(true, Ordering::Relaxed);
                            info!("connected to MQTT broker; publishing HA Auto-Discovery configs");
                            let _ = client
                                .publish(format!("{base}/availability"), QoS::AtLeastOnce, true, "online")
                                .await;
                            let _ = client
                                .subscribe(format!("{base}/cmd/#"), QoS::AtLeastOnce)
                                .await;
                            let zones = state
                                .store
                                .lock()
                                .ok()
                                .and_then(|s| s.list_zones().ok())
                                .unwrap_or_default();
                            if let Err(err) = publish_discovery(&client, &cfg, &zones).await {
                                warn!(%err, "failed to publish MQTT discovery configs");
                            }
                            let snap = state.current_snapshot();
                            let quick_mins = state.engine.lock().map(|e| e.settings().default_quick_run_mins).unwrap_or(10);
                            let upd = state.update_state.read().await.clone();
                            publish_state(&client, &base, &zones, &snap, quick_mins, &upd).await;
                        }
                        Ok(Event::Incoming(Incoming::Publish(p))) => {
                            let payload = String::from_utf8_lossy(&p.payload);
                            handle_command(&state, &base, &p.topic, &payload).await;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            state.mqtt_connected.store(false, Ordering::Relaxed);
                            warn!(%err, "MQTT connection error; retrying in 10s");
                            break;
                        }
                    }
                }
                Ok(snap) = rx.recv() => {
                    if state.mqtt_connected.load(Ordering::Relaxed) {
                        let zones = state
                            .store
                            .lock()
                            .ok()
                            .and_then(|s| s.list_zones().ok())
                            .unwrap_or_default();
                        let quick_mins = state.engine.lock().map(|e| e.settings().default_quick_run_mins).unwrap_or(10);
                        let upd = state.update_state.read().await.clone();
                        publish_state(&client, &base, &zones, &snap, quick_mins, &upd).await;
                    }
                }
            }

            // Re-check whether MQTT settings were toggled off
            let still_enabled = state
                .engine
                .lock()
                .map(|e| {
                    e.settings().mqtt.enabled
                        && e.settings().mqtt.host == cfg.host
                        && e.settings().mqtt.port == cfg.port
                })
                .unwrap_or(false);
            if !still_enabled {
                let _ = client
                    .publish(
                        format!("{base}/availability"),
                        QoS::AtLeastOnce,
                        true,
                        "offline",
                    )
                    .await;
                let _ = client.disconnect().await;
                break;
            }
        }

        state.mqtt_connected.store(false, Ordering::Relaxed);
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}
