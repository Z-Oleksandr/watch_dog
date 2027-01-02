//! The GPUs of a Linux machine: first the AMD ones, then the NVIDIA ones.

use std::convert::Infallible;

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::{amd, nvidia, Detected, GpuLoads};
use crate::background_read;

pub use amd::ProcessReader;

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    amd: Option<amd::LoadReader>,
    amd_count: usize,
    nvidia: Option<nvidia::LoadReader>,
}

/// Finds the GPUs whose load can be read.
pub async fn find(tracker: &TaskTracker, shutdown: &CancellationToken) -> Detected {
    let amd = background_read::ask("look for an AMD GPU", amd::detect)
        .await
        .unwrap_or_default();
    combine(amd, nvidia::find(tracker, shutdown).await)
}

/// The use per process is only offered without an NVIDIA GPU, which does not tell
/// it yet: a process that keeps that one busy would seem to do nothing.
fn combine(
    amd: Detected<amd::LoadReader, amd::ProcessReader>,
    nvidia: Detected<nvidia::LoadReader, Infallible>,
) -> Detected {
    let amd_count = amd.gpus.len();
    let has_gpu = amd.loads.is_some() || nvidia.loads.is_some();
    Detected {
        gpus: amd.gpus.into_iter().chain(nvidia.gpus).collect(),
        processes: amd.processes.filter(|_| nvidia.loads.is_none()),
        loads: has_gpu.then_some(LoadReader {
            amd: amd.loads,
            amd_count,
            nvidia: nvidia.loads,
        }),
    }
}

impl LoadReader {
    /// Reads every GPU once. Fails if there is no reading at all. Blocks.
    pub fn read(&mut self) -> Result<GpuLoads, String> {
        let amd = self.amd.as_mut().map(amd::LoadReader::read);
        let nvidia = self.nvidia.as_ref().map(nvidia::LoadReader::read);
        join(
            amd.unwrap_or_else(|| Ok(Vec::new())),
            self.amd_count,
            nvidia.unwrap_or_default(),
        )
    }
}

/// The loads of all GPUs. AMD GPUs that could not be read keep their places, unless
/// there is no other reading either.
fn join(
    amd: Result<GpuLoads, String>,
    amd_count: usize,
    nvidia: GpuLoads,
) -> Result<GpuLoads, String> {
    let amd = match amd {
        Err(e) if nvidia.iter().all(Option::is_none) => return Err(e),
        amd => amd.unwrap_or_else(|_| vec![None; amd_count]),
    };
    Ok(amd.into_iter().chain(nvidia).collect())
}

#[cfg(test)]
mod tests {
    use super::super::Gpu;
    use super::*;

    const CARD: &str = "0000:03:00.0";

    #[test]
    fn amd_gpus_come_first() {
        let system = amd::tests::FakeSystem::new().with_card(0, CARD);
        let mut detected = combine(system.detect(), nvidia::tests::detected(42));
        let nvidia = Gpu::named("NVIDIA GeForce RTX 3060");
        assert_eq!(detected.gpus, vec![Gpu { name: None }, nvidia]);
        let loads = detected.loads.as_mut().expect("there are GPUs").read();
        assert_eq!(loads, Ok(vec![Some(0.0), Some(42.0)]));
    }

    #[test]
    fn one_maker_is_shown_while_the_other_does_not_answer() {
        let failed = || Err("no reading".to_string());
        assert_eq!(
            join(Ok(vec![Some(5.0)]), 1, vec![None]),
            Ok(vec![Some(5.0), None])
        );
        assert_eq!(
            join(failed(), 2, vec![Some(7.0)]),
            Ok(vec![None, None, Some(7.0)])
        );
        assert_eq!(join(failed(), 1, vec![None]), failed());
    }
}
