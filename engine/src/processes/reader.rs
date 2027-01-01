use std::collections::HashMap;

use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, ThreadKind};

use super::memory::used_bytes;
use super::ProcessSample;
use crate::config;

const BYTES_PER_MB: u64 = 1_000_000;
const UNNAMED: &str = "?";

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
    sightings: HashMap<u32, Sighting>,
}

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
    pub fn new() -> Self {
        Self {
            system: System::new(),
            sightings: HashMap::new(),
        }
    }
}

impl ReadProcesses for SystemReader {
    fn read(&mut self) -> Vec<ProcessSample> {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::new().with_cpu().with_memory(),
        );

        let processes = self.system.processes();
        let mut sightings = HashMap::with_capacity(processes.len());
        let mut samples = Vec::with_capacity(processes.len());
        for process in processes.values().filter(|p| is_process(p.thread_kind())) {
            let raw = RawProcess::from(process);
            let sighting = next_sighting(self.sightings.get(&raw.pid), raw.start_time);
            sightings.insert(raw.pid, sighting);
            samples.push(to_sample(raw, sighting.reads));
        }
        self.sightings = sightings;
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

/// On Linux `sysinfo` lists the threads of a program as processes of their
/// own. Kernel threads stay in the list, since a busy one is worth seeing.
fn is_process(thread_kind: Option<ThreadKind>) -> bool {
    thread_kind != Some(ThreadKind::Userland)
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
        run_time: is_readable.then_some(raw.run_time),
    }
}

/// Process names are chosen by whoever wrote the program, so characters that
/// could break or reorder a line of text are dropped and the length is bounded.
fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_layout_character(*c))
        .take(config::MAX_PROCESS_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        UNNAMED.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Line separators, text direction overrides and the byte order mark.
fn is_layout_character(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENOUGH_READS: u32 = config::PROCESS_READS_BEFORE_CPU;

    fn raw() -> RawProcess {
        RawProcess {
            pid: 42,
            name: "worker".to_string(),
            cpu: 12.34,
            memory: 733_400_000,
            start_time: 1_700_000_000,
            run_time: 90,
        }
    }

    #[test]
    fn a_readable_process_keeps_its_values() {
        let sample = to_sample(raw(), ENOUGH_READS);
        assert_eq!(
            (sample.cpu, sample.ram, sample.run_time),
            (Some(12.3), Some(733), Some(90))
        );
    }

    #[test]
    fn userland_threads_are_not_processes() {
        assert!(!is_process(Some(ThreadKind::Userland)));
    }

    #[test]
    fn kernel_threads_and_ordinary_processes_are_listed() {
        assert!(is_process(Some(ThreadKind::Kernel)) && is_process(None));
    }

    #[test]
    fn cpu_is_unknown_until_enough_reads() {
        let sample = to_sample(raw(), ENOUGH_READS - 1);
        assert_eq!(sample.cpu, None);
    }

    #[test]
    fn a_process_without_a_start_time_has_unknown_cpu_and_run_time() {
        let unreadable = RawProcess {
            start_time: 0,
            cpu: 0.0,
            ..raw()
        };
        let sample = to_sample(unreadable, ENOUGH_READS);
        assert_eq!((sample.cpu, sample.run_time), (None, None));
    }

    #[test]
    fn zero_memory_is_unknown() {
        let sample = to_sample(RawProcess { memory: 0, ..raw() }, ENOUGH_READS);
        assert_eq!(sample.ram, None);
    }

    #[test]
    fn a_non_finite_cpu_reading_is_unknown() {
        let sample = to_sample(
            RawProcess {
                cpu: f32::NAN,
                ..raw()
            },
            ENOUGH_READS,
        );
        assert_eq!(sample.cpu, None);
    }

    #[test]
    fn reads_of_the_same_process_add_up() {
        let first = next_sighting(None, 10);
        assert_eq!(next_sighting(Some(&first), 10).reads, 2);
    }

    #[test]
    fn a_reused_pid_starts_counting_again() {
        let first = next_sighting(None, 10);
        assert_eq!(next_sighting(Some(&first), 11).reads, 1);
    }

    #[test]
    fn names_lose_control_and_direction_characters() {
        assert_eq!(clean_name("a\nb\u{1b}[31m\u{202E}c\u{2028}"), "ab[31mc");
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        let name = "ü".repeat(config::MAX_PROCESS_NAME_CHARS + 10);
        assert_eq!(
            clean_name(&name).chars().count(),
            config::MAX_PROCESS_NAME_CHARS
        );
    }

    #[test]
    fn a_name_without_visible_characters_gets_a_placeholder() {
        assert_eq!(clean_name(" \n\u{200F}"), UNNAMED);
    }

    #[test]
    fn the_host_lists_this_test_with_its_memory() {
        let samples = SystemReader::new().read();
        let own = samples
            .iter()
            .find(|sample| sample.pid == std::process::id())
            .expect("the running test is a process");
        assert!(own.ram.is_some());
    }
}
