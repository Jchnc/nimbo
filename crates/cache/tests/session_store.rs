//! The cache as the transfer manager's session store across a restart.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use nimbo_cache::CacheDb;
use nimbo_config::Export;
use nimbo_drive_api::{ClientConfig, DriveClient, RetryPolicy, TokenFuture, TokenProvider};
use nimbo_transfer::{
    ChunkSize, ManagerConfig, SessionStore, TransferId, TransferKind, TransferManager,
    TransferRecord, TransferStatus,
};

struct NoToken;

impl TokenProvider for NoToken {
    fn access_token(&self) -> TokenFuture<'_> {
        Box::pin(async { Ok("unused".to_owned()) })
    }

    fn invalidate(&self) {}
}

fn manager(db: CacheDb) -> TransferManager {
    let config = ClientConfig {
        user_agent: "nimbo-test/0.0.0".to_owned(),
        page_size: 100,
        retry: RetryPolicy::new(1, Duration::from_millis(1), Duration::from_millis(1)),
        timeout: None,
    };
    let client = DriveClient::new(config, Arc::new(NoToken)).unwrap();
    TransferManager::new(client, Arc::new(db), manager_config())
}

fn record(id: u64, status: TransferStatus) -> TransferRecord {
    let now = Timestamp::from_millisecond(1_700_000_000_000).unwrap();
    TransferRecord {
        id: TransferId(id),
        kind: TransferKind::Upload,
        local_path: Path::new("C:/data/file.bin").to_owned(),
        remote_parent_id: None,
        remote_file_id: None,
        name: format!("file-{id}.bin"),
        total_bytes: 1024,
        done_bytes: 512,
        session_uri: Some("https://upload.example/session".to_owned()),
        status,
        error: None,
        created_at: now,
        updated_at: now,
    }
}

#[tokio::test]
async fn manager_restores_records_after_reopening_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");

    let db = CacheDb::open(&path).unwrap();
    db.save(&record(4, TransferStatus::Paused)).await.unwrap();
    db.save(&record(9, TransferStatus::Error)).await.unwrap();
    db.save(&record(10, TransferStatus::Done)).await.unwrap();
    drop(db);

    let db = CacheDb::open(&path).unwrap();
    let manager = manager(db.clone());
    assert_eq!(manager.restore().await.unwrap(), 2);

    let snapshot = manager.snapshot();
    let mut restored: Vec<_> = snapshot
        .transfers
        .iter()
        .map(|t| (t.id, t.status, t.done_bytes))
        .collect();
    restored.sort_by_key(|&(id, ..)| id);
    assert_eq!(
        restored,
        [
            (TransferId(4), TransferStatus::Paused, 512),
            (TransferId(9), TransferStatus::Error, 512),
        ]
    );

    let remaining: Vec<_> = db.load_all().await.unwrap().iter().map(|r| r.id).collect();
    assert_eq!(
        remaining,
        [TransferId(4), TransferId(9)],
        "finished one pruned"
    );
}

fn manager_config() -> ManagerConfig {
    ManagerConfig {
        max_concurrent: 1,
        chunk_size: ChunkSize::from_bytes(256 * 1024),
        simple_upload_max: 64 * 1024,
        parallel_download_min: 512 * 1024,
        parallel_download_parts: 2,
        checkpoint_interval: Duration::ZERO,
        speed_window: Duration::from_secs(3),
        progress_interval: Duration::from_millis(50),
        export: Export {
            document: "docx".to_owned(),
            spreadsheet: "xlsx".to_owned(),
            presentation: "pptx".to_owned(),
            drawing: "png".to_owned(),
        },
    }
}
