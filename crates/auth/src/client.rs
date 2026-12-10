//! Requests to Google's token and userinfo endpoints.

use crate::credentials::ClientCredentials;
use crate::endpoints::Endpoints;
use crate::error::{AuthError, Result};
use crate::token::{TokenErrorBody, TokenResponse, UserInfo};

/// Thin client for the OAuth endpoints. Never logs request or response bodies.
#[derive(Debug, Clone)]
pub(crate) struct OAuthClient {
    http: reqwest::Client,
    endpoints: Endpoints,
    credentials: ClientCredentials,
}

impl OAuthClient {
    pub fn new(
        http: reqwest::Client,
        endpoints: Endpoints,
        credentials: ClientCredentials,
    ) -> Self {
        Self {
            http,
            endpoints,
            credentials,
        }
    }

    pub fn endpoints(&self) -> &Endpoints {
        &self.endpoints
    }

    pub fn credentials(&self) -> &ClientCredentials {
        &self.credentials
    }

    /// Exchanges an authorization code for tokens.
    pub async fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<TokenResponse> {
        self.token_request(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
        ])
        .await
    }

    /// Obtains a new access token from a refresh token.
    pub async fn refresh(&self, refresh_token: &str) -> Result<TokenResponse> {
        self.token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .await
    }

    /// Fetches the profile of the user owning `access_token`.
    pub async fn user_info(&self, access_token: &str) -> Result<UserInfo> {
        let response = self
            .http
            .get(&self.endpoints.userinfo_url)
            .bearer_auth(access_token)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(AuthError::InvalidResponse(format!(
                "userinfo endpoint returned {status}"
            )));
        }
        Ok(response.json().await?)
    }

    async fn token_request(&self, params: &[(&str, &str)]) -> Result<TokenResponse> {
        let credentials = [
            ("client_id", self.credentials.client_id.as_str()),
            ("client_secret", self.credentials.client_secret.as_str()),
        ];
        let response = self
            .http
            .post(&self.endpoints.token_url)
            .form(&[&credentials[..], params].concat())
            .send()
            .await?;
        let status = response.status();
        if status.is_success() {
            return Ok(response.json().await?);
        }
        match response.json::<TokenErrorBody>().await {
            Ok(body) => Err(AuthError::TokenEndpoint {
                code: body.error,
                description: body.error_description,
            }),
            Err(_) => Err(AuthError::InvalidResponse(format!(
                "token endpoint returned {status}"
            ))),
        }
    }
}
