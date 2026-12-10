//! One row of the file table.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FontWeight, Modifiers, MouseButton, div, relative,
};
use jiff::Zoned;
use nimbo_core::FileEntry;

use super::drag_preview::DragPreview;
use crate::dragging::DraggedEntries;
use crate::drive_model::DriveModel;
use crate::format::{modified_label, size_column, type_label};
use crate::navigation::open_target;
use crate::selection::ClickMode;
use crate::state::ShellState;
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Checkbox, TagSize, folder_glyph, type_tag};
use crate::ui::metrics;

/// A table cell taking `share` of the row.
pub fn cell(share: f32) -> gpui_kit::Div {
    div()
        .flex_none()
        .w(relative(share))
        .px(metrics::TABLE_CELL_PADDING_X)
}

/// How a click with `modifiers` combines with the selection.
pub fn click_mode(modifiers: Modifiers, cx: &App) -> ClickMode {
    if modifiers.shift {
        ClickMode::Range
    } else if modifiers.secondary(cx) {
        ClickMode::Toggle
    } else {
        ClickMode::Replace
    }
}

/// What every row of a listing is drawn and wired with.
pub struct RowContext<'a> {
    pub now: &'a Zoned,
    pub env: &'a Env,
    pub drive: &'a Entity<DriveModel>,
    pub shell: &'a Entity<ShellState>,
    /// Whether entries can be dragged and dropped on folder rows (not in the
    /// trash).
    pub droppable: bool,
}

/// What differs from row to row.
pub struct RowState {
    pub selected: bool,
    /// The name editor, while this row is being renamed.
    pub rename: Option<Entity<InputState>>,
    /// What dragging this row picks up.
    pub drag: DraggedEntries,
}

/// The row of `entry`, the `index`-th of the listing. Clicks, drags and
/// right-clicks go straight to the models of `ctx`.
pub fn file_row(index: usize, entry: &FileEntry, state: RowState, ctx: &RowContext) -> AnyElement {
    let RowContext {
        now,
        env,
        drive,
        shell,
        droppable,
    } = *ctx;
    let RowState {
        selected,
        rename,
        drag,
    } = state;
    let colors = env.colors();
    let i18n = &env.i18n;
    let icon = if entry.is_folder() {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(metrics::FOLDER_GLYPH_WIDTH)
            .h(metrics::FOLDER_GLYPH_HEIGHT)
            .child(folder_glyph(
                colors,
                metrics::FOLDER_GLYPH_HEIGHT,
                metrics::ICON_STROKE_ROW_FOLDER,
            ))
            .into_any_element()
    } else {
        type_tag(colors, entry.kind, entry.extension_label(), TagSize::Row).into_any_element()
    };

    let toggle = {
        let drive = drive.clone();
        move |_: &ClickEvent, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            // The row below would otherwise treat this as a plain click.
            cx.stop_propagation();
            drive.update(cx, |drive, cx| drive.click(index, ClickMode::Toggle, cx));
        }
    };
    let press = {
        let drive = drive.clone();
        move |event: &ClickEvent, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            let mode = click_mode(event.modifiers(), cx);
            let open = event.click_count() == 2;
            drive.update(cx, |drive, cx| {
                drive.click(index, mode, cx);
                if open {
                    drive.open_index(index, cx);
                }
            });
        }
    };

    let name = match &rename {
        Some(input) => div()
            .id(("rename", index))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .h(metrics::RENAME_INPUT_HEIGHT)
            .px(metrics::RENAME_INPUT_PADDING_X)
            .border_1()
            .border_color(colors.accent)
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.panel)
            .font_weight(FontWeight::NORMAL)
            // Clicks in the field must not select, open or drag the row.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .p_0()
                    .text_size(metrics::FONT_SIZE_BASE),
            )
            .into_any_element(),
        None => div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(entry.name.clone())
            .into_any_element(),
    };
    let renaming = rename.is_some();

    let open_menu = {
        let (drive, shell) = (drive.clone(), shell.clone());
        move |event: &gpui_kit::MouseDownEvent, _: &mut gpui_kit::Window, cx: &mut App| {
            if !selected {
                drive.update(cx, |drive, cx| drive.click(index, ClickMode::Replace, cx));
            }
            // Opened after the outside-press close of a menu that was already
            // open has run, so a right-click on another row moves the menu.
            let (shell, position) = (shell.clone(), event.position);
            cx.defer(move |cx| {
                shell.update(cx, |shell, cx| shell.open_context_menu(position, cx));
            });
        }
    };

    let target = entry.is_folder().then(|| open_target(entry));

    div()
        .id(("row", index))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .h(metrics::TABLE_ROW_HEIGHT)
        .border_b_1()
        .border_color(colors.line)
        .text_size(metrics::FONT_SIZE_BASE)
        .when(selected, |row| row.bg(colors.accent_soft))
        .when(!selected, |row| row.hover(|style| style.bg(colors.muted)))
        .child(
            cell(metrics::COLUMN_CHECK).child(
                div()
                    .id(("check", index))
                    .child(Checkbox::new(selected))
                    .on_click(toggle),
            ),
        )
        .child(
            cell(metrics::COLUMN_NAME).child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics::ROW_NAME_GAP)
                    .child(icon)
                    .child(name),
            ),
        )
        .child(
            cell(metrics::COLUMN_MODIFIED)
                .truncate()
                .text_color(colors.text2)
                .child(modified_label(i18n, entry.modified_time, now)),
        )
        .child(
            cell(metrics::COLUMN_TYPE)
                .truncate()
                .text_color(colors.text2)
                .child(type_label(i18n, entry)),
        )
        .child(
            cell(metrics::COLUMN_SIZE)
                .text_right()
                .truncate()
                .font_family(metrics::FONT_MONO)
                .text_size(metrics::FONT_SIZE_SMALL)
                .text_color(colors.text2)
                .child(size_column(i18n, entry)),
        )
        .on_mouse_down(MouseButton::Right, open_menu)
        .when(!renaming && droppable, |row| {
            let drive = drive.clone();
            row.on_drag(drag.clone(), move |dragged, _, _, cx| {
                if !selected {
                    drive.update(cx, |drive, cx| drive.click(index, ClickMode::Replace, cx));
                }
                let label = dragged.name.clone().unwrap_or_else(|| {
                    let count = dragged.ids.len() as u64;
                    cx.env().i18n.plural_with("selection.count", count, &[])
                });
                cx.new(|_| DragPreview::new(label))
            })
        })
        .when_some(target.filter(|_| droppable), |row, target| {
            let (drive, allowed) = (drive.clone(), target.clone());
            let (soft, outline) = (colors.accent_soft, colors.accent_border);
            row.can_drop(move |value, _, _| {
                value
                    .downcast_ref::<DraggedEntries>()
                    .is_some_and(|dragged| dragged.may_drop_on(&allowed, &[]))
            })
            .drag_over::<DraggedEntries>(move |style, _, _, _| {
                style.bg(soft).border_1().border_color(outline)
            })
            .on_drop::<DraggedEntries>(move |dragged, _, cx| {
                drive.update(cx, |drive, cx| {
                    drive.move_to(dragged.ids.clone(), target.clone(), cx);
                });
            })
        })
        .on_click(press)
        .into_any_element()
}
