use std::fmt;
use std::sync::Arc;

use log::{debug, error, info};
use tokio::task::JoinError;
use tokio::time::{interval, sleep, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::gpu_reads::GpuReads;
use super::reader::{ReadProcesses, SystemReader};
use super::{ProcessFeed, ProcessFrames, ProcessSample};
use crate::config;
use crate::gpu::ProcessReader;

/// Why a round of reads ended before its subscribers left.
#[derive(Debug)]
enum ReadError {
    Task(JoinError),
    NoProcesses,
    Serialize(serde_json::Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Task(e) => write!(f, "the read task failed: {}", e),
            ReadError::NoProcesses => write!(f, "the system returned no processes"),
            ReadError::Serialize(e) => write!(f, "the list could not be serialized: {}", e),
        }
    }
}

/// Starts the single task that reads processes for every connection.
///
/// Walking the process table is the most expensive read the engine does, so it
/// happens only while somebody is subscribed to the returned feed.
pub fn spawn(
    gpu: Option<ProcessReader>,
    tracker: &TaskTracker,
    shutdown: CancellationToken,
) -> Arc<ProcessFeed> {
    keep_no_process_files_open();
    let gpu = gpu.map(GpuReads::new);
    let feed = Arc::new(ProcessFeed::new());
    let sampled = Arc::clone(&feed);
    tracker.spawn(async move {
        tokio::select! {
            _ = shutdown.cancelled() => info!("Process sampler stopping"),
            _ = run(&sampled, || SystemReader::new(gpu.clone())) => {}
        }
    });
    feed
}

/// On Linux `sysinfo` keeps one file open per process and thread between
/// refreshes, 1477 in a container with 275 processes. Reopening them costs
/// about the same CPU time and leaves the descriptors to the connections.
///
/// As a side effect `sysinfo` raises the engine's own limit for open files to
/// the highest value the system allows it, whether or not a list is ever shown.
fn keep_no_process_files_open() {
    if !sysinfo::set_open_files_limit(0) {
        debug!("This platform has no limit for open process files");
    }
}

async fn run<R: ReadProcesses>(feed: &ProcessFeed, new_reader: impl Fn() -> R) {
    let mut is_failing = false;
    loop {
        feed.wait_for_subscriber().await;
        debug!("Reading processes for a new subscriber");

        match serve_subscribers(feed, new_reader(), &mut is_failing).await {
            Ok(()) => debug!("No process list subscribers left"),
            Err(e) => {
                if !is_failing {
                    error!("Could not read the process list, retrying: {}", e);
                }
                is_failing = true;
                feed.clear();
                sleep(config::PROCESS_INTERVAL).await;
            }
        }
    }
}

/// Publishes a list every `PROCESS_INTERVAL` until nobody is subscribed.
///
/// Reads stop with the last subscriber, but the reader and its schedule stay
/// until a full interval has passed without one. Otherwise a client that
/// subscribes and leaves in a loop could restart the warm-up reads without
/// pause.
async fn serve_subscribers<R: ReadProcesses>(
    feed: &ProcessFeed,
    reader: R,
    is_failing: &mut bool,
) -> Result<(), ReadError> {
    let mut reader = reader;
    for delay in config::PROCESS_WARM_UP_DELAYS {
        (reader, _) = read(reader).await?;
        sleep(delay).await;
    }

    let mut ticker = interval(config::PROCESS_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut was_idle = false;

    loop {
        ticker.tick().await;

        if !feed.has_subscribers() {
            if was_idle {
                return Ok(());
            }
            was_idle = true;
            continue;
        }
        was_idle = false;

        let samples;
        (reader, samples) = read(reader).await?;
        feed.publish(ProcessFrames::build(&samples).map_err(ReadError::Serialize)?);
        *is_failing = false;
    }
}

/// Runs one read on the blocking pool and hands the reader back.
async fn read<R: ReadProcesses>(mut reader: R) -> Result<(R, Vec<ProcessSample>), ReadError> {
    let (reader, samples) = tokio::task::spawn_blocking(move || {
        let samples = reader.read();
        (reader, samples)
    })
    .await
    .map_err(ReadError::Task)?;

    if samples.is_empty() {
        return Err(ReadError::NoProcesses);
    }
    Ok((reader, samples))
}

#[cfg(test)]
mod tests;
