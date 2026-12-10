//! The vault operations.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nimbo_core::AccountId;
use zeroize::Zeroizing;

use crate::backoff::{MAX_DELAY, delay_after};
use crate::error::{BiometricError, Result, VaultError};
use crate::file::{
    Attempts, BiometricSlot, CIPHER, FORMAT_VERSION, KDF_ALGORITHM, KdfSection, KeyCheck,
    PasswordSlot, VaultFile,
};
use crate::kdf::{self, KdfParams};
use crate::key::{AccountKey, open_with, seal_with};

/// Label of the subkey that seals the key-check value.
const CHECK_LABEL: &str = "vault-check";
/// Plaintext of the key-check value. Public on purpose: the check proves key
/// possession through the AEAD tag, not through secrecy of this text.
const CHECK_PLAINTEXT: &[u8] = b"nimbo-vault key check";

/// Whether an account has the App Lock and which unlock methods it offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultStatus {
    /// No vault file: the account's data is stored unencrypted.
    Disabled,
    /// The account is protected.
    Enabled {
        /// A biometric slot is configured.
        biometric: bool,
    },
}

/// Entry points of the per-account vault.
///
/// `dir` is the account directory (`<data_dir>/accounts/<id>`); the vault lives
/// in `vault.toml` inside it. The type holds no state: every call reads and
/// writes the file, so the on-disk throttling survives restarts.
///
/// # Blocking
///
/// Every function touches the disk and the ones that take a password run
/// Argon2id (hundreds of milliseconds, tens of MiB). Call them from a worker
/// thread (for example `tokio::task::spawn_blocking`), never from an async
/// executor thread or the UI thread.
///
/// # Concurrency
///
/// Operations on one vault are not coordinated across processes. Nimbo runs a
/// single instance, so two writers are not expected.
#[derive(Debug, Clone, Copy)]
pub struct Vault;

impl Vault {
    /// Reports whether the account in `dir` has a vault.
    pub fn status(dir: &Path) -> Result<VaultStatus> {
        Ok(match VaultFile::load(dir)? {
            None => VaultStatus::Disabled,
            Some(file) => VaultStatus::Enabled {
                biometric: file.biometric.is_some(),
            },
        })
    }

    /// Creates the vault with the default key derivation cost and returns the new account key.
    ///
    /// The caller then encrypts the account's data with the key. Nothing is
    /// protected until it does.
    ///
    /// # Errors
    /// [`VaultError::EmptyPassword`] and [`VaultError::AlreadyEnabled`] among others.
    pub fn enable(dir: &Path, account_id: &AccountId, password: &str) -> Result<AccountKey> {
        Self::enable_with(dir, account_id, password, &KdfParams::DEFAULT)
    }

    /// Like [`Vault::enable`] with explicit key derivation parameters.
    pub fn enable_with(
        dir: &Path,
        account_id: &AccountId,
        password: &str,
        params: &KdfParams,
    ) -> Result<AccountKey> {
        require_password(password)?;
        if VaultFile::load(dir)?.is_some() {
            return Err(VaultError::AlreadyEnabled);
        }
        let key = AccountKey::generate()?;
        let (kdf, password_slot) = wrap(account_id, &key, password, params)?;
        let file = VaultFile {
            version: FORMAT_VERSION,
            kdf,
            password_slot,
            key_check: make_check(account_id, &key)?,
            biometric: None,
            attempts: Attempts::default(),
        };
        file.save(dir)?;
        Ok(key)
    }

    /// Unlocks with the password and returns the account key.
    ///
    /// Every try is counted on disk before the password is checked, so killing
    /// the process mid-derivation does not earn a free guess. After
    /// [`FREE_ATTEMPTS`](crate::FREE_ATTEMPTS) consecutive failures unlocking
    /// is refused for a growing period.
    ///
    /// # Errors
    /// [`VaultError::WrongPassword`], [`VaultError::RetryLater`] and
    /// [`VaultError::NotEnabled`] among others.
    pub fn unlock_with_password(
        dir: &Path,
        account_id: &AccountId,
        password: &str,
    ) -> Result<AccountKey> {
        unlock_password_at(dir, account_id, password, SystemTime::now())
    }

