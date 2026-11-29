use std::collections::VecDeque;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{CycleSoak, ZoneId};

/// A single queued watering run (from a schedule or manual quick-run).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueEntry {
    pub zone: ZoneId,
    pub group_id: u8,
    pub remaining_secs: u32,
    pub cycle_soak: Option<CycleSoak>,
    pub manual: bool,
}

/// Core irrigation queue supporting manual quick-run, pause/resume, skip, and rain delay.
#[derive(Debug, Default)]
pub struct RunQueue {
    entries: VecDeque<QueueEntry>,
    paused: bool,
    rain_delay_until: Option<DateTime<Utc>>,
}

impl RunQueue {
    pub fn enqueue(&mut self, entry: QueueEntry) {
        self.entries.push_back(entry);
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_rain_delay(&mut self, until: Option<DateTime<Utc>>) {
        self.rain_delay_until = until;
    }

    pub fn rain_delay_until(&self) -> Option<DateTime<Utc>> {
        self.rain_delay_until
    }

    pub fn skip_current(&mut self) -> Option<QueueEntry> {
        self.entries.pop_front()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns whether scheduled watering is currently inhibited by pause or an active rain delay.
    pub fn is_inhibited(&self, now: DateTime<Utc>) -> bool {
        if self.paused {
            return true;
        }
        matches!(self.rain_delay_until, Some(until) if now < until)
    }
}
