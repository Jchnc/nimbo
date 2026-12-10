//! One row of the file table.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Entity, FontWeight, Modifiers, div, relative};
use jiff::Zoned;
use nimbo_core::FileEntry;

use crate::drive_model::DriveModel;
use crate::format::{modified_label, size_column, type_label};
use crate::selection::ClickMode;
use crate::theme::Env;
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

/// The row of `entry`, the `index`-th of the listing. Clicks and double
/// clicks go straight to `drive`.
pub fn file_row(
    index: usize,
    entry: &FileEntry,
    selected: bool,
    now: &Zoned,
    env: &Env,
    drive: &Entity<DriveModel>,
) -> AnyElement {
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
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(entry.name.clone()),
                    ),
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
        .on_click(press)
        .into_any_element()
}
