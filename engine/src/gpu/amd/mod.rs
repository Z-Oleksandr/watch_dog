//! AMD GPUs on Linux, through the files the amdgpu driver offers in sysfs and,
//! per process, in procfs.
//! See <https://docs.kernel.org/gpu/amdgpu/thermal.html>.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use log::info;

use super::{to_load, Detected, Gpu, GpuLoads};
use power::{PowerState, Rest};

mod power;
mod processes;

pub use processes::ProcessReader;

#[cfg(target_os = "linux")]
const DRM_DIR: &str = "/sys/class/drm";
#[cfg(target_os = "linux")]
const PROC_DIR: &str = "/proc";
/// Where programs open the nodes listed in `DRM_DIR`.
const NODE_DIR: &str = "/dev/dri";
const BUSY_PERCENT: &str = "gpu_busy_percent";

/// One GPU found at startup.
struct Card {
    /// Directory of the PCI device.
    device: PathBuf,
    rest: Rest,
    /// The last load, shown while the GPU wakes up.
    load: f32,
}

/// Reads the load of every GPU found at startup.
pub struct LoadReader {
    cards: Vec<Card>,
}

/// Finds the GPUs whose load can be read, in the order of their PCI addresses.
/// Blocks.
#[cfg(target_os = "linux")]
pub fn detect() -> Detected<LoadReader, ProcessReader> {
    detect_in(Path::new(DRM_DIR), Path::new(PROC_DIR))
}

fn detect_in(drm_dir: &Path, proc_dir: &Path) -> Detected<LoadReader, ProcessReader> {
    let devices = find_devices(drm_dir);
    if devices.is_empty() {
        return Detected::default();
    }
    let nodes = find_nodes(drm_dir, &devices);
    Detected {
        gpus: devices
            .iter()
            .map(|device| Gpu {
                name: product_name(device),
            })
            .collect(),
        loads: Some(LoadReader {
            cards: devices.into_iter().map(Card::new).collect(),
        }),
        processes: Some(ProcessReader::new(proc_dir, nodes)),
    }
}

/// The devices behind `card0`, `card1` and so on. Their connectors
/// (`card0-DP-1`) have a `device` link too, but to the card.
fn find_devices(drm_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(drm_dir) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| is_card(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| fs::canonicalize(entry.path().join("device")).ok())
        .filter(|device| is_readable(device))
        .collect();
    devices.sort();
    devices
}

/// The position of the GPU behind every node a program can open to use it.
fn find_nodes(drm_dir: &Path, devices: &[PathBuf]) -> HashMap<PathBuf, usize> {
    let Ok(entries) = fs::read_dir(drm_dir) else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let device = fs::canonicalize(entry.path().join("device")).ok()?;
            let position = devices.iter().position(|known| *known == device)?;
            Some((Path::new(NODE_DIR).join(entry.file_name()), position))
        })
        .collect()
}

fn is_card(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether the driver tells a load. A sleeping GPU is not asked, since that
/// would wake it.
fn is_readable(device: &Path) -> bool {
    if !device.join(BUSY_PERCENT).exists() {
        return false;
    }
    if PowerState::read(device) != PowerState::Awake {
        return true;
    }
    match ask_awake(device, read_busy_percent) {
        Ok(_) => true,
        Err(e) => {
            info!("Leaving out a GPU whose load cannot be read: {}", e);
            false
        }
    }
}

/// The load of a GPU whose state was just read as awake, asked for with `read`.
/// `None` if it has begun to fall asleep since.
fn ask_awake(
    device: &Path,
    read: impl FnOnce(&Path) -> io::Result<f32>,
) -> io::Result<Option<f32>> {
    match read(device) {
        Ok(load) => Ok(Some(load)),
        Err(_) if PowerState::read(device) != PowerState::Awake => Ok(None),
        Err(e) => Err(e),
    }
}

/// Only some server cards tell their name.
fn product_name(device: &Path) -> Option<String> {
    let name = fs::read_to_string(device.join("product_name")).ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn read_busy_percent(device: &Path) -> io::Result<f32> {
    let text = fs::read_to_string(device.join(BUSY_PERCENT))?;
    text.trim()
        .parse()
        .map(|percent: u32| to_load(f64::from(percent)))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

impl LoadReader {
    /// Reads every GPU once, except those that sleep or are about to. Blocks.
    pub fn read(&mut self) -> Result<GpuLoads, String> {
        self.read_at(Instant::now())
    }

    fn read_at(&mut self, now: Instant) -> Result<GpuLoads, String> {
        let loads: Vec<io::Result<f32>> =
            self.cards.iter_mut().map(|card| card.load(now)).collect();
        if let [Err(e), others @ ..] = loads.as_slice() {
            if others.iter().all(Result::is_err) {
                return Err(e.to_string());
            }
        }
        Ok(loads.into_iter().map(Result::ok).collect())
    }
}

impl Card {
    fn new(device: PathBuf) -> Self {
        Card {
            device,
            rest: Rest::default(),
            load: 0.0,
        }
    }

    fn load(&mut self, now: Instant) -> io::Result<f32> {
        match PowerState::read(&self.device) {
            PowerState::Asleep => self.load = 0.0,
            PowerState::WakingUp => {}
            PowerState::Awake if self.rest.is_resting(now) => {}
            PowerState::Awake => self.load = self.read_awake(now)?,
        }
        Ok(self.load)
    }

    fn read_awake(&mut self, now: Instant) -> io::Result<f32> {
        let Some(load) = ask_awake(&self.device, read_busy_percent)? else {
            return Ok(0.0);
        };
        self.rest.observe(load > 0.0, &self.device, now);
        Ok(load)
    }
}

#[cfg(test)]
pub mod tests;
