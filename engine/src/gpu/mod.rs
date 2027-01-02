//! How busy the GPUs of this machine are.
//!
//! The GPUs are looked up once at startup and keep their positions. Reading them
//! goes through their drivers, which may hang, so callers use `background_read`.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod busy_time;

#[cfg(any(target_os = "linux", all(unix, test)))]
mod amd;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod nvidia;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod unsupported;

#[cfg(target_os = "linux")]
pub use linux::{find, LoadReader, ProcessReader};
#[cfg(target_os = "macos")]
pub use macos::{LoadReader, ProcessReader};
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub use unsupported::{LoadReader, ProcessReader};

#[cfg(target_os = "linux")]
pub use nvidia::run_if_asked as run_reader_if_asked;

/// Finds the GPUs whose load can be read.
#[cfg(not(target_os = "linux"))]
pub async fn find(
    _tracker: &tokio_util::task::TaskTracker,
    _shutdown: &tokio_util::sync::CancellationToken,
) -> Detected {
    #[cfg(target_os = "macos")]
    use macos::detect;
    #[cfg(not(target_os = "macos"))]
    use unsupported::detect;

    crate::background_read::ask("look for a GPU", detect)
        .await
        .unwrap_or_default()
}

/// Load per GPU in percent, 0 to 100. `None` for one that could not be read.
pub type GpuLoads = Vec<Option<f32>>;

/// What the processes use of the GPUs, by PID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessLoads {
    /// Percent of one GPU's time, so a process that keeps two GPUs busy has 200.
    pub used: HashMap<u32, f32>,
    /// Processes that use a GPU in a way the driver does not account for.
    pub unaccounted: HashSet<u32>,
    /// Processes the engine has no right to look at.
    pub hidden: HashSet<u32>,
}

impl ProcessLoads {
    /// The use of one process; `None` if it is not known. One that is not
    /// mentioned anywhere used nothing.
    pub fn of(&self, pid: u32) -> Option<f32> {
        if self.unaccounted.contains(&pid) || self.hidden.contains(&pid) {
            return None;
        }
        Some(self.used.get(&pid).copied().unwrap_or(0.0))
    }
}

/// The GPUs of this machine and what reads them. Without a GPU that can be read
/// the list is empty and there are no readers.
pub struct Detected<L = LoadReader, P = ProcessReader> {
    pub gpus: Vec<Gpu>,
    pub loads: Option<L>,
    pub processes: Option<P>,
}

impl<L, P> Default for Detected<L, P> {
    fn default() -> Self {
        Detected {
            gpus: Vec::new(),
            loads: None,
            processes: None,
        }
    }
}

/// One GPU as announced to the panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Gpu {
    /// The model. `null` when the driver does not tell.
    pub name: Option<String>,
}

#[cfg(test)]
impl Gpu {
    pub fn named(name: &str) -> Self {
        Gpu {
            name: Some(name.to_string()),
        }
    }
}

/// Limits a load to what a GPU can do, at the one decimal that is shown.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn to_load(percent: f64) -> f32 {
    one_decimal(percent.clamp(0.0, 100.0))
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn one_decimal(percent: f64) -> f32 {
    ((percent * 10.0).round() / 10.0) as f32
}

/// Adds the shares of the GPUs up per process. Parts of one GPU's work can be
/// counted over slightly different times, so no process gets more than all of
/// it.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn to_used(shares: impl Iterator<Item = ((usize, u32), f64)>) -> HashMap<u32, f32> {
    let mut by_gpu: HashMap<(usize, u32), f64> = HashMap::new();
    for (gpu_and_pid, share) in shares {
        *by_gpu.entry(gpu_and_pid).or_default() += share;
    }
    let mut totals: HashMap<u32, f64> = HashMap::new();
    for ((_, pid), share) in by_gpu {
        *totals.entry(pid).or_default() += share.min(100.0);
    }
    totals
        .into_iter()
        .map(|(pid, percent)| (pid, one_decimal(percent)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_has_one_decimal_and_stays_within_the_scale() {
        let loads: Vec<f32> = [41.749, 102.3, -1.0].into_iter().map(to_load).collect();
        assert_eq!(loads, vec![41.7, 100.0, 0.0]);
    }

    #[test]
    fn a_process_adds_up_over_its_connections_and_gpus() {
        let shares = [
            ((0, 7), 20.02),
            ((0, 7), 30.0),
            ((1, 7), 60.0),
            ((0, 8), 0.0),
        ];
        assert_eq!(
            to_used(shares.into_iter()),
            HashMap::from([(7, 110.0), (8, 0.0)])
        );
    }

    #[test]
    fn an_unknown_use_is_not_shown_as_none() {
        let loads = ProcessLoads {
            used: HashMap::from([(1, 12.5), (2, 30.0)]),
            unaccounted: HashSet::from([2]),
            hidden: HashSet::from([3]),
        };
        let shown: Vec<Option<f32>> = (1..=4).map(|pid| loads.of(pid)).collect();
        assert_eq!(shown, vec![Some(12.5), None, None, Some(0.0)]);
    }

    #[test]
    fn a_process_gets_no_more_than_all_of_each_gpu() {
        let shares = [((0, 7), 80.0), ((0, 7), 30.0), ((1, 7), 5.0)];
        assert_eq!(to_used(shares.into_iter()), HashMap::from([(7, 105.0)]));
    }
}
