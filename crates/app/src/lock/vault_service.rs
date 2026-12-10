//! The production [`LockService`]: App Lock on top of the key vault.
//!
//! Each protected account has a random key ([`nimbo_vault`]) that encrypts its
//! cache (SQLCipher) and seals its refresh token in the keychain
//! ([`SealedStore`]). The password, or the platform's biometric check, only
//! unwraps that key. The key stays in memory while the account is unlocked and
//! during a convenience lock; the account services read it from
//! [`VaultLockService::key`] when they open the cache.
//!
//! Every vault, cache and biometric call blocks (a key derivation takes about
//! half a second, a biometric prompt as long as the user), so each runs on the
//! blocking pool of the services runtime.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nimbo_auth::{AuthManager, SealedStore, SecretStore};
use nimbo_cache::{DbFormat, ExportProgress};
use nimbo_core::AccountId;
use nimbo_platform::AppDirs;
use nimbo_platform::biometric::{
    self, Availability, BiometricKind as PlatformKind, UnavailableReason,
};
use nimbo_vault::{AccountKey, BiometricError, Vault, VaultError, VaultStatus};
use zeroize::Zeroizing;

use super::service::{
    BiometricKind, LockError, LockFuture, LockResult, LockService, LockStatus, Password, Progress,
    ProgressSink,
};

/// The cache database inside an account directory.
const CACHE_FILE: &str = "cache.db";
/// Files SQLite keeps next to the cache while it is open.
const CACHE_SIDE_FILES: [&str; 2] = ["cache.db-wal", "cache.db-shm"];

/// The tokens of protected accounts, sealed with their keys.
pub type Secrets = SealedStore<Arc<dyn SecretStore>>;

pub struct VaultLockService {
    dirs: AppDirs,
    /// Keychain service name the refresh tokens are stored under.
    keychain_service: String,
    auth: AuthManager,
    secrets: Arc<Secrets>,
    /// Shown by the platform prompt where it supports a message (Touch ID).
    biometric_reason: String,
    biometric: Option<BiometricKind>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Keys of the accounts that were unlocked in this run.
    keys: HashMap<AccountId, AccountKey>,
    /// Accounts whose key is still in memory but whose content is hidden.
    hidden: HashSet<AccountId>,
}

impl VaultLockService {
    /// Builds the service and marks every protected account's token as
    /// sealed, so the keychain never receives it in the clear.
    pub fn new(
        dirs: AppDirs,
        keychain_service: String,
        auth: AuthManager,
        secrets: Arc<Secrets>,
        biometric_reason: String,
    ) -> Self {
        // The platform check must not run on the UI thread (on Windows a
        // single-threaded COM apartment), so it gets a thread of its own.
        let availability = std::thread::spawn(biometric::availability)
            .join()
            .unwrap_or(Availability::Unavailable(UnavailableReason::Unknown));
        let biometric = match availability {
            Availability::Available { kind } => Some(match kind {
                PlatformKind::WindowsHello => BiometricKind::WindowsHello,
                PlatformKind::TouchId => BiometricKind::TouchId,
                _ => BiometricKind::Other,
            }),
            Availability::Unavailable(_) => None,
        };
        for account in auth.accounts() {
            let dir = dirs.account_dir(account.id.as_str());
            if matches!(Vault::status(&dir), Ok(VaultStatus::Enabled { .. })) {
                secrets.require_sealed(&account.email);
            }
        }
        Self {
            dirs,
            keychain_service,
            auth,
            secrets,
            biometric_reason,
            biometric,
            state: Mutex::default(),
        }
    }

