//! The rules of App Lock that need no window: what makes a password
//! acceptable and how strong it looks, how long an account may sit idle, when
//! repeated failures wipe the cache, how a wait is written, and the shape of
//! the wrong-password shake.

use std::time::Duration;

use super::service::Password;

const SECONDS_PER_MINUTE: u64 = 60;

/// A password that must not be called strong however long it is.
const COMMON_FRAGMENTS: [&str; 9] = [
    "password",
    "contrasena",
    "contraseña",
    "123456",
    "qwerty",
    "abcdef",
    "letmein",
    "admin",
    "nimbo",
];
/// Passwords with this few distinct characters ("aaaaaaaa") are always weak.
const MIN_DISTINCT_CHARACTERS: usize = 4;
/// Lengths that each earn the password a point of strength.
const LENGTH_STEPS: [usize; 3] = [8, 12, 16];
/// Points at which the meter reads Fair, Good and Strong.
const FAIR_POINTS: usize = 2;
const GOOD_POINTS: usize = 3;
const STRONG_POINTS: usize = 4;
/// Most points the mix of character kinds can add.
const MAX_CLASS_POINTS: usize = 2;

/// How hard a new password looks to guess, as the meter shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Weak,
    Fair,
    Good,
    Strong,
}

impl Strength {
    /// Filled segments of the meter, 1 to [`Strength::LEVELS`].
    pub fn level(self) -> usize {
        match self {
            Self::Weak => 1,
            Self::Fair => 2,
            Self::Good => 3,
            Self::Strong => 4,
        }
    }

    /// Segments of the meter.
    pub const LEVELS: usize = 4;

    /// i18n key of the word shown beside the meter.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Weak => "lock.strength.weak",
            Self::Fair => "lock.strength.fair",
            Self::Good => "lock.strength.good",
            Self::Strong => "lock.strength.strong",
        }
    }
}

/// A rough guess at the strength of `password`: its length and the mix of
/// lowercase, uppercase, digits and symbols, with the well-known weak choices
/// held back. It guides the user; it does not decide what is accepted.
pub fn strength(password: &str) -> Strength {
    let length = password.chars().count();
    let folded = password.to_lowercase();
    let distinct = {
        let mut seen: Vec<char> = password.chars().collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    };
    if length == 0
        || distinct < MIN_DISTINCT_CHARACTERS
        || COMMON_FRAGMENTS
            .iter()
            .any(|fragment| folded.contains(fragment))
    {
        return Strength::Weak;
    }
    let length_points = LENGTH_STEPS.iter().filter(|step| length >= **step).count();
    let classes = [
        password.chars().any(char::is_lowercase),
        password.chars().any(char::is_uppercase),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|present| **present)
    .count();
    let class_points = classes.saturating_sub(1).min(MAX_CLASS_POINTS);
    match length_points + class_points {
        points if points >= STRONG_POINTS => Strength::Strong,
        points if points >= GOOD_POINTS => Strength::Good,
        points if points >= FAIR_POINTS => Strength::Fair,
        _ => Strength::Weak,
    }
}

/// What is wrong with a new password and its confirmation, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewPasswordIssue {
    /// Shorter than the configured minimum.
    TooShort { minimum: u32 },
    /// The confirmation differs.
    Mismatch,
}

/// Checks a new password against the minimum length and its confirmation.
/// Length is checked first; an empty confirmation is not reported until the
/// password itself is long enough.
pub fn check_new_password(
    password: &Password,
    confirmation: &Password,
    minimum: u32,
) -> Result<(), NewPasswordIssue> {
    if password.len() < minimum as usize {
        return Err(NewPasswordIssue::TooShort { minimum });
    }
    if password != confirmation {
        return Err(NewPasswordIssue::Mismatch);
    }
    Ok(())
}

/// `base` with `current` added in its place when it is not one of them, so a
/// value chosen elsewhere (the config file) still shows as selected.
pub fn choices_with(current: u32, base: &[u32]) -> Vec<u32> {
    let mut choices = base.to_vec();
    if !choices.contains(&current) {
        choices.push(current);
        choices.sort_unstable();
    }
    choices
}

/// How long an account may sit without input before it locks.
pub fn idle_limit(minutes: u32) -> Duration {
    Duration::from_secs(u64::from(minutes) * SECONDS_PER_MINUTE)
}

/// Wrong passwords left before the cache is wiped, once there are failures
/// and a limit. `None` when wiping is off or nothing has failed yet.
pub fn attempts_before_wipe(failed: u32, wipe_after: u32) -> Option<u32> {
    (wipe_after > 0 && failed > 0).then(|| wipe_after.saturating_sub(failed))
}

