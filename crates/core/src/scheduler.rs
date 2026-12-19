use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use tracing::warn;

use crate::model::{
    BlackoutWindow, ControllerSnapshot, CycleSoak, DayPreview, NextScheduledRun, Program,
    ProgramStep, QueueItemSnapshot, QueueItemState, RunLogEntry, ScheduleCadence,
    ScheduledRunPreview, StartTrigger, SystemSettings, ZoneConfig, ZoneId, ZoneRole,
};
use crate::safety::{RuntimeFuseGuard, SafetyTrip};
use crate::solar::sunrise_sunset_local_minutes;
use crate::weather::{
    evaluate_weather, WeatherDayForecast, WeatherDecision, WeatherObservation, WeatherPolicy,
    WeatherSnapshot,
};

/// Internal queue item supporting sequential/concurrent groups and cycle-and-soak.
#[derive(Debug, Clone)]
struct ActiveQueueItem {
    id: u64,
    zone_id: ZoneId,
    group_id: u8,
    state: QueueItemState,
    total_secs: u32,
    remaining_secs: u32,
    elapsed_in_cycle_secs: u32,
    soak_remaining_secs: u32,
    master_lead_remaining_secs: u32,
    cycle_soak: Option<CycleSoak>,
    manual: bool,
    source: String,
    started_at: Option<Timestamp>,
    accumulated_run_secs: u32,
    accumulated_liters: f64,
    flow_anomaly_streak_secs: u32,
    flow_anomaly_reported: bool,
}

/// Output produced by a single 1-second tick of `IrrigationEngine`.
#[derive(Debug, Default)]
pub struct TickOutcome {
    /// Physical zones (including master valve / pump start) that MUST be energized right now.
    pub desired_active_zones: Vec<ZoneId>,
    /// Newly completed (or stopped) zone runs ready to persist into `run_log`.
    pub completed_runs: Vec<RunLogEntry>,
    /// Safety trips triggered on this tick (if any).
    pub safety_trips: Vec<SafetyTrip>,
    /// Notable controller events `(level, category, message)` to record in `event_log`.
    pub events: Vec<(String, String, String)>,
}

/// Sensor inputs fed into each tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct SensorInputs {
    pub rain_detected: bool,
    pub soil_wet: bool,
    pub flow_rate_lpm: f64,
}

/// Seconds to ignore residual pipe drain / valve closing / turbine spin-down after all valves close.
const POST_SHUTOFF_FLOW_SETTLE_SECS: u32 = 15;
/// Consecutive seconds of idle flow >= leak_threshold_lpm (after settle) required to raise FlowLeak.
const IDLE_LEAK_SUSTAINED_SECS: u32 = 10;
/// Consecutive seconds of active flow >= burst_threshold_lpm required to trigger FlowBurst shutoff.
const BURST_SUSTAINED_SECS: u32 = 5;

/// Core deterministic irrigation controller state machine.
pub struct IrrigationEngine {
    zones: HashMap<ZoneId, ZoneConfig>,
    programs: Vec<Program>,
    settings: SystemSettings,
    queue: Vec<ActiveQueueItem>,
    next_item_id: u64,
    paused: bool,
    rain_delay_until: Option<Timestamp>,
    /// Tracks `(program_id, local_date, trigger_minute)` to prevent duplicate triggers in the same minute.
    triggered_marks: HashSet<(u32, Date, u16)>,
    fuse_guard: RuntimeFuseGuard,
    master_post_lag_secs: u32,
    flow_settle_remaining_secs: u32,
    idle_leak_streak_secs: u32,
    flow_burst_streak_secs: u32,
    last_weather_decision: WeatherDecision,
    last_weather_snapshot: Option<WeatherSnapshot>,
    last_sensors: SensorInputs,
    leak_alarm: bool,
    last_safety_trip: Option<String>,
}

impl IrrigationEngine {
    pub fn new(zones: Vec<ZoneConfig>, programs: Vec<Program>, settings: SystemSettings) -> Self {
        let mut engine = Self {
            zones: HashMap::new(),
            programs,
            settings,
            queue: Vec::new(),
            next_item_id: 1,
            paused: false,
            rain_delay_until: None,
            triggered_marks: HashSet::new(),
            fuse_guard: RuntimeFuseGuard::new(Duration::from_secs(3600)),
            master_post_lag_secs: 0,
            flow_settle_remaining_secs: 0,
            idle_leak_streak_secs: 0,
            flow_burst_streak_secs: 0,
            last_weather_decision: WeatherDecision::default(),
            last_weather_snapshot: None,
            last_sensors: SensorInputs::default(),
            leak_alarm: false,
            last_safety_trip: None,
        };
        engine.set_zones(zones);
        engine
    }

    pub fn set_zones(&mut self, zones: Vec<ZoneConfig>) {
        self.zones.clear();
        for z in zones {
            self.fuse_guard
                .set_zone_limit(z.id, Duration::from_secs(z.max_runtime_secs.max(1) as u64));
            self.zones.insert(z.id, z);
        }
    }

    pub fn set_programs(&mut self, programs: Vec<Program>) {
        self.programs = programs;
    }

    pub fn set_settings(&mut self, settings: SystemSettings) {
        self.settings = settings;
    }

    pub fn settings(&self) -> &SystemSettings {
        &self.settings
    }

