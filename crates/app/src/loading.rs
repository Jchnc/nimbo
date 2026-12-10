//! When a loading placeholder (skeleton) should be on screen.
//!
//! A load that finishes quickly must not flash a skeleton, and a skeleton that
//! did appear must not blink away a moment later. [`Gate`] decides, from two
//! timings of the configuration: the skeleton shows once the load has run for
//! `delay`, and stays at least `min_visible` after it first showed.
//! [`Loader`] wraps a gate for views and models: it reads the clock and
//! schedules the repaint at the moments the answer changes.

use std::time::{Duration, Instant};

use gpui_kit::{Context, Task};
use nimbo_config::Loading;

/// The two timings of a [`Gate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// How long a load runs before its skeleton shows.
    pub delay: Duration,
    /// How long a skeleton that showed stays at least.
    pub min_visible: Duration,
}

impl From<&Loading> for Timing {
    fn from(config: &Loading) -> Self {
        Self {
            delay: Duration::from_millis(config.skeleton_delay_ms),
            min_visible: Duration::from_millis(config.skeleton_min_ms),
        }
    }
}

/// Where a placeholder stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing is loading.
    Idle,
    /// A load is running but the skeleton is not due yet; what was on screen
    /// stays, or its space stays blank.
    Waiting,
    /// The skeleton is on screen.
    Skeleton,
}

/// The skeleton rules for one placeholder. Pure: every method takes the
/// current time.
#[derive(Debug, Clone)]
pub struct Gate {
    timing: Timing,
    /// When the load that is (or was) running began, counting from the moment
    /// its skeleton is due.
    started: Option<Instant>,
    /// When that load finished, if it has.
    ended: Option<Instant>,
}

impl Gate {
    pub fn new(timing: Timing) -> Self {
        Self {
            timing,
            started: None,
            ended: None,
        }
    }

    /// A load starts. One that starts while the previous skeleton still shows
    /// continues it instead of starting the delay over.
    pub fn begin(&mut self, now: Instant) {
        if self.visible(now) || (self.started.is_some() && self.ended.is_none()) {
            self.ended = None;
        } else {
            self.started = Some(now);
            self.ended = None;
        }
    }

    /// A load starts with nothing to keep on screen meanwhile, so its
    /// skeleton is due at once.
    pub fn begin_immediate(&mut self, now: Instant) {
        self.started = Some(now.checked_sub(self.timing.delay).unwrap_or(now));
        self.ended = None;
    }

    /// The load finished.
    pub fn end(&mut self, now: Instant) {
        if self.started.is_some() && self.ended.is_none() {
            self.ended = Some(now);
        }
    }

    /// Whether a load is running.
    pub fn is_loading(&self) -> bool {
        self.started.is_some() && self.ended.is_none()
    }

    fn due(&self) -> Option<Instant> {
        self.started.map(|started| started + self.timing.delay)
    }

    /// Whether the skeleton is on screen at `now`.
    pub fn visible(&self, now: Instant) -> bool {
        let Some(due) = self.due() else {
            return false;
        };
        if now < due {
            return false;
        }
        match self.ended {
            None => true,
            // Finished before the skeleton was due: it never showed.
            Some(ended) if ended <= due => false,
            Some(ended) => now < ended.max(due + self.timing.min_visible),
        }
    }

    /// How long until the answer of [`visible`](Self::visible) changes by
    /// itself, if it will.
    pub fn next_change(&self, now: Instant) -> Option<Duration> {
        let due = self.due()?;
        let change = match self.ended {
            None if now < due => due,
            Some(ended) if ended > due => ended.max(due + self.timing.min_visible),
            _ => return None,
        };
        change.checked_duration_since(now).filter(|d| !d.is_zero())
    }
}

/// A [`Gate`] that repaints its owner when the skeleton is due or may go.
pub struct Loader {
    gate: Gate,
    wake: Option<Task<()>>,
}

impl Loader {
    pub fn new(loading: &Loading) -> Self {
        Self {
            gate: Gate::new(Timing::from(loading)),
            wake: None,
        }
    }

