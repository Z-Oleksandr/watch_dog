use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use objc2_io_kit::IOObjectGetUserRetainCount;

use super::*;

/// The tests that count references of the whole process run one at a time.
/// On a machine without a GPU they have nothing to look at and pass.
fn alone() -> MutexGuard<'static, ()> {
    static REGISTRY: Mutex<()> = Mutex::new(());
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The list can change during a walk, so one failure says nothing.
fn clients(accelerator: &Accelerator) -> Vec<Client> {
    (0..20)
        .find_map(|_| accelerator.clients())
        .expect("the client list stands still at times")
}

#[test]
fn the_pid_is_taken_out_of_the_creator() {
    assert_eq!(creator_pid("pid 418, WindowServer"), Some(418));
    assert_eq!(creator_pid("pid 77, a, b"), Some(77));
}

#[test]
fn an_unknown_creator_format_has_no_pid() {
    for creator in ["", "pid", "pid , name", "pid -1, name", "418, name"] {
        assert_eq!(creator_pid(creator), None, "{creator:?}");
    }
}

#[test]
fn a_plane_name_ends_with_a_nul_byte() {
    let plane = plane_name(c"IOService");
    assert_eq!(plane[8] as u8, b'e');
    assert!(plane[9..].iter().all(|byte| *byte == 0));

    let too_long = std::ffi::CString::new(vec![b'x'; 300]).expect("no nul byte inside");
    assert_eq!(plane_name(&too_long)[PLANE_NAME_LENGTH - 1], 0);
}

#[test]
fn a_missing_property_is_none() {
    let _alone = alone();
    for accelerator in accelerators() {
        assert!(accelerator.0.property("No Such Key").is_none());
        assert!(accelerator.0.text("PerformanceStatistics").is_none());
    }
}

#[test]
fn a_utilization_is_a_percentage() {
    let _alone = alone();
    for utilization in accelerators().iter().filter_map(Accelerator::utilization) {
        assert!((0.0..=100.0).contains(&utilization), "{utilization}");
    }
}

#[test]
fn every_client_has_an_id_of_its_own() {
    let _alone = alone();
    for accelerator in accelerators() {
        let clients = clients(&accelerator);
        let ids: HashSet<u64> = clients.iter().filter_map(Client::id).collect();
        assert_eq!(ids.len(), clients.len());
    }
}

#[test]
fn every_reference_is_given_back() {
    let _alone = alone();
    let accelerators_held = accelerators();
    let references = || -> Vec<u32> {
        accelerators_held
            .iter()
            .map(|accelerator| IOObjectGetUserRetainCount(accelerator.0 .0))
            .collect()
    };
    let before = references();
    for _ in 0..500 {
        for accelerator in accelerators() {
            accelerator.utilization();
            for client in accelerator.clients().unwrap_or_default() {
                client.pid();
                client.busy_ns();
            }
        }
    }
    assert_eq!(references(), before);
}
