//! Live system telemetry, date/time, and detailed OSPi GPIO diagnostics for the System tab.

use std::fs;
use std::sync::atomic::Ordering;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sprinklrs_core::model::ZoneId;

use crate::state::AppState;

#[derive(Serialize)]
pub struct ShiftRegisterPinInfo {
    pub signal: &'static str,
    pub bcm_gpio: u8,
    pub physical_pin: Option<u8>,
    pub active_low: bool,
    pub state: &'static str,
    pub notes: &'static str,
}

#[derive(Serialize)]
pub struct BoardBitInfo {
    pub bit: u8,
    pub zone_id: u16,
    pub zone_name: String,
    pub active: bool,
}

#[derive(Serialize)]
pub struct ShiftRegisterBoardInfo {
    pub board_index: usize,
    pub binary: String,
    pub hex: String,
    pub bits: Vec<BoardBitInfo>,
}

#[derive(Serialize)]
pub struct SensorPinInfo {
    pub name: &'static str,
    pub enabled: bool,
    pub bcm_gpio: u8,
    pub config: String,
    pub live_value: String,
}

#[derive(Serialize)]
pub struct GpioDiagnostics {
    pub driver_mode: &'static str,
    pub num_boards: usize,
    pub total_zones: usize,
    pub solenoid_stagger_ms: u64,
    pub active_zones: Vec<ZoneId>,
    pub shift_register_pins: Vec<ShiftRegisterPinInfo>,
    pub boards: Vec<ShiftRegisterBoardInfo>,
    pub sensors: Vec<SensorPinInfo>,
}

#[derive(Serialize)]
pub struct DateTimeInfo {
    pub utc_iso: String,
    pub local_formatted: String,
    pub timezone_offset_mins: i32,
    pub timezone_label: String,
    pub process_uptime_secs: u64,
    pub host_uptime_secs: Option<u64>,
}

#[derive(Serialize)]
pub struct SystemInfoResponse {
    pub version: &'static str,
    pub hostname: String,
    pub os: &'static str,
    pub arch: &'static str,
    pub distro: Option<String>,
    pub device_model: Option<String>,
    pub cpu_temp_c: Option<f64>,
    pub load_avg: Option<[f64; 3]>,
    pub memory_total_mb: Option<u64>,
    pub memory_used_mb: Option<u64>,
    pub process_rss_mb: Option<f64>,
    pub db_path: String,
    pub db_size_kb: Option<u64>,
    pub tls_active: bool,
    pub mqtt_enabled: bool,
    pub mqtt_connected: bool,
    pub mqtt_last_error: Option<String>,
    pub weather_last_fetched: Option<DateTime<Utc>>,
    pub datetime: DateTimeInfo,
    pub gpio: GpioDiagnostics,
}

fn read_trimmed(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| {
            s.trim_matches(|c| c == '\0' || c == '\n' || c == '\r' || c == ' ')
                .to_string()
        })
        .filter(|s| !s.is_empty())
}

fn read_distro() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            return Some(v.trim_matches('"').to_string());
        }
    }
    None
}

fn read_device_model() -> Option<String> {
    if let Some(pi) = read_trimmed("/proc/device-tree/model") {
        return Some(pi);
    }
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").ok()?;
    for line in cpuinfo.lines() {
        if let Some(v) = line.strip_prefix("model name") {
            if let Some((_, val)) = v.split_once(':') {
                return Some(val.trim().to_string());
            }
        }
    }
    None
}

fn read_cpu_temp_c() -> Option<f64> {
    let raw: f64 = read_trimmed("/sys/class/thermal/thermal_zone0/temp")?
        .parse()
        .ok()?;
    Some((raw / 100.0).round() / 10.0)
}

fn read_load_avg() -> Option<[f64; 3]> {
    let text = read_trimmed("/proc/loadavg")?;
    let mut parts = text.split_whitespace();
    Some([
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ])
}

fn read_host_uptime() -> Option<u64> {
    let text = read_trimmed("/proc/uptime")?;
    let secs: f64 = text.split_whitespace().next()?.parse().ok()?;
    Some(secs as u64)
}

fn read_meminfo_mb() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    let total = total_kb?;
    let avail = avail_kb.unwrap_or(0);
    let used = total.saturating_sub(avail);
    Some((total / 1024, used / 1024))
}

