use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::Duration;

use super::super::tests::{FakeSystem, FIRST, SECOND_CARD};
use super::*;

const INTERVAL: Duration = Duration::from_secs(1);
const RENDER_NODE: &str = "/dev/dri/renderD128";

/// An `fdinfo` file as amdgpu writes it, with the time of each engine in ms.
fn info(client: u64, engines: &[(&str, u64)]) -> String {
    let mut text = format!(
        "pos:\t0\nflags:\t02100002\nmnt_id:\t24\nino:\t1092\n\
         drm-driver:\tamdgpu\ndrm-client-id:\t{client}\ndrm-pdev:\t{FIRST}\n\
         pasid:\t32771\ndrm-total-vram:\t110592 KiB\n"
    );
    for (engine, ms) in engines {
        text.push_str(&format!("drm-engine-{engine}:\t{} ns\n", ms * 1_000_000));
    }
    text
}

impl FakeSystem {
    /// A process with memory of its own and no open files.
    fn with_process(self, pid: u32) -> Self {
        let dir = self.proc_dir().join(pid.to_string());
        for name in ["fd", "fdinfo"] {
            fs::create_dir_all(dir.join(name)).expect("the directory is created");
        }
        fs::write(dir.join("statm"), "2560 1280 900 12 0 400 0\n").expect("the file is written");
        self
    }

    fn open(&self, pid: u32, fd: u32, target: &str, info: &str) {
        let dir = self.proc_dir().join(pid.to_string());
        symlink(target, dir.join(format!("fd/{fd}"))).expect("the link is created");
        self.set_info(pid, fd, info);
    }

    fn set_info(&self, pid: u32, fd: u32, info: &str) {
        let path = self.proc_dir().join(format!("{pid}/fdinfo/{fd}"));
        fs::write(path, info).expect("the file is written");
    }

    fn close(&self, pid: u32, fd: u32) {
        let dir = self.proc_dir().join(pid.to_string());
        fs::remove_file(dir.join(format!("fd/{fd}"))).expect("the link is removed");
        fs::remove_file(dir.join(format!("fdinfo/{fd}"))).expect("the file is removed");
    }

    fn end(&self, pid: u32) {
        fs::remove_dir_all(self.proc_dir().join(pid.to_string())).expect("the process is removed");
    }

    /// Makes the open files of a process unreadable. `false` for root, who can
    /// read them nevertheless.
    fn forbid(&self, pid: u32) -> bool {
        let files = self.proc_dir().join(format!("{pid}/fd"));
        fs::set_permissions(&files, fs::Permissions::from_mode(0o000)).expect("the mode is set");
        fs::read_dir(files).is_err()
    }

    /// Lets the open files of a process be listed but not followed, as for root
    /// without `CAP_SYS_PTRACE`. `false` for root with all rights.
    fn forbid_to_follow(&self, pid: u32, fd: u32) -> bool {
        let files = self.proc_dir().join(format!("{pid}/fd"));
        fs::set_permissions(&files, fs::Permissions::from_mode(0o400)).expect("the mode is set");
        fs::read_link(files.join(fd.to_string())).is_err()
    }

    fn processes(&self) -> ProcessReader {
        self.detect().processes.expect("a GPU is found")
    }
}

/// One card, whose render node is `RENDER_NODE`.
fn one_card() -> FakeSystem {
    FakeSystem::new()
        .with_card(0, FIRST)
        .with_node("renderD128", FIRST)
}

/// Reads once a second and keeps the clock.
struct Reads {
    reader: ProcessReader,
    now: Instant,
}

impl Reads {
    /// Has taken the first read, which has no loads.
    fn start(system: &FakeSystem) -> Self {
        let mut reads = Reads {
            reader: system.processes(),
            now: Instant::now(),
        };
        assert_eq!(reads.reader.read_at(reads.now), Ok(None));
        reads
    }

    fn next(&mut self) -> ProcessLoads {
        self.now += INTERVAL;
        let loads = self.reader.read_at(self.now);
        loads
            .expect("the processes are listed")
            .expect("there is a baseline")
    }
}

