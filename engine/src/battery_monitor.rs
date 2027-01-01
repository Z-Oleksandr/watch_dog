//! Battery readings for the sampler, without ever waiting for one.
//!
//! The platform library is foreign code talking to firmware. Every call runs on
//! a plain thread rather than on the blocking pool: the runtime waits for its
//! blocking tasks on exit, so a call that never returns would keep the engine
//! from stopping.

use std::io;
use std::thread;

use log::{info, warn};
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::time::{timeout, Instant};

use crate::battery::{BatteryError, BatteryStatus};
use crate::config;

/// Reads the battery once; blocking.
pub type ReadBattery = fn() -> Result<BatteryStatus, BatteryError>;

/// A read that was started and has not been answered yet.
struct RunningRead {
    answer: oneshot::Receiver<Result<BatteryStatus, BatteryError>>,
    started: Instant,
}

/// Keeps the latest battery reading. At most one read runs at a time.
pub struct BatteryMonitor {
    read: ReadBattery,
    running: Option<RunningRead>,
    status: Option<BatteryStatus>,
    is_readable: bool,
}

impl BatteryMonitor {
    pub fn new(read: ReadBattery) -> Self {
        BatteryMonitor {
            read,
            running: None,
            status: None,
            is_readable: true,
        }
    }

    /// Starts a read in the background, unless one is still running.
    pub fn start_read(&mut self) {
        if self.running.is_some() {
            return;
        }
        match run_detached(self.read) {
            Ok(answer) => {
                self.running = Some(RunningRead {
                    answer,
                    started: Instant::now(),
                })
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    /// The latest reading; `None` before the first one, after a failed read and
    /// while a read is overdue.
    pub fn status(&mut self) -> Option<BatteryStatus> {
        self.collect_answer();
        self.status
    }

    /// Forgets the reading, so that one from before an idle period is never
    /// shown to a newly connected client.
    pub fn reset(&mut self) {
        self.collect_answer();
        self.status = None;
    }

    fn collect_answer(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        match running.answer.try_recv() {
            Ok(Ok(status)) => {
                self.running = None;
                self.status = Some(status);
                if !self.is_readable {
                    info!("Battery can be read again");
                    self.is_readable = true;
                }
            }
            Ok(Err(e)) => {
                self.running = None;
                self.fail(&e.to_string());
            }
            Err(TryRecvError::Closed) => {
                self.running = None;
                self.fail("the read panicked");
            }
            Err(TryRecvError::Empty) => {
                if running.started.elapsed() >= config::BATTERY_READ_LIMIT {
                    self.fail("the read does not return");
                }
            }
        }
    }

    /// Drops the reading. Logged once, until a read succeeds again.
    fn fail(&mut self, reason: &str) {
        if self.is_readable {
            warn!("Battery cannot be read: {}", reason);
        }
        self.status = None;
        self.is_readable = false;
    }
}

/// Asks `is_present` whether the machine has a battery. An answer that fails or
/// takes longer than `BATTERY_READ_LIMIT` means none, so it cannot keep the
/// engine from starting.
pub async fn detect(is_present: fn() -> bool) -> bool {
    let answer = match run_detached(is_present) {
        Ok(answer) => answer,
        Err(e) => {
            warn!("Could not look for a battery, reporting none: {}", e);
            return false;
        }
    };
    match timeout(config::BATTERY_READ_LIMIT, answer).await {
        Ok(Ok(has_battery)) => has_battery,
        Ok(Err(_)) => {
            warn!("Looking for a battery panicked, reporting none");
            false
        }
        Err(_) => {
            warn!("Looking for a battery takes too long, reporting none");
            false
        }
    }
}

/// Runs `call` on a thread nobody waits for. The receiver reports an error if
/// the call panics.
fn run_detached<T: Send + 'static>(call: fn() -> T) -> io::Result<oneshot::Receiver<T>> {
    let (sender, receiver) = oneshot::channel();
    thread::Builder::new()
        .name("battery".to_string())
        .spawn(move || {
            // The receiver is gone when the engine is shutting down.
            let _ = sender.send(call());
        })?;
    Ok(receiver)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    pub const HALF_FULL: BatteryStatus = BatteryStatus {
        percent: 50.0,
        external_power: false,
        charging: false,
    };

    /// Stands in for a platform call that hangs.
    pub fn never_return<T>() -> T {
        loop {
            thread::park();
        }
    }

    fn panicking<T>() -> T {
        panic!("platform library failed")
    }

    /// Waits until the running read has answered.
    fn answered(monitor: &mut BatteryMonitor) {
        while monitor.running.is_some() {
            thread::yield_now();
            monitor.collect_answer();
        }
    }

    fn read_once(monitor: &mut BatteryMonitor, read: ReadBattery) {
        monitor.read = read;
        monitor.start_read();
        answered(monitor);
    }

    #[test]
    fn a_reading_is_available_once_the_read_has_answered() {
        let mut monitor = BatteryMonitor::new(|| Ok(HALF_FULL));
        assert_eq!(monitor.status(), None);
        monitor.start_read();
        answered(&mut monitor);
        assert_eq!(monitor.status(), Some(HALF_FULL));
    }

    #[test]
    fn a_failed_read_clears_the_reading_until_the_next_success() {
        let mut monitor = BatteryMonitor::new(|| Ok(HALF_FULL));
        read_once(&mut monitor, || Ok(HALF_FULL));
        read_once(&mut monitor, || Err(BatteryError::Missing));
        assert_eq!(monitor.status(), None);
        assert!(!monitor.is_readable);
        read_once(&mut monitor, || Ok(HALF_FULL));
        assert_eq!(monitor.status(), Some(HALF_FULL));
        assert!(monitor.is_readable);
    }

    #[test]
    fn a_panicking_read_only_clears_the_reading() {
        let mut monitor = BatteryMonitor::new(|| Ok(HALF_FULL));
        read_once(&mut monitor, || Ok(HALF_FULL));
        read_once(&mut monitor, panicking);
        assert_eq!(monitor.status(), None);
    }

    #[test]
    fn a_reset_forgets_the_reading() {
        let mut monitor = BatteryMonitor::new(|| Ok(HALF_FULL));
        read_once(&mut monitor, || Ok(HALF_FULL));
        monitor.reset();
        assert_eq!(monitor.status(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn an_overdue_read_clears_the_reading_and_stays_the_only_one() {
        let mut monitor = BatteryMonitor::new(|| Ok(HALF_FULL));
        read_once(&mut monitor, || Ok(HALF_FULL));
        monitor.read = never_return;
        monitor.start_read();
        let started = monitor.running.as_ref().map(|running| running.started);

        tokio::time::advance(config::BATTERY_READ_LIMIT - Duration::from_millis(1)).await;
        assert_eq!(monitor.status(), Some(HALF_FULL));
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(monitor.status(), None);

        monitor.start_read();
        assert_eq!(monitor.running.map(|running| running.started), started);
    }

    #[tokio::test]
    async fn a_battery_is_detected() {
        assert!(detect(|| true).await);
        assert!(!detect(|| false).await);
    }

    #[tokio::test]
    async fn a_panic_while_looking_for_a_battery_means_none() {
        assert!(!detect(panicking).await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hanging_search_for_a_battery_means_none() {
        assert!(!detect(never_return).await);
    }
}
