//! OSPi 74HC595 shift-register hardware driver, fail-safe guards, sensor traits,
//! and Dry-Run simulator backend.

pub mod ospi;
pub mod sensors;
pub mod simulator;

use std::time::Duration;

use sprinklrs_core::model::ZoneId;

/// Default BCM GPIO pin mapping for OpenSprinkler Pi (OSPi) shift registers.
pub mod ospi_pins {
    /// 74HC595 Storage Register Clock (RCLK / LATCH) — BCM GPIO 22.
    pub const LATCH: u8 = 22;
    /// 74HC595 Serial Data Input (SER / DATA) — BCM GPIO 27.
    pub const DATA: u8 = 27;
    /// 74HC595 Shift Register Clock (SRCLK / CLOCK) — BCM GPIO 4.
    pub const CLOCK: u8 = 4;
    /// 74HC595 Output Enable (OE, active LOW; HIGH = all outputs disabled) — BCM GPIO 17.
    pub const OE: u8 = 17;
}

/// Hardware configuration for the OSPi shift-register chain.
#[derive(Debug, Clone)]
pub struct HardwareConfig {
    /// Number of 8-station 74HC595 boards (1 = 8 zones on main OSPi board; +1 per expansion board).
    pub num_boards: usize,
    /// Delay inserted between consecutive solenoid rising edges to limit 24VAC inrush current.
    pub solenoid_stagger: Duration,
    /// BCM GPIO pins for LATCH, DATA, CLOCK, OE.
    pub pin_latch: u8,
    pub pin_data: u8,
    pub pin_clock: u8,
    pub pin_oe: u8,
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            num_boards: 1,
            solenoid_stagger: Duration::from_millis(150),
            pin_latch: ospi_pins::LATCH,
            pin_data: ospi_pins::DATA,
            pin_clock: ospi_pins::CLOCK,
            pin_oe: ospi_pins::OE,
        }
    }
}

impl HardwareConfig {
    pub fn total_zones(&self) -> usize {
        self.num_boards * 8
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HardwareError {
    #[error("zone {0:?} is out of range (max {1})")]
    ZoneOutOfRange(ZoneId, usize),
    #[error("gpio error: {0}")]
    Gpio(String),
}

/// Abstraction over physical OSPi valves and the Dry-Run simulator.
pub trait ValveDriver: Send {
    /// Total number of addressable zones across the main board and chained expansion boards.
    fn total_zones(&self) -> usize;

    /// Dynamically resizes the chained 8-station 74HC595 board count (1..=9) without restarting.
    fn resize_boards(&mut self, num_boards: usize) -> Result<(), HardwareError>;

    /// Applies the desired set of active zones, staggering rising edges (OFF -> ON)
    /// to prevent simultaneous solenoid inrush spikes.
    fn apply_zones(&mut self, active: &[ZoneId]) -> Result<(), HardwareError>;

    /// Re-shifts the current shadow state to the physical shift registers to recover
    /// from any 24VAC inductive EMI disturbance (matches OpenSprinkler hardware refresh).
    fn refresh(&mut self) -> Result<(), HardwareError>;

    /// Immediately de-energizes all zones and pulls OE=HIGH (fail-safe).
    fn emergency_all_off(&mut self) -> Result<(), HardwareError>;

    /// Returns currently energized zones according to driver shadow state.
    fn active_zones(&self) -> Vec<ZoneId>;
}
