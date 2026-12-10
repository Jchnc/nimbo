//! Refresh-token sealing for accounts protected by the App Lock.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nimbo_vault::{AccountKey, KeyPurpose};

use crate::error::{AuthError, Result};
use crate::secret_store::SecretStore;

/// Prefix of a sealed value in the keychain: `nimbo-sealed:v1:<base64(nonce | ciphertext | tag)>`.
const PREFIX: &str = "nimbo-sealed:v1:";

/// A [`SecretStore`] that encrypts the secrets of locked-down accounts before
/// they reach the inner store (normally the OS keychain).
///
/// The store never decides which accounts are protected. The application
/// tells it:
///
/// - [`SealedStore::require_sealed`] at startup for every account whose vault is
///   enabled: from then on [`SecretStore::set`] refuses to write that account's
///   secret in the clear.
/// - [`SealedStore::unlock`] after the user unlocks the account: the key is kept
///   in memory so secrets of that account can be read and written.
/// - [`SealedStore::lock`] on a strict lock: the key is dropped (and wiped).
///   Reads of a sealed secret then fail with [`AuthError::Locked`].
///
/// Entries are identified by the keychain `user`, which `AuthManager` sets to
/// the account's email. Secrets of accounts the store was not told about, and
/// values that are not sealed, pass through unchanged, so enabling the lock
/// needs no flag day: [`SealedStore::seal_existing`] converts the stored token.
pub struct SealedStore<S> {
    inner: S,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Users whose secret must be stored sealed.
    required: HashSet<String>,
    /// Keys of the users that are currently unlocked.
    keys: HashMap<String, AccountKey>,
}

impl<S> SealedStore<S> {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<S> fmt::Debug for SealedStore<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        f.debug_struct("SealedStore")
            .field("required", &state.required.len())
            .field("unlocked", &state.keys.len())
            .finish_non_exhaustive()
    }
}

impl<S: SecretStore> SealedStore<S> {
    /// Wraps `inner`. Nothing is sealed until accounts are registered.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            state: Mutex::new(State::default()),
        }
    }

    /// Declares that `user`'s secret must be sealed, without a key yet.
    pub fn require_sealed(&self, user: &str) {
        self.state().required.insert(user.to_owned());
    }

    /// Registers the key of an unlocked account (and requires sealing for it).
    pub fn unlock(&self, user: &str, key: AccountKey) {
        let mut state = self.state();
        state.required.insert(user.to_owned());
        state.keys.insert(user.to_owned(), key);
    }

    /// Drops the key of `user`; the account stays sealed. Idempotent.
    pub fn lock(&self, user: &str) {
        self.state().keys.remove(user);
    }

    /// Drops every key, for a lock of the whole application.
    pub fn lock_all(&self) {
        self.state().keys.clear();
    }

    /// Stops sealing `user` and forgets its key (the lock was disabled or the account removed).
    pub fn forget(&self, user: &str) {
        let mut state = self.state();
        state.required.remove(user);
        state.keys.remove(user);
    }

    /// Whether a key is registered for `user`.
    pub fn is_unlocked(&self, user: &str) -> bool {
        self.state().keys.contains_key(user)
    }

    /// Seals the token already stored for `user`, when it is still in the clear.
    ///
    /// Call after [`SealedStore::unlock`] when the App Lock is enabled. Safe to
    /// repeat; it is also the way to re-seal after a new sign-in wrote a plain
    /// value. Does nothing when no token is stored.
    ///
    /// # Errors
    /// [`AuthError::Locked`] when the account has no registered key.
    pub fn seal_existing(&self, service: &str, user: &str) -> Result<()> {
        let key = self.key_for(user)?;
        match self.inner.get(service, user)? {
            Some(value) if !value.starts_with(PREFIX) => {
                self.inner
                    .set(service, user, &seal(&key, service, user, &value)?)
            }
            _ => Ok(()),
        }
    }

    /// Writes the token of `user` back in the clear and stops sealing it.
    ///
    /// Call when the App Lock is disabled, with the account unlocked.
    ///
    /// # Errors
    /// [`AuthError::Locked`] when the stored token is sealed and no key is registered.
    pub fn unseal_existing(&self, service: &str, user: &str) -> Result<()> {
        if let Some(value) = self.get(service, user)? {
            self.inner.set(service, user, &value)?;
        }
        self.forget(user);
        Ok(())
    }

    fn key_for(&self, user: &str) -> Result<AccountKey> {
        self.state()
            .keys
            .get(user)
            .cloned()
            .ok_or(AuthError::Locked)
    }

    fn must_seal(&self, user: &str) -> bool {
        self.state().required.contains(user)
    }
}

