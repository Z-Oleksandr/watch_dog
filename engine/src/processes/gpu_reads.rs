use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::background_read::BackgroundRead;
use crate::gpu::{ProcessLoads, ProcessReader};

/// What the processes use of the GPUs, read beside the process table.
///
/// Outlives the reader of the process table, which is made anew for every round
/// of subscribers. Otherwise each round would leave a thread behind on a driver
/// that hangs.
#[derive(Clone)]
pub struct GpuReads(Arc<Mutex<BackgroundRead<Option<ProcessLoads>>>>);

impl GpuReads {
    pub fn new(mut reader: ProcessReader) -> Self {
        Self::from_read(BackgroundRead::new("GPU use of the processes", move || {
            reader.read()
        }))
    }

    pub fn from_read(read: BackgroundRead<Option<ProcessLoads>>) -> Self {
        GpuReads(Arc::new(Mutex::new(read)))
    }

    /// Forgets what was read for earlier subscribers.
    pub fn reset(&self) {
        self.lock().reset();
    }

    /// Starts a read, unless one is still running. Does not wait for it.
    pub fn start(&self) {
        self.lock().start();
    }

    /// The latest loads; `None` without a usable read.
    pub fn latest(&self) -> Option<ProcessLoads> {
        self.lock().latest().flatten()
    }

    fn lock(&self) -> MutexGuard<'_, BackgroundRead<Option<ProcessLoads>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
