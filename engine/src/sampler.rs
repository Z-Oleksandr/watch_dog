use std::sync::Arc;

use log::{debug, error, info};
use tokio::sync::broadcast;
use tokio::time::{interval, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::background_read::BackgroundRead;
use crate::battery::{self, BatteryStatus};
use crate::config;
use crate::disk_temps::read_disk_temperatures;
use crate::gpu::{GpuLoads, LoadReader};
use crate::system_stats::{self, SystemStats};
use crate::temperatures::read_temperatures;
use crate::topology::{HardwareHandles, Topology};

/// One tick of readings: the wire payload every connection forwards verbatim,
/// alongside the typed values the recorder aggregates.
pub struct StatsSnapshot {
    pub json: Arc<str>,
    pub stats: SystemStats,
}

pub type StatsReceiver = broadcast::Receiver<Arc<StatsSnapshot>>;

/// Hands every snapshot to the panels and to the recorder. The panels share one
/// channel and the recorder has another, which tells the sampler whether a panel is
/// open.
#[derive(Clone)]
pub struct StatsFeed {
    panels: broadcast::Sender<Arc<StatsSnapshot>>,
    recordings: broadcast::Sender<Arc<StatsSnapshot>>,
}

impl StatsFeed {
    pub fn new() -> Self {
        StatsFeed {
            panels: broadcast::channel(config::BROADCAST_CAPACITY).0,
            recordings: broadcast::channel(config::BROADCAST_CAPACITY).0,
        }
    }

    /// The snapshots for a panel, with everything that can be read.
    pub fn watch(&self) -> StatsReceiver {
        self.panels.subscribe()
    }

    /// The snapshots for a recording, which does not store the GPU: its load is
    /// unknown in them unless a panel is open as well.
    pub fn record(&self) -> StatsReceiver {
        self.recordings.subscribe()
    }

    pub fn has_panels(&self) -> bool {
        self.panels.receiver_count() > 0
    }

    fn has_listeners(&self) -> bool {
        self.has_panels() || self.recordings.receiver_count() > 0
    }

    fn send(&self, snapshot: Arc<StatsSnapshot>) {
        for channel in [&self.panels, &self.recordings] {
            if channel.receiver_count() == 0 {
                continue;
            }
            // The only error here is "every subscriber went away between the count
            // check and now", which is ordinary.
            if let Err(e) = channel.send(Arc::clone(&snapshot)) {
                debug!("No stats subscribers remaining: {}", e);
            }
        }
    }
}

/// Counts stats ticks down to the next run of a slower, more expensive read.
/// Due on the first tick and again after every `every` ticks.
struct Cadence {
    every: u32,
    remaining: u32,
}

impl Cadence {
    fn new(every: u32) -> Self {
        Cadence {
            every: every.max(1),
            remaining: 0,
        }
    }

    /// Whether the read is due on this tick; advances the countdown.
    fn tick(&mut self) -> bool {
        if self.remaining == 0 {
            self.remaining = self.every - 1;
            true
        } else {
            self.remaining -= 1;
            false
        }
    }

    /// Makes the next tick due, so readings cached before an idle period are
    /// never shown to a newly connected client.
    fn reset(&mut self) {
        self.remaining = 0;
    }
}

/// Starts the single sampling task that feeds every consumer.
///
/// Sampling used to run per connection, so cost scaled with the number of open
/// browsers. One task now samples once per tick, serializes once, and hands the
/// same `Arc` to every subscriber.
pub fn spawn(
    topology: Arc<Topology>,
    handles: HardwareHandles,
    gpu_loads: Option<LoadReader>,
    tracker: &TaskTracker,
    shutdown: CancellationToken,
) -> StatsFeed {
    let feed = StatsFeed::new();
    let sampled = feed.clone();
    let battery = topology
        .has_battery
        .then(|| BackgroundRead::new("Battery", battery::read));
    let gpus = gpu_loads.map(|mut loads| BackgroundRead::new("GPU", move || loads.read()));

    tracker.spawn(async move {
        run(topology, handles, battery, gpus, sampled, shutdown).await;
    });

    feed
}

async fn run(
    topology: Arc<Topology>,
    handles: HardwareHandles,
    mut battery: Option<BackgroundRead<BatteryStatus>>,
    mut gpus: Option<BackgroundRead<GpuLoads>>,
    feed: StatsFeed,
    shutdown: CancellationToken,
) {
    let mut ticker = interval(config::STATS_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut temp_cadence = Cadence::new(config::temp_every_n_ticks());
    let mut disk_temp_cadence = Cadence::new(config::disk_temp_every_n_ticks());
    let mut battery_cadence = Cadence::new(config::battery_every_n_ticks());
    let mut handles = Some(handles);
    let mut cached_temperatures: Vec<f32> = Vec::new();
    let mut cached_disk_temperatures: Vec<Option<f32>> = Vec::new();

    info!(
        "Stats sampler started at {:?} interval",
        config::STATS_INTERVAL
    );

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                info!("Stats sampler stopping");
                return;
            }
            _ = ticker.tick() => {}
        }

        // With nobody listening there is nothing to compute. This keeps an idle
        // engine at zero cost, which is how it behaved before the refactor.
        if !feed.has_listeners() {
            temp_cadence.reset();
            disk_temp_cadence.reset();
            battery_cadence.reset();
            if let Some(battery) = &mut battery {
                battery.reset();
            }
            if let Some(gpus) = &mut gpus {
                gpus.reset();
            }
            continue;
        }

        let taken = match handles.take() {
            Some(handles) => handles,
            None => {
                error!("Sampler lost its hardware handles, stopping engine");
                shutdown.cancel();
                return;
            }
        };

        let read_temps = temp_cadence.tick();
        let read_disk_temps = disk_temp_cadence.tick();

        let topology_ref = Arc::clone(&topology);
        let previous_temperatures = cached_temperatures.clone();
        let previous_disk_temperatures = cached_disk_temperatures.clone();
        let battery_status = battery.as_mut().map(|battery| {
            if battery_cadence.tick() {
                battery.start();
            }
            battery.latest()
        });
        let is_watched = feed.has_panels();
        if let Some(gpus) = &mut gpus {
            if is_watched {
                gpus.start();
            } else {
                gpus.reset();
            }
        }

        // sysinfo reads procfs and sysfs synchronously. Reading an NVMe
        // temperature alone blocks for ~12 ms, so this never runs on a runtime
        // worker thread. Drive temperatures are the same kind of read.
        let sampled = tokio::task::spawn_blocking(move || {
            let mut handles = taken;
            let temperatures = if read_temps {
                read_temperatures(&mut handles.components, &topology_ref.temp_registry)
            } else {
                previous_temperatures
            };
            let disk_temperatures = if read_disk_temps {
                read_disk_temperatures(&topology_ref.disk_temp_registry, &temperatures)
            } else {
                previous_disk_temperatures
            };
            let stats = system_stats::collect(
                &mut handles,
                &topology_ref,
                temperatures.clone(),
                disk_temperatures.clone(),
                battery_status,
            );
            (handles, stats, temperatures, disk_temperatures)
        })
        .await;

        let (returned_handles, mut stats, temperatures, disk_temperatures) = match sampled {
            Ok(sampled) => sampled,
            Err(e) => {
                error!("Stats sampling task failed: {}", e);
                shutdown.cancel();
                return;
            }
        };

        handles = Some(returned_handles);
        cached_temperatures = temperatures;
        cached_disk_temperatures = disk_temperatures;

        if let Some(gpus) = &mut gpus {
            stats.gpu_usage = is_watched
                .then(|| gpus.latest())
                .flatten()
                .unwrap_or_else(|| vec![None; topology.gpu_count]);
        }

        let json = match serde_json::to_string(&stats) {
            Ok(json) => json,
            Err(e) => {
                error!("Failed to serialize system stats: {}", e);
                continue;
            }
        };

        feed.send(Arc::new(StatsSnapshot {
            json: Arc::from(json.as_str()),
            stats,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};
    use sysinfo::{Components, Disks, Networks, System};

    use crate::background_read::tests::never_return;
    use crate::battery::BatteryError;
    use crate::disk_temps::DiskTempRegistry;
    use crate::temperatures::init_temp_sensors;

    #[test]
    fn a_cadence_is_due_on_its_first_tick() {
        let mut cadence = Cadence::new(5);
        assert!(cadence.tick());
    }

    #[test]
    fn a_cadence_is_due_once_every_n_ticks() {
        let mut cadence = Cadence::new(3);
        let due: Vec<bool> = (0..7).map(|_| cadence.tick()).collect();
        assert_eq!(due, vec![true, false, false, true, false, false, true]);
    }

    #[test]
    fn a_reset_cadence_is_due_on_the_next_tick() {
        let mut cadence = Cadence::new(30);
        cadence.tick();
        cadence.tick();
        cadence.reset();
        assert!(cadence.tick());
    }

    #[test]
    fn a_zero_cadence_runs_every_tick() {
        let mut cadence = Cadence::new(0);
        assert!(cadence.tick());
        assert!(cadence.tick());
    }

    /// A sampler on a machine without disks, sensors or interfaces.
    struct TestSampler {
        feed: StatsFeed,
        frames: StatsReceiver,
        shutdown: CancellationToken,
        task: tokio::task::JoinHandle<()>,
    }

    impl TestSampler {
        async fn next_frame(&mut self) -> Value {
            let snapshot = self.frames.recv().await.expect("the sampler keeps running");
            serde_json::from_str(&snapshot.json).expect("frames are JSON")
        }

        /// The first charge to arrive. Waits in real time, like the battery
        /// thread, because the clock of these tests runs ahead of it.
        async fn next_charge(&mut self) -> f64 {
            let started = Instant::now();
            while started.elapsed() < PATIENCE {
                if let Some(charge) = self.next_frame().await["battery"]["percent"].as_f64() {
                    return charge;
                }
            }
            panic!("no charge arrived");
        }

        /// Leaves the sampler without a client for a while, then connects again.
        async fn reconnect(self) -> Self {
            let TestSampler {
                feed,
                frames,
                shutdown,
                task,
            } = self;
            drop(frames);
            tokio::time::sleep(config::STATS_INTERVAL * 2).await;
            TestSampler {
                frames: feed.watch(),
                feed,
                shutdown,
                task,
            }
        }

        /// Fails if the sampler does not stop on request.
        async fn stop(self) {
            self.shutdown.cancel();
            self.task.await.expect("the sampler stops");
        }
    }

    type ReadBattery = fn() -> Result<BatteryStatus, BatteryError>;

    const HALF_FULL: BatteryStatus = BatteryStatus {
        percent: 50.0,
        external_power: false,
        charging: false,
    };

    /// Real time after which something that should happen counts as missing.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn start_sampler(has_battery: bool, read: ReadBattery) -> TestSampler {
        start_with(
            has_battery.then(|| BackgroundRead::new("Battery", read)),
            0,
            None,
        )
    }

    fn start_with_gpus(
        gpu_count: usize,
        read: impl FnMut() -> Result<GpuLoads, String> + Send + 'static,
    ) -> TestSampler {
        start_with(None, gpu_count, Some(BackgroundRead::new("GPU", read)))
    }

    fn start_with(
        battery: Option<BackgroundRead<BatteryStatus>>,
        gpu_count: usize,
        gpus: Option<BackgroundRead<GpuLoads>>,
    ) -> TestSampler {
        let components = Components::new();
        let topology = Arc::new(Topology {
            disk_names: HashSet::new(),
            counted_interfaces: HashSet::new(),
            temp_registry: init_temp_sensors(&components),
            disk_temp_registry: DiskTempRegistry::unavailable(),
            has_battery: battery.is_some(),
            gpu_count,
            has_process_gpu: false,
            system_data_json: Arc::from("{}"),
        });
        let handles = HardwareHandles {
            system: System::new(),
            networks: Networks::new(),
            networks_read_at: tokio::time::Instant::now(),
            disks: Disks::new(),
            components,
        };
        let feed = StatsFeed::new();
        let frames = feed.watch();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            topology,
            handles,
            battery,
            gpus,
            feed.clone(),
            shutdown.clone(),
        ));
        TestSampler {
            feed,
            frames,
            shutdown,
            task,
        }
    }

    async fn sampled_frames(has_battery: bool, read: ReadBattery, count: usize) -> Vec<Value> {
        let mut sampler = start_sampler(has_battery, read);
        let mut frames = Vec::new();
        for _ in 0..count {
            frames.push(sampler.next_frame().await);
        }
        sampler.stop().await;
        frames
    }

    #[tokio::test(start_paused = true)]
    async fn the_network_interval_includes_the_time_without_a_client() {
        async fn next_interval(sampler: &mut TestSampler) -> u64 {
            let frame = sampler.next_frame().await;
            frame["network_interval_ms"].as_u64().expect("a number")
        }

        let mut sampler = start_sampler(false, || Ok(HALF_FULL));
        next_interval(&mut sampler).await;
        assert_eq!(next_interval(&mut sampler).await, 1000);
        let mut sampler = sampler.reconnect().await;
        assert!(next_interval(&mut sampler).await >= 2000);
        assert_eq!(next_interval(&mut sampler).await, 1000);
        sampler.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_without_a_battery_never_sends_one() {
        for frame in sampled_frames(false, || Ok(HALF_FULL), 3).await {
            assert_eq!(frame.get("battery"), None);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_battery_read_that_never_returns_does_not_stop_the_frames() {
        for frame in sampled_frames(true, never_return, 15).await {
            assert_eq!(frame.get("battery"), Some(&Value::Null));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_battery_reading_reaches_the_frames() {
        let mut sampler = start_sampler(true, || Ok(HALF_FULL));
        assert_eq!(sampler.next_charge().await, 50.0);
        sampler.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_battery_is_read_on_its_own_slow_cadence() {
        static READS: AtomicU32 = AtomicU32::new(0);
        let every = config::battery_every_n_ticks();
        sampled_frames(
            true,
            || {
                READS.fetch_add(1, Ordering::SeqCst);
                Ok(HALF_FULL)
            },
            3 * every as usize,
        )
        .await;
        assert!(READS.load(Ordering::SeqCst) <= 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_returning_client_gets_a_fresh_battery_reading_at_once() {
        static READS: AtomicU32 = AtomicU32::new(0);
        /// Charges by a percent with every read.
        fn charging() -> Result<BatteryStatus, BatteryError> {
            let reads = READS.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(BatteryStatus {
                percent: reads as f32,
                ..HALF_FULL
            })
        }

        let mut sampler = start_sampler(true, charging);
        let old_charge = sampler.next_charge().await;
        let mut sampler = sampler.reconnect().await;
        let reads_before = old_charge as u32;

        let first = sampler.next_frame().await;
        assert_ne!(first["battery"]["percent"].as_f64(), Some(old_charge));
        let started = Instant::now();
        while READS.load(Ordering::SeqCst) == reads_before && started.elapsed() < PATIENCE {
            std::thread::yield_now();
        }
        assert!(READS.load(Ordering::SeqCst) > reads_before);
        sampler.stop().await;
    }

    /// The first loads to arrive, waited for in real time like a charge.
    async fn next_loads(sampler: &mut TestSampler) -> Value {
        let started = Instant::now();
        while started.elapsed() < PATIENCE {
            let loads = sampler.next_frame().await["gpu_usage"].take();
            if loads[0].is_number() {
                return loads;
            }
        }
        panic!("no load arrived");
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_without_a_gpu_never_sends_a_load() {
        for frame in sampled_frames(false, || Ok(HALF_FULL), 3).await {
            assert_eq!(frame.get("gpu_usage"), None);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn gpu_loads_reach_the_frames_in_their_places() {
        let mut sampler = start_with_gpus(2, || Ok(vec![Some(12.5), None]));
        assert_eq!(next_loads(&mut sampler).await, json!([12.5, null]));
        sampler.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_gpu_read_that_never_returns_does_not_stop_the_frames() {
        let mut sampler = start_with_gpus(2, never_return);
        for _ in 0..15 {
            assert_eq!(sampler.next_frame().await["gpu_usage"], json!([null, null]));
        }
        sampler.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_gpu_is_read_only_while_there_is_a_client() {
        let reads = Arc::new(AtomicU32::new(0));
        let is_hanging = Arc::new(AtomicBool::new(false));
        let (counted, hangs) = (Arc::clone(&reads), Arc::clone(&is_hanging));
        let mut sampler = start_with_gpus(1, move || {
            counted.fetch_add(1, Ordering::SeqCst);
            if hangs.load(Ordering::SeqCst) {
                never_return()
            }
            Ok(vec![Some(50.0)])
        });
        next_loads(&mut sampler).await;
        let TestSampler {
            feed,
            frames,
            shutdown,
            task,
        } = sampler;
        drop(frames);
        tokio::time::sleep(config::STATS_INTERVAL).await;
        std::thread::sleep(Duration::from_millis(50));
        let reads_at_leaving = reads.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert_eq!(reads.load(Ordering::SeqCst), reads_at_leaving);

        is_hanging.store(true, Ordering::SeqCst);
        let mut frames = feed.watch();
        let first = frames.recv().await.expect("the sampler keeps running");
        assert_eq!(first.stats.gpu_usage, vec![None]);
        shutdown.cancel();
        task.await.expect("the sampler stops");
    }

    #[tokio::test(start_paused = true)]
    async fn a_recording_alone_neither_reads_the_gpu_nor_keeps_an_old_load() {
        let reads = Arc::new(AtomicU32::new(0));
        let is_slow = Arc::new(AtomicBool::new(false));
        let (counted, waits) = (Arc::clone(&reads), Arc::clone(&is_slow));
        let mut sampler = start_with_gpus(1, move || {
            counted.fetch_add(1, Ordering::SeqCst);
            while waits.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(vec![Some(50.0)])
        });
        next_loads(&mut sampler).await;

        let TestSampler {
            feed,
            frames,
            shutdown,
            task,
        } = sampler;
        let mut recording = feed.record();
        drop(frames);
        let reads_at_leaving = reads.load(Ordering::SeqCst);
        for _ in 0..60 {
            let recorded = tokio::time::timeout(PATIENCE, recording.recv())
                .await
                .expect("a recording alone gets frames")
                .expect("the sampler keeps running");
            assert_eq!(recorded.stats.gpu_usage, vec![None]);
        }
        let may_have_been_starting = 1;
        assert!(reads.load(Ordering::SeqCst) <= reads_at_leaving + may_have_been_starting);

        is_slow.store(true, Ordering::SeqCst);
        let frames = feed.watch();
        let mut sampler = TestSampler {
            feed,
            frames,
            shutdown,
            task,
        };
        assert_eq!(sampler.next_frame().await["gpu_usage"], json!([null]));
        is_slow.store(false, Ordering::SeqCst);
        next_loads(&mut sampler).await;
        sampler.stop().await;
    }
}
