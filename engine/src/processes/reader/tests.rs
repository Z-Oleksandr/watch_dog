use super::*;
use crate::processes::tests::sample;

const ENOUGH_READS: u32 = config::PROCESS_READS_BEFORE_CPU;

fn raw() -> RawProcess {
    RawProcess {
        pid: 42,
        name: "worker".to_string(),
        cpu: 12.37,
        memory: 733_600_000,
        start_time: 1_700_000_000,
        run_time: 90,
    }
}

#[test]
fn a_readable_process_keeps_its_values_rounded() {
    let sample = to_sample(raw(), ENOUGH_READS);
    assert_eq!(
        (sample.cpu, sample.ram, sample.run_time),
        (Some(12.4), Some(734), Some(90))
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
fn only_process_0_of_windows_is_idle_time() {
    assert_eq!(is_idle_time(0), cfg!(windows));
    assert!(!is_idle_time(4));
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
fn cpu_becomes_known_with_the_last_required_read() {
    let mut sightings = Sightings::default();
    let known: Vec<bool> = (0..ENOUGH_READS)
        .map(|_| sightings.count(std::iter::once(raw()))[0].cpu.is_some())
        .collect();
    assert_eq!(known, vec![false, false, true]);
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
fn only_listed_processes_are_renamed() {
    let mut samples: Vec<ProcessSample> = (1..=100)
        .map(|pid| sample(pid, Some(1.0), Some(1)))
        .collect();
    update_listed_names(&mut samples, |_| Some("renamed\n".to_string()));
    let renamed = samples.iter().filter(|s| s.name == "renamed").count();
    assert_eq!(renamed, config::PROCESS_LIST_ROWS);
}

#[test]
fn a_process_whose_name_cannot_be_read_keeps_the_known_one() {
    let mut samples = [sample(1, Some(1.0), Some(1))];
    update_listed_names(&mut samples, |_| None);
    assert_eq!(samples[0].name, "process-1");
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

#[cfg(target_os = "linux")]
#[test]
fn a_program_with_several_threads_is_listed_once() {
    let (release, released) = std::sync::mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("extra-thread".to_string())
        .spawn(move || released.recv())
        .expect("a thread starts");
    let samples = SystemReader::new().read();
    drop(release);
    thread
        .join()
        .expect("the thread ends")
        .expect_err("nothing was sent");

    let own = std::process::id();
    assert_eq!(samples.iter().filter(|s| s.pid == own).count(), 1);
    assert!(samples.iter().all(|s| s.name != "extra-thread"));
}

#[cfg(unix)]
mod with_a_real_process {
    use std::io::Write;
    use std::process::{Child, Command, Stdio};

    use super::*;

    fn start(script: &str) -> Child {
        Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("sh starts")
    }

    fn stop(mut child: Child) {
        child.kill().expect("the child is stopped");
        child.wait().expect("the child is reaped");
    }

    fn find(samples: &[ProcessSample], child: &Child) -> Option<ProcessSample> {
        samples.iter().find(|s| s.pid == child.id()).cloned()
    }

    #[test]
    fn a_busy_program_shows_its_cpu_and_the_name_it_changed_to() {
        let mut child = start("read line; exec yes");
        let mut reader = SystemReader::new();
        let waiting = find(&reader.read(), &child).expect("the script is listed");
        let input = child.stdin.as_mut().expect("the input is piped");
        input.write_all(b"\n").expect("the script reads a line");

        let mut busy = None;
        for _ in 1..ENOUGH_READS {
            std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL * 2);
            busy = find(&reader.read(), &child);
        }
        stop(child);

        let busy = busy.expect("the program is listed");
        assert_ne!(waiting.name, "yes");
        assert_eq!(busy.name, "yes");
        assert!(busy.cpu.is_some_and(|cpu| cpu > 0.0));
    }

    #[test]
    fn an_ended_process_leaves_the_list() {
        let child = start("read line");
        let mut reader = SystemReader::new();
        let pid = child.id();
        assert!(find(&reader.read(), &child).is_some());
        stop(child);
        assert!(reader.read().iter().all(|sample| sample.pid != pid));
    }
}
