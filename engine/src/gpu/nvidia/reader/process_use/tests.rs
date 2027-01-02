use nvml_wrapper::enums::device::UsedGpuMemory;

use super::*;

const SINCE: u64 = 1_000;

fn sample(pid: u32, sm_util: u32) -> ProcessUtilizationSample {
    ProcessUtilizationSample {
        pid,
        timestamp: 2_000,
        sm_util,
        mem_util: 0,
        enc_util: 0,
        dec_util: 0,
    }
}

/// The use and the unknown PIDs, both in order.
fn use_of(samples: &[ProcessUtilizationSample]) -> (Vec<(u32, u8)>, Vec<u32>) {
    let none = HashSet::new();
    in_order(card_use(samples, SINCE, &none, &none, &mut false))
}

fn in_order(mut card: CardUse) -> (Vec<(u32, u8)>, Vec<u32>) {
    card.used.sort_unstable();
    card.unknown.sort_unstable();
    (card.used, card.unknown)
}

#[test]
fn a_process_has_the_share_of_its_busiest_part() {
    let encoding = ProcessUtilizationSample {
        enc_util: 80,
        mem_util: 95,
        ..sample(1, 10)
    };
    let decoding = ProcessUtilizationSample {
        dec_util: 30,
        ..sample(2, 0)
    };
    let samples = [encoding, decoding, sample(3, 55)];
    assert_eq!(use_of(&samples), (vec![(1, 80), (2, 30), (3, 55)], vec![]));
}

#[test]
fn a_sample_that_cannot_be_right_makes_its_process_unknown() {
    let old = ProcessUtilizationSample {
        timestamp: 999,
        ..sample(2, 10)
    };
    let samples = [sample(1, 101), old, sample(4, 100)];
    assert_eq!(use_of(&samples), (vec![(4, 100)], vec![1, 2]));
}

#[test]
fn samples_without_a_process_are_dropped() {
    let samples = [sample(0, 0), sample(0, 300), sample(NO_PID, 50)];
    assert_eq!(use_of(&samples), (vec![], vec![]));
}

#[test]
fn drawing_programs_are_unknown_until_the_driver_has_reported_one() {
    let drawing = HashSet::from([7, 8, 9]);
    let computing = HashSet::from([1, 9]);
    let mut reports_drawing = false;
    let mut read = |samples: &[ProcessUtilizationSample]| {
        in_order(card_use(
            samples,
            SINCE,
            &drawing,
            &computing,
            &mut reports_drawing,
        ))
    };
    assert_eq!(read(&[sample(1, 5)]), (vec![(1, 5)], vec![7, 8, 9]));
    assert_eq!(read(&[sample(9, 5)]), (vec![(9, 5)], vec![7, 8]));
    assert_eq!(read(&[sample(7, 5)]), (vec![(7, 5)], vec![]));
    assert_eq!(read(&[]), (vec![], vec![]));
}

#[test]
fn nothing_found_means_that_nothing_was_used() {
    assert!(samples_of(Err(NvmlError::NotFound)).is_ok_and(|samples| samples.is_empty()));
    assert!(samples_of(Err(NvmlError::NotSupported)).is_err());
}

#[test]
fn a_driver_without_the_lists_of_programs_is_still_read() {
    let process = ProcessInfo {
        pid: 7,
        used_gpu_memory: UsedGpuMemory::Unavailable,
        gpu_instance_id: None,
        compute_instance_id: None,
    };
    let missing = NvmlError::FailedToLoadSymbol("undefined symbol".to_string());
    assert_eq!(pids_of(Ok(vec![process])), Ok(HashSet::from([7])));
    assert_eq!(pids_of(Err(missing)), Ok(HashSet::new()));
    assert!(pids_of(Err(NvmlError::GpuLost)).is_err());
}