    /// Unlocks with the platform's biometric facility and returns the account key.
    ///
    /// `release` receives the stored opaque blob and returns the raw account
    /// key bytes (the platform verifies the user before doing so). The result
    /// is checked against the vault, so a stale blob yields
    /// [`VaultError::KeyMismatch`] instead of a key that decrypts nothing.
    /// The password throttle does not apply: the platform rate-limits biometrics.
    pub fn unlock_with_biometric<E>(
        dir: &Path,
        account_id: &AccountId,
        release: impl FnOnce(&[u8]) -> Result<Zeroizing<Vec<u8>>, E>,
    ) -> Result<AccountKey, BiometricError<E>> {
        let mut file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        let slot = file.biometric.as_ref().ok_or(VaultError::NoBiometric)?;
        let released = release(&slot.blob).map_err(BiometricError::Release)?;
        let key = AccountKey::from_bytes(&released)?;
        verify_key(account_id, &key, &file)?;
        if file.attempts.failed != 0 || file.attempts.locked_until != 0 {
            file.attempts = Attempts::default();
            file.save(dir)?;
        }
        Ok(key)
    }

    /// How long password unlocking is still refused, if at all.
    pub fn retry_after(dir: &Path) -> Result<Option<Duration>> {
        let file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        Ok(remaining_lock(
            &file.attempts,
            unix_seconds(SystemTime::now()),
        ))
    }

    /// Wrong passwords in a row since the last successful unlock.
    pub fn failed_attempts(dir: &Path) -> Result<u32> {
        let file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        Ok(file.attempts.failed)
    }

    /// Stores the opaque blob the platform produced from `key` for biometric unlock.
    ///
    /// # Errors
    /// [`VaultError::KeyMismatch`] when `key` is not this account's key.
    pub fn set_biometric(
        dir: &Path,
        account_id: &AccountId,
        key: &AccountKey,
        blob: &[u8],
    ) -> Result<()> {
        let mut file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        verify_key(account_id, key, &file)?;
        file.biometric = Some(BiometricSlot {
            blob: blob.to_vec(),
        });
        file.save(dir)
    }

    /// Removes the biometric slot. A no-op when none is set.
    pub fn clear_biometric(dir: &Path) -> Result<()> {
        let mut file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        if file.biometric.take().is_some() {
            file.save(dir)?;
        }
        Ok(())
    }

    /// Re-wraps the account key under a new password. The data stays encrypted
    /// with the same key, so nothing else has to be rewritten.
    ///
    /// Proving possession of `key` (the account is unlocked) stands in for
    /// asking for the old password. Resets the failure counter.
    pub fn change_password(
        dir: &Path,
        account_id: &AccountId,
        key: &AccountKey,
        new_password: &str,
    ) -> Result<()> {
        require_password(new_password)?;
        let mut file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        verify_key(account_id, key, &file)?;
        let (kdf, password_slot) = wrap(account_id, key, new_password, &file.kdf.params)?;
        file.kdf = kdf;
        file.password_slot = password_slot;
        file.attempts = Attempts::default();
        file.save(dir)
    }

    /// Removes the vault of an unlocked account.
    ///
    /// Call it only after the account's data was decrypted (the key is required
    /// to make the order hard to get wrong). Afterwards the data is plain again.
    pub fn disable(dir: &Path, account_id: &AccountId, key: &AccountKey) -> Result<()> {
        let file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
        verify_key(account_id, key, &file)?;
        VaultFile::remove(dir)
    }

    /// Deletes the vault file unconditionally, for the "forgot password" wipe.
    /// Missing files are fine.
    pub fn remove(dir: &Path) -> Result<()> {
        VaultFile::remove(dir)
    }
}

