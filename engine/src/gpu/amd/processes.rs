//! What each process uses of an AMD GPU, from the files it has open.
//!
//! The driver adds up the GPU time of every client in `/proc/<pid>/fdinfo`, in
//! the format of <https://docs.kernel.org/gpu/drm-usage-stats.html>. Reading it
//! needs the right to inspect the process: without `CAP_SYS_PTRACE`, which root
//! lacks in most containers, that is only the engine's own user. It does not
//! wake the GPU.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

use log::debug;

use super::super::busy_time::BusyTime;
use super::super::{to_used, ProcessLoads};
use crate::config;

/// Programs that compute with ROCm open this. Their work is missing from the
/// times of the DRM clients.
const ROCM_NODE: &str = "/dev/kfd";

/// A client: the GPU's position and the number the driver gave it.
type ClientKey = (usize, u64);

/// One engine as used by one client: the GPU's position, the client and the
/// engine's name.
type EngineKey = (usize, u64, String);

/// Reads what every process uses of the GPUs found at startup.
pub struct ProcessReader {
    proc_dir: PathBuf,
    /// The position of the GPU behind every node.
    nodes: HashMap<PathBuf, usize>,
    processes: HashMap<u32, Process>,
    /// The clients of the previous read.
    clients: HashSet<ClientKey>,
    reads_until_search: u32,
    busy_time: BusyTime<EngineKey>,
}

/// What the last search found out about a process.
#[derive(Default)]
struct Process {
    gpu_files: Vec<GpuFile>,
    is_unaccounted: bool,
    is_hidden: bool,
}

/// An open GPU file: where its usage is told and the GPU's position.
struct GpuFile {
    info: PathBuf,
    gpu: usize,
}

/// The GPU time of one client, by engine.
#[derive(Debug, PartialEq)]
struct Usage {
    client: u64,
    busy_ns: Vec<(String, u64)>,
}

impl ProcessReader {
    pub fn new(proc_dir: &Path, nodes: HashMap<PathBuf, usize>) -> Self {
        ProcessReader {
            proc_dir: proc_dir.to_path_buf(),
            nodes,
            processes: HashMap::new(),
            clients: HashSet::new(),
            reads_until_search: 0,
            busy_time: BusyTime::holding_the_highest(),
        }
    }

    /// Reads every GPU client once. `None` if there is no recent read to compare
    /// with. Blocks.
    pub fn read(&mut self) -> Result<Option<ProcessLoads>, String> {
        self.read_at(Instant::now())
    }

    fn read_at(&mut self, now: Instant) -> Result<Option<ProcessLoads>, String> {
        let known_before: HashSet<u32> = self.processes.keys().copied().collect();
        self.update_processes(now)?;

        let mut unaccounted = self.pids_of(|process| process.is_unaccounted);
        let mut owners: HashMap<ClientKey, u32> = HashMap::new();
        let mut busy_ns: HashMap<EngineKey, u64> = HashMap::new();
        for (pid, file) in self.gpu_files() {
            let usage = fs::read_to_string(&file.info).map(|info| parse_usage(&info));
            let usage = match usage {
                Ok(Some(usage)) => usage,
                Ok(None) => {
                    unaccounted.insert(pid);
                    continue;
                }
                Err(_) => continue,
            };
            let client = (file.gpu, usage.client);
            if owners.contains_key(&client) {
                continue;
            }
            owners.insert(client, pid);
            for (engine, busy) in usage.busy_ns {
                busy_ns.insert((file.gpu, usage.client, engine), busy);
            }
        }

        unaccounted.extend(self.found_late(&owners, &known_before));
        let shares = self.busy_time.advance(now, busy_ns);
        self.clients = owners.keys().copied().collect();
        Ok(shares.map(|shares| ProcessLoads {
            used: to_used(busiest_engines(shares, &owners).into_iter()),
            unaccounted,
            hidden: self.pids_of(|process| process.is_hidden),
        }))
    }

