//! Which NVIDIA GPUs there are, found out without the driver's library and
//! without waking any of them.

use std::fs;
use std::path::{Path, PathBuf};

use log::info;

use super::super::Gpu;

/// Exists only while the NVIDIA driver is loaded.
const CARD_DIR: &str = "proc/driver/nvidia/gpus";
const DEVICE_DIR: &str = "sys/bus/pci/devices";

/// One GPU found at startup.
#[derive(Clone)]
pub struct Card {
    /// PCI address, such as `0000:01:00.0`.
    pub address: String,
    power_control: PathBuf,
}

impl Card {
    /// Whether the system never puts the GPU to sleep. Only then it can be read
    /// without the risk of waking it or keeping it awake.
    pub fn is_always_awake(&self) -> bool {
        fs::read_to_string(&self.power_control).is_ok_and(|control| control.trim() == "on")
    }
}

/// The GPUs below `root` that can be read, in the order of their PCI addresses.
/// Blocks.
pub fn find(root: &Path) -> Vec<(Card, Gpu)> {
    let Ok(entries) = fs::read_dir(root.join(CARD_DIR)) else {
        return Vec::new();
    };
    let mut addresses: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    addresses.sort();
    addresses
        .into_iter()
        .filter_map(|address| look_at(root, address))
        .collect()
}

/// The power setting comes first: up to driver 580 reading `information` wakes a
/// sleeping GPU (`nv_procfs_read_gpu_info` in NVIDIA's open kernel module, which also
/// names the GPUs that the operator has excluded from use).
fn look_at(root: &Path, address: String) -> Option<(Card, Gpu)> {
    let power_control = root.join(DEVICE_DIR).join(&address).join("power/control");
    let information = root.join(CARD_DIR).join(&address).join("information");
    let card = Card {
        address,
        power_control,
    };
    if !card.is_always_awake() {
        info!(
            "Leaving out the NVIDIA GPU {}, which may go to sleep",
            card.address
        );
        return None;
    }
    let information = fs::read_to_string(information).unwrap_or_default();
    if value_of(&information, "GPU Excluded") == Some("Yes") {
        return None;
    }
    let name = value_of(&information, "Model").map(str::to_string);
    Some((card, Gpu { name }))
}

fn value_of<'a>(information: &'a str, key: &str) -> Option<&'a str> {
    information
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}
