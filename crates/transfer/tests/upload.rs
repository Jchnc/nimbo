#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use nimbo_core::FileId;
use nimbo_transfer::{SessionStore, TransferId, TransferKind, TransferRecord, TransferStatus};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

fn ranges(total: usize, specs: &[(usize, usize)]) -> Vec<String> {
    specs
        .iter()
        .map(|(start, end)| format!("bytes {start}-{end}/{total}"))
        .collect()
}

/// Writes `len` sample bytes to a file in the harness directory.
fn write_sample(h: &Harness, name: &str, len: usize) -> (std::path::PathBuf, Vec<u8>) {
    let data = sample(len);
    let path = h.dir.path().join(name);
    std::fs::write(&path, &data).unwrap();
    (path, data)
}

#[tokio::test]
async fn resumable_upload_sends_aligned_chunks() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    let (file, data) = write_sample(&h, "big.bin", 4 * CHUNK);
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    let done = wait_status(&mut rx, id, TransferStatus::Done).await;

    let total = 4 * CHUNK;
    assert_eq!(
        uploads.content_ranges(),
        ranges(
            total,
            &[
                (0, CHUNK - 1),
                (CHUNK, 2 * CHUNK - 1),
                (2 * CHUNK, 3 * CHUNK - 1),
                (3 * CHUNK, 4 * CHUNK - 1),
            ]
        )
    );
    assert_eq!(
        uploads.init_bodies(),
        [json!({"name": "big.bin", "parents": ["root-folder"]})]
    );
    assert_eq!(uploads.init_lengths(), [total.to_string()]);
    assert_eq!(uploads.received(), data);
    assert!(done.md5_verified);
    assert_eq!(
        (done.done_bytes, done.total_bytes),
        (total as u64, total as u64)
    );
    assert_eq!(done.progress(), Some(1.0));

    let record = &h.store.records()[0];
    assert_eq!(record.status, TransferStatus::Done);
    assert_eq!(record.remote_file_id, Some(FileId::new("uploaded-file")));
    assert_eq!(record.session_uri, None);
}

#[tokio::test]
async fn partial_308_resumes_from_the_range_header() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    uploads.fault(0, Fault::Partial(100_000));
    let (file, data) = write_sample(&h, "big.bin", 2 * CHUNK);
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;

    let total = 2 * CHUNK;
    assert_eq!(
        uploads.content_ranges(),
        ranges(
            total,
            &[
                (0, CHUNK - 1),
                (100_000, 100_000 + CHUNK - 1),
                (100_000 + CHUNK, total - 1),
            ]
        )
    );
    assert_eq!(uploads.received(), data);
}

#[tokio::test]
async fn server_error_triggers_an_offset_query_then_resumes() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    uploads.fault(1, Fault::Status(503));
    let (file, data) = write_sample(&h, "big.bin", 3 * CHUNK);
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    let done = wait_status(&mut rx, id, TransferStatus::Done).await;

    let total = 3 * CHUNK;
    let mut expected = ranges(total, &[(0, CHUNK - 1), (CHUNK, 2 * CHUNK - 1)]);
    expected.push(format!("bytes */{total}"));
    expected.extend(ranges(
        total,
        &[(CHUNK, 2 * CHUNK - 1), (2 * CHUNK, 3 * CHUNK - 1)],
    ));
    assert_eq!(uploads.content_ranges(), expected);
    assert_eq!(*h.sleeper.0.lock().unwrap(), 1);
    assert_eq!(uploads.received(), data);
    assert!(done.md5_verified);
}

#[tokio::test]
async fn expired_session_restarts_from_scratch() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    uploads.fault(1, Fault::Expired);
    let (file, data) = write_sample(&h, "big.bin", 2 * CHUNK);
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;

    assert_eq!(uploads.session_count(), 2);
    let total = 2 * CHUNK;
    assert_eq!(
        uploads.content_ranges(),
        ranges(
            total,
            &[
                (0, CHUNK - 1),
                (CHUNK, total - 1),
                (0, CHUNK - 1),
                (CHUNK, total - 1)
            ]
        )
    );
    assert_eq!(uploads.received(), data);
}

#[tokio::test]
async fn md5_mismatch_fails_the_transfer() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    uploads.wrong_md5();
    let (file, _) = write_sample(&h, "big.bin", 2 * CHUNK);
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    let failed = wait_status(&mut rx, id, TransferStatus::Error).await;

    assert!(failed.error.unwrap().contains("MD5 mismatch"));
    assert!(!failed.md5_verified);
    let record = &h.store.records()[0];
    assert_eq!(record.status, TransferStatus::Error);
    assert_eq!(
        record.session_uri, None,
        "a corrupt upload must not be resumed"
    );
}

/// Records multipart requests and answers like Drive.
type Captured = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

struct MultipartCapture {
    md5: String,
    seen: Captured,
}

