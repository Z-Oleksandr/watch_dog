//! Systems on which no GPU can be read.

use super::{Gpu, GpuLoads};

/// Never created, since no GPU is found.
pub enum LoadReader {}

impl LoadReader {
    pub fn read(&mut self) -> Result<GpuLoads, String> {
        match *self {}
    }
}

/// Finds nothing, whatever is installed.
pub fn detect() -> (Vec<Gpu>, Option<LoadReader>) {
    (Vec::new(), None)
}
