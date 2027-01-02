//! Keeps the engine from keeping a GPU awake.
//!
//! Reading the load wakes a sleeping GPU up to kernel 6.12 and is refused from
//! 6.13 on. A read can also restart the time after which an idle one falls
//! asleep, so reading every second could keep it awake for good.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::config;

/// Runtime power state of a device, as `power/runtime_status` tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerState {
    Awake,
    WakingUp,
    Asleep,
}

impl PowerState {
    /// Everything that is not known to sleep counts as awake: a device without
    /// power management says `unsupported`.
    pub fn read(device: &Path) -> Self {
        let status = fs::read_to_string(device.join("power/runtime_status")).unwrap_or_default();
        match status.trim() {
            "suspended" | "suspending" => PowerState::Asleep,
            "resuming" => PowerState::WakingUp,
            _ => PowerState::Awake,
        }
    }
}

/// Decides when an idle GPU is left alone, so that it can fall asleep.
#[derive(Default)]
pub struct Rest {
    idle_readings: u32,
    until: Option<Instant>,
}

impl Rest {
    pub fn is_resting(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// Takes note of a reading. After enough idle ones in a row a GPU that is
    /// allowed to sleep is left alone for as long as falling asleep takes, and
    /// again after every further idle one.
    pub fn observe(&mut self, is_busy: bool, device: &Path, now: Instant) {
        if is_busy {
            *self = Rest::default();
            return;
        }
        self.idle_readings = self.idle_readings.saturating_add(1);
        if self.idle_readings >= config::GPU_IDLE_READINGS_BEFORE_REST {
            self.until = sleep_delay(device)
                .and_then(|delay| now.checked_add(delay.saturating_add(config::GPU_REST_MARGIN)));
        }
    }
}

/// How long the device has to be idle before it falls asleep; `None` if it never
/// does. A negative delay means that, and a device without a delay cannot be
/// read and falls asleep at once.
fn sleep_delay(device: &Path) -> Option<Duration> {
    let control = fs::read_to_string(device.join("power/control")).ok()?;
    if control.trim() != "auto" {
        return None;
    }
    match fs::read_to_string(device.join("power/autosuspend_delay_ms")) {
        Ok(delay) => delay.trim().parse().ok().map(Duration::from_millis),
        Err(_) => Some(Duration::ZERO),
    }
}
