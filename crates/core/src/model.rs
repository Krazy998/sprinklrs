use jiff::civil::{Date, DateTime as CivilDateTime};
use jiff::tz::{Offset, TimeZone};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::weather::{WeatherDecision, WeatherPolicy};

/// Unique 1-based zone index matching physical OSPi station numbering (1..=N).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ZoneId(pub u16);

/// Hardware role of a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZoneRole {
    #[default]
    Standard,
    MasterValve,
    PumpStart,
}

impl ZoneRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::MasterValve => "master_valve",
            Self::PumpStart => "pump_start",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "master_valve" => Self::MasterValve,
            "pump_start" => Self::PumpStart,
            _ => Self::Standard,
        }
    }
}

/// Visual/botanical category of an irrigation zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZoneCategory {
    #[default]
    Lawn,
    Drip,
    Garden,
    Veggies,
    Trees,
    Other,
}

impl ZoneCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lawn => "lawn",
            Self::Drip => "drip",
            Self::Garden => "garden",
            Self::Veggies => "veggies",
            Self::Trees => "trees",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "drip" => Self::Drip,
            "garden" => Self::Garden,
            "veggies" => Self::Veggies,
            "trees" => Self::Trees,
            "other" => Self::Other,
            _ => Self::Lawn,
        }
    }
}

/// Configuration for a single irrigation zone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneConfig {
    pub id: ZoneId,
    pub name: String,
    pub enabled: bool,
    pub role: ZoneRole,
    #[serde(default)]
    pub category: ZoneCategory,
    /// Concurrency group ID: zones in the same group run sequentially; distinct groups may run concurrently.
    pub group_id: u8,
    /// Hard safety fuse: absolute maximum continuous runtime in seconds before forced shutoff.
    pub max_runtime_secs: u32,
    /// Master valve lead/lag offsets in seconds (negative = open master before zone / close after zone).
    pub master_on_offset_secs: i16,
    pub master_off_offset_secs: i16,
    /// Whether this zone ignores weather scaling/skips (e.g., greenhouse or potted drip).
    #[serde(default)]
    pub ignore_weather: bool,
    /// Whether this zone ignores the physical rain/soil sensor.
    #[serde(default)]
    pub ignore_rain_sensor: bool,
    /// Optional normal expected flow rate (L/min) for per-zone low/high flow anomaly detection.
    #[serde(default)]
    pub expected_flow_lpm: Option<f64>,
}

impl ZoneConfig {
    pub fn default_for(id: u16) -> Self {
        Self {
            id: ZoneId(id),
            name: format!("Zone {id}"),
            enabled: true,
            role: ZoneRole::Standard,
            category: ZoneCategory::Lawn,
            group_id: 0,
            max_runtime_secs: 3600,
            master_on_offset_secs: 0,
            master_off_offset_secs: 0,
            ignore_weather: false,
            ignore_rain_sensor: false,
            expected_flow_lpm: None,
        }
    }
}

/// Recurrence cadence for a watering program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleCadence {
    /// Bitmask of days (Mon=bit 0 .. Sun=bit 6).
    Weekly { days_mask: u8 },
    /// Repeat every `interval_days` starting from an anchor date (YYYY-MM-DD).
    Interval {
        interval_days: u16,
        anchor_ymd: String,
    },
    /// Odd calendar days (1, 3, 5, ..., 31).
    OddDays,
    /// Even calendar days (2, 4, 6, ..., 30).
    EvenDays,
}

/// Trigger reference for a program's start time (in local controller time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StartTrigger {
    FixedTime { hour: u8, minute: u8 },
    SunriseOffset { offset_minutes: i16 },
    SunsetOffset { offset_minutes: i16 },
}

/// Optional cycle-and-soak configuration to prevent runoff on slopes or clay soil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleSoak {
    pub cycle_secs: u32,
    pub soak_secs: u32,
}

/// Single step in a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramStep {
    pub zone_id: ZoneId,
    pub duration_secs: u32,
}

/// Optional intra-day repeat interval for a program (e.g. seed germination / misting cycles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramRepeat {
    /// Number of additional runs after the initial start time (e.g. 3 => 4 total runs that day).
    pub count: u8,
    /// Minutes between repeated starts (e.g. 180 = every 3 hours).
    pub interval_minutes: u16,
}

/// A scheduled irrigation program.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub cadence: ScheduleCadence,
    pub start: StartTrigger,
    /// Optional additional start triggers on the same scheduled day.
    #[serde(default)]
    pub extra_starts: Vec<StartTrigger>,
    /// Optional intra-day repeat schedule applied from `start`.
    #[serde(default)]
    pub repeat: Option<ProgramRepeat>,
    pub cycle_soak: Option<CycleSoak>,
    #[serde(default = "default_true")]
    pub use_weather: bool,
    pub steps: Vec<ProgramStep>,
}

