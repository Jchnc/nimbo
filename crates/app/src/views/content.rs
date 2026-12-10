use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Window, div};

use super::cleanup::CleanupView;
use super::details::details_panel;
use super::drag_out::drag_out_watcher;
use super::drop_overlay::{DropOverlay, accept_file_drops};
use super::file_table::FileTable;
use super::transfers::TransfersPanel;
use nimbo_core::View;

use crate::drive_model::DriveModel;
use crate::state::{Popover, ShellState};
use crate::theme::EnvExt;
use crate::transfers_model::{DragState, TransfersModel};
use crate::ui::metrics;

/// The panel holding the file list and the details column.
pub struct Content {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    table: Entity<FileTable>,
    cleanup: Entity<CleanupView>,
}

impl Content {
    pub fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.observe(&TransfersModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        let table = cx.new(|cx| FileTable::new(shell.clone(), drive.clone(), window, cx));
        let cleanup = cx.new(|cx| CleanupView::new(&shell, drive.clone(), cx));
        Self {
            shell,
            drive,
            table,
            cleanup,
        }
    }

    /// The focus handle of the file list.
    pub fn list_focus(&self, cx: &gpui_kit::App) -> gpui_kit::FocusHandle {
        self.table.read(cx).focus_handle()
    }
}

impl Render for Content {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let state = self.shell.read(cx);
        let model = TransfersModel::global(cx);
        accept_file_drops(div(), self.shell.clone(), model.clone())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .mr(metrics::PANEL_MARGIN_RIGHT)
            .mb(metrics::PANEL_MARGIN_BOTTOM)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_PANEL)
            .bg(colors.panel)
            .overflow_hidden()
            .child(if *self.drive.read(cx).view() == View::Cleanup {
                self.cleanup.clone().into_any_element()
            } else {
                self.table.clone().into_any_element()
            })
            .child(drag_out_watcher(&self.drive))
            .when(state.details_open(), |panel| {
                panel.child(details_panel(self.drive.read(cx), env))
            })
            .when(state.popover() == Some(Popover::Transfers), |panel| {
                panel.child(TransfersPanel::new(self.shell.clone(), model.clone()))
            })
            .when(model.read(cx).drag() == DragState::Over, |panel| {
                panel.child(DropOverlay::new(self.shell.clone(), model.clone()))
            })
    }
}
