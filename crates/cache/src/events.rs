//! Events published by the sync engine.

use std::sync::Arc;

use nimbo_core::FileId;
use nimbo_drive_api::model::StorageQuota;

use crate::SyncError;

/// Something the UI may want to react to. Delivered over a broadcast channel,
/// so a slow subscriber can lag and miss events; re-querying the cache on any
/// event is always safe.
#[derive(Debug, Clone)]
pub enum SyncEvent {
    /// The children of this folder changed in the cache.
    FolderUpdated(FileId),
    /// Initial indexing is running; `indexed` files are cached so far. Views
    /// that depend on the whole drive (Recent, Starred, ...) may be refreshed.
    Progress { indexed: u64 },
    /// The first full listing completed.
    InitialSyncDone,
    /// An incremental sync changed the cache. Fired once per non-empty batch,
    /// after the per-folder [`FolderUpdated`](Self::FolderUpdated) events, so
    /// virtual views (Recent, Starred, Trash, ...) can refresh.
    ChangesApplied,
    /// The storage quota was (re)read.
    QuotaUpdated(StorageQuota),
    /// A sync attempt failed; the engine retries on the next poll.
    Error(Arc<SyncError>),
}
