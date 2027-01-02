use std::cmp::Ordering;

use super::{ProcessOrder, ProcessSample};
use crate::config;

/// Returns the heaviest processes in the given order, at most
/// `PROCESS_LIST_ROWS` of them.
///
/// Each order is ranked from the complete list: the heaviest by RAM are often
/// not among the heaviest by CPU. Unknown values come last, and ties are
/// resolved by another value and the PID so that equal rows keep their place
/// from one frame to the next.
pub fn heaviest(samples: &[ProcessSample], order: ProcessOrder) -> Vec<&ProcessSample> {
    let mut ranked: Vec<&ProcessSample> = samples.iter().collect();
    ranked.sort_unstable_by(|a, b| {
        let by_value = match order {
            ProcessOrder::Cpu => by_cpu(a, b).then_with(|| by_ram(a, b)),
            ProcessOrder::Ram => by_ram(a, b).then_with(|| by_cpu(a, b)),
            ProcessOrder::Gpu => by_gpu(a, b).then_with(|| by_cpu(a, b)),
        };
        by_value.then_with(|| a.pid.cmp(&b.pid))
    });
    ranked.truncate(config::PROCESS_LIST_ROWS);
    ranked
}

fn by_cpu(a: &ProcessSample, b: &ProcessSample) -> Ordering {
    descending(a.cpu, b.cpu, f32::total_cmp)
}

fn by_ram(a: &ProcessSample, b: &ProcessSample) -> Ordering {
    descending(a.ram, b.ram, u64::cmp)
}

fn by_gpu(a: &ProcessSample, b: &ProcessSample) -> Ordering {
    descending(a.gpu.flatten(), b.gpu.flatten(), f32::total_cmp)
}

fn descending<T>(a: Option<T>, b: Option<T>, compare: fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => compare(&b, &a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::tests::sample;

    fn pids(samples: &[ProcessSample], order: ProcessOrder) -> Vec<u32> {
        heaviest(samples, order).iter().map(|s| s.pid).collect()
    }

    #[test]
    fn the_top_by_ram_includes_a_process_missing_from_the_top_by_cpu() {
        let mut samples: Vec<ProcessSample> = (1..=50)
            .map(|pid| sample(pid, Some(10.0), Some(10)))
            .collect();
        samples.push(sample(99, Some(0.0), Some(9000)));
        assert!(!pids(&samples, ProcessOrder::Cpu).contains(&99));
        assert_eq!(pids(&samples, ProcessOrder::Ram).first(), Some(&99));
    }

    #[test]
    fn the_top_by_gpu_includes_a_process_missing_from_the_others() {
        let mut samples: Vec<ProcessSample> = (1..=50)
            .map(|pid| ProcessSample {
                gpu: Some(Some(0.0)),
                ..sample(pid, Some(10.0), Some(10))
            })
            .collect();
        samples.push(ProcessSample {
            gpu: Some(Some(3.5)),
            ..sample(99, Some(0.0), Some(1))
        });
        assert!(!pids(&samples, ProcessOrder::Cpu).contains(&99));
        assert_eq!(pids(&samples, ProcessOrder::Gpu).first(), Some(&99));
    }

    #[test]
    fn unknown_values_come_after_zero() {
        let samples = [
            sample(1, None, Some(1)),
            sample(2, Some(0.0), Some(1)),
            sample(3, Some(7.5), Some(1)),
        ];
        assert_eq!(pids(&samples, ProcessOrder::Cpu), vec![3, 2, 1]);
    }

    #[test]
    fn ties_are_resolved_by_the_other_value_and_then_the_pid() {
        let samples = [
            sample(4, Some(1.0), Some(5)),
            sample(3, Some(1.0), Some(5)),
            sample(9, Some(1.0), Some(6)),
        ];
        assert_eq!(pids(&samples, ProcessOrder::Cpu), vec![9, 3, 4]);
    }

    #[test]
    fn the_list_is_limited_to_the_configured_rows() {
        let samples: Vec<ProcessSample> = (1..=100)
            .map(|pid| sample(pid, Some(1.0), Some(1)))
            .collect();
        assert_eq!(
            heaviest(&samples, ProcessOrder::Ram).len(),
            config::PROCESS_LIST_ROWS
        );
    }
}
