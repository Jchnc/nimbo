//! Shared fixtures: a manager wired to a mock Drive, and fake upload/download servers.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use md5::{Digest, Md5};
use nimbo_config::Export;
use nimbo_core::FileId;
use nimbo_drive_api::{
    ClientConfig, DriveClient, Endpoints, Jitter, RetryPolicy, Sleeper, TokenFuture, TokenProvider,
};
use nimbo_transfer::{
    ChunkSize, ManagerConfig, MemoryStore, QueueSnapshot, TransferId, TransferManager,
    TransferSnapshot, TransferStatus,
};
use serde_json::json;
use tokio::sync::watch;
use wiremock::matchers::{method, path, path_regex, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub const KIB: usize = 1024;
pub const CHUNK: usize = 256 * KIB;
pub const WAIT: Duration = Duration::from_secs(20);

struct StaticToken;

impl TokenProvider for StaticToken {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async { Ok("test-token".to_owned()) })
    }

    fn invalidate(&self) {}
}

/// Counts backoff sleeps without waiting.
#[derive(Default)]
pub struct CountingSleeper(pub Mutex<usize>);

impl Sleeper for CountingSleeper {
    fn sleep(&self, _: Duration) -> BoxFuture<'static, ()> {
        *self.0.lock().unwrap() += 1;
        Box::pin(async {})
    }
}

struct NoJitter;

impl Jitter for NoJitter {
    fn fraction(&self) -> f64 {
        0.0
    }
}

pub fn test_config() -> ManagerConfig {
    ManagerConfig {
        max_concurrent: 3,
        chunk_size: ChunkSize::from_bytes(CHUNK as u64),
        simple_upload_max: 64 * KIB as u64,
        parallel_download_min: 512 * KIB as u64,
        parallel_download_parts: 4,
        checkpoint_interval: Duration::ZERO,
        speed_window: Duration::from_secs(3),
        progress_interval: Duration::from_millis(20),
        export: Export {
            document: "docx".to_owned(),
            spreadsheet: "xlsx".to_owned(),
            presentation: "pptx".to_owned(),
            drawing: "png".to_owned(),
        },
    }
}

pub struct Harness {
    pub server: MockServer,
    pub store: Arc<MemoryStore>,
    pub manager: TransferManager,
    pub sleeper: Arc<CountingSleeper>,
    pub dir: tempfile::TempDir,
}

pub async fn harness() -> Harness {
    harness_with(test_config()).await
}

pub async fn harness_with(config: ManagerConfig) -> Harness {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryStore::new());
    let sleeper = Arc::new(CountingSleeper::default());
    let manager = manager_for(&server, &store, &sleeper, config);
    Harness {
        server,
        store,
        manager,
        sleeper,
        dir: tempfile::tempdir().unwrap(),
    }
}

/// A fresh manager on the same server and store, as after an app restart.
pub fn restarted(harness: &Harness) -> TransferManager {
    manager_for(
        &harness.server,
        &harness.store,
        &harness.sleeper,
        test_config(),
    )
}

fn manager_for(
    server: &MockServer,
    store: &Arc<MemoryStore>,
    sleeper: &Arc<CountingSleeper>,
    config: ManagerConfig,
) -> TransferManager {
    let client_config = ClientConfig {
        user_agent: "nimbo-test/0.0.0".to_owned(),
        page_size: 100,
        retry: RetryPolicy::new(4, Duration::from_millis(1), Duration::from_millis(10)),
        timeout: Some(Duration::from_secs(10)),
    };
    let client = DriveClient::new(client_config, Arc::new(StaticToken))
        .unwrap()
        .with_endpoints(Endpoints::with_root(&server.uri()))
        .with_sleeper(sleeper.clone())
        .with_jitter(Arc::new(NoJitter));
    TransferManager::new(client, store.clone(), config)
}

