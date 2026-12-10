use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nimbo_core::AccountId;
use tokio_util::sync::CancellationToken;

use crate::accounts::{Account, AccountList};
use crate::client::OAuthClient;
use crate::credentials::ClientCredentials;
use crate::endpoints::Endpoints;
use crate::error::{AuthError, Result};
use crate::flow;
use crate::secret_store::SecretStore;
use crate::token::AccessToken;

/// Whether an account can currently obtain access tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountStatus {
    /// No problem has been observed.
    Ready,
    /// Google rejected the refresh token; the user must sign in again.
    SessionExpired,
}

/// Configuration of an [`AuthManager`].
#[derive(Debug, Clone)]
pub struct AuthSettings {
    /// Keychain service name (the application id).
    pub service: String,
    /// Location of `accounts.toml`.
    pub accounts_path: PathBuf,
    pub credentials: ClientCredentials,
    pub endpoints: Endpoints,
    /// Access tokens closer than this to expiry are refreshed before use.
    pub expiry_margin: Duration,
}

/// Signs accounts in and out and hands out fresh access tokens.
///
/// Cloning is cheap; all clones share the same state.
#[derive(Debug, Clone)]
pub struct AuthManager {
    inner: Arc<Inner>,
}

type TokenSlot = Arc<tokio::sync::Mutex<Option<AccessToken>>>;

#[derive(Debug)]
struct Inner {
    service: String,
    accounts_path: PathBuf,
    expiry_margin: Duration,
    client: OAuthClient,
    secrets: Arc<dyn SecretStore>,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    list: AccountList,
    expired: HashSet<AccountId>,
    /// One slot per account; holding its lock serializes refreshes.
    slots: HashMap<AccountId, TokenSlot>,
}

