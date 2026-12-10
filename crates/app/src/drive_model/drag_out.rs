//! Dragging entries out of the window to Explorer or the desktop.
//!
//! The drag starts as an internal one (to move entries into a folder). When
//! the pointer leaves the window it is handed to the operating system as a
//! native drag of virtual files; see [`crate::drag_out`].

use std::sync::Arc;
use std::time::Duration;

use futures::TryStreamExt as _;
use futures::future::BoxFuture;
use gpui_kit::{Context, Window};
use nimbo_cache::{CacheDb, ListOptions};
use nimbo_core::{FileEntry, FileId, View};
use nimbo_drive_api::{DriveClient, ListParams};
use nimbo_platform::DragEnd;
use nimbo_transfer::ContentSource;

use super::{DriveModel, LoadError};
use crate::drag_out::{DriveDrag, Lister, PlanError, PlanSlot, Report, plan};
use crate::services::Services;
use crate::theme::EnvExt;

/// The entries of the internal drag in progress, being prepared for the
/// moment it leaves the window.
pub(super) struct Outbound {
    slot: Arc<PlanSlot>,
    source: ContentSource,
    report: Arc<Report>,
}

/// Lists folders from the cache once it is complete, from Drive otherwise.
struct DriveLister {
    db: CacheDb,
    client: DriveClient,
    cached: bool,
}

impl Lister for DriveLister {
    fn children<'a>(&'a self, folder: &'a FileId) -> BoxFuture<'a, Result<Vec<FileEntry>, String>> {
        Box::pin(async move {
            if self.cached {
                let view = View::Folder(folder.clone());
                return self
                    .db
                    .call(move |db| db.list(&view, &ListOptions::default()))
                    .await
                    .map_err(|error| error.to_string());
            }
            let pages: Vec<_> = self
                .client
                .files_list(ListParams::children(folder))
                .try_collect()
                .await
                .map_err(|error| error.to_string())?;
            Ok(pages
                .into_iter()
                .flat_map(|page| page.files)
                .map(FileEntry::from)
                .collect())
        })
    }
}

impl DriveModel {
    /// An internal drag of `ids` began: starts listing what a drop in another
    /// application would receive, so it is ready by the time the pointer
    /// gets there.
    pub fn begin_drag_out(&mut self, ids: &[FileId], cx: &mut Context<Self>) {
        self.end_drag_out();
        let config = cx.env().config.drag_out.clone();
        if !nimbo_platform::drag_out_supported() || !config.enabled {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        let roots: Vec<FileEntry> = self
            .snapshot
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .cloned()
            .collect();
        if roots.is_empty() {
            return;
        }
        let source = account.transfers().content_source();
        let lister = DriveLister {
            db: account.db().clone(),
            client: account.client().clone(),
            // A cache that is still filling, or a shared drive, is not
            // complete; ask Drive instead. Fixtures have nothing else.
            cached: (self.initial_sync_done || !self.synced) && !self.is_remote_view(),
        };
        let slot = PlanSlot::new();
        let report = Arc::new(Report::default());
        let max_files = config.max_files as usize;
        {
            let (slot, source) = (Arc::clone(&slot), source.clone());
            // The receiver is not needed: the result goes to the slot.
            drop(cx.global::<Services>().spawn(async move {
                let name_of =
                    |entry: &FileEntry| source.file_name(&entry.name, &entry.mime_type).ok();
                let result = plan(&roots, &lister, &name_of, max_files, &|| {
                    slot.is_cancelled()
                })
                .await;
                slot.finish(result);
            }));
        }
        self.outbound = Some(Outbound {
            slot,
            source,
            report,
        });
    }

    /// The internal drag ended inside the window: nothing leaves it.
    pub fn end_drag_out(&mut self) {
        if let Some(outbound) = self.outbound.take() {
            outbound.slot.cancel();
        }
    }

    /// The pointer of the internal drag left the window: hands the entries
    /// to the operating system, once per drag.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Outbound {
            slot,
            source,
            report,
        }) = self.outbound.take()
        else {
            return;
        };
        let timeout = Duration::from_secs(u64::from(cx.env().config.drag_out.plan_timeout_s));
        let provider = Arc::new(DriveDrag::new(
            Arc::clone(&slot),
            source,
            cx.global::<Services>().handle(),
            Arc::clone(&report),
            timeout,
        ));
        tracing::debug!("the drag left the window; starting a native drag");
        let (finished, outcome) = futures::channel::oneshot::channel();
        let started = nimbo_platform::start_drag(provider, move |end| {
            tracing::debug!(?end, "the native drag ended");
            // The window may be gone by now; then nobody needs the outcome.
            let _ = finished.send(end);
        });
        // The system drag has the pointer from here on; the internal one
        // would otherwise wait for a button release it never sees.
        cx.stop_active_drag(window);
        match started {
            Ok(()) => cx
                .spawn(async move |this, cx| {
                    let Ok(end) = outcome.await else { return };
                    this.update(cx, |this, cx| {
                        this.drag_out_finished(end, &slot, &report, cx)
                    })
                    .ok();
                })
                .detach(),
            Err(error) => self.drag_out_failed(&error.to_string(), cx),
        }
    }

    fn drag_out_finished(
        &mut self,
        end: nimbo_platform::Result<DragEnd>,
        slot: &PlanSlot,
        report: &Report,
        cx: &mut Context<Self>,
    ) {
        if let Some(error) = report.plan_error() {
            return match error {
                PlanError::TooMany { limit } => {
                    let text = cx
                        .env()
                        .t_with("drag_out.too_many", &[("limit", &limit.to_string())]);
                    self.show_toast(super::ToastKind::Error, text, cx);
                }
                PlanError::Cancelled => {}
                other => self.drag_out_failed(&other.to_string(), cx),
            };
        }
        if let Some(error) = report.read_error() {
            let reason = match error {
                LoadError::Network => cx.env().t("error.network"),
                LoadError::Other(reason) => reason,
            };
            let text = cx
                .env()
                .t_with("drag_out.read_failed", &[("reason", &reason)]);
            return self.show_toast(super::ToastKind::Error, text, cx);
        }
        match end {
            Err(error) => self.drag_out_failed(&error.to_string(), cx),
            Ok(DragEnd::Dropped) => {
                let skipped = slot.planned().map_or(0, |planned| planned.skipped);
                if skipped > 0 {
                    let text = cx
                        .env()
                        .i18n
                        .plural_with("drag_out.skipped", skipped as u64, &[]);
                    self.show_toast(super::ToastKind::Info, text, cx);
                }
            }
            Ok(DragEnd::Cancelled) => {}
        }
    }

    fn drag_out_failed(&mut self, reason: &str, cx: &mut Context<Self>) {
        let text = cx.env().t_with("drag_out.failed", &[("reason", reason)]);
        self.show_toast(super::ToastKind::Error, text, cx);
    }
}