    /// The key of an unlocked account, for opening its cache. `None` for an
    /// account without App Lock or one whose key is not in memory.
    pub fn key(&self, account: &AccountId) -> Option<AccountKey> {
        self.state().keys.get(account).cloned()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dir(&self, account: &AccountId) -> PathBuf {
        self.dirs.account_dir(account.as_str())
    }

    /// The keychain user of `account`, which is its email.
    fn keychain_user(&self, account: &AccountId) -> LockResult<String> {
        self.auth
            .accounts()
            .into_iter()
            .find(|candidate| &candidate.id == account)
            .map(|candidate| candidate.email)
            .ok_or_else(|| LockError::Other("the account is not signed in".into()))
    }

    /// Keeps `key` for `account`, opens its sealed token and shows its content.
    fn remember(&self, account: &AccountId, user: &str, key: AccountKey) {
        self.secrets.require_sealed(user);
        self.secrets.unlock(user, key.clone());
        let mut state = self.state();
        state.keys.insert(account.clone(), key);
        state.hidden.remove(account);
    }

    fn forget(&self, account: &AccountId, user: &str) {
        self.secrets.forget(user);
        let mut state = self.state();
        state.keys.remove(account);
        state.hidden.remove(account);
    }

    /// The key of an account the user has open, for changes that need it.
    fn open_key(&self, account: &AccountId) -> LockResult<AccountKey> {
        let state = self.state();
        match state.keys.get(account) {
            Some(key) if !state.hidden.contains(account) => Ok(key.clone()),
            _ => Err(LockError::Other("the account is locked".into())),
        }
    }

    /// Asks the platform to protect `key` and stores the result in the vault.
    async fn protect_biometric(&self, account: &AccountId, key: &AccountKey) -> LockResult<()> {
        if self.biometric.is_none() {
            return Err(LockError::BiometricUnavailable);
        }
        let (dir, id, key) = (self.dir(account), account.clone(), key.clone());
        blocking(move || {
            let blob =
                biometric::protect(id.as_str(), key.as_bytes(), None).map_err(biometric_error)?;
            Vault::set_biometric(&dir, &id, &key, &blob).map_err(vault_error)
        })
        .await?
    }
}

impl LockService for VaultLockService {
    fn biometric_kind(&self) -> Option<BiometricKind> {
        self.biometric
    }

    fn status(&self, account: &AccountId) -> LockFuture<'_, LockResult<LockStatus>> {
        let dir = self.dir(account);
        let account = account.clone();
        Box::pin(async move {
            let (status, retry_after, failed_attempts) = blocking(move || {
                let status = Vault::status(&dir)?;
                if status == VaultStatus::Disabled {
                    return Ok((status, None, 0));
                }
                Ok::<_, VaultError>((
                    status,
                    Vault::retry_after(&dir)?,
                    Vault::failed_attempts(&dir)?,
                ))
            })
            .await?
            .map_err(vault_error)?;
            let VaultStatus::Enabled { biometric } = status else {
                return Ok(LockStatus::Disabled);
            };
            let state = self.state();
            if state.keys.contains_key(&account) && !state.hidden.contains(&account) {
                return Ok(LockStatus::Unlocked {
                    biometric_enabled: biometric,
                });
            }
            Ok(LockStatus::Locked {
                biometric_available: biometric && self.biometric.is_some(),
                retry_after,
                failed_attempts,
            })
        })
    }

