//! In-memory queue state: entries, ordering and concurrency accounting.
//!
//! Pure bookkeeping with no I/O; the manager drives it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use nimbo_core::eta;
use tokio::sync::watch;

use crate::event::{QueueSnapshot, TransferSnapshot};
use crate::progress::SpeedMeter;
use crate::store::{TransferId, TransferRecord, TransferStatus};

/// Command sent to a running transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Run,
    /// Stop after the in-flight chunk or range, keeping resume state.
    Pause,
    /// Abort immediately.
    Cancel,
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub record: TransferRecord,
    pub meter: SpeedMeter,
    pub md5_verified: bool,
    /// Present while a task runs the transfer.
    pub control: Option<watch::Sender<Signal>>,
}

impl Entry {
    fn snapshot(&self, now: Instant) -> TransferSnapshot {
        let record = &self.record;
        let active = record.status == TransferStatus::Active;
        let bytes_per_second = if active { self.meter.rate(now) } else { 0 };
        let remaining = record.total_bytes.saturating_sub(record.done_bytes);
        TransferSnapshot {
            id: record.id,
            kind: record.kind,
            name: record.name.clone(),
            local_path: record.local_path.clone(),
            status: record.status,
            done_bytes: record.done_bytes,
            total_bytes: record.total_bytes,
            bytes_per_second,
            eta: (active && record.total_bytes > 0)
                .then(|| eta(remaining, bytes_per_second))
                .flatten(),
            md5_verified: self.md5_verified,
            error: record.error.clone(),
        }
    }
}

/// A transfer picked to run.
pub(crate) struct Started {
    pub id: TransferId,
    pub control: watch::Receiver<Signal>,
}

#[derive(Debug)]
pub(crate) struct Queue {
    entries: BTreeMap<TransferId, Entry>,
    speed_window: Duration,
}

impl Queue {
    pub fn new(speed_window: Duration) -> Self {
        Self {
            entries: BTreeMap::new(),
            speed_window,
        }
    }

    pub fn insert(&mut self, record: TransferRecord) {
        let meter = SpeedMeter::new(self.speed_window);
        self.entries.insert(
            record.id,
            Entry {
                record,
                meter,
                md5_verified: false,
                control: None,
            },
        );
    }

    pub fn get(&self, id: TransferId) -> Option<&Entry> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: TransferId) -> Option<&mut Entry> {
        self.entries.get_mut(&id)
    }

    pub fn remove(&mut self, id: TransferId) -> Option<Entry> {
        self.entries.remove(&id)
    }

    pub fn contains_path(&self, path: &std::path::Path) -> bool {
        self.entries
            .values()
            .any(|entry| entry.record.local_path == path)
    }

    pub fn ids_with_status(&self, status: TransferStatus) -> Vec<TransferId> {
        self.entries
            .values()
            .filter(|entry| entry.record.status == status)
            .map(|entry| entry.record.id)
            .collect()
    }

    pub fn active_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.record.status == TransferStatus::Active)
            .count()
    }

    /// Activates the oldest queued transfer if fewer than `max_concurrent`
    /// are running.
    pub fn start_next(&mut self, max_concurrent: usize, now: Instant) -> Option<Started> {
        if self.active_count() >= max_concurrent {
            return None;
        }
        let entry = self
            .entries
            .values_mut()
            .find(|entry| entry.record.status == TransferStatus::Queued)?;
        let (sender, control) = watch::channel(Signal::Run);
        entry.record.status = TransferStatus::Active;
        entry.record.error = None;
        entry.control = Some(sender);
        entry.meter.reset(now, entry.record.done_bytes);
        Some(Started {
            id: entry.record.id,
            control,
        })
    }

    pub fn snapshot(&self, now: Instant) -> QueueSnapshot {
        let transfers: Vec<_> = self
            .entries
            .values()
            .map(|entry| entry.snapshot(now))
            .collect();
        QueueSnapshot {
            pending: transfers
                .iter()
                .filter(|transfer| transfer.status.is_pending())
                .count(),
            active: transfers
                .iter()
                .filter(|transfer| transfer.status == TransferStatus::Active)
                .count(),
            bytes_per_second: transfers
                .iter()
                .map(|transfer| transfer.bytes_per_second)
                .sum(),
            transfers,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use jiff::Timestamp;

    use super::*;
    use crate::store::TransferKind;

    fn record(id: u64) -> TransferRecord {
        TransferRecord {
            id: TransferId(id),
            kind: TransferKind::Upload,
            local_path: PathBuf::from(format!("/tmp/{id}")),
            remote_parent_id: None,
            remote_file_id: None,
            name: format!("file{id}"),
            total_bytes: 100,
            done_bytes: 0,
            session_uri: None,
            status: TransferStatus::Queued,
            error: None,
            created_at: Timestamp::UNIX_EPOCH,
            updated_at: Timestamp::UNIX_EPOCH,
        }
    }

    #[test]
    fn starts_in_fifo_order_up_to_the_limit() {
        let now = Instant::now();
        let mut queue = Queue::new(Duration::from_secs(3));
        for id in 1..=3 {
            queue.insert(record(id));
        }
        assert_eq!(queue.start_next(2, now).map(|s| s.id), Some(TransferId(1)));
        assert_eq!(queue.start_next(2, now).map(|s| s.id), Some(TransferId(2)));
        assert!(queue.start_next(2, now).is_none());
    }

    #[test]
    fn pending_excludes_done_and_canceled() {
        let mut queue = Queue::new(Duration::from_secs(3));
        for id in 1..=4 {
            queue.insert(record(id));
        }
        for (id, status) in [
            (2, TransferStatus::Done),
            (3, TransferStatus::Canceled),
            (4, TransferStatus::Error),
        ] {
            if let Some(entry) = queue.get_mut(TransferId(id)) {
                entry.record.status = status;
            }
        }
        let snapshot = queue.snapshot(Instant::now());
        assert_eq!(snapshot.pending, 2);
        assert_eq!(snapshot.active, 0);
    }
}
