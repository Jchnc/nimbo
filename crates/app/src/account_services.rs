//! Everything that serves one signed-in account: its metadata cache, the
//! Drive client, the background sync and the transfer queue.
//!
//! [`AccountServices::open`] builds them on the services runtime when an
//! account becomes active. The UI reads them through the [`ActiveAccount`]
//! global; replacing or removing that global is what tears an account down.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Global;
use nimbo_auth::{AuthError, AuthManager};
use nimbo_cache::{CacheDb, SyncConfig, SyncEngine, SyncError, SyncEvent};
use nimbo_config::Config;
use nimbo_core::{AccountId, FileId};
use nimbo_drive_api::model::StorageQuota;
use nimbo_drive_api::{
    ClientConfig, DriveClient, DriveError, TokenError, TokenFuture, TokenProvider,
};
use nimbo_transfer::{ManagerConfig, TransferManager};
use nimbo_vault::AccountKey;
use tokio::sync::{broadcast, mpsc};

/// What [`AccountServices::open`] needs; everything is owned so the call can
/// move to the runtime.
#[derive(Debug)]
pub struct OpenParams {
    pub account: AccountId,
    /// `<data_dir>/accounts/<id>/cache.db`.
    pub cache_path: PathBuf,
    /// Key of an account protected by App Lock, which opens its encrypted
    /// cache; `None` for a plain one.
    pub key: Option<AccountKey>,
    pub config: Config,
    /// `User-Agent` of every request, `<app>/<version>`.
    pub user_agent: String,
    pub source: Source,
}

/// Where an account's data and credentials come from.
pub enum Source {
    /// A real account: tokens from the auth manager, sync against Drive.
    /// `expired` receives the account whenever Google rejects its session.
    Live {
        auth: AuthManager,
        expired: mpsc::UnboundedSender<AccountId>,
    },
    /// An existing cache database used as is: nothing is synced and every
    /// request fails to authenticate. For development only.
    #[cfg(debug_assertions)]
    Fixture { quota: Option<StorageQuota> },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Live { .. } => f.write_str("Live"),
            #[cfg(debug_assertions)]
            Self::Fixture { .. } => f.write_str("Fixture"),
        }
    }
}

/// The services of one account. Cheap to share through an [`Arc`]; the sync
/// task stops once the last holder drops it.
#[derive(Debug)]
pub struct AccountServices {
    id: AccountId,
    db: CacheDb,
    client: DriveClient,
    sync: Option<SyncEngine>,
    transfers: TransferManager,
    fixed_quota: Option<StorageQuota>,
}

/// The account whose content is on screen.
///
/// Set while an account is active and removed when none is, so
/// `cx.try_global::<ActiveAccount>()` tells whether Drive services exist.
/// Read [`AccountServices::transfers`] from it to enqueue or control
/// transfers. Switching accounts replaces the value.
#[derive(Debug, Clone)]
pub struct ActiveAccount {
    pub services: Arc<AccountServices>,
}

impl Global for ActiveAccount {}

