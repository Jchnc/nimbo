#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::*;
use nimbo_core::FileEntry;
use nimbo_transfer::TransferStatus;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

fn entry(spec: &FileSpec) -> FileEntry {
    FileEntry::new(
        spec.id.as_str(),
        format!("{}.bin", spec.id),
        spec.mime_type.as_str(),
    )
}

#[tokio::test]
async fn large_files_download_in_parallel_ranges_and_verify_md5() {
    let h = harness().await;
    let spec = FileSpec::new("big", sample(CHUNK * 4));
    let seen = spec.mount(&h.server).await;
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry(&spec), h.dir.path())
        .await
        .unwrap();
    let done = wait_status(&mut rx, id, TransferStatus::Done).await;

    let target = h.dir.path().join("big.bin");
    assert_eq!(std::fs::read(&target).unwrap(), *spec.data);
    assert!(!h.dir.path().join("big.bin.part").exists());
    assert!(done.md5_verified);
    assert_eq!(done.total_bytes, spec.data.len() as u64);

    let mut starts = range_starts(&seen);
    starts.sort_unstable();
    let quarter = CHUNK as u64;
    assert_eq!(starts, [0, quarter, 2 * quarter, 3 * quarter]);
}

#[tokio::test]
async fn small_files_use_a_single_range() {
    let h = harness().await;
    let spec = FileSpec::new("tiny", sample(10 * KIB));
    let seen = spec.mount(&h.server).await;
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry(&spec), h.dir.path())
        .await
        .unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;

    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        std::fs::read(h.dir.path().join("tiny.bin")).unwrap(),
        *spec.data
    );
}

#[tokio::test]
async fn md5_mismatch_fails_and_removes_the_partial_file() {
    let h = harness().await;
    let spec = FileSpec::new("bad", sample(CHUNK));
    *spec.md5.lock().unwrap() = Some("0".repeat(32));
    spec.mount(&h.server).await;
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry(&spec), h.dir.path())
        .await
        .unwrap();
    let failed = wait_status(&mut rx, id, TransferStatus::Error).await;

    assert!(failed.error.unwrap().contains("MD5 mismatch"));
    assert!(!h.dir.path().join("bad.bin").exists());
    assert!(!h.dir.path().join("bad.bin.part").exists());

    // The failure is retryable once Drive reports the right checksum.
    *spec.md5.lock().unwrap() = Some(md5_hex(&spec.data));
    h.manager.retry(id).await.unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;
    assert_eq!(
        std::fs::read(h.dir.path().join("bad.bin")).unwrap(),
        *spec.data
    );
}

#[tokio::test]
async fn paused_downloads_resume_after_a_restart() {
    let h = harness().await;
    let spec = FileSpec::new("big", sample(CHUNK * 4)).delayed(Duration::from_millis(300));
    let seen = spec.mount(&h.server).await;
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry(&spec), h.dir.path())
        .await
        .unwrap();
    wait_status(&mut rx, id, TransferStatus::Active).await;
    // Pause while the delayed range responses are in flight.
    tokio::time::timeout(WAIT, async {
        while seen.lock().unwrap().len() < 4 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    h.manager.pause(id).await.unwrap();
    let paused = wait_status(&mut rx, id, TransferStatus::Paused).await;
    assert!(paused.done_bytes > 0, "the in-flight data is kept");
    assert!(h.dir.path().join("big.bin.part").exists());
    assert!(h.store.records()[0].session_uri.is_some());
    let requests_before = seen.lock().unwrap().len();

    // New manager instance, same store: what a restart looks like.
    let manager = restarted(&h);
    let mut rx = manager.subscribe();
    assert_eq!(manager.restore().await.unwrap(), 1);
    assert_eq!(
        manager.snapshot().transfers[0].status,
        TransferStatus::Paused
    );
    manager.resume(id).await.unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;

    assert_eq!(
        std::fs::read(h.dir.path().join("big.bin")).unwrap(),
        *spec.data
    );
    let starts = range_starts(&seen);
    let boundaries = [0, 262_144, 524_288, 786_432];
    assert!(
        starts[requests_before..]
            .iter()
            .any(|start| !boundaries.contains(start)),
        "resumed ranges continue mid-range: {starts:?}"
    );
}

#[tokio::test]
async fn native_google_docs_are_exported_in_the_configured_format() {
    let h = harness().await;
    let mut spec = FileSpec::new("doc", Vec::new());
    spec.mime_type = "application/vnd.google-apps.document".to_owned();
    spec.mount(&h.server).await;
    let exported = b"PK exported document bytes".to_vec();
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/doc/export"))
        .and(query_param(
            "mimeType",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(exported.clone()))
        .expect(1)
        .mount(&h.server)
        .await;
    let mut rx = h.manager.subscribe();

    let file = FileEntry::new("doc", "Plan", "application/vnd.google-apps.document");
    let id = h
        .manager
        .enqueue_download(&file, h.dir.path())
        .await
        .unwrap();
    let done = wait_status(&mut rx, id, TransferStatus::Done).await;

    assert_eq!(
        std::fs::read(h.dir.path().join("Plan.docx")).unwrap(),
        exported
    );
    assert!(!done.md5_verified);
    assert_eq!(done.total_bytes, exported.len() as u64);
    assert!(!h.dir.path().join("Plan.docx.part").exists());
}

#[tokio::test]
async fn taken_names_get_a_counter() {
    let h = harness().await;
    let spec = FileSpec::new("a", sample(KIB));
    spec.mount(&h.server).await;
    std::fs::write(h.dir.path().join("a.bin"), b"mine").unwrap();
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry(&spec), h.dir.path())
        .await
        .unwrap();
    wait_status(&mut rx, id, TransferStatus::Done).await;

    assert_eq!(std::fs::read(h.dir.path().join("a.bin")).unwrap(), b"mine");
    assert_eq!(
        std::fs::read(h.dir.path().join("a (1).bin")).unwrap(),
        *spec.data
    );
}