    pub fn set_weather_snapshot(&mut self, snap: Option<WeatherSnapshot>) {
        if let Some(ref s) = snap {
            self.last_weather_decision = s.today_decision;
        }
        self.last_weather_snapshot = snap;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self) {
        if !self.paused
            && self
                .queue
                .iter()
                .any(|i| i.state == QueueItemState::Running)
        {
            self.flow_settle_remaining_secs = POST_SHUTOFF_FLOW_SETTLE_SECS;
            self.idle_leak_streak_secs = 0;
        }
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn set_rain_delay(&mut self, until: Option<Timestamp>) {
        self.rain_delay_until = until;
    }

    pub fn rain_delay_until(&self) -> Option<Timestamp> {
        self.rain_delay_until
    }

    pub fn clear_safety_alarms(&mut self) {
        self.leak_alarm = false;
        self.last_safety_trip = None;
        self.idle_leak_streak_secs = 0;
        self.flow_burst_streak_secs = 0;
    }

    /// Queues a manual quick-run for a zone (bypasses rain delay and weather skip).
    pub fn enqueue_manual(&mut self, zone_id: ZoneId, duration_secs: u32) -> Option<u64> {
        let z = self.zones.get(&zone_id)?;
        if !z.enabled || duration_secs == 0 || z.role != ZoneRole::Standard {
            return None;
        }
        let capped = duration_secs.min(z.max_runtime_secs.max(1));
        let lead = if z.master_on_offset_secs < 0 {
            z.master_on_offset_secs.unsigned_abs() as u32
        } else {
            0
        };
        let id = self.next_item_id;
        self.next_item_id += 1;
        self.queue.push(ActiveQueueItem {
            id,
            zone_id,
            group_id: z.group_id,
            state: QueueItemState::Pending,
            total_secs: capped,
            remaining_secs: capped,
            elapsed_in_cycle_secs: 0,
            soak_remaining_secs: 0,
            master_lead_remaining_secs: lead,
            cycle_soak: None,
            manual: true,
            source: "manual".to_string(),
            started_at: None,
            accumulated_run_secs: 0,
            accumulated_liters: 0.0,
            flow_anomaly_streak_secs: 0,
            flow_anomaly_reported: false,
        });
        Some(id)
    }

    /// Queues a custom one-shot multi-zone sequence without creating a saved program.
    pub fn enqueue_run_once(&mut self, steps: &[ProgramStep]) -> usize {
        self.enqueue_manual_steps(steps, "manual:run-once")
    }

    /// Queues a 1-click yard walk-test across every enabled standard zone in ascending ID order.
    pub fn enqueue_walk_test(&mut self, duration_secs: u32) -> usize {
        let mut zone_ids: Vec<ZoneId> = self
            .zones
            .values()
            .filter(|z| z.enabled && z.role == ZoneRole::Standard)
            .map(|z| z.id)
            .collect();
        zone_ids.sort();
        let dur = duration_secs.clamp(30, 600);
        let steps: Vec<ProgramStep> = zone_ids
            .into_iter()
            .map(|zone_id| ProgramStep {
                zone_id,
                duration_secs: dur,
            })
            .collect();
        self.enqueue_manual_steps(&steps, "manual:walk-test")
    }

    fn enqueue_manual_steps(&mut self, steps: &[ProgramStep], source: &str) -> usize {
        let mut added = 0;
        for step in steps {
            let Some(z) = self.zones.get(&step.zone_id).cloned() else {
                continue;
            };
            if !z.enabled || z.role != ZoneRole::Standard || step.duration_secs == 0 {
                continue;
            }
            let capped = step.duration_secs.min(z.max_runtime_secs.max(1));
            let lead = if z.master_on_offset_secs < 0 {
                z.master_on_offset_secs.unsigned_abs() as u32
            } else {
                0
            };
            let id = self.next_item_id;
            self.next_item_id += 1;
            self.queue.push(ActiveQueueItem {
                id,
                zone_id: z.id,
                group_id: z.group_id,
                state: QueueItemState::Pending,
                total_secs: capped,
                remaining_secs: capped,
                elapsed_in_cycle_secs: 0,
                soak_remaining_secs: 0,
                master_lead_remaining_secs: lead,
                cycle_soak: None,
                manual: true,
                source: source.to_string(),
                started_at: None,
                accumulated_run_secs: 0,
                accumulated_liters: 0.0,
                flow_anomaly_streak_secs: 0,
                flow_anomaly_reported: false,
            });
            added += 1;
        }
        added
    }

    /// Manually queues all steps of a program immediately.
    pub fn trigger_program_now(
        &mut self,
        program_id: u32,
        weather_scale_pct: u16,
    ) -> Option<usize> {
        let program = self.programs.iter().find(|p| p.id == program_id)?.clone();
        Some(self.enqueue_program(&program, weather_scale_pct, true))
    }

    fn enqueue_program(&mut self, program: &Program, scale_pct: u16, manual: bool) -> usize {
        let manual_scale = self.settings.manual_water_scale_pct.clamp(10, 200);
        let weather_enabled = self.settings.weather.enabled;
        let mut added = 0;
        for step in &program.steps {
            let Some(z) = self.zones.get(&step.zone_id).cloned() else {
                continue;
            };
            if !z.enabled || z.role != ZoneRole::Standard || step.duration_secs == 0 {
                continue;
            }
            let effective_scale = if manual {
                100
            } else {
                combined_water_scale(
                    scale_pct,
                    manual_scale,
                    weather_enabled && program.use_weather && !z.ignore_weather,
                )
            };
            let scaled_secs = ((step.duration_secs as u64 * effective_scale as u64) / 100) as u32;
            if scaled_secs == 0 {
                continue;
            }
            let capped = scaled_secs.min(z.max_runtime_secs.max(1));
            let lead = if z.master_on_offset_secs < 0 {
                z.master_on_offset_secs.unsigned_abs() as u32
            } else {
                0
            };
            let id = self.next_item_id;
            self.next_item_id += 1;
            self.queue.push(ActiveQueueItem {
                id,
                zone_id: z.id,
                group_id: z.group_id,
                state: QueueItemState::Pending,
                total_secs: capped,
                remaining_secs: capped,
                elapsed_in_cycle_secs: 0,
                soak_remaining_secs: 0,
                master_lead_remaining_secs: lead,
                cycle_soak: program.cycle_soak,
                manual,
                source: if manual {
                    format!("manual:{}", program.name)
                } else {
                    format!("program:{}", program.name)
                },
                started_at: None,
                accumulated_run_secs: 0,
                accumulated_liters: 0.0,
                flow_anomaly_streak_secs: 0,
                flow_anomaly_reported: false,
            });
            added += 1;
        }
        added
    }

    /// Stops a specific zone if currently queued/running, returning its completed run log if it ran.
    pub fn stop_zone(&mut self, zone_id: ZoneId, now: Timestamp) -> Vec<RunLogEntry> {
        let mut logs = Vec::new();
        let mut kept = Vec::with_capacity(self.queue.len());
        let mut stopped_running = false;
        let zones = &self.zones;
        for item in self.queue.drain(..) {
            if item.zone_id == zone_id {
                if item.state == QueueItemState::Running {
                    stopped_running = true;
                }
                if let Some(log) = finalize_log(zones, &item, now) {
                    logs.push(log);
                }
            } else {
                kept.push(item);
            }
        }
        self.queue = kept;
        if stopped_running {
            self.flow_settle_remaining_secs = POST_SHUTOFF_FLOW_SETTLE_SECS;
            self.idle_leak_streak_secs = 0;
        }
        logs
    }

    /// Skips the first running (or pending) queue item.
    pub fn skip_current(&mut self, now: Timestamp) -> Option<RunLogEntry> {
        let idx = self
            .queue
            .iter()
            .position(|i| i.state == QueueItemState::Running)
            .or_else(|| (!self.queue.is_empty()).then_some(0))?;
        let removed = self.queue.remove(idx);
        if removed.state == QueueItemState::Running {
            self.flow_settle_remaining_secs = POST_SHUTOFF_FLOW_SETTLE_SECS;
            self.idle_leak_streak_secs = 0;
        }
        finalize_log(&self.zones, &removed, now)
    }

    /// Clears the entire queue and de-energizes all valves immediately (emergency stop).
    pub fn emergency_stop_all(&mut self, now: Timestamp) -> Vec<RunLogEntry> {
        let mut logs = Vec::new();
        let mut had_running = self.master_post_lag_secs > 0;
        let zones = &self.zones;
        for item in self.queue.drain(..) {
            if item.state == QueueItemState::Running {
                had_running = true;
            }
            if let Some(log) = finalize_log(zones, &item, now) {
                logs.push(log);
            }
        }
        self.master_post_lag_secs = 0;
        self.fuse_guard.clear_active();
        if had_running {
            self.flow_settle_remaining_secs = POST_SHUTOFF_FLOW_SETTLE_SECS;
            self.idle_leak_streak_secs = 0;
        }
        logs
    }

    fn master_valve_ids(&self) -> Vec<ZoneId> {
        self.zones
            .values()
            .filter(|z| z.enabled && matches!(z.role, ZoneRole::MasterValve | ZoneRole::PumpStart))
            .map(|z| z.id)
            .collect()
    }

    /// Advances the entire irrigation controller by `dt_secs` (typically 1 second).
    pub fn tick(
        &mut self,
        now_utc: Timestamp,
        now_mono: Instant,
        weather: WeatherDecision,
        sensors: SensorInputs,
        dt_secs: u32,
    ) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        let sensors = SensorInputs {
            rain_detected: self.settings.sensors.rain_enabled && sensors.rain_detected,
            soil_wet: self.settings.sensors.soil_enabled && sensors.soil_wet,
            flow_rate_lpm: if self.settings.sensors.flow_enabled {
                sensors.flow_rate_lpm
            } else {
                0.0
            },
        };
        self.last_weather_decision = weather;
        self.last_sensors = sensors;

        // 1. Check scheduled program triggers
        self.check_program_triggers(now_utc, weather, sensors, &mut outcome.events);

        // 2. If rain/soil sensor activates or rain delay is active, cancel non-manual items
        //    whose zone does not ignore the rain sensor.
        let rain_delay_active = matches!(self.rain_delay_until, Some(u) if now_utc < u);
        if rain_delay_active || sensors.rain_detected || sensors.soil_wet {
            let mut kept = Vec::with_capacity(self.queue.len());
            let zones = &self.zones;
            for item in self.queue.drain(..) {
                let ignore_sensor = zones
                    .get(&item.zone_id)
                    .map(|z| z.ignore_rain_sensor)
                    .unwrap_or(false);
                if !item.manual && (rain_delay_active || !ignore_sensor) {
                    if let Some(log) = finalize_log(zones, &item, now_utc) {
                        outcome.completed_runs.push(log);
                    }
                } else {
                    kept.push(item);
                }
            }
            self.queue = kept;
        }

        // 3. Flow sensor burst / idle-leak check (with post-shutoff hydraulic settle & sustained timers)
        if self.settings.sensors.flow_enabled {
            let any_running = !self.paused
                && self
                    .queue
                    .iter()
                    .any(|i| i.state == QueueItemState::Running);
            let any_valve_open = any_running || (!self.paused && self.master_post_lag_secs > 0);

            if any_valve_open {
                // Keep arming the post-shutoff settling grace period while any valve is open.
                self.flow_settle_remaining_secs = POST_SHUTOFF_FLOW_SETTLE_SECS;
                self.idle_leak_streak_secs = 0;

                if self.settings.sensors.burst_threshold_lpm > 0.0
                    && sensors.flow_rate_lpm >= self.settings.sensors.burst_threshold_lpm
                {
                    self.flow_burst_streak_secs =
                        self.flow_burst_streak_secs.saturating_add(dt_secs);
                    if self.flow_burst_streak_secs >= BURST_SUSTAINED_SECS {
                        let trip = SafetyTrip::FlowBurst {
                            flow_lpm_tenths: (sensors.flow_rate_lpm * 10.0).round() as u32,
                        };
                        warn!(%trip, "sustained flow burst detected — triggering emergency all-off");
                        self.leak_alarm = true;
                        self.last_safety_trip = Some(trip.to_string());
                        self.flow_burst_streak_secs = 0;
                        outcome.safety_trips.push(trip);
                        outcome
                            .completed_runs
                            .extend(self.emergency_stop_all(now_utc));
                        return outcome;
                    }
                } else {
                    self.flow_burst_streak_secs = 0;
                }
            } else {
                self.flow_burst_streak_secs = 0;
                if self.flow_settle_remaining_secs > 0 {
                    // Allow closing diaphragm solenoids and flow meter impellers to settle.
                    self.flow_settle_remaining_secs =
                        self.flow_settle_remaining_secs.saturating_sub(dt_secs);
                    self.idle_leak_streak_secs = 0;
                } else if self.settings.sensors.leak_threshold_lpm > 0.0
                    && sensors.flow_rate_lpm >= self.settings.sensors.leak_threshold_lpm
                {
                    self.idle_leak_streak_secs = self.idle_leak_streak_secs.saturating_add(dt_secs);
                    if self.idle_leak_streak_secs >= IDLE_LEAK_SUSTAINED_SECS && !self.leak_alarm {
                        let trip = SafetyTrip::FlowLeak {
                            flow_lpm_tenths: (sensors.flow_rate_lpm * 10.0).round() as u32,
                        };
                        warn!(%trip, "sustained idle flow leak detected while all valves closed");
                        self.leak_alarm = true;
                        self.last_safety_trip = Some(trip.to_string());
                        outcome.safety_trips.push(trip);
                    }
                } else {
                    self.idle_leak_streak_secs = 0;
                }
            }
        } else {
            self.flow_burst_streak_secs = 0;
            self.idle_leak_streak_secs = 0;
        }

        // 4. If paused, keep queue intact but de-energize all valves
        if self.paused {
            self.fuse_guard.observe_active(&[], now_mono);
            return outcome;
        }

        // 5. Advance soaking timers first
        for item in &mut self.queue {
            if item.state == QueueItemState::Soaking {
                item.soak_remaining_secs = item.soak_remaining_secs.saturating_sub(dt_secs);
                if item.soak_remaining_secs == 0 {
                    item.state = QueueItemState::Pending;
                }
            }
        }

        // 6. Ensure at most one Running item per concurrency `group_id`
        let mut active_groups: HashSet<u8> = self
            .queue
            .iter()
            .filter(|i| i.state == QueueItemState::Running)
            .map(|i| i.group_id)
            .collect();

        for item in &mut self.queue {
            if item.state == QueueItemState::Pending && !active_groups.contains(&item.group_id) {
                item.state = QueueItemState::Running;
                if item.started_at.is_none() {
                    item.started_at = Some(now_utc);
                }
                active_groups.insert(item.group_id);
            }
        }

        // 7. Advance running items (accounting for master lead, cycle-and-soak, flow accumulation)
        let running_count = self
            .queue
            .iter()
            .filter(|i| i.state == QueueItemState::Running && i.master_lead_remaining_secs == 0)
            .count()
            .max(1) as f64;
        let liters_per_running_zone =
            (sensors.flow_rate_lpm / 60.0) * (dt_secs as f64) / running_count;

        let mut completed_indices = Vec::new();
        let mut max_post_lag: u32 = 0;

        for (idx, item) in self.queue.iter_mut().enumerate() {
            if item.state != QueueItemState::Running {
                continue;
            }
            if item.master_lead_remaining_secs > 0 {
                item.master_lead_remaining_secs =
                    item.master_lead_remaining_secs.saturating_sub(dt_secs);
                continue;
            }

            let step_dt = dt_secs.min(item.remaining_secs);
            item.remaining_secs = item.remaining_secs.saturating_sub(step_dt);
            item.accumulated_run_secs = item.accumulated_run_secs.saturating_add(step_dt);
            item.elapsed_in_cycle_secs = item.elapsed_in_cycle_secs.saturating_add(step_dt);
            item.accumulated_liters += liters_per_running_zone;

            if item.remaining_secs == 0 {
                completed_indices.push(idx);
                if let Some(z) = self.zones.get(&item.zone_id) {
                    if z.master_off_offset_secs > 0 {
                        max_post_lag = max_post_lag.max(z.master_off_offset_secs as u32);
                    }
                }
            } else if let Some(cs) = item.cycle_soak {
                if cs.cycle_secs > 0 && item.elapsed_in_cycle_secs >= cs.cycle_secs {
                    item.elapsed_in_cycle_secs = 0;
                    if cs.soak_secs > 0 {
                        item.state = QueueItemState::Soaking;
                        item.soak_remaining_secs = cs.soak_secs;
                    }
                }
            }
        }

        for idx in completed_indices.into_iter().rev() {
            let finished = self.queue.remove(idx);
            if let Some(log) = finalize_log(&self.zones, &finished, now_utc) {
                outcome.completed_runs.push(log);
            }
        }

        // 7b. Per-zone expected flow anomaly detection (only when a single standard zone is flowing)
        if self.settings.sensors.flow_enabled {
            let single_running_idx: Option<usize> = {
                let mut iter = self
                    .queue
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| {
                        i.state == QueueItemState::Running && i.master_lead_remaining_secs == 0
                    })
                    .map(|(idx, _)| idx);
                match (iter.next(), iter.next()) {
                    (Some(idx), None) => Some(idx),
                    _ => None,
                }
            };

            if let Some(idx) = single_running_idx {
                let tol = (self
                    .settings
                    .sensors
                    .flow_anomaly_tolerance_pct
                    .clamp(5, 90) as f64)
                    / 100.0;
                let item = &mut self.queue[idx];
                if item.accumulated_run_secs >= 15 && !item.flow_anomaly_reported {
                    if let Some(expected) = self
                        .zones
                        .get(&item.zone_id)
                        .and_then(|z| z.expected_flow_lpm)
                        .filter(|&v| v > 0.1)
                    {
                        let min_ok = expected * (1.0 - tol);
                        let max_ok = expected * (1.0 + tol);
                        if sensors.flow_rate_lpm < min_ok || sensors.flow_rate_lpm > max_ok {
                            item.flow_anomaly_streak_secs =
                                item.flow_anomaly_streak_secs.saturating_add(dt_secs);
                            if item.flow_anomaly_streak_secs >= 10 {
                                item.flow_anomaly_reported = true;
                                let expected_tenths = (expected * 10.0).round() as u32;
                                let actual_tenths = (sensors.flow_rate_lpm * 10.0).round() as u32;
                                let trip = if sensors.flow_rate_lpm < min_ok {
                                    SafetyTrip::ZoneFlowLow {
                                        zone: item.zone_id,
                                        expected_tenths,
                                        actual_tenths,
                                    }
                                } else {
                                    SafetyTrip::ZoneFlowHigh {
                                        zone: item.zone_id,
                                        expected_tenths,
                                        actual_tenths,
                                    }
                                };
                                warn!(%trip, "per-zone expected flow anomaly detected");
                                self.last_safety_trip = Some(trip.to_string());
                                outcome.events.push((
                                    "warn".to_string(),
                                    "safety".to_string(),
                                    trip.to_string(),
                                ));
                                outcome.safety_trips.push(trip);
                            }
                        } else {
                            item.flow_anomaly_streak_secs = 0;
                        }
                    }
                }
            }
        }

