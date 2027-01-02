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
fn a_utilization_is_a_number() {
    let _alone = alone();
    for utilization in accelerators().iter().filter_map(Accelerator::utilization) {
        assert!(utilization.is_finite(), "{utilization}");
    }
}

#[test]
fn every_client_has_an_id_of_its_own() {
    let _alone = alone();
    for accelerator in accelerators() {
        let ids: Vec<u64> = clients(&accelerator)
            .iter()
            .filter_map(Client::id)
            .collect();
        let different: HashSet<&u64> = ids.iter().collect();
        assert_eq!(different.len(), ids.len());
    }
}

/// Port names stay behind when a walk or an object is not released, and
/// references to a held object add up when another handle to it is not. Objects
/// of Core Foundation are not covered; `code_rules.md` says how to check them.
#[test]
fn every_reference_is_given_back() {
    const READINGS: u32 = 500;
    /// Far below one per reading, and enough for the threads of other tests.
    const PORTS_OF_OTHERS: u32 = 50;

    let _alone = alone();
    let held = accelerators();
    let held_clients: Vec<Client> = held.iter().flat_map(clients).collect();
    let references = || -> Vec<u32> {
        let of = |handle: &Handle| IOObjectGetUserRetainCount(handle.0);
        let accelerators = held.iter().map(|accelerator| of(&accelerator.0));
        let still_running = held_clients.iter().filter(|client| client.id().is_some());
        accelerators
            .chain(still_running.map(|client| of(&client.0)))
            .collect()
    };
    let ports_before = ports_in_use();
    for _ in 0..READINGS {
        for accelerator in accelerators() {
            accelerator.name();
            accelerator.utilization();
            for client in accelerator.clients().unwrap_or_default() {
                client.id();
                client.pid();
                client.busy_ns();
            }
        }
    }
    assert!(references().iter().all(|count| *count <= 1));
    assert!(ports_in_use() <= ports_before + PORTS_OF_OTHERS);
}

/// `ipc_info_space_basic_t` of mach_debug/ipc_info.h.
#[repr(C)]
#[derive(Default)]
struct PortSpace {
    generation_mask: u32,
    table_size: u32,
    table_next: u32,
    table_in_use: u32,
    reserved: [u32; 2],
}

// SAFETY: both are declared as in the headers. mach_init.h: the port name of this
// task, which is set before the program starts; nothing here changes it, and we
// know of nothing else that does. mach_port.h: a function that takes that name and
// fills the structure it is given, which is the one above.
unsafe extern "C" {
    safe static mach_task_self_: u32;
    safe fn mach_port_space_basic_info(task: u32, info: &mut PortSpace) -> i32;
}

/// Number of port names this process holds.
fn ports_in_use() -> u32 {
    let mut space = PortSpace::default();
    let status = mach_port_space_basic_info(mach_task_self_, &mut space);
    assert_eq!(status, SUCCESS);
    space.table_in_use
}
