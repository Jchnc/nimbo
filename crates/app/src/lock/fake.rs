//! An in-memory [`LockService`] for development builds. It keeps nothing on
//! disk and protects nothing; it exists so the whole interface can be run and
//! tested before the real key vault is connected.
//!
//! It is only ever created for fixture runs (see
//! [`crate::dev_fixture`]), never for real accounts.
//!
//! * Every account's password is [`PASSWORD`].
//! * Checking a password takes [`Delays::verify`], like a key derivation.
//! * After [`FREE_ATTEMPTS`] wrong passwords in a row the service makes the
//!   user wait, doubling from [`BACKOFF_BASE`] up to [`BACKOFF_MAX`].
//! * Turning the lock on or off walks a progress bar for a few seconds.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nimbo_core::AccountId;

use super::service::{
    BiometricKind, LockError, LockFuture, LockResult, LockService, LockStatus, Password, Progress,
    ProgressSink,
};

/// The password every fake account accepts.
pub const PASSWORD: &str = "nimbo-demo";

/// Wrong passwords in a row that carry no waiting time.
const FREE_ATTEMPTS: u32 = 3;
/// The first wait; each further wrong password doubles it.
const BACKOFF_BASE: Duration = Duration::from_secs(5);
const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// How the pretend biometric sensor behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BiometricMode {
    /// The check succeeds.
    #[default]
    Works,
    /// The user dismisses the prompt.
    Cancels,
    /// The machine has no sensor.
    Missing,
}

/// How long the pretend work takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delays {
    /// Checking a password, which the real thing spends deriving a key.
    pub verify: Duration,
    /// The biometric prompt.
    pub biometric: Duration,
    /// One step of the encrypt or decrypt progress, and how many there are.
    pub step: Duration,
    pub steps: u64,
}

impl Delays {
    /// Slow enough to see the busy states.
    pub const DEMO: Self = Self {
        verify: Duration::from_millis(450),
        biometric: Duration::from_millis(900),
        step: Duration::from_millis(45),
        steps: 80,
    };

    /// No waiting, for tests.
    pub const NONE: Self = Self {
        verify: Duration::ZERO,
        biometric: Duration::ZERO,
        step: Duration::ZERO,
        steps: 4,
    };
}

#[derive(Debug, Clone, Default)]
struct Account {
    enabled: bool,
    locked: bool,
    biometric: bool,
    failed: u32,
    blocked_until: Option<Instant>,
}

impl Account {
    fn remaining_wait(&self, now: Instant) -> Option<Duration> {
        self.blocked_until
            .and_then(|until| until.checked_duration_since(now))
            .filter(|wait| !wait.is_zero())
    }

    fn open(&mut self) {
        self.locked = false;
        self.failed = 0;
        self.blocked_until = None;
    }
}

/// The in-memory service. See the module documentation.
#[derive(Debug)]
pub struct FakeLockService {
    accounts: Mutex<HashMap<AccountId, Account>>,
    biometric: BiometricMode,
    delays: Delays,
}

impl FakeLockService {
    pub fn new(biometric: BiometricMode, delays: Delays) -> Self {
        Self {
            accounts: Mutex::new(HashMap::new()),
            biometric,
            delays,
        }
    }

    /// Starts `account` with App Lock already on, locked or not.
    pub fn with_enabled(self, account: AccountId, locked: bool) -> Self {
        let biometric = self.biometric != BiometricMode::Missing;
        self.state().insert(
            account,
            Account {
                enabled: true,
                locked,
                biometric,
                ..Account::default()
            },
        );
        self
    }

    fn state(&self) -> MutexGuard<'_, HashMap<AccountId, Account>> {
        self.accounts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn pause(duration: Duration) {
        if !duration.is_zero() {
            tokio::time::sleep(duration).await;
        }
    }

    /// Counts a wrong password and says what the user is told.
    fn wrong_password(&self, account: &AccountId) -> LockError {
        let mut state = self.state();
        let entry = state.entry(account.clone()).or_default();
        entry.failed += 1;
        let retry_after = backoff(entry.failed);
        entry.blocked_until = retry_after.map(|wait| Instant::now() + wait);
        LockError::WrongPassword {
            failed_attempts: entry.failed,
            retry_after,
        }
    }

