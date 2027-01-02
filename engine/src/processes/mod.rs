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
pub(crate) mod tests {
    use serde_json::{json, Value};

    use super::*;

    pub fn sample(pid: u32, cpu: Option<f32>, ram: Option<u64>) -> ProcessSample {
        ProcessSample {
            pid,
            name: format!("process-{pid}"),
            cpu,
            ram,
            gpu: None,
            is_gpu_hidden: false,
            run_time: Some(60),
        }
    }

    fn parsed(frames: &ProcessFrames, order: ProcessOrder) -> Value {
        serde_json::from_str(&frames.in_order(order)).expect("the frame is JSON")
    }

    #[test]
    fn a_frame_carries_the_documented_fields() {
        let frames = ProcessFrames::build(&[sample(7, Some(412.6), Some(5742))])
            .expect("the samples serialize");
        assert_eq!(
            parsed(&frames, ProcessOrder::Cpu),
            json!({
                "data_type": 6,
                "order": "cpu",
                "total": 1,
                "unreadable": 0,
                "processes": [
                    { "pid": 7, "name": "process-7", "cpu": 412.6, "ram": 5742, "run_time": 60 }
                ],
            })
        );
    }

    #[test]
    fn unknown_values_are_sent_as_null() {
        let mut unreadable = sample(7, None, None);
        unreadable.run_time = None;
        let frames = ProcessFrames::build(&[unreadable]).expect("the samples serialize");
        let row = &parsed(&frames, ProcessOrder::Ram)["processes"][0];
        assert_eq!(
            (&row["cpu"], &row["ram"], &row["run_time"]),
            (&Value::Null, &Value::Null, &Value::Null)
        );
    }

    #[test]
    fn a_machine_with_a_gpu_sends_its_use_and_an_order_by_it() {
        let using = |pid, gpu| ProcessSample {
            gpu: Some(gpu),
            ..sample(pid, Some(1.0), Some(1))
        };
        let frames = ProcessFrames::build(&[using(1, None), using(2, Some(61.3))])
            .expect("the samples serialize");
        let list = parsed(&frames, ProcessOrder::Gpu);
        assert_eq!(
            (&list["order"], &list["unreadable"]),
            (&json!("gpu"), &json!(0))
        );
        assert_eq!(list["processes"][0]["gpu"], 61.3);
        assert_eq!(list["processes"][1].get("gpu"), Some(&Value::Null));
    }

    #[test]
    fn without_a_gpu_the_list_by_gpu_is_the_one_by_cpu() {
        let frames =
            ProcessFrames::build(&[sample(1, Some(1.0), Some(1))]).expect("the samples serialize");
        assert_eq!(parsed(&frames, ProcessOrder::Gpu)["order"], "cpu");
    }

    #[test]
    fn the_total_counts_processes_beyond_the_listed_rows() {
        let samples: Vec<ProcessSample> = (1..=100)
            .map(|pid| sample(pid, Some(1.0), Some(1)))
            .collect();
        let frames = ProcessFrames::build(&samples).expect("the samples serialize");
        assert_eq!(parsed(&frames, ProcessOrder::Cpu)["total"], 100);
    }

    #[test]
    fn processes_without_access_are_counted_but_new_ones_are_not() {
        let without_access = ProcessSample {
            run_time: None,
            ..sample(1, None, None)
        };
        let new = sample(2, None, Some(1));
        let kernel_thread = sample(3, Some(0.0), None);
        let frames = ProcessFrames::build(&[without_access, new, kernel_thread])
            .expect("the samples serialize");
        assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 1);
        assert_eq!(parsed(&frames, ProcessOrder::Ram)["unreadable"], 1);
    }

    #[test]
    fn processes_whose_gpu_use_is_hidden_are_counted_by_gpu_only() {
        let foreign = ProcessSample {
            gpu: Some(None),
            is_gpu_hidden: true,
            ..sample(1, Some(1.0), Some(1))
        };
        let unaccounted = ProcessSample {
            gpu: Some(None),
            ..sample(2, Some(1.0), Some(1))
        };
        let frames = ProcessFrames::build(&[foreign, unaccounted]).expect("the samples serialize");
        assert_eq!(parsed(&frames, ProcessOrder::Gpu)["unreadable"], 1);
        assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 0);
        assert!(!frames.in_order(ProcessOrder::Gpu).contains("hidden"));
    }

    #[test]
    fn a_process_whose_ram_is_known_without_access_is_missing_by_cpu_only() {
        let protected = ProcessSample {
            run_time: None,
            ..sample(1, None, Some(900))
        };
        let frames = ProcessFrames::build(&[protected]).expect("the samples serialize");
        assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 1);
        assert_eq!(parsed(&frames, ProcessOrder::Ram)["unreadable"], 0);
    }

    #[test]
    fn only_the_documented_orders_are_decoded() {
        let decoded: Vec<Option<ProcessOrder>> = [0, 1, 2, 3, u64::MAX]
            .into_iter()
            .map(ProcessOrder::from_message)
            .collect();
        assert_eq!(
            decoded,
            vec![
                Some(ProcessOrder::Cpu),
                Some(ProcessOrder::Ram),
                Some(ProcessOrder::Gpu),
                None,
                None
            ]
        );
    }
}
