/// Computes the exact sequence of intermediate station bitmasks needed to transition
/// from `current` to `target` with rising-edge solenoid stagger:
///
/// 1. Any zones turning OFF (`1 -> 0`) are de-energized immediately in the first step.
/// 2. Any zones turning ON (`0 -> 1`) are energized one-by-one in ascending zone order.
pub fn compute_staggered_steps(current: &[bool], target: &[bool]) -> Vec<Vec<bool>> {
    assert_eq!(current.len(), target.len());

    let mut state = current.to_vec();
    let mut steps = Vec::new();

    // Step 1: drop all turning-off zones immediately.
    let mut dropped_any = false;
    for (s, &t) in state.iter_mut().zip(target.iter()) {
        if *s && !t {
            *s = false;
            dropped_any = true;
        }
    }
    if dropped_any {
        steps.push(state.clone());
    }

    // Step 2: energize newly requested zones one at a time.
    for (idx, &t) in target.iter().enumerate() {
        if !state[idx] && t {
            state[idx] = true;
            steps.push(state.clone());
        }
    }

    steps
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::thread;

    use rppal::gpio::{Gpio, OutputPin};
    use sprinklrs_core::model::ZoneId;
    use tracing::{error, info, warn};

    use super::compute_staggered_steps;
    use crate::{HardwareConfig, HardwareError, ValveDriver};

    /// OSPi 74HC595 shift-register hardware driver.
    ///
    /// Safety guarantees:
    /// - Initializes `OE` HIGH (outputs disabled) before shifting out all zeros.
    /// - Staggers rising-edge valve activations to prevent 24VAC transformer brownout.
    /// - Implements `Drop` to pull `OE` HIGH and clear all shift registers on exit or unwind.
    pub struct OspiDriver {
        config: HardwareConfig,
        pin_latch: OutputPin,
        pin_data: OutputPin,
        pin_clock: OutputPin,
        pin_oe: OutputPin,
        shadow_state: Vec<bool>,
    }

    impl OspiDriver {
        pub fn new(config: HardwareConfig) -> Result<Self, HardwareError> {
            let gpio = Gpio::new().map_err(|e| HardwareError::Gpio(e.to_string()))?;

            // Drive OE HIGH first so outputs remain disabled during boot/init.
            let pin_oe = gpio
                .get(config.pin_oe)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_high();
            let pin_latch = gpio
                .get(config.pin_latch)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_low();
            let pin_data = gpio
                .get(config.pin_data)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_low();
            let pin_clock = gpio
                .get(config.pin_clock)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_low();

            let total = config.total_zones();
            let mut driver = Self {
                config,
                pin_latch,
                pin_data,
                pin_clock,
                pin_oe,
                shadow_state: vec![false; total],
            };

            // Shift out all zeros while OE is HIGH, then enable outputs (OE LOW).
            driver.shift_out(&vec![false; total]);
            driver.pin_oe.set_low();

            info!(
                boards = driver.config.num_boards,
                zones = total,
                "OSPi 74HC595 driver initialized with all outputs zeroed"
            );
            Ok(driver)
        }

        fn shift_out(&mut self, bits: &[bool]) {
            self.pin_clock.set_low();
            self.pin_latch.set_low();

            // Shift MSB-first across chained boards so station 1 lands at Q0 of board 0.
            for &bit in bits.iter().rev() {
                self.pin_clock.set_low();
                if bit {
                    self.pin_data.set_high();
                } else {
                    self.pin_data.set_low();
                }
                self.pin_clock.set_high();
            }

            self.pin_latch.set_high();
            self.pin_latch.set_low();
        }
    }

    impl ValveDriver for OspiDriver {
        fn total_zones(&self) -> usize {
            self.shadow_state.len()
        }

        fn resize_boards(&mut self, num_boards: usize) -> Result<(), HardwareError> {
            let clamped = num_boards.clamp(1, 9);
            let new_total = clamped * 8;
            self.config.num_boards = clamped;
            self.shadow_state.resize(new_total, false);
            let state_copy = self.shadow_state.clone();
            self.shift_out(&state_copy);
            info!(
                boards = clamped,
                zones = new_total,
                "resized OSPi 74HC595 shift-register chain"
            );
            Ok(())
        }

        fn apply_zones(&mut self, active: &[ZoneId]) -> Result<(), HardwareError> {
            let total = self.total_zones();
            let mut target = vec![false; total];
            for &z in active {
                if z.0 == 0 || (z.0 as usize) > total {
                    return Err(HardwareError::ZoneOutOfRange(z, total));
                }
                target[(z.0 - 1) as usize] = true;
            }

            let steps = compute_staggered_steps(&self.shadow_state, &target);
            let stagger = self.config.solenoid_stagger;
            for (idx, step) in steps.into_iter().enumerate() {
                if idx > 0 && !stagger.is_zero() {
                    thread::sleep(stagger);
                }
                self.shift_out(&step);
                self.shadow_state = step;
            }
            self.pin_oe.set_low();
            Ok(())
        }

        fn emergency_all_off(&mut self) -> Result<(), HardwareError> {
            warn!("OSPi emergency_all_off triggered: pulling OE=HIGH and zeroing shift registers");
            self.pin_oe.set_high();
            let zeros = vec![false; self.shadow_state.len()];
            self.shift_out(&zeros);
            self.shadow_state = zeros;
            Ok(())
        }

        fn active_zones(&self) -> Vec<ZoneId> {
            self.shadow_state
                .iter()
                .enumerate()
                .filter_map(|(idx, &on)| on.then_some(ZoneId((idx + 1) as u16)))
                .collect()
        }
    }

    impl Drop for OspiDriver {
        fn drop(&mut self) {
            if let Err(err) = self.emergency_all_off() {
                error!(%err, "failed during OspiDriver Drop fail-safe");
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux_impl::OspiDriver;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staggers_rising_edges_but_drops_falling_edges_immediately() {
        let current = vec![true, true, false, false];
        let target = vec![false, true, true, true];

        let steps = compute_staggered_steps(&current, &target);
        assert_eq!(
            steps,
            vec![
                vec![false, true, false, false], // zone 1 dropped immediately
                vec![false, true, true, false],  // zone 3 energized first
                vec![false, true, true, true],   // zone 4 energized after stagger delay
            ]
        );
    }

    #[test]
    fn noop_when_state_unchanged() {
        let state = vec![false, true, false, false];
        assert!(compute_staggered_steps(&state, &state).is_empty());
    }
}
