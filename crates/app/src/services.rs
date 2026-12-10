//! Long-lived services shared by the whole app: the tokio runtime that does
//! all network and keychain work, the HTTP client and the account manager.
//!
//! GPUI's executor is not a tokio runtime, so async work that needs one runs
//! on [`Services::spawn`] and its result is awaited from the UI side through
//! a oneshot channel.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui_kit::Global;
use nimbo_auth::{
    AuthManager, AuthSettings, ClientCredentials, Endpoints, KeyringStore, SecretStore,
};

use crate::lock::vault_service::{Secrets, VaultLockService};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::oneshot;

use crate::theme::Env;

pub struct Services {
    // Kept alive for the lifetime of the app; dropping it stops the workers.
    _runtime: Runtime,
    handle: Handle,
    http: reqwest::Client,
    auth: Option<AuthManager>,
    /// App Lock over the key vault; present whenever real accounts are.
    lock: Option<Arc<VaultLockService>>,
    /// Delay before every job, for looking at loading states.
    #[cfg(debug_assertions)]
    latency: Option<Duration>,
}

impl Global for Services {}

impl Services {
    pub fn new(env: &Env) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(env.config.runtime.worker_threads as usize)
            .thread_name("nimbo-io")
            .enable_all()
            .build()
            .context("could not start the async runtime")?;
        let user_agent = format!("{}/{}", env.meta.name, env!("CARGO_PKG_VERSION"));
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .build()
            .context("could not create the HTTP client")?;
        let (auth, lock) = match ClientCredentials::resolve(&env.config.oauth) {
            Ok(credentials) => {
                let settings = AuthSettings {
                    service: env.meta.id.clone(),
                    accounts_path: env.dirs.config_dir().join("accounts.toml"),
                    credentials,
                    endpoints: Endpoints::default(),
                    expiry_margin: Duration::from_secs(env.config.auth.token_expiry_margin_s),
                };
                // Tokens of protected accounts are sealed with their keys; the
                // lock service registers a key when its account is unlocked.
                let keychain: Arc<dyn SecretStore> = Arc::new(KeyringStore);
                let secrets = Arc::new(Secrets::new(keychain));
                let manager = AuthManager::new(settings, http.clone(), secrets.clone())
                    .context("could not load the account list")?;
                let lock = VaultLockService::new(
                    env.dirs.clone(),
                    env.meta.id.clone(),
                    manager.clone(),
                    secrets,
                    env.t("lock.biometric_reason"),
                );
                (Some(manager), Some(Arc::new(lock)))
            }
            Err(error) => {
                tracing::warn!(%error, "OAuth credentials are not configured");
                (None, None)
            }
        };
        Ok(Self {
            handle: runtime.handle().clone(),
            _runtime: runtime,
            http,
            auth,
            lock,
            #[cfg(debug_assertions)]
            latency: crate::dev_fixture::latency(),
        })
    }

    /// The account manager; `None` when no OAuth credentials are configured.
    pub fn auth(&self) -> Option<&AuthManager> {
        self.auth.as_ref()
    }

    /// App Lock for real accounts; `None` when no OAuth credentials are
    /// configured.
    pub fn lock(&self) -> Option<&Arc<VaultLockService>> {
        self.lock.as_ref()
    }

    /// A handle to the runtime, for blocking code on its own thread (such as
    /// the native drag) that must call into async APIs.
    pub fn handle(&self) -> Handle {
        self.handle.clone()
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Runs `future` on the runtime; the receiver yields its output and can be
    /// awaited from any executor.
    pub fn spawn<T, F>(&self, future: F) -> oneshot::Receiver<T>
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        #[cfg(debug_assertions)]
        let latency = self.latency;
        self.handle.spawn(async move {
            #[cfg(debug_assertions)]
            if let Some(latency) = latency {
                tokio::time::sleep(latency).await;
            }
            // The receiver is gone when the window closed; nothing to report.
            let _ = tx.send(future.await);
        });
        rx
    }
}
