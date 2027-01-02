use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{timeout, Instant};

use super::*;
use crate::processes::tests::sample;
use crate::processes::{FramesReceiver, ProcessOrder};

const WARM_UP_READS: u32 = config::PROCESS_WARM_UP_DELAYS.len() as u32;
const FAILING_READ: u32 = WARM_UP_READS + 2;
const PATIENCE: Duration = Duration::from_secs(60);

/// Reports the number of the read as the PID, so a test can tell which
/// read a frame came from.
struct CountingReader {
    reads: Arc<AtomicU32>,
    fails: fn(u32) -> bool,
}

impl ReadProcesses for CountingReader {
    fn read(&mut self) -> Vec<ProcessSample> {
        let number = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
        if (self.fails)(number) {
            return Vec::new();
        }
        vec![sample(number, Some(1.0), Some(1))]
    }
}

/// Reports every attempt and never finds a process.
struct FailingReader(mpsc::UnboundedSender<()>);

impl ReadProcesses for FailingReader {
    fn read(&mut self) -> Vec<ProcessSample> {
        let _ = self.0.send(());
        Vec::new()
    }
}

struct TestSampler {
    feed: Arc<ProcessFeed>,
    reads: Arc<AtomicU32>,
}

impl TestSampler {
    fn start(fails: fn(u32) -> bool) -> Self {
        let feed = Arc::new(ProcessFeed::new());
        let reads = Arc::new(AtomicU32::new(0));
        let (sampled, counter) = (Arc::clone(&feed), Arc::clone(&reads));
        tokio::spawn(async move {
            run(&sampled, || CountingReader {
                reads: Arc::clone(&counter),
                fails,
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
    let sampler = TestSampler::start(|_| false);
    sleep(Duration::from_secs(600)).await;
    assert_eq!(sampler.reads(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_first_list_follows_the_warm_up_reads() {
    let sampler = TestSampler::start(|_| false);
    let started = Instant::now();
    let mut receiver = sampler.feed.subscribe();
    let read = next_read(&mut receiver).await;
    let warm_up: Duration = config::PROCESS_WARM_UP_DELAYS.iter().sum();
    assert_eq!(read, u64::from(WARM_UP_READS) + 1);
    assert!(started.elapsed() >= warm_up && started.elapsed() < config::PROCESS_INTERVAL);
}

#[tokio::test(start_paused = true)]
async fn several_subscribers_share_one_read() {
    let sampler = TestSampler::start(|_| false);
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
    let sampler = TestSampler::start(|_| false);
    let mut receiver = sampler.feed.subscribe();
    next_read(&mut receiver).await;
    drop(receiver);
    let reads = sampler.reads();
    sleep(Duration::from_secs(600)).await;
    assert_eq!(sampler.reads(), reads);
}

#[tokio::test(start_paused = true)]
async fn subscribing_and_leaving_in_a_loop_cannot_repeat_the_warm_up_without_pause() {
    let sampler = TestSampler::start(|_| false);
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
    let sampler = TestSampler::start(|_| false);
    let mut receiver = sampler.feed.subscribe();
    next_read(&mut receiver).await;
    drop(receiver);
    assert!(sampler.feed.subscribe().borrow().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_subscriber_after_an_idle_period_never_sees_an_old_list() {
    let sampler = TestSampler::start(|_| false);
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
    let sampler = TestSampler::start(|read| read == FAILING_READ);
    let mut receiver = sampler.feed.subscribe();
    next_read(&mut receiver).await;
    assert!(next_read(&mut receiver).await > u64::from(FAILING_READ));
}

#[tokio::test(start_paused = true)]
async fn a_subscriber_during_a_failure_never_sees_the_list_before_it() {
    let sampler = TestSampler::start(|read| read == FAILING_READ);
    let mut receiver = sampler.feed.subscribe();
    next_read(&mut receiver).await;
    sleep(config::PROCESS_INTERVAL + Duration::from_millis(500)).await;
    assert!(sampler.feed.subscribe().borrow().is_none());
}

#[tokio::test(start_paused = true)]
async fn a_failing_read_is_retried_once_per_interval() {
    let feed = Arc::new(ProcessFeed::new());
    let (attempts, mut attempted) = mpsc::unbounded_channel();
    let sampled = Arc::clone(&feed);
    tokio::spawn(async move { run(&sampled, || FailingReader(attempts.clone())).await });

    let started = Instant::now();
    let _receiver = feed.subscribe();
    for _ in 0..3 {
        attempted.recv().await.expect("the sampler is running");
    }
    assert!(started.elapsed() >= 2 * config::PROCESS_INTERVAL);
}

#[tokio::test(start_paused = true)]
async fn shutdown_ends_the_idle_sampler() {
    let (tracker, shutdown) = (TaskTracker::new(), CancellationToken::new());
    let _feed = spawn(None, &tracker, shutdown.clone());
    sleep(Duration::from_secs(1)).await;
    shutdown.cancel();
    tracker.close();
    timeout(PATIENCE, tracker.wait())
        .await
        .expect("the sampler ends");
}