        if max_post_lag > 0 {
            self.master_post_lag_secs = self.master_post_lag_secs.max(max_post_lag);
        }

        // 8. Compute physical active zones (standard + master valve with lead/lag offsets)
        let mut desired: Vec<ZoneId> = Vec::new();
        let mut need_master = false;

        for item in &self.queue {
            if item.state != QueueItemState::Running {
                continue;
            }
            let z = self.zones.get(&item.zone_id);
            let master_on_off = z.map(|z| z.master_on_offset_secs).unwrap_or(0);
            let master_off_off = z.map(|z| z.master_off_offset_secs).unwrap_or(0);

            if item.master_lead_remaining_secs > 0 {
                // Lead window: master valve opens before zone valve
                need_master = true;
            } else {
                desired.push(item.zone_id);
                let elapsed = item.total_secs.saturating_sub(item.remaining_secs);
                let after_on_delay =
                    master_on_off <= 0 || elapsed >= master_on_off.unsigned_abs() as u32;
                let before_early_off = master_off_off >= 0
                    || item.remaining_secs > master_off_off.unsigned_abs() as u32;
                if after_on_delay && before_early_off {
                    need_master = true;
                }
            }
        }

        if !need_master && self.master_post_lag_secs > 0 {
            need_master = true;
            self.master_post_lag_secs = self.master_post_lag_secs.saturating_sub(dt_secs);
        }