/// Deterministic, non-repeating-looking bytes.
pub fn sample(len: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

pub fn md5_hex(data: &[u8]) -> String {
    Md5::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn root() -> FileId {
    FileId::new("root-folder")
}

/// Waits until `check` holds for the transfer `id` in the published queue.
pub async fn wait_for(
    rx: &mut watch::Receiver<Arc<QueueSnapshot>>,
    id: TransferId,
    check: impl Fn(&TransferSnapshot) -> bool,
) -> TransferSnapshot {
    let found = tokio::time::timeout(
        WAIT,
        rx.wait_for(|queue| queue.transfers.iter().any(|t| t.id == id && check(t))),
    )
    .await
    .expect("timed out waiting for the transfer")
    .unwrap();
    found.transfers.iter().find(|t| t.id == id).unwrap().clone()
}

pub async fn wait_status(
    rx: &mut watch::Receiver<Arc<QueueSnapshot>>,
    id: TransferId,
    status: TransferStatus,
) -> TransferSnapshot {
    wait_for(rx, id, |t| t.status == status).await
}

// Uploads ---------------------------------------------------------------

/// A misbehavior of the fake upload session, keyed by data-chunk number.
pub enum Fault {
    /// Answer with this status without storing the chunk.
    Status(u16),
    /// Store only this many bytes of the chunk and answer `308`.
    Partial(usize),
    /// Forget the session (`404` from now on).
    Expired,
}

struct Session {
    data: Vec<u8>,
    total: usize,
    expired: bool,
}

#[derive(Default)]
struct UploadState {
    sessions: Vec<Session>,
    init_bodies: Vec<serde_json::Value>,
    init_lengths: Vec<String>,
    content_ranges: Vec<String>,
    faults: HashMap<usize, Fault>,
    data_puts: usize,
    wrong_md5: bool,
}

/// Fake resumable-upload endpoint: session creation plus session `PUT`s.
pub struct FakeUploads {
    base: String,
    state: Mutex<UploadState>,
}

impl FakeUploads {
    pub async fn mount(server: &MockServer) -> Arc<Self> {
        let fake = Arc::new(Self {
            base: server.uri(),
            state: Mutex::default(),
        });
        Mock::given(method("POST"))
            .and(path("/upload/drive/v3/files"))
            .and(query_param("uploadType", "resumable"))
            .respond_with(Init(fake.clone()))
            .mount(server)
            .await;
        Mock::given(method("PUT"))
            .and(path_regex(r"^/session/\d+$"))
            .respond_with(Chunk(fake.clone()))
            .mount(server)
            .await;
        fake
    }

    pub fn fault(&self, nth_chunk: usize, fault: Fault) {
        self.state.lock().unwrap().faults.insert(nth_chunk, fault);
    }

    pub fn wrong_md5(&self) {
        self.state.lock().unwrap().wrong_md5 = true;
    }

    /// Creates a session that already holds `data[..stored]`; returns its URI.
    pub fn preload(&self, data: &[u8], stored: usize) -> String {
        let mut state = self.state.lock().unwrap();
        state.sessions.push(Session {
            data: data[..stored].to_vec(),
            total: data.len(),
            expired: false,
        });
        format!("{}/session/{}", self.base, state.sessions.len())
    }

    pub fn content_ranges(&self) -> Vec<String> {
        self.state.lock().unwrap().content_ranges.clone()
    }

    pub fn session_count(&self) -> usize {
        self.state.lock().unwrap().sessions.len()
    }

    pub fn init_bodies(&self) -> Vec<serde_json::Value> {
        self.state.lock().unwrap().init_bodies.clone()
    }

    pub fn init_lengths(&self) -> Vec<String> {
        self.state.lock().unwrap().init_lengths.clone()
    }

    /// The bytes the last session holds.
    pub fn received(&self) -> Vec<u8> {
        let state = self.state.lock().unwrap();
        state
            .sessions
            .last()
            .map(|s| s.data.clone())
            .unwrap_or_default()
    }
}

struct Init(Arc<FakeUploads>);

impl Respond for Init {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.state.lock().unwrap();
        let length = request
            .headers
            .get("x-upload-content-length")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        state
            .init_bodies
            .push(serde_json::from_slice(&request.body).unwrap());
        state.init_lengths.push(length.clone());
        state.sessions.push(Session {
            data: Vec::new(),
            total: length.parse().unwrap(),
            expired: false,
        });
        let uri = format!("{}/session/{}", self.0.base, state.sessions.len());
        ResponseTemplate::new(200).insert_header("Location", uri.as_str())
    }
}

struct Chunk(Arc<FakeUploads>);

impl Respond for Chunk {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.state.lock().unwrap();
        let index: usize = request
            .url
            .path()
            .rsplit('/')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let range = request
            .headers
            .get("content-range")
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        state.content_ranges.push(range.clone());
        let wrong_md5 = state.wrong_md5;
        let fault = if range.starts_with("bytes */") {
            None
        } else {
            let nth = state.data_puts;
            state.data_puts += 1;
            state.faults.remove(&nth)
        };
        let session = &mut state.sessions[index - 1];
        if session.expired {
            return ResponseTemplate::new(404);
        }

        let mut accept = request.body.len();
        match fault {
            Some(Fault::Status(code)) => return ResponseTemplate::new(code),
            Some(Fault::Expired) => {
                session.expired = true;
                return ResponseTemplate::new(404);
            }
            Some(Fault::Partial(limit)) => accept = accept.min(limit),
            None => {}
        }
        if !range.starts_with("bytes */") {
            let start: usize = range["bytes ".len()..]
                .split('-')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(start, session.data.len(), "chunk out of order: {range}");
            session.data.extend_from_slice(&request.body[..accept]);
        }

        if session.data.len() == session.total {
            let md5 = if wrong_md5 {
                "0".repeat(32)
            } else {
                md5_hex(&session.data)
            };
            return ResponseTemplate::new(200).set_body_json(json!({
                "id": "uploaded-file",
                "name": "upload",
                "mimeType": "application/octet-stream",
                "md5Checksum": md5,
            }));
        }
        let response = ResponseTemplate::new(308);
        match session.data.len() {
            0 => response,
            stored => response.insert_header("Range", format!("bytes=0-{}", stored - 1).as_str()),
        }
    }
}