impl<S: SecretStore> SecretStore for SealedStore<S> {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>> {
        let Some(value) = self.inner.get(service, user)? else {
            return Ok(None);
        };
        let Some(encoded) = value.strip_prefix(PREFIX) else {
            return Ok(Some(value));
        };
        let key = self.key_for(user)?;
        open(&key, service, user, encoded).map(Some)
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<()> {
        if !self.must_seal(user) {
            return self.inner.set(service, user, secret);
        }
        let key = self.key_for(user)?;
        self.inner
            .set(service, user, &seal(&key, service, user, secret)?)
    }

    fn delete(&self, service: &str, user: &str) -> Result<()> {
        self.inner.delete(service, user)
    }
}

/// Binds a sealed value to its keychain entry, so copying it to another entry fails.
fn aad(service: &str, user: &str) -> Vec<u8> {
    format!("nimbo-sealed/v1/{service}/{user}").into_bytes()
}

fn seal(key: &AccountKey, service: &str, user: &str, secret: &str) -> Result<String> {
    let sealed = key
        .seal(KeyPurpose::Token, &aad(service, user), secret.as_bytes())
        .map_err(|_| AuthError::Keychain("the secret could not be sealed".into()))?;
    Ok(format!("{PREFIX}{}", STANDARD.encode(sealed)))
}

fn open(key: &AccountKey, service: &str, user: &str, encoded: &str) -> Result<String> {
    let damaged = || AuthError::Keychain("the sealed secret cannot be opened".into());
    let sealed = STANDARD.decode(encoded).map_err(|_| damaged())?;
    let plain = key
        .open(KeyPurpose::Token, &aad(service, user), &sealed)
        .map_err(|_| damaged())?;
    String::from_utf8(plain.to_vec()).map_err(|_| damaged())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::MemoryStore;

    const SERVICE: &str = "svc";
    const USER: &str = "a@example.test";

    fn store() -> SealedStore<MemoryStore> {
        SealedStore::new(MemoryStore::new())
    }

    fn raw(store: &SealedStore<MemoryStore>, user: &str) -> Option<String> {
        store.inner.get(SERVICE, user).unwrap()
    }

    #[test]
    fn unprotected_accounts_pass_through() {
        let store = store();
        store.set(SERVICE, USER, "refresh").unwrap();
        assert_eq!(raw(&store, USER).as_deref(), Some("refresh"));
        assert_eq!(
            store.get(SERVICE, USER).unwrap().as_deref(),
            Some("refresh")
        );
    }

    #[test]
    fn sealed_values_are_opaque_and_round_trip() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "1//refresh-token").unwrap();

