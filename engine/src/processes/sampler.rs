use std::fmt;
use std::sync::Arc;

use log::{debug, error, info};
use tokio::task::JoinError;
use tokio::time::{interval, sleep, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::reader::{ReadProcesses, SystemReader};
use super::{ProcessFeed, ProcessFrames, ProcessSample};
use crate::config;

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
pub fn spawn(tracker: &TaskTracker, shutdown: CancellationToken) -> Arc<ProcessFeed> {
    keep_no_process_files_open();
    let feed = Arc::new(ProcessFeed::new());
    let sampled = Arc::clone(&feed);
    tracker.spawn(async move {
        tokio::select! {
            _ = shutdown.cancelled() => info!("Process sampler stopping"),
            _ = run(&sampled, SystemReader::new) => {}
        }
    });
    feed
}

/// On Linux `sysinfo` keeps one file open per process and thread between
/// refreshes, 1477 in a container with 275 processes. Reopening them costs
/// about the same CPU time and leaves the descriptors to the connections.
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
/// for one more interval. Otherwise a client that subscribes and leaves in a
/// loop could restart the warm-up reads without pause.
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
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use serde_json::Value;
    use tokio::time::{timeout, Instant};

    use super::*;
    use crate::processes::tests::sample;
    use crate::processes::{FramesReceiver, ProcessOrder};

    const WARM_UP_READS: u32 = config::PROCESS_WARM_UP_DELAYS.len() as u32;
    const PATIENCE: Duration = Duration::from_secs(60);

    /// Reports the number of the read as the PID, so a test can tell which
    /// read a frame came from.
    struct CountingReader {
        reads: Arc<AtomicU32>,
        fail_on: Option<u32>,
    }

    impl ReadProcesses for CountingReader {
        fn read(&mut self) -> Vec<ProcessSample> {
            let number = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
            if self.fail_on == Some(number) {
                return Vec::new();
            }
            vec![sample(number, Some(1.0), Some(1))]
        }
    }

    struct TestSampler {
        feed: Arc<ProcessFeed>,
        reads: Arc<AtomicU32>,
    }

    impl TestSampler {
        fn start(fail_on: Option<u32>) -> Self {
            let feed = Arc::new(ProcessFeed::new());
            let reads = Arc::new(AtomicU32::new(0));
            let (sampled, counter) = (Arc::clone(&feed), Arc::clone(&reads));
            tokio::spawn(async move {
                run(&sampled, || CountingReader {
                    reads: Arc::clone(&counter),
                    fail_on,
                })
                .await;
            });
            Self { feed, reads }
        }

        fn reads(&self) -> u32 {
            self.reads.load(Ordering::SeqCst)
        }
    }

    /// Waits for the next list and returns the number of the read behind it.
    async fn next_read(receiver: &mut FramesReceiver) -> u64 {
        timeout(PATIENCE, async {
            loop {
                receiver.changed().await.expect("the feed is alive");
                let frame = receiver
                    .borrow_and_update()
                    .as_ref()
                    .map(|frames| frames.in_order(ProcessOrder::Cpu));
                if let Some(frame) = frame {
                    let list: Value = serde_json::from_str(&frame).expect("the frame is JSON");
                    return list["processes"][0]["pid"]
                        .as_u64()
                        .expect("a row has a PID");
                }
            }
        })
        .await
        .expect("a list arrives")
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_read_without_a_subscriber() {
        let sampler = TestSampler::start(None);
        sleep(Duration::from_secs(600)).await;
        assert_eq!(sampler.reads(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_list_follows_the_warm_up_reads() {
        let sampler = TestSampler::start(None);
        let started = Instant::now();
        let mut receiver = sampler.feed.subscribe();
        let read = next_read(&mut receiver).await;
        let warm_up: Duration = config::PROCESS_WARM_UP_DELAYS.iter().sum();
        assert_eq!(read, u64::from(WARM_UP_READS) + 1);
        assert!(started.elapsed() >= warm_up && started.elapsed() < config::PROCESS_INTERVAL);
    }

    #[tokio::test(start_paused = true)]
    async fn several_subscribers_share_one_read() {
        let sampler = TestSampler::start(None);
        let mut receivers = [
            sampler.feed.subscribe(),
            sampler.feed.subscribe(),
            sampler.feed.subscribe(),
        ];
        for receiver in &mut receivers {
            next_read(receiver).await;
        }
        assert_eq!(sampler.reads(), WARM_UP_READS + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn reads_stop_with_the_last_subscriber() {
        let sampler = TestSampler::start(None);
        let mut receiver = sampler.feed.subscribe();
        next_read(&mut receiver).await;
        drop(receiver);
        let reads = sampler.reads();
        sleep(Duration::from_secs(600)).await;
        assert_eq!(sampler.reads(), reads);
    }

    #[tokio::test(start_paused = true)]
    async fn subscribing_and_leaving_in_a_loop_cannot_repeat_the_warm_up_without_pause() {
        let sampler = TestSampler::start(None);
        let minute = Duration::from_secs(60);
        let started = Instant::now();
        while started.elapsed() < minute {
            let receiver = sampler.feed.subscribe();
            sleep(Duration::from_millis(20)).await;
            drop(receiver);
            sleep(Duration::from_millis(480)).await;
        }
        let reads_when_staying = minute.as_secs() / config::PROCESS_INTERVAL.as_secs();
        assert!(u64::from(sampler.reads()) <= 2 * reads_when_staying);
    }

    #[tokio::test(start_paused = true)]
    async fn returning_within_an_interval_shows_the_stored_list_at_once() {
        let sampler = TestSampler::start(None);
        let mut receiver = sampler.feed.subscribe();
        next_read(&mut receiver).await;
        drop(receiver);
        assert!(sampler.feed.subscribe().borrow().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_subscriber_after_an_idle_period_never_sees_an_old_list() {
        let sampler = TestSampler::start(None);
        let mut receiver = sampler.feed.subscribe();
        next_read(&mut receiver).await;
        drop(receiver);
        sleep(Duration::from_secs(600)).await;
        let reads_before = u64::from(sampler.reads());

        let mut receiver = sampler.feed.subscribe();
        assert!(receiver.borrow().is_none());
        assert!(next_read(&mut receiver).await > reads_before);
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_without_processes_is_retried() {
        let failing_read = WARM_UP_READS + 2;
        let sampler = TestSampler::start(Some(failing_read));
        let mut receiver = sampler.feed.subscribe();
        next_read(&mut receiver).await;
        assert!(next_read(&mut receiver).await > u64::from(failing_read));
    }

    #[tokio::test(start_paused = true)]
    async fn a_subscriber_during_a_failure_never_sees_the_list_before_it() {
        let failing_read = WARM_UP_READS + 2;
        let sampler = TestSampler::start(Some(failing_read));
        let mut receiver = sampler.feed.subscribe();
        next_read(&mut receiver).await;
        sleep(config::PROCESS_INTERVAL + Duration::from_millis(500)).await;
        assert!(sampler.feed.subscribe().borrow().is_none());
    }
}
