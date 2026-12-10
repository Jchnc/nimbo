//! Persistence of transfers so they survive restarts.
//!
//! The engine only needs three operations, expressed by [`SessionStore`]. The
//! cache crate implements it over the `transfers` table (PLAN §3.6);
//! [`MemoryStore`] serves tests.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;

use futures::future::BoxFuture;
use jiff::Timestamp;
use nimbo_core::FileId;

use crate::error::StoreError;

/// Identifier of a transfer, allocated by the manager.
///
/// Ids grow monotonically and always fit in an `i64`, so a SQL `INTEGER`
/// primary key can hold them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransferId(pub u64);

impl fmt::Display for TransferId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Direction of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferKind {
    Upload,
    Download,
}

impl TransferKind {
    /// Stable lowercase name used for persistence.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Download => "download",
        }
    }

    /// Inverse of [`as_str`](Self::as_str).
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "upload" => Some(Self::Upload),
            "download" => Some(Self::Download),
            _ => None,
        }
    }
}

/// Lifecycle state of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferStatus {
    Queued,
    Active,
    Paused,
    Done,
    Error,
    Canceled,
}

impl TransferStatus {
    /// Stable lowercase name used for persistence.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Error => "error",
            Self::Canceled => "canceled",
        }
    }

    /// Inverse of [`as_str`](Self::as_str).
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "queued" => Self::Queued,
            "active" => Self::Active,
            "paused" => Self::Paused,
            "done" => Self::Done,
            "error" => Self::Error,
            "canceled" => Self::Canceled,
            _ => return None,
        })
    }

    /// Whether the transfer counts towards the "pending" total shown in the
    /// UI: everything that is neither done nor canceled.
    pub fn is_pending(self) -> bool {
        !matches!(self, Self::Done | Self::Canceled)
    }
}

impl fmt::Display for TransferStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One row of the `transfers` table.
#[derive(Debug, Clone, PartialEq)]
pub struct TransferRecord {
    pub id: TransferId,
    pub kind: TransferKind,
    /// Source file of an upload; final destination of a download.
    pub local_path: PathBuf,
    /// Drive folder an upload goes into.
    pub remote_parent_id: Option<FileId>,
    /// Source file of a download; the created file once an upload finished.
    pub remote_file_id: Option<FileId>,
    /// Display name.
    pub name: String,
    /// Size in bytes; `0` while unknown (exports).
    pub total_bytes: u64,
    pub done_bytes: u64,
    /// Resume state, opaque to the store.
    ///
    /// Uploads keep the resumable session URI here. It is a bearer secret and
    /// must not be logged. Downloads keep a small JSON document with the
    /// per-range progress.
    pub session_uri: Option<String>,
    pub status: TransferStatus,
    /// Human-readable failure reason when `status` is `Error`.
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Durable storage of [`TransferRecord`]s.
///
/// Methods are asynchronous so SQLite-backed implementations can move work to
/// a blocking thread. The engine saves a record on every state change and
/// after each uploaded chunk; save failures during a transfer are logged, not
/// fatal.
pub trait SessionStore: Send + Sync {
    /// Every stored record, in any order.
    fn load_all(&self) -> BoxFuture<'_, Result<Vec<TransferRecord>, StoreError>>;

    /// Inserts the record or replaces the one with the same id.
    fn save<'a>(&'a self, record: &'a TransferRecord) -> BoxFuture<'a, Result<(), StoreError>>;

    /// Deletes the record; removing an unknown id is not an error.
    fn remove(&self, id: TransferId) -> BoxFuture<'_, Result<(), StoreError>>;
}

/// A [`SessionStore`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct MemoryStore {
    records: Mutex<BTreeMap<TransferId, TransferRecord>>,
}

impl MemoryStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy of the stored records, ordered by id.
    pub fn records(&self) -> Vec<TransferRecord> {
        self.lock().values().cloned().collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<TransferId, TransferRecord>> {
        self.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl SessionStore for MemoryStore {
    fn load_all(&self) -> BoxFuture<'_, Result<Vec<TransferRecord>, StoreError>> {
        Box::pin(async move { Ok(self.records()) })
    }

    fn save<'a>(&'a self, record: &'a TransferRecord) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            self.lock().insert(record.id, record.clone());
            Ok(())
        })
    }

    fn remove(&self, id: TransferId) -> BoxFuture<'_, Result<(), StoreError>> {
        Box::pin(async move {
            self.lock().remove(&id);
            Ok(())
        })
    }
}
