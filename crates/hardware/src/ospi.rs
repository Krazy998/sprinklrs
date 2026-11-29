/// Maximum chained 8-station 74HC595 boards supported by OSPi (9 boards = 72 stations).
/// We always flush all `MAX_BOARDS * 8` bits (zero-padded beyond `num_boards`), matching
/// OpenSprinkler's `apply_all_station_bits`, so physically attached expansion boards never
/// receive shifted-out stale bits.
pub const MAX_BOARDS: usize = 9;
pub const MAX_CHAIN_BITS: usize = MAX_BOARDS * 8;

/// Builds the exact MSB-first serial bitstream sent to the 74HC595 chain:
/// - Furthest board (`MAX_BOARDS - 1`) bit 7 first, down to board 0 bit 0 (Zone 1) last.
/// - Any board slot beyond `active_bits.len()` is padded with `false`.
pub fn build_shift_frame(active_bits: &[bool]) -> [bool; MAX_CHAIN_BITS] {
    let mut padded = [false; MAX_CHAIN_BITS];
    let copy_len = active_bits.len().min(MAX_CHAIN_BITS);
    padded[..copy_len].copy_from_slice(&active_bits[..copy_len]);

    let mut serial = [false; MAX_CHAIN_BITS];
    for (out_idx, &bit) in padded.iter().rev().enumerate() {
        serial[out_idx] = bit;
    }
    serial
}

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
    use std::time::{Duration, Instant};

    use rppal::gpio::{Gpio, OutputPin};
    use sprinklrs_core::model::ZoneId;
    use tracing::{error, info, warn};

    use super::{build_shift_frame, compute_staggered_steps};
    use crate::{HardwareConfig, HardwareError, ValveDriver};

    /// Microsecond setup/hold delay between GPIO edge transitions.
    ///
    /// Direct `/dev/gpiomem` writes on a 1.5 GHz Raspberry Pi 4 toggle pins at ~30 MHz (~25 ns),
    /// which violates setup/hold timing through OSPi's 3.3V→5V shift-register input network and
    /// expansion ribbon cables. A 15 µs delay (~22 kHz clock) matches OpenSprinkler's `lgpio`
    /// timing and shifts all 72 bits in ~3.3 ms with clean, glitch-free edges.
    const SHIFT_EDGE_DELAY_US: u64 = 15;
    const LATCH_EDGE_DELAY_US: u64 = 20;

    #[inline]
    fn delay_us(us: u64) {
        let start = Instant::now();
        let dur = Duration::from_micros(us);
        while start.elapsed() < dur {
            std::hint::spin_loop();
        }
    }

    /// OSPi 74HC595 shift-register hardware driver.
    ///
    /// Safety guarantees:
    /// - Initializes `OE` HIGH (outputs disabled) and `LATCH` HIGH before shifting out 72 zeros.
    /// - Enforces 15 µs DATA setup & CLOCK pulse timing to prevent bit bleed on Pi 4 MMIO GPIO.
    /// - Always flushes all 72 bits (`MAX_BOARDS = 9`) so attached expansion boards stay deterministic.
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

            // Drive OE HIGH first so outputs remain disabled during boot/init,
            // and LATCH HIGH to match OpenSprinkler's idle latch polarity.
            let pin_oe = gpio
                .get(config.pin_oe)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_high();
            let pin_latch = gpio
                .get(config.pin_latch)
                .map_err(|e| HardwareError::Gpio(e.to_string()))?
                .into_output_high();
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

            // Shift out all 72 zeros while OE is HIGH, then enable outputs (OE LOW).
            delay_us(50);
            driver.shift_out(&vec![false; total]);
            driver.pin_oe.set_low();

            info!(
                boards = driver.config.num_boards,
                zones = total,
                edge_delay_us = SHIFT_EDGE_DELAY_US,
                "OSPi 74HC595 driver initialized with all outputs zeroed"
            );
            Ok(driver)
        }

        fn shift_out(&mut self, bits: &[bool]) {
            let serial_bits = build_shift_frame(bits);

            self.pin_latch.set_low();
            delay_us(LATCH_EDGE_DELAY_US);

            for bit in serial_bits {
                self.pin_clock.set_low();
                delay_us(SHIFT_EDGE_DELAY_US);

                if bit {
                    self.pin_data.set_high();
                } else {
                    self.pin_data.set_low();
                }
                delay_us(SHIFT_EDGE_DELAY_US);

                self.pin_clock.set_high();
                delay_us(SHIFT_EDGE_DELAY_US);
            }

            self.pin_clock.set_low();
            self.pin_data.set_low();
            delay_us(LATCH_EDGE_DELAY_US);

            // Rising edge latches shifted bits to Q0..Q7; leave LATCH resting HIGH (OpenSprinkler parity).
            self.pin_latch.set_high();
            delay_us(LATCH_EDGE_DELAY_US);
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

        fn refresh(&mut self) -> Result<(), HardwareError> {
            let state_copy = self.shadow_state.clone();
            self.shift_out(&state_copy);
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
    fn build_shift_frame_places_zone_1_last_and_pads_72_bits() {
        // Zone 1 = index 0, Zone 7 = index 6
        let mut bits = vec![false; 8];
        bits[0] = true; // Zone 1
        bits[6] = true; // Zone 7

        let serial = build_shift_frame(&bits);
        assert_eq!(serial.len(), 72);
        // Zone 1 must be shifted LAST (serial[71]) so it lands on Q0 of board 0
        assert!(serial[71]);
        // Zone 7 must be shifted at index 71 - 6 = 65 so it lands on Q6 of board 0
        assert!(serial[65]);
        // All other 70 bits (including boards 1..8) must be false
        let on_count = serial.iter().filter(|&&b| b).count();
        assert_eq!(on_count, 2);
    }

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
