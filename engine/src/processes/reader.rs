use std::collections::{HashMap, HashSet};

use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, ThreadKind};

use super::gpu_reads::GpuReads;
use super::memory::used_bytes;
use super::names::{clean_name, current_name};
use super::{ranking, ProcessOrder, ProcessSample};
use crate::config;
use crate::gpu::ProcessLoads;

const BYTES_PER_MB: u64 = 1_000_000;

/// A source of process readings. Reading blocks, so it belongs on the blocking
/// pool.
pub trait ReadProcesses: Send + 'static {
    /// Returns every process on the host, or nothing when the read failed.
    fn read(&mut self) -> Vec<ProcessSample>;
}

/// Reads the host's process table.
///
/// Owns its `System`, because CPU usage is measured between two refreshes of
/// the same instance and sharing one with the stats sampler would shorten the
/// interval of both.
pub struct SystemReader {
    system: System,
    sightings: Sightings,
    /// `None` where the GPU use of processes cannot be read.
    gpu: Option<GpuReads>,
}

/// The processes of the previous read, by PID.
#[derive(Default)]
struct Sightings(HashMap<u32, Sighting>);

/// How often a process has been read. The start time tells it apart from a
/// later process that was given the same PID.
#[derive(Clone, Copy)]
struct Sighting {
    start_time: u64,
    reads: u32,
}

/// The fields of a `sysinfo` process the list is built from.
struct RawProcess {
    pid: u32,
    name: String,
    cpu: f32,
    memory: u64,
    start_time: u64,
    run_time: u64,
}

impl SystemReader {
    pub fn new(gpu: Option<GpuReads>) -> Self {
        if let Some(gpu) = &gpu {
            gpu.reset();
        }
        Self {
            system: System::new(),
            sightings: Sightings::default(),
            gpu,
        }
    }
}

impl ReadProcesses for SystemReader {
    fn read(&mut self) -> Vec<ProcessSample> {
        if let Some(gpu) = &self.gpu {
            gpu.start();
        }
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::new().with_cpu().with_memory(),
        );

        let processes = self
            .system
            .processes()
            .values()
            .filter(|process| is_process(process.thread_kind()))
            .filter(|process| !is_idle_time(process.pid().as_u32()))
            .map(RawProcess::from);
        let mut samples = self.sightings.count(processes);
        if let Some(gpu) = &self.gpu {
            add_gpu_use(&mut samples, gpu.latest().as_ref());
        }
        update_listed_names(&mut samples, current_name);
        samples
    }
}

/// Fills in the GPU column. Without `loads` it is unknown for every process.
fn add_gpu_use(samples: &mut [ProcessSample], loads: Option<&ProcessLoads>) {
    for sample in samples {
        sample.gpu = Some(loads.and_then(|loads| loads.of(sample.pid)));
        sample.is_gpu_hidden = loads.is_some_and(|loads| loads.hidden.contains(&sample.pid));
    }
}

impl Sightings {
    /// Counts one more read and forgets the processes that are gone.
    fn count(&mut self, processes: impl Iterator<Item = RawProcess>) -> Vec<ProcessSample> {
        let mut seen = HashMap::with_capacity(self.0.len());
        let samples = processes
            .map(|raw| {
                let sighting = next_sighting(self.0.get(&raw.pid), raw.start_time);
                seen.insert(raw.pid, sighting);
                to_sample(raw, sighting.reads)
            })
            .collect();
        self.0 = seen;
        samples
    }
}

impl From<&Process> for RawProcess {
    fn from(process: &Process) -> Self {
        Self {
            pid: process.pid().as_u32(),
            name: process.name().to_string_lossy().into_owned(),
            cpu: process.cpu_usage(),
            memory: used_bytes(process),
            start_time: process.start_time(),
            run_time: process.run_time(),
        }
    }
}

/// `sysinfo` keeps the name a process had when it was first seen, so a start
/// script that turns into the real program would keep the script's name. Only
/// the processes that make it into a list are looked up again.
fn update_listed_names(
    samples: &mut [ProcessSample],
    current_name: impl Fn(u32) -> Option<String>,
) {
    let listed: HashSet<u32> = [ProcessOrder::Cpu, ProcessOrder::Ram, ProcessOrder::Gpu]
        .into_iter()
        .flat_map(|order| ranking::heaviest(samples, order))
        .map(|sample| sample.pid)
        .collect();
    for sample in samples.iter_mut().filter(|s| listed.contains(&s.pid)) {
        if let Some(name) = current_name(sample.pid) {
            sample.name = clean_name(&name);
        }
    }
}

/// On Linux `sysinfo` lists the threads of a program as processes of their
/// own. Kernel threads stay in the list, since a busy one is worth seeing.
fn is_process(thread_kind: Option<ThreadKind>) -> bool {
    thread_kind != Some(ThreadKind::Userland)
}

/// Windows lists the unused time of its cores as process 0.
fn is_idle_time(pid: u32) -> bool {
    cfg!(windows) && pid == 0
}

fn next_sighting(previous: Option<&Sighting>, start_time: u64) -> Sighting {
    let reads = previous
        .filter(|sighting| sighting.start_time == start_time)
        .map_or(0, |sighting| sighting.reads);
    Sighting {
        start_time,
        reads: reads.saturating_add(1),
    }
}

/// Separates "zero" from "not known", which `sysinfo` reports as 0 alike.
///
/// A start time of 0 means the engine has no right to look at the process. CPU
/// usage is 0 until the process has been read `PROCESS_READS_BEFORE_CPU`
/// times. No running program uses 0 bytes of memory.
fn to_sample(raw: RawProcess, reads: u32) -> ProcessSample {
    let is_readable = raw.start_time != 0;
    let has_cpu_reading =
        is_readable && reads >= config::PROCESS_READS_BEFORE_CPU && raw.cpu.is_finite();
    ProcessSample {
        pid: raw.pid,
        name: clean_name(&raw.name),
        cpu: has_cpu_reading.then(|| (raw.cpu * 10.0).round() / 10.0),
        ram: (raw.memory != 0).then(|| raw.memory.saturating_add(BYTES_PER_MB / 2) / BYTES_PER_MB),
        gpu: None,
        is_gpu_hidden: false,
        run_time: is_readable.then_some(raw.run_time),
    }
}

#[cfg(test)]
mod tests;