impl Respond for MultipartCapture {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let content_type = request
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap();
        self.seen
            .lock()
            .unwrap()
            .push((content_type.to_owned(), request.body.clone()));
        ResponseTemplate::new(200).set_body_json(json!({
            "id": "small-file", "name": "small.bin", "md5Checksum": self.md5,
        }))
    }
}

#[tokio::test]
async fn small_files_use_a_single_multipart_request() {
    let h = harness().await;
    let (file, data) = write_sample(&h, "small.bin", 10 * KIB);
    let seen = Arc::new(Mutex::new(Vec::new()));
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "multipart"))
        .respond_with(MultipartCapture {
            md5: md5_hex(&data),
            seen: seen.clone(),
        })
        .expect(1)
        .mount(&h.server)
        .await;
    let mut rx = h.manager.subscribe();

    let id = h.manager.enqueue_upload(&file, &root()).await.unwrap();
    let done = wait_status(&mut rx, id, TransferStatus::Done).await;

    assert!(done.md5_verified);
    let seen = seen.lock().unwrap();
    let (content_type, body) = &seen[0];
    assert!(content_type.starts_with("multipart/related; boundary="));
    let text = String::from_utf8_lossy(body);
    assert!(text.contains(r#"{"name":"small.bin","parents":["root-folder"]}"#));
    assert!(
        body.windows(data.len())
            .any(|window| window == data.as_slice())
    );
}

#[tokio::test]
async fn saved_sessions_resume_after_a_restart() {
    let h = harness().await;
    let uploads = FakeUploads::mount(&h.server).await;
    let (file, data) = write_sample(&h, "big.bin", 4 * CHUNK);
    let session = uploads.preload(&data, 2 * CHUNK);
    let now = jiff::Timestamp::now();
    let record = TransferRecord {
        id: TransferId(7),
        kind: TransferKind::Upload,
        local_path: file,
        remote_parent_id: Some(root()),
        remote_file_id: None,
        name: "big.bin".to_owned(),
        total_bytes: data.len() as u64,
        done_bytes: 2 * CHUNK as u64,
        session_uri: Some(session),
        status: TransferStatus::Active,
        error: None,
        created_at: now,
        updated_at: now,
    };
    h.store.save(&record).await.unwrap();

    let manager = restarted(&h);
    let mut rx = manager.subscribe();
    assert_eq!(manager.restore().await.unwrap(), 1);
    let done = wait_status(&mut rx, TransferId(7), TransferStatus::Done).await;

    let total = 4 * CHUNK;
    let mut expected = vec![format!("bytes */{total}")];
    expected.extend(ranges(
        total,
        &[(2 * CHUNK, 3 * CHUNK - 1), (3 * CHUNK, 4 * CHUNK - 1)],
    ));
    assert_eq!(uploads.content_ranges(), expected);
    assert_eq!(uploads.session_count(), 1);
    assert_eq!(uploads.received(), data);
    assert!(
        done.md5_verified,
        "the hash must cover the part sent before the restart"
    );
}

/// Creates folders named after the request and remembers the order.
struct FolderCreator(Arc<Mutex<Vec<String>>>);

impl Respond for FolderCreator {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        let name = body["name"].as_str().unwrap().to_owned();
        self.0.lock().unwrap().push(format!(
            "{name} in {}",
            body["parents"][0].as_str().unwrap()
        ));
        ResponseTemplate::new(200).set_body_json(json!({
            "id": format!("id-{name}"),
            "name": name,
            "mimeType": "application/vnd.google-apps.folder",
        }))
    }
}

#[tokio::test]
async fn folders_are_mirrored_before_their_files_are_queued() {
    let h = harness().await;
    let created = Arc::new(Mutex::new(Vec::new()));
    Mock::given(method("POST"))
        .and(path("/drive/v3/files"))
        .respond_with(FolderCreator(created.clone()))
        .mount(&h.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "f", "name": "f"})))
        .mount(&h.server)
        .await;

    let tree = h.dir.path().join("photos");
    std::fs::create_dir_all(tree.join("sub")).unwrap();
    std::fs::write(tree.join("a.txt"), b"a").unwrap();
    std::fs::write(tree.join("sub").join("b.txt"), b"b").unwrap();
    let mut rx = h.manager.subscribe();

    let ids = h.manager.enqueue_uploads(&[tree], &root()).await.unwrap();
    assert_eq!(ids.len(), 2);
    for id in ids {
        wait_status(&mut rx, id, TransferStatus::Done).await;
    }

    assert_eq!(
        *created.lock().unwrap(),
        ["photos in root-folder", "sub in id-photos"]
    );
    let parent_of = |name: &str| {
        h.store
            .records()
            .into_iter()
            .find(|r| r.name == name)
            .and_then(|r| r.remote_parent_id)
            .map(|id| id.to_string())
    };
    assert_eq!(parent_of("a.txt").as_deref(), Some("id-photos"));
    assert_eq!(parent_of("b.txt").as_deref(), Some("id-sub"));
}