// Downloads -------------------------------------------------------------

/// A downloadable fake file.
#[derive(Clone)]
pub struct FileSpec {
    pub id: String,
    pub data: Arc<Vec<u8>>,
    pub mime_type: String,
    /// What Drive reports as `md5Checksum`; `None` omits it.
    pub md5: Arc<Mutex<Option<String>>>,
    /// Delay before each media response.
    pub delay: Duration,
}

impl FileSpec {
    pub fn new(id: &str, data: Vec<u8>) -> Self {
        let md5 = Some(md5_hex(&data));
        Self {
            id: id.to_owned(),
            data: Arc::new(data),
            mime_type: "application/octet-stream".to_owned(),
            md5: Arc::new(Mutex::new(md5)),
            delay: Duration::ZERO,
        }
    }

    pub fn delayed(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Mounts metadata and media endpoints; returns the `Range` headers seen.
    pub async fn mount(&self, server: &MockServer) -> Arc<Mutex<Vec<String>>> {
        let file = format!("/drive/v3/files/{}", self.id);
        Mock::given(method("GET"))
            .and(path(file.as_str()))
            .and(query_param_is_missing("alt"))
            .respond_with(Metadata(self.clone()))
            .mount(server)
            .await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        Mock::given(method("GET"))
            .and(path(file.as_str()))
            .and(query_param("alt", "media"))
            .respond_with(Media(self.clone(), seen.clone()))
            .mount(server)
            .await;
        seen
    }
}

struct Metadata(FileSpec);

impl Respond for Metadata {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let spec = &self.0;
        let mut body = json!({
            "id": spec.id,
            "name": spec.id,
            "mimeType": spec.mime_type,
            "size": spec.data.len().to_string(),
        });
        if let Some(md5) = spec.md5.lock().unwrap().clone() {
            body["md5Checksum"] = md5.into();
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

struct Media(FileSpec, Arc<Mutex<Vec<String>>>);

impl Respond for Media {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        assert_eq!(
            request
                .headers
                .get("accept-encoding")
                .map(|v| v.to_str().unwrap()),
            Some("identity")
        );
        let data = &self.0.data;
        let response = match request.headers.get("range") {
            Some(range) => {
                let range = range.to_str().unwrap().to_owned();
                self.1.lock().unwrap().push(range.clone());
                let (start, end) = range["bytes=".len()..].split_once('-').unwrap();
                let (start, end): (usize, usize) = (start.parse().unwrap(), end.parse().unwrap());
                ResponseTemplate::new(206)
                    .insert_header(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", data.len()).as_str(),
                    )
                    .set_body_bytes(data[start..=end].to_vec())
            }
            None => {
                self.1.lock().unwrap().push(String::new());
                ResponseTemplate::new(200).set_body_bytes(data.to_vec())
            }
        };
        response.set_delay(self.0.delay)
    }
}

/// Starting offsets of the `Range` headers recorded by [`FileSpec::mount`].
pub fn range_starts(seen: &Mutex<Vec<String>>) -> Vec<u64> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|range| {
            range["bytes=".len()..]
                .split('-')
                .next()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}