        if need_master {
            desired.extend(self.master_valve_ids());
        }

        desired.sort();
        desired.dedup();

        // 9. Enforce independent hard per-zone max runtime fuse
        self.fuse_guard.observe_active(&desired, now_mono);
        let trips = self.fuse_guard.check_trips(now_mono);
        if !trips.is_empty() {
            for trip in &trips {
                warn!(%trip, "hard runtime fuse tripped");
                self.last_safety_trip = Some(trip.to_string());
                if let SafetyTrip::MaxRuntimeExceeded { zone, .. } = trip {
                    outcome
                        .completed_runs
                        .extend(self.stop_zone(*zone, now_utc));
                    desired.retain(|z| z != zone);
                }
            }
            outcome.safety_trips.extend(trips);
            self.fuse_guard.observe_active(&desired, now_mono);
        }

        outcome.desired_active_zones = desired;
        outcome
    }

    fn check_program_triggers(
        &mut self,
        now_utc: Timestamp,
        weather: WeatherDecision,
        sensors: SensorInputs,
        events: &mut Vec<(String, String, String)>,
    ) {
        if self.paused || matches!(self.rain_delay_until, Some(u) if now_utc < u) {
            return;
        }
        if sensors.rain_detected || sensors.soil_wet {
            return;
        }

        let tz_offset = self.settings.effective_tz_offset_mins_at(now_utc);
        let local_dt = self.settings.local_datetime_at(now_utc);
        let local_date = local_dt.date();
        let minute_of_day = (local_dt.hour() as u16) * 60 + (local_dt.minute() as u16);
        let in_blackout = self.settings.blackout.contains_minute(minute_of_day);
        let blackout_label = self.settings.blackout.label();

        // Prune stale marks from earlier dates
        self.triggered_marks.retain(|&(_, d, _)| d == local_date);

        let programs_clone = self.programs.clone();
        for program in &programs_clone {
            if !program.enabled || program.steps.is_empty() {
                continue;
            }
            if !cadence_matches_date(&program.cadence, local_date) {
                continue;
            }
            let trigger_mins = resolve_program_start_minutes(
                program,
                local_date,
                self.settings.weather.latitude,
                self.settings.weather.longitude,
                tz_offset,
            );
            for trigger_min in trigger_mins {
                if trigger_min != minute_of_day {
                    continue;
                }
                let mark = (program.id, local_date, trigger_min);
                if self.triggered_marks.contains(&mark) {
                    continue;
                }
                self.triggered_marks.insert(mark);

                if in_blackout {
                    events.push((
                        "info".to_string(),
                        "schedule".to_string(),
                        format!(
                            "Skipped program '{}' during blackout window ({blackout_label})",
                            program.name
                        ),
                    ));
                    continue;
                }

                if program.use_weather
                    && self.settings.weather.enabled
                    && weather.skip_reason().is_some()
                {
                    if let Some(reason) = weather.skip_reason_detail() {
                        events.push((
                            "info".to_string(),
                            "weather".to_string(),
                            format!("Skipped program '{}': {reason}", program.name),
                        ));
                    }
                    continue;
                }
                let added = self.enqueue_program(program, weather.scale_pct(), false);
                if added > 0 {
                    events.push((
                        "info".to_string(),
                        "schedule".to_string(),
                        format!(
                            "Started scheduled program '{}' ({added} zone{})",
                            program.name,
                            if added == 1 { "" } else { "s" }
                        ),
                    ));
                }
            }
        }
    }

    /// Computes the next upcoming scheduled program run within the next 7 local days,
    /// including whether it will be skipped (e.g., standby, rain delay, previous 48h rain, pre-rain, blackout).
    pub fn next_scheduled_run(&self, now_utc: Timestamp) -> Option<NextScheduledRun> {
        let local_dt = self.settings.local_datetime_at(now_utc);
        let local_today = local_dt.date();
        let current_minute = (local_dt.hour() as u16) * 60 + (local_dt.minute() as u16);
        let tz_offset = self.settings.effective_tz_offset_mins_at(now_utc);

        let zones: Vec<ZoneConfig> = self.zones.values().cloned().collect();
        let (forecasts, past_rain_48h, yesterday_rain) = match &self.last_weather_snapshot {
            Some(w) => (w.daily.as_slice(), w.past_rain_48h_mm, w.yesterday_rain_mm),
            None => (&[][..], 0.0, 0.0),
        };
        let days = preview_7_days(
            local_today,
            &zones,
            &self.programs,
            tz_offset,
            &self.settings.weather,
            &self.settings.blackout,
            self.settings.manual_water_scale_pct,
            forecasts,
            past_rain_48h,
            yesterday_rain,
        );

        let rain_delay_local_end = self
            .rain_delay_until
            .filter(|&u| u > now_utc)
            .map(|u| self.settings.local_datetime_at(u));

        for (day_idx, day) in days.into_iter().enumerate() {
            for run in day.runs {
                if day_idx == 0 && run.start_minute_of_day <= current_minute {
                    continue;
                }
                let mut skipped = run.skipped;
                let mut skip_reason = run.skip_reason;

                if !skipped && self.paused {
                    skipped = true;
                    skip_reason = Some("Standby / Paused".to_string());
                } else if !skipped {
                    if let Some(delay_end) = rain_delay_local_end {
                        let run_h = (run.start_minute_of_day / 60) as i8;
                        let run_m = (run.start_minute_of_day % 60) as i8;
                        let run_dt = day.date.at(run_h, run_m, 0, 0);
                        if run_dt < delay_end {
                            skipped = true;
                            skip_reason = Some("Rain delay active".to_string());
                        }
                    }
                }

                return Some(NextScheduledRun {
                    program_id: run.program_id,
                    program_name: run.program_name,
                    date: day.date,
                    weekday: day.weekday,
                    start_time_local: run.start_time_local,
                    duration_secs: if skipped {
                        run.total_duration_secs
                    } else {
                        run.scaled_duration_secs
                    },
                    skipped,
                    skip_reason,
                    zones: run.zones,
                });
            }
        }
        None
    }

    pub fn snapshot(
        &self,
        now_utc: Timestamp,
        dry_run: bool,
        active_zones: Vec<ZoneId>,
    ) -> ControllerSnapshot {
        let queue = self
            .queue
            .iter()
            .map(|i| QueueItemSnapshot {
                id: i.id,
                zone_id: i.zone_id,
                zone_name: self
                    .zones
                    .get(&i.zone_id)
                    .map(|z| z.name.clone())
                    .unwrap_or_else(|| format!("Zone {}", i.zone_id.0)),
                group_id: i.group_id,
                state: i.state,
                remaining_secs: i.remaining_secs,
                total_secs: i.total_secs,
                soak_remaining_secs: i.soak_remaining_secs,
                manual: i.manual,
                source: i.source.clone(),
            })
            .collect();

        let rain_enabled = self.settings.sensors.rain_enabled;
        let soil_enabled = self.settings.sensors.soil_enabled;
        let flow_enabled = self.settings.sensors.flow_enabled;
        let local_dt = self.settings.local_datetime_at(now_utc);
        let minute_of_day = (local_dt.hour() as u16) * 60 + (local_dt.minute() as u16);
        let blackout_active = self.settings.blackout.contains_minute(minute_of_day);
        let past_rain_48h_mm = self
            .last_weather_snapshot
            .as_ref()
            .map(|w| w.past_rain_48h_mm)
            .unwrap_or(0.0);
        let next_scheduled_run = self.next_scheduled_run(now_utc);

        ControllerSnapshot {
            timestamp: now_utc,
            version: env!("CARGO_PKG_VERSION").to_string(),
            dry_run,
            paused: self.paused,
            rain_delay_until: self.rain_delay_until,
            blackout_active,
            active_zones,
            queue,
            weather_scale_pct: self.last_weather_decision.scale_pct(),
            manual_water_scale_pct: self.settings.manual_water_scale_pct.clamp(10, 200),
            weather_decision: self.last_weather_decision,
            past_rain_48h_mm,
            next_scheduled_run,
            rain_sensor_enabled: rain_enabled,
            rain_sensor_active: rain_enabled && self.last_sensors.rain_detected,
            soil_sensor_enabled: soil_enabled,
            soil_wet: soil_enabled && self.last_sensors.soil_wet,
            flow_sensor_enabled: flow_enabled,
            flow_rate_lpm: if flow_enabled {
                self.last_sensors.flow_rate_lpm
            } else {
                0.0
            },
            flow_total_pulses: 0,
            leak_alarm: self.leak_alarm,
            last_safety_trip: self.last_safety_trip.clone(),
        }
    }
}

