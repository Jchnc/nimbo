//! Error type of the vault.

use std::path::PathBuf;
use std::time::Duration;

/// Failure of a vault operation.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// The password is empty. Minimum length and strength are the caller's policy.
    #[error("the password is empty")]
    EmptyPassword,
    /// The App Lock is already enabled for this account.
    #[error("the App Lock is already enabled")]
    AlreadyEnabled,
    /// The App Lock is not enabled for this account.
    #[error("the App Lock is not enabled")]
    NotEnabled,
    /// The password did not unlock the vault.
    ///
    /// `attempts` counts consecutive failures. `retry_after` is set when this
    /// failure triggered a waiting period before the next try.
    #[error("wrong password")]
    WrongPassword {
        attempts: u32,
        retry_after: Option<Duration>,
    },
    /// Too many wrong passwords: unlocking is refused for this long.
    #[error("too many attempts, try again in {0:?}")]
    RetryLater(Duration),
    /// The key does not belong to this vault (stale biometric blob, wrong account).
    #[error("the key does not match this vault")]
    KeyMismatch,
    /// No biometric slot is configured.
    #[error("biometric unlock is not set up")]
    NoBiometric,
    /// The vault file is unreadable or inconsistent.
    #[error("the vault file is damaged: {0}")]
    Corrupt(String),
    /// The vault file was written by a newer version of the application.
    #[error("unsupported vault format version {0}")]
    UnsupportedVersion(u32),
    /// Key derivation parameters are outside the accepted range.
    #[error("invalid key derivation parameters: {0}")]
    InvalidParams(String),
    /// Key derivation failed (for example the memory could not be allocated).
    #[error("key derivation failed: {0}")]
    Kdf(String),
    /// Authenticated decryption failed: wrong key or tampered data.
    #[error("decryption failed")]
    Decrypt,
    /// Encryption failed.
    #[error("encryption failed")]
    Encrypt,
    /// The operating system could not provide random bytes.
    #[error("no secure random source available: {0}")]
    Random(String),
    /// A vault file operation failed.
    #[error("cannot access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Result alias for vault operations.
pub type Result<T, E = VaultError> = std::result::Result<T, E>;

/// Failure of a biometric unlock: the vault's own error or the platform's.
#[derive(Debug, thiserror::Error)]
pub enum BiometricError<E> {
    /// The vault could not be read or the released key was not accepted.
    #[error(transparent)]
    Vault(#[from] VaultError),
    /// The platform refused to release the secret (cancelled, not recognised, ...).
    #[error("biometric release failed: {0}")]
    Release(E),
}
