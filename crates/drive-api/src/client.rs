//! The shared HTTP client: authentication, retries and response decoding.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use nimbo_config::{SyncSettings, Transfers};
use reqwest::header::RETRY_AFTER;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tracing::debug;

use crate::request::ApiRequest;
use crate::retry::{Jitter, RandomJitter, RetryPolicy, Sleeper, TokioSleeper};
use crate::{DriveError, Endpoints, TokenProvider};

/// Settings of a [`DriveClient`].
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Value of the `User-Agent` header, `<app>/<version>`.
    pub user_agent: String,
    /// `pageSize` used for paginated listings.
    pub page_size: u32,
    pub retry: RetryPolicy,
    /// Overall timeout of a single HTTP attempt; `None` disables it.
    pub timeout: Option<Duration>,
}

impl ClientConfig {
    /// Derives page size and retry bounds from the user configuration.
    pub fn new(user_agent: impl Into<String>, sync: &SyncSettings, transfers: &Transfers) -> Self {
        Self {
            user_agent: user_agent.into(),
            page_size: sync.page_size,
            retry: RetryPolicy::from_config(transfers),
            timeout: None,
        }
    }
}

/// Client for the Drive v3 API. Cheap to clone; clones share connections.
#[derive(Clone)]
pub struct DriveClient {
    http: reqwest::Client,
    endpoints: Endpoints,
    auth: Arc<dyn TokenProvider>,
    retry: RetryPolicy,
    page_size: u32,
    sleeper: Arc<dyn Sleeper>,
    jitter: Arc<dyn Jitter>,
}

impl fmt::Debug for DriveClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriveClient")
            .field("endpoints", &self.endpoints)
            .field("retry", &self.retry)
            .field("page_size", &self.page_size)
            .finish_non_exhaustive()
    }
}

impl DriveClient {
    /// Creates a client talking to the production endpoints.
    pub fn new(config: ClientConfig, auth: Arc<dyn TokenProvider>) -> Result<Self, DriveError> {
        let mut builder = reqwest::Client::builder().user_agent(config.user_agent);
        if let Some(timeout) = config.timeout {
            builder = builder.timeout(timeout);
        }
        Ok(Self {
            http: builder.build().map_err(DriveError::ClientBuild)?,
            endpoints: Endpoints::default(),
            auth,
            retry: config.retry,
            page_size: config.page_size,
            sleeper: Arc::new(TokioSleeper),
            jitter: Arc::new(RandomJitter),
        })
    }

    /// Replaces the base URLs, e.g. to target a mock server.
    #[must_use]
    pub fn with_endpoints(mut self, endpoints: Endpoints) -> Self {
        self.endpoints = endpoints;
        self
    }

    /// Replaces the backoff sleeper.
    #[must_use]
    pub fn with_sleeper(mut self, sleeper: Arc<dyn Sleeper>) -> Self {
        self.sleeper = sleeper;
        self
    }

    /// Replaces the jitter source.
    #[must_use]
    pub fn with_jitter(mut self, jitter: Arc<dyn Jitter>) -> Self {
        self.jitter = jitter;
        self
    }

    /// The configured endpoint bases.
    pub fn endpoints(&self) -> &Endpoints {
        &self.endpoints
    }

    /// The configured listing page size.
    pub(crate) fn page_size(&self) -> u32 {
        self.page_size
    }

    /// The retry bounds this client applies.
    pub fn retry_policy(&self) -> RetryPolicy {
        self.retry
    }

    /// Sleeps for the backoff of the `attempt`-th failure (1-based), at least
    /// as long as `hint` (e.g. a `Retry-After` value).
    ///
    /// For callers that run their own retry loop around [`send_once`](Self::send_once).
    pub async fn backoff(&self, attempt: u32, hint: Option<Duration>) {
        let backoff = self.retry.backoff(attempt, self.jitter.fraction());
        self.sleeper
            .sleep(hint.map_or(backoff, |hint| hint.max(backoff)))
            .await;
    }

    /// Sends a request built by `build` with the usual authentication and
    /// retry behavior, returning the response only if its status is a success.
    ///
    /// `build` runs once per attempt, so it must be able to produce the same
    /// request repeatedly (use cheaply clonable bodies such as `Bytes`).
    pub async fn send_authorized<F>(&self, build: F) -> Result<Response, DriveError>
    where
        F: Fn(&reqwest::Client) -> RequestBuilder + Send + Sync,
    {
        self.send_with(&build).await
    }

    /// Sends a single request without an `Authorization` header and without
    /// retries; the caller interprets every status.
    ///
    /// Meant for resumable-upload session URIs, which carry their own
    /// credentials. Transport errors are returned with the URL stripped.
    pub async fn send_once<F>(&self, build: F) -> Result<Response, DriveError>
    where
        F: FnOnce(&reqwest::Client) -> RequestBuilder,
    {
        build(&self.http)
            .send()
            .await
            .map_err(|error| DriveError::Network(error.without_url()))
    }

    /// Sends `request` and decodes the JSON response body.
    pub(crate) async fn execute<T: DeserializeOwned>(
        &self,
        request: ApiRequest,
    ) -> Result<T, DriveError> {
        let response = self.send(&request).await?;
        let bytes = response.bytes().await.map_err(DriveError::Network)?;
        serde_json::from_slice(&bytes).map_err(DriveError::Decode)
    }

