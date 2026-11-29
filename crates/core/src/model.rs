use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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

/// Configuration for a single irrigation zone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneConfig {
    pub id: ZoneId,
    pub name: String,
    pub enabled: bool,
    pub role: ZoneRole,
    /// Concurrency group ID: zones in the same group run sequentially; distinct groups may run concurrently.
    pub group_id: u8,
    /// Hard safety fuse: absolute maximum continuous runtime in seconds before forced shutoff.
    pub max_runtime_secs: u32,
    /// Optional master valve lead/lag offsets in seconds.
    pub master_on_offset_secs: i16,
    pub master_off_offset_secs: i16,
}

/// Recurrence cadence for a watering program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleCadence {
    /// Bitmask of days (Mon=bit 0 .. Sun=bit 6).
    Weekly {
        days_mask: u8,
    },
    /// Repeat every `interval_days` starting from an anchor date.
    Interval {
        interval_days: u16,
        anchor_ymd: String,
    },
    /// Odd or even calendar days.
    OddDays,
    EvenDays,
}

/// Trigger reference for a program's start time.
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

/// A scheduled irrigation program.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub cadence: ScheduleCadence,
    pub start: StartTrigger,
    pub cycle_soak: Option<CycleSoak>,
    /// Ordered list of (zone, base duration in seconds before weather scaling).
    pub steps: Vec<(ZoneId, u32)>,
}

/// Live snapshot of the controller exposed via REST, WebSocket, and MQTT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerSnapshot {
    pub timestamp: DateTime<Utc>,
    pub dry_run: bool,
    pub paused: bool,
    pub rain_delay_until: Option<DateTime<Utc>>,
    pub active_zones: Vec<ZoneId>,
    pub weather_scale_pct: u16,
}