fn finalize_log(
    zones: &HashMap<ZoneId, ZoneConfig>,
    item: &ActiveQueueItem,
    now: Timestamp,
) -> Option<RunLogEntry> {
    if item.accumulated_run_secs == 0 {
        return None;
    }
    let zone_name = zones
        .get(&item.zone_id)
        .map(|z| z.name.clone())
        .unwrap_or_else(|| format!("Zone {}", item.zone_id.0));
    Some(RunLogEntry {
        id: 0,
        zone_id: item.zone_id,
        zone_name,
        started_at: item.started_at.unwrap_or(now),
        ended_at: now,
        duration_secs: item.accumulated_run_secs,
        flow_liters: (item.accumulated_liters * 100.0).round() / 100.0,
        source: item.source.clone(),
    })
}

/// Evaluates whether a `ScheduleCadence` runs on `date`.
pub fn cadence_matches_date(cadence: &ScheduleCadence, date: Date) -> bool {
    match cadence {
        ScheduleCadence::Weekly { days_mask } => {
            let bit = 1u8 << date.weekday().to_monday_zero_offset();
            (days_mask & bit) != 0
        }
        ScheduleCadence::Interval {
            interval_days,
            anchor_ymd,
        } => {
            if *interval_days == 0 {
                return false;
            }
            let Ok(anchor) = anchor_ymd.parse::<Date>() else {
                return false;
            };
            let diff = anchor
                .until(date)
                .map(|s| s.get_days() as i64)
                .unwrap_or(-1);
            diff >= 0 && (diff % (*interval_days as i64)) == 0
        }
        ScheduleCadence::OddDays => date.day() % 2 == 1,
        ScheduleCadence::EvenDays => date.day() % 2 == 0,
    }
}

