use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crate::error::{AuthError, Result};

/// Storage for per-account secrets (refresh tokens), keyed by service and user.
///
/// Implementations are blocking; [`AuthManager`](crate::AuthManager) calls them from
/// the blocking thread pool.
pub trait SecretStore: Send + Sync + fmt::Debug {
    /// Returns the secret, or `None` when no entry exists.
    fn get(&self, service: &str, user: &str) -> Result<Option<String>>;
    /// Creates or replaces the secret.
    fn set(&self, service: &str, user: &str, secret: &str) -> Result<()>;
    /// Removes the secret; succeeds when no entry exists.
    fn delete(&self, service: &str, user: &str) -> Result<()>;
}

/// A shared store is a store, so decorators such as
/// [`SealedStore`](crate::SealedStore) can wrap an `Arc<dyn SecretStore>`.
impl<T: SecretStore + ?Sized> SecretStore for Arc<T> {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>> {
        (**self).get(service, user)
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<()> {
        (**self).set(service, user, secret)
    }

    fn delete(&self, service: &str, user: &str) -> Result<()> {
        (**self).delete(service, user)
    }
}

/// [`SecretStore`] backed by the OS keychain: Windows Credential Manager, macOS
/// Keychain or the Secret Service on Linux.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(service: &str, user: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(service, user).map_err(keychain_error)
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>> {
        match Self::entry(service, user)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(keychain_error(error)),
        }
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<()> {
        Self::entry(service, user)?
            .set_password(secret)
            .map_err(keychain_error)
    }

    fn delete(&self, service: &str, user: &str) -> Result<()> {
        match Self::entry(service, user)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(keychain_error(error)),
        }
    }
}

fn keychain_error(error: keyring::Error) -> AuthError {
    AuthError::Keychain(error.to_string())
}

/// In-memory [`SecretStore`] for tests and headless environments.
#[derive(Default)]
pub struct MemoryStore {
    secrets: Mutex<HashMap<(String, String), String>>,
}

impl MemoryStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), String>> {
        self.secrets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryStore")
            .field("entries", &self.lock().len())
            .finish()
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>> {
        Ok(self.lock().get(&(service.into(), user.into())).cloned())
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<()> {
        self.lock()
            .insert((service.into(), user.into()), secret.into());
        Ok(())
    }

    fn delete(&self, service: &str, user: &str) -> Result<()> {
        self.lock().remove(&(service.into(), user.into()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let store = MemoryStore::new();
        assert_eq!(store.get("svc", "a@x").unwrap(), None);
        store.set("svc", "a@x", "rt").unwrap();
        assert_eq!(store.get("svc", "a@x").unwrap().as_deref(), Some("rt"));
        store.delete("svc", "a@x").unwrap();
        store.delete("svc", "a@x").unwrap();
        assert_eq!(store.get("svc", "a@x").unwrap(), None);
    }
}
