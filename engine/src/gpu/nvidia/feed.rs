//! The readings of a reader process, for whoever asks.

use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use tokio::sync::watch;

use super::reader::Task;
use crate::config;

/// What a reader tells about one GPU.
pub trait Reading: DeserializeOwned + Clone + Send + Sync + 'static {
    const TASK: Task;
    const INTERVAL: Duration;

    /// Whether the values are within their range.
    fn is_plausible(&self) -> bool;
}

/// A reading per GPU, `None` for one that could not be read.
pub type Readings<R> = Vec<Option<R>>;

/// Readings with the time they arrived.
pub type Newest<R> = Option<(Instant, Readings<R>)>;

/// The newest readings of a reader, which runs only while they are asked for.
pub struct Feed<R> {
    demand: watch::Sender<()>,
    newest: watch::Receiver<Newest<R>>,
}

impl<R: Reading> Feed<R> {
    /// An empty feed, the signal that its readings are wanted, and where they go.
    pub fn new() -> (Self, watch::Receiver<()>, watch::Sender<Newest<R>>) {
        let (demand, wanted) = watch::channel(());
        let (publish, newest) = watch::channel(None);
        (Feed { demand, newest }, wanted, publish)
    }

    /// The newest readings, unless they are too old. Does not wait for any: the
    /// first ones are there some time after the first call.
    pub fn newest(&self) -> Option<Readings<R>> {
        self.demand.send_replace(());
        let newest = self.newest.borrow();
        let (taken, readings) = newest.as_ref()?;
        (taken.elapsed() <= R::INTERVAL * 2 + config::STATS_INTERVAL).then(|| readings.clone())
    }

    /// A feed of fixed readings.
    #[cfg(test)]
    pub fn of(readings: Option<Readings<R>>) -> Self {
        Self::taken_before(Duration::ZERO, readings)
    }

    /// A feed of fixed readings that are `age` old.
    #[cfg(test)]
    pub fn taken_before(age: Duration, readings: Option<Readings<R>>) -> Self {
        let taken = Instant::now()
            .checked_sub(age)
            .expect("the system runs longer");
        Feed {
            demand: watch::channel(()).0,
            newest: watch::channel(readings.map(|readings| (taken, readings))).1,
        }
    }
}
