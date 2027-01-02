//! Platform calls that may never return, without ever waiting for one.
//!
//! Driver and firmware libraries are foreign code. Every call runs on a plain
//! thread rather than on the blocking pool: the runtime waits for its blocking
//! tasks on exit, so a call that never returns would keep the engine from
//! stopping.

use std::fmt::Display;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use log::{info, warn};
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::time::{timeout, Instant};

use crate::config;

type ReadOnce<T> = Arc<Mutex<dyn FnMut() -> Result<T, String> + Send>>;

/// A read that was started and has not been answered yet.
struct RunningRead<T> {
    answer: oneshot::Receiver<Result<T, String>>,
    started: Instant,
}

/// Keeps the latest reading of one source. At most one read runs at a time.
pub struct BackgroundRead<T> {
    /// What is read, as the first word of a log line.
    subject: &'static str,
    read: ReadOnce<T>,
    running: Option<RunningRead<T>>,
    latest: Option<T>,
    is_readable: bool,
}

impl<T: Clone + Send + 'static> BackgroundRead<T> {
    /// `read` reads the source once and may block. It may keep what it needs for
    /// the next time, since it never runs twice at once.
    pub fn new<E: Display>(
        subject: &'static str,
        mut read: impl FnMut() -> Result<T, E> + Send + 'static,
    ) -> Self {
        BackgroundRead {
            subject,
            read: Arc::new(Mutex::new(move || read().map_err(|e| e.to_string()))),
            running: None,
            latest: None,
            is_readable: true,
        }
    }

    /// Starts a read in the background, unless one is still running.
    pub fn start(&mut self) {
        self.collect_answer();
        if self.running.is_some() {
            return;
        }
        let read = Arc::clone(&self.read);
        match run_detached(move || {
            let mut read = read.lock().unwrap_or_else(PoisonError::into_inner);
            read()
        }) {
            Ok(answer) => {
                self.running = Some(RunningRead {
                    answer,
                    started: Instant::now(),
                })
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    /// The latest reading; `None` before the first one, after a failed read and
    /// while a read is overdue.
    pub fn latest(&mut self) -> Option<T> {
        self.collect_answer();
        self.latest.clone()
    }

    /// Forgets the reading, so that one from before an idle period is never
    /// shown to a newly connected client.
    pub fn reset(&mut self) {
        self.collect_answer();
        self.latest = None;
    }

    fn collect_answer(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        match running.answer.try_recv() {
            Ok(Ok(reading)) => {
                self.running = None;
                self.latest = Some(reading);
                if !self.is_readable {
                    info!("{} can be read again", self.subject);
                    self.is_readable = true;
                }
            }
            Ok(Err(reason)) => {
                self.running = None;
                self.fail(&reason);
            }
            Err(TryRecvError::Closed) => {
                self.running = None;
                self.fail("the read panicked");
            }
            Err(TryRecvError::Empty) => {
                if running.started.elapsed() >= config::PLATFORM_READ_LIMIT {
                    self.fail("the read does not return");
                }
            }
        }
    }

    /// Drops the reading. Logged once, until a read succeeds again.
    fn fail(&mut self, reason: &str) {
        if self.is_readable {
            warn!("{} cannot be read: {}", self.subject, reason);
        }
        self.latest = None;
        self.is_readable = false;
    }
}

/// Runs a blocking question once, at startup. `None` if it fails or takes
/// longer than `PLATFORM_READ_LIMIT`, so it cannot keep the engine from
/// starting. `question` completes the log line "Could not ...".
pub async fn ask<T: Send + 'static>(
    question: &str,
    call: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let answer = match run_detached(call) {
        Ok(answer) => answer,
        Err(e) => {
            warn!("Could not {}: {}", question, e);
            return None;
        }
    };
    match timeout(config::PLATFORM_READ_LIMIT, answer).await {
        Ok(Ok(answer)) => Some(answer),
        Ok(Err(_)) => {
            warn!("Could not {}: the call panicked", question);
            None
        }
        Err(_) => {
            warn!("Could not {}: the call does not return", question);
            None
        }
    }
}

/// Runs `call` on a thread nobody waits for. The receiver reports an error if
/// the call panics.
fn run_detached<T: Send + 'static>(
    call: impl FnOnce() -> T + Send + 'static,
) -> io::Result<oneshot::Receiver<T>> {
    let (sender, receiver) = oneshot::channel();
    thread::Builder::new()
        .name("platform-read".to_string())
        .spawn(move || {
            // The receiver is gone when the engine is shutting down.
            let _ = sender.send(call());
        })?;
    Ok(receiver)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    /// Stands in for a platform call that hangs.
    pub fn never_return<T>() -> T {
        loop {
            thread::park();
        }
    }

    fn panicking<T>() -> T {
        panic!("platform library failed")
    }

    fn reader(read: fn() -> Result<u32, String>) -> BackgroundRead<u32> {
        BackgroundRead::new("Test source", read)
    }

    /// Waits in real time, and fails instead of waiting for good.
    fn wait_until(mut is_done: impl FnMut() -> bool) {
        let started = std::time::Instant::now();
        while !is_done() {
            assert!(started.elapsed() < Duration::from_secs(10), "no answer");
            thread::yield_now();
        }
    }

    /// Waits until the running read has answered.
    fn answered(source: &mut BackgroundRead<u32>) {
        wait_until(|| {
            source.collect_answer();
            source.running.is_none()
        });
    }

    fn read_once(source: &mut BackgroundRead<u32>, read: fn() -> Result<u32, String>) {
        source.read = Arc::new(Mutex::new(read));
        source.start();
        answered(source);
    }

    #[test]
    fn a_reading_is_available_once_the_read_has_answered() {
        let mut source = reader(|| Ok(50));
        assert_eq!(source.latest(), None);
        source.start();
        answered(&mut source);
        assert_eq!(source.latest(), Some(50));
    }

    #[test]
    fn a_failed_read_clears_the_reading_until_the_next_success() {
        let mut source = reader(|| Ok(50));
        read_once(&mut source, || Ok(50));
        read_once(&mut source, || Err("gone".to_string()));
        assert_eq!(source.latest(), None);
        assert!(!source.is_readable);
        read_once(&mut source, || Ok(50));
        assert_eq!(source.latest(), Some(50));
        assert!(source.is_readable);
    }

    #[test]
    fn a_panicking_read_only_clears_the_reading() {
        let mut source = reader(|| Ok(50));
        read_once(&mut source, || Ok(50));
        read_once(&mut source, panicking);
        assert_eq!(source.latest(), None);
        read_once(&mut source, || Ok(50));
        assert_eq!(source.latest(), Some(50));
    }

    #[test]
    fn a_new_read_starts_although_nobody_asked_for_the_last_reading() {
        let reads = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&reads);
        let mut source = BackgroundRead::new("Test source", move || {
            Ok::<u32, String>(counted.fetch_add(1, Ordering::SeqCst) + 1)
        });
        for expected in 1..=2 {
            source.start();
            wait_until(|| reads.load(Ordering::SeqCst) == expected);
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(source.latest(), Some(2));
    }

    #[test]
    fn a_reset_forgets_the_reading() {
        let mut source = reader(|| Ok(50));
        read_once(&mut source, || Ok(50));
        source.reset();
        assert_eq!(source.latest(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn an_overdue_read_clears_the_reading_and_stays_the_only_one() {
        let mut source = reader(|| Ok(50));
        read_once(&mut source, || Ok(50));
        source.read = Arc::new(Mutex::new(never_return));
        source.start();
        let started = source.running.as_ref().map(|running| running.started);

        tokio::time::advance(config::PLATFORM_READ_LIMIT - Duration::from_millis(1)).await;
        assert_eq!(source.latest(), Some(50));
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(source.latest(), None);

        source.start();
        assert_eq!(source.running.map(|running| running.started), started);
    }

    #[tokio::test]
    async fn a_question_is_answered() {
        assert_eq!(ask("count", || 3).await, Some(3));
    }

    #[tokio::test]
    async fn a_panicking_question_has_no_answer() {
        assert_eq!(ask("count", panicking::<u32>).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hanging_question_has_no_answer() {
        assert_eq!(ask("count", never_return::<u32>).await, None);
    }
}