    /// Processes with a client that may be older than the previous read, because
    /// they were there already and nobody had looked for it. How much of its time
    /// belongs to this interval is not known.
    fn found_late<'a>(
        &'a self,
        owners: &'a HashMap<ClientKey, u32>,
        known_before: &'a HashSet<u32>,
    ) -> impl Iterator<Item = u32> + 'a {
        owners
            .iter()
            .filter(|(client, pid)| !self.clients.contains(client) && known_before.contains(pid))
            .map(|(_, pid)| *pid)
    }

    /// Looks through the open files of new processes, and now and then of all.
    fn update_processes(&mut self, now: Instant) -> Result<(), String> {
        let pids = self.list_pids()?;
        if self.reads_until_search == 0 || !self.busy_time.has_baseline(now) {
            self.reads_until_search = config::GPU_FILE_SEARCH_EVERY_N_READS;
            self.processes.clear();
        }
        self.reads_until_search -= 1;

        self.processes.retain(|pid, _| pids.contains(pid));
        for pid in pids {
            if !self.processes.contains_key(&pid) {
                let process = self.search(pid);
                self.processes.insert(pid, process);
            }
        }
        Ok(())
    }

    fn list_pids(&self) -> Result<HashSet<u32>, String> {
        let entries = fs::read_dir(&self.proc_dir).map_err(|e| e.to_string())?;
        Ok(entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect())
    }

    fn search(&self, pid: u32) -> Process {
        let dir = self.proc_dir.join(pid.to_string());
        let files = match fs::read_dir(dir.join("fd")) {
            Ok(files) => files,
            Err(e) => {
                return Process {
                    is_hidden: e.kind() == ErrorKind::PermissionDenied && has_memory(&dir),
                    ..Process::default()
                }
            }
        };

        let mut process = Process::default();
        for file in files.flatten() {
            let target = match fs::read_link(file.path()) {
                Ok(target) => target,
                Err(e) => {
                    process.is_hidden |= e.kind() == ErrorKind::PermissionDenied;
                    continue;
                }
            };
            if target == Path::new(ROCM_NODE) {
                process.is_unaccounted = true;
            }
            let Some(gpu) = self.nodes.get(&target) else {
                continue;
            };
            let info = dir.join("fdinfo").join(file.file_name());
            match fs::read_to_string(&info).map(|info| parse_usage(&info)) {
                Ok(Some(_)) => process.gpu_files.push(GpuFile { info, gpu: *gpu }),
                Ok(None) => process.is_unaccounted = true,
                Err(e) => debug!("A GPU file was closed while it was read: {}", e),
            }
        }
        process
    }

    /// Every open GPU file with its process, highest PID first. A client can be
    /// open in several processes and is counted for the first. That is usually the
    /// one that uses it: `systemd` opens the GPU for a desktop and hands it on.
    fn gpu_files(&self) -> Vec<(u32, &GpuFile)> {
        let mut files: Vec<(u32, &GpuFile)> = self
            .processes
            .iter()
            .flat_map(|(pid, process)| process.gpu_files.iter().map(|file| (*pid, file)))
            .collect();
        files.sort_by_key(|(pid, _)| Reverse(*pid));
        files
    }

    fn pids_of(&self, has_property: fn(&Process) -> bool) -> HashSet<u32> {
        self.processes
            .iter()
            .filter(|(_, process)| has_property(process))
            .map(|(pid, _)| *pid)
            .collect()
    }
}

/// Kernel threads have no memory of their own. Nobody may look at their files,
/// but they do not hide any GPU work either.
fn has_memory(process_dir: &Path) -> bool {
    fs::read_to_string(process_dir.join("statm")).is_ok_and(|pages| !pages.starts_with("0 "))
}

/// The share of the busiest engine per GPU and process. The engines of a GPU
/// work side by side, so adding them up could give more than all of its time.
fn busiest_engines(
    shares: HashMap<EngineKey, f64>,
    owners: &HashMap<ClientKey, u32>,
) -> HashMap<(usize, u32), f64> {
    let mut by_engine: HashMap<(usize, u32, String), f64> = HashMap::new();
    for ((gpu, client, engine), share) in shares {
        if let Some(pid) = owners.get(&(gpu, client)) {
            *by_engine.entry((gpu, *pid, engine)).or_default() += share;
        }
    }
    let mut busiest: HashMap<(usize, u32), f64> = HashMap::new();
    for ((gpu, pid, _), share) in by_engine {
        let highest = busiest.entry((gpu, pid)).or_default();
        *highest = highest.max(share);
    }
    busiest
}

/// Reads the `drm-` keys. `None` without a client, as in kernels before 5.19, whose
/// format has no times either. An engine with a capacity stands for that many equal
/// ones, whose times are added up.
fn parse_usage(info: &str) -> Option<Usage> {
    let mut client = None;
    let mut times: Vec<(&str, u64)> = Vec::new();
    let mut capacities: HashMap<&str, u64> = HashMap::new();

    for (key, value) in info.lines().filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        if key == "drm-client-id" {
            client = value.parse().ok();
        } else if let Some(engine) = key.strip_prefix("drm-engine-capacity-") {
            capacities.extend(value.parse().ok().map(|capacity| (engine, capacity)));
        } else if let Some(engine) = key.strip_prefix("drm-engine-") {
            let busy = value.strip_suffix("ns").map(str::trim);
            times.extend(
                busy.and_then(|busy| busy.parse().ok())
                    .map(|busy| (engine, busy)),
            );
        }
    }

    Some(Usage {
        client: client?,
        busy_ns: times
            .into_iter()
            .map(|(engine, busy)| {
                let capacity = capacities.get(engine).copied().unwrap_or(1).max(1);
                (engine.to_string(), busy / capacity)
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests;
