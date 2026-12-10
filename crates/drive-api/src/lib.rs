//! Google Drive v3 HTTP client with retries and exponential backoff.
//!
//! [`DriveClient`] wraps one shared HTTP client, authenticates through an
//! injected [`TokenProvider`] and retries transient failures according to a
//! [`RetryPolicy`]. Resource methods live in [`api`]; response types are in
//! [`model`].

mod auth;
mod client;
mod endpoints;
mod error;
mod query;
mod request;
mod retry;
mod search;

pub mod api;
pub mod model;

pub use api::changes::ChangeSet;
pub use api::files::{FileUpdate, ListParams, ListScope};
pub use auth::{TokenError, TokenFuture, TokenProvider};
pub use client::{ClientConfig, DriveClient};
pub use endpoints::Endpoints;
pub use error::DriveError;
pub use model::{NewPermission, Role};
pub use query::{Query, escape_literal};
pub use retry::{Jitter, RandomJitter, RetryPolicy, Sleeper, TokioSleeper};
pub use search::SearchSpec;