/// Whether `failed` wrong passwords in a row reach the wipe limit.
pub fn reaches_wipe_limit(failed: u32, wipe_after: u32) -> bool {
    wipe_after > 0 && failed >= wipe_after
}

/// A wait as `m:ss`, or `h:mm:ss` from an hour on. Partial seconds round up,
/// so the clock never shows zero while there is still time to wait.
pub fn format_wait(wait: Duration) -> String {
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Horizontal offset of the wrong-password shake at `progress` (0 to 1): a
/// sine that fades out, in the unit of `amplitude`.
pub fn shake_offset(progress: f32, amplitude: f32, swings: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    amplitude * (1.0 - progress) * (progress * swings * std::f32::consts::TAU).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_repetitive_and_common_passwords_are_weak() {
        for password in [
            "",
            "aaaaaaaaaaaaaaaa",
            "Password1234!",
            "mi-NIMBO-secreto-2026",
        ] {
            assert_eq!(strength(password), Strength::Weak, "{password}");
        }
    }

    #[test]
    fn strength_grows_with_length_and_variety() {
        assert_eq!(strength("abcdwxyz"), Strength::Weak);
        assert_eq!(strength("tulipanes9"), Strength::Fair);
        assert_eq!(strength("Tulipanes9rojos"), Strength::Strong);
        assert!(strength("correct horse battery staple") >= Strength::Strong);
    }

    #[test]
    fn meter_levels_cover_the_segments() {
        assert_eq!(Strength::Weak.level(), 1);
        assert_eq!(Strength::Strong.level(), Strength::LEVELS);
    }

    #[test]
    fn a_new_password_needs_the_length_and_a_matching_confirmation() {
        let long = Password::new("a long enough one");
        assert_eq!(check_new_password(&long, &long, 8), Ok(()));
        assert_eq!(
            check_new_password(&Password::new("short"), &Password::new("short"), 8),
            Err(NewPasswordIssue::TooShort { minimum: 8 })
        );
        assert_eq!(
            check_new_password(&long, &Password::new("another long one"), 8),
            Err(NewPasswordIssue::Mismatch)
        );
    }

    #[test]
    fn length_is_counted_in_characters() {
        let accents = Password::new("ñññññññ");
        assert_eq!(
            check_new_password(&accents, &accents, 8),
            Err(NewPasswordIssue::TooShort { minimum: 8 })
        );
    }

    #[test]
    fn wiping_counts_down_only_when_enabled() {
        assert_eq!(attempts_before_wipe(0, 10), None);
        assert_eq!(attempts_before_wipe(4, 0), None);
        assert_eq!(attempts_before_wipe(4, 10), Some(6));
        assert_eq!(attempts_before_wipe(12, 10), Some(0));
        assert!(!reaches_wipe_limit(9, 10));
        assert!(reaches_wipe_limit(10, 10));
        assert!(!reaches_wipe_limit(50, 0));
    }

    #[test]
    fn waits_are_written_as_a_clock_and_round_up() {
        assert_eq!(format_wait(Duration::from_secs(23)), "0:23");
        assert_eq!(format_wait(Duration::from_millis(22_200)), "0:23");
        assert_eq!(format_wait(Duration::from_secs(60)), "1:00");
        assert_eq!(format_wait(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(format_wait(Duration::ZERO), "0:00");
    }

    #[test]
    fn a_value_from_outside_the_list_joins_it_in_order() {
        assert_eq!(choices_with(15, &[1, 5, 15]), [1, 5, 15]);
        assert_eq!(choices_with(7, &[1, 5, 15]), [1, 5, 7, 15]);
    }

    #[test]
    fn idle_limits_are_in_minutes() {
        assert_eq!(idle_limit(5), Duration::from_secs(300));
    }

    #[test]
    fn the_shake_starts_and_ends_at_rest_and_fades() {
        assert_eq!(shake_offset(0.0, 8.0, 3.0), 0.0);
        assert!(shake_offset(1.0, 8.0, 3.0).abs() < 1e-4);
        let early = (0..50)
            .map(|step| shake_offset(step as f32 / 100.0, 8.0, 3.0).abs())
            .fold(0.0, f32::max);
        let late = (50..100)
            .map(|step| shake_offset(step as f32 / 100.0, 8.0, 3.0).abs())
            .fold(0.0, f32::max);
        assert!(early > late);
    }
}
