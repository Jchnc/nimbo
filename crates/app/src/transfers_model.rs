//! The UI side of the transfer queue: the latest queue snapshot of the active
//! account, the commands the transfers panel issues, and the state of the
//! file-drop overlay.
//!
//! # Integration points
//!
//! * **Manager:** whoever owns the active account calls
//!   [`TransfersModel::attach`] with that account's [`TransferManager`] when
//!   it becomes active, and [`TransfersModel::detach`] when it is switched
//!   away or signed out. Until a manager is attached the queue is empty and
//!   uploads are ignored.
//! * **Upload target:** [`upload_destination`] is the one place that decides
//!   which Drive folder an upload goes to.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use nimbo_core::{FileId, View};
use nimbo_transfer::{
    QueueSnapshot, TransferError, TransferId, TransferManager, TransferSnapshot, TransferStatus,
};

use crate::services::Services;
use crate::state::ShellState;
use crate::theme::Env;
use crate::transfer_text::bar_fraction;

/// Drive's alias for the My Drive root folder.
const MY_DRIVE_ROOT: &str = "root";

/// Bars that moved less than this are not animated.
const BAR_EPSILON: f32 = 1e-4;

/// Where uploads go: the folder to create files in and the name to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadDestination {
    pub parent: FileId,
    pub label: String,
}

impl UploadDestination {
    /// The destination for `view`. Special views have no folder of their
    /// own, so they upload to My Drive. `folder_name` is the name of the
    /// current folder when the view is one.
    fn for_view(view: &View, folder_name: Option<&str>, fallback_label: &str) -> Self {
        match view.upload_parent() {
            Some(id) => Self {
                parent: id.clone(),
                label: folder_name.unwrap_or(fallback_label).to_owned(),
            },
            None => Self {
                parent: FileId::new(MY_DRIVE_ROOT),
                label: fallback_label.to_owned(),
            },
        }
    }
}

/// Integration point: the folder an upload started now lands in.
pub fn upload_destination(shell: &ShellState, env: &Env) -> UploadDestination {
    let name = shell.current_folder().map(|folder| folder.name.as_str());
    let fallback = if shell.view().upload_parent().is_some() {
        env.t("common.none")
    } else {
        env.t("sidebar.my_drive")
    };
    UploadDestination::for_view(shell.view(), name, &fallback)
}

/// How a progress bar moves to its latest value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarMotion {
    pub from: f32,
    pub to: f32,
    /// Changes whenever the target does, restarting the animation.
    pub generation: u32,
}

/// Where an operating-system file drag over the content panel stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragState {
    #[default]
    Idle,
    /// A drag is over the panel and the overlay is shown.
    Over,
    /// The user cancelled the overlay; it stays hidden until the drag ends.
    Dismissed,
}

#[derive(Debug)]
pub struct TransfersModel {
    manager: Option<TransferManager>,
    snapshot: Arc<QueueSnapshot>,
    bars: HashMap<TransferId, BarMotion>,
    drag: DragState,
    /// Forwards queue changes; dropping it stops the forwarding.
    watcher: Option<Task<()>>,
}

#[derive(Debug)]
struct Handle(Entity<TransfersModel>);

impl Global for Handle {}

impl TransfersModel {
    /// Creates the model and registers it for the whole app.
    pub fn install(cx: &mut App) {
        let model = cx.new(|_| Self {
            manager: None,
            snapshot: Arc::default(),
            bars: HashMap::new(),
            drag: DragState::Idle,
            watcher: None,
        });
        cx.set_global(Handle(model));
    }