    /// Checks `password` for an enabled account, enforcing the waiting time.
    async fn check(&self, account: &AccountId, password: &Password) -> LockResult<()> {
        let wait = self
            .state()
            .get(account)
            .and_then(|entry| entry.remaining_wait(Instant::now()));
        if let Some(retry_after) = wait {
            return Err(LockError::RetryLater { retry_after });
        }
        Self::pause(self.delays.verify).await;
        if password.expose() == PASSWORD {
            Ok(())
        } else {
            Err(self.wrong_password(account))
        }
    }

    async fn walk(&self, progress: &ProgressSink) {
        for done in 0..=self.delays.steps {
            progress(Progress {
                done,
                total: self.delays.steps,
            });
            Self::pause(self.delays.step).await;
        }
    }
}

/// The wait after `failed` wrong passwords in a row.
fn backoff(failed: u32) -> Option<Duration> {
    let doublings = failed.checked_sub(FREE_ATTEMPTS + 1)?;
    let factor = 2u32.checked_pow(doublings).unwrap_or(u32::MAX);
    Some(BACKOFF_BASE.saturating_mul(factor).min(BACKOFF_MAX))
}

impl LockService for FakeLockService {
    fn biometric_kind(&self) -> Option<BiometricKind> {
        if self.biometric == BiometricMode::Missing {
            return None;
        }
        Some(if cfg!(target_os = "macos") {
            BiometricKind::TouchId
        } else if cfg!(windows) {
            BiometricKind::WindowsHello
        } else {
            BiometricKind::Other
        })
    }