    pub fn begin<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.gate.begin(Instant::now());
        self.schedule(cx);
    }

    pub fn begin_immediate<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.gate.begin_immediate(Instant::now());
        self.schedule(cx);
    }

    pub fn end<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.gate.end(Instant::now());
        self.schedule(cx);
    }

    /// Whether a load is running.
    pub fn is_loading(&self) -> bool {
        self.gate.is_loading()
    }

    /// Whether the skeleton shows right now.
    pub fn visible(&self) -> bool {
        self.gate.visible(Instant::now())
    }

    pub fn phase(&self) -> Phase {
        if self.visible() {
            Phase::Skeleton
        } else if self.is_loading() {
            Phase::Waiting
        } else {
            Phase::Idle
        }
    }

    /// Repaints the owner at the next moment the skeleton appears or goes.
    fn schedule<T: 'static>(&mut self, cx: &mut Context<T>) {
        self.wake = self.gate.next_change(Instant::now()).map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELAY: Duration = Duration::from_millis(150);
    const MIN: Duration = Duration::from_millis(400);

    fn gate() -> Gate {
        Gate::new(Timing {
            delay: DELAY,
            min_visible: MIN,
        })
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn idle_gate_shows_nothing() {
        let now = Instant::now();
        assert!(!gate().visible(now));
        assert_eq!(gate().next_change(now), None);
    }

    #[test]
    fn skeleton_waits_for_the_delay() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        assert!(!gate.visible(t0 + ms(149)));
        assert!(gate.visible(t0 + ms(150)));
        assert_eq!(gate.next_change(t0 + ms(100)), Some(ms(50)));
    }

    #[test]
    fn a_fast_load_never_shows_a_skeleton() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        gate.end(t0 + ms(80));
        for at in [0, 80, 150, 300, 1000] {
            assert!(!gate.visible(t0 + ms(at)), "visible at {at} ms");
        }
        assert_eq!(gate.next_change(t0 + ms(80)), None);
    }

    #[test]
    fn a_shown_skeleton_stays_for_the_minimum_time() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        // Shown from 150 ms; the load ends at 200 ms.
        gate.end(t0 + ms(200));
        assert!(gate.visible(t0 + ms(200)));
        assert!(gate.visible(t0 + ms(549)));
        assert!(!gate.visible(t0 + ms(550)));
        assert_eq!(gate.next_change(t0 + ms(200)), Some(ms(350)));
    }

    #[test]
    fn a_long_load_leaves_as_soon_as_it_ends() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        gate.end(t0 + ms(2000));
        assert!(gate.visible(t0 + ms(1999)));
        assert!(!gate.visible(t0 + ms(2000)));
    }

    #[test]
    fn while_loading_there_is_nothing_to_wait_for_once_shown() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        assert_eq!(gate.next_change(t0 + ms(500)), None);
        assert!(gate.is_loading());
    }

    #[test]
    fn immediate_begin_shows_at_once_and_still_keeps_the_minimum() {
        let t0 = Instant::now() + Duration::from_secs(10);
        let mut gate = gate();
        gate.begin_immediate(t0);
        assert!(gate.visible(t0));
        gate.end(t0 + ms(20));
        assert!(gate.visible(t0 + ms(20)));
        assert!(gate.visible(t0 + ms(399)));
        assert!(!gate.visible(t0 + ms(400)));
    }

    #[test]
    fn a_load_that_starts_under_a_visible_skeleton_continues_it() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        gate.end(t0 + ms(200));
        // Shown until 550 ms; a new load begins at 300 ms.
        gate.begin(t0 + ms(300));
        assert!(gate.visible(t0 + ms(300)));
        assert!(gate.visible(t0 + ms(5000)));
        gate.end(t0 + ms(5000));
        assert!(!gate.visible(t0 + ms(5000)));
    }

    #[test]
    fn a_load_that_starts_after_the_skeleton_left_waits_again() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        gate.end(t0 + ms(200));
        gate.begin(t0 + ms(1000));
        assert!(!gate.visible(t0 + ms(1100)));
        assert!(gate.visible(t0 + ms(1150)));
    }

    #[test]
    fn beginning_twice_does_not_restart_the_delay() {
        let t0 = Instant::now();
        let mut gate = gate();
        gate.begin(t0);
        gate.begin(t0 + ms(100));
        assert!(gate.visible(t0 + ms(150)));
    }

    #[test]
    fn zero_timings_show_at_once_and_leave_at_once() {
        let t0 = Instant::now();
        let mut gate = Gate::new(Timing {
            delay: Duration::ZERO,
            min_visible: Duration::ZERO,
        });
        gate.begin(t0);
        assert!(gate.visible(t0));
        gate.end(t0 + ms(30));
        assert!(!gate.visible(t0 + ms(30)));
    }
}
