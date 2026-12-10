use nimbo_core::AccountId;

/// Errors raised by authentication and account management.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// No OAuth client credentials are configured.
    #[error("OAuth client credentials are missing")]
    MissingCredentials,
    /// The user cancelled the sign-in.
    #[error("sign-in was cancelled")]
    Cancelled,
    /// The browser redirect did not arrive in time.
    #[error("sign-in timed out")]
    TimedOut,
    /// The redirect carried a `state` that does not belong to this sign-in.
    #[error("the authorization response did not match the sign-in request")]
    StateMismatch,
    /// The user declined the consent screen.
    #[error("access was denied on the consent screen")]
    AccessDenied,
    /// The authorization server reported another error on the redirect.
    #[error("authorization failed: {0}")]
    AuthorizationFailed(String),
    /// The refresh token was revoked or expired; the user must sign in again.
    #[error("the session of account {account} has expired")]
    SessionExpired { account: AccountId },
    /// No account with this identifier exists.
    #[error("unknown account {0}")]
    UnknownAccount(AccountId),
    /// The system browser could not be opened.
    #[error("could not open the browser: {0}")]
    Browser(String),
    /// The loopback redirect listener failed.
    #[error("loopback listener failed")]
    Loopback(#[source] std::io::Error),
    /// A request to Google failed or returned an unreadable body.
    #[error("request to Google failed")]
    Http(#[from] reqwest::Error),
    /// The token endpoint rejected a request.
    #[error("token endpoint error {code}: {description}")]
    TokenEndpoint { code: String, description: String },
    /// Google returned a response that lacks required data.
    #[error("unexpected response: {0}")]
    InvalidResponse(String),
    /// An endpoint URL could not be parsed.
    #[error("invalid endpoint URL")]
    InvalidEndpoint(#[from] url::ParseError),
    /// The account is locked: its secret is sealed and no key is available.
    #[error("the account is locked")]
    Locked,
    /// The OS keychain failed.
    #[error("keychain error: {0}")]
    Keychain(String),
    /// The account list could not be read or written.
    #[error("account storage error: {0}")]
    Storage(String),
}

/// Result alias for authentication operations.
pub type Result<T, E = AuthError> = std::result::Result<T, E>;