    fn enable<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
        use_biometric: bool,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let user = self.keychain_user(account)?;
            let (dir, id) = (self.dir(account), account.clone());
            let password = Zeroizing::new(password.expose().to_owned());
            let key = blocking(move || -> LockResult<AccountKey> {
                let key = Vault::enable(&dir, &id, &password).map_err(vault_error)?;
                let cache = dir.join(CACHE_FILE);
                let converted = match DbFormat::of(&cache) {
                    Ok(DbFormat::Plain) => {
                        nimbo_cache::encrypt_in_place(&cache, &key, report(&progress))
                    }
                    Ok(_) => Ok(()),
                    Err(error) => Err(error),
                };
                if let Err(error) = converted {
                    // Without an encrypted cache the lock would be a promise it
                    // cannot keep; leave the account as it was.
                    if let Err(error) = Vault::remove(&dir) {
                        tracing::error!(%error, "could not undo a failed App Lock setup");
                    }
                    return Err(LockError::Other(format!(
                        "could not encrypt the cache: {error}"
                    )));
                }
                Ok(key)
            })
            .await??;
            self.remember(account, &user, key.clone());
            let (secrets, service) = (self.secrets.clone(), self.keychain_service.clone());
            let sealed_user = user.clone();
            blocking(move || secrets.seal_existing(&service, &sealed_user))
                .await?
                .map_err(|error| {
                    LockError::Other(format!("could not seal the sign-in: {error}"))
                })?;
            if use_biometric {
                // The password already protects the account; a failed or
                // cancelled biometric setup leaves it usable without one.
                if let Err(error) = self.protect_biometric(account, &key).await {
                    tracing::warn!(%error, "biometric unlock was not set up");
                }
            }
            Ok(())
        })
    }

    fn unlock_with_password<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let user = self.keychain_user(account)?;
            let (dir, id) = (self.dir(account), account.clone());
            let password = Zeroizing::new(password.expose().to_owned());
            let key = blocking(move || Vault::unlock_with_password(&dir, &id, &password))
                .await?
                .map_err(vault_error)?;
            self.remember(account, &user, key);
            Ok(())
        })
    }

    fn unlock_with_biometric<'a>(
        &'a self,
        account: &'a AccountId,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            if self.biometric.is_none() {
                return Err(LockError::BiometricUnavailable);
            }
            let user = self.keychain_user(account)?;
            let (dir, id) = (self.dir(account), account.clone());
            let reason = self.biometric_reason.clone();
            let key = blocking(move || {
                let released = Vault::unlock_with_biometric(&dir, &id, |blob| {
                    biometric::release(id.as_str(), blob, &reason, None)
                });
                if matches!(
                    released,
                    Err(BiometricError::Release(biometric::Error::KeyChanged))
                        | Err(BiometricError::Vault(VaultError::KeyMismatch))
                ) {
                    // The platform key is gone or stale: the password is the
                    // way in now, and the settings offer to set it up again.
                    if let Err(error) = Vault::clear_biometric(&dir) {
                        tracing::warn!(%error, "could not clear a stale biometric slot");
                    }
                }
                released
            })
            .await?
            .map_err(|error| match error {
                BiometricError::Release(error) => biometric_error(error),
                BiometricError::Vault(_) => LockError::BiometricUnavailable,
            })?;
            self.remember(account, &user, key);
            Ok(())
        })
    }

    fn lock<'a>(&'a self, account: &'a AccountId, strict: bool) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            if strict {
                let user = self.keychain_user(account)?;
                self.secrets.lock(&user);
                let mut state = self.state();
                state.keys.remove(account);
                state.hidden.remove(account);
            } else {
                self.state().hidden.insert(account.clone());
            }
            Ok(())
        })
    }

    fn change_password<'a>(
        &'a self,
        account: &'a AccountId,
        current: &'a Password,
        new: &'a Password,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            self.open_key(account)?;
            let (dir, id) = (self.dir(account), account.clone());
            let current = Zeroizing::new(current.expose().to_owned());
            let new = Zeroizing::new(new.expose().to_owned());
            blocking(move || {
                // Checking the current password first keeps an unattended,
                // unlocked window from being enough to take the account over.
                let key = Vault::unlock_with_password(&dir, &id, &current)?;
                Vault::change_password(&dir, &id, &key, &new)
            })
            .await?
            .map_err(vault_error)
        })
    }

    fn set_biometric<'a>(
        &'a self,
        account: &'a AccountId,
        enabled: bool,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let key = self.open_key(account)?;
            if enabled {
                return self.protect_biometric(account, &key).await;
            }
            let (dir, id) = (self.dir(account), account.clone());
            blocking(move || {
                Vault::clear_biometric(&dir).map_err(vault_error)?;
                biometric::remove(id.as_str()).map_err(biometric_error)
            })
            .await?
        })
    }

    fn disable<'a>(
        &'a self,
        account: &'a AccountId,
        password: &'a Password,
        progress: ProgressSink,
    ) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let user = self.keychain_user(account)?;
            let (dir, id) = (self.dir(account), account.clone());
            let password = Zeroizing::new(password.expose().to_owned());
            let key = blocking(move || -> LockResult<AccountKey> {
                let key = Vault::unlock_with_password(&dir, &id, &password).map_err(vault_error)?;
                let cache = dir.join(CACHE_FILE);
                if matches!(DbFormat::of(&cache), Ok(DbFormat::Encrypted)) {
                    nimbo_cache::decrypt_in_place(&cache, &key, report(&progress)).map_err(
                        |error| LockError::Other(format!("could not decrypt the cache: {error}")),
                    )?;
                }
                Ok(key)
            })
            .await??;
            // The token is unsealed while the key is still registered; only
            // then are the vault and the platform key removed.
            self.secrets.unlock(&user, key.clone());
            let (secrets, service, unsealed_user) = (
                self.secrets.clone(),
                self.keychain_service.clone(),
                user.clone(),
            );
            blocking(move || secrets.unseal_existing(&service, &unsealed_user))
                .await?
                .map_err(|error| {
                    LockError::Other(format!("could not unseal the sign-in: {error}"))
                })?;
            let (dir, id) = (self.dir(account), account.clone());
            blocking(move || {
                Vault::disable(&dir, &id, &key).map_err(vault_error)?;
                if let Err(error) = biometric::remove(id.as_str()) {
                    tracing::warn!(%error, "could not remove the biometric key");
                }
                Ok::<_, LockError>(())
            })
            .await??;
            self.forget(account, &user);
            Ok(())
        })
    }

    fn reset<'a>(&'a self, account: &'a AccountId) -> LockFuture<'a, LockResult<()>> {
        Box::pin(async move {
            let user = self.keychain_user(account).ok();
            let (dir, id) = (self.dir(account), account.clone());
            blocking(move || wipe(&dir, &id)).await??;
            if let Some(user) = user {
                self.forget(account, &user);
            } else {
                let mut state = self.state();
                state.keys.remove(account);
                state.hidden.remove(account);
            }
            Ok(())
        })
    }
}

