//! Home Assistant MQTT Auto-Discovery and LWT availability scaffold.
//!
//! Planned entity classes (see `docs/HOME_ASSISTANT.md`):
//! - `valve`: one per enabled irrigation zone
//! - `switch`: system pause / rain delay toggle
//! - `button`: emergency all-off, skip current zone, check for updates
//! - `number`: rain delay hours, manual quick-run duration
//! - `sensor`: weather ETo scale %, live flow rate (L/min), active zone remaining time
//! - `binary_sensor`: rain sensor, soil moisture, leak/burst alarm
//! - `update`: GitHub release auto-updater status & trigger

pub const DEFAULT_DISCOVERY_PREFIX: &str = "homeassistant";
pub const DEFAULT_BASE_TOPIC: &str = "sprinklrs";
