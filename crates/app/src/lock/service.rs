//! The seam between the interface and whatever keeps an account's secrets.
//!
//! The UI never touches keys, passwords or the encrypted cache. It sends
//! intents to a [`LockService`] and shows what comes back. The production
//! implementation sits on the key vault; [`FakeLockService`](super::fake)
//! stands in for it in development builds.
//!
//! # Contract
//!
//! * Every method runs on the services runtime and may take as long as a key
//!   derivation does (hundreds of milliseconds). None of them is called on
//!   the UI thread.
//! * The interface closes an account's services (cache, sync, transfers)
//!   before calling [`enable`](LockService::enable),
//!   [`disable`](LockService::disable) or [`reset`](LockService::reset), which
//!   rewrite or delete the cache file, and reopens them afterwards.
//! * "Locked" is a decision the service remembers across restarts, so an
//!   account that was locked when the app closed is locked when it starts.
//!   An app restart is always strict: the key is gone, in every mode.
//! * Passwords are handed over as [`Password`] and never logged. Neither the
//!   service nor the interface may put a password, key or account name in a
//!   log line.

// Until the real backend lands, only the debug fake constructs these values.
#![cfg_attr(not(debug_assertions), allow(dead_code))]

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use nimbo_core::AccountId;

/// A boxed future that borrows the service, as returned by every method.
pub type LockFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Result of a service call.
pub type LockResult<T> = Result<T, LockError>;

/// Receives the progress of a long operation, from any thread.
pub type ProgressSink = Arc<dyn Fn(Progress) + Send + Sync>;

/// A password the user typed. It prints as `<redacted>`.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text, for the service that derives a key from it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Number of characters, which is what the minimum length counts.
    pub fn len(&self) -> usize {
        self.0.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

/// The kind of biometric check the machine offers, which decides the wording
/// of the button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiometricKind {
    WindowsHello,
    TouchId,
    /// Any other sensor, such as a Linux fingerprint reader.
    Other,
}

/// Where an account stands, as the service sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockStatus {
    /// App Lock is off for the account.
    Disabled,
    /// App Lock is on and the account needs the password or a biometric check.
    Locked {
        /// The account has biometrics set up and the machine can use them now.
        biometric_available: bool,
        /// The service is making the user wait before the next password try.
        retry_after: Option<Duration>,
        /// Wrong passwords in a row since the last unlock; survives restarts.
        failed_attempts: u32,
    },
    /// App Lock is on and the account is open.
    Unlocked {
        /// Biometric unlock is set up for the account.
        biometric_enabled: bool,
    },
}

/// How far a long operation has got, in units of the service's choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

impl Progress {
    /// Share done, from 0 to 1; 0 when the total is not known.
    pub fn fraction(self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

/// Why a call did not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// The password did not match.
    #[error("wrong password")]
    WrongPassword {
        /// Wrong passwords in a row, this one included.
        failed_attempts: u32,
        /// How long the service makes the user wait before the next try.
        retry_after: Option<Duration>,
    },
    /// Too many tries; the service refuses to check a password for now.
    #[error("too many attempts, retry in {retry_after:?}")]
    RetryLater { retry_after: Duration },
    /// The user dismissed the system's biometric prompt.
    #[error("the biometric prompt was cancelled")]
    BiometricCancelled,
    /// Biometrics cannot be used now (no sensor, not enrolled, not set up for
    /// the account, the prompt failed).
    #[error("biometrics are not available")]
    BiometricUnavailable,
    /// Anything else. The text is for the log, not for the user. Only the real
    /// backend raises it.
    #[allow(dead_code)]
    #[error("{0}")]
    Other(String),
}

/// Everything the interface asks of the lock backend.
///
/// Methods take the account by reference and return boxed futures so the
/// trait can be used as `Arc<dyn LockService>`.
pub trait LockService: Send + Sync + 'static {
    /// The biometric check this machine offers, or `None`. Fixed for the
    /// life of the process.
    fn biometric_kind(&self) -> Option<BiometricKind>;

    /// Where `account` stands. Called at start-up for every signed-in account.
    fn status(&self, account: &AccountId) -> LockFuture<'_, LockResult<LockStatus>>;

    /// Turns App Lock on: sets the password, encrypts the existing cache
    /// (reporting its progress), and leaves the account unlocked. With
    /// `use_biometric` it also sets up biometric unlock.
    fn enable<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
        use_biometric: bool,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>>;

    /// Opens a locked account with its password. Fails with
    /// [`LockError::WrongPassword`] or [`LockError::RetryLater`], which carry
    /// the delay before the next try.
    fn unlock_with_password<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
    ) -> LockFuture<'a, LockResult<()>>;

    /// Opens a locked account after a biometric check, which the system
    /// prompts for. The call returns when the prompt is over.
    fn unlock_with_biometric<'a>(
        &'a self,
        account: &'a AccountId,
    ) -> LockFuture<'a, LockResult<()>>;

    /// Locks an account. With `strict` the key is dropped from memory, so
    /// nothing can be read or synced until the next unlock. Without it the
    /// key stays, the interface only hides the account, and sync continues.
    /// Locking an account that is already locked is not an error.
    fn lock<'a>(&'a self, account: &'a AccountId, strict: bool) -> LockFuture<'a, LockResult<()>>;

    /// Changes the password of an unlocked account. The cache is not
    /// re-encrypted; only the key wrapping changes.
    fn change_password<'a>(
        &'a self,
        account: &'a AccountId,
        current: &'a Password,
        new: &'a Password,
    ) -> LockFuture<'a, LockResult<()>>;

    /// Turns biometric unlock on or off for an unlocked account.
    fn set_biometric<'a>(
        &'a self,
        account: &'a AccountId,
        enabled: bool,
    ) -> LockFuture<'a, LockResult<()>>;

    /// Turns App Lock off after checking the password: decrypts the cache
    /// (reporting its progress) and forgets the key.
    fn disable<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>>;

    /// The way out of a forgotten password. Wipes everything stored locally
    /// for the account (cache, thumbnails, key, sealed sign-in) and leaves it
    /// as if it had never been used here. Nothing on Drive changes. The
    /// interface then signs the account in again from scratch.
    fn reset<'a>(&'a self, account: &'a AccountId) -> LockFuture<'a, LockResult<()>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_do_not_print() {
        let password = Password::new("hunter2-hunter2");
        assert_eq!(format!("{password:?}"), "Password(<redacted>)");
        assert_eq!(password.len(), 15);
        assert!(!password.is_empty());
    }

    #[test]
    fn password_length_counts_characters_not_bytes() {
        assert_eq!(Password::new("contraseña").len(), 10);
    }

    #[test]
    fn progress_is_a_clamped_fraction() {
        assert_eq!(Progress { done: 1, total: 4 }.fraction(), 0.25);
        assert_eq!(Progress { done: 9, total: 4 }.fraction(), 1.0);
        assert_eq!(Progress { done: 3, total: 0 }.fraction(), 0.0);
    }
}