#[test]
fn a_process_has_the_share_of_its_busiest_engine() {
    let system = one_card().with_process(7).with_process(8);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 1000), ("dec", 500)]));
    let mut reads = Reads::start(&system);
    system.set_info(7, 3, &info(41, &[("gfx", 1100), ("dec", 1113)]));
    let loads = reads.next();
    assert_eq!((loads.of(7), loads.of(8)), (Some(61.3), Some(0.0)));
}

#[test]
fn several_clients_of_a_process_add_up_per_engine() {
    let system = one_card().with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[]));
    system.open(7, 4, "/dev/dri/card0", &info(42, &[]));
    let mut reads = Reads::start(&system);
    system.set_info(7, 3, &info(41, &[("gfx", 200), ("enc", 250)]));
    system.set_info(7, 4, &info(42, &[("gfx", 100)]));
    assert_eq!(reads.next().of(7), Some(30.0));
}

#[test]
fn a_client_open_several_times_counts_once_for_the_last_process() {
    let system = one_card().with_process(7).with_process(9);
    for (pid, fd) in [(7, 3), (7, 4), (9, 3)] {
        system.open(pid, fd, RENDER_NODE, &info(41, &[("gfx", 0)]));
    }
    let mut reads = Reads::start(&system);
    for (pid, fd) in [(7, 3), (7, 4), (9, 3)] {
        system.set_info(pid, fd, &info(41, &[("gfx", 400)]));
    }
    let loads = reads.next();
    assert_eq!((loads.of(7), loads.of(9)), (Some(0.0), Some(40.0)));
}

#[test]
fn the_same_client_number_on_two_cards_is_two_clients() {
    let system = one_card()
        .with_card(1, SECOND_CARD)
        .with_node("renderD129", SECOND_CARD)
        .with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[]));
    system.open(7, 4, "/dev/dri/renderD129", &info(41, &[]));
    let mut reads = Reads::start(&system);
    system.set_info(7, 3, &info(41, &[("gfx", 900)]));
    system.set_info(7, 4, &info(41, &[("gfx", 700)]));
    assert_eq!(reads.next().of(7), Some(160.0));
}

#[test]
fn files_of_other_gpus_are_never_read() {
    let system = one_card().with_process(7);
    system.open(7, 3, "/dev/dri/renderD130", "no usage told");
    system.open(7, 4, "/home/user/renderD128", "no usage told");
    assert_eq!(Reads::start(&system).next().of(7), Some(0.0));
}

#[test]
fn rocm_programs_and_old_kernels_are_unknown_instead_of_idle() {
    let system = one_card().with_process(7).with_process(8);
    system.open(7, 3, ROCM_NODE, "pos:\t0\n");
    system.open(7, 4, RENDER_NODE, &info(41, &[("gfx", 10)]));
    let old_format = "pdev:\t0000:03:00.0\npasid:\t32771\ngfx0:\t12.34%\n";
    system.open(8, 3, RENDER_NODE, old_format);
    let loads = Reads::start(&system).next();
    assert_eq!((loads.of(7), loads.of(8)), (None, None));
    assert!(loads.hidden.is_empty());
}

/// Checks nothing as root, who can read everything.
#[test]
fn foreign_processes_are_hidden_but_kernel_threads_are_not() {
    let system = one_card().with_process(2).with_process(7);
    let statm = system.proc_dir().join("2/statm");
    fs::write(statm, "0 0 0 0 0 0 0\n").expect("the file is written");
    if !(system.forbid(2) && system.forbid(7)) {
        return;
    }
    let loads = Reads::start(&system).next();
    assert_eq!(loads.hidden, HashSet::from([7]));
    assert_eq!((loads.of(2), loads.of(7)), (Some(0.0), None));
}

/// Checks nothing as root, who can read everything.
#[test]
fn a_process_whose_files_can_be_listed_but_not_followed_is_hidden() {
    let system = one_card().with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 10)]));
    if !system.forbid_to_follow(7, 3) {
        return;
    }
    let loads = Reads::start(&system).next();
    assert_eq!((loads.of(7), loads.hidden), (None, HashSet::from([7])));
}

/// What process 7 shows in each of `count` reads while it uses a fifth of the
/// GPU, for which it opened the GPU just before.
fn shown_after_opening(system: &FakeSystem, reads: &mut Reads, count: u32) -> Vec<Option<f32>> {
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 0)]));
    (1..=count)
        .map(|read| {
            system.set_info(7, 3, &info(41, &[("gfx", 200 * u64::from(read))]));
            reads.next().of(7)
        })
        .collect()
}

