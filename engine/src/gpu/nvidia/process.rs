//! Starts the process that reads the NVIDIA GPUs, takes its readings and ends it
//! when nobody wants them any more.

use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use log::{debug, warn};
use serde::de::DeserializeOwned;
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::{self, sleep, sleep_until, timeout};
use tokio_util::codec::{FramedRead, LinesCodec, LinesCodecError};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::cards::Card;
use super::feed::{Feed, Newest, Reading, Readings};
use super::reader::{Message, Task, ARGUMENT};
use crate::config::{self, nvidia};

/// This very program, even if its file was replaced since it started.
const OWN_PROGRAM: &str = "/proc/self/exe";

/// How long the engine waits for what.
#[derive(Clone, Copy)]
struct Limits {
    first_answer: Duration,
    answer: Duration,
    idle: Duration,
    retry: Duration,
    max_retry: Duration,
}

const LIMITS: Limits = Limits {
    first_answer: nvidia::FIRST_ANSWER_LIMIT,
    answer: nvidia::ANSWER_LIMIT,
    idle: nvidia::IDLE_LIMIT,
    retry: nvidia::RETRY_DELAY,
    max_retry: nvidia::MAX_RETRY_DELAY,
};

impl Limits {
    fn pause_after(&self, failures: u32) -> Duration {
        let doublings = failures.saturating_sub(1).min(16);
        self.retry
            .saturating_mul(1 << doublings)
            .min(self.max_retry)
    }
}

/// How a reader is started, given the PCI addresses of the GPUs to read.
type StartReader = Box<dyn Fn(Task, &[&str]) -> Command + Send + Sync>;

/// Keeps one reader going whenever its readings are wanted.
struct Supervisor<R> {
    cards: Arc<[Card]>,
    start: StartReader,
    limits: Limits,
    demand: watch::Receiver<()>,
    newest: watch::Sender<Newest<R>>,
    shutdown: CancellationToken,
    failures: u32,
}

/// Offers the readings of `cards`. Nothing runs until they are asked for.
pub fn spawn<R: Reading>(
    cards: Vec<Card>,
    tracker: &TaskTracker,
    shutdown: CancellationToken,
) -> Feed<R> {
    let (supervisor, feed) = supervise(cards, Box::new(start_reader), LIMITS, shutdown);
    tracker.spawn(supervisor.run());
    feed
}

fn supervise<R: Reading>(
    cards: Vec<Card>,
    start: StartReader,
    limits: Limits,
    shutdown: CancellationToken,
) -> (Supervisor<R>, Feed<R>) {
    let (feed, demand, newest) = Feed::new();
    let supervisor = Supervisor {
        cards: cards.into(),
        start,
        limits,
        demand,
        newest,
        shutdown,
        failures: 0,
    };
    (supervisor, feed)
}

/// Whether the driver's library can be used, asked in a process of its own and
/// without touching a GPU.
pub async fn check_library() -> Result<(), String> {
    let mut reader = start_reader(Task::Check, &[])
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut lines = lines_of(&mut reader)?;
    let answer = timeout(config::PLATFORM_READ_LIMIT, lines.next()).await;
    let answer = answer.map_err(|_| "the library does not answer".to_string())?;
    parse::<()>(answer)
}

/// Runs without a shell, in no particular folder and with an environment that has
/// only what finding the library needs. Its input stays open and silent: when it
/// closes, the engine is gone.
fn start_reader(task: Task, addresses: &[&str]) -> Command {
    let mut command = Command::new(OWN_PROGRAM);
    command
        .arg(ARGUMENT)
        .arg(task.name())
        .args(addresses)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if let Some(path) = nvidia::library_path() {
        command.env("LD_LIBRARY_PATH", path);
    }
    command
}