/// Removes everything stored locally for an account: its cache, its vault and
/// the platform key. The sealed token goes with the sign-out that follows.
fn wipe(dir: &Path, account: &AccountId) -> LockResult<()> {
    for name in std::iter::once(CACHE_FILE).chain(CACHE_SIDE_FILES) {
        match std::fs::remove_file(dir.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(LockError::Other(format!(
                    "could not delete the local data: {error}"
                )));
            }
        }
    }
    Vault::remove(dir).map_err(vault_error)?;
    if let Err(error) = biometric::remove(account.as_str()) {
        tracing::warn!(%error, "could not remove the biometric key");
    }
    Ok(())
}

/// Turns cache conversion progress into the interface's.
fn report(progress: &ProgressSink) -> impl FnMut(ExportProgress) + Send + use<> {
    let progress = progress.clone();
    move |step: ExportProgress| {
        progress(Progress {
            done: step.done,
            total: step.total,
        });
    }
}

/// Runs blocking work on the runtime's blocking pool.
async fn blocking<T, F>(work: F) -> LockResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| LockError::Other(format!("the lock task stopped: {error}")))
}

fn vault_error(error: VaultError) -> LockError {
    match error {
        VaultError::WrongPassword {
            attempts,
            retry_after,
        } => LockError::WrongPassword {
            failed_attempts: attempts,
            retry_after,
        },
        VaultError::RetryLater(retry_after) => LockError::RetryLater { retry_after },
        other => LockError::Other(other.to_string()),
    }
}