impl AuthManager {
    /// Creates a manager and loads the account list from disk.
    ///
    /// `http` is the application's shared HTTP client.
    ///
    /// # Errors
    /// [`AuthError::Storage`] when `accounts.toml` exists but cannot be read.
    pub fn new(
        settings: AuthSettings,
        http: reqwest::Client,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self> {
        let list = AccountList::load(&settings.accounts_path)?;
        Ok(Self {
            inner: Arc::new(Inner {
                service: settings.service,
                accounts_path: settings.accounts_path,
                expiry_margin: settings.expiry_margin,
                client: OAuthClient::new(http, settings.endpoints, settings.credentials),
                secrets,
                state: Mutex::new(State {
                    list,
                    expired: HashSet::new(),
                    slots: HashMap::new(),
                }),
            }),
        })
    }

    /// Signed-in accounts in display order.
    pub fn accounts(&self) -> Vec<Account> {
        self.state().list.sorted()
    }

    /// The account the UI is currently showing, if any.
    pub fn active(&self) -> Option<AccountId> {
        self.state().list.active.clone()
    }

    /// Whether the account can currently obtain tokens.
    pub fn status(&self, id: &AccountId) -> AccountStatus {
        if self.state().expired.contains(id) {
            AccountStatus::SessionExpired
        } else {
            AccountStatus::Ready
        }
    }

    /// Makes `id` the active account.
    ///
    /// # Errors
    /// [`AuthError::UnknownAccount`] or [`AuthError::Storage`].
    pub fn set_active(&self, id: &AccountId) -> Result<()> {
        let mut state = self.state();
        if state.list.get(id).is_none() {
            return Err(AuthError::UnknownAccount(id.clone()));
        }
        state.list.active = Some(id.clone());
        state.list.save(&self.inner.accounts_path)
    }

    /// Runs the browser sign-in and stores the resulting account.
    ///
    /// `open_browser` receives the consent URL (for example
    /// `nimbo_platform::open_url`); the user's account becomes active. Signing in
    /// again with an account already in the list replaces its stored token and clears
    /// its expired status. The wait for the browser ends with
    /// [`AuthError::Cancelled`] when `cancel` fires and [`AuthError::TimedOut`] after
    /// `timeout`.
    pub async fn sign_in<F, E>(
        &self,
        open_browser: F,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Account>
    where
        F: FnOnce(&str) -> Result<(), E>,
        E: Display,
    {
        let client = &self.inner.client;
        let grant = flow::authorize(
            client.endpoints(),
            client.credentials(),
            open_browser,
            timeout,
            cancel,
        )
        .await?;
        let tokens = client
            .exchange_code(&grant.code, &grant.verifier, &grant.redirect_uri)
            .await?;
        let refresh_token = tokens.refresh_token.clone().ok_or_else(|| {
            AuthError::InvalidResponse("the token response has no refresh token".into())
        })?;
        let profile = client.user_info(&tokens.access_token).await?;
        let account = Account {
            id: AccountId::new(profile.sub),
            name: profile.name.unwrap_or_else(|| profile.email.clone()),
            email: profile.email,
            avatar_url: profile.picture,
            order: 0,
        };

        self.keychain_set(&account.email, &refresh_token).await?;
        let (account, previous_email, slot) = {
            let mut state = self.state();
            let previous_email = state.list.upsert(account.clone());
            state.list.save(&self.inner.accounts_path)?;
            state.expired.remove(&account.id);
            let slot = state.slots.entry(account.id.clone()).or_default().clone();
            let stored = state.list.get(&account.id).cloned().unwrap_or(account);
            (stored, previous_email, slot)
        };
        *slot.lock().await = Some(tokens.access_token());
        if let Some(previous) = previous_email {
            self.keychain_delete(&previous).await?;
        }
        Ok(account)
    }

    /// Removes the account and its stored token; another account becomes active.
    ///
    /// # Errors
    /// [`AuthError::UnknownAccount`], [`AuthError::Keychain`] or [`AuthError::Storage`].
    pub async fn sign_out(&self, id: &AccountId) -> Result<()> {
        let email = self.account(id)?.email;
        self.keychain_delete(&email).await?;
        let mut state = self.state();
        state.list.remove(id);
        state.expired.remove(id);
        state.slots.remove(id);
        state.list.save(&self.inner.accounts_path)
    }

    /// Returns a valid access token for the account, refreshing it when needed.
    ///
    /// Concurrent callers for one account share a single refresh.
    ///
    /// # Errors
    /// [`AuthError::SessionExpired`] when Google rejects the refresh token (the
    /// account is then marked [`AccountStatus::SessionExpired`]) or no token is stored.
    pub async fn access_token(&self, id: &AccountId) -> Result<AccessToken> {
        let account = self.account(id)?;
        let slot = self.slot(id);
        let mut cached = slot.lock().await;
        if let Some(token) = cached
            .as_ref()
            .filter(|t| t.is_fresh(self.inner.expiry_margin))
        {
            return Ok(token.clone());
        }
        if self.status(id) == AccountStatus::SessionExpired {
            return Err(expired(id));
        }
        let Some(refresh_token) = self.keychain_get(&account.email).await? else {
            return Err(self.mark_expired(id));
        };
        let tokens = match self.inner.client.refresh(&refresh_token).await {
            Ok(tokens) => tokens,
            Err(AuthError::TokenEndpoint { code, .. }) if code == "invalid_grant" => {
                *cached = None;
                return Err(self.mark_expired(id));
            }
            Err(error) => return Err(error),
        };
        if let Some(rotated) = &tokens.refresh_token {
            self.keychain_set(&account.email, rotated).await?;
        }
        let token = tokens.access_token();
        *cached = Some(token.clone());
        Ok(token)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn account(&self, id: &AccountId) -> Result<Account> {
        self.state()
            .list
            .get(id)
            .cloned()
            .ok_or_else(|| AuthError::UnknownAccount(id.clone()))
    }

    fn slot(&self, id: &AccountId) -> TokenSlot {
        self.state().slots.entry(id.clone()).or_default().clone()
    }

    fn mark_expired(&self, id: &AccountId) -> AuthError {
        self.state().expired.insert(id.clone());
        expired(id)
    }

    async fn keychain_get(&self, email: &str) -> Result<Option<String>> {
        let user = email.to_owned();
        self.keychain(move |store, service| store.get(service, &user))
            .await
    }

    async fn keychain_set(&self, email: &str, secret: &str) -> Result<()> {
        let (user, secret) = (email.to_owned(), secret.to_owned());
        self.keychain(move |store, service| store.set(service, &user, &secret))
            .await
    }

    async fn keychain_delete(&self, email: &str) -> Result<()> {
        let user = email.to_owned();
        self.keychain(move |store, service| store.delete(service, &user))
            .await
    }

    /// Runs a blocking keychain operation off the async executor.
    async fn keychain<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&dyn SecretStore, &str) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || operation(inner.secrets.as_ref(), &inner.service))
            .await
            .map_err(|error| AuthError::Keychain(error.to_string()))?
    }
}

fn expired(id: &AccountId) -> AuthError {
    AuthError::SessionExpired {
        account: id.clone(),
    }
}