fn read_process_rss_mb() -> Option<f64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: f64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some((kb / 102.4).round() / 10.0);
        }
    }
    None
}

fn bcm_to_physical_pin(bcm: u8) -> Option<u8> {
    match bcm {
        4 => Some(7),
        17 => Some(11),
        27 => Some(13),
        22 => Some(15),
        14 => Some(8),
        15 => Some(10),
        23 => Some(16),
        _ => None,
    }
}

fn read_system_timezone_name() -> Option<String> {
    if let Some(tz) = read_trimmed("/etc/timezone") {
        return Some(tz);
    }
    if let Ok(target) = fs::read_link("/etc/localtime") {
        let path_str = target.to_string_lossy();
        if let Some((_, zone)) = path_str.split_once("zoneinfo/") {
            if !zone.is_empty() {
                return Some(zone.to_string());
            }
        }
    }
    None
}

fn format_tz_label(offset_mins: i32, configured_tz: Option<&str>, use_system: bool) -> String {
    let sign = if offset_mins >= 0 { '+' } else { '-' };
    let abs = offset_mins.abs();
    let utc = format!("UTC{}{:02}:{:02}", sign, abs / 60, abs % 60);
    if let Some(iana) = configured_tz {
        return format!("{iana} ({utc})");
    }
    if use_system {
        if let Some(iana) = read_system_timezone_name() {
            return format!("{iana} ({utc} · System Auto)");
        }
        return format!("{utc} (System Auto)");
    }
    format!("{utc} (Manual Override)")
}

