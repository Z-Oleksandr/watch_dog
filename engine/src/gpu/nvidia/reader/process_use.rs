//! What each process uses of an NVIDIA GPU, as the driver's samples tell it.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use nvml_wrapper::error::NvmlError;
use nvml_wrapper::struct_wrappers::device::{ProcessInfo, ProcessUtilizationSample};
use nvml_wrapper::{Device, Nvml};
use serde::{Deserialize, Serialize};

use super::{known_or_first_error, open, report_every, to_percent};
use crate::config::{self, nvidia};

/// Stands for "no process" in the driver's samples (`NV2080_GPUMON_PID_INVALID`).
const NO_PID: u32 = u32::MAX;

/// What the processes use of one GPU.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct CardUse {
    /// PIDs with their percentage of the GPU's time.
    pub used: Vec<(u32, u8)>,
    /// PIDs of programs that use the GPU to an unknown extent.
    pub unknown: Vec<u32>,
}

/// Prints what the processes use of every GPU until nobody takes it any more.
pub fn report(nvml: &Nvml, addresses: &[String]) -> Result<(), String> {
    let devices = open(nvml, addresses);
    let mut reports_drawing = vec![false; devices.len()];
    report_every(config::PROCESS_INTERVAL, || {
        known_or_first_error(
            devices
                .iter()
                .zip(&mut reports_drawing)
                .map(|(device, reports_drawing)| read_card_use(device.as_ref()?, reports_drawing)),
        )
    })
}

fn read_card_use(device: &Device, reports_drawing: &mut bool) -> Result<CardUse, String> {
    let since = unix_time_us().saturating_sub(nvidia::SAMPLE_WINDOW.as_micros() as u64);
    Ok(card_use(
        &samples_of(device.process_utilization_stats(since))?,
        since,
        &pids_of(device.running_graphics_processes())?,
        &pids_of(device.running_compute_processes())?,
        reports_drawing,
    ))
}

/// The driver answers "not found" if no process has used the GPU.
fn samples_of(
    answer: Result<Vec<ProcessUtilizationSample>, NvmlError>,
) -> Result<Vec<ProcessUtilizationSample>, String> {
    match answer {
        Err(NvmlError::NotFound) => Ok(Vec::new()),
        answer => answer.map_err(|e| e.to_string()),
    }
}

/// Empty for drivers before 510, which lack this version of the call. They always
/// report what programs that draw use, so the list is not needed there.
fn pids_of(answer: Result<Vec<ProcessInfo>, NvmlError>) -> Result<HashSet<u32>, String> {
    match answer {
        Err(NvmlError::FailedToLoadSymbol(_)) => Ok(HashSet::new()),
        answer => Ok(answer
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|process| process.pid)
            .collect()),
    }
}

/// The use per process, each with the share of its busiest part: computing and
/// drawing, encoding, or decoding. The driver sends one sample per process for the
/// time asked for (`nvmlDeviceGetProcessUtilization` in `nvml.h`).
///
/// A sample that cannot be right makes its process unknown. Old drivers return some
/// for no process, or for processes that are gone
/// (<https://github.com/Syllo/nvtop/issues/110>).
///
/// Since driver 595 the samples can lack the programs that draw
/// (<https://github.com/obs-rust/obs-studio/pull/1233>). Without a sample these are
/// unknown until `reports_drawing` has become true through a sample of one that does
/// not compute as well.
fn card_use(
    samples: &[ProcessUtilizationSample],
    since: u64,
    drawing: &HashSet<u32>,
    computing: &HashSet<u32>,
    reports_drawing: &mut bool,
) -> CardUse {
    let mut used: HashMap<u32, u8> = HashMap::new();
    let mut unknown: HashSet<u32> = HashSet::new();
    for sample in samples {
        if sample.pid == 0 || sample.pid == NO_PID {
            continue;
        }
        let busiest = sample.sm_util.max(sample.enc_util).max(sample.dec_util);
        match to_percent(busiest).filter(|_| sample.timestamp >= since) {
            Some(percent) => {
                used.insert(sample.pid, percent);
            }
            None => {
                unknown.insert(sample.pid);
            }
        }
    }
    *reports_drawing |= drawing
        .difference(computing)
        .any(|pid| used.contains_key(pid));
    if !*reports_drawing {
        unknown.extend(drawing.iter().filter(|pid| !used.contains_key(pid)));
    }
    CardUse {
        used: used.into_iter().collect(),
        unknown: unknown.into_iter().collect(),
    }
}

/// The driver stamps its samples with this clock.
fn unix_time_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_micros() as u64)
}

#[cfg(test)]
mod tests;
