//! The file list: a sticky header over a virtualized body.
//!
//! Only the rows in view are built (`uniform_list`), so a folder of tens of
//! thousands of entries scrolls as smoothly as a short one.

use std::ops::Range;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, ScrollStrategy, UniformListScrollHandle,
    Window, div, uniform_list,
};
use jiff::Zoned;

use super::empty_state::empty_state;
use super::file_row::{cell, file_row};
use super::skeleton::skeleton;
use super::toast::load_error_toast;
use crate::actions::{GoUp, OpenItem, SelectAll};
use crate::drive_model::{DriveEvent, DriveModel, Status};
use crate::theme::EnvExt;
use crate::ui::components::Checkbox;
use crate::ui::metrics;

/// The list of the open view, with its header, empty and loading states and
/// the load error notice.
pub struct FileTable {
    drive: Entity<DriveModel>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl FileTable {
    pub fn new(drive: Entity<DriveModel>, cx: &mut Context<Self>) -> Self {
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&drive, |this, _, event, _| match event {
            DriveEvent::Navigated => this.scroll.scroll_to_item(0, ScrollStrategy::Top),
        })
        .detach();
        Self {
            drive,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    /// The focus handle of the list; focusing it makes its shortcuts apply.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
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
        let now = Zoned::now();
        range
            .map(|index| match entries.get(index) {
                Some(entry) => {
                    let selected = drive.selection().contains(&entry.id);
                    file_row(index, entry, selected, &now, env, &self.drive)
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let (count, status, view, narrowed) = {
            let drive = self.drive.read(cx);
            (
                drive.entries().len(),
                drive.status().clone(),
                drive.view().clone(),
                drive.is_narrowed(),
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
            .on_action(cx.listener(|this, _: &OpenItem, _, cx| {
                this.drive.update(cx, |drive, cx| drive.open_selected(cx));
            }))
            .on_action(cx.listener(|this, _: &GoUp, _, cx| {
                this.drive.update(cx, |drive, cx| drive.go_up(cx));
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
    }
}
