//! Turns the busy times a driver adds up into a share of the time between two
//! reads.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

use crate::config;

/// The previous read of a set of counters, each identified by a `K` that is
/// never given to another one.
pub struct BusyTime<K> {
    previous: Option<Reading<K>>,
    /// Whether a counter that went down is held at its highest value.
    is_holding: bool,
}

struct Reading<K> {
    taken: Instant,
    busy_ns: HashMap<K, u64>,
}

impl<K: Eq + Hash + Clone> BusyTime<K> {
    /// For counters that go down when a part of what they add up is closed, and
    /// count on from there.
    #[cfg(any(target_os = "macos", test))]
    pub fn new() -> Self {
        BusyTime {
            previous: None,
            is_holding: false,
        }
    }

    /// For counters that go down by mistake and come back. Their highest value
    /// is kept until they pass it, as the kernel asks for the ones of a DRM
    /// client.
    #[cfg(any(target_os = "linux", test))]
    pub fn holding_the_highest() -> Self {
        BusyTime {
            previous: None,
            is_holding: true,
        }
    }

    /// Whether the next read at `now` has something recent to be compared with.
    pub fn has_baseline(&self, now: Instant) -> bool {
        self.previous
            .as_ref()
            .is_some_and(|previous| previous.is_recent(now))
    }

    /// Stores a complete read and returns how much of the time since the
    /// previous one each counter was busy, in percent. `None` if there is no
    /// recent one.
    ///
    /// A counter that is new started within the interval, so all of its time
    /// counts. One that went down lost the time of something that was closed;
    /// what it did meanwhile is unknown and taken as nothing.
    pub fn advance(
        &mut self,
        now: Instant,
        mut busy_ns: HashMap<K, u64>,
    ) -> Option<HashMap<K, f64>> {
        let shares = self
            .previous
            .as_ref()
            .filter(|previous| previous.is_recent(now))
            .map(|previous| previous.shares_until(now, &busy_ns));
        if let Some(previous) = self.previous.as_ref().filter(|_| self.is_holding) {
            for (key, busy) in &mut busy_ns {
                *busy = previous.busy_ns.get(key).copied().unwrap_or(0).max(*busy);
            }
        }
        self.previous = Some(Reading {
            taken: now,
            busy_ns,
        });
        shares
    }
}

impl<K: Eq + Hash + Clone> Reading<K> {
    fn is_recent(&self, now: Instant) -> bool {
        let age = now.saturating_duration_since(self.taken);
        !age.is_zero() && age <= config::GPU_BASELINE_LIMIT
    }

    fn shares_until(&self, now: Instant, busy_ns: &HashMap<K, u64>) -> HashMap<K, f64> {
        let interval_ns = now.saturating_duration_since(self.taken).as_nanos() as f64;
        busy_ns
            .iter()
            .map(|(key, busy)| {
                let before = self.busy_ns.get(key).copied().unwrap_or(0);
                let share = busy.saturating_sub(before) as f64 / interval_ns * 100.0;
                (key.clone(), share)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SECOND: Duration = Duration::from_secs(1);

    fn ms(values: &[(u32, u64)]) -> HashMap<u32, u64> {
        values
            .iter()
            .map(|(key, busy)| (*key, busy * 1_000_000))
            .collect()
    }

    /// The shares after a second in which `before` became `after`.
    fn shares(before: &[(u32, u64)], after: &[(u32, u64)]) -> HashMap<u32, f64> {
        let start = Instant::now();
        let mut busy_time = BusyTime::new();
        busy_time.advance(start, ms(before));
        busy_time
            .advance(start + SECOND, ms(after))
            .expect("there is a baseline")
    }

    #[test]
    fn the_first_read_has_no_share() {
        let mut busy_time = BusyTime::new();
        assert!(!busy_time.has_baseline(Instant::now()));
        assert_eq!(busy_time.advance(Instant::now(), ms(&[(1, 500)])), None);
    }

    #[test]
    fn a_share_is_the_growth_over_the_interval() {
        let shares = shares(&[(1, 9_000), (2, 70)], &[(1, 9_500), (2, 70)]);
        assert_eq!(shares, HashMap::from([(1, 50.0), (2, 0.0)]));
    }

    #[test]
    fn a_new_counter_counts_from_its_start() {
        assert_eq!(shares(&[], &[(1, 250)]), HashMap::from([(1, 25.0)]));
    }

    #[test]
    fn a_closed_counter_has_no_share() {
        assert_eq!(shares(&[(1, 250)], &[]), HashMap::new());
    }

    #[test]
    fn a_counter_that_went_down_counts_as_idle_and_then_from_its_new_value() {
        let start = Instant::now();
        let mut busy_time = BusyTime::new();
        busy_time.advance(start, ms(&[(1, 900)]));
        let dropped = busy_time.advance(start + SECOND, ms(&[(1, 100)]));
        let later = busy_time.advance(start + 2 * SECOND, ms(&[(1, 400)]));
        assert_eq!(dropped, Some(HashMap::from([(1, 0.0)])));
        assert_eq!(later, Some(HashMap::from([(1, 30.0)])));
    }

    #[test]
    fn a_held_counter_counts_on_once_it_passes_its_highest_value() {
        let start = Instant::now();
        let mut busy_time = BusyTime::holding_the_highest();
        busy_time.advance(start, ms(&[(1, 900)]));
        let dropped = busy_time.advance(start + SECOND, ms(&[(1, 100)]));
        let back = busy_time.advance(start + 2 * SECOND, ms(&[(1, 1150)]));
        assert_eq!(dropped, Some(HashMap::from([(1, 0.0)])));
        assert_eq!(back, Some(HashMap::from([(1, 25.0)])));
    }

    #[test]
    fn two_reads_at_the_same_moment_have_no_share() {
        let now = Instant::now();
        let mut busy_time = BusyTime::new();
        busy_time.advance(now, ms(&[(1, 100)]));
        assert_eq!(busy_time.advance(now, ms(&[(1, 200)])), None);
    }

    #[test]
    fn a_read_from_before_a_pause_is_not_compared() {
        let start = Instant::now();
        let after_pause = start + config::GPU_BASELINE_LIMIT + SECOND;
        let mut busy_time = BusyTime::new();
        busy_time.advance(start, ms(&[(1, 100)]));
        assert!(busy_time.has_baseline(start + SECOND));
        assert!(!busy_time.has_baseline(after_pause));
        assert_eq!(busy_time.advance(after_pause, ms(&[(1, 200)])), None);
    }
}
