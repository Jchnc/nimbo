//! Per-account App Lock.
//!
//! An account with the lock enabled has a random 32-byte [`AccountKey`] that
//! encrypts its local data (the metadata cache, the refresh token kept in the
//! keychain). The key is stored only wrapped: by a key derived from the user's
//! password with Argon2id, and optionally by the platform's biometric facility.
//! The wrapped copies, the Argon2id parameters and the unlock throttling live in
//! one small file per account, `vault.toml` in the account directory.
//!
//! This crate does the key management only. Encrypting the cache and the token
//! with the key is done by `nimbo-cache` and `nimbo-auth`; the biometric
//! protection of the key is done by `nimbo-platform`, which hands this crate
//! an opaque blob to store.
//!
//! All password operations are blocking; see [`Vault`].

mod backoff;
mod error;
mod file;
mod kdf;
mod key;
mod vault;

pub use backoff::FREE_ATTEMPTS;
pub use error::{BiometricError, Result, VaultError};
pub use file::FILE_NAME;
pub use kdf::KdfParams;
pub use key::{AccountKey, KEY_LEN, KeyPurpose};
pub use vault::{Vault, VaultStatus};
