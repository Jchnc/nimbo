/// Google OAuth endpoints; overridable so tests can target a mock server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Authorization (consent) page.
    pub auth_url: String,
    /// Token exchange and refresh endpoint.
    pub token_url: String,
    /// OpenID Connect user profile endpoint.
    pub userinfo_url: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            userinfo_url: "https://openidconnect.googleapis.com/v1/userinfo".into(),
        }
    }
}
