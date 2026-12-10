//! OAuth 2.0 PKCE sign-in with a loopback redirect, OS keychain token storage and
//! multi-account management.
//!
//! [`AuthManager`] is the entry point. Resolve [`ClientCredentials`] first; when that
//! reports [`AuthError::MissingCredentials`] the UI should explain how to configure them.

mod accounts;
mod client;
mod credentials;
mod endpoints;
mod error;
mod flow;
mod loopback;
mod manager;
mod pkce;
mod sealed_store;
mod secret_store;
mod token;

pub use accounts::Account;
pub use credentials::ClientCredentials;
pub use endpoints::Endpoints;
pub use error::{AuthError, Result};
pub use manager::{AccountStatus, AuthManager, AuthSettings};
pub use sealed_store::SealedStore;
pub use secret_store::{KeyringStore, MemoryStore, SecretStore};
pub use token::AccessToken;
pub use tokio_util::sync::CancellationToken;
