//! The grid view: cards in rows. Each row of cards is one item of the
//! virtualized list, so only the rows in view are built.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Entity, FontWeight, MouseButton, div, px};
use nimbo_core::FileEntry;

use super::file_row::{
    RowContext, RowState, context_menu_handler, drag_source, drop_target, press_handler,
    toggle_handler,
};
use super::marquee::PressTarget;
use crate::geometry::GridLayout;
use crate::ui::components::{Checkbox, FileIcon, FileIconSize};
use crate::ui::metrics;

/// The layout of the grid in a list `width` pixels wide.
pub fn layout(width: f32) -> GridLayout {
    GridLayout::for_width(
        width,
        metrics::GRID_CARD_MIN_WIDTH,
        metrics::GRID_CARD_HEIGHT,
        metrics::GRID_GAP,
        metrics::GRID_PADDING,
    )
}

/// One row of the grid: the cards of `cards` laid out left to right.
pub fn card_row(
    layout: &GridLayout,
    first: usize,
    cards: Vec<(&FileEntry, RowState)>,
    ctx: &RowContext,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(layout.gap))
        .px(px(layout.padding))
        .pt(px(layout.gap / 2.))
        .h(px(layout.row_height()))
        .children(
            cards
                .into_iter()
                .enumerate()
                .map(|(offset, (entry, state))| {
                    file_card(first + offset, entry, state, layout, ctx)
                }),
        )
        .into_any_element()
}

/// The card of `entry`, the `index`-th of the listing.
fn file_card(
    index: usize,
    entry: &FileEntry,
    state: RowState,
    layout: &GridLayout,
    ctx: &RowContext,
) -> AnyElement {
    let RowContext {
        env,
        drive,
        shell,
        droppable,
        claim,
        ..
    } = *ctx;
    let RowState {
        selected,
        rename,
        drag,
    } = state;
    let colors = env.colors();
    let renaming = rename.is_some();

    let name = match &rename {
        Some(input) => rename_field(index, input, ctx),
        None => div()
            .w_full()
            .line_clamp(metrics::GRID_NAME_LINES)
            .text_center()
            .text_size(metrics::FONT_SIZE_BASE)
            .font_weight(FontWeight::MEDIUM)
            .line_height(metrics::GRID_NAME_LINE_HEIGHT)
            .child(entry.name.clone())
            .into_any_element(),
    };

    let check_inset = metrics::GRID_CARD_CHECK_INSET;
    let card = div()
        .id(("card", index))
        .group("card")
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(metrics::GRID_CARD_GAP)
        .w(px(layout.card_width))
        .h(px(layout.card_height))
        .p(metrics::GRID_CARD_PADDING)
        .border_1()
        .border_color(if selected {
            colors.accent_border
        } else {
            colors.line
        })
        .rounded(metrics::GRID_CARD_RADIUS)
        .overflow_hidden()
        .cursor_pointer()
        .when(selected, |card| card.bg(colors.accent_soft))
        .when(!selected, |card| {
            card.hover(|style| style.bg(colors.muted).border_color(colors.border))
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(metrics::GRID_CARD_PREVIEW)
                .child(FileIcon::new(entry).size(FileIconSize::Grid)),
        )
        .child(name)
        // Visible while hovering or once selected, like the checkbox column
        // of the table is always.
        .child(
            div()
                .id(("check", index))
                .absolute()
                .top(check_inset)
                .left(check_inset)
                .when(!selected, |check| {
                    check
                        .opacity(0.)
                        .group_hover("card", |style| style.opacity(1.))
                })
                .child(Checkbox::new(selected))
                .on_click(toggle_handler(index, drive)),
        )
        .on_mouse_down(
            MouseButton::Right,
            context_menu_handler(index, selected, drive, shell),
        );
    let card = if renaming || !droppable {
        let claim = claim.clone();
        card.on_mouse_down(MouseButton::Left, move |event, _, _| {
            claim.mark(event.position, PressTarget::Handle);
        })
    } else {
        drag_source(card, index, selected, drag, drive, claim)
    };
    let card = if droppable {
        drop_target(card, entry, drive, env)
    } else {
        card
    };
    card.on_click(press_handler(index, drive))
        .into_any_element()
}

/// The name editor, in place of the name.
fn rename_field(index: usize, input: &Entity<InputState>, ctx: &RowContext) -> AnyElement {
    let colors = ctx.env.colors();
    div()
        .id(("rename", index))
        .flex()
        .items_center()
        .w_full()
        .h(metrics::RENAME_INPUT_HEIGHT)
        .px(metrics::RENAME_INPUT_PADDING_X)
        .border_1()
        .border_color(colors.accent)
        .rounded(metrics::RADIUS_CONTROL)
        .bg(colors.panel)
        .font_weight(FontWeight::NORMAL)
        // Clicks in the field must not select, open or drag the card.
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