/// Resolves a `StartTrigger` into a local minute-of-day (0..1440).
pub fn resolve_start_minute(
    start: &StartTrigger,
    date: Date,
    lat: f64,
    lon: f64,
    tz_offset_mins: i32,
) -> Option<u16> {
    match *start {
        StartTrigger::FixedTime { hour, minute } => {
            if hour < 24 && minute < 60 {
                Some((hour as u16) * 60 + (minute as u16))
            } else {
                None
            }
        }
        StartTrigger::SunriseOffset { offset_minutes } => {
            let (sr, _) = sunrise_sunset_local_minutes(date, lat, lon, tz_offset_mins)?;
            Some((sr as i32 + offset_minutes as i32).rem_euclid(1440) as u16)
        }
        StartTrigger::SunsetOffset { offset_minutes } => {
            let (_, ss) = sunrise_sunset_local_minutes(date, lat, lon, tz_offset_mins)?;
            Some((ss as i32 + offset_minutes as i32).rem_euclid(1440) as u16)
        }
    }
}

/// Combines weather ETo scaling with the global manual watering scale multiplier (`10..=200`).
pub fn combined_water_scale(
    weather_scale_pct: u16,
    manual_scale_pct: u16,
    apply_weather: bool,
) -> u16 {
    let base = if apply_weather {
        weather_scale_pct as u32
    } else {
        100
    };
    let manual = manual_scale_pct.clamp(10, 200) as u32;
    ((base * manual) / 100).min(200) as u16
}

/// Resolves all start minutes-of-day (`0..1440`) for a program on `date`, including
/// `extra_starts` and intra-day `repeat` intervals, sorted and deduplicated.
pub fn resolve_program_start_minutes(
    program: &Program,
    date: Date,
    lat: f64,
    lon: f64,
    tz_offset_mins: i32,
) -> Vec<u16> {
    let mut mins = Vec::new();
    if let Some(first) = resolve_start_minute(&program.start, date, lat, lon, tz_offset_mins) {
        mins.push(first);
        if let Some(rep) = program.repeat {
            if rep.count > 0 && rep.interval_minutes > 0 {
                for k in 1..=(rep.count as u32) {
                    let next = first as u32 + k * (rep.interval_minutes as u32);
                    if next < 1440 {
                        mins.push(next as u16);
                    }
                }
            }
        }
    }
    for extra in &program.extra_starts {
        if let Some(m) = resolve_start_minute(extra, date, lat, lon, tz_offset_mins) {
            mins.push(m);
        }
    }
    mins.sort_unstable();
    mins.dedup();
    mins
}

