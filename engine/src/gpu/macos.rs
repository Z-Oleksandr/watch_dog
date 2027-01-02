//! GPU load from the I/O Registry, through `gpu_registry`.
//!
//! Two values describe the load there, and each is wrong in a case the other
//! gets right, so the larger one is shown:
//! - The driver's own percentage starts over with every read of anybody, so it
//!   is often 0 while another monitor is running.
//! - The busy time of all clients loses the work of a program that closes its
//!   command queues between two reads.
//!
//! What a single process uses is known from the busy time alone. While several
//! programs use the GPU at once, macOS books the time in which their work
//! overlaps on only one of them, so a process can have used more than it says.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use gpu_registry::{Accelerator, Client};

use super::busy_time::BusyTime;
use super::{to_load, to_used, Detected, Gpu, GpuLoads, ProcessLoads};
use crate::config;

/// A client of one GPU: the GPU's position and the client's registry ID.
type ClientKey = (usize, u64);

/// What one client has used so far, and of which process it is.
struct ClientUse {
    key: ClientKey,
    pid: Option<u32>,
    busy_ns: Option<u64>,
}

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    accelerators: Arc<Vec<Accelerator>>,
    busy_time: BusyTime<ClientKey>,
}

/// Reads what every process uses of the GPUs found at startup.
pub struct ProcessReader {
    accelerators: Arc<Vec<Accelerator>>,
    busy_time: BusyTime<ClientKey>,
}

/// Finds the GPUs whose load can be read. Blocks.
pub fn detect() -> Detected {
    let accelerators: Vec<Accelerator> = gpu_registry::accelerators()
        .into_iter()
        .filter(is_readable)
        .collect();
    if accelerators.is_empty() {
        return Detected::default();
    }
    let gpus = accelerators
        .iter()
        .map(|accelerator| Gpu {
            name: accelerator.name(),
        })
        .collect();
    let accelerators = Arc::new(accelerators);
    Detected {
        gpus,
        loads: Some(LoadReader {
            accelerators: Arc::clone(&accelerators),
            busy_time: BusyTime::new(),
        }),
        processes: Some(ProcessReader {
            accelerators,
            busy_time: BusyTime::new(),
        }),
    }
}

fn is_readable(accelerator: &Accelerator) -> bool {
    accelerator.utilization().is_some() || total_busy_ns(accelerator).is_some()
}

fn total_busy_ns(accelerator: &Accelerator) -> Option<u64> {
    accelerator
        .clients()?
        .iter()
        .filter_map(|client| client.busy_ns())
        .reduce(u64::saturating_add)
}

impl LoadReader {
    /// Reads every GPU once. Blocks, after a pause for `GPU_FIRST_INTERVAL`.
    pub fn read(&mut self) -> Result<GpuLoads, String> {
        if !self.busy_time.has_baseline(Instant::now()) {
            self.measure();
            thread::sleep(config::GPU_FIRST_INTERVAL);
        }
        let loads = self.measure();
        if loads.iter().all(Option::is_none) {
            return Err("the system reports no load".to_string());
        }
        Ok(loads)
    }

    fn measure(&mut self) -> GpuLoads {
        let utilizations: Vec<Option<f64>> = self
            .accelerators
            .iter()
            .map(Accelerator::utilization)
            .collect();
        let busy_shares = read_clients(&self.accelerators, |_| None)
            .and_then(|clients| self.busy_time.advance(Instant::now(), busy_times(&clients)))
            .map(|shares| total_by_gpu(&shares))
            .unwrap_or_default();

        larger_loads(&utilizations, &busy_shares)
    }
}

impl ProcessReader {
    /// Reads every client once. `None` if there is no recent read to compare
    /// with. Blocks.
    pub fn read(&mut self) -> Result<Option<ProcessLoads>, String> {
        let clients = read_clients(&self.accelerators, Client::pid)
            .ok_or("the list of GPU clients was cut short")?;
        let shares = self.busy_time.advance(Instant::now(), busy_times(&clients));
        Ok(shares.map(|shares| loads_by_process(&clients, &shares)))
    }
}

/// Every client of every GPU. `pid_of` tells the process, for who needs it. `None`
/// if a list was cut short: a missing client would look new next time, and all it
/// ever did would count as done just then.
fn read_clients(
    accelerators: &[Accelerator],
    pid_of: fn(&Client) -> Option<u32>,
) -> Option<Vec<ClientUse>> {
    let mut clients = Vec::new();
    for (position, accelerator) in accelerators.iter().enumerate() {
        clients.extend(accelerator.clients()?.iter().filter_map(|client| {
            Some(ClientUse {
                key: (position, client.id()?),
                pid: pid_of(client),
                busy_ns: client.busy_ns(),
            })
        }));
    }
    Some(clients)
}

