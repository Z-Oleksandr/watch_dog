//! GPU load from the I/O Registry, through `gpu_registry`.
//!
//! Two values describe the load there, and each is wrong in a case the other
//! gets right, so the larger one is shown:
//! - The driver's own percentage starts over with every read of anybody, so it
//!   is often 0 while another monitor is running.
//! - The busy time of all clients loses the work of a program that closes its
//!   command queues between two reads.

use std::collections::HashMap;
use std::thread;
use std::time::Instant;

use gpu_registry::Accelerator;

use super::busy_time::BusyTime;
use super::{to_load, Gpu, GpuLoads};
use crate::config;

/// A client of one GPU: the GPU's position and the client's registry ID.
type ClientKey = (usize, u64);

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    accelerators: Vec<Accelerator>,
    busy_time: BusyTime<ClientKey>,
}

/// Finds the GPUs whose load can be read. Blocks.
pub fn detect() -> (Vec<Gpu>, Option<LoadReader>) {
    let accelerators: Vec<Accelerator> = gpu_registry::accelerators()
        .into_iter()
        .filter(is_readable)
        .collect();
    let gpus: Vec<Gpu> = accelerators
        .iter()
        .map(|accelerator| Gpu {
            name: accelerator.name(),
        })
        .collect();
    let reader = (!gpus.is_empty()).then(|| LoadReader {
        accelerators,
        busy_time: BusyTime::new(),
    });
    (gpus, reader)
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
        let busy_shares = busy_ns_by_client(&self.accelerators)
            .and_then(|busy_ns| self.busy_time.advance(Instant::now(), busy_ns))
            .map(|shares| total_by_gpu(&shares))
            .unwrap_or_default();

        utilizations
            .into_iter()
            .enumerate()
            .map(|(position, utilization)| {
                larger(utilization, busy_shares.get(&position).copied()).map(to_load)
            })
            .collect()
    }
}

/// The busy time of every client of every GPU. `None` if a list of clients
/// changed while it was read: a missing client would look new next time, and
/// all it ever did would count as done just then.
fn busy_ns_by_client(accelerators: &[Accelerator]) -> Option<HashMap<ClientKey, u64>> {
    let mut busy_ns = HashMap::new();
    for (position, accelerator) in accelerators.iter().enumerate() {
        for client in accelerator.clients()? {
            if let (Some(id), Some(busy)) = (client.id(), client.busy_ns()) {
                busy_ns.insert((position, id), busy);
            }
        }
    }
    Some(busy_ns)
}

fn total_by_gpu(shares: &HashMap<ClientKey, f64>) -> HashMap<usize, f64> {
    let mut totals = HashMap::new();
    for ((position, _), share) in shares {
        *totals.entry(*position).or_insert(0.0) += share;
    }
    totals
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
    fn clients_add_up_per_gpu() {
        let shares = HashMap::from([((0, 7), 10.0), ((0, 8), 30.0), ((1, 7), 5.0)]);
        assert_eq!(total_by_gpu(&shares), HashMap::from([(0, 40.0), (1, 5.0)]));
    }

    #[test]
    fn every_gpu_of_this_machine_has_a_load_at_its_first_read() {
        let (gpus, reader) = detect();
        let Some(mut reader) = reader else {
            assert!(gpus.is_empty());
            return;
        };
        let loads = reader.read().expect("the load can be read");
        assert_eq!(loads.len(), gpus.len());
        assert!(loads
            .iter()
            .flatten()
            .all(|load| (0.0..=100.0).contains(load)));
    }
}
