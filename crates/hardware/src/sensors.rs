use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sprinklrs_core::model::SensorSettings;
use sprinklrs_core::scheduler::SensorInputs;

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

impl From<SensorReadings> for SensorInputs {
    fn from(r: SensorReadings) -> Self {
        Self {
            rain_detected: r.rain_detected,
            soil_wet: r.soil_wet,
            flow_rate_lpm: r.flow_rate_lpm,
        }
    }
}

/// Pure-Rust debouncer for noisy digital rain/soil contacts.
#[derive(Debug, Clone)]
pub struct DebouncedBinarySensor {
    debounce: Duration,
    stable_state: bool,
    pending_state: Option<(bool, Instant)>,
}

impl DebouncedBinarySensor {
    pub fn new(debounce: Duration) -> Self {
        Self {
            debounce,
            stable_state: false,
            pending_state: None,
        }
    }

    /// Feeds a raw boolean sample (`true` = active/wet/raining) at monotonic time `now`
    /// and returns the debounced state.
    pub fn update(&mut self, raw_active: bool, now: Instant) -> bool {
        if raw_active == self.stable_state {
            self.pending_state = None;
            return self.stable_state;
        }

        match self.pending_state {
            Some((pending, since)) if pending == raw_active => {
                if now.saturating_duration_since(since) >= self.debounce {
                    self.stable_state = raw_active;
                    self.pending_state = None;
                }
            }
            _ => {
                if self.debounce.is_zero() {
                    self.stable_state = raw_active;
                    self.pending_state = None;
                } else {
                    self.pending_state = Some((raw_active, now));
                }
            }
        }
        self.stable_state
    }

    pub fn state(&self) -> bool {
        self.stable_state
    }
}

/// Lock-free atomic pulse counter and rolling flow-rate estimator for Hall-effect flow meters.
#[derive(Debug)]
pub struct PulseFlowTracker {
    pulses: Arc<AtomicU64>,
    pulses_per_liter: f64,
    last_pulses: u64,
    last_sample: Instant,
    last_rate_lpm: f64,
}

impl PulseFlowTracker {
    pub fn new(pulses_per_liter: f64) -> Self {
        Self {
            pulses: Arc::new(AtomicU64::new(0)),
            pulses_per_liter: pulses_per_liter.max(1.0),
            last_pulses: 0,
            last_sample: Instant::now(),
            last_rate_lpm: 0.0,
        }
    }

    /// Returns a clone of the atomic counter suitable for a GPIO rising-edge interrupt callback.
    pub fn pulse_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.pulses)
    }

    /// Records `count` pulses (used by interrupt handler or simulator).
    pub fn add_pulses(&self, count: u64) {
        self.pulses.fetch_add(count, Ordering::Relaxed);
    }

    pub fn total_pulses(&self) -> u64 {
        self.pulses.load(Ordering::Relaxed)
    }

    /// Samples the pulse delta since the previous call and computes instantaneous flow rate in L/min.
    pub fn sample_lpm(&mut self, now: Instant) -> f64 {
        let current = self.pulses.load(Ordering::Relaxed);
        let dt_secs = now
            .saturating_duration_since(self.last_sample)
            .as_secs_f64();
        if dt_secs <= 0.05 {
            return self.last_rate_lpm;
        }
        let delta = current.saturating_sub(self.last_pulses) as f64;
        let liters = delta / self.pulses_per_liter;
        let lpm = (liters / dt_secs) * 60.0;
        self.last_pulses = current;
        self.last_sample = now;
        self.last_rate_lpm = (lpm * 100.0).round() / 100.0;
        self.last_rate_lpm
    }
}

/// Unified sensor reader supporting both Dry-Run simulation and Linux Raspberry Pi GPIO.
pub trait SensorDriver: Send {
    fn poll(&mut self, now: Instant) -> SensorReadings;
    fn inject_simulated(&mut self, _rain: bool, _soil_wet: bool, _flow_lpm: f64) {}
}

/// Dry-Run simulator sensor driver allowing manual/API injection of rain, soil, and flow anomalies.
#[derive(Debug, Default)]
pub struct SimulatedSensors {
    rain_detected: bool,
    soil_wet: bool,
    flow_rate_lpm: f64,
    total_pulses: u64,
}

impl SimulatedSensors {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SensorDriver for SimulatedSensors {
    fn poll(&mut self, _now: Instant) -> SensorReadings {
        if self.flow_rate_lpm > 0.0 {
            self.total_pulses = self
                .total_pulses
                .saturating_add((self.flow_rate_lpm * 7.5).round() as u64);
        }
        SensorReadings {
            rain_detected: self.rain_detected,
            soil_wet: self.soil_wet,
            flow_rate_lpm: self.flow_rate_lpm,
            total_pulses: self.total_pulses,
        }
    }

    fn inject_simulated(&mut self, rain: bool, soil_wet: bool, flow_lpm: f64) {
        self.rain_detected = rain;
        self.soil_wet = soil_wet;
        self.flow_rate_lpm = flow_lpm.max(0.0);
    }
}

#[cfg(target_os = "linux")]
mod linux_sensors {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use rppal::gpio::{Gpio, InputPin, Level, Trigger};
    use tracing::{info, warn};

    use super::{DebouncedBinarySensor, PulseFlowTracker, SensorDriver, SensorReadings};
    use sprinklrs_core::model::SensorSettings;

    /// Raspberry Pi GPIO sensor driver with debounced rain/soil inputs and interrupt-driven pulse flow meter.
    pub struct PiSensors {
        rain_pin: Option<(InputPin, bool, DebouncedBinarySensor)>,
        soil_pin: Option<(InputPin, bool, DebouncedBinarySensor)>,
        _flow_pin: Option<InputPin>,
        flow_tracker: Option<PulseFlowTracker>,
    }

