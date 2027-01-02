use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::*;
use crate::config;

const SECOND: Duration = Duration::from_secs(1);
pub const FIRST: &str = "0000:03:00.0";
pub const SECOND_CARD: &str = "0000:0b:00.0";

/// A throwaway directory shaped like `/sys`, removed on drop.
pub struct FakeSystem {
    pub root: PathBuf,
}

impl FakeSystem {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "watch-dog-gpu-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(name);
        fs::create_dir_all(root.join("class/drm")).expect("the directory is created");
        let root = fs::canonicalize(root).expect("the directory exists");
        FakeSystem { root }
    }

    /// An amdgpu card the way the driver sets it up: awake, and allowed to sleep
    /// after five idle seconds.
    pub fn with_card(self, number: u32, address: &str) -> Self {
        self.write(address, BUSY_PERCENT, "0\n");
        self.write(address, "power/runtime_status", "active\n");
        self.write(address, "power/control", "auto\n");
        self.write(address, "power/autosuspend_delay_ms", "5000\n");
        self.with_node(&format!("card{number}"), address)
    }

    /// Another entry of the DRM directory that belongs to a card.
    pub fn with_node(self, name: &str, address: &str) -> Self {
        let node = self.drm_dir().join(name);
        fs::create_dir_all(&node).expect("the node is created");
        symlink(self.device(address), node.join("device")).expect("the link is created");
        self
    }

    pub fn drm_dir(&self) -> PathBuf {
        self.root.join("class/drm")
    }

    pub fn device(&self, address: &str) -> PathBuf {
        self.root.join("devices").join(address)
    }

    pub fn write(&self, address: &str, file: &str, contents: &str) {
        let path = self.device(address).join(file);
        let parent = path.parent().expect("the file has a directory");
        fs::create_dir_all(parent).expect("the directory is created");
        fs::write(path, contents).expect("the file is written");
    }

    pub fn remove(&self, address: &str, file: &str) {
        fs::remove_file(self.device(address).join(file)).expect("the file is removed");
    }

    pub fn proc_dir(&self) -> PathBuf {
        self.root.join("proc")
    }

    pub fn detect(&self) -> Detected<LoadReader, ProcessReader> {
        detect_in(&self.drm_dir(), &self.proc_dir())
    }

    fn reader(&self) -> LoadReader {
        self.detect().loads.expect("a GPU is found")
    }
}

impl Drop for FakeSystem {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The loads of one-second readings of the only card, which is given `busy`
/// before each.
fn loads_while(system: &FakeSystem, reader: &mut LoadReader, busy: &[u32]) -> Vec<f32> {
    let start = Instant::now();
    (0..)
        .zip(busy)
        .map(|(second, percent)| {
            system.write(FIRST, BUSY_PERCENT, &format!("{percent}\n"));
            let loads = reader.read_at(start + second * SECOND);
            loads.expect("the card is readable")[0].expect("the card has a load")
        })
        .collect()
}

#[test]
fn a_machine_without_a_gpu_has_none() {
    let system = FakeSystem::new();
    let detected = system.detect();
    assert!(detected.gpus.is_empty() && detected.loads.is_none());
    assert!(
        detect_in(Path::new("/no/such/directory"), Path::new("/proc"))
            .loads
            .is_none()
    );
}

#[test]
fn cards_are_listed_by_address_and_named_where_the_driver_knows() {
    let system = FakeSystem::new()
        .with_card(0, SECOND_CARD)
        .with_card(1, FIRST);
    system.write(SECOND_CARD, "product_name", "AMD Instinct MI210\n");
    system.write(FIRST, "product_name", "\n");
    assert_eq!(
        system.detect().gpus,
        vec![Gpu { name: None }, Gpu::named("AMD Instinct MI210")]
    );
}

#[test]
fn connectors_render_nodes_and_other_drivers_are_no_cards() {
    let system = FakeSystem::new()
        .with_card(1, FIRST)
        .with_node("card1-DP-1", FIRST)
        .with_node("renderD128", FIRST)
        .with_node("card", FIRST)
        .with_card(0, "0000:00:02.0");
    system.remove("0000:00:02.0", BUSY_PERCENT);
    assert_eq!(system.detect().gpus.len(), 1);
}

#[test]
fn an_awake_card_without_a_readable_load_is_left_out() {
    let system = FakeSystem::new().with_card(0, FIRST);
    system.write(FIRST, BUSY_PERCENT, "");
    assert!(system.detect().gpus.is_empty());
}

#[test]
fn a_sleeping_card_is_found_and_idle_without_being_read() {
    let system = FakeSystem::new().with_card(0, FIRST);
    system.write(FIRST, BUSY_PERCENT, "not to be read");
    for status in ["suspended\n", "suspending\n"] {
        system.write(FIRST, "power/runtime_status", status);
        assert_eq!(system.reader().read(), Ok(vec![Some(0.0)]), "{status}");
    }
}

#[test]
fn a_card_is_not_read_while_it_falls_asleep() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let mut reader = system.reader();
    assert_eq!(loads_while(&system, &mut reader, &[35]), vec![35.0]);
    system.write(FIRST, "power/runtime_status", "suspending\n");
    assert_eq!(loads_while(&system, &mut reader, &[90]), vec![0.0]);
}

