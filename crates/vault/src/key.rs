//! The account key and the authenticated encryption built on it.

use std::fmt;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{Result, VaultError};

/// Length in bytes of an account key and of every key derived from it.
pub const KEY_LEN: usize = 32;
/// Length in bytes of the random XChaCha20 nonce prefixed to every sealed blob.
const NONCE_LEN: usize = 24;
/// Domain prefix of every HKDF `info` string. Bump the version to rotate all subkeys.
const INFO_PREFIX: &str = "nimbo-vault/v1/";

/// Fills `buf` from the operating system's secure random source.
pub(crate) fn random_bytes(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|error| VaultError::Random(error.to_string()))
}

/// What a derived key is used for. Each purpose yields an independent key, so a
/// weakness in one consumer cannot expose another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyPurpose {
    /// Raw key of the SQLCipher metadata cache.
    Cache,
    /// Sealing of the Google refresh token stored in the OS keychain.
    Token,
    /// Encryption of auxiliary files (thumbnails, avatars).
    Files,
}

impl KeyPurpose {
    fn label(self) -> &'static str {
        match self {
            Self::Cache => "cache",
            Self::Token => "token",
            Self::Files => "files",
        }
    }
}

/// The 32-byte key that protects one account's local data.
///
/// Generated randomly when the App Lock is enabled and stored only wrapped by
/// the password (and, optionally, by the platform's biometric facility). The
/// bytes are wiped when the value is dropped and never appear in `Debug`
/// output. Consumers should not use the key directly but derive a
/// purpose-specific key with [`AccountKey::derive`] or use [`AccountKey::seal`].
#[derive(Clone)]
pub struct AccountKey(Zeroizing<[u8; KEY_LEN]>);

impl fmt::Debug for AccountKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountKey(<redacted>)")
    }
}

impl AccountKey {
    /// Generates a new random key.
    pub fn generate() -> Result<Self> {
        let mut bytes = Zeroizing::new([0u8; KEY_LEN]);
        random_bytes(bytes.as_mut_slice())?;
        Ok(Self(bytes))
    }

    /// Rebuilds a key from raw bytes, for example released by the platform.
    ///
    /// # Errors
    /// [`VaultError::KeyMismatch`] when `bytes` is not exactly [`KEY_LEN`] long.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let array: [u8; KEY_LEN] = bytes.try_into().map_err(|_| VaultError::KeyMismatch)?;
        Ok(Self(Zeroizing::new(array)))
    }

    /// The raw key, for handing to the platform's protect facility. Do not log or persist it.
    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// Derives the independent key for `purpose` (HKDF-SHA-256).
    pub fn derive(&self, purpose: KeyPurpose) -> Result<Zeroizing<[u8; KEY_LEN]>> {
        self.derive_labeled(purpose.label())
    }

    pub(crate) fn derive_labeled(&self, label: &str) -> Result<Zeroizing<[u8; KEY_LEN]>> {
        let mut out = Zeroizing::new([0u8; KEY_LEN]);
        let info = format!("{INFO_PREFIX}{label}");
        Hkdf::<Sha256>::new(None, self.0.as_slice())
            .expand(info.as_bytes(), out.as_mut_slice())
            .map_err(|_| VaultError::Kdf("HKDF expansion failed".into()))?;
        Ok(out)
    }

    /// Encrypts `plaintext` under the key derived for `purpose`.
    ///
    /// `aad` is authenticated but not stored: pass whatever binds the blob to
    /// its location (for example the keychain entry it belongs to) and the same
    /// bytes to [`AccountKey::open`]. The result is `nonce | ciphertext | tag`.
    pub fn seal(&self, purpose: KeyPurpose, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        seal_with(&*self.derive(purpose)?, aad, plaintext)
    }

    /// Reverses [`AccountKey::seal`].
    ///
    /// # Errors
    /// [`VaultError::Decrypt`] on a wrong key, a different `aad` or modified data.
    pub fn open(
        &self,
        purpose: KeyPurpose,
        aad: &[u8],
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        open_with(&*self.derive(purpose)?, aad, sealed)
    }
}

/// Encrypts with a raw 32-byte key. Output is `nonce | ciphertext | tag`.
pub(crate) fn seal_with(key: &[u8; KEY_LEN], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| VaultError::Encrypt)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    random_bytes(&mut nonce_bytes)?;
    let nonce = XNonce::try_from(nonce_bytes.as_slice()).map_err(|_| VaultError::Encrypt)?;
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| VaultError::Encrypt)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts a blob produced by [`seal_with`].
pub(crate) fn open_with(
    key: &[u8; KEY_LEN],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < NONCE_LEN {
        return Err(VaultError::Decrypt);
    }
    let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
    let nonce = XNonce::try_from(nonce).map_err(|_| VaultError::Decrypt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| VaultError::Decrypt)?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| VaultError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_random_and_hidden_from_debug() {
        let (a, b) = (
            AccountKey::generate().unwrap(),
            AccountKey::generate().unwrap(),
        );
        assert_ne!(a.as_bytes(), b.as_bytes());
        let shown = format!("{a:?}");
        assert_eq!(shown, "AccountKey(<redacted>)");
    }

    #[test]
    fn derived_keys_differ_per_purpose_and_are_stable() {
        let key = AccountKey::from_bytes(&[7; KEY_LEN]).unwrap();
        let cache = key.derive(KeyPurpose::Cache).unwrap();
        assert_eq!(*cache, *key.derive(KeyPurpose::Cache).unwrap());
        assert_ne!(*cache, *key.derive(KeyPurpose::Token).unwrap());
        assert_ne!(*cache, *key.derive(KeyPurpose::Files).unwrap());
        assert_ne!(*cache, *key.as_bytes());
    }

    #[test]
    fn from_bytes_rejects_other_lengths() {
        assert!(AccountKey::from_bytes(&[0; 31]).is_err());
        assert!(AccountKey::from_bytes(&[0; 33]).is_err());
    }

    #[test]
    fn seal_round_trip_and_binding() {
        let key = AccountKey::generate().unwrap();
        let sealed = key.seal(KeyPurpose::Token, b"entry-a", b"secret").unwrap();
        assert_eq!(
            key.open(KeyPurpose::Token, b"entry-a", &sealed)
                .unwrap()
                .as_slice(),
            b"secret"
        );
        assert!(key.open(KeyPurpose::Token, b"entry-b", &sealed).is_err());
        assert!(key.open(KeyPurpose::Cache, b"entry-a", &sealed).is_err());
        let other = AccountKey::generate().unwrap();
        assert!(other.open(KeyPurpose::Token, b"entry-a", &sealed).is_err());
    }

    #[test]
    fn sealing_twice_gives_different_blobs() {
        let key = AccountKey::generate().unwrap();
        let a = key.seal(KeyPurpose::Token, b"", b"same").unwrap();
        let b = key.seal(KeyPurpose::Token, b"", b"same").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn tampering_and_truncation_are_detected() {
        let key = AccountKey::generate().unwrap();
        let mut sealed = key.seal(KeyPurpose::Files, b"", b"data").unwrap();
        assert!(key.open(KeyPurpose::Files, b"", &sealed[..10]).is_err());
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(key.open(KeyPurpose::Files, b"", &sealed).is_err());
    }
}