fn default_true() -> bool {
    true
}

fn default_num_boards() -> usize {
    1
}

fn default_water_scale_pct() -> u16 {
    100
}

fn default_flow_tolerance_pct() -> u8 {
    35
}

fn default_currency_symbol() -> String {
    "$".to_string()
}

/// MQTT / Home Assistant Auto-Discovery configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MqttSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default)]
    pub use_tls: bool,
    #[serde(default)]
    pub tls_ca_pem: Option<String>,
    #[serde(default)]
    pub tls_insecure_skip_verify: bool,
    pub discovery_prefix: String,
    pub base_topic: String,
    pub client_id: String,
}

impl Default for MqttSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".to_string(),
            port: 1883,
            username: None,
            password: None,
            use_tls: false,
            tls_ca_pem: None,
            tls_insecure_skip_verify: false,
            discovery_prefix: "homeassistant".to_string(),
            base_topic: "sprinklrs".to_string(),
            client_id: "sprinklrs-pi".to_string(),
        }
    }
}

/// Physical GPIO sensor settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorSettings {
    pub rain_enabled: bool,
    pub rain_gpio_pin: u8,
    pub rain_active_low: bool,
    pub rain_debounce_ms: u64,
    pub soil_enabled: bool,
    pub soil_gpio_pin: u8,
    pub soil_active_low: bool,
    pub soil_debounce_ms: u64,
    pub flow_enabled: bool,
    pub flow_gpio_pin: u8,
    pub flow_pulses_per_liter: f64,
    pub leak_threshold_lpm: f64,
    pub burst_threshold_lpm: f64,
    /// Percentage deviation from a zone's `expected_flow_lpm` before raising a low/high flow anomaly.
    #[serde(default = "default_flow_tolerance_pct")]
    pub flow_anomaly_tolerance_pct: u8,
}

impl Default for SensorSettings {
    fn default() -> Self {
        Self {
            rain_enabled: false,
            rain_gpio_pin: 14,
            rain_active_low: true,
            rain_debounce_ms: 2000,
            soil_enabled: false,
            soil_gpio_pin: 15,
            soil_active_low: true,
            soil_debounce_ms: 5000,
            flow_enabled: false,
            flow_gpio_pin: 23,
            flow_pulses_per_liter: 450.0,
            leak_threshold_lpm: 0.5,
            burst_threshold_lpm: 60.0,
            flow_anomaly_tolerance_pct: 35,
        }
    }
}

/// Local-time watering blackout window (e.g. council daytime water restrictions 10:00–16:00).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlackoutWindow {
    pub enabled: bool,
    pub start_hour: u8,
    pub start_minute: u8,
    pub end_hour: u8,
    pub end_minute: u8,
}

impl Default for BlackoutWindow {
    fn default() -> Self {
        Self {
            enabled: false,
            start_hour: 10,
            start_minute: 0,
            end_hour: 16,
            end_minute: 0,
        }
    }
}

impl BlackoutWindow {
    /// Returns true if `minute_of_day` (`0..1440`) falls inside this active blackout window.
    /// Supports both daytime windows (e.g. `10:00..16:00`) and overnight windows (e.g. `22:00..05:00`).
    pub fn contains_minute(&self, minute_of_day: u16) -> bool {
        if !self.enabled {
            return false;
        }
        let start = (self.start_hour.min(23) as u16) * 60 + (self.start_minute.min(59) as u16);
        let end = (self.end_hour.min(23) as u16) * 60 + (self.end_minute.min(59) as u16);
        if start == end {
            return false;
        }
        if start < end {
            minute_of_day >= start && minute_of_day < end
        } else {
            minute_of_day >= start || minute_of_day < end
        }
    }

    pub fn label(&self) -> String {
        format!(
            "{:02}:{:02}–{:02}:{:02}",
            self.start_hour.min(23),
            self.start_minute.min(59),
            self.end_hour.min(23),
            self.end_minute.min(59),
        )
    }
}

/// TLS / HTTPS certificate mode for the embedded web server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TlsMode {
    #[default]
    SelfSigned,
    Custom,
}

/// HTTPS / TLS web server settings stored in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TlsSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub mode: TlsMode,
    /// Optional custom PEM-encoded certificate (or fullchain) when `mode == TlsMode::Custom`.
    #[serde(default)]
    pub custom_cert_pem: Option<String>,
    /// Optional custom PEM-encoded private key (PKCS#8, RSA, or EC) when `mode == TlsMode::Custom`.
    #[serde(default)]
    pub custom_key_pem: Option<String>,
}

