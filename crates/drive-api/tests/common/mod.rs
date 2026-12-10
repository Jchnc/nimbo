//! Shared helpers for the integration tests.
#![allow(clippy::unwrap_used, dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use nimbo_drive_api::{
    ClientConfig, DriveClient, Endpoints, Jitter, RetryPolicy, Sleeper, TokenFuture, TokenProvider,
};
use wiremock::MockServer;

pub const BASE_BACKOFF: Duration = Duration::from_millis(100);

/// Hands out `stale` until invalidated, then `fresh`.
pub struct RotatingTokens {
    invalidated: AtomicUsize,
}

impl RotatingTokens {
    pub fn new() -> Self {
        Self {
            invalidated: AtomicUsize::new(0),
        }
    }

    pub fn invalidations(&self) -> usize {
        self.invalidated.load(Ordering::SeqCst)
    }
}

impl TokenProvider for RotatingTokens {
    fn access_token(&self) -> TokenFuture<'_> {
        let token = if self.invalidations() == 0 {
            "stale"
        } else {
            "fresh"
        };
        Box::pin(async move { Ok(token.to_owned()) })
    }

    fn invalidate(&self) {
        self.invalidated.fetch_add(1, Ordering::SeqCst);
    }
}

/// Records requested delays instead of waiting.
#[derive(Default)]
pub struct RecordingSleeper {
    delays: Mutex<Vec<Duration>>,
}

impl RecordingSleeper {
    pub fn delays(&self) -> Vec<Duration> {
        self.delays.lock().unwrap().clone()
    }
}

impl Sleeper for RecordingSleeper {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.delays.lock().unwrap().push(duration);
        Box::pin(async {})
    }
}

/// Always picks the top of the backoff range.
pub struct MaxJitter;

impl Jitter for MaxJitter {
    fn fraction(&self) -> f64 {
        1.0
    }
}

pub struct Harness {
    pub server: MockServer,
    pub client: DriveClient,
    pub sleeper: Arc<RecordingSleeper>,
    pub tokens: Arc<RotatingTokens>,
}

/// A client against a fresh mock server: 4 attempts, 100 ms base backoff, page size 2.
pub async fn harness() -> Harness {
    let server = MockServer::start().await;
    let sleeper = Arc::new(RecordingSleeper::default());
    let tokens = Arc::new(RotatingTokens::new());
    let config = ClientConfig {
        user_agent: "nimbo-test/0.0.0".to_owned(),
        page_size: 2,
        retry: RetryPolicy::new(4, BASE_BACKOFF, Duration::from_secs(10)),
        timeout: Some(Duration::from_secs(10)),
    };
    let client = DriveClient::new(config, tokens.clone())
        .unwrap()
        .with_endpoints(Endpoints::with_root(&server.uri()))
        .with_sleeper(sleeper.clone())
        .with_jitter(Arc::new(MaxJitter));
    Harness {
        server,
        client,
        sleeper,
        tokens,
    }
}
