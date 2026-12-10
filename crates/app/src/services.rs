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
use nimbo_auth::{AuthManager, AuthSettings, ClientCredentials, Endpoints, KeyringStore};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::oneshot;

use crate::theme::Env;

pub struct Services {
    // Kept alive for the lifetime of the app; dropping it stops the workers.
    _runtime: Runtime,
    handle: Handle,
    http: reqwest::Client,
    auth: Option<AuthManager>,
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
        let auth = match ClientCredentials::resolve(&env.config.oauth) {
            Ok(credentials) => {
                let settings = AuthSettings {
                    service: env.meta.id.clone(),
                    accounts_path: env.dirs.config_dir().join("accounts.toml"),
                    credentials,
                    endpoints: Endpoints::default(),
                    expiry_margin: Duration::from_secs(env.config.auth.token_expiry_margin_s),
                };
                let manager = AuthManager::new(settings, http.clone(), Arc::new(KeyringStore))
                    .context("could not load the account list")?;
                Some(manager)
            }
            Err(error) => {
                tracing::warn!(%error, "OAuth credentials are not configured");
                None
            }
        };
        Ok(Self {
            handle: runtime.handle().clone(),
            _runtime: runtime,
            http,
            auth,
            #[cfg(debug_assertions)]
            latency: crate::dev_fixture::latency(),
        })
    }

    /// The account manager; `None` when no OAuth credentials are configured.
    pub fn auth(&self) -> Option<&AuthManager> {
        self.auth.as_ref()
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
