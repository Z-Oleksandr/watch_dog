use std::fs;
use std::path::{Path, PathBuf};

use super::super::tests::{FakeDriver, FIRST, SECOND_CARD};
use super::super::Load;
use super::*;

const HEALTHY: &str = r#"while echo '{"reading":[42]}'; do sleep 0.05; done"#;
const STUCK: &str = "exec sleep 1000";

/// Real time after which something that should happen counts as missing.
const PATIENCE: Duration = Duration::from_secs(10);

const SHORT: Limits = Limits {
    first_answer: Duration::from_millis(400),
    answer: Duration::from_millis(400),
    idle: Duration::from_millis(400),
    retry: Duration::from_millis(50),
    max_retry: Duration::from_millis(100),
};

/// Limits that no test waits for.
const PATIENT: Limits = Limits {
    first_answer: Duration::from_secs(1000),
    answer: Duration::from_secs(1000),
    ..SHORT
};

/// A supervisor whose readers are shell scripts that note their PIDs.
struct Running {
    driver: FakeDriver,
    feed: Feed<Load>,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<()>,
    starts: PathBuf,
}

fn start(script: &'static str, addresses: &[&str]) -> Running {
    start_with(SHORT, script, addresses)
}

fn start_with(limits: Limits, script: &'static str, addresses: &[&str]) -> Running {
    let (driver, supervisor, feed) = supervisor_of(limits, script, addresses);
    Running {
        starts: driver.root.join("started"),
        driver,
        feed,
        shutdown: supervisor.shutdown.clone(),
        task: tokio::spawn(supervisor.run()),
    }
}

fn supervisor_of(
    limits: Limits,
    script: &'static str,
    addresses: &[&str],
) -> (FakeDriver, Supervisor<Load>, Feed<Load>) {
    let driver = addresses.iter().fold(FakeDriver::new(), |driver, address| {
        driver.with_card(address, "on")
    });
    let noted = driver.root.join("started");
    let start: StartReader = Box::new(move |_, addresses| {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!("echo $$ $* >> {}; {script}", noted.display()))
            .arg("sh")
            .args(addresses)
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        command
    });
    let (supervisor, feed) = supervise(driver.cards(), start, limits, CancellationToken::new());
    (driver, supervisor, feed)
}

impl Running {
    /// The PID and the arguments of every reader so far.
    fn started(&self) -> Vec<(String, String)> {
        fs::read_to_string(&self.starts)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(pid, addresses)| (pid.to_string(), addresses.to_string()))
            .collect()
    }

    fn living(&self) -> usize {
        self.started()
            .iter()
            .filter(|(pid, _)| Path::new("/proc").join(pid).exists())
            .count()
    }

    /// Asks for readings until `is_done`, and fails instead of asking for good.
    async fn ask_until(&self, mut is_done: impl FnMut(Option<Vec<Option<Load>>>) -> bool) {
        let started = Instant::now();
        while !is_done(self.feed.newest()) {
            assert!(started.elapsed() < PATIENCE, "it did not happen");
            assert!(self.living() <= 1, "two readers at once");
            sleep(Duration::from_millis(10)).await;
        }
    }

    async fn wait_until_gone(&self) {
        let started = Instant::now();
        while self.living() > 0 {
            assert!(started.elapsed() < PATIENCE, "a reader was left behind");
            sleep(Duration::from_millis(10)).await;
        }
    }
}

#[tokio::test]
async fn a_reader_runs_only_while_its_readings_are_wanted() {
    let running = start(HEALTHY, &[FIRST]);
    sleep(Duration::from_millis(100)).await;
    assert_eq!(running.started().len(), 0);

    running
        .ask_until(|loads| loads == Some(vec![Some(Load(42))]))
        .await;
    sleep(SHORT.idle / 2).await;
    assert_eq!(running.living(), 1);
    running.wait_until_gone().await;
    assert_eq!(running.started().len(), 1);

    running.ask_until(|_| running.started().len() == 2).await;
}