fn unlock_password_at(
    dir: &Path,
    account_id: &AccountId,
    password: &str,
    now: SystemTime,
) -> Result<AccountKey> {
    require_password(password)?;
    let mut file = VaultFile::load(dir)?.ok_or(VaultError::NotEnabled)?;
    let now_secs = unix_seconds(now);
    if let Some(wait) = remaining_lock(&file.attempts, now_secs) {
        return Err(VaultError::RetryLater(wait));
    }

    // Count the try first so that interrupting the derivation does not earn a guess.
    let before = file.attempts;
    file.attempts.failed = before.failed.saturating_add(1);
    file.save(dir)?;

    match unwrap_with_password(account_id, password, &file) {
        Ok(key) => {
            file.attempts = Attempts::default();
            file.save(dir)?;
            Ok(key)
        }
        Err(VaultError::Decrypt) => {
            let failed = file.attempts.failed;
            let retry_after = delay_after(failed);
            if let Some(delay) = retry_after {
                file.attempts.locked_until = now_secs.saturating_add(delay.as_secs());
            }
            file.save(dir)?;
            Err(VaultError::WrongPassword {
                attempts: failed,
                retry_after,
            })
        }
        Err(other) => {
            // Not the user's fault (for example the derivation could not allocate): refund.
            file.attempts = before;
            let _ = file.save(dir);
            Err(other)
        }
    }
}

fn require_password(password: &str) -> Result<()> {
    if password.is_empty() {
        Err(VaultError::EmptyPassword)
    } else {
        Ok(())
    }
}

/// Derives the password key, then wraps `key` with it under a fresh salt.
fn wrap(
    account_id: &AccountId,
    key: &AccountKey,
    password: &str,
    params: &KdfParams,
) -> Result<(KdfSection, PasswordSlot)> {
    params.validate()?;
    let salt = kdf::random_salt()?;
    let password_key = kdf::derive(params, &salt, password)?;
    let wrapped_key = seal_with(&password_key, &aad(account_id, "password"), key.as_bytes())?;
    Ok((
        KdfSection {
            algorithm: KDF_ALGORITHM.into(),
            params: *params,
            salt: salt.to_vec(),
        },
        PasswordSlot {
            cipher: CIPHER.into(),
            wrapped_key,
        },
    ))
}

/// Derives the password key and opens the wrapped account key.
fn unwrap_with_password(
    account_id: &AccountId,
    password: &str,
    file: &VaultFile,
) -> Result<AccountKey> {
    let password_key = kdf::derive(&file.kdf.params, &file.kdf.salt, password)?;
    let bytes = open_with(
        &password_key,
        &aad(account_id, "password"),
        &file.password_slot.wrapped_key,
    )?;
    AccountKey::from_bytes(&bytes)
}

fn make_check(account_id: &AccountId, key: &AccountKey) -> Result<KeyCheck> {
    let check_key = key.derive_labeled(CHECK_LABEL)?;
    Ok(KeyCheck {
        sealed: seal_with(&check_key, &aad(account_id, "check"), CHECK_PLAINTEXT)?,
    })
}

/// Confirms `key` is the account key of this vault.
fn verify_key(account_id: &AccountId, key: &AccountKey, file: &VaultFile) -> Result<()> {
    let check_key = key.derive_labeled(CHECK_LABEL)?;
    match open_with(
        &check_key,
        &aad(account_id, "check"),
        &file.key_check.sealed,
    ) {
        Ok(text) if text.as_slice() == CHECK_PLAINTEXT => Ok(()),
        _ => Err(VaultError::KeyMismatch),
    }
}

