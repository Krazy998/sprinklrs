use sprinklrs_core::model::ZoneId;
use tracing::{info, warn};

use crate::{HardwareConfig, HardwareError, ValveDriver};

/// In-memory Dry-Run valve driver for local development, CI testing, and safe commissioning
/// without energizing physical 24VAC solenoids.
pub struct DryRunDriver {
    shadow_state: Vec<bool>,
}

impl DryRunDriver {
    pub fn new(config: &HardwareConfig) -> Self {
        let total = config.total_zones();
        info!(zones = total, "Dry-Run simulator valve driver initialized");
        Self {
            shadow_state: vec![false; total],
        }
    }
}

impl ValveDriver for DryRunDriver {
    fn total_zones(&self) -> usize {
        self.shadow_state.len()
    }

    fn resize_boards(&mut self, num_boards: usize) -> Result<(), HardwareError> {
        let clamped = num_boards.clamp(1, 9);
        let new_total = clamped * 8;
        self.shadow_state.resize(new_total, false);
        info!(
            boards = clamped,
            zones = new_total,
            "[DRY-RUN] resized simulated station chain"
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
        self.shadow_state = target;
        info!(active = ?self.active_zones(), "[DRY-RUN] applied valve state");
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), HardwareError> {
        Ok(())
    }

    fn emergency_all_off(&mut self) -> Result<(), HardwareError> {
        self.shadow_state.fill(false);
        warn!("[DRY-RUN] emergency_all_off executed");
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

impl Drop for DryRunDriver {
    fn drop(&mut self) {
        let _ = self.emergency_all_off();
    }
}
