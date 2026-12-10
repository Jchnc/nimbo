//! End-to-end tests of `AuthManager` against a mock Google.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use nimbo_auth::{
    AccountStatus, AuthError, AuthManager, AuthSettings, CancellationToken, ClientCredentials,
    Endpoints, MemoryStore, SealedStore, SecretStore,
};
use serde_json::json;
use tempfile::TempDir;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SERVICE: &str = "app.test";
const TIMEOUT: Duration = Duration::from_secs(10);

struct Fixture {
    server: MockServer,
    dir: TempDir,
    store: Arc<MemoryStore>,
}

impl Fixture {
    async fn new() -> Self {
        Self {
            server: MockServer::start().await,
            dir: tempfile::tempdir().unwrap(),
            store: Arc::new(MemoryStore::new()),
        }
    }

    fn manager(&self) -> AuthManager {
        self.manager_with(self.store.clone())
    }

    fn manager_with(&self, store: Arc<dyn SecretStore>) -> AuthManager {
        let uri = self.server.uri();
        let settings = AuthSettings {
            service: SERVICE.into(),
            accounts_path: self.dir.path().join("accounts.toml"),
            credentials: ClientCredentials {
                client_id: "cid".into(),
                client_secret: "csecret".into(),
            },
            endpoints: Endpoints {
                auth_url: format!("{uri}/auth"),
                token_url: format!("{uri}/token"),
                userinfo_url: format!("{uri}/userinfo"),
            },
            expiry_margin: Duration::from_secs(60),
        };
        AuthManager::new(settings, reqwest::Client::new(), store).unwrap()
    }

    async fn mock_code_exchange(&self, refresh_token: &str) {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("code=the-code"))
            .and(body_string_contains("code_verifier="))
            .and(body_string_contains("client_secret=csecret"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "access-1",
                "expires_in": 3600,
                "refresh_token": refresh_token,
                "token_type": "Bearer",
            })))
            .expect(1)
            .mount(&self.server)
            .await;
    }

    async fn mock_userinfo(&self, sub: &str, email: &str) {
        Mock::given(method("GET"))
            .and(path("/userinfo"))
            .and(header("authorization", "Bearer access-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "sub": sub,
                "email": email,
                "name": "Ada Lovelace",
                "picture": "https://example.com/ada.png",
            })))
            .mount(&self.server)
            .await;
    }

    async fn sign_in_ada(&self, manager: &AuthManager) -> nimbo_auth::Account {
        manager
            .sign_in(browser("code=the-code"), TIMEOUT, &CancellationToken::new())
            .await
            .unwrap()
    }
}

/// A fake browser: follows the redirect with `query` plus the request's own `state`.
fn browser(query: &'static str) -> impl FnOnce(&str) -> Result<(), String> {
    move |auth_url| {
        let url = url::Url::parse(auth_url).map_err(|e| e.to_string())?;
        let param = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default()
        };
        let target = format!(
            "{}/?{query}&state={}",
            param("redirect_uri"),
            param("state")
        );
        tokio::spawn(async move { reqwest::get(target).await });
        Ok(())
    }
}

#[tokio::test]
async fn sign_in_stores_account_and_token() {
    let fx = Fixture::new().await;
    fx.mock_code_exchange("refresh-1").await;
    fx.mock_userinfo("sub-1", "ada@example.com").await;
    let manager = fx.manager();

    let account = fx.sign_in_ada(&manager).await;

    assert_eq!(account.id.as_str(), "sub-1");
    assert_eq!(account.email, "ada@example.com");
    assert_eq!(account.name, "Ada Lovelace");
    assert_eq!(manager.accounts(), vec![account.clone()]);
    assert_eq!(manager.active(), Some(account.id.clone()));
    assert_eq!(
        fx.store.get(SERVICE, "ada@example.com").unwrap().as_deref(),
        Some("refresh-1")
    );
    let saved = std::fs::read_to_string(fx.dir.path().join("accounts.toml")).unwrap();
    assert!(saved.contains("ada@example.com"));
    assert!(!saved.contains("refresh-1") && !saved.contains("access-1"));

    // The access token from sign-in is cached: no refresh request is mocked.
    let token = manager.access_token(&account.id).await.unwrap();
    assert_eq!(token.secret(), "access-1");
}

#[tokio::test]
async fn refreshes_once_for_concurrent_callers() {
    let fx = Fixture::new().await;
    fx.store
        .set(SERVICE, "ada@example.com", "refresh-1")
        .unwrap();
    std::fs::write(
        fx.dir.path().join("accounts.toml"),
        "active = \"sub-1\"\n[[accounts]]\nid = \"sub-1\"\nemail = \"ada@example.com\"\n\
         name = \"Ada\"\norder = 0\n",
    )
    .unwrap();
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .and(body_string_contains("refresh_token=refresh-1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(100))
                .set_body_json(json!({"access_token": "access-2", "expires_in": 3600})),
        )
        .expect(1)
        .mount(&fx.server)
        .await;
    let manager = fx.manager();
    let id = nimbo_core::AccountId::new("sub-1");

    let calls = (0..8).map(|_| {
        let manager = manager.clone();
        let id = id.clone();
        async move {
            manager
                .access_token(&id)
                .await
                .map(|t| t.secret().to_owned())
        }
    });
    for token in futures_join(calls).await {
        assert_eq!(token.unwrap(), "access-2");
    }
}

async fn futures_join<F: std::future::Future + Send + 'static>(
    futures: impl IntoIterator<Item = F>,
) -> Vec<F::Output>
where
    F::Output: Send + 'static,
{
    let handles: Vec<_> = futures.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::new();
    for handle in handles {
        out.push(handle.await.unwrap());
    }
    out
}