    /// Sends `request`, discarding the (empty) response body.
    pub(crate) async fn execute_empty(&self, request: ApiRequest) -> Result<(), DriveError> {
        self.send(&request).await.map(drop)
    }

    async fn send(&self, request: &ApiRequest) -> Result<Response, DriveError> {
        self.send_with(&|http: &reqwest::Client| request.build(http))
            .await
    }

    /// Runs the attempt loop: token injection, one refresh on `401`, and
    /// backoff on retryable failures. Returns a successful response.
    async fn send_with(
        &self,
        build: &(dyn Fn(&reqwest::Client) -> RequestBuilder + Send + Sync),
    ) -> Result<Response, DriveError> {
        let mut attempt = 1;
        let mut refreshed = false;
        loop {
            let token = self.auth.access_token().await?;
            let outcome = self.attempt(build, &token).await;
            drop(token);

            let (delay_hint, failure) = match outcome {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => {
                    let retry_after = parse_retry_after(&response);
                    let status = response.status();
                    let body = response.bytes().await.map_err(DriveError::Network)?;
                    if status == StatusCode::UNAUTHORIZED {
                        if refreshed {
                            return Err(DriveError::Unauthorized);
                        }
                        refreshed = true;
                        self.auth.invalidate();
                        continue;
                    }
                    let failure = Failure::from_response(status, &body, retry_after);
                    if !failure.retryable {
                        return Err(failure.into_error(attempt));
                    }
                    (retry_after, failure)
                }
                Err(error) if error.is_builder() => return Err(DriveError::Network(error)),
                Err(error) => (None, Failure::network(error)),
            };

            if attempt >= self.retry.max_attempts {
                return Err(failure.into_error(attempt));
            }
            let backoff = self.retry.backoff(attempt, self.jitter.fraction());
            let delay = delay_hint.map_or(backoff, |hint| hint.max(backoff));
            debug!(attempt, ?delay, "retrying Drive request");
            self.sleeper.sleep(delay).await;
            attempt += 1;
        }
    }

    async fn attempt(
        &self,
        build: &(dyn Fn(&reqwest::Client) -> RequestBuilder + Send + Sync),
        token: &str,
    ) -> reqwest::Result<Response> {
        let request = build(&self.http).bearer_auth(token).build()?;
        let method = request.method().clone();
        let path = request.url().path().to_owned();
        let response = self.http.execute(request).await;
        match &response {
            Ok(response) => debug!(
                %method,
                path,
                status = response.status().as_u16(),
                "Drive request"
            ),
            Err(error) => debug!(
                %method,
                path,
                timeout = error.is_timeout(),
                connect = error.is_connect(),
                "Drive request failed"
            ),
        }
        response
    }
}

fn parse_retry_after(response: &Response) -> Option<Duration> {
    let seconds = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    seconds.trim().parse().ok().map(Duration::from_secs)
}

/// Google's JSON error envelope.
#[derive(Debug, Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Default, Deserialize)]
struct ErrorBody {
    #[serde(default)]
    message: String,
    #[serde(default)]
    errors: Vec<ErrorItem>,
}

#[derive(Debug, Deserialize)]
struct ErrorItem {
    #[serde(default)]
    reason: Option<String>,
}

/// A classified failed attempt.
struct Failure {
    retryable: bool,
    kind: FailureKind,
}

enum FailureKind {
    RateLimited {
        retry_after: Option<Duration>,
    },
    Http {
        status: StatusCode,
        reason: Option<String>,
        message: String,
    },
    Network(reqwest::Error),
}

impl Failure {
    fn network(error: reqwest::Error) -> Self {
        Self {
            retryable: true,
            kind: FailureKind::Network(error),
        }
    }

    fn from_response(status: StatusCode, body: &[u8], retry_after: Option<Duration>) -> Self {
        let parsed = serde_json::from_slice::<ErrorEnvelope>(body)
            .map(|envelope| envelope.error)
            .unwrap_or_default();
        let reason = parsed.errors.into_iter().find_map(|item| item.reason);
        let throttled = status == StatusCode::TOO_MANY_REQUESTS
            || (status == StatusCode::FORBIDDEN
                && matches!(
                    reason.as_deref(),
                    Some("rateLimitExceeded" | "userRateLimitExceeded")
                ));
        let kind = if throttled {
            FailureKind::RateLimited { retry_after }
        } else {
            FailureKind::Http {
                status,
                reason,
                message: parsed.message,
            }
        };
        Self {
            retryable: throttled || status.is_server_error(),
            kind,
        }
    }

    fn into_error(self, attempts: u32) -> DriveError {
        match self.kind {
            FailureKind::RateLimited { retry_after } => DriveError::RateLimited {
                attempts,
                retry_after,
            },
            FailureKind::Http {
                status, message, ..
            } if status == StatusCode::NOT_FOUND => DriveError::NotFound { message },
            FailureKind::Http {
                status,
                reason,
                message,
            } => DriveError::Http {
                status: status.as_u16(),
                reason,
                message,
            },
            FailureKind::Network(error) => DriveError::Network(error.without_url()),
        }
    }
}