/// Associated data binding a slot to the format version, the slot and the account.
fn aad(account_id: &AccountId, slot: &str) -> Vec<u8> {
    format!("nimbo-vault/v{FORMAT_VERSION}/{slot}/{account_id}").into_bytes()
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Time left of the waiting period. A system clock moved backwards cannot
/// stretch it beyond the longest delay the schedule ever sets.
fn remaining_lock(attempts: &Attempts, now_secs: u64) -> Option<Duration> {
    let remaining = attempts.locked_until.checked_sub(now_secs)?;
    (remaining > 0).then(|| Duration::from_secs(remaining).min(MAX_DELAY))
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use crate::backoff::FREE_ATTEMPTS;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    /// Cheapest valid cost so the tests stay fast.
    fn fast() -> KdfParams {
        KdfParams::new(64, 1, 1).unwrap()
    }

    fn account() -> AccountId {
        AccountId::new("1001")
    }

    fn enabled(password: &str) -> (tempfile::TempDir, AccountKey) {
        let dir = tempfile::tempdir().unwrap();
        let key = Vault::enable_with(dir.path(), &account(), password, &fast()).unwrap();
        (dir, key)
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn wrong(dir: &Path, password: &str, now: SystemTime) -> VaultError {
        unlock_password_at(dir, &account(), password, now).unwrap_err()
    }

    #[test]
    fn enable_then_unlock_returns_the_same_key() {
        let (dir, key) = enabled("correct horse");
        assert_eq!(
            Vault::status(dir.path()).unwrap(),
            VaultStatus::Enabled { biometric: false }
        );
        let unlocked =
            Vault::unlock_with_password(dir.path(), &account(), "correct horse").unwrap();
        assert_eq!(unlocked.as_bytes(), key.as_bytes());
    }

    #[test]
    fn status_is_disabled_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Vault::status(dir.path()).unwrap(), VaultStatus::Disabled);
        assert!(matches!(
            Vault::unlock_with_password(dir.path(), &account(), "pw"),
            Err(VaultError::NotEnabled)
        ));
    }

    #[test]
    fn enabling_validates_input_and_refuses_to_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            Vault::enable_with(dir.path(), &account(), "", &fast()),
            Err(VaultError::EmptyPassword)
        ));
        Vault::enable_with(dir.path(), &account(), "pw", &fast()).unwrap();
        assert!(matches!(
            Vault::enable_with(dir.path(), &account(), "other", &fast()),
            Err(VaultError::AlreadyEnabled)
        ));
    }

    #[test]
    fn the_file_never_contains_the_key_or_the_password() {
        let (dir, key) = enabled("hunter2-password");
        let text = std::fs::read_to_string(VaultFile::path(dir.path())).unwrap();
        assert!(!text.contains(&STANDARD.encode(key.as_bytes())));
        assert!(!text.contains("hunter2-password"));
    }

    #[test]
    fn failed_attempts_are_reported_until_an_unlock_clears_them() {
        let (dir, _) = enabled("right");
        assert_eq!(Vault::failed_attempts(dir.path()).unwrap(), 0);
        wrong(dir.path(), "wrong", at(1_000));
        wrong(dir.path(), "wrong", at(1_001));
        assert_eq!(Vault::failed_attempts(dir.path()).unwrap(), 2);
        Vault::unlock_with_password(dir.path(), &account(), "right").unwrap();
        assert_eq!(Vault::failed_attempts(dir.path()).unwrap(), 0);
    }

    #[test]
    fn a_wrong_password_is_rejected_and_counted() {
        let (dir, _) = enabled("right");
        let VaultError::WrongPassword {
            attempts,
            retry_after,
        } = wrong(dir.path(), "wrong", at(1_000))
        else {
            panic!("expected WrongPassword");
        };
        assert_eq!((attempts, retry_after), (1, None));
    }

    #[test]
    fn the_account_id_is_bound_to_the_wrapped_key() {
        let (dir, _) = enabled("right");
        let other = AccountId::new("1002");
        assert!(matches!(
            unlock_password_at(dir.path(), &other, "right", at(1_000)),
            Err(VaultError::WrongPassword { .. })
        ));
    }

    #[test]
    fn backoff_starts_after_the_free_attempts_and_grows() {
        let (dir, _) = enabled("right");
        let mut now = 10_000;
        for expected in 1..=FREE_ATTEMPTS {
            match wrong(dir.path(), "bad", at(now)) {
                VaultError::WrongPassword {
                    attempts,
                    retry_after: None,
                } => assert_eq!(attempts, expected),
                other => panic!("unexpected {other:?}"),
            }
        }
        let VaultError::WrongPassword {
            attempts: 4,
            retry_after: Some(first),
        } = wrong(dir.path(), "bad", at(now))
        else {
            panic!("expected a waiting period after the free attempts");
        };
        assert_eq!(first, Duration::from_secs(30));

        // Even the right password is refused while waiting.
        now += 10;
        let error = unlock_password_at(dir.path(), &account(), "right", at(now)).unwrap_err();
        assert!(matches!(error, VaultError::RetryLater(left) if left == Duration::from_secs(20)));

        // After the wait the next failure waits longer.
        now += 20;
        let VaultError::WrongPassword {
            retry_after: Some(second),
            ..
        } = wrong(dir.path(), "bad", at(now))
        else {
            panic!("expected a longer wait");
        };
        assert!(second > first);
    }

    #[test]
    fn a_correct_password_resets_the_counter() {
        let (dir, _) = enabled("right");
        for _ in 0..FREE_ATTEMPTS {
            wrong(dir.path(), "bad", at(5_000));
        }
        unlock_password_at(dir.path(), &account(), "right", at(5_000)).unwrap();
        let VaultError::WrongPassword { attempts, .. } = wrong(dir.path(), "bad", at(5_000)) else {
            panic!("expected WrongPassword");
        };
        assert_eq!(attempts, 1);
    }

    #[test]
    fn the_throttle_survives_a_restart() {
        let (dir, _) = enabled("right");
        for _ in 0..=FREE_ATTEMPTS {
            wrong(dir.path(), "bad", SystemTime::now());
        }
        // A fresh read of the file, as after restarting the application.
        let left = Vault::retry_after(dir.path()).unwrap();
        assert!(left.is_some());
        let file = VaultFile::load(dir.path()).unwrap().unwrap();
        assert_eq!(file.attempts.failed, FREE_ATTEMPTS + 1);
    }

    #[test]
    fn a_clock_set_backwards_cannot_extend_the_wait_indefinitely() {
        let (dir, _) = enabled("right");
        for _ in 0..=FREE_ATTEMPTS {
            wrong(dir.path(), "bad", at(5_000_000));
        }
        let error = unlock_password_at(dir.path(), &account(), "right", at(1)).unwrap_err();
        assert!(matches!(error, VaultError::RetryLater(left) if left <= MAX_DELAY));
    }

    #[test]
    fn biometric_unlock_round_trip() {
        let (dir, key) = enabled("right");
        let blob = b"opaque platform blob";
        Vault::set_biometric(dir.path(), &account(), &key, blob).unwrap();
        assert_eq!(
            Vault::status(dir.path()).unwrap(),
            VaultStatus::Enabled { biometric: true }
        );
        let released = *key.as_bytes();
        let unlocked = Vault::unlock_with_biometric(dir.path(), &account(), |stored| {
            assert_eq!(stored, blob);
            Ok::<_, Infallible>(Zeroizing::new(released.to_vec()))
        })
        .unwrap();
        assert_eq!(unlocked.as_bytes(), key.as_bytes());
    }

    #[test]
    fn biometric_unlock_rejects_a_wrong_key_and_reports_provider_errors() {
        let (dir, key) = enabled("right");
        Vault::set_biometric(dir.path(), &account(), &key, b"blob").unwrap();

        let stale = AccountKey::generate().unwrap();
        let bytes = *stale.as_bytes();
        let error = Vault::unlock_with_biometric(dir.path(), &account(), |_| {
            Ok::<_, Infallible>(Zeroizing::new(bytes.to_vec()))
        })
        .unwrap_err();
        assert!(matches!(
            error,
            BiometricError::Vault(VaultError::KeyMismatch)
        ));

        let error = Vault::unlock_with_biometric(dir.path(), &account(), |_| {
            Err::<Zeroizing<Vec<u8>>, _>("cancelled")
        })
        .unwrap_err();
        assert!(matches!(error, BiometricError::Release("cancelled")));
    }

    #[test]
    fn biometric_needs_a_slot_and_the_right_key_to_be_set() {
        let (dir, key) = enabled("right");
        let error = Vault::unlock_with_biometric(dir.path(), &account(), |_| {
            Ok::<_, Infallible>(Zeroizing::new(Vec::new()))
        })
        .unwrap_err();
        assert!(matches!(
            error,
            BiometricError::Vault(VaultError::NoBiometric)
        ));

        let stranger = AccountKey::generate().unwrap();
        assert!(matches!(
            Vault::set_biometric(dir.path(), &account(), &stranger, b"x"),
            Err(VaultError::KeyMismatch)
        ));

        Vault::set_biometric(dir.path(), &account(), &key, b"x").unwrap();
        Vault::clear_biometric(dir.path()).unwrap();
        Vault::clear_biometric(dir.path()).unwrap();
        assert_eq!(
            Vault::status(dir.path()).unwrap(),
            VaultStatus::Enabled { biometric: false }
        );
    }

    #[test]
    fn biometric_unlock_clears_the_password_throttle() {
        let (dir, key) = enabled("right");
        Vault::set_biometric(dir.path(), &account(), &key, b"blob").unwrap();
        for _ in 0..=FREE_ATTEMPTS {
            wrong(dir.path(), "bad", SystemTime::now());
        }
        assert!(Vault::retry_after(dir.path()).unwrap().is_some());
        let released = *key.as_bytes();
        Vault::unlock_with_biometric(dir.path(), &account(), |_| {
            Ok::<_, Infallible>(Zeroizing::new(released.to_vec()))
        })
        .unwrap();
        assert_eq!(Vault::retry_after(dir.path()).unwrap(), None);
    }

    #[test]
    fn changing_the_password_keeps_the_key_and_the_biometric_slot() {
        let (dir, key) = enabled("old");
        Vault::set_biometric(dir.path(), &account(), &key, b"blob").unwrap();
        Vault::change_password(dir.path(), &account(), &key, "new").unwrap();

        assert!(matches!(
            wrong(dir.path(), "old", at(1_000)),
            VaultError::WrongPassword { .. }
        ));
        let unlocked = unlock_password_at(dir.path(), &account(), "new", at(1_000)).unwrap();
        assert_eq!(unlocked.as_bytes(), key.as_bytes());
        assert_eq!(
            Vault::status(dir.path()).unwrap(),
            VaultStatus::Enabled { biometric: true }
        );
    }

    #[test]
    fn changing_the_password_needs_the_account_key_and_a_password() {
        let (dir, key) = enabled("old");
        let stranger = AccountKey::generate().unwrap();
        assert!(matches!(
            Vault::change_password(dir.path(), &account(), &stranger, "new"),
            Err(VaultError::KeyMismatch)
        ));
        assert!(matches!(
            Vault::change_password(dir.path(), &account(), &key, ""),
            Err(VaultError::EmptyPassword)
        ));
        unlock_password_at(dir.path(), &account(), "old", at(1)).unwrap();
    }

    #[test]
    fn disable_and_remove_delete_the_file() {
        let (dir, key) = enabled("pw");
        let stranger = AccountKey::generate().unwrap();
        assert!(matches!(
            Vault::disable(dir.path(), &account(), &stranger),
            Err(VaultError::KeyMismatch)
        ));
        Vault::disable(dir.path(), &account(), &key).unwrap();
        assert_eq!(Vault::status(dir.path()).unwrap(), VaultStatus::Disabled);

        Vault::enable_with(dir.path(), &account(), "pw", &fast()).unwrap();
        Vault::remove(dir.path()).unwrap();
        Vault::remove(dir.path()).unwrap();
        assert_eq!(Vault::status(dir.path()).unwrap(), VaultStatus::Disabled);
    }

    #[test]
    fn a_tampered_wrapped_key_fails_like_a_wrong_password() {
        let (dir, _) = enabled("right");
        let mut file = VaultFile::load(dir.path()).unwrap().unwrap();
        let last = file.password_slot.wrapped_key.len() - 1;
        file.password_slot.wrapped_key[last] ^= 1;
        file.save(dir.path()).unwrap();
        assert!(matches!(
            wrong(dir.path(), "right", at(1)),
            VaultError::WrongPassword { .. }
        ));
    }

    #[test]
    fn damaged_and_future_files_are_reported() {
        let (dir, _) = enabled("pw");
        let path = VaultFile::path(dir.path());
        let text = std::fs::read_to_string(&path).unwrap();

        std::fs::write(&path, text.replace("version = 1", "version = 2")).unwrap();
        assert!(matches!(
            Vault::status(dir.path()),
            Err(VaultError::UnsupportedVersion(2))
        ));

        std::fs::write(&path, "not toml {{").unwrap();
        assert!(matches!(
            Vault::status(dir.path()),
            Err(VaultError::Corrupt(_))
        ));

        // A file edited to demand an absurd memory cost is refused before any derivation.
        std::fs::write(
            &path,
            text.replace("memory_kib = 64", "memory_kib = 4000000000"),
        )
        .unwrap();
        assert!(matches!(
            Vault::status(dir.path()),
            Err(VaultError::InvalidParams(_))
        ));
    }

    #[test]
    fn saving_leaves_no_temp_file_behind() {
        let (dir, key) = enabled("pw");
        Vault::set_biometric(dir.path(), &account(), &key, b"x").unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from("vault.toml")]);
    }
}
