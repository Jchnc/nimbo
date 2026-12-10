//! What the UI observes: queue snapshots and discrete completion events.
//!
//! The manager publishes the whole queue as an [`Arc<QueueSnapshot>`] on a
//! `tokio::sync::watch` channel, at most once per progress interval while
//! anything is active and immediately on every state change. A watch receiver
//! always yields the latest state, so a slow UI never has to replay history.
//! Discrete [`TransferEvent`]s are for reactions such as refreshing a folder
//! listing after an upload.

use std::path::PathBuf;

use nimbo_core::{Eta, FileId};

use crate::store::{TransferId, TransferKind, TransferStatus};

/// Display state of one transfer.
#[derive(Debug, Clone, PartialEq)]
pub struct TransferSnapshot {
    pub id: TransferId,
    pub kind: TransferKind,
    pub name: String,
    pub local_path: PathBuf,
    pub status: TransferStatus,
    pub done_bytes: u64,
    /// `0` while unknown (Google-native exports).
    pub total_bytes: u64,
    /// Speed over the configured moving window; `0` unless active.
    pub bytes_per_second: u64,
    /// Time remaining at the current speed; `None` when it cannot be known.
    pub eta: Option<Eta>,
    /// Whether the transferred data was checked against Drive's MD5.
    pub md5_verified: bool,
    /// Failure reason when `status` is [`TransferStatus::Error`].
    pub error: Option<String>,
}

impl TransferSnapshot {
    /// Completed fraction in `0.0..=1.0`, or `None` if the total is unknown.
    pub fn progress(&self) -> Option<f64> {
        if self.status == TransferStatus::Done {
            return Some(1.0);
        }
        (self.total_bytes > 0)
            .then(|| (self.done_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0))
    }
}

/// The whole queue at one instant, in enqueue order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueSnapshot {
    pub transfers: Vec<TransferSnapshot>,
    /// Transfers that are neither done nor canceled (see
    /// [`TransferStatus::is_pending`]).
    pub pending: usize,
    pub active: usize,
    /// Combined speed of all active transfers.
    pub bytes_per_second: u64,
}

/// A transfer reached a terminal state.
#[derive(Debug, Clone, PartialEq)]
pub enum TransferEvent {
    /// Finished successfully.
    Completed {
        id: TransferId,
        kind: TransferKind,
        /// The created file for uploads, the source file for downloads.
        remote_file_id: Option<FileId>,
    },
    /// Stopped with an error; it can be retried.
    Failed { id: TransferId, reason: String },
}