/// Why an account's services could not be started.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("could not open the cache: {0}")]
    Cache(#[from] nimbo_cache::CacheError),
    #[error("could not create the Drive client: {0}")]
    Client(#[from] DriveError),
}

impl AccountServices {
    /// Opens the cache, creates the client, starts syncing and restores the
    /// transfers of the previous run. Must run on the services runtime.
    pub async fn open(params: OpenParams) -> Result<Self, OpenError> {
        let OpenParams {
            account,
            cache_path,
            key,
            config,
            user_agent,
            source,
        } = params;
        let db = {
            let path = cache_path;
            tokio::task::spawn_blocking(move || CacheDb::open_with_key(&path, key.as_ref()))
                .await
                .map_err(nimbo_cache::CacheError::from)??
        };
        let tokens: Arc<dyn TokenProvider> = match &source {
            Source::Live { auth, expired } => Arc::new(AuthTokens {
                auth: auth.clone(),
                account: account.clone(),
                expired: expired.clone(),
            }),
            #[cfg(debug_assertions)]
            Source::Fixture { .. } => Arc::new(NoTokens),
        };

        let client_config = ClientConfig::new(user_agent, &config.sync, &config.transfers);
        // Listings and sync get a request timeout; a transfer can legitimately
        // keep one request open for as long as a chunk takes, so its client has none.
        let client = DriveClient::new(
            ClientConfig {
                timeout: Some(Duration::from_secs(config.sync.request_timeout_s)),
                ..client_config.clone()
            },
            tokens.clone(),
        )?;
        let transfer_client = DriveClient::new(client_config, tokens)?;

        let (sync, fixed_quota) = match source {
            Source::Live { .. } => (
                Some(SyncEngine::start(
                    client.clone(),
                    db.clone(),
                    SyncConfig::from(&config.sync),
                )),
                None,
            ),
            #[cfg(debug_assertions)]
            Source::Fixture { quota } => (None, quota),
        };

        let transfers = TransferManager::new(
            transfer_client,
            Arc::new(db.clone()),
            ManagerConfig::from_config(
                &config.transfers,
                &config.export,
                Duration::from_millis(config.transfers.progress_interval_ms),
            ),
        );
        if let Err(error) = transfers.restore().await {
            tracing::warn!(%error, "could not restore the saved transfers");
        }
        Ok(Self {
            id: account,
            db,
            client,
            sync,
            transfers,
            fixed_quota,
        })
    }

    pub fn id(&self) -> &AccountId {
        &self.id
    }

    /// Whether the account is kept in sync with Drive.
    pub fn is_synced(&self) -> bool {
        self.sync.is_some()
    }

    pub fn db(&self) -> &CacheDb {
        &self.db
    }

    /// The client for listings; it has a request timeout.
    pub fn client(&self) -> &DriveClient {
        &self.client
    }

    /// The account's transfer queue.
    pub fn transfers(&self) -> &TransferManager {
        &self.transfers
    }

    /// Subscribes to sync events; `None` when the account is not synced.
    pub fn sync_events(&self) -> Option<broadcast::Receiver<SyncEvent>> {
        self.sync.as_ref().map(SyncEngine::subscribe)
    }

    /// Asks the sync engine to poll for changes now.
    pub fn sync_now(&self) {
        if let Some(sync) = &self.sync {
            sync.sync_now();
        }
    }

    /// Lists `folder` from Drive into the cache. A no-op without sync.
    pub async fn fetch_folder_now(&self, folder: &FileId) -> Result<(), SyncError> {
        match &self.sync {
            Some(sync) => sync.fetch_folder_now(folder).await,
            None => Ok(()),
        }
    }

    /// The latest storage quota.
    pub fn quota(&self) -> Option<StorageQuota> {
        match &self.sync {
            Some(sync) => sync.quota(),
            None => self.fixed_quota.clone(),
        }
    }
}

/// Adapts the auth manager to what the Drive client asks tokens from, and
/// reports a rejected session so the UI can ask the user to sign in again.
struct AuthTokens {
    auth: AuthManager,
    account: AccountId,
    expired: mpsc::UnboundedSender<AccountId>,
}

impl TokenProvider for AuthTokens {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async move {
            match self.auth.access_token(&self.account).await {
                Ok(token) => Ok(token.secret().to_owned()),
                Err(error) => {
                    if matches!(error, AuthError::SessionExpired { .. }) {
                        // The UI is gone when the window closed; nothing to tell.
                        let _ = self.expired.send(self.account.clone());
                    }
                    Err(TokenError::new(error))
                }
            }
        })
    }

    /// The auth manager has no way to drop a cached token before it expires,
    /// so a token Google rejected early is only replaced at its expiry.
    fn invalidate(&self) {}
}

/// Tokens for fixture accounts, which never reach Drive.
#[cfg(debug_assertions)]
struct NoTokens;

#[cfg(debug_assertions)]
impl TokenProvider for NoTokens {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async { Err(TokenError::new("this account has no credentials (fixture)")) })
    }

    fn invalidate(&self) {}
}
