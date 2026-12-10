//! The browser half of sign-in: authorization URL, loopback redirect, cancellation.

use std::fmt::Display;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use url::Url;

use crate::credentials::ClientCredentials;
use crate::endpoints::Endpoints;
use crate::error::{AuthError, Result};
use crate::loopback::Loopback;
use crate::pkce::{Pkce, random_token};

/// Scopes requested at sign-in: full Drive access plus the OpenID profile.
const SCOPES: &str = "https://www.googleapis.com/auth/drive openid email profile";

/// Everything needed to exchange an authorization code for tokens.
#[derive(Debug)]
pub(crate) struct Grant {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
}

/// Opens the consent page in the browser and waits for the redirect.
pub(crate) async fn authorize<F, E>(
    endpoints: &Endpoints,
    credentials: &ClientCredentials,
    open_browser: F,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<Grant>
where
    F: FnOnce(&str) -> Result<(), E>,
    E: Display,
{
    let pkce = Pkce::generate();
    let state = random_token();
    let server = Loopback::bind().await?;
    let redirect_uri = server.redirect_uri();
    let url = authorization_url(endpoints, credentials, &redirect_uri, &pkce, &state)?;

    open_browser(url.as_str()).map_err(|error| AuthError::Browser(error.to_string()))?;

    let code = tokio::select! {
        () = cancel.cancelled() => return Err(AuthError::Cancelled),
        () = tokio::time::sleep(timeout) => return Err(AuthError::TimedOut),
        code = server.wait_for_code(&state) => code?,
    };
    Ok(Grant {
        code,
        verifier: pkce.verifier,
        redirect_uri,
    })
}

fn authorization_url(
    endpoints: &Endpoints,
    credentials: &ClientCredentials,
    redirect_uri: &str,
    pkce: &Pkce,
    state: &str,
) -> Result<Url> {
    let mut url = Url::parse(&endpoints.auth_url)?;
    url.query_pairs_mut()
        .append_pair("client_id", &credentials.client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPES)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials() -> ClientCredentials {
        ClientCredentials {
            client_id: "client-1".into(),
            client_secret: "secret".into(),
        }
    }

    #[test]
    fn authorization_url_has_required_parameters() {
        let pkce = Pkce::generate();
        let url = authorization_url(
            &Endpoints::default(),
            &credentials(),
            "http://127.0.0.1:5555",
            &pkce,
            "st",
        )
        .unwrap();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        let expect = |key: &str, value: &str| assert_eq!(query[key], value, "{key}");
        expect("client_id", "client-1");
        expect("redirect_uri", "http://127.0.0.1:5555");
        expect("response_type", "code");
        expect("scope", SCOPES);
        expect("code_challenge", &pkce.challenge);
        expect("code_challenge_method", "S256");
        expect("state", "st");
        expect("access_type", "offline");
        expect("prompt", "consent");
        assert!(!url.as_str().contains("secret"));
        assert!(!url.as_str().contains(&pkce.verifier));
    }

    #[tokio::test]
    async fn cancellation_and_timeout_end_the_wait() {
        let endpoints = Endpoints::default();
        let open = |_: &str| Ok::<(), String>(());

        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = authorize(
            &endpoints,
            &credentials(),
            open,
            Duration::from_secs(30),
            &cancel,
        )
        .await;
        assert!(matches!(result, Err(AuthError::Cancelled)));

        let result = authorize(
            &endpoints,
            &credentials(),
            open,
            Duration::from_millis(20),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(result, Err(AuthError::TimedOut)));
    }

    #[tokio::test]
    async fn browser_failure_is_reported() {
        let result = authorize(
            &Endpoints::default(),
            &credentials(),
            |_: &str| Err::<(), _>("no browser"),
            Duration::from_secs(1),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(result, Err(AuthError::Browser(m)) if m == "no browser"));
    }
}