#[tokio::test]
async fn a_gpu_that_may_sleep_by_now_is_not_read_any_more() {
    let script = r#"n=$#; while [ $n = 2 ] && echo '{"reading":[1,2]}' || echo '{"reading":[3]}'; do sleep 0.05; done"#;
    let running = start(script, &[FIRST, SECOND_CARD]);
    running
        .ask_until(|loads| loads == Some(vec![Some(Load(1)), Some(Load(2))]))
        .await;

    running.driver.set_power_control(FIRST, "auto");
    running
        .ask_until(|loads| loads == Some(vec![None, Some(Load(3))]))
        .await;
    assert_eq!(running.started().last().expect("it ran").1, SECOND_CARD);

    running.driver.set_power_control(SECOND_CARD, "auto");
    running.ask_until(|_| running.living() == 0).await;
    let started = running.started().len();
    for _ in 0..20 {
        running.feed.newest();
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(running.started().len(), started);
}

#[tokio::test]
async fn a_reader_that_does_not_answer_is_replaced() {
    let running = start(STUCK, &[FIRST]);
    running.ask_until(|_| running.started().len() == 3).await;
    assert_eq!(running.feed.newest(), None);
    running.shutdown.cancel();
    running.task.await.expect("the supervisor stops");
}

/// Otherwise short visits would start one reader after another, and nobody would
/// learn that the driver is stuck.
#[tokio::test]
async fn a_short_visit_does_not_end_a_reader_before_its_first_reading() {
    let limits = Limits {
        idle: Duration::from_millis(20),
        ..SHORT
    };
    let running = start_with(limits, STUCK, &[FIRST]);
    running.ask_until(|_| running.living() == 1).await;
    sleep(limits.first_answer / 2).await;
    assert_eq!(running.living(), 1);
    running.wait_until_gone().await;
}

#[tokio::test]
async fn a_reader_that_goes_on_answering_is_kept() {
    let limits = Limits {
        idle: PATIENT.answer,
        ..SHORT
    };
    let (_driver, mut supervisor, _feed) = supervisor_of(limits, HEALTHY, &[FIRST]);
    let run = timeout(limits.answer * 3, supervisor.run_reader(&[true]));
    assert!(run.await.is_err(), "the reader was ended");
}

#[tokio::test]
async fn output_that_cannot_be_right_ends_the_reader() {
    for output in [
        r#"echo '{"reading":[101]}'"#,
        r#"echo '{"reading":[1,2]}'"#,
        r#"echo '{"failed":"no driver"}'"#,
        "echo hello",
        "head -c 100000 /dev/zero | tr '\\0' 1",
        "kill -SEGV $$",
    ] {
        let script: &'static str = Box::leak(format!("{output}; {STUCK}").into_boxed_str());
        let mut running = start_with(PATIENT, script, &[FIRST]);
        running.ask_until(|_| running.started().len() >= 2).await;
        assert_eq!(running.feed.newest(), None, "after {output}");
        running.shutdown.cancel();
        (&mut running.task).await.expect("the supervisor stops");
    }
}

#[tokio::test]
async fn stopping_the_engine_ends_the_reader() {
    for script in [HEALTHY, STUCK] {
        let mut running = start(script, &[FIRST]);
        running.ask_until(|_| running.living() == 1).await;
        running.shutdown.cancel();
        timeout(PATIENCE, &mut running.task)
            .await
            .expect("it does not wait for the reader")
            .expect("the supervisor stops");
        running.wait_until_gone().await;
    }
}

#[tokio::test]
async fn failures_are_forgotten_after_a_good_end() {
    let limits = Limits {
        max_retry: PATIENT.answer,
        ..SHORT
    };
    let (_driver, mut supervisor, _feed) = supervisor_of(limits, HEALTHY, &[FIRST]);
    supervisor.failures = 3;
    assert!(supervisor.run_reader(&[true]).await);
    assert_eq!(supervisor.failures, 0);
}

/// Otherwise a panel that is always open would make every pause longer than the last.
#[tokio::test]
async fn failures_are_forgotten_after_long_work() {
    let crash_after_work = r#"for i in 1 2 3 4 5 6; do echo '{"reading":[42]}'; sleep 0.05; done"#;
    let limits = Limits {
        idle: PATIENT.answer,
        ..PATIENT
    };
    let (_driver, mut supervisor, _feed) = supervisor_of(limits, crash_after_work, &[FIRST]);
    supervisor.failures = 3;
    assert!(!supervisor.run_reader(&[true]).await);
    assert_eq!(supervisor.failures, 1);
}

#[test]
fn the_pause_after_failures_grows_up_to_a_limit() {
    let pauses: Vec<u64> = [1, 2, 3, 4, 5, 99]
        .into_iter()
        .map(|failures| LIMITS.pause_after(failures).as_secs())
        .collect();
    assert_eq!(pauses, vec![30, 60, 120, 240, 300, 300]);
}

#[test]
fn text_from_the_reader_cannot_forge_a_log_line() {
    let text = format!("lost\n\u{1b}[31m{}", "x".repeat(300));
    for line in [
        serde_json::json!({ "failed": text }),
        serde_json::json!({ text.as_str(): 1 }),
    ] {
        let reason = parse::<()>(Some(Ok(line.to_string()))).expect_err("nothing was read");
        assert!(reason.contains("lost[31mx"), "{reason}");
        assert_eq!(reason.len(), nvidia::MAX_LOGGED_CHARS);
    }
}
