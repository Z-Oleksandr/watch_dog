//! The GPUs of a Linux machine: first the AMD ones, then the NVIDIA ones.

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::{amd, nvidia, Detected, GpuLoads, ProcessLoads};
use crate::background_read;

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    amd: Option<amd::LoadReader>,
    amd_count: usize,
    nvidia: Option<nvidia::LoadReader>,
}

/// Reads what every process uses of the GPUs found at startup.
pub struct ProcessReader {
    amd: Option<amd::ProcessReader>,
    nvidia: Option<nvidia::ProcessReader>,
}

/// Finds the GPUs whose load can be read.
pub async fn find(tracker: &TaskTracker, shutdown: &CancellationToken) -> Detected {
    let amd = background_read::ask("look for an AMD GPU", amd::detect)
        .await
        .unwrap_or_default();
    combine(amd, nvidia::find(tracker, shutdown).await)
}

/// The use per process is only offered if all GPUs tell it: without one of them a
/// process that keeps it busy would seem to do nothing.
fn combine(
    amd: Detected<amd::LoadReader, amd::ProcessReader>,
    nvidia: Detected<nvidia::LoadReader, nvidia::ProcessReader>,
) -> Detected {
    let amd_count = amd.gpus.len();
    let all_tell_processes = amd.loads.is_some() == amd.processes.is_some()
        && nvidia.loads.is_some() == nvidia.processes.is_some();
    let has_gpu = amd.loads.is_some() || nvidia.loads.is_some();
    Detected {
        gpus: amd.gpus.into_iter().chain(nvidia.gpus).collect(),
        loads: has_gpu.then_some(LoadReader {
            amd: amd.loads,
            amd_count,
            nvidia: nvidia.loads,
        }),
        processes: (has_gpu && all_tell_processes).then_some(ProcessReader {
            amd: amd.processes,
            nvidia: nvidia.processes,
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

impl ProcessReader {
    /// Reads every GPU once. `None` unless the use of all of them is known. Blocks.
    pub fn read(&mut self) -> Result<Option<ProcessLoads>, String> {
        let nvidia = self.nvidia.as_ref().map(nvidia::ProcessReader::read);
        let amd = self
            .amd
            .as_mut()
            .map(amd::ProcessReader::read)
            .transpose()?;
        Ok(match (amd, nvidia) {
            (Some(amd), Some(nvidia)) => amd.zip(nvidia).map(|(amd, nvidia)| add(amd, nvidia)),
            (Some(loads), None) | (None, Some(loads)) => loads,
            (None, None) => None,
        })
    }
}

fn add(mut sum: ProcessLoads, other: ProcessLoads) -> ProcessLoads {
    for (pid, percent) in other.used {
        *sum.used.entry(pid).or_default() += percent;
    }
    sum.unaccounted.extend(other.unaccounted);
    sum.hidden.extend(other.hidden);
    sum
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::super::Gpu;
    use super::*;

    const CARD: &str = "0000:03:00.0";

    #[test]
    fn amd_gpus_come_first() {
        let system = amd::tests::FakeSystem::new().with_card(0, CARD);
        let mut detected = combine(system.detect(), nvidia::tests::detected(42, true));
        let nvidia = Gpu::named("NVIDIA GeForce RTX 3060");
        assert_eq!(detected.gpus, vec![Gpu { name: None }, nvidia]);
        let loads = detected.loads.as_mut().expect("there are GPUs").read();
        assert_eq!(loads, Ok(vec![Some(0.0), Some(42.0)]));
    }

    #[test]
    fn the_use_per_process_needs_every_maker_that_is_there() {
        let amd = || {
            let system = amd::tests::FakeSystem::new().with_card(0, CARD);
            system.detect()
        };
        let nvidia = nvidia::tests::detected;
        let is_offered = |amd, nvidia| combine(amd, nvidia).processes.is_some();
        assert!(is_offered(amd(), nvidia(0, true)));
        assert!(!is_offered(amd(), nvidia(0, false)));
        assert!(!is_offered(Detected::default(), nvidia(0, false)));
        assert!(is_offered(Detected::default(), nvidia(0, true)));
        assert!(is_offered(amd(), Detected::default()));
        assert!(!is_offered(Detected::default(), Detected::default()));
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

    #[test]
    fn a_process_adds_up_over_the_makers() {
        let amd = ProcessLoads {
            used: HashMap::from([(1, 10.5), (2, 3.0)]),
            unaccounted: HashSet::from([3]),
            hidden: HashSet::from([4]),
        };
        let nvidia = ProcessLoads {
            used: HashMap::from([(1, 40.0), (3, 5.0)]),
            unaccounted: HashSet::from([5]),
            hidden: HashSet::new(),
        };
        let sum = add(amd, nvidia);
        let shown: Vec<Option<f32>> = (1..=6).map(|pid| sum.of(pid)).collect();
        assert_eq!(
            shown,
            vec![Some(50.5), Some(3.0), None, None, None, Some(0.0)]
        );
    }
}
