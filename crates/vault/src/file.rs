//! The vault file: its format, and reading and writing it atomically.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::error::{Result, VaultError};
use crate::kdf::KdfParams;

/// Name of the vault file inside the account directory.
pub const FILE_NAME: &str = "vault.toml";
/// Format version written by this build.
pub(crate) const FORMAT_VERSION: u32 = 1;
/// Identifier of the only password KDF supported by format version 1.
pub(crate) const KDF_ALGORITHM: &str = "argon2id";
/// Identifier of the only AEAD supported by format version 1.
pub(crate) const CIPHER: &str = "xchacha20poly1305";

/// Contents of `vault.toml`.
///
/// Everything here is safe to read for an attacker: the only secrets are the
/// account key (wrapped) and the password-derived key (never stored).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VaultFile {
    pub version: u32,
    pub kdf: KdfSection,
    pub password_slot: PasswordSlot,
    /// Proves that a key is the account key; lets a biometric-released key be checked.
    pub key_check: KeyCheck,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biometric: Option<BiometricSlot>,
    #[serde(default)]
    pub attempts: Attempts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct KdfSection {
    pub algorithm: String,
    #[serde(flatten)]
    pub params: KdfParams,
    #[serde(with = "b64")]
    pub salt: Vec<u8>,
}

/// The account key wrapped by the password-derived key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PasswordSlot {
    pub cipher: String,
    /// `nonce | ciphertext | tag`.
    #[serde(with = "b64")]
    pub wrapped_key: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct KeyCheck {
    #[serde(with = "b64")]
    pub sealed: Vec<u8>,
}

/// Opaque blob handed back to the platform's biometric provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BiometricSlot {
    #[serde(with = "b64")]
    pub blob: Vec<u8>,
}

/// Unlock throttling state, persisted so restarting does not reset it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct Attempts {
    /// Consecutive wrong passwords.
    #[serde(default)]
    pub failed: u32,
    /// Unix time in seconds before which unlocking is refused; 0 for none.
    #[serde(default)]
    pub locked_until: u64,
}

impl VaultFile {
    /// Path of the vault file inside `dir`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    /// Reads the file; `None` when the account has no vault.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        let path = Self::path(dir);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(VaultError::Io { path, source }),
        };
        // Check the version first: a newer format may not parse as this one.
        let version = toml::from_str::<VersionOnly>(&text)
            .map_err(|error| VaultError::Corrupt(error.to_string()))?
            .version;
        if version != FORMAT_VERSION {
            return Err(VaultError::UnsupportedVersion(version));
        }
        let file: Self =
            toml::from_str(&text).map_err(|error| VaultError::Corrupt(error.to_string()))?;
        file.check()?;
        Ok(Some(file))
    }

    fn check(&self) -> Result<()> {
        if self.kdf.algorithm != KDF_ALGORITHM || self.password_slot.cipher != CIPHER {
            return Err(VaultError::Corrupt("unknown algorithm".into()));
        }
        self.kdf.params.validate()?;
        Ok(())
    }

    /// Writes the file atomically: a temp file is flushed, then renamed over the target.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = Self::path(dir);
        let text =
            toml::to_string_pretty(self).map_err(|error| VaultError::Corrupt(error.to_string()))?;
        fs::create_dir_all(dir).map_err(|source| io_error(&path, source))?;
        let temp = temp_path(dir);
        let write = || -> std::io::Result<()> {
            let mut file = create_private(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &path)
        };
        write().map_err(|source| {
            let _ = fs::remove_file(&temp);
            io_error(&path, source)
        })
    }

    /// Deletes the vault file (and a leftover temp file). Missing files are fine.
    pub fn remove(dir: &Path) -> Result<()> {
        for path in [Self::path(dir), temp_path(dir)] {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(io_error(&path, source)),
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct VersionOnly {
    version: u32,
}

fn temp_path(dir: &Path) -> PathBuf {
    dir.join(format!("{FILE_NAME}.tmp"))
}

fn io_error(path: &Path, source: std::io::Error) -> VaultError {
    VaultError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Creates the file readable by the owner only where the platform has such a notion.
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Serde adapter storing byte vectors as standard base64.
mod b64 {
    use super::{Engine, STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}
