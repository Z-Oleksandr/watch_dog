//! NVIDIA GPUs on Linux, through NVIDIA's own library (NVML), which comes with the
//! driver. It is loaded in a process of its own, see `reader`.
//! See <https://docs.nvidia.com/deploy/nvml-api/>.

use std::fs;
use std::path::Path;
use std::time::Duration;

use log::{info, warn};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::{to_used, Detected, GpuLoads, ProcessLoads};
use crate::background_read;
use crate::config;
use cards::Card;
use feed::{Feed, Reading};
use reader::{CardUse, Task};

mod cards;
mod feed;
mod process;
mod reader;

pub use reader::run_if_asked;

/// The first PID namespace of a machine (`PROC_PID_INIT_INO` in the kernel's
/// `proc_ns.h`).
const INITIAL_PID_NAMESPACE: &str = "pid:[4026531836]";

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    gpu_count: usize,
    feed: Feed<Load>,
}

/// Reads what every process uses of the GPUs found at startup.
pub struct ProcessReader {
    feed: Feed<CardUse>,
}

/// Load of one GPU in percent.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub struct Load(u8);

impl Reading for Load {
    const TASK: Task = Task::Loads;
    const INTERVAL: Duration = config::STATS_INTERVAL;

    fn is_plausible(&self) -> bool {
        self.0 <= 100
    }
}

impl Reading for CardUse {
    const TASK: Task = Task::Processes;
    const INTERVAL: Duration = config::PROCESS_INTERVAL;

    fn is_plausible(&self) -> bool {
        self.used.iter().all(|(_, percent)| *percent <= 100)
    }
}

/// Finds the GPUs that can be read. On a machine without the NVIDIA driver this is
/// one look for a directory.
pub async fn find(
    tracker: &TaskTracker,
    shutdown: &CancellationToken,
) -> Detected<LoadReader, ProcessReader> {
    if !config::nvidia::is_enabled() {
        return Detected::default();
    }
    let (found, can_tell_processes) = background_read::ask("look for NVIDIA GPUs", || {
        (cards::find(Path::new("/")), sees_the_drivers_pids())
    })
    .await
    .unwrap_or_default();
    if found.is_empty() {
        return Detected::default();
    }
    if let Err(reason) = process::check_library().await {
        warn!("NVIDIA GPUs are left out: {}", reason);
        return Detected::default();
    }
    if !can_tell_processes {
        info!("The use of NVIDIA GPUs per process is not read inside a container");
    }
    let (cards, gpus): (Vec<Card>, Vec<_>) = found.into_iter().unzip();
    Detected {
        loads: Some(LoadReader {
            gpu_count: gpus.len(),
            feed: process::spawn(cards.clone(), tracker, shutdown.clone()),
        }),
        processes: can_tell_processes.then(|| ProcessReader {
            feed: process::spawn(cards, tracker, shutdown.clone()),
        }),
        gpus,
    }
}

/// Whether PIDs mean the same to the driver and to the engine. In a container with
/// PIDs of its own, which is the default, some drivers tell those of the host, others
/// translate some of them (`kern_perf_ctrl.c` in NVIDIA's open kernel module), so work
/// could be shown for the wrong program. Blocks.
fn sees_the_drivers_pids() -> bool {
    fs::read_link("/proc/self/ns/pid").is_ok_and(|namespace| is_initial(&namespace))
}

fn is_initial(pid_namespace: &Path) -> bool {
    pid_namespace == Path::new(INITIAL_PID_NAMESPACE)
}

impl LoadReader {
    /// The newest load of every GPU. Does not wait for the driver.
    pub fn read(&self) -> GpuLoads {
        match self.feed.newest() {
            Some(loads) => loads
                .into_iter()
                .map(|load| load.map(|Load(percent)| f32::from(percent)))
                .collect(),
            None => vec![None; self.gpu_count],
        }
    }
}

impl ProcessReader {
    /// The newest use of the GPUs. `None` if one of them does not tell, since any
    /// process could be using that one. Does not wait for the driver.
    pub fn read(&self) -> Option<ProcessLoads> {
        let cards: Vec<CardUse> = self.feed.newest()?.into_iter().collect::<Option<_>>()?;
        let shares = cards.iter().enumerate().flat_map(|(gpu, card)| {
            card.used
                .iter()
                .map(move |(pid, percent)| ((gpu, *pid), f64::from(*percent)))
        });
        Some(ProcessLoads {
            used: to_used(shares),
            unaccounted: cards.iter().flat_map(|card| card.unknown.clone()).collect(),
            hidden: Default::default(),
        })
    }
}

#[cfg(test)]
pub mod tests;
