//! Progressive waiting period after wrong passwords.
//!
//! The throttle slows down someone typing guesses into the application. It is
//! not a defence against an attacker who copies the vault file and runs the
//! derivation offline: that is limited only by the Argon2id cost.

use std::time::Duration;

/// Consecutive wrong passwords allowed without any waiting.
pub const FREE_ATTEMPTS: u32 = 3;

/// Waiting period after the 4th, 5th and 6th consecutive failure.
const STEPS: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
];

/// Waiting period from the 7th consecutive failure on.
pub(crate) const MAX_DELAY: Duration = Duration::from_secs(15 * 60);

/// How long unlocking is refused after `failed` consecutive wrong passwords.
pub(crate) fn delay_after(failed: u32) -> Option<Duration> {
    let beyond = failed.checked_sub(FREE_ATTEMPTS + 1)?;
    Some(
        STEPS
            .get(usize::try_from(beyond).unwrap_or(usize::MAX))
            .copied()
            .unwrap_or(MAX_DELAY),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_is_free_then_progressive_then_capped() {
        assert!((0..=FREE_ATTEMPTS).all(|failed| delay_after(failed).is_none()));
        assert_eq!(delay_after(4), Some(STEPS[0]));
        assert_eq!(delay_after(5), Some(STEPS[1]));
        assert_eq!(delay_after(6), Some(STEPS[2]));
        assert_eq!(delay_after(7), Some(MAX_DELAY));
        assert_eq!(delay_after(8), Some(MAX_DELAY));
        assert_eq!(delay_after(u32::MAX), Some(MAX_DELAY));
    }
}