/// Generates a visual 7-day weather-adjusted schedule preview (including rolling 48h previous rainfall credit).
#[allow(clippy::too_many_arguments)]
pub fn preview_7_days(
    start_date: Date,
    zones: &[ZoneConfig],
    programs: &[Program],
    tz_offset_mins: i32,
    policy: &WeatherPolicy,
    blackout: &BlackoutWindow,
    manual_water_scale_pct: u16,
    forecasts: &[WeatherDayForecast],
    past_rain_48h_mm: f64,
    yesterday_rain_mm: f64,
) -> Vec<DayPreview> {
    let forecast_map: HashMap<Date, &WeatherDayForecast> =
        forecasts.iter().map(|f| (f.date, f)).collect();
    let zone_map: HashMap<ZoneId, &ZoneConfig> = zones.iter().map(|z| (z.id, z)).collect();
    let blackout_label = blackout.label();

    let mut days = Vec::with_capacity(7);
    let mut day_rains: Vec<f64> = Vec::with_capacity(7);
    for offset in 0..7i64 {
        let Ok(date) = start_date.checked_add(offset.days()) else {
            continue;
        };
        let fc = forecast_map.get(&date).copied();
        let rolling_past_48h = match offset {
            0 => past_rain_48h_mm,
            1 => yesterday_rain_mm + day_rains.first().copied().unwrap_or(0.0),
            i => {
                day_rains.get((i - 2) as usize).copied().unwrap_or(0.0)
                    + day_rains.get((i - 1) as usize).copied().unwrap_or(0.0)
            }
        };
        let rolling_past_48h = (rolling_past_48h * 10.0).round() / 10.0;
        day_rains.push(fc.map(|f| f.rain_mm).unwrap_or(0.0));

        let weather_decision = if let Some(f) = fc {
            evaluate_weather(
                policy,
                WeatherObservation {
                    eto_mm: f.eto_mm,
                    forecast_rain_24h_mm: f.rain_mm,
                    past_rain_48h_mm: rolling_past_48h,
                    temp_c: f.temp_min_c,
                    temp_max_c: f.temp_max_c,
                    wind_kph: f.wind_max_kph,
                },
            )
        } else if policy.enabled
            && policy.recent_rain_skip_mm > 0.0
            && rolling_past_48h >= policy.recent_rain_skip_mm
        {
            WeatherDecision::SkipRecentRain {
                past_rain_mm_tenths: (rolling_past_48h * 10.0).round().max(0.0) as u32,
            }
        } else {
            WeatherDecision::RunScaled { scale_pct: 100 }
        };

        let mut runs = Vec::new();
        for prog in programs {
            if !prog.enabled || !cadence_matches_date(&prog.cadence, date) {
                continue;
            }
            let start_mins = resolve_program_start_minutes(
                prog,
                date,
                policy.latitude,
                policy.longitude,
                tz_offset_mins,
            );
            if start_mins.is_empty() {
                continue;
            }

            let mut total_secs: u32 = 0;
            let mut scaled_secs: u32 = 0;
            let mut run_zones = Vec::new();
            for step in &prog.steps {
                let Some(z) = zone_map.get(&step.zone_id) else {
                    continue;
                };
                if !z.enabled || z.role != ZoneRole::Standard {
                    continue;
                }
                total_secs += step.duration_secs;
                let pct = combined_water_scale(
                    weather_decision.scale_pct(),
                    manual_water_scale_pct,
                    policy.enabled && prog.use_weather && !z.ignore_weather,
                );
                scaled_secs += ((step.duration_secs as u64 * pct as u64) / 100) as u32;
                run_zones.push(step.zone_id);
            }

            if run_zones.is_empty() {
                continue;
            }

            let weather_skipped =
                policy.enabled && prog.use_weather && weather_decision.skip_reason().is_some();

            for start_min in start_mins {
                let blackout_skipped = blackout.contains_minute(start_min);
                let skipped = blackout_skipped || weather_skipped;
                let skip_reason = if blackout_skipped {
                    Some(format!("Blackout window ({blackout_label})"))
                } else if weather_skipped {
                    weather_decision.skip_reason_detail()
                } else {
                    None
                };

                runs.push(ScheduledRunPreview {
                    program_id: prog.id,
                    program_name: prog.name.clone(),
                    start_time_local: format!("{:02}:{:02}", start_min / 60, start_min % 60),
                    start_minute_of_day: start_min,
                    total_duration_secs: total_secs,
                    scaled_duration_secs: if skipped { 0 } else { scaled_secs },
                    skipped,
                    skip_reason,
                    zones: run_zones.clone(),
                });
            }
        }
        runs.sort_by_key(|r| r.start_minute_of_day);

        let effective_day_scale = if weather_decision.skip_reason().is_some() {
            0
        } else {
            combined_water_scale(
                weather_decision.scale_pct(),
                manual_water_scale_pct,
                policy.enabled,
            )
        };

        days.push(DayPreview {
            date,
            weekday: date.strftime("%a").to_string(),
            eto_mm: fc.map(|f| f.eto_mm),
            rain_mm: fc.map(|f| f.rain_mm),
            past_rain_48h_mm: (rolling_past_48h > 0.0).then_some(rolling_past_48h),
            temp_max_c: fc.map(|f| f.temp_max_c),
            temp_min_c: fc.map(|f| f.temp_min_c),
            wind_max_kph: fc.map(|f| f.wind_max_kph),
            weather_decision,
            scale_pct: effective_day_scale,
            runs,
        });
    }
    days
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::model::ProgramStep;

    #[test]
    fn sequential_same_group_and_concurrent_different_groups() {
        let mut z1 = ZoneConfig::default_for(1);
        z1.group_id = 0;
        let mut z2 = ZoneConfig::default_for(2);
        z2.group_id = 0;
        let mut z3 = ZoneConfig::default_for(3);
        z3.group_id = 1;

        let mut engine = IrrigationEngine::new(vec![z1, z2, z3], vec![], SystemSettings::default());
        engine.enqueue_manual(ZoneId(1), 2);
        engine.enqueue_manual(ZoneId(2), 2);
        engine.enqueue_manual(ZoneId(3), 2);

        let now = Timestamp::now();
        let t0 = Instant::now();

        // Tick 1: Zone 1 (group 0) and Zone 3 (group 1) run concurrently; Zone 2 waits for Zone 1.
        let out1 = engine.tick(
            now,
            t0,
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(out1.desired_active_zones, vec![ZoneId(1), ZoneId(3)]);

        // Tick 2: Zone 1 & Zone 3 finish; logs emitted.
        let out2 = engine.tick(
            now + SignedDuration::from_secs(1),
            t0 + Duration::from_secs(1),
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(out2.completed_runs.len(), 2);

        // Tick 3: Zone 2 starts now that group 0 is free.
        let out3 = engine.tick(
            now + SignedDuration::from_secs(2),
            t0 + Duration::from_secs(2),
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(out3.desired_active_zones, vec![ZoneId(2)]);
    }

    #[test]
    fn cycle_and_soak_alternates_zones_within_same_group() {
        let z1 = ZoneConfig::default_for(1);
        let z2 = ZoneConfig::default_for(2);
        let prog = Program {
            id: 1,
            name: "Clay Slope".into(),
            enabled: true,
            cadence: ScheduleCadence::OddDays,
            start: StartTrigger::FixedTime { hour: 6, minute: 0 },
            extra_starts: vec![],
            repeat: None,
            cycle_soak: Some(CycleSoak {
                cycle_secs: 2,
                soak_secs: 2,
            }),
            use_weather: false,
            steps: vec![
                ProgramStep {
                    zone_id: ZoneId(1),
                    duration_secs: 4,
                },
                ProgramStep {
                    zone_id: ZoneId(2),
                    duration_secs: 2,
                },
            ],
        };

        let mut engine = IrrigationEngine::new(vec![z1, z2], vec![prog], SystemSettings::default());
        engine.trigger_program_now(1, 100);

        let now = Timestamp::now();
        let t0 = Instant::now();
        let o1 = engine.tick(
            now,
            t0,
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(o1.desired_active_zones, vec![ZoneId(1)]);

        // After 2nd second, zone 1 enters soak; zone 2 can run on tick 3!
        let _o2 = engine.tick(
            now + SignedDuration::from_secs(1),
            t0 + Duration::from_secs(1),
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        let o3 = engine.tick(
            now + SignedDuration::from_secs(2),
            t0 + Duration::from_secs(2),
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(o3.desired_active_zones, vec![ZoneId(2)]);
    }

    #[test]
    fn master_valve_lead_offset_opens_master_before_zone() {
        let mut z1 = ZoneConfig::default_for(1);
        z1.master_on_offset_secs = -2; // open master 2s before zone
        let mut mv = ZoneConfig::default_for(8);
        mv.role = ZoneRole::MasterValve;

        let mut engine = IrrigationEngine::new(vec![z1, mv], vec![], SystemSettings::default());
        engine.enqueue_manual(ZoneId(1), 5);

        let now = Timestamp::now();
        let t0 = Instant::now();

        // First tick: only master valve energized (lead countdown 2 -> 1)
        let o1 = engine.tick(
            now,
            t0,
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(o1.desired_active_zones, vec![ZoneId(8)]);

        // Second tick: lead finishes (1 -> 0)
        let o2 = engine.tick(
            now + SignedDuration::from_secs(1),
            t0 + Duration::from_secs(1),
            WeatherDecision::default(),
            SensorInputs::default(),
            1,
        );
        assert_eq!(o2.desired_active_zones, vec![ZoneId(1), ZoneId(8)]);
    }

    #[test]
    fn cadence_weekly_interval_odd_even() {
        // 2026-11-30 is Monday (bit 0)
        let mon = jiff::civil::date(2026, 11, 30);
        let tue = jiff::civil::date(2026, 12, 1);
        assert!(cadence_matches_date(
            &ScheduleCadence::Weekly {
                days_mask: 0b0000_0001
            },
            mon
        ));
        assert!(!cadence_matches_date(
            &ScheduleCadence::Weekly {
                days_mask: 0b0000_0001
            },
            tue
        ));
        assert!(cadence_matches_date(&ScheduleCadence::EvenDays, mon));
        assert!(cadence_matches_date(&ScheduleCadence::OddDays, tue));
        assert!(cadence_matches_date(
            &ScheduleCadence::Interval {
                interval_days: 3,
                anchor_ymd: "2026-11-27".into(),
            },
            mon
        ));
    }

    #[test]
    fn seven_day_preview_reflects_weather_skips_and_scaling() {
        let z1 = ZoneConfig::default_for(1);
        let prog = Program {
            id: 1,
            name: "Morning Lawn".into(),
            enabled: true,
            cadence: ScheduleCadence::Weekly {
                days_mask: 0b111_1111,
            },
            start: StartTrigger::FixedTime { hour: 6, minute: 0 },
            extra_starts: vec![],
            repeat: None,
            cycle_soak: None,
            use_weather: true,
            steps: vec![ProgramStep {
                zone_id: ZoneId(1),
                duration_secs: 600,
            }],
        };
        let d0 = jiff::civil::date(2026, 11, 29);
        let forecasts = vec![WeatherDayForecast {
            date: d0,
            eto_mm: 4.5,
            rain_mm: 12.0,
            temp_max_c: 22.0,
            temp_min_c: 14.0,
            wind_max_kph: 10.0,
        }];
        let policy = WeatherPolicy {
            enabled: true,
            ..WeatherPolicy::default()
        };
        let preview = preview_7_days(
            d0,
            &[z1],
            &[prog],
            0,
            &policy,
            &BlackoutWindow::default(),
            100,
            &forecasts,
            0.0,
            0.0,
        );
        assert_eq!(preview.len(), 7);
        assert!(preview[0].runs[0].skipped);
        // Day 1 inherits Day 0's 12.0 mm rain as previous rainfall (>= 10.0 mm recent_rain_skip_mm)!
        assert!(preview[1].runs[0].skipped);
        assert!(preview[1].runs[0]
            .skip_reason
            .as_deref()
            .unwrap_or("")
            .contains("previous rain"));
        // Day 3 (after 48h window passes) runs at full 600s!
        assert!(!preview[3].runs[0].skipped);
        assert_eq!(preview[3].runs[0].scaled_duration_secs, 600);
    }

    #[test]
    fn multiple_starts_repeats_blackout_and_manual_scale() {
        use crate::model::ProgramRepeat;

        let z1 = ZoneConfig::default_for(1);
        let prog = Program {
            id: 1,
            name: "New Seed".into(),
            enabled: true,
            cadence: ScheduleCadence::Weekly {
                days_mask: 0b111_1111,
            },
            start: StartTrigger::FixedTime { hour: 7, minute: 0 },
            extra_starts: vec![StartTrigger::FixedTime {
                hour: 18,
                minute: 30,
            }],
            repeat: Some(ProgramRepeat {
                count: 2,
                interval_minutes: 240, // 07:00, 11:00, 15:00 + extra 18:30
            }),
            cycle_soak: None,
            use_weather: false,
            steps: vec![ProgramStep {
                zone_id: ZoneId(1),
                duration_secs: 300,
            }],
        };

        let d0 = jiff::civil::date(2026, 11, 30);
        let mins = resolve_program_start_minutes(&prog, d0, -33.86, 151.2, 660);
        assert_eq!(mins, vec![420, 660, 900, 1110]);

        let blackout = BlackoutWindow {
            enabled: true,
            start_hour: 10,
            start_minute: 0,
            end_hour: 16,
            end_minute: 0,
        };
        let preview = preview_7_days(
            d0,
            &[z1],
            &[prog],
            660,
            &WeatherPolicy::default(),
            &blackout,
            120,
            &[],
            0.0,
            0.0,
        );
        // 07:00 runs at 120% (360s), 11:00 and 15:00 are blocked by blackout, 18:30 runs at 120%
        assert_eq!(preview[0].runs.len(), 4);
        assert!(!preview[0].runs[0].skipped);
        assert_eq!(preview[0].runs[0].scaled_duration_secs, 360);
        assert!(preview[0].runs[1].skipped);
        assert!(preview[0].runs[2].skipped);
        assert!(!preview[0].runs[3].skipped);
    }

    #[test]
    fn per_zone_expected_flow_detects_low_and_high_anomalies() {
        let mut z1 = ZoneConfig::default_for(1);
        z1.expected_flow_lpm = Some(15.0);
        let mut settings = SystemSettings::default();
        settings.sensors.flow_enabled = true;
        settings.sensors.flow_anomaly_tolerance_pct = 30; // ok range: 10.5..19.5 L/min

        let mut engine = IrrigationEngine::new(vec![z1], vec![], settings);
        engine.enqueue_manual(ZoneId(1), 60);

        let now = Timestamp::now();
        let t0 = Instant::now();
        let mut tripped = Vec::new();
        for s in 0..30u64 {
            let out = engine.tick(
                now + SignedDuration::from_secs(s as i64),
                t0 + Duration::from_secs(s),
                WeatherDecision::default(),
                SensorInputs {
                    rain_detected: false,
                    soil_wet: false,
                    // Valve opens on tick 0; water flows starting tick 1 (severely low vs expected 15.0 L/min).
                    flow_rate_lpm: if s == 0 { 0.0 } else { 3.0 },
                },
                1,
            );
            tripped.extend(out.safety_trips);
        }
        assert_eq!(tripped.len(), 1);
        assert!(matches!(
            tripped[0],
            SafetyTrip::ZoneFlowLow {
                zone: ZoneId(1),
                ..
            }
        ));
    }

    #[test]
    fn flow_leak_and_burst_require_settle_and_sustained_duration() {
        let z1 = ZoneConfig::default_for(1);
        let mut settings = SystemSettings::default();
        settings.sensors.flow_enabled = true;
        settings.sensors.leak_threshold_lpm = 0.5;
        settings.sensors.burst_threshold_lpm = 50.0;

        let mut engine = IrrigationEngine::new(vec![z1], vec![], settings);
        engine.enqueue_manual(ZoneId(1), 60);

        let now = Timestamp::now();
        let t0 = Instant::now();
        let mut sec = 0u64;
        let step = |eng: &mut IrrigationEngine, sec: &mut u64, flow: f64| -> TickOutcome {
            let out = eng.tick(
                now + SignedDuration::from_secs(*sec as i64),
                t0 + Duration::from_secs(*sec),
                WeatherDecision::default(),
                SensorInputs {
                    rain_detected: false,
                    soil_wet: false,
                    flow_rate_lpm: flow,
                },
                1,
            );
            *sec += 1;
            out
        };

        // Tick 0 starts zone; ticks 1..=3 simulate a brief 3s pipe-fill burst spike (must NOT trip).
        assert!(step(&mut engine, &mut sec, 0.0).safety_trips.is_empty());
        for _ in 0..3 {
            assert!(step(&mut engine, &mut sec, 65.0).safety_trips.is_empty());
        }
        // Normal flow resets burst streak.
        assert!(step(&mut engine, &mut sec, 12.0).safety_trips.is_empty());

        // Stop the zone manually, then simulate 10s of residual valve closing / impeller spin-down.
        engine.stop_zone(ZoneId(1), now + SignedDuration::from_secs(sec as i64));
        for _ in 0..10 {
            let out = step(&mut engine, &mut sec, 7.3);
            assert!(
                out.safety_trips.is_empty(),
                "residual post-shutoff flow must not falsely trigger FlowLeak"
            );
        }
        // Flow drops to 0 for the rest of the 15s settle window + extra idle ticks.
        for _ in 0..10 {
            assert!(step(&mut engine, &mut sec, 0.0).safety_trips.is_empty());
        }

        // Now simulate a REAL sustained idle leak (3.0 L/min): first 9s no alarm, 10th second trips!
        for _ in 0..9 {
            assert!(step(&mut engine, &mut sec, 3.0).safety_trips.is_empty());
        }
        let leak_out = step(&mut engine, &mut sec, 3.0);
        assert_eq!(leak_out.safety_trips.len(), 1);
        assert_eq!(
            leak_out.safety_trips[0].to_string(),
            "idle flow leak detected (3.0 L/min while valves closed)"
        );

        // Clear alarm, start zone again, and confirm 5 consecutive seconds of burst flow triggers shutoff.
        engine.clear_safety_alarms();
        engine.enqueue_manual(ZoneId(1), 60);
        assert!(step(&mut engine, &mut sec, 0.0).safety_trips.is_empty());
        for _ in 0..4 {
            assert!(step(&mut engine, &mut sec, 65.0).safety_trips.is_empty());
        }
        let burst_out = step(&mut engine, &mut sec, 65.0);
        assert_eq!(burst_out.safety_trips.len(), 1);
        assert_eq!(
            burst_out.safety_trips[0].to_string(),
            "flow burst detected (65.0 L/min) — emergency shutoff"
        );
    }
}
