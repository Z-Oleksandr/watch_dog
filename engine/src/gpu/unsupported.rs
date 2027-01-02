//! What is missing on systems where GPUs cannot be read.

use super::ProcessLoads;
#[cfg(not(target_os = "linux"))]
use super::{Detected, GpuLoads};

/// Never created, since no GPU is found.
#[cfg(not(target_os = "linux"))]
pub enum LoadReader {}

/// Never created, since the GPU use of processes is not read.
pub enum ProcessReader {}

#[cfg(not(target_os = "linux"))]
impl LoadReader {
    pub fn read(&mut self) -> Result<GpuLoads, String> {
        match *self {}
    }
}

impl ProcessReader {
    pub fn read(&mut self) -> Result<Option<ProcessLoads>, String> {
        match *self {}
    }
}

/// Finds nothing, whatever is installed.
#[cfg(not(target_os = "linux"))]
pub fn detect() -> Detected {
    Detected::default()
}