fn biometric_error(error: biometric::Error) -> LockError {
    match error {
        biometric::Error::Cancelled => LockError::BiometricCancelled,
        biometric::Error::Platform(text) => {
            tracing::warn!(error = %text, "the biometric check failed");
            LockError::BiometricUnavailable
        }
        _ => LockError::BiometricUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use nimbo_auth::{AuthSettings, ClientCredentials, Endpoints, MemoryStore};
    use nimbo_cache::CacheDb;

    use super::*;

    const SERVICE: &str = "nimbo-test";
    const EMAIL: &str = "ana@example.com";
    const PASSWORD: &str = "correct horse battery";

    struct Harness {
        _root: tempfile::TempDir,
        dirs: AppDirs,
        keychain: Arc<MemoryStore>,
        service: VaultLockService,
        account: AccountId,
    }

    impl Harness {
        /// One signed-in account with a plain cache holding a known row and a
        /// refresh token in the (in-memory) keychain.
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let dirs = AppDirs::from_roots(
                root.path().join("config"),
                root.path().join("data"),
                root.path().join("cache"),
                root.path().join("downloads"),
            );
            dirs.ensure().unwrap();
            let account = AccountId::new("acc-1");
            let accounts_path = dirs.config_dir().join("accounts.toml");
            std::fs::write(
                &accounts_path,
                format!(
                    "active = \"acc-1\"\n\n[[accounts]]\nid = \"acc-1\"\nemail = \"{EMAIL}\"\nname = \"Ana\"\norder = 0\n"
                ),
            )
            .unwrap();
            let keychain = Arc::new(MemoryStore::new());
            keychain.set(SERVICE, EMAIL, "refresh-token").unwrap();
            let shared: Arc<dyn SecretStore> = keychain.clone();
            let secrets = Arc::new(Secrets::new(shared));
            let auth = AuthManager::new(
                AuthSettings {
                    service: SERVICE.into(),
                    accounts_path,
                    credentials: ClientCredentials {
                        client_id: "id".into(),
                        client_secret: "secret".into(),
                    },
                    endpoints: Endpoints::default(),
                    expiry_margin: Duration::from_secs(60),
                },
                reqwest::Client::new(),
                secrets.clone(),
            )
            .unwrap();
            let cache = dirs.account_dir(account.as_str()).join(CACHE_FILE);
            let db = CacheDb::open(&cache).unwrap();
            drop(db);
            let service =
                VaultLockService::new(dirs.clone(), SERVICE.into(), auth, secrets, "Unlock".into());
            Self {
                _root: root,
                dirs,
                keychain,
                service,
                account,
            }
        }

        fn cache(&self) -> PathBuf {
            self.dirs
                .account_dir(self.account.as_str())
                .join(CACHE_FILE)
        }

        fn stored_token(&self) -> String {
            self.keychain.get(SERVICE, EMAIL).unwrap().unwrap()
        }

        async fn status(&self) -> LockStatus {
            self.service.status(&self.account).await.unwrap()
        }

        async fn enable(&self) {
            let sink: ProgressSink = Arc::new(|_| {});
            self.service
                .enable(&self.account, &Password::new(PASSWORD), false, sink)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn enabling_encrypts_the_cache_and_seals_the_token() {
        let harness = Harness::new();
        assert_eq!(harness.status().await, LockStatus::Disabled);
        harness.enable().await;

        assert_eq!(DbFormat::of(&harness.cache()).unwrap(), DbFormat::Encrypted);
        assert!(harness.stored_token().starts_with("nimbo-sealed:"));
        assert!(!harness.stored_token().contains("refresh-token"));
        assert_eq!(
            harness.status().await,
            LockStatus::Unlocked {
                biometric_enabled: false
            }
        );
        let key = harness.service.key(&harness.account).unwrap();
        CacheDb::open_with_key(&harness.cache(), Some(&key)).unwrap();
        assert!(CacheDb::open(&harness.cache()).is_err());
    }

    #[tokio::test]
    async fn a_strict_lock_forgets_the_key_until_the_password_is_given() {
        let harness = Harness::new();
        harness.enable().await;
        harness.service.lock(&harness.account, true).await.unwrap();

        assert!(harness.service.key(&harness.account).is_none());
        assert!(matches!(
            harness.status().await,
            LockStatus::Locked {
                failed_attempts: 0,
                ..
            }
        ));
        let wrong = harness
            .service
            .unlock_with_password(&harness.account, &Password::new("nope"))
            .await;
        assert!(matches!(
            wrong,
            Err(LockError::WrongPassword {
                failed_attempts: 1,
                ..
            })
        ));
        assert!(matches!(
            harness.status().await,
            LockStatus::Locked {
                failed_attempts: 1,
                ..
            }
        ));

        harness
            .service
            .unlock_with_password(&harness.account, &Password::new(PASSWORD))
            .await
            .unwrap();
        let key = harness.service.key(&harness.account).unwrap();
        CacheDb::open_with_key(&harness.cache(), Some(&key)).unwrap();
    }

    #[tokio::test]
    async fn a_convenience_lock_keeps_the_key_but_reports_locked() {
        let harness = Harness::new();
        harness.enable().await;
        harness.service.lock(&harness.account, false).await.unwrap();

        assert!(harness.service.key(&harness.account).is_some());
        assert!(matches!(harness.status().await, LockStatus::Locked { .. }));
    }

    #[tokio::test]
    async fn disabling_restores_a_plain_cache_and_token() {
        let harness = Harness::new();
        harness.enable().await;
        let sink: ProgressSink = Arc::new(|_| {});
        harness
            .service
            .disable(&harness.account, &Password::new(PASSWORD), sink)
            .await
            .unwrap();

        assert_eq!(harness.status().await, LockStatus::Disabled);
        assert_eq!(DbFormat::of(&harness.cache()).unwrap(), DbFormat::Plain);
        assert_eq!(harness.stored_token(), "refresh-token");
        assert!(harness.service.key(&harness.account).is_none());
        CacheDb::open(&harness.cache()).unwrap();
    }

    #[tokio::test]
    async fn changing_the_password_requires_the_current_one() {
        let harness = Harness::new();
        harness.enable().await;
        let refused = harness
            .service
            .change_password(
                &harness.account,
                &Password::new("nope"),
                &Password::new("new password"),
            )
            .await;
        assert!(matches!(refused, Err(LockError::WrongPassword { .. })));
        harness
            .service
            .change_password(
                &harness.account,
                &Password::new(PASSWORD),
                &Password::new("new password"),
            )
            .await
            .unwrap();

        harness.service.lock(&harness.account, true).await.unwrap();
        harness
            .service
            .unlock_with_password(&harness.account, &Password::new("new password"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_reset_wipes_the_local_data() {
        let harness = Harness::new();
        harness.enable().await;
        harness.service.lock(&harness.account, true).await.unwrap();
        harness.service.reset(&harness.account).await.unwrap();

        assert_eq!(harness.status().await, LockStatus::Disabled);
        assert_eq!(DbFormat::of(&harness.cache()).unwrap(), DbFormat::Missing);
        assert!(harness.service.key(&harness.account).is_none());
    }
}