fn busy_times(clients: &[ClientUse]) -> HashMap<ClientKey, u64> {
    clients
        .iter()
        .filter_map(|client| Some((client.key, client.busy_ns?)))
        .collect()
}

/// A client without a busy time leaves the use of its process unknown. One whose
/// program has just ended has no process either and is left out.
fn loads_by_process(clients: &[ClientUse], shares: &HashMap<ClientKey, f64>) -> ProcessLoads {
    let used = clients.iter().filter_map(|client| {
        let (position, _) = client.key;
        Some(((position, client.pid?), *shares.get(&client.key)?))
    });
    ProcessLoads {
        used: to_used(used),
        unaccounted: clients
            .iter()
            .filter(|client| client.busy_ns.is_none())
            .filter_map(|client| client.pid)
            .collect(),
        ..ProcessLoads::default()
    }
}

fn total_by_gpu(shares: &HashMap<ClientKey, f64>) -> HashMap<usize, f64> {
    let mut totals = HashMap::new();
    for ((position, _), share) in shares {
        *totals.entry(*position).or_insert(0.0) += share;
    }
    totals
}

/// The larger value of every GPU, in the order of `utilizations`.
fn larger_loads(utilizations: &[Option<f64>], busy_shares: &HashMap<usize, f64>) -> GpuLoads {
    utilizations
        .iter()
        .enumerate()
        .map(|(position, utilization)| {
            larger(*utilization, busy_shares.get(&position).copied()).map(to_load)
        })
        .collect()
}

fn larger(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    a.into_iter().chain(b).reduce(f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_larger_value_counts() {
        assert_eq!(larger(Some(0.0), Some(64.0)), Some(64.0));
        assert_eq!(larger(Some(96.0), Some(71.0)), Some(96.0));
        assert_eq!(larger(None, Some(40.0)), Some(40.0));
        assert_eq!(larger(None, None), None);
    }

    #[test]
    fn every_gpu_shows_the_larger_of_its_own_two_values() {
        let utilizations = [Some(0.0), Some(96.0), None, None];
        let busy_shares = HashMap::from([(0, 64.0), (1, 71.0), (2, 140.0)]);
        assert_eq!(
            larger_loads(&utilizations, &busy_shares),
            vec![Some(64.0), Some(96.0), Some(100.0), None]
        );
    }

    #[test]
    fn clients_add_up_per_gpu() {
        let shares = HashMap::from([((0, 7), 10.0), ((0, 8), 30.0), ((1, 7), 5.0)]);
        assert_eq!(total_by_gpu(&shares), HashMap::from([(0, 40.0), (1, 5.0)]));
    }

    #[test]
    fn every_process_has_what_its_own_clients_used() {
        let client = |id, pid, busy_ns| ClientUse {
            key: (0, id),
            pid,
            busy_ns,
        };
        let clients = [
            client(7, Some(70), Some(1)),
            client(8, Some(70), Some(1)),
            client(9, Some(90), Some(1)),
            client(10, Some(100), None),
            client(11, None, None),
        ];
        assert_eq!(busy_times(&clients).len(), 3);
        let shares = HashMap::from([((0, 7), 10.0), ((0, 8), 30.0), ((0, 9), 5.0)]);
        let loads = loads_by_process(&clients, &shares);
        assert_eq!(
            [70, 90, 100, 110].map(|pid| loads.of(pid)),
            [Some(40.0), Some(5.0), None, Some(0.0)]
        );
    }

    #[test]
    fn every_gpu_of_this_machine_has_a_load_at_its_first_read() {
        let Detected { gpus, loads, .. } = detect();
        let Some(mut reader) = loads else {
            assert!(gpus.is_empty());
            return;
        };
        let started = Instant::now();
        let loads = reader.read().expect("the load can be read");
        assert!(started.elapsed() >= config::GPU_FIRST_INTERVAL);
        assert_eq!(loads.len(), gpus.len());
        assert!(loads
            .iter()
            .flatten()
            .all(|load| (0.0..=100.0).contains(load)));
    }

    #[test]
    fn the_processes_of_this_machine_have_a_load_from_the_second_read_on() {
        let Detected {
            gpus, processes, ..
        } = detect();
        let Some(mut reader) = processes else {
            return;
        };
        let started = Instant::now();
        let mut reads = Vec::new();
        while reads.len() < 2 && started.elapsed() < config::GPU_BASELINE_LIMIT {
            reads.extend(reader.read());
            thread::sleep(config::GPU_FIRST_INTERVAL);
        }
        let limit = 100.0 * gpus.len() as f32;
        assert_eq!(reads.first(), Some(&None));
        let loads = reads
            .pop()
            .flatten()
            .expect("the second read has a baseline");
        assert!(loads.used.values().all(|load| (0.0..=limit).contains(load)));
    }
}
