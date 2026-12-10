//! Moving-window transfer speed.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Measures throughput over the last `window`, not since the start.
///
/// Feed it cumulative byte counts; [`rate`](Self::rate) divides the bytes
/// moved inside the window by the time elapsed since its oldest sample, so a
/// stalled transfer decays to zero.
#[derive(Debug, Clone)]
pub(crate) struct SpeedMeter {
    window: Duration,
    samples: VecDeque<(Instant, u64)>,
}

impl SpeedMeter {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            samples: VecDeque::new(),
        }
    }

    /// Forgets the history and takes `done` bytes at `now` as the baseline.
    pub fn reset(&mut self, now: Instant, done: u64) {
        self.samples.clear();
        self.samples.push_back((now, done));
    }

    /// Records the cumulative byte count at `now`.
    pub fn record(&mut self, now: Instant, done: u64) {
        self.samples.push_back((now, done));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > self.window)
        {
            self.samples.pop_front();
        }
    }

    /// Bytes per second over the window ending at `now`.
    pub fn rate(&self, now: Instant) -> u64 {
        let Some((first_at, first_done)) = self
            .samples
            .iter()
            .find(|(at, _)| now.saturating_duration_since(*at) <= self.window)
        else {
            return 0;
        };
        let Some((_, last_done)) = self.samples.back() else {
            return 0;
        };
        let elapsed = now.saturating_duration_since(*first_at).as_secs_f64();
        if elapsed <= 0.0 {
            return 0;
        }
        // Truncation is intended: sub-byte precision is irrelevant here.
        (last_done.saturating_sub(*first_done) as f64 / elapsed) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(origin: Instant, seconds: u64) -> Instant {
        origin + Duration::from_secs(seconds)
    }

    #[test]
    fn averages_over_the_window_only() {
        let t0 = Instant::now();
        let mut meter = SpeedMeter::new(Duration::from_secs(3));
        meter.reset(t0, 0);
        // 1000 B/s for 5 s, then 4000 B/s.
        for second in 1..=5 {
            meter.record(secs(t0, second), second * 1000);
        }
        for second in 6..=8 {
            meter.record(secs(t0, second), 5000 + (second - 5) * 4000);
        }
        assert_eq!(meter.rate(secs(t0, 8)), 4000);
    }

    #[test]
    fn stalls_decay_to_zero() {
        let t0 = Instant::now();
        let mut meter = SpeedMeter::new(Duration::from_secs(3));
        meter.reset(t0, 0);
        meter.record(secs(t0, 1), 3000);
        assert_eq!(meter.rate(secs(t0, 1)), 3000);
        assert!(meter.rate(secs(t0, 2)) < 3000);
        assert_eq!(meter.rate(secs(t0, 10)), 0);
    }

    #[test]
    fn rewinds_do_not_underflow() {
        let t0 = Instant::now();
        let mut meter = SpeedMeter::new(Duration::from_secs(3));
        meter.reset(t0, 5000);
        meter.record(secs(t0, 1), 1000);
        assert_eq!(meter.rate(secs(t0, 1)), 0);
    }

    #[test]
    fn a_fresh_meter_reports_zero() {
        let meter = SpeedMeter::new(Duration::from_secs(3));
        assert_eq!(meter.rate(Instant::now()), 0);
    }
}
