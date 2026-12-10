//! End-to-end sync against a mocked Drive API.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use nimbo_cache::{CacheDb, ListOptions, SyncConfig, SyncEngine, SyncEvent, state_keys};
use nimbo_core::{FOLDER_MIME, FileId, View};
use nimbo_drive_api::{
    ClientConfig, DriveClient, Endpoints, RetryPolicy, TokenFuture, TokenProvider,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TIMEOUT: Duration = Duration::from_secs(10);

struct StaticToken;

impl TokenProvider for StaticToken {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async { Ok("test-token".to_owned()) })
    }

    fn invalidate(&self) {}
}

struct Harness {
    server: MockServer,
    client: DriveClient,
    db: CacheDb,
    _dir: TempDir,
}

async fn harness() -> Harness {
    let server = MockServer::start().await;
    let config = ClientConfig {
        user_agent: "nimbo-test/0.0.0".to_owned(),
        page_size: 2,
        retry: RetryPolicy::new(1, Duration::from_millis(1), Duration::from_millis(1)),
        timeout: Some(TIMEOUT),
    };
    let client = DriveClient::new(config, Arc::new(StaticToken))
        .unwrap()
        .with_endpoints(Endpoints::with_root(&server.uri()));
    let dir = tempfile::tempdir().unwrap();
    let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
    Harness {
        server,
        client,
        db,
        _dir: dir,
    }
}

/// Starts the engine with a poll interval so long that only `sync_now` polls.
fn start(h: &Harness) -> (SyncEngine, Receiver<SyncEvent>) {
    let config = SyncConfig {
        poll_interval: Duration::from_secs(3600),
    };
    let engine = SyncEngine::start(h.client.clone(), h.db.clone(), config);
    let events = engine.subscribe();
    (engine, events)
}

async fn wait_for(
    events: &mut Receiver<SyncEvent>,
    wanted: impl Fn(&SyncEvent) -> bool,
) -> SyncEvent {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let event = events.recv().await.unwrap();
            if wanted(&event) {
                return event;
            }
        }
    })
    .await
    .expect("timed out waiting for a sync event")
}

fn item(id: &str, name: &str, parent: &str) -> Value {
    json!({
        "id": id, "name": name, "mimeType": "text/plain", "parents": [parent],
        "modifiedTime": "2024-05-01T10:00:00.000Z"
    })
}

fn folder(id: &str, name: &str, parent: &str) -> Value {
    json!({
        "id": id, "name": name, "mimeType": FOLDER_MIME, "parents": [parent],
        "modifiedTime": "2024-05-01T10:00:00.000Z"
    })
}

async fn mock_root(h: &Harness) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/root"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "root-id", "name": "My Drive", "mimeType": FOLDER_MIME
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "user": { "displayName": "Ada" },
            "storageQuota": { "limit": "1000", "usage": "250" }
        })))
        .mount(&h.server)
        .await;
}

async fn mock_start_token(h: &Harness, token: &str) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes/startPageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "startPageToken": token })))
        .mount(&h.server)
        .await;
}

/// Three files over two pages (page size 2): `docs/`, `a.txt` and `docs/b.txt`.
async fn mock_full_listing(h: &Harness) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param_is_missing("pageToken"))
        .and(query_param_is_missing("q"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "page2",
            "files": [folder("docs", "docs", "root-id"), item("a", "a.txt", "root-id")]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("pageToken", "page2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [item("b", "b.txt", "docs")]
        })))
        .mount(&h.server)
        .await;
}

fn root_names(db: &CacheDb) -> Vec<String> {
    db.list(&View::MyDriveRoot, &ListOptions::default())
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect()
}

#[tokio::test]
async fn initial_sync_indexes_everything_and_takes_the_token_first() {
    let h = harness().await;
    mock_root(&h).await;
    mock_start_token(&h, "t1").await;
    mock_full_listing(&h).await;

    let (engine, mut events) = start(&h);
    wait_for(&mut events, |e| matches!(e, SyncEvent::InitialSyncDone)).await;

    let mut names = root_names(&h.db);
    names.sort();
    assert_eq!(names, ["a.txt", "docs"]);
    assert_eq!(h.db.file_count().unwrap(), 3);
    assert_eq!(h.db.root_id().unwrap(), Some(FileId::new("root-id")));
    assert_eq!(h.db.start_page_token().unwrap().as_deref(), Some("t1"));
    assert!(h.db.is_initial_sync_done().unwrap());
    assert!(h.db.last_sync_at().unwrap().is_some());
    assert_eq!(
        h.db.state(state_keys::ROOT_ID).unwrap().as_deref(),
        Some("root-id")
    );

    // The start token must be requested before the first listing page.
    let requests = h.server.received_requests().await.unwrap();
    let position = |needle: &str| {
        requests
            .iter()
            .position(|r| r.url.path() == needle)
            .unwrap_or_else(|| panic!("no request to {needle}"))
    };
    assert!(position("/drive/v3/changes/startPageToken") < position("/drive/v3/files"));

    // Quota arrives as an event and as a query.
    wait_for(&mut events, |e| matches!(e, SyncEvent::QuotaUpdated(_))).await;
    assert_eq!(engine.quota().and_then(|q| q.usage), Some(250));
}

#[tokio::test]
async fn progress_is_reported_per_page() {
    let h = harness().await;
    mock_root(&h).await;
    mock_start_token(&h, "t1").await;
    mock_full_listing(&h).await;

    let (_engine, mut events) = start(&h);
    let mut indexed = Vec::new();
    loop {
        match tokio::time::timeout(TIMEOUT, events.recv())
            .await
            .unwrap()
            .unwrap()
        {
            SyncEvent::Progress { indexed: n } => indexed.push(n),
            SyncEvent::InitialSyncDone => break,
            _ => {}
        }
    }
    assert_eq!(indexed, [2, 3]);
}

