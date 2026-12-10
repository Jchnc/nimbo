//! The file list: a sticky header over a virtualized body.
//!
//! Only the rows in view are built (`uniform_list`), so a folder of tens of
//! thousands of entries scrolls as smoothly as a short one.

use std::ops::Range;

use gpui_kit::Focusable as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, ScrollStrategy, UniformListScrollHandle,
    Window, div, uniform_list,
};
use jiff::Zoned;
use nimbo_core::{FileId, View};

use super::context_menu::context_menu;
use super::empty_state::empty_state;
use super::file_row::{RowContext, RowState, cell, file_row};
use super::selection_bar::selection_bar;
use super::skeleton::skeleton;
use super::toast::{action_toast, load_error_toast};
use crate::actions::{DeleteForever, GoUp, OpenItem, RenameItem, SelectAll, TrashItems};
use crate::commands::Command;
use crate::dragging::DraggedEntries;
use crate::drive_model::{DriveEvent, DriveModel, Status};
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::Checkbox;
use crate::ui::metrics;

/// The list of the open view, with its header, empty and loading states, the
/// selection bar, the context menu and the notices.
pub struct FileTable {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// The field that edits a name in its row.
    rename: Entity<InputState>,
    /// The entry the field was last prepared for.
    editing: Option<FileId>,
}

impl FileTable {
    pub fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rename = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(
            &rename,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let name = input.read(cx).value().to_string();
                    this.drive
                        .update(cx, |drive, cx| drive.finish_rename(name, cx));
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        // Enter also reaches the list as "open"; hand the focus
                        // back only after that has been dispatched.
                        let list = this.focus.clone();
                        window.defer(cx, move |window, cx| window.focus(&list, cx));
                    }
                }
                InputEvent::Change | InputEvent::Focus => {}
            },
        )
        .detach();
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&drive, |this, _, event, _| match event {
            DriveEvent::Navigated => this.scroll.scroll_to_item(0, ScrollStrategy::Top),
        })
        .detach();
        Self {
            shell,
            drive,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            rename,
            editing: None,
        }
    }

    /// The focus handle of the list; focusing it makes its shortcuts apply.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Prepares the name field when an edit starts: its text is the current
    /// name, selected, and it has the focus.
    fn sync_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drive = self.drive.read(cx);
        let renaming = drive.renaming().cloned();
        if renaming == self.editing {
            return;
        }
        self.editing = renaming.clone();
        let name = renaming.and_then(|id| {
            drive
                .entries()
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.name.clone())
        });
        let Some(name) = name else {
            return;
        };
        let input = self.rename.clone();
        // The field is only drawn once this render is done, and a field that is
        // not on screen cannot take the focus.
        window.on_next_frame(move |window, cx| {
            input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
    }

    fn header(&self, cx: &gpui_kit::App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let all_selected = {
            let drive = self.drive.read(cx);
            drive.selection().is_all(drive.entries())
        };
        let drive = self.drive.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(metrics::TABLE_HEADER_HEIGHT)
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .text_size(metrics::FONT_SIZE_SMALL)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text2)
            .child(
                cell(metrics::COLUMN_CHECK).child(
                    div()
                        .id("select-all")
                        .child(Checkbox::new(all_selected))
                        .on_click(move |_, _, cx| {
                            drive.update(cx, |drive, cx| drive.toggle_all(cx));
                        }),
                ),
            )
            .child(cell(metrics::COLUMN_NAME).child(env.t("table.name")))
            .child(cell(metrics::COLUMN_MODIFIED).child(env.t("table.modified")))
            .child(cell(metrics::COLUMN_TYPE).child(env.t("table.type")))
            .child(
                cell(metrics::COLUMN_SIZE)
                    .text_right()
                    .child(env.t("table.size")),
            )
    }

    /// The rows of `range`, followed by blank ones that keep the last entries
    /// clear of the floating selection bar.
    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let env = cx.env();
        let drive = self.drive.read(cx);
        let entries = drive.entries();
        let selected_entries = drive.selected();
        let now = Zoned::now();
        let ctx = RowContext {
            now: &now,
            env,
            drive: &self.drive,
            shell: &self.shell,
            droppable: *drive.view() != View::Trash,
        };
        range
            .map(|index| match entries.get(index) {
                Some(entry) => {
                    let selected = drive.selection().contains(&entry.id);
                    let state = RowState {
                        selected,
                        rename: (drive.renaming() == Some(&entry.id)).then(|| self.rename.clone()),
                        drag: DraggedEntries::from_row(entry, &selected_entries, selected),
                    };
                    file_row(index, entry, state, &ctx)
                }
                None => div().h(metrics::TABLE_ROW_HEIGHT).into_any_element(),
            })
            .collect()
    }
}

/// Blank rows after the last entry, covering `TABLE_PADDING_BOTTOM`.
fn spacer_rows() -> usize {
    let (padding, row) = (
        f32::from(metrics::TABLE_PADDING_BOTTOM),
        f32::from(metrics::TABLE_ROW_HEIGHT),
    );
    (padding / row).ceil() as usize
}

impl Render for FileTable {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_rename(window, cx);
        let env = cx.env();
        let (count, status, view, narrowed, selected) = {
            let drive = self.drive.read(cx);
            (
                drive.entries().len(),
                drive.status().clone(),
                drive.view().clone(),
                drive.is_narrowed(),
                drive.selection().len(),
            )
        };
        let body = if count > 0 {
            uniform_list(
                "file-rows",
                count + spacer_rows(),
                cx.processor(|this, range, _window, cx| this.rows(range, cx)),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        } else {
            match &status {
                Status::Loading => skeleton(env).into_any_element(),
                Status::Ready => empty_state(&view, narrowed, env),
                Status::Failed(_) => div().into_any_element(),
            }
        };
        let toast = self
            .drive
            .read(cx)
            .toast()
            .map(|toast| action_toast(toast, env));
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .key_context("list")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.drive.update(cx, |drive, cx| drive.select_all(cx));
            }))
            .on_action(cx.listener(|this, _: &OpenItem, window, cx| {
                if this.rename.read(cx).focus_handle(cx).is_focused(window) {
                    return;
                }
                this.drive.update(cx, |drive, cx| drive.open_selected(cx));
            }))
            .on_action(cx.listener(|this, _: &GoUp, _, cx| {
                this.drive.update(cx, |drive, cx| drive.go_up(cx));
            }))
            .on_action(cx.listener(|this, _: &RenameItem, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::RenameInline, cx));
            }))
            .on_action(cx.listener(|this, _: &TrashItems, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::Trash, cx));
            }))
            .on_action(cx.listener(|this, _: &DeleteForever, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::DeleteForever, cx));
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(metrics::TABLE_PADDING_X)
                    .child(self.header(cx))
                    .child(body),
            )
            .children(match &status {
                Status::Failed(error) => Some(load_error_toast(error, &self.drive, env)),
                _ => None,
            })
            .children(
                (selected > 0)
                    .then(|| selection_bar(selected, view == View::Trash, &self.drive, env)),
            )
            .children(toast)
            .children(context_menu(&self.shell, &self.drive, cx))
    }
}
