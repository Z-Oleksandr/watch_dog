use std::sync::Arc;

use serde::Serialize;
use tokio::sync::{watch, Notify};

mod gpu_reads;
mod memory;
mod names;
pub mod ranking;
pub mod reader;
pub mod sampler;

/// What the process list is sorted by, heaviest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessOrder {
    Cpu,
    Ram,
    /// Only offered where the GPU use of processes can be read.
    Gpu,
}

impl ProcessOrder {
    /// Decodes the `message` of a `start_process_list` request.
    pub fn from_message(message: u64) -> Option<Self> {
        match message {
            0 => Some(Self::Cpu),
            1 => Some(Self::Ram),
            2 => Some(Self::Gpu),
            _ => None,
        }
    }
}

/// One process as sent to the panel. Carries a name and numbers only, never a
/// command line, path or user, because anyone on the network can read it.
///
/// A value the engine may not read is `None`, never 0.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ProcessSample {
    pub pid: u32,
    pub name: String,
    /// Percent of one core, so a process using two full cores shows 200.
    pub cpu: Option<f32>,
    /// MB (10⁶ bytes), see `memory::used_bytes` for what is counted.
    pub ram: Option<u64>,
    /// Percent of one GPU's time, so a process using two full GPUs shows 200.
    /// Left out where it cannot be read for any process.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<Option<f32>>,
    /// Whether `gpu` is missing because the engine has no right to read it.
    #[serde(skip)]
    pub is_gpu_hidden: bool,
    /// Seconds since the process started.
    pub run_time: Option<u64>,
}

impl ProcessSample {
    /// Whether the engine has no right to read the value this order ranks by.
    /// Without that right the start time is missing too, which tells it apart
    /// from a value that is not there yet or does not exist. For GPU use the
    /// start time says nothing, since other rights apply.
    fn is_unreadable(&self, order: ProcessOrder) -> bool {
        match order {
            ProcessOrder::Cpu => self.run_time.is_none() && self.cpu.is_none(),
            ProcessOrder::Ram => self.run_time.is_none() && self.ram.is_none(),
            ProcessOrder::Gpu => self.is_gpu_hidden,
        }
    }
}

/// The heaviest processes in one order (`data_type` 6).
///
/// No front panel uses this number for a container channel: the current one
/// numbers those from 1000 upwards, and older ones wrote the container index
/// twice, which gives 0 or at least 11.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct ProcessList<'a> {
    data_type: u32,
    order: ProcessOrder,
    /// All processes on the host, not just the ones listed.
    total: usize,
    /// Processes whose value in this order the engine may not read. They are
    /// ranked last whatever they use, so the panel has to say that the heaviest
    /// may be missing.
    unreadable: usize,
    processes: Vec<&'a ProcessSample>,
}

/// One read of the process table, ranked and serialized once per order.
pub struct ProcessFrames {
    by_cpu: Arc<str>,
    by_ram: Arc<str>,
    by_gpu: Option<Arc<str>>,
}

impl ProcessFrames {
    pub fn build(samples: &[ProcessSample]) -> Result<Self, serde_json::Error> {
        let has_gpu = samples.iter().any(|sample| sample.gpu.is_some());
        Ok(Self {
            by_cpu: serialize(samples, ProcessOrder::Cpu)?,
            by_ram: serialize(samples, ProcessOrder::Ram)?,
            by_gpu: has_gpu
                .then(|| serialize(samples, ProcessOrder::Gpu))
                .transpose()?,
        })
    }

    /// The list by GPU falls back to the one by CPU where GPU use is not read.
    pub fn in_order(&self, order: ProcessOrder) -> Arc<str> {
        match order {
            ProcessOrder::Cpu => Arc::clone(&self.by_cpu),
            ProcessOrder::Ram => Arc::clone(&self.by_ram),
            ProcessOrder::Gpu => Arc::clone(self.by_gpu.as_ref().unwrap_or(&self.by_cpu)),
        }
    }
}

fn serialize(
    samples: &[ProcessSample],
    order: ProcessOrder,
) -> Result<Arc<str>, serde_json::Error> {
    let list = ProcessList {
        data_type: 6,
        order,
        total: samples.len(),
        unreadable: samples.iter().filter(|s| s.is_unreadable(order)).count(),
        processes: ranking::heaviest(samples, order),
    };
    serde_json::to_string(&list).map(Arc::from)
}

pub type FramesReceiver = watch::Receiver<Option<Arc<ProcessFrames>>>;

/// Hands the newest process list to every subscriber and tells the sampler
/// whether there are any. A slow subscriber skips frames instead of queueing
/// them.
pub struct ProcessFeed {
    frames: watch::Sender<Option<Arc<ProcessFrames>>>,
    subscribed: Notify,
}

impl ProcessFeed {
    pub fn new() -> Self {
        Self {
            frames: watch::Sender::new(None),
            subscribed: Notify::new(),
        }
    }

    /// Starts sampling if it was idle. Dropping the receiver unsubscribes.
    pub fn subscribe(&self) -> FramesReceiver {
        let receiver = self.frames.subscribe();
        self.subscribed.notify_one();
        receiver
    }

    pub fn has_subscribers(&self) -> bool {
        self.frames.receiver_count() > 0
    }

    pub fn publish(&self, frames: ProcessFrames) {
        self.frames.send_replace(Some(Arc::new(frames)));
    }

    /// Forgets the stored list, so nobody who subscribes later is shown an
    /// outdated one. Subscribers keep what they already received.
    pub fn clear(&self) {
        self.frames.send_replace(None);
    }

    /// Resolves as soon as there is a subscriber, and keeps the feed empty
    /// until then.
    async fn wait_for_subscriber(&self) {
        while !self.has_subscribers() {
            self.clear();
            self.subscribed.notified().await;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