#[tokio::test]
async fn incremental_sync_applies_removals_moves_and_trashing() {
    let h = harness().await;
    mock_root(&h).await;
    mock_start_token(&h, "t1").await;
    mock_full_listing(&h).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes"))
        .and(query_param("pageToken", "t1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "newStartPageToken": "t2",
            "changes": [
                { "changeType": "file", "fileId": "a", "removed": true },
                { "changeType": "file", "fileId": "b", "removed": false,
                  "file": item("b", "b.txt", "root-id") },
                { "changeType": "file", "fileId": "docs", "removed": false,
                  "file": { "id": "docs", "name": "docs", "mimeType": FOLDER_MIME,
                            "parents": ["root-id"], "trashed": true,
                            "modifiedTime": "2024-05-01T10:00:00.000Z" } },
                { "changeType": "file", "fileId": "n", "removed": false,
                  "file": item("n", "new.txt", "root-id") }
            ]
        })))
        .expect(1)
        .mount(&h.server)
        .await;

    let (engine, mut events) = start(&h);
    wait_for(&mut events, |e| matches!(e, SyncEvent::InitialSyncDone)).await;
    engine.sync_now();

    let mut updated = Vec::new();
    loop {
        match tokio::time::timeout(TIMEOUT, events.recv())
            .await
            .unwrap()
            .unwrap()
        {
            SyncEvent::FolderUpdated(folder) => updated.push(folder.to_string()),
            SyncEvent::ChangesApplied => break,
            SyncEvent::Error(error) => panic!("sync failed: {error}"),
            _ => {}
        }
    }
    updated.sort();
    updated.dedup();
    assert_eq!(updated, ["docs", "root-id"]);

    let mut names = root_names(&h.db);
    names.sort();
    assert_eq!(
        names,
        ["b.txt", "new.txt"],
        "a removed, b moved up, docs trashed"
    );
    let trash = h.db.list(&View::Trash, &ListOptions::default()).unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].name, "docs");
    assert_eq!(h.db.start_page_token().unwrap().as_deref(), Some("t2"));
}

#[tokio::test]
async fn fetch_folder_now_serves_content_while_indexing_is_still_running() {
    let h = harness().await;
    mock_root(&h).await;
    mock_start_token(&h, "t1").await;
    // The folder listing is mounted first so it wins over the slow full listing.
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", "'docs' in parents and trashed=false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [item("b", "b.txt", "docs")]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(30))
                .set_body_json(json!({ "files": [] })),
        )
        .mount(&h.server)
        .await;

    let (engine, mut events) = start(&h);
    engine.fetch_folder_now(&FileId::new("docs")).await.unwrap();

    let event = wait_for(&mut events, |e| matches!(e, SyncEvent::FolderUpdated(_))).await;
    assert!(matches!(event, SyncEvent::FolderUpdated(f) if f.as_str() == "docs"));
    let listed =
        h.db.list(&View::Folder(FileId::new("docs")), &ListOptions::default())
            .unwrap();
    assert_eq!(listed.len(), 1);
    assert!(!h.db.is_initial_sync_done().unwrap());
}

#[tokio::test]
async fn fetching_the_root_alias_resolves_the_real_id() {
    let h = harness().await;
    mock_root(&h).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", "'root-id' in parents and trashed=false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [item("a", "a.txt", "root-id")]
        })))
        .mount(&h.server)
        .await;
    // Initial sync is parked behind a failing start token so it cannot interfere.
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes/startPageToken"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&h.server)
        .await;

    let (engine, _events) = start(&h);
    engine.fetch_folder_now(&FileId::new("root")).await.unwrap();
    assert_eq!(root_names(&h.db), ["a.txt"]);
}

#[tokio::test]
async fn failures_are_published_and_the_next_poll_recovers() {
    let h = harness().await;
    mock_root(&h).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes/startPageToken"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": { "code": 403, "message": "denied", "errors": [{ "reason": "forbidden" }] }
        })))
        .up_to_n_times(1)
        .mount(&h.server)
        .await;
    mock_start_token(&h, "t1").await;
    mock_full_listing(&h).await;

    let (engine, mut events) = start(&h);
    let event = wait_for(&mut events, |e| matches!(e, SyncEvent::Error(_))).await;
    assert!(matches!(event, SyncEvent::Error(error) if error.to_string().contains("denied")));
    engine.sync_now();
    wait_for(&mut events, |e| matches!(e, SyncEvent::InitialSyncDone)).await;
    assert_eq!(h.db.file_count().unwrap(), 3);
}

#[tokio::test]
async fn an_expired_change_token_triggers_a_full_reindex() {
    let h = harness().await;
    mock_root(&h).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes/startPageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "startPageToken": "old" })))
        .up_to_n_times(1)
        .mount(&h.server)
        .await;
    mock_start_token(&h, "fresh").await;
    mock_full_listing(&h).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes"))
        .and(query_param("pageToken", "old"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "code": 404, "message": "Invalid token" }
        })))
        .mount(&h.server)
        .await;

    let (engine, mut events) = start(&h);
    wait_for(&mut events, |e| matches!(e, SyncEvent::InitialSyncDone)).await;
    assert_eq!(h.db.start_page_token().unwrap().as_deref(), Some("old"));

    engine.sync_now();
    wait_for(&mut events, |e| matches!(e, SyncEvent::InitialSyncDone)).await;
    assert_eq!(h.db.start_page_token().unwrap().as_deref(), Some("fresh"));
    assert_eq!(h.db.file_count().unwrap(), 3);
}