#[test]
fn a_program_that_turns_to_the_gpu_late_is_unknown_once_when_it_is_found() {
    let system = one_card().with_process(7);
    let mut reads = Reads::start(&system);
    let unseen = config::GPU_FILE_SEARCH_EVERY_N_READS as usize - 1;
    let mut expected = vec![Some(0.0); unseen];
    expected.extend([None, Some(20.0), Some(20.0)]);
    let shown = shown_after_opening(&system, &mut reads, expected.len() as u32);
    assert_eq!(shown, expected);
}

#[test]
fn all_files_are_looked_through_again_after_a_pause() {
    let system = one_card().with_process(7);
    let mut reads = Reads::start(&system);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 0)]));
    reads.now += config::GPU_BASELINE_LIMIT + INTERVAL;
    assert_eq!(reads.reader.read_at(reads.now), Ok(None));
    system.set_info(7, 3, &info(41, &[("gfx", 300)]));
    assert_eq!(reads.next().of(7), Some(30.0));
}

#[test]
fn a_usage_that_is_not_told_for_a_moment_is_unknown_until_it_can_be_compared() {
    let system = one_card().with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 90_000)]));
    let mut reads = Reads::start(&system);
    let mut shown = Vec::new();
    for text in [
        "",
        &info(41, &[("gfx", 90_020)]),
        &info(41, &[("gfx", 90_030)]),
    ] {
        system.set_info(7, 3, text);
        shown.push(reads.next().of(7));
    }
    assert_eq!(shown, vec![None, None, Some(1.0)]);
}

#[test]
fn a_time_that_goes_back_counts_on_from_its_highest_value() {
    let system = one_card().with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 900)]));
    let mut reads = Reads::start(&system);
    let shown = [100, 1150].map(|ms| {
        system.set_info(7, 3, &info(41, &[("gfx", ms)]));
        reads.next().of(7)
    });
    assert_eq!(shown, [Some(0.0), Some(25.0)]);
}

#[test]
fn an_engine_that_a_known_client_starts_to_use_counts_from_zero() {
    let system = one_card().with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 500)]));
    let mut reads = Reads::start(&system);
    system.set_info(7, 3, &info(41, &[("gfx", 500), ("enc", 400)]));
    assert_eq!(reads.next().of(7), Some(40.0));
}

#[test]
fn a_new_process_is_looked_at_right_away() {
    let system = one_card();
    fs::create_dir_all(system.proc_dir()).expect("the directory is created");
    let mut reads = Reads::start(&system);
    let system = system.with_process(7);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 250)]));
    assert_eq!(reads.next().of(7), Some(25.0));
}

#[test]
fn closed_files_and_ended_processes_are_idle() {
    let system = one_card().with_process(7).with_process(8);
    system.open(7, 3, RENDER_NODE, &info(41, &[("gfx", 10)]));
    system.open(8, 3, RENDER_NODE, &info(42, &[("gfx", 10)]));
    let mut reads = Reads::start(&system);
    system.close(7, 3);
    system.end(8);
    let loads = reads.next();
    assert_eq!((loads.of(7), loads.of(8)), (Some(0.0), Some(0.0)));
}

#[test]
fn without_a_process_directory_the_read_fails() {
    let system = one_card();
    assert!(system.processes().read().is_err());
}

#[test]
fn a_group_of_equal_engines_is_busy_when_all_of_them_are() {
    let text = "drm-client-id:\t5\ndrm-engine-dec:\t800 ns\ndrm-engine-capacity-dec:\t2\n\
                drm-engine-capacity-enc:\t0\ndrm-engine-enc:\t30 ns\n";
    let usage = Usage {
        client: 5,
        busy_ns: vec![("dec".to_string(), 400), ("enc".to_string(), 30)],
    };
    assert_eq!(parse_usage(text), Some(usage));
}

#[test]
fn garbage_is_skipped() {
    let text = "drm-client-id: 5\ndrm-engine-gfx: many ns\ndrm-engine-dec: 7 KiB\n\n::\n";
    let usage = Usage {
        client: 5,
        busy_ns: Vec::new(),
    };
    assert_eq!(parse_usage(text), Some(usage));
    assert_eq!(parse_usage("drm-client-id: -1\n"), None);
}