    /// The app-wide model. [`install`](Self::install) must have run.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Handle>().0.clone()
    }

    /// Starts showing and controlling `manager`'s queue, replacing any
    /// previous one.
    pub fn attach(&mut self, manager: TransferManager, cx: &mut Context<Self>) {
        self.detach(cx);
        let mut changes = manager.subscribe();
        self.apply(manager.snapshot(), cx);
        self.manager = Some(manager);
        self.watcher = Some(cx.spawn(async move |this, cx| {
            // Waits on the channel; the UI thread is only woken by changes.
            while changes.changed().await.is_ok() {
                let snapshot = changes.borrow_and_update().clone();
                if this
                    .update(cx, |this, cx| this.apply(snapshot, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Forgets the attached manager and empties the queue.
    pub fn detach(&mut self, cx: &mut Context<Self>) {
        self.watcher = None;
        if self.manager.take().is_some() {
            self.bars.clear();
            self.snapshot = Arc::default();
            cx.notify();
        }
    }

    /// Takes a new queue state and plans the bar animations.
    fn apply(&mut self, snapshot: Arc<QueueSnapshot>, cx: &mut Context<Self>) {
        let mut seen = Vec::with_capacity(snapshot.transfers.len());
        for transfer in snapshot.transfers.iter().filter(|t| is_listed(t)) {
            seen.push(transfer.id);
            let target = bar_fraction(transfer);
            match self.bars.get_mut(&transfer.id) {
                Some(bar) if (bar.to - target).abs() > BAR_EPSILON => {
                    *bar = BarMotion {
                        from: bar.to,
                        to: target,
                        generation: bar.generation.wrapping_add(1),
                    };
                }
                Some(_) => {}
                None => {
                    let still = BarMotion {
                        from: target,
                        to: target,
                        generation: 0,
                    };
                    self.bars.insert(transfer.id, still);
                }
            }
        }
        self.bars.retain(|id, _| seen.contains(id));
        self.snapshot = snapshot;
        cx.notify();
    }

    /// The transfers the panel lists, in queue order.
    pub fn listed(&self) -> impl Iterator<Item = &TransferSnapshot> {
        self.snapshot.transfers.iter().filter(|t| is_listed(t))
    }

    pub fn queue(&self) -> &QueueSnapshot {
        &self.snapshot
    }

    /// Transfers that have not finished; the header badge shows this.
    pub fn pending(&self) -> usize {
        self.snapshot.pending
    }

    pub fn bar(&self, id: TransferId) -> Option<BarMotion> {
        self.bars.get(&id).copied()
    }

    /// The button on a transfer's row: pauses an active one, resumes a
    /// paused one and retries a failed one.
    pub fn press_action(&mut self, id: TransferId, cx: &mut Context<Self>) {
        let Some(status) = self.listed().find(|t| t.id == id).map(|t| t.status) else {
            return;
        };
        match status {
            TransferStatus::Active => {
                self.command(cx, "pause", move |manager| async move {
                    manager.pause(id).await
                });
            }
            TransferStatus::Paused => {
                self.command(cx, "resume", move |manager| async move {
                    manager.resume(id).await
                });
            }
            TransferStatus::Error => self.retry(id, cx),
            TransferStatus::Queued | TransferStatus::Done | TransferStatus::Canceled => {}
        }
    }

    pub fn retry(&mut self, id: TransferId, cx: &mut Context<Self>) {
        self.command(cx, "retry", move |manager| async move {
            manager.retry(id).await
        });
    }

    /// Queues files and folders for upload into `destination`.
    pub fn upload(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        destination: UploadDestination,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.command(cx, "upload", move |manager| async move {
            manager
                .enqueue_uploads(&paths, &destination.parent)
                .await
                .map(|_| ())
        });
    }

    /// Runs a manager operation on the services runtime. Failures are
    /// logged: the queue snapshot already reflects each transfer's state.
    fn command<F, Fut>(&self, cx: &mut Context<Self>, name: &'static str, operation: F)
    where
        F: FnOnce(TransferManager) -> Fut,
        Fut: Future<Output = Result<(), TransferError>> + Send + 'static,
    {
        let Some(manager) = self.manager.clone() else {
            tracing::debug!(command = name, "no account is attached, ignoring");
            return;
        };
        let operation = operation(manager);
        // The result is only logged, so the receiver is not needed.
        drop(cx.global::<Services>().spawn(async move {
            if let Err(error) = operation.await {
                tracing::warn!(error = %error.redacted(), command = name, "transfer command failed");
            }
        }));
    }

    pub fn drag(&self) -> DragState {
        self.drag
    }

    /// A file drag moved over the panel.
    pub fn drag_entered(&mut self, cx: &mut Context<Self>) {
        if self.drag == DragState::Idle {
            self.drag = DragState::Over;
            cx.notify();
        }
    }

    /// The drag left the panel, was dropped or was cancelled by the user.
    pub fn drag_ended(&mut self, cx: &mut Context<Self>) {
        if self.drag != DragState::Idle {
            self.drag = DragState::Idle;
            cx.notify();
        }
    }

    /// Hides the overlay while the drag continues (Esc or "Cancel").
    pub fn dismiss_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag == DragState::Over {
            self.drag = DragState::Dismissed;
            cx.notify();
        }
    }
}

fn is_listed(transfer: &TransferSnapshot) -> bool {
    transfer.status != TransferStatus::Canceled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_receive_uploads_directly() {
        let view = View::Folder(FileId::new("games"));
        let destination = UploadDestination::for_view(&view, Some("Games"), "My Drive");
        assert_eq!(destination.parent, FileId::new("games"));
        assert_eq!(destination.label, "Games");
    }

    #[test]
    fn special_views_upload_to_my_drive() {
        for view in [
            View::MyDriveRoot,
            View::Recent,
            View::Starred,
            View::SharedWithMe,
            View::Trash,
        ] {
            let destination = UploadDestination::for_view(&view, None, "My Drive");
            assert_eq!(destination.parent, FileId::new("root"));
            assert_eq!(destination.label, "My Drive");
        }
    }
}