/// Global controller settings stored in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSettings {
    /// Number of chained 8-station 74HC595 OSPi boards (1 = 8 stations .. 9 = 72 stations).
    #[serde(default = "default_num_boards")]
    pub num_boards: usize,
    /// Optional IANA timezone name (e.g. `"Australia/Sydney"`).
    /// When `None`, tracks the host OS system timezone automatically (DST-aware).
    #[serde(default)]
    pub timezone: Option<String>,
    /// Legacy flag kept for backwards compatibility; true when `timezone` is `None`.
    #[serde(default = "default_true")]
    pub use_system_timezone: bool,
    /// Fallback manual UTC offset in minutes if `use_system_timezone` is false and `timezone` is `None`.
    pub timezone_offset_mins: i32,
    pub default_quick_run_mins: u16,
    /// Global manual watering scale % (10..=200, default 100). Multiplies with ETo scale when weather is enabled.
    #[serde(default = "default_water_scale_pct")]
    pub manual_water_scale_pct: u16,
    /// Optional local-time watering restriction / blackout window.
    #[serde(default)]
    pub blackout: BlackoutWindow,
    /// Optional water tariff in local currency per kiloliter (1 kL = 1,000 L) for Analytics cost estimation.
    #[serde(default)]
    pub water_cost_per_kl: f64,
    #[serde(default = "default_currency_symbol")]
    pub currency_symbol: String,
    pub weather: WeatherPolicy,
    pub mqtt: MqttSettings,
    pub sensors: SensorSettings,
    #[serde(default)]
    pub tls: TlsSettings,
}

impl SystemSettings {
    /// Validates an optional IANA timezone name (`None` = Auto / System).
    pub fn validate_timezone(tz: Option<&str>) -> Result<Option<String>, String> {
        let Some(raw) = tz
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
        else {
            return Ok(None);
        };
        let parsed = TimeZone::get(raw).map_err(|_| format!("unknown IANA timezone `{raw}`"))?;
        Ok(Some(parsed.iana_name().unwrap_or(raw).to_string()))
    }

    /// Returns the active UTC offset in minutes at `ts`, respecting IANA DST rules or host OS timezone.
    pub fn effective_tz_offset_mins_at(&self, ts: Timestamp) -> i32 {
        if let Some(name) = self.timezone.as_deref() {
            if let Ok(tz) = TimeZone::get(name) {
                return tz.to_offset(ts).seconds() / 60;
            }
        }
        if self.use_system_timezone {
            TimeZone::system().to_offset(ts).seconds() / 60
        } else {
            self.timezone_offset_mins
        }
    }

    /// Converts `ts` into the controller's local civil `DateTime` (DST-aware).
    pub fn local_datetime_at(&self, ts: Timestamp) -> CivilDateTime {
        let offset_mins = self.effective_tz_offset_mins_at(ts);
        let offset = Offset::from_seconds(offset_mins * 60).unwrap_or(Offset::UTC);
        offset.to_datetime(ts)
    }

    /// Returns the active UTC offset in minutes right now.
    pub fn effective_tz_offset_mins(&self) -> i32 {
        self.effective_tz_offset_mins_at(Timestamp::now())
    }
}

impl Default for SystemSettings {
    fn default() -> Self {
        Self {
            num_boards: 1,
            timezone: None,
            use_system_timezone: true,
            timezone_offset_mins: 0,
            default_quick_run_mins: 10,
            manual_water_scale_pct: 100,
            blackout: BlackoutWindow::default(),
            water_cost_per_kl: 0.0,
            currency_symbol: "$".to_string(),
            weather: WeatherPolicy::default(),
            mqtt: MqttSettings::default(),
            sensors: SensorSettings::default(),
            tls: TlsSettings::default(),
        }
    }
}

/// Historical watering run record stored in SQLite `run_log`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunLogEntry {
    pub id: i64,
    pub zone_id: ZoneId,
    pub zone_name: String,
    pub started_at: Timestamp,
    pub ended_at: Timestamp,
    pub duration_secs: u32,
    pub flow_liters: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyAnalytics {
    pub date: String,
    pub total_duration_secs: u64,
    pub total_liters: f64,
    pub runs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneAnalytics {
    pub zone_id: ZoneId,
    pub zone_name: String,
    pub total_duration_secs: u64,
    pub total_liters: f64,
    pub runs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsSummary {
    pub days: u32,
    pub total_duration_secs: u64,
    pub total_liters: f64,
    pub total_runs: u64,
    pub daily: Vec<DailyAnalytics>,
    pub by_zone: Vec<ZoneAnalytics>,
    pub recent_runs: Vec<RunLogEntry>,
}

/// Lifecycle state of an item in the run queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueItemState {
    Pending,
    Running,
    Soaking,
}

/// Live snapshot of a single queued/active run item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueItemSnapshot {
    pub id: u64,
    pub zone_id: ZoneId,
    pub zone_name: String,
    pub group_id: u8,
    pub state: QueueItemState,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub soak_remaining_secs: u32,
    pub manual: bool,
    pub source: String,
}

