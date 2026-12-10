//! The view of a running transfer handed to the upload and download code.

use std::sync::Arc;

use nimbo_drive_api::DriveClient;
use tokio::sync::watch;

use crate::config::ManagerConfig;
use crate::error::TransferError;
use crate::manager::Inner;
use crate::queue::Signal;
use crate::store::{TransferId, TransferRecord};

/// How a transfer run ended without failing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Done {
        md5_verified: bool,
    },
    /// Stopped on request; resume state is saved.
    Paused,
}

/// Handle through which a running transfer reads and updates its own record.
///
/// Cheap to clone, so concurrent workers of one transfer can share it.
#[derive(Clone)]
pub(crate) struct Job {
    pub id: TransferId,
    pub client: DriveClient,
    pub config: Arc<ManagerConfig>,
    host: Arc<Inner>,
    control: watch::Receiver<Signal>,
}

impl Job {
    pub fn new(id: TransferId, host: Arc<Inner>, control: watch::Receiver<Signal>) -> Self {
        Self {
            id,
            client: host.client.clone(),
            config: Arc::clone(&host.config),
            host,
            control,
        }
    }

    /// A copy of the transfer's current record.
    pub fn record(&self) -> Result<TransferRecord, TransferError> {
        self.host.read_record(self.id)
    }

    /// Mutates the in-memory record. Call [`persist`](Self::persist) to save it.
    pub fn update(&self, change: impl FnOnce(&mut TransferRecord)) {
        self.host.update_record(self.id, change);
    }

    /// Reports the cumulative bytes moved, feeding progress and speed.
    pub fn progress(&self, done_bytes: u64) {
        self.host.report_progress(self.id, done_bytes);
    }

    /// Saves the current record. Failures are logged, not fatal.
    pub async fn persist(&self) {
        self.host.persist(self.id).await;
    }

    /// Whether the user asked to pause; checked between chunks and ranges.
    pub fn pause_requested(&self) -> bool {
        *self.control.borrow() == Signal::Pause
    }
}
