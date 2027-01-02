use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::super::Gpu;
use super::*;

pub const FIRST: &str = "0000:01:00.0";
pub const SECOND_CARD: &str = "0000:41:00.0";

/// A throwaway directory with the driver's files, removed on drop.
pub struct FakeDriver {
    pub root: PathBuf,
}

impl FakeDriver {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "watch-dog-nvidia-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(name);
        fs::create_dir_all(&root).expect("the directory is created");
        FakeDriver { root }
    }

    /// A card with the file `nv_procfs_read_gpu_info` prints for it.
    pub fn with_card(self, address: &str, power_control: &str) -> Self {
        let information = format!(
            "Model: \t\t NVIDIA GeForce RTX 3060\nIRQ:   \t\t 42\nBus Location: \t {address}\nGPU Excluded:\t No\n"
        );
        self.write(&self.information(address), &information);
        self.set_power_control(address, power_control);
        self
    }

    pub fn set_power_control(&self, address: &str, value: &str) {
        let path = format!("sys/bus/pci/devices/{address}/power/control");
        self.write(&self.root.join(path), &format!("{value}\n"));
    }

    fn information(&self, address: &str) -> PathBuf {
        let path = format!("proc/driver/nvidia/gpus/{address}/information");
        self.root.join(path)
    }

    fn write(&self, path: &Path, contents: &str) {
        let parent = path.parent().expect("the file has a directory");
        fs::create_dir_all(parent).expect("the directory is created");
        fs::write(path, contents).expect("the file is written");
    }

    pub fn cards(&self) -> Vec<Card> {
        cards::find(&self.root)
            .into_iter()
            .map(|(card, _)| card)
            .collect()
    }

    fn found(&self) -> Vec<(String, Option<String>)> {
        cards::find(&self.root)
            .into_iter()
            .map(|(card, Gpu { name })| (card.address, name))
            .collect()
    }
}

impl Drop for FakeDriver {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).expect("the directory is removed");
    }
}

/// One GPU with this load, whose processes are told only if `tells_processes`.
pub fn detected(percent: u8, tells_processes: bool) -> Detected<LoadReader, ProcessReader> {
    Detected {
        gpus: vec![Gpu::named("NVIDIA GeForce RTX 3060")],
        loads: Some(LoadReader {
            gpu_count: 1,
            feed: Feed::of(Some(vec![Some(Load(percent))])),
        }),
        processes: tells_processes.then(|| ProcessReader {
            feed: Feed::of(Some(vec![Some(CardUse::default())])),
        }),
    }
}

fn named(address: &str) -> (String, Option<String>) {
    let name = "NVIDIA GeForce RTX 3060".to_string();
    (address.to_string(), Some(name))
}

#[test]
fn a_machine_without_the_driver_has_no_gpu() {
    assert_eq!(FakeDriver::new().found(), vec![]);
}

#[test]
fn gpus_are_found_by_pci_address_with_their_names() {
    let driver = FakeDriver::new()
        .with_card(SECOND_CARD, "on")
        .with_card(FIRST, "on");
    assert_eq!(driver.found(), vec![named(FIRST), named(SECOND_CARD)]);
}

#[test]
fn a_gpu_that_may_sleep_is_left_out() {
    let driver = FakeDriver::new()
        .with_card(FIRST, "auto")
        .with_card(SECOND_CARD, "on");
    assert_eq!(driver.found(), vec![named(SECOND_CARD)]);
}

/// Opening a pipe blocks until somebody writes to it, so a look at the file would
/// never return.
#[test]
fn nothing_is_read_from_a_gpu_that_may_sleep() {
    let driver = FakeDriver::new().with_card(FIRST, "auto");
    let information = driver.information(FIRST);
    fs::remove_file(&information).expect("the file exists");
    let made = std::process::Command::new("mkfifo")
        .arg(&information)
        .status();
    assert!(made.expect("mkfifo runs").success());
    assert_eq!(driver.found(), vec![]);
}

#[test]
fn an_excluded_gpu_is_left_out() {
    let driver = FakeDriver::new().with_card(FIRST, "on");
    driver.write(&driver.information(FIRST), "GPU Excluded:\t Yes\n");
    assert_eq!(driver.found(), vec![]);
}

#[test]
fn a_gpu_without_a_name_is_still_read() {
    let driver = FakeDriver::new().with_card(FIRST, "on");
    driver.write(&driver.information(FIRST), "Model: \t\t \n");
    assert_eq!(driver.found(), vec![(FIRST.to_string(), None)]);
}

#[test]
fn loads_keep_their_places_and_are_unknown_without_a_reading() {
    let read = |loads| {
        let feed = Feed::of(loads);
        LoadReader { gpu_count: 2, feed }.read()
    };
    assert_eq!(read(Some(vec![None, Some(Load(7))])), vec![None, Some(7.0)]);
    assert_eq!(read(None), vec![None, None]);
}

fn process_loads(cards: Vec<Option<CardUse>>) -> Option<ProcessLoads> {
    ProcessReader {
        feed: Feed::of(Some(cards)),
    }
    .read()
}

#[test]
fn a_process_adds_up_over_the_gpus() {
    let first = CardUse {
        used: vec![(1, 60), (2, 5)],
        unknown: vec![3],
    };
    let second = CardUse {
        used: vec![(1, 90)],
        unknown: vec![],
    };
    let loads = process_loads(vec![Some(first), Some(second)]).expect("both tell");
    assert_eq!(loads.used, HashMap::from([(1, 150.0), (2, 5.0)]));
    assert_eq!(loads.of(3), None);
    assert_eq!(loads.of(4), Some(0.0));
}

#[test]
fn no_process_is_known_while_one_gpu_does_not_tell() {
    let telling = CardUse::default();
    assert_eq!(process_loads(vec![Some(telling), None]), None);
}

#[test]
fn old_readings_are_not_shown() {
    let read = |age| {
        let feed = Feed::taken_before(Duration::from_secs(age), Some(vec![Some(Load(7))]));
        LoadReader { gpu_count: 1, feed }.read()
    };
    assert_eq!(read(1), vec![Some(7.0)]);
    assert_eq!(read(4), vec![None]);
}

#[test]
fn a_use_above_100_percent_is_not_plausible() {
    let card = |percent| CardUse {
        used: vec![(1, 5), (2, percent)],
        unknown: vec![],
    };
    assert!(card(100).is_plausible());
    assert!(!card(101).is_plausible());
}

#[test]
fn pids_are_not_trusted_inside_a_container() {
    assert!(is_initial(Path::new("pid:[4026531836]")));
    assert!(!is_initial(Path::new("pid:[4026532291]")));
}
