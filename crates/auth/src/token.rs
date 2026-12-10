use std::fmt;
use std::time::{Duration, Instant};

use serde::Deserialize;

/// A short-lived OAuth access token; its [`Debug`] output is redacted.
#[derive(Clone)]
pub struct AccessToken {
    secret: String,
    expires_at: Instant,
}

impl AccessToken {
    pub(crate) fn new(secret: String, lifetime: Duration) -> Self {
        Self {
            secret,
            expires_at: Instant::now() + lifetime,
        }
    }

    /// The token value, for an `Authorization: Bearer` header.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// When Google will stop accepting the token.
    pub fn expires_at(&self) -> Instant {
        self.expires_at
    }

    /// Whether the token is still usable for at least `margin`.
    pub(crate) fn is_fresh(&self, margin: Duration) -> bool {
        Instant::now() + margin < self.expires_at
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessToken")
            .field("secret", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Successful reply of the token endpoint.
#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    pub access_token: String,
    /// Lifetime of the access token in seconds.
    pub expires_in: u64,
    /// Present on code exchange; present on refresh only if Google rotates it.
    pub refresh_token: Option<String>,
}

impl TokenResponse {
    pub fn access_token(&self) -> AccessToken {
        AccessToken::new(
            self.access_token.clone(),
            Duration::from_secs(self.expires_in),
        )
    }
}

impl fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenResponse")
            .field("expires_in", &self.expires_in)
            .finish_non_exhaustive()
    }
}

/// Error body of the token endpoint.
#[derive(Deserialize)]
pub(crate) struct TokenErrorBody {
    pub error: String,
    #[serde(default)]
    pub error_description: String,
}

/// Profile returned by the OpenID Connect userinfo endpoint.
#[derive(Debug, Deserialize)]
pub(crate) struct UserInfo {
    pub sub: String,
    pub email: String,
    pub name: Option<String>,
    pub picture: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_is_redacted() {
        let token = AccessToken::new("ya29.secret".into(), Duration::from_secs(60));
        assert!(!format!("{token:?}").contains("ya29"));
    }

    #[test]
    fn freshness_respects_margin() {
        let token = AccessToken::new("t".into(), Duration::from_secs(100));
        assert!(token.is_fresh(Duration::from_secs(10)));
        assert!(!token.is_fresh(Duration::from_secs(100)));
    }
}
