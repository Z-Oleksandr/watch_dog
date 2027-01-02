use sysinfo::Process;

/// Memory used by a process in bytes, 0 when it cannot be read.
///
/// Uses the memory footprint, the value Activity Monitor and `top` show.
/// `sysinfo` only knows resident memory, which leaves out compressed and
/// graphics memory: of the ten processes with the largest footprint on a busy
/// Mac only five were among the ten with the most resident memory, and one
/// using 4.9 GB came out as 54 MB.
#[cfg(target_os = "macos")]
pub fn used_bytes(process: &Process) -> u64 {
    use libproc::pid_rusage::{pidrusage, RUsageInfoV2};

    i32::try_from(process.pid().as_u32())
        .ok()
        .and_then(|pid| pidrusage::<RUsageInfoV2>(pid).ok())
        .map_or(0, |usage| usage.ri_phys_footprint)
}

/// Memory used by a process in bytes, 0 when it cannot be read: resident
/// memory on Linux, the working set on Windows.
#[cfg(not(target_os = "macos"))]
pub fn used_bytes(process: &Process) -> u64 {
    process.memory()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use libproc::pid_rusage::{pidrusage, RUsageInfoV2};
    use sysinfo::{Pid, ProcessesToUpdate, System};

    use super::*;

    #[test]
    fn the_footprint_is_used_and_not_the_resident_memory() {
        let pid = std::process::id();
        let mut system = System::new();
        system.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true);
        let process = system
            .process(Pid::from_u32(pid))
            .expect("the running test is a process");
        let usage = pidrusage::<RUsageInfoV2>(i32::try_from(pid).expect("a PID fits"))
            .expect("the running test is readable");

        let used = used_bytes(process);
        assert!(
            used.abs_diff(usage.ri_phys_footprint) < used.abs_diff(usage.ri_resident_size),
            "used {used}, footprint {}, resident {}",
            usage.ri_phys_footprint,
            usage.ri_resident_size
        );
    }
}
