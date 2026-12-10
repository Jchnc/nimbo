//! One row of the file table, in its regular and compact heights, and the
//! pieces rows and grid cards share: clicks, the context menu, dragging and
//! dropping.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FontWeight, Modifiers, MouseButton, MouseDownEvent,
    Pixels, Stateful, Window, div, relative,
};
use jiff::Zoned;
use nimbo_config::ViewMode;
use nimbo_core::FileEntry;

use super::drag_preview::DragPreview;
use super::marquee::{PressClaim, PressTarget};
use crate::dragging::DraggedEntries;
use crate::drive_model::DriveModel;
use crate::format::{modified_label, size_column, type_label};
use crate::navigation::open_target;
use crate::selection::ClickMode;
use crate::state::ShellState;
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Checkbox, FileIcon, FileIconSize};
use crate::ui::metrics;

/// A table cell laid out as `column` says.
pub fn cell(column: metrics::Column) -> Div {
    div()
        .flex_none()
        .w(relative(column.share))
        .min_w(column.min_width)
        .when(column.shrinks, |cell| cell.flex_shrink(1.))
        .px(metrics::TABLE_CELL_PADDING_X)
}

/// Height of a row in `mode`.
pub fn row_height(mode: ViewMode) -> Pixels {
    match mode {
        ViewMode::Compact => metrics::COMPACT_ROW_HEIGHT,
        ViewMode::Table | ViewMode::Grid => metrics::TABLE_ROW_HEIGHT,
    }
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
    /// Where presses are reported, so empty space can start a marquee.
    pub claim: &'a PressClaim,
    /// Table or compact; the grid has its own cards.
    pub mode: ViewMode,
}

/// What differs from row to row.
pub struct RowState {
    pub selected: bool,
    /// The name editor, while this row is being renamed.
    pub rename: Option<Entity<InputState>>,
    /// What dragging this row picks up.
    pub drag: DraggedEntries,
}

/// Plain, Ctrl- or Shift-click on an item; a double click opens it.
pub fn press_handler(
    index: usize,
    drive: &Entity<DriveModel>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let drive = drive.clone();
    move |event, _, cx| {
        let mode = click_mode(event.modifiers(), cx);
        let open = event.click_count() == 2;
        drive.update(cx, |drive, cx| {
            drive.click(index, mode, cx);
            if open {
                drive.open_index(index, cx);
            }
        });
    }
}

/// The checkbox: flips the item without touching the rest of the selection.
pub fn toggle_handler(
    index: usize,
    drive: &Entity<DriveModel>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let drive = drive.clone();
    move |_, _, cx| {
        // The item below would otherwise treat this as a plain click.
        cx.stop_propagation();
        drive.update(cx, |drive, cx| drive.click(index, ClickMode::Toggle, cx));
    }
}

/// Right-click: selects the item when it is not selected, then opens the menu.
pub fn context_menu_handler(
    index: usize,
    selected: bool,
    drive: &Entity<DriveModel>,
    shell: &Entity<ShellState>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let (drive, shell) = (drive.clone(), shell.clone());
    move |event, _, cx| {
        if !selected {
            drive.update(cx, |drive, cx| drive.click(index, ClickMode::Replace, cx));
        }
        // Opened after the outside-press close of a menu that was already
        // open has run, so a right-click on another item moves the menu.
        let (shell, position) = (shell.clone(), event.position);
        cx.defer(move |cx| {
            shell.update(cx, |shell, cx| shell.open_context_menu(position, cx));
        });
    }
}

/// Lets `element` be dragged to a folder, taking the selection along when the
/// item is part of it. Presses on it never start a marquee.
pub fn drag_source<E: StatefulInteractiveElement>(
    element: E,
    index: usize,
    selected: bool,
    drag: DraggedEntries,
    drive: &Entity<DriveModel>,
    claim: &PressClaim,
) -> E {
    let (drive, claim) = (drive.clone(), claim.clone());
    element
        .on_mouse_down(MouseButton::Left, move |event, _, _| {
            claim.mark(event.position, PressTarget::Handle);
        })
        .on_drag(drag, move |dragged, _, _, cx| {
            if !selected {
                drive.update(cx, |drive, cx| drive.click(index, ClickMode::Replace, cx));
            }
            drive.update(cx, |drive, cx| drive.begin_drag_out(&dragged.ids, cx));
            let label = dragged.name.clone().unwrap_or_else(|| {
                let count = dragged.ids.len() as u64;
                cx.env().i18n.plural_with("selection.count", count, &[])
            });
            cx.new(|_| DragPreview::new(label))
        })
}

/// Makes `element` accept entries dropped on it when it is a folder.
pub fn drop_target(
    element: Stateful<Div>,
    entry: &FileEntry,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> Stateful<Div> {
    if !entry.is_folder() {
        return element;
    }
    let colors = env.colors();
    let target = open_target(entry);
    let (drive, allowed) = (drive.clone(), target.clone());
    let (soft, outline) = (colors.accent_soft, colors.accent_border);
    element
        .can_drop(move |value, _, _| {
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
        claim,
        mode,
    } = *ctx;
    let RowState {
        selected,
        rename,
        drag,
    } = state;
    let colors = env.colors();
    let i18n = &env.i18n;
    let icon_size = match mode {
        ViewMode::Compact => FileIconSize::Compact,
        ViewMode::Table | ViewMode::Grid => FileIconSize::Row,
    };

    let name = match &rename {
        Some(input) => {
            let claim = claim.clone();
            div()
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
                // Clicks in the field must not select, open, drag or marquee.
                .on_mouse_down(MouseButton::Left, move |event, _, _| {
                    claim.mark(event.position, PressTarget::Handle);
                })
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    Input::new(input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0()
                        .text_size(metrics::FONT_SIZE_BASE),
                )
                .into_any_element()
        }
        None => div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(entry.name.clone())
            .into_any_element(),
    };
    let renaming = rename.is_some();

    // The icon and name: what is picked up to move the entry.
    let handle = div()
        .id(("handle", index))
        .flex()
        .items_center()
        .min_w_0()
        .gap(metrics::ROW_NAME_GAP)
        .child(FileIcon::new(entry).size(icon_size))
        .child(name);
    let handle = if renaming || !droppable {
        handle.into_any_element()
    } else {
        drag_source(handle, index, selected, drag, drive, claim).into_any_element()
    };

    let row_claim = claim.clone();
    let row = div()
        .id(("row", index))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .h(row_height(mode))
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
                    .on_click(toggle_handler(index, drive)),
            ),
        )
        .child(cell(metrics::COLUMN_NAME).flex().child(handle))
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
        .on_mouse_down(MouseButton::Left, move |event, _, _| {
            row_claim.mark(event.position, PressTarget::Item);
        })
        .on_mouse_down(
            MouseButton::Right,
            context_menu_handler(index, selected, drive, shell),
        );
    let row = if droppable {
        drop_target(row, entry, drive, env)
    } else {
        row
    };
    row.on_click(press_handler(index, drive)).into_any_element()
}
