use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::model::ZoneId;

/// Safety violation that triggers an immediate zone or global shutoff.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SafetyTrip {
    #[error("zone {} exceeded hard max runtime fuse ({max_secs}s)", .zone.0)]
    MaxRuntimeExceeded { zone: ZoneId, max_secs: u32 },
    #[error("freeze guard active ({:.1}°C)", *.temp_c_tenths as f64 / 10.0)]
    FreezeGuard { temp_c_tenths: i16 },
    #[error("high wind guard active ({wind_kph} km/h)")]
    HighWindGuard { wind_kph: u16 },
    #[error(
        "flow burst detected ({:.1} L/min) — emergency shutoff",
        *.flow_lpm_tenths as f64 / 10.0
    )]
    FlowBurst { flow_lpm_tenths: u32 },
    #[error(
        "idle flow leak detected ({:.1} L/min while valves closed)",
        *.flow_lpm_tenths as f64 / 10.0
    )]
    FlowLeak { flow_lpm_tenths: u32 },
    #[error(
        "low flow anomaly on zone {}: measured {:.1} L/min vs expected {:.1} L/min (possible closed tap, clog, or solenoid fault)",
        .zone.0,
        *.actual_tenths as f64 / 10.0,
        *.expected_tenths as f64 / 10.0
    )]
    ZoneFlowLow {
        zone: ZoneId,
        expected_tenths: u32,
        actual_tenths: u32,
    },
    #[error(
        "high flow anomaly on zone {}: measured {:.1} L/min vs expected {:.1} L/min (possible broken sprinkler head or line leak)",
        .zone.0,
        *.actual_tenths as f64 / 10.0,
        *.expected_tenths as f64 / 10.0
    )]
    ZoneFlowHigh {
        zone: ZoneId,
        expected_tenths: u32,
        actual_tenths: u32,
    },
}

/// Enforces hard per-zone maximum continuous runtime fuses independent of schedule logic.
#[derive(Debug)]
pub struct RuntimeFuseGuard {
    active_since: HashMap<ZoneId, Instant>,
    max_runtime: HashMap<ZoneId, Duration>,
    default_max: Duration,
}

impl Default for RuntimeFuseGuard {
    fn default() -> Self {
        Self::new(Duration::from_secs(3600))
    }
}

impl RuntimeFuseGuard {
    pub fn new(default_max: Duration) -> Self {
        Self {
            active_since: HashMap::new(),
            max_runtime: HashMap::new(),
            default_max,
        }
    }

    pub fn set_zone_limit(&mut self, zone: ZoneId, max_runtime: Duration) {
        self.max_runtime.insert(zone, max_runtime);
    }

    pub fn clear_active(&mut self) {
        self.active_since.clear();
    }

    /// Synchronize active timestamps with the currently energized zones.
    pub fn observe_active(&mut self, active_zones: &[ZoneId], now: Instant) {
        self.active_since.retain(|z, _| active_zones.contains(z));
        for &z in active_zones {
            self.active_since.entry(z).or_insert(now);
        }
    }

    /// Returns any zones that have breached their hard runtime fuse.
    pub fn check_trips(&self, now: Instant) -> Vec<SafetyTrip> {
        let mut trips = Vec::new();
        for (&zone, &started_at) in &self.active_since {
            let limit = self
                .max_runtime
                .get(&zone)
                .copied()
                .unwrap_or(self.default_max);
            if now.saturating_duration_since(started_at) >= limit {
                trips.push(SafetyTrip::MaxRuntimeExceeded {
                    zone,
                    max_secs: limit.as_secs() as u32,
                });
            }
        }
        trips
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuse_trips_after_max_runtime() {
        let mut guard = RuntimeFuseGuard::new(Duration::from_secs(60));
        let z1 = ZoneId(1);
        guard.set_zone_limit(z1, Duration::from_secs(30));

        let t0 = Instant::now();
        guard.observe_active(&[z1], t0);
        assert!(guard.check_trips(t0 + Duration::from_secs(29)).is_empty());

        let trips = guard.check_trips(t0 + Duration::from_secs(30));
        assert_eq!(
            trips,
            vec![SafetyTrip::MaxRuntimeExceeded {
                zone: z1,
                max_secs: 30,
            }]
        );
    }
}
