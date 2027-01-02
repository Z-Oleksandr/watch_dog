use std::fs;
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

/// One GPU with this load.
pub fn detected(percent: u8) -> Detected<LoadReader, Infallible> {
    Detected {
        gpus: vec![Gpu::named("NVIDIA GeForce RTX 3060")],
        loads: Some(LoadReader {
            gpu_count: 1,
            feed: Feed::of(Some(vec![Some(Load(percent))])),
        }),
        processes: None,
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

#[test]
fn old_readings_are_not_shown() {
    let read = |age| {
        let feed = Feed::taken_before(Duration::from_secs(age), Some(vec![Some(Load(7))]));
        LoadReader { gpu_count: 1, feed }.read()
    };
    assert_eq!(read(1), vec![Some(7.0)]);
    assert_eq!(read(4), vec![None]);
}
