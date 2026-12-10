#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::*;
use nimbo_core::FileEntry;
use nimbo_transfer::{
    SessionStore, TransferError, TransferEvent, TransferId, TransferKind, TransferRecord,
    TransferStatus,
};

fn entry(id: &str) -> FileEntry {
    FileEntry::new(id, format!("{id}.bin"), "application/octet-stream")
}

#[tokio::test]
async fn concurrency_never_exceeds_the_limit() {
    let mut config = test_config();
    config.max_concurrent = 2;
    let h = harness_with(config).await;
    let mut rx = h.manager.subscribe();
    for index in 0..5 {
        let spec = FileSpec::new(&format!("f{index}"), sample(4 * KIB))
            .delayed(Duration::from_millis(100));
        spec.mount(&h.server).await;
        h.manager
            .enqueue_download(&entry(&spec.id), h.dir.path())
            .await
            .unwrap();
    }

    let mut peak = 0;
    loop {
        let snapshot = rx.borrow_and_update().clone();
        assert!(snapshot.active <= 2, "{} active", snapshot.active);
        peak = peak.max(snapshot.active);
        if snapshot.transfers.len() == 5
            && snapshot
                .transfers
                .iter()
                .all(|t| t.status == TransferStatus::Done)
        {
            break;
        }
        tokio::time::timeout(WAIT, rx.changed())
            .await
            .unwrap()
            .unwrap();
    }
    assert_eq!(peak, 2);
    assert_eq!(h.manager.snapshot().pending, 0);
}

#[tokio::test]
async fn queued_transfers_can_be_paused_and_resumed() {
    let mut config = test_config();
    config.max_concurrent = 1;
    let h = harness_with(config).await;
    let mut rx = h.manager.subscribe();
    let mut ids = Vec::new();
    for name in ["first", "second"] {
        let spec = FileSpec::new(name, sample(4 * KIB)).delayed(Duration::from_millis(150));
        spec.mount(&h.server).await;
        ids.push(
            h.manager
                .enqueue_download(&entry(name), h.dir.path())
                .await
                .unwrap(),
        );
    }

    h.manager.pause(ids[1]).await.unwrap();
    wait_status(&mut rx, ids[0], TransferStatus::Done).await;
    assert_eq!(
        h.manager.snapshot().transfers[1].status,
        TransferStatus::Paused
    );
    assert!(!h.dir.path().join("second.bin").exists());
    assert_eq!(h.manager.snapshot().pending, 1);

    h.manager.resume(ids[1]).await.unwrap();
    wait_status(&mut rx, ids[1], TransferStatus::Done).await;
    assert!(h.dir.path().join("second.bin").exists());
}

#[tokio::test]
async fn cancel_aborts_and_deletes_partial_data() {
    let h = harness().await;
    let spec = FileSpec::new("slow", sample(CHUNK * 4)).delayed(Duration::from_secs(5));
    spec.mount(&h.server).await;
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry("slow"), h.dir.path())
        .await
        .unwrap();
    wait_status(&mut rx, id, TransferStatus::Active).await;
    let part = h.dir.path().join("slow.bin.part");
    tokio::time::timeout(WAIT, async {
        while !part.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    h.manager.cancel(id).await.unwrap();
    wait_status(&mut rx, id, TransferStatus::Canceled).await;

    // Cleanup runs right after the status is published.
    tokio::time::timeout(WAIT, async {
        while part.exists() || !h.store.records().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("partial file and stored record are removed");
    assert!(!h.dir.path().join("slow.bin").exists());
    assert_eq!(h.manager.snapshot().pending, 0);

    h.manager.clear_finished().await.unwrap();
    assert!(h.manager.snapshot().transfers.is_empty());
}

#[tokio::test]
async fn completion_is_announced_and_progress_is_reported() {
    let h = harness().await;
    let spec = FileSpec::new("a", sample(8 * KIB));
    spec.mount(&h.server).await;
    let mut events = h.manager.events();
    let mut rx = h.manager.subscribe();

    let id = h
        .manager
        .enqueue_download(&entry("a"), h.dir.path())
        .await
        .unwrap();
    let queued = wait_for(&mut rx, id, |_| true).await;
    assert_eq!(queued.kind, TransferKind::Download);
    assert_eq!(queued.name, "a.bin");
    wait_status(&mut rx, id, TransferStatus::Done).await;

    let event = tokio::time::timeout(WAIT, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(event, TransferEvent::Completed { id: done, kind: TransferKind::Download, .. } if done == id)
    );
}

#[tokio::test]
async fn failures_carry_a_reason_and_commands_validate_state() {
    let h = harness().await;
    let mut rx = h.manager.subscribe();
    // No mock for this file: Drive answers 404.
    let id = h
        .manager
        .enqueue_download(&entry("ghost"), h.dir.path())
        .await
        .unwrap();
    let failed = wait_status(&mut rx, id, TransferStatus::Error).await;
    assert!(failed.error.unwrap().contains("not found"));

    assert!(matches!(
        h.manager.pause(id).await,
        Err(TransferError::InvalidState { .. })
    ));
    assert!(matches!(
        h.manager.cancel(TransferId(999)).await,
        Err(TransferError::UnknownTransfer(_))
    ));
}

#[tokio::test]
async fn restore_prunes_finished_records_and_keeps_failed_ones() {
    let h = harness().await;
    let now = jiff::Timestamp::now();
    for (id, status) in [
        (3, TransferStatus::Done),
        (4, TransferStatus::Canceled),
        (5, TransferStatus::Error),
    ] {
        let record = TransferRecord {
            id: TransferId(id),
            kind: TransferKind::Download,
            local_path: h.dir.path().join(format!("{id}.bin")),
            remote_parent_id: None,
            remote_file_id: Some(format!("f{id}").into()),
            name: format!("{id}.bin"),
            total_bytes: 10,
            done_bytes: 0,
            session_uri: None,
            status,
            error: (status == TransferStatus::Error).then(|| "boom".to_owned()),
            created_at: now,
            updated_at: now,
        };
        h.store.save(&record).await.unwrap();
    }

    let manager = restarted(&h);
    assert_eq!(manager.restore().await.unwrap(), 1);

    let snapshot = manager.snapshot();
    assert_eq!(snapshot.transfers.len(), 1);
    assert_eq!(snapshot.transfers[0].error.as_deref(), Some("boom"));
    assert_eq!(h.store.records().len(), 1);

    // New ids continue after the highest stored one.
    let spec = FileSpec::new("n", sample(KIB));
    spec.mount(&h.server).await;
    let id = manager
        .enqueue_download(&entry("n"), h.dir.path())
        .await
        .unwrap();
    assert_eq!(id, TransferId(6));
}