impl<R: Reading> Supervisor<R> {
    async fn run(mut self) {
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => return,
                wanted = self.demand.changed() => if wanted.is_err() {
                    return;
                },
            }
            let readable = self.readable_cards().await;
            if !readable.contains(&true) {
                continue;
            }
            if !self.run_reader(&readable).await {
                self.pause().await;
                self.demand.mark_unchanged();
            }
        }
    }

    /// Whether each GPU can still be read, which ends when it may go to sleep.
    async fn readable_cards(&self) -> Vec<bool> {
        let cards = Arc::clone(&self.cards);
        spawn_blocking(move || cards.iter().map(Card::is_always_awake).collect())
            .await
            .unwrap_or_default()
    }

    /// Runs one reader until nobody wants its readings; `false` if it fails. Returns
    /// when it is gone, so that there is never a second one, however long a stuck
    /// driver holds on to it.
    async fn run_reader(&mut self, readable: &[bool]) -> bool {
        let addresses: Vec<&str> = self
            .cards
            .iter()
            .zip(readable)
            .filter(|(_, is_readable)| **is_readable)
            .map(|(card, _)| card.address.as_str())
            .collect();
        let mut reader = match (self.start)(R::TASK, &addresses).spawn() {
            Ok(reader) => reader,
            Err(e) => {
                self.note_failure(&e.to_string());
                return false;
            }
        };
        debug!("Started a process that reads the NVIDIA GPUs");

        let outcome = self.follow(&mut reader, readable).await;
        match &outcome {
            Ok(()) => self.failures = 0,
            Err(reason) => {
                let stops = timeout(nvidia::STOP_NOTICE, self.shutdown.cancelled());
                if stops.await.is_err() {
                    self.note_failure(reason);
                }
            }
        }
        end(&mut reader, &self.shutdown).await;
        outcome.is_ok()
    }

    /// Publishes the readings until nobody has asked for one for a while. The first
    /// one is waited for in any case, so that visits which are shorter than a stuck
    /// driver's time limit cannot hide the failure and start one reader after another.
    ///
    /// The waiting is counted in steps, so that a pause of the engine itself, however
    /// long, counts as one of them and is not blamed on the reader.
    async fn follow(&mut self, reader: &mut Child, readable: &[bool]) -> Result<(), String> {
        let mut lines = lines_of(reader)?;
        let step = self.limits.answer / 10;
        let mut patience = self.limits.first_answer;
        let mut next_step = time::Instant::now() + step;
        let mut idle_from = time::Instant::now() + self.limits.idle;
        let started = time::Instant::now();
        let mut has_answered = false;
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => return Ok(()),
                wanted = self.demand.changed() => {
                    if wanted.is_err() {
                        return Ok(());
                    }
                    idle_from = time::Instant::now() + self.limits.idle;
                }
                line = lines.next() => {
                    self.publish(parse(line)?, readable)?;
                    has_answered = true;
                    patience = self.limits.answer;
                    if started.elapsed() > self.limits.max_retry {
                        self.failures = 0;
                    }
                    if self.readable_cards().await != readable {
                        return Ok(());
                    }
                }
                _ = sleep_until(idle_from), if has_answered => return Ok(()),
                _ = sleep_until(next_step) => {
                    patience = patience.saturating_sub(step);
                    if patience.is_zero() {
                        return Err("the driver does not answer".to_string());
                    }
                    next_step = time::Instant::now() + step;
                }
            }
        }
    }

    fn publish(&self, readings: Readings<R>, readable: &[bool]) -> Result<(), String> {
        let expected = readable.iter().filter(|is_readable| **is_readable).count();
        let is_plausible = readings.iter().flatten().all(Reading::is_plausible);
        if readings.len() != expected || !is_plausible {
            return Err("the readings make no sense".to_string());
        }
        let mut readings = readings.into_iter();
        let in_their_places = readable
            .iter()
            .map(|is_readable| is_readable.then(|| readings.next()).flatten().flatten())
            .collect();
        self.newest
            .send_replace(Some((Instant::now(), in_their_places)));
        Ok(())
    }

    /// Logged once, until a reader has ended without a failure or has worked for
    /// longer than the longest pause.
    fn note_failure(&mut self, reason: &str) {
        if self.failures == 0 {
            let task = R::TASK.name();
            warn!("The {} of NVIDIA GPUs cannot be read: {}", task, reason);
        }
        self.failures = self.failures.saturating_add(1);
    }

    async fn pause(&self) {
        tokio::select! {
            _ = self.shutdown.cancelled() => {}
            _ = sleep(self.limits.pause_after(self.failures)) => {}
        }
    }
}

type Lines = FramedRead<ChildStdout, LinesCodec>;

fn lines_of(reader: &mut Child) -> Result<Lines, String> {
    let output = reader.stdout.take().ok_or("the reader has no output")?;
    let codec = LinesCodec::new_with_max_length(nvidia::MAX_REPORT_BYTES);
    Ok(FramedRead::new(output, codec))
}

fn parse<T: DeserializeOwned>(line: Option<Result<String, LinesCodecError>>) -> Result<T, String> {
    let line = line
        .ok_or("the reader ended unexpectedly")?
        .map_err(|e| e.to_string())?;
    match serde_json::from_str(&line) {
        Ok(Message::Reading(reading)) => Ok(reading),
        Ok(Message::Failed(reason)) => Err(for_the_log(&reason)),
        Err(e) => Err(for_the_log(&format!(
            "the reader printed something else: {e}"
        ))),
    }
}

/// The reason on one line of limited length, as it comes from another process.
fn for_the_log(reason: &str) -> String {
    reason
        .chars()
        .filter(|c| !c.is_control())
        .take(nvidia::MAX_LOGGED_CHARS)
        .collect()
}

/// Kills the reader and waits until it is gone, which the log tells if it takes long.
/// Nothing is lost with it, and the system closes the driver for it. An engine that
/// stops does not wait.
async fn end(reader: &mut Child, shutdown: &CancellationToken) {
    if let Err(e) = reader.start_kill() {
        debug!(
            "The process that read the NVIDIA GPUs is gone already: {}",
            e
        );
    }
    tokio::select! {
        _ = shutdown.cancelled() => {}
        _ = wait_until_gone(reader) => {}
    }
}

async fn wait_until_gone(reader: &mut Child) {
    if timeout(nvidia::IDLE_LIMIT, reader.wait()).await.is_err() {
        warn!("The NVIDIA driver holds on to a process that was ended, so its GPUs are not read");
        if let Err(e) = reader.wait().await {
            debug!("The process cannot be waited for: {}", e);
        }
    }
}

#[cfg(test)]
mod tests;