    impl PiSensors {
        pub fn new(cfg: &SensorSettings) -> Result<Self, String> {
            let gpio = Gpio::new().map_err(|e| e.to_string())?;

            let rain_pin = if cfg.rain_enabled {
                let pin = gpio
                    .get(cfg.rain_gpio_pin)
                    .map_err(|e| e.to_string())?
                    .into_input_pullup();
                info!(pin = cfg.rain_gpio_pin, "initialized rain GPIO sensor");
                Some((
                    pin,
                    cfg.rain_active_low,
                    DebouncedBinarySensor::new(Duration::from_millis(cfg.rain_debounce_ms)),
                ))
            } else {
                None
            };

            let soil_pin = if cfg.soil_enabled {
                let pin = gpio
                    .get(cfg.soil_gpio_pin)
                    .map_err(|e| e.to_string())?
                    .into_input_pullup();
                info!(pin = cfg.soil_gpio_pin, "initialized soil GPIO sensor");
                Some((
                    pin,
                    cfg.soil_active_low,
                    DebouncedBinarySensor::new(Duration::from_millis(cfg.soil_debounce_ms)),
                ))
            } else {
                None
            };

            let (flow_pin, flow_tracker) = if cfg.flow_enabled {
                let mut pin = gpio
                    .get(cfg.flow_gpio_pin)
                    .map_err(|e| e.to_string())?
                    .into_input_pullup();
                let tracker = PulseFlowTracker::new(cfg.flow_pulses_per_liter);
                let counter = tracker.pulse_counter();
                // 1 ms debounce filters contact/EMI glitches while supporting pulse rates up to ~500 Hz.
                if let Err(err) = pin.set_async_interrupt(
                    Trigger::RisingEdge,
                    Some(Duration::from_millis(1)),
                    move |_| {
                        counter.fetch_add(1, Ordering::Relaxed);
                    },
                ) {
                    warn!(%err, pin = cfg.flow_gpio_pin, "failed to attach flow sensor interrupt");
                } else {
                    info!(
                        pin = cfg.flow_gpio_pin,
                        ppl = cfg.flow_pulses_per_liter,
                        debounce_ms = 1,
                        "initialized interrupt-driven pulse flow sensor"
                    );
                }
                (Some(pin), Some(tracker))
            } else {
                (None, None)
            };

            Ok(Self {
                rain_pin,
                soil_pin,
                _flow_pin: flow_pin,
                flow_tracker,
            })
        }
    }

    impl SensorDriver for PiSensors {
        fn poll(&mut self, now: Instant) -> SensorReadings {
            let rain_detected = self
                .rain_pin
                .as_mut()
                .map(|(pin, active_low, deb)| {
                    let raw = match pin.read() {
                        Level::Low => *active_low,
                        Level::High => !*active_low,
                    };
                    deb.update(raw, now)
                })
                .unwrap_or(false);

            let soil_wet = self
                .soil_pin
                .as_mut()
                .map(|(pin, active_low, deb)| {
                    let raw = match pin.read() {
                        Level::Low => *active_low,
                        Level::High => !*active_low,
                    };
                    deb.update(raw, now)
                })
                .unwrap_or(false);

            let (flow_rate_lpm, total_pulses) = self
                .flow_tracker
                .as_mut()
                .map(|t| (t.sample_lpm(now), t.total_pulses()))
                .unwrap_or((0.0, 0));

            SensorReadings {
                rain_detected,
                soil_wet,
                flow_rate_lpm,
                total_pulses,
            }
        }
    }
}

/// Builds either the Dry-Run simulated sensors or live Raspberry Pi GPIO sensors.
pub fn build_sensor_driver(dry_run: bool, cfg: &SensorSettings) -> Box<dyn SensorDriver> {
    if dry_run || (!cfg.rain_enabled && !cfg.soil_enabled && !cfg.flow_enabled) {
        return Box::new(SimulatedSensors::new());
    }

    #[cfg(target_os = "linux")]
    {
        match linux_sensors::PiSensors::new(cfg) {
            Ok(drv) => Box::new(drv),
            Err(err) => {
                tracing::warn!(%err, "GPIO sensors unavailable; falling back to simulated sensors");
                Box::new(SimulatedSensors::new())
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        Box::new(SimulatedSensors::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_rejects_short_glitches_and_accepts_sustained_signal() {
        let mut deb = DebouncedBinarySensor::new(Duration::from_millis(500));
        let t0 = Instant::now();

        assert!(!deb.update(true, t0));
        // Glitch drops back to false after 200ms
        assert!(!deb.update(false, t0 + Duration::from_millis(200)));
        // Sustained true for >= 500ms transitions state
        assert!(!deb.update(true, t0 + Duration::from_millis(300)));
        assert!(!deb.update(true, t0 + Duration::from_millis(700)));
        assert!(deb.update(true, t0 + Duration::from_millis(800)));
    }

    #[test]
    fn pulse_flow_tracker_computes_liters_per_minute() {
        let mut tracker = PulseFlowTracker::new(450.0);
        let t0 = tracker.last_sample;
        // 450 pulses = 1 liter in 6 seconds => 10.0 L/min
        tracker.add_pulses(450);
        let lpm = tracker.sample_lpm(t0 + Duration::from_secs(6));
        assert!((lpm - 10.0).abs() < 0.05, "expected ~10.0 L/min, got {lpm}");
    }
}