#[tokio::test]
async fn invalid_grant_expires_the_session() {
    let fx = Fixture::new().await;
    fx.mock_code_exchange("refresh-1").await;
    fx.mock_userinfo("sub-1", "ada@example.com").await;
    let manager = fx.manager();
    let account = fx.sign_in_ada(&manager).await;

    // A new manager has no cached token, so it must refresh, and Google refuses.
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(
            json!({"error": "invalid_grant", "error_description": "Token has been revoked."}),
        ))
        .expect(1)
        .mount(&fx.server)
        .await;
    let manager = fx.manager();
    assert_eq!(manager.status(&account.id), AccountStatus::Ready);

    let error = manager.access_token(&account.id).await.unwrap_err();
    assert!(matches!(error, AuthError::SessionExpired { account: id } if id == account.id));
    assert_eq!(manager.status(&account.id), AccountStatus::SessionExpired);
    // The second attempt fails without another request (expect(1) above).
    assert!(matches!(
        manager.access_token(&account.id).await,
        Err(AuthError::SessionExpired { .. })
    ));
}

#[tokio::test]
async fn sign_out_removes_account_and_secret() {
    let fx = Fixture::new().await;
    fx.mock_code_exchange("refresh-1").await;
    fx.mock_userinfo("sub-1", "ada@example.com").await;
    let manager = fx.manager();
    let account = fx.sign_in_ada(&manager).await;

    manager.sign_out(&account.id).await.unwrap();

    assert!(manager.accounts().is_empty());
    assert_eq!(manager.active(), None);
    assert_eq!(fx.store.get(SERVICE, "ada@example.com").unwrap(), None);
    assert!(matches!(
        manager.access_token(&account.id).await,
        Err(AuthError::UnknownAccount(_))
    ));
    assert!(fx.manager().accounts().is_empty());
}

#[tokio::test]
async fn declined_consent_is_access_denied() {
    let fx = Fixture::new().await;
    let manager = fx.manager();
    let result = manager
        .sign_in(
            browser("error=access_denied"),
            TIMEOUT,
            &CancellationToken::new(),
        )
        .await;
    assert!(matches!(result, Err(AuthError::AccessDenied)));
    assert!(manager.accounts().is_empty());
}

#[tokio::test]
async fn sign_in_can_be_cancelled_and_times_out() {
    let fx = Fixture::new().await;
    let manager = fx.manager();
    let nothing = |_: &str| Ok::<(), String>(());

    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        trigger.cancel();
    });
    let result = manager.sign_in(nothing, TIMEOUT, &cancel).await;
    assert!(matches!(result, Err(AuthError::Cancelled)));

    let result = manager
        .sign_in(
            nothing,
            Duration::from_millis(50),
            &CancellationToken::new(),
        )
        .await;
    assert!(matches!(result, Err(AuthError::TimedOut)));
}

#[tokio::test]
async fn set_active_validates_the_account() {
    let fx = Fixture::new().await;
    let manager = fx.manager();
    assert!(matches!(
        manager.set_active(&"nobody".into()),
        Err(AuthError::UnknownAccount(_))
    ));
}

#[tokio::test]
async fn a_locked_account_cannot_refresh_until_unlocked() {
    let fx = Fixture::new().await;
    let user = "ada@example.com";
    let sealed = Arc::new(SealedStore::new(MemoryStore::new()));
    let key = nimbo_vault::AccountKey::generate().unwrap();
    sealed.unlock(user, key.clone());
    sealed.set(SERVICE, user, "refresh-1").unwrap();
    std::fs::write(
        fx.dir.path().join("accounts.toml"),
        "active = \"sub-1\"\n[[accounts]]\nid = \"sub-1\"\nemail = \"ada@example.com\"\n\
         name = \"Ada\"\norder = 0\n",
    )
    .unwrap();
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("refresh_token=refresh-1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"access_token": "access-2", "expires_in": 3600})),
        )
        .expect(1)
        .mount(&fx.server)
        .await;
    let manager = fx.manager_with(sealed.clone());
    let id = nimbo_core::AccountId::new("sub-1");

    sealed.lock(user);
    let error = manager.access_token(&id).await.unwrap_err();
    assert!(matches!(error, AuthError::Locked), "got {error:?}");
    assert_eq!(manager.status(&id), AccountStatus::Ready);

    sealed.unlock(user, key);
    let token = manager.access_token(&id).await.unwrap();
    assert_eq!(token.secret(), "access-2");
}
