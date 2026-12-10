//! Reacting to the sync engine: events that refresh the listing, the storage
//! quota and the window-focus poll.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{Context, Task};
use nimbo_cache::SyncEvent;
use nimbo_drive_api::model::StorageQuota;
use tokio::sync::broadcast::error::RecvError;

use super::{DriveModel, LoadError, Status};
use crate::account_services::AccountServices;
use crate::state::Storage;
use crate::theme::EnvExt;

/// The quota as the sidebar shows it; `None` while Drive reports no usage.
pub(super) fn storage_from(quota: &StorageQuota) -> Storage {
    Storage {
        used: quota.usage.unwrap_or(0),
        total: quota.limit,
    }
}

impl DriveModel {
    /// Forwards the engine's events to the model. Events can be missed when
    /// the UI lags; that only costs a reload, which is always safe.
    pub(super) fn start_pump(
        &self,
        services: &Arc<AccountServices>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let mut events = services.sync_events()?;
        Some(cx.spawn(async move |this, cx| {
            loop {
                let event = match events.recv().await {
                    Ok(event) => Some(event),
                    Err(RecvError::Lagged(_)) => None,
                    Err(RecvError::Closed) => break,
                };
                if this
                    .update(cx, |this, cx| this.sync_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        }))
    }

    /// Re-reads the quota the engine last published.
    fn refresh_quota_from_engine(&mut self) {
        if let Some(quota) = self.account.as_ref().and_then(|account| account.quota()) {
            self.quota = Some(storage_from(&quota));
        }
    }

    fn sync_event(&mut self, event: Option<SyncEvent>, cx: &mut Context<Self>) {
        let Some(event) = event else {
            // A quota update may have been among the missed events.
            self.refresh_quota_from_engine();
            self.reload(cx);
            self.refresh_breakdown(cx);
            return;
        };
        match event {
            SyncEvent::FolderUpdated(folder) => {
                if self.watched.contains(&folder) {
                    self.reload(cx);
                }
            }
            SyncEvent::Progress { .. } => {
                let interval = Duration::from_millis(cx.env().config.sync.progress_refresh_ms);
                let due = self
                    .last_progress_reload
                    .is_none_or(|last| last.elapsed() >= interval);
                if due && !self.is_remote_view() {
                    self.last_progress_reload = Some(Instant::now());
                    self.reload(cx);
                    self.refresh_breakdown(cx);
                }
            }
            SyncEvent::InitialSyncDone => {
                self.initial_sync_done = true;
                self.reload(cx);
                self.refresh_breakdown(cx);
            }
            SyncEvent::ChangesApplied => {
                self.reload(cx);
                self.refresh_breakdown(cx);
            }
            SyncEvent::QuotaUpdated(quota) => {
                self.quota = Some(storage_from(&quota));
                cx.notify();
            }
            SyncEvent::Error(error) => {
                tracing::warn!(%error, "sync failed");
                // Only worth interrupting the user while there is nothing to show.
                if self.status == Status::Loading {
                    let failure = LoadError::from(error.as_ref());
                    self.status = Status::Failed(failure);
                    cx.notify();
                }
            }
        }
    }
}