    fn status(&self, account: &AccountId) -> LockFuture<'_, LockResult<LockStatus>> {
        let account = account.clone();
        Box::pin(async move {
            let state = self.state();
            let Some(entry) = state.get(&account).filter(|entry| entry.enabled) else {
                return Ok(LockStatus::Disabled);
            };
            Ok(if entry.locked {
                LockStatus::Locked {
                    biometric_available: entry.biometric
                        && self.biometric != BiometricMode::Missing,
                    retry_after: entry.remaining_wait(Instant::now()),
                    failed_attempts: entry.failed,
                }
            } else {
                LockStatus::Unlocked {
                    biometric_enabled: entry.biometric,
                }
            })
        })
    }

    fn enable<'a>(
        &'a self,
        account: &'a AccountId,
        _password: &'a Password,
        use_biometric: bool,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            self.walk(&progress).await;
            let biometric = use_biometric && self.biometric != BiometricMode::Missing;
            self.state().insert(
                account.clone(),
                Account {
                    enabled: true,
                    biometric,
                    ..Account::default()
                },
            );
            Ok(())
        })
    }

    fn unlock_with_password<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            self.check(account, password).await?;
            if let Some(entry) = self.state().get_mut(account) {
                entry.open();
            }
            Ok(())
        })
    }

    fn unlock_with_biometric<'a>(
        &'a self,
        account: &'a AccountId,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let usable = self
                .state()
                .get(account)
                .is_some_and(|entry| entry.enabled && entry.biometric);
            if !usable || self.biometric == BiometricMode::Missing {
                return Err(LockError::BiometricUnavailable);
            }
            Self::pause(self.delays.biometric).await;
            if self.biometric == BiometricMode::Cancels {
                return Err(LockError::BiometricCancelled);
            }
            if let Some(entry) = self.state().get_mut(account) {
                entry.open();
            }
            Ok(())
        })
    }

    fn lock<'a>(&'a self, account: &'a AccountId, _strict: bool) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            if let Some(entry) = self.state().get_mut(account).filter(|entry| entry.enabled) {
                entry.locked = true;
            }
            Ok(())
        })
    }

    fn change_password<'a>(
        &'a self,
        account: &'a AccountId,
        current: &'a Password,
        _new: &'a Password,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move { self.check(account, current).await })
    }

    fn set_biometric<'a>(
        &'a self,
        account: &'a AccountId,
        enabled: bool,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            if enabled && self.biometric == BiometricMode::Missing {
                return Err(LockError::BiometricUnavailable);
            }
            if let Some(entry) = self.state().get_mut(account) {
                entry.biometric = enabled;
            }
            Ok(())
        })
    }

    fn disable<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            self.check(account, password).await?;
            self.walk(&progress).await;
            self.state().remove(account);
            Ok(())
        })
    }

    fn reset<'a>(&'a self, account: &'a AccountId) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            Self::pause(self.delays.verify).await;
            self.state().remove(account);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use futures::executor::block_on;

    use super::*;

    fn account() -> AccountId {
        AccountId::new("a")
    }

    fn service() -> FakeLockService {
        FakeLockService::new(BiometricMode::Works, Delays::NONE)
    }

    fn sink() -> (ProgressSink, Arc<AtomicU64>) {
        let last = Arc::new(AtomicU64::new(0));
        let seen = last.clone();
        let sink: ProgressSink =
            Arc::new(move |progress| seen.store(progress.done, Ordering::SeqCst));
        (sink, last)
    }

    fn wrong() -> Password {
        Password::new("not the password")
    }

    fn right() -> Password {
        Password::new(PASSWORD)
    }

    #[test]
    fn an_unknown_account_is_disabled() {
        assert!(matches!(
            block_on(service().status(&account())),
            Ok(LockStatus::Disabled)
        ));
    }

    #[test]
    fn enabling_encrypts_with_progress_and_leaves_the_account_open() {
        let service = service();
        let (sink, last) = sink();
        block_on(service.enable(&account(), &right(), true, sink)).unwrap();
        assert_eq!(last.load(Ordering::SeqCst), Delays::NONE.steps);
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Unlocked {
                biometric_enabled: true
            })
        ));
    }

    #[test]
    fn locking_then_unlocking_with_the_password() {
        let service = service().with_enabled(account(), false);
        block_on(service.lock(&account(), true)).unwrap();
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Locked { .. })
        ));
        block_on(service.unlock_with_password(&account(), &right())).unwrap();
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Unlocked { .. })
        ));
    }

    #[test]
    fn wrong_passwords_count_up_and_start_waiting_after_three() {
        let service = service().with_enabled(account(), true);
        for expected in 1..=FREE_ATTEMPTS {
            let error = block_on(service.unlock_with_password(&account(), &wrong())).unwrap_err();
            assert!(matches!(
                error,
                LockError::WrongPassword {
                    failed_attempts,
                    retry_after: None
                } if failed_attempts == expected
            ));
        }
        let error = block_on(service.unlock_with_password(&account(), &wrong())).unwrap_err();
        assert!(matches!(
            error,
            LockError::WrongPassword {
                failed_attempts: 4,
                retry_after: Some(_)
            }
        ));
        // Even the right password is refused while the wait lasts.
        let error = block_on(service.unlock_with_password(&account(), &right())).unwrap_err();
        assert!(matches!(error, LockError::RetryLater { .. }));
    }

    #[test]
    fn the_wait_doubles_and_stops_at_the_cap() {
        assert_eq!(backoff(3), None);
        assert_eq!(backoff(4), Some(BACKOFF_BASE));
        assert_eq!(backoff(5), Some(BACKOFF_BASE * 2));
        assert_eq!(backoff(40), Some(BACKOFF_MAX));
    }

    #[test]
    fn a_right_password_clears_the_failures() {
        let service = service().with_enabled(account(), true);
        block_on(service.unlock_with_password(&account(), &wrong())).unwrap_err();
        block_on(service.unlock_with_password(&account(), &right())).unwrap();
        block_on(service.lock(&account(), false)).unwrap();
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Locked {
                failed_attempts: 0,
                ..
            })
        ));
    }

    #[test]
    fn biometric_outcomes_follow_the_mode() {
        let works = service().with_enabled(account(), true);
        block_on(works.unlock_with_biometric(&account())).unwrap();

        let cancels = FakeLockService::new(BiometricMode::Cancels, Delays::NONE)
            .with_enabled(account(), true);
        assert!(matches!(
            block_on(cancels.unlock_with_biometric(&account())),
            Err(LockError::BiometricCancelled)
        ));

        let missing = FakeLockService::new(BiometricMode::Missing, Delays::NONE)
            .with_enabled(account(), true);
        assert!(missing.biometric_kind().is_none());
        assert!(matches!(
            block_on(missing.unlock_with_biometric(&account())),
            Err(LockError::BiometricUnavailable)
        ));
    }

    #[test]
    fn disabling_needs_the_password_and_resetting_does_not() {
        let service = service().with_enabled(account(), false);
        let (sink, _) = sink();
        assert!(matches!(
            block_on(service.disable(&account(), &wrong(), sink.clone())),
            Err(LockError::WrongPassword { .. })
        ));
        block_on(service.disable(&account(), &right(), sink)).unwrap();
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Disabled)
        ));

        let service = self::service().with_enabled(account(), true);
        block_on(service.reset(&account())).unwrap();
        assert!(matches!(
            block_on(service.status(&account())),
            Ok(LockStatus::Disabled)
        ));
    }
}
