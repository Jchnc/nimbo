//! Authentication seam: the client asks a [`TokenProvider`] for access tokens.

use std::error::Error;

use futures::future::BoxFuture;

/// Future returned by [`TokenProvider::access_token`].
pub type TokenFuture<'a> = BoxFuture<'a, Result<String, TokenError>>;

/// Supplies OAuth access tokens to the client.
///
/// The application adapts its auth layer to this trait. Implementations are
/// expected to cache the token and refresh it when it nears expiry.
pub trait TokenProvider: Send + Sync {
    /// Returns a currently valid access token.
    fn access_token(&self) -> TokenFuture<'_>;

    /// Discards the cached token after the API rejected it with `401`, so the
    /// next [`access_token`](Self::access_token) call obtains a fresh one.
    fn invalidate(&self);
}

/// Failure to obtain an access token.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct TokenError(#[source] Box<dyn Error + Send + Sync>);

impl TokenError {
    /// Wraps the underlying error from the auth layer.
    pub fn new(source: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self(source.into())
    }
}