        let stored = raw(&store, USER).unwrap();
        assert!(stored.starts_with("nimbo-sealed:v1:"));
        assert!(!stored.contains("refresh-token"));
        assert_eq!(
            store.get(SERVICE, USER).unwrap().as_deref(),
            Some("1//refresh-token")
        );
    }

    #[test]
    fn locking_makes_the_token_unreadable() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "secret").unwrap();

        store.lock(USER);
        assert!(!store.is_unlocked(USER));
        assert!(matches!(store.get(SERVICE, USER), Err(AuthError::Locked)));
        // Writing must not fall back to plaintext either.
        assert!(matches!(
            store.set(SERVICE, USER, "rotated"),
            Err(AuthError::Locked)
        ));
        assert!(raw(&store, USER).unwrap().starts_with(PREFIX));
    }

    #[test]
    fn lock_all_drops_every_key() {
        let store = store();
        let other = "b@example.test";
        store.unlock(USER, AccountKey::generate().unwrap());
        store.unlock(other, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "one").unwrap();
        store.set(SERVICE, other, "two").unwrap();
        store.lock_all();
        assert!(matches!(store.get(SERVICE, USER), Err(AuthError::Locked)));
        assert!(matches!(store.get(SERVICE, other), Err(AuthError::Locked)));
    }

    #[test]
    fn unlocking_again_restores_access() {
        let store = store();
        let key = AccountKey::generate().unwrap();
        store.unlock(USER, key.clone());
        store.set(SERVICE, USER, "secret").unwrap();
        store.lock(USER);
        store.unlock(USER, key);
        assert_eq!(store.get(SERVICE, USER).unwrap().as_deref(), Some("secret"));
    }

    #[test]
    fn a_required_account_never_stores_plaintext() {
        let store = store();
        store.require_sealed(USER);
        assert!(matches!(
            store.set(SERVICE, USER, "secret"),
            Err(AuthError::Locked)
        ));
        assert_eq!(raw(&store, USER), None);
    }

    #[test]
    fn unsealed_values_still_read_while_locked() {
        let store = store();
        store.inner.set(SERVICE, USER, "legacy").unwrap();
        store.require_sealed(USER);
        assert_eq!(store.get(SERVICE, USER).unwrap().as_deref(), Some("legacy"));
    }

    #[test]
    fn the_wrong_key_does_not_open_a_sealed_value() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "secret").unwrap();
        store.unlock(USER, AccountKey::generate().unwrap());
        assert!(matches!(
            store.get(SERVICE, USER),
            Err(AuthError::Keychain(_))
        ));
    }

    #[test]
    fn a_sealed_value_cannot_be_moved_to_another_entry() {
        let store = store();
        let key = AccountKey::generate().unwrap();
        store.unlock(USER, key.clone());
        store.unlock("b@example.test", key);
        store.set(SERVICE, USER, "secret").unwrap();
        let stored = raw(&store, USER).unwrap();
        store.inner.set(SERVICE, "b@example.test", &stored).unwrap();
        assert!(store.get(SERVICE, "b@example.test").is_err());
    }

    #[test]
    fn seal_existing_converts_a_plain_token_once() {
        let store = store();
        store.inner.set(SERVICE, USER, "legacy").unwrap();
        assert!(matches!(
            store.seal_existing(SERVICE, USER),
            Err(AuthError::Locked)
        ));
        store.unlock(USER, AccountKey::generate().unwrap());
        store.seal_existing(SERVICE, USER).unwrap();

        let sealed = raw(&store, USER).unwrap();
        assert!(sealed.starts_with(PREFIX));
        assert!(!sealed.contains("legacy"));
        store.seal_existing(SERVICE, USER).unwrap();
        assert_eq!(
            raw(&store, USER).unwrap(),
            sealed,
            "already sealed: untouched"
        );
        assert_eq!(store.get(SERVICE, USER).unwrap().as_deref(), Some("legacy"));
    }

    #[test]
    fn seal_existing_without_a_token_does_nothing() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.seal_existing(SERVICE, USER).unwrap();
        assert_eq!(raw(&store, USER), None);
    }

    #[test]
    fn unseal_existing_restores_plaintext_and_stops_sealing() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "secret").unwrap();

        store.unseal_existing(SERVICE, USER).unwrap();
        assert_eq!(raw(&store, USER).as_deref(), Some("secret"));
        assert!(!store.is_unlocked(USER));
        store.set(SERVICE, USER, "rotated").unwrap();
        assert_eq!(raw(&store, USER).as_deref(), Some("rotated"));
    }

    #[test]
    fn unseal_existing_needs_the_key() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "secret").unwrap();
        store.lock(USER);
        assert!(matches!(
            store.unseal_existing(SERVICE, USER),
            Err(AuthError::Locked)
        ));
        assert!(raw(&store, USER).unwrap().starts_with(PREFIX));
    }

    #[test]
    fn delete_removes_the_entry() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        store.set(SERVICE, USER, "secret").unwrap();
        store.lock(USER);
        store.delete(SERVICE, USER).unwrap();
        assert_eq!(store.get(SERVICE, USER).unwrap(), None);
    }

    #[test]
    fn debug_never_shows_keys_or_users() {
        let store = store();
        store.unlock(USER, AccountKey::generate().unwrap());
        let shown = format!("{store:?}");
        assert!(!shown.contains("example.test"));
        assert!(!shown.contains("AccountKey"));
    }
}
