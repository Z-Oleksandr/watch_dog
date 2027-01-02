//! NVIDIA GPUs on Linux, through NVIDIA's own library (NVML), which comes with the
//! driver. It is loaded in a process of its own, see `reader`.
//! See <https://docs.nvidia.com/deploy/nvml-api/>.

use std::convert::Infallible;
use std::path::Path;
use std::time::Duration;

use log::warn;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::{Detected, GpuLoads};
use crate::background_read;
use crate::config;
use cards::Card;
use feed::{Feed, Reading};
use reader::Task;

mod cards;
mod feed;
mod process;
mod reader;

pub use reader::run_if_asked;

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    gpu_count: usize,
    feed: Feed<Load>,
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

/// Finds the GPUs that can be read. On a machine without the NVIDIA driver this is
/// one look for a directory.
pub async fn find(
    tracker: &TaskTracker,
    shutdown: &CancellationToken,
) -> Detected<LoadReader, Infallible> {
    if !config::nvidia::is_enabled() {
        return Detected::default();
    }
    let found = background_read::ask("look for NVIDIA GPUs", || cards::find(Path::new("/")))
        .await
        .unwrap_or_default();
    if found.is_empty() {
        return Detected::default();
    }
    if let Err(reason) = process::check_library().await {
        warn!("NVIDIA GPUs are left out: {}", reason);
        return Detected::default();
    }
    let (cards, gpus): (Vec<Card>, Vec<_>) = found.into_iter().unzip();
    Detected {
        loads: Some(LoadReader {
            gpu_count: gpus.len(),
            feed: process::spawn(cards, tracker, shutdown.clone()),
        }),
        processes: None,
        gpus,
    }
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

#[cfg(test)]
pub mod tests;
