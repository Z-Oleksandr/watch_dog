//! Systems on which no GPU can be read.

use super::{Detected, GpuLoads, ProcessLoads};

/// Never created, since no GPU is found.
pub enum LoadReader {}

/// Never created, since no GPU is found.
pub enum ProcessReader {}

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
pub fn detect() -> Detected {
    Detected::default()
}
