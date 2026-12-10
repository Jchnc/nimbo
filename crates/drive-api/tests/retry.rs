mod common;

use std::time::Duration;

use common::{BASE_BACKOFF, harness};
use nimbo_drive_api::DriveError;
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, ResponseTemplate};

fn about_ok() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "user": { "displayName": "Ada" },
        "storageQuota": { "usage": "1" }
    }))
}

fn rate_limit_body(reason: &str) -> serde_json::Value {
    json!({ "error": { "code": 403, "message": "slow down", "errors": [{ "reason": reason }] } })
}

#[tokio::test]
async fn retries_server_errors_with_exponential_backoff() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(2)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(about_ok())
        .mount(&h.server)
        .await;

    let about = h.client.about().await.unwrap();

    assert_eq!(about.user.display_name.as_deref(), Some("Ada"));
    assert_eq!(h.sleeper.delays(), [BASE_BACKOFF, BASE_BACKOFF * 2]);
}

#[tokio::test]
async fn retries_429() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .respond_with(about_ok())
        .mount(&h.server)
        .await;

    h.client.about().await.unwrap();
    assert_eq!(h.sleeper.delays().len(), 1);
}

#[tokio::test]
async fn retries_rate_limit_exceeded_403() {
    for reason in ["rateLimitExceeded", "userRateLimitExceeded"] {
        let h = harness().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(403).set_body_json(rate_limit_body(reason)))
            .up_to_n_times(1)
            .mount(&h.server)
            .await;
        Mock::given(method("GET"))
            .respond_with(about_ok())
            .mount(&h.server)
            .await;

        h.client.about().await.unwrap();
        assert_eq!(h.sleeper.delays().len(), 1, "{reason}");
    }
}

#[tokio::test]
async fn does_not_retry_other_403s() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403).set_body_json(rate_limit_body("forbidden")))
        .expect(1)
        .mount(&h.server)
        .await;

    let error = h.client.about().await.unwrap_err();

    assert!(matches!(error, DriveError::Http { status: 403, .. }));
    assert_eq!(error.reason(), Some("forbidden"));
    assert!(h.sleeper.delays().is_empty());
}

#[tokio::test]
async fn gives_up_after_max_attempts() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429))
        .expect(4)
        .mount(&h.server)
        .await;

    let error = h.client.about().await.unwrap_err();

    assert!(matches!(error, DriveError::RateLimited { attempts: 4, .. }));
    assert_eq!(h.sleeper.delays().len(), 3);
}

#[tokio::test]
async fn persistent_server_error_surfaces_status() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({
            "error": { "code": 503, "message": "unavailable" }
        })))
        .expect(4)
        .mount(&h.server)
        .await;

    match h.client.about().await.unwrap_err() {
        DriveError::Http {
            status, message, ..
        } => {
            assert_eq!(status, 503);
            assert_eq!(message, "unavailable");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn honors_retry_after() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "7"))
        .up_to_n_times(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .respond_with(about_ok())
        .mount(&h.server)
        .await;

    h.client.about().await.unwrap();

    assert_eq!(h.sleeper.delays(), [Duration::from_secs(7)]);
}

#[tokio::test]
async fn refreshes_the_token_once_on_401() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer stale"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer fresh"))
        .respond_with(about_ok())
        .expect(1)
        .mount(&h.server)
        .await;

    h.client.about().await.unwrap();

    assert_eq!(h.tokens.invalidations(), 1);
    assert!(h.sleeper.delays().is_empty());
}

#[tokio::test]
async fn second_401_is_unauthorized() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .expect(2)
        .mount(&h.server)
        .await;

    let error = h.client.about().await.unwrap_err();

    assert!(matches!(error, DriveError::Unauthorized));
    assert_eq!(h.tokens.invalidations(), 1);
}

#[tokio::test]
async fn not_found_is_reported_without_retry() {
    let h = harness().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "code": 404, "message": "File not found: x." }
        })))
        .expect(1)
        .mount(&h.server)
        .await;

    let error = h.client.file_get(&"x".into()).await.unwrap_err();

    assert!(matches!(error, DriveError::NotFound { .. }));
}