/// Controller activity / diagnostic event stored in SQLite `event_log`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventLogEntry {
    pub id: i64,
    pub timestamp: Timestamp,
    pub level: String,
    pub category: String,
    pub message: String,
}

/// Full portable JSON backup of controller configuration (excludes admin credentials/sessions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigBackup {
    pub format_version: u32,
    pub exported_at: Timestamp,
    pub app_version: String,
    pub settings: SystemSettings,
    pub zones: Vec<ZoneConfig>,
    pub programs: Vec<Program>,
}

/// Persisted standby (paused) and rain-delay state so reboots never unexpectedly resume watering.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedRuntimeState {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub rain_delay_until: Option<Timestamp>,
}

/// Summary of the next upcoming scheduled program run (for Dashboard & MQTT).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NextScheduledRun {
    pub program_id: u32,
    pub program_name: String,
    pub date: Date,
    pub weekday: String,
    pub start_time_local: String,
    pub duration_secs: u32,
    pub skipped: bool,
    pub skip_reason: Option<String>,
    pub zones: Vec<ZoneId>,
}

/// Live snapshot of the controller exposed via REST, WebSocket, and MQTT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerSnapshot {
    pub timestamp: Timestamp,
    pub version: String,
    pub dry_run: bool,
    pub paused: bool,
    pub rain_delay_until: Option<Timestamp>,
    #[serde(default)]
    pub blackout_active: bool,
    pub active_zones: Vec<ZoneId>,
    pub queue: Vec<QueueItemSnapshot>,
    pub weather_scale_pct: u16,
    #[serde(default = "default_water_scale_pct")]
    pub manual_water_scale_pct: u16,
    pub weather_decision: WeatherDecision,
    #[serde(default)]
    pub past_rain_48h_mm: f64,
    #[serde(default)]
    pub next_scheduled_run: Option<NextScheduledRun>,
    #[serde(default)]
    pub rain_sensor_enabled: bool,
    pub rain_sensor_active: bool,
    #[serde(default)]
    pub soil_sensor_enabled: bool,
    pub soil_wet: bool,
    #[serde(default)]
    pub flow_sensor_enabled: bool,
    pub flow_rate_lpm: f64,
    #[serde(default)]
    pub flow_total_pulses: u64,
    pub leak_alarm: bool,
    pub last_safety_trip: Option<String>,
}

/// A single projected program run inside the 7-day preview.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledRunPreview {
    pub program_id: u32,
    pub program_name: String,
    pub start_time_local: String,
    pub start_minute_of_day: u16,
    pub total_duration_secs: u32,
    pub scaled_duration_secs: u32,
    pub skipped: bool,
    pub skip_reason: Option<String>,
    pub zones: Vec<ZoneId>,
}

/// One calendar day in the 7-day weather-adjusted schedule preview.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayPreview {
    pub date: Date,
    pub weekday: String,
    pub eto_mm: Option<f64>,
    pub rain_mm: Option<f64>,
    #[serde(default)]
    pub past_rain_48h_mm: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub temp_min_c: Option<f64>,
    pub wind_max_kph: Option<f64>,
    pub weather_decision: WeatherDecision,
    pub scale_pct: u16,
    pub runs: Vec<ScheduledRunPreview>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iana_timezone_handles_dst_and_validation() {
        assert_eq!(SystemSettings::validate_timezone(None).unwrap(), None);
        assert_eq!(
            SystemSettings::validate_timezone(Some("auto")).unwrap(),
            None
        );
        assert_eq!(
            SystemSettings::validate_timezone(Some("Australia/Sydney")).unwrap(),
            Some("Australia/Sydney".to_string())
        );
        assert!(SystemSettings::validate_timezone(Some("Mars/Olympus")).is_err());

        let settings = SystemSettings {
            timezone: Some("Australia/Sydney".to_string()),
            use_system_timezone: false,
            ..SystemSettings::default()
        };
        let summer: Timestamp = "2026-11-29T00:00:00Z".parse().unwrap();
        let winter: Timestamp = "2026-07-15T00:00:00Z".parse().unwrap();
        assert_eq!(settings.effective_tz_offset_mins_at(summer), 660); // AEDT UTC+11
        assert_eq!(settings.effective_tz_offset_mins_at(winter), 600); // AEST UTC+10
    }
}
