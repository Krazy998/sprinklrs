use std::time::Duration;

/// Configuration for a debounced digital rain or soil moisture sensor input.
#[derive(Debug, Clone)]
pub struct BinarySensorConfig {
    pub gpio_pin: u8,
    pub active_low: bool,
    pub debounce: Duration,
}

/// Configuration for an interrupt-driven pulse flow sensor (e.g., Hall-effect flow meter).
#[derive(Debug, Clone)]
pub struct FlowSensorConfig {
    pub gpio_pin: u8,
    /// Calibration constant: pulses per liter of water.
    pub pulses_per_liter: f64,
    /// Sustained flow rate (L/min) while all valves are closed that triggers a leak alarm.
    pub leak_threshold_lpm: f64,
    /// Flow rate (L/min) during an active run that triggers an immediate burst cutoff.
    pub burst_threshold_lpm: f64,
}

/// Snapshot of live hardware sensor readings.
#[derive(Debug, Clone, Copy, Default)]
pub struct SensorReadings {
    pub rain_detected: bool,
    pub soil_wet: bool,
    pub flow_rate_lpm: f64,
    pub total_pulses: u64,
}
