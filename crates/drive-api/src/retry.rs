//! Retry policy: exponential backoff with full jitter.

use std::time::Duration;

use futures::future::BoxFuture;
use nimbo_config::Transfers;
use rand::RngExt;

/// Bounds of the retry loop, normally taken from the user configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total number of attempts, including the first one (at least 1).
    pub max_attempts: u32,
    /// Backoff ceiling before the first retry.
    pub base: Duration,
    /// Upper bound of any backoff ceiling.
    pub max: Duration,
}

impl RetryPolicy {
    /// Builds a policy, clamping `max_attempts` to at least one.
    pub fn new(max_attempts: u32, base: Duration, max: Duration) -> Self {
        Self {
            max_attempts: max_attempts.max(1),
            base,
            max,
        }
    }

    /// Builds the policy from the `transfers.retry_*` settings.
    pub fn from_config(transfers: &Transfers) -> Self {
        Self::new(
            transfers.retry_max_attempts,
            Duration::from_millis(transfers.retry_base_ms),
            Duration::from_millis(transfers.retry_max_ms),
        )
    }

    /// Delay before retrying after the `attempt`-th failure (1-based).
    ///
    /// The ceiling is `min(max, base * 2^(attempt - 1))`; `jitter` in
    /// `[0, 1]` picks a point below it ("full jitter").
    pub fn backoff(&self, attempt: u32, jitter: f64) -> Duration {
        let factor = 2u32.saturating_pow(attempt.saturating_sub(1));
        let ceiling = self.base.saturating_mul(factor).min(self.max);
        ceiling.mul_f64(jitter.clamp(0.0, 1.0))
    }
}

/// Source of the jitter fraction applied to backoff delays.
pub trait Jitter: Send + Sync {
    /// A value in `[0, 1]`.
    fn fraction(&self) -> f64;
}

/// Uniformly random jitter from the thread-local generator.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomJitter;

impl Jitter for RandomJitter {
    fn fraction(&self) -> f64 {
        rand::rng().random::<f64>()
    }
}

/// Waits between retry attempts; replaceable so tests do not sleep.
pub trait Sleeper: Send + Sync {
    /// Completes after `duration` has elapsed.
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

/// Sleeps on the Tokio timer.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioSleeper;

impl Sleeper for TokioSleeper {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> RetryPolicy {
        RetryPolicy::new(5, Duration::from_millis(500), Duration::from_millis(3000))
    }

    #[test]
    fn backoff_doubles_until_the_cap() {
        let delays: Vec<_> = (1..=5).map(|n| policy().backoff(n, 1.0)).collect();
        let millis: Vec<_> = delays.iter().map(Duration::as_millis).collect();
        assert_eq!(millis, [500, 1000, 2000, 3000, 3000]);
    }

    #[test]
    fn jitter_scales_the_ceiling() {
        assert_eq!(policy().backoff(2, 0.5), Duration::from_millis(500));
        assert_eq!(policy().backoff(2, 0.0), Duration::ZERO);
    }

    #[test]
    fn huge_attempt_numbers_do_not_overflow() {
        assert_eq!(policy().backoff(u32::MAX, 1.0), policy().max);
    }

    #[test]
    fn at_least_one_attempt() {
        assert_eq!(
            RetryPolicy::new(0, Duration::ZERO, Duration::ZERO).max_attempts,
            1
        );
    }
}
