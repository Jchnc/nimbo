//! Error type of the Drive client.

use std::time::Duration;

use crate::TokenError;

/// Failure of a Drive API call.
#[derive(Debug, thiserror::Error)]
pub enum DriveError {
    /// The token provider could not supply an access token.
    #[error("could not obtain an access token: {0}")]
    Token(#[from] TokenError),
    /// The API rejected the token even after it was refreshed.
    #[error("the access token was rejected after a refresh")]
    Unauthorized,
    /// The file, drive or permission does not exist or is not visible.
    #[error("not found: {message}")]
    NotFound { message: String },
    /// Google kept throttling the request until the retry budget ran out.
    #[error("rate limited after {attempts} attempts")]
    RateLimited {
        attempts: u32,
        /// Last `Retry-After` hint received, if any.
        retry_after: Option<Duration>,
    },
    /// The API answered with an error status that is not retried (or whose
    /// retries were exhausted).
    #[error("Drive API returned {status}: {message}")]
    Http {
        status: u16,
        /// Google's machine-readable reason, e.g. `forbidden`.
        reason: Option<String>,
        message: String,
    },
    /// The request could not be completed at the transport level.
    #[error("network error: {0}")]
    Network(#[source] reqwest::Error),
    /// The response body did not have the expected shape.
    #[error("invalid response: {0}")]
    Decode(#[source] serde_json::Error),
    /// The response was well-formed but lacked a required value.
    #[error("unexpected response: missing {0}")]
    MissingField(&'static str),
    /// An endpoint base URL could not be parsed.
    #[error("invalid endpoint URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
    /// The underlying HTTP client could not be constructed.
    #[error("failed to build the HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),
}

impl DriveError {
    /// Google's machine-readable reason for an [`Http`](Self::Http) error.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Http { reason, .. } => reason.as_deref(),
            _ => None,
        }
    }
}