#[test]
fn a_card_that_refuses_since_it_has_just_fallen_asleep_did_not_fail() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let refuse = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
    let device = system.device(FIRST);
    assert!(ask_awake(&device, refuse).is_err());
    let fall_asleep_and_refuse = |device: &Path| {
        system.write(FIRST, "power/runtime_status", "suspended\n");
        refuse(device)
    };
    assert_eq!(ask_awake(&device, fall_asleep_and_refuse).ok(), Some(None));
}

#[test]
fn a_card_that_wakes_up_keeps_its_last_load_without_being_read() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let mut reader = system.reader();
    assert_eq!(loads_while(&system, &mut reader, &[35]), vec![35.0]);
    system.write(FIRST, "power/runtime_status", "resuming\n");
    assert_eq!(loads_while(&system, &mut reader, &[90]), vec![35.0]);
}

#[test]
fn a_card_without_power_management_is_read() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let mut reader = system.reader();
    for status in ["unsupported\n", "error\n"] {
        system.write(FIRST, "power/runtime_status", status);
        assert_eq!(loads_while(&system, &mut reader, &[42]), vec![42.0]);
    }
}

#[test]
fn an_idle_card_is_left_alone_until_it_can_be_asleep() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let mut reader = system.reader();
    let busy = [0, 0, 0, 0, 0, 70, 70, 70, 70, 70, 70, 70];
    assert_eq!(
        loads_while(&system, &mut reader, &busy),
        vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 70.0]
    );
}

#[test]
fn a_load_with_gaps_is_never_missed() {
    let system = FakeSystem::new().with_card(0, FIRST);
    let mut reader = system.reader();
    let busy = [80, 0, 0, 0, 0, 60, 0, 0, 0, 0, 40, 0, 20];
    let shown = loads_while(&system, &mut reader, &busy);
    assert_eq!(shown, busy.map(|percent| percent as f32));
}

#[test]
fn a_card_that_never_sleeps_is_always_read() {
    for (file, contents) in [
        ("power/control", "on\n"),
        ("power/autosuspend_delay_ms", "-1\n"),
    ] {
        let system = FakeSystem::new().with_card(0, FIRST);
        system.write(FIRST, file, contents);
        let mut reader = system.reader();
        let mut busy = vec![0; 2 * config::GPU_IDLE_READINGS_BEFORE_REST as usize];
        busy.push(70);
        assert_eq!(
            loads_while(&system, &mut reader, &busy).last(),
            Some(&70.0),
            "{file}"
        );
    }
}

#[test]
fn a_card_that_sleeps_without_delay_is_left_alone_for_the_margin() {
    let system = FakeSystem::new().with_card(0, FIRST);
    system.remove(FIRST, "power/autosuspend_delay_ms");
    let mut reader = system.reader();
    let shown = loads_while(&system, &mut reader, &[0, 0, 0, 0, 0, 70, 70]);
    assert_eq!(shown[5..], [0.0, 70.0]);
}

#[test]
fn one_failing_card_does_not_hide_the_other() {
    let system = FakeSystem::new()
        .with_card(0, FIRST)
        .with_card(1, SECOND_CARD);
    let mut reader = system.reader();
    system.write(FIRST, BUSY_PERCENT, "garbage");
    system.write(SECOND_CARD, BUSY_PERCENT, "55\n");
    assert_eq!(reader.read(), Ok(vec![None, Some(55.0)]));
    system.remove(SECOND_CARD, BUSY_PERCENT);
    assert!(reader.read().is_err());
}