pub async fn collect_system_info(state: &AppState) -> SystemInfoResponse {
    let now_utc = Utc::now();
    let settings = state
        .engine
        .lock()
        .map(|e| e.settings().clone())
        .unwrap_or_default();
    let active_zones = state
        .driver
        .lock()
        .map(|d| d.active_zones())
        .unwrap_or_default();
    let hw = state
        .hw_config
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    let zones = state
        .store
        .lock()
        .ok()
        .and_then(|s| s.list_zones_up_to(hw.total_zones()).ok())
        .unwrap_or_default();
    let sensor_readings = state
        .last_sensor_readings
        .lock()
        .map(|r| *r)
        .unwrap_or_default();

    let tz_offset = settings.effective_tz_offset_mins();
    let local_dt = now_utc + chrono::Duration::minutes(tz_offset as i64);
    let db_path = state.data_dir.join("sprinklrs.db");
    let db_size_kb = fs::metadata(&db_path).ok().map(|m| m.len() / 1024);

    let mut boards = Vec::with_capacity(hw.num_boards);
    for b in 0..hw.num_boards {
        let mut byte_val: u8 = 0;
        let mut bits = Vec::with_capacity(8);
        for bit in 0..8u8 {
            let zid = (b * 8 + bit as usize + 1) as u16;
            let active = active_zones.contains(&ZoneId(zid));
            if active {
                byte_val |= 1 << bit;
            }
            let zone_name = zones
                .iter()
                .find(|z| z.id.0 == zid)
                .map(|z| z.name.clone())
                .unwrap_or_else(|| format!("Zone {zid}"));
            bits.push(BoardBitInfo {
                bit,
                zone_id: zid,
                zone_name,
                active,
            });
        }
        boards.push(ShiftRegisterBoardInfo {
            board_index: b,
            binary: format!("0b{:08b}", byte_val),
            hex: format!("0x{:02X}", byte_val),
            bits,
        });
    }

    let oe_state = if state.dry_run {
        "SIMULATED (LOW)"
    } else {
        "ENABLED (LOW)"
    };

    let shift_register_pins = vec![
        ShiftRegisterPinInfo {
            signal: "LATCH (RCLK)",
            bcm_gpio: hw.pin_latch,
            physical_pin: bcm_to_physical_pin(hw.pin_latch),
            active_low: false,
            state: "IDLE (LOW)",
            notes: "Pulses HIGH after shifting all board bits to latch outputs",
        },
        ShiftRegisterPinInfo {
            signal: "DATA (SER)",
            bcm_gpio: hw.pin_data,
            physical_pin: bcm_to_physical_pin(hw.pin_data),
            active_low: false,
            state: "SERIAL",
            notes: "MSB-first serial station bitstream across chained 74HC595s",
        },
        ShiftRegisterPinInfo {
            signal: "CLOCK (SRCLK)",
            bcm_gpio: hw.pin_clock,
            physical_pin: bcm_to_physical_pin(hw.pin_clock),
            active_low: false,
            state: "IDLE (LOW)",
            notes: "Rising edge shifts 1 bit into 74HC595 chain",
        },
        ShiftRegisterPinInfo {
            signal: "OE (Output Enable)",
            bcm_gpio: hw.pin_oe,
            physical_pin: bcm_to_physical_pin(hw.pin_oe),
            active_low: true,
            state: oe_state,
            notes: "Active LOW; fail-safe pulls HIGH on crash, exit, or emergency stop",
        },
    ];

    let s_cfg = &settings.sensors;
    let sensors = vec![
        SensorPinInfo {
            name: "Rain Sensor",
            enabled: s_cfg.rain_enabled,
            bcm_gpio: s_cfg.rain_gpio_pin,
            config: format!(
                "{}, debounce {}ms",
                if s_cfg.rain_active_low {
                    "Active-LOW"
                } else {
                    "Active-HIGH"
                },
                s_cfg.rain_debounce_ms
            ),
            live_value: if sensor_readings.rain_detected {
                "WET / RAINING".into()
            } else {
                "Dry".into()
            },
        },
        SensorPinInfo {
            name: "Soil Moisture Sensor",
            enabled: s_cfg.soil_enabled,
            bcm_gpio: s_cfg.soil_gpio_pin,
            config: format!(
                "{}, debounce {}ms",
                if s_cfg.soil_active_low {
                    "Active-LOW"
                } else {
                    "Active-HIGH"
                },
                s_cfg.soil_debounce_ms
            ),
            live_value: if sensor_readings.soil_wet {
                "WET".into()
            } else {
                "Normal".into()
            },
        },
        SensorPinInfo {
            name: "Pulse Flow Meter",
            enabled: s_cfg.flow_enabled,
            bcm_gpio: s_cfg.flow_gpio_pin,
            config: format!(
                "{:.0} pulses/L · leak ≥ {:.1} · burst ≥ {:.1} L/min",
                s_cfg.flow_pulses_per_liter, s_cfg.leak_threshold_lpm, s_cfg.burst_threshold_lpm
            ),
            live_value: format!(
                "{:.2} L/min ({} pulses)",
                sensor_readings.flow_rate_lpm, sensor_readings.total_pulses
            ),
        },
    ];

    let (memory_total_mb, memory_used_mb) = match read_meminfo_mb() {
        Some((t, u)) => (Some(t), Some(u)),
        None => (None, None),
    };

    let weather_last_fetched = state
        .weather_cache
        .read()
        .await
        .as_ref()
        .map(|w| w.fetched_at);
    let mqtt_last_error = state.mqtt_last_error.read().await.clone();

    SystemInfoResponse {
        version: env!("CARGO_PKG_VERSION"),
        hostname: read_trimmed("/etc/hostname").unwrap_or_else(|| "unknown".into()),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        distro: read_distro(),
        device_model: read_device_model(),
        cpu_temp_c: read_cpu_temp_c(),
        load_avg: read_load_avg(),
        memory_total_mb,
        memory_used_mb,
        process_rss_mb: read_process_rss_mb(),
        db_path: db_path.display().to_string(),
        db_size_kb,
        tls_active: state.tls_active,
        mqtt_enabled: settings.mqtt.enabled,
        mqtt_connected: state.mqtt_connected.load(Ordering::Relaxed),
        mqtt_last_error,
        weather_last_fetched,
        datetime: DateTimeInfo {
            utc_iso: now_utc.to_rfc3339(),
            local_formatted: local_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
            timezone_offset_mins: tz_offset,
            timezone_label: format_tz_label(
                tz_offset,
                settings.timezone.as_deref(),
                settings.use_system_timezone,
            ),
            process_uptime_secs: state.started_at.elapsed().as_secs(),
            host_uptime_secs: read_host_uptime(),
        },
        gpio: GpioDiagnostics {
            driver_mode: if state.dry_run {
                "Dry-Run Simulator"
            } else {
                "OSPi 74HC595 Hardware"
            },
            num_boards: hw.num_boards,
            total_zones: hw.total_zones(),
            solenoid_stagger_ms: hw.solenoid_stagger.as_millis() as u64,
            active_zones,
            shift_register_pins,
            boards,
            sensors,
        },
    }
}
