//! The floating bar over the list that offers actions for the selection.
//!
//! The bar measures the room it has: when the labels do not fit, its
//! buttons become icons with tooltips, and as a last resort the count drops
//! its noun ("11" instead of "11 seleccionados").

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, SharedString, Window, div, px};

use crate::assets::IconName;
use crate::commands::{self, Command, Item};
use crate::drive_model::DriveModel;
use crate::theme::Env;
use crate::ui::components::Icon;
use crate::ui::metrics;
use crate::ui::text::text_width;

/// How much of the bar is spelled out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Density {
    /// The count with its noun and every button labelled.
    Full,
    /// The count with its noun; buttons are icons.
    Icons,
    /// The bare number; buttons are icons.
    Minimal,
}

/// The bar for `count` selected entries, centered at the bottom of its
/// positioned parent, which is `available` pixels wide once measured.
pub fn selection_bar(
    count: usize,
    in_trash: bool,
    drive: &Entity<DriveModel>,
    available: Option<f32>,
    window: &Window,
    env: &Env,
) -> impl IntoElement {
    let colors = env.colors();
    let items = commands::bar(count, in_trash);
    let noun = env.i18n.plural_with("selection.count", count as u64, &[]);
    let number = env.i18n.format_count(count as u64);
    let density = density(&items, in_trash, &noun, available, window, env);
    let label = match density {
        Density::Full | Density::Icons => noun,
        Density::Minimal => number,
    };
    let labelled = density == Density::Full;
    let buttons = items
        .into_iter()
        .map(|item| action_button(item, in_trash, labelled, drive, env));
    let clear = {
        let drive = drive.clone();
        let tooltip = env.t("selection.clear");
        bar_button("clear-selection", env, true)
            .child(Icon::new(IconName::X).size(metrics::ICON_SIZE_SMALL))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_click(move |_, _, cx| {
                drive.update(cx, |drive, cx| {
                    drive.clear_selection(cx);
                });
            })
    };
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(metrics::SELECTION_BAR_BOTTOM)
        .flex()
        .justify_center()
        .px(metrics::SELECTION_BAR_INSET)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(metrics::SELECTION_BAR_GAP)
                .h(metrics::SELECTION_BAR_HEIGHT)
                .pl(metrics::SELECTION_BAR_PADDING_LEFT)
                .pr(metrics::SELECTION_BAR_PADDING_RIGHT)
                .rounded(metrics::SELECTION_BAR_RADIUS)
                .bg(colors.inv)
                .text_color(colors.on_inv)
                .text_size(metrics::FONT_SIZE_BASE)
                .shadow(colors.shadow.clone())
                .whitespace_nowrap()
                .occlude()
                .child(
                    div()
                        .flex_none()
                        .mr(metrics::SELECTION_BAR_LABEL_MARGIN_RIGHT)
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .children(buttons)
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(metrics::SELECTION_SEPARATOR_HEIGHT)
                        .mx(metrics::SELECTION_SEPARATOR_MARGIN_X)
                        .bg(colors.inv_hover),
                )
                .child(clear),
        )
}

/// The fullest density that fits in `available`.
fn density(
    items: &[Item],
    in_trash: bool,
    noun: &str,
    available: Option<f32>,
    window: &Window,
    env: &Env,
) -> Density {
    let Some(available) = available else {
        return Density::Full;
    };
    let room = available - 2. * f32::from(metrics::SELECTION_BAR_INSET);
    let measure =
        |text: &str, weight| f32::from(text_width(window, text, metrics::FONT_SIZE_BASE, weight));
    let icon_button =
        2. * f32::from(metrics::SELECTION_BUTTON_PADDING_X) + f32::from(metrics::ICON_SIZE_SMALL);
    let gap = f32::from(metrics::SELECTION_BAR_GAP);
    // Padding, label margin, separator and the clear button.
    let frame = f32::from(metrics::SELECTION_BAR_PADDING_LEFT)
        + f32::from(metrics::SELECTION_BAR_PADDING_RIGHT)
        + f32::from(metrics::SELECTION_BAR_LABEL_MARGIN_RIGHT)
        + 1.
        + 2. * f32::from(metrics::SELECTION_SEPARATOR_MARGIN_X)
        + icon_button
        + gap * (items.len() + 2) as f32;
    let icons = icon_button * items.len() as f32;
    let labels: f32 = items
        .iter()
        .filter(|item| !icon_only(item.command, in_trash))
        .map(|item| {
            measure(&env.t(item.command.label_key()), FontWeight::NORMAL)
                + f32::from(metrics::SELECTION_BUTTON_GAP)
        })
        .sum();
    let noun = measure(noun, FontWeight::MEDIUM);
    if frame + noun + icons + labels <= room {
        Density::Full
    } else if frame + noun + icons <= room {
        Density::Icons
    } else {
        Density::Minimal
    }
}

/// The trash button is an icon alone, as in the design.
fn icon_only(command: Command, in_trash: bool) -> bool {
    command == Command::Trash && !in_trash
}

/// The frame shared by every button of the bar.
pub(super) fn bar_button(
    id: impl Into<ElementId>,
    env: &Env,
    interactive: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let hover = env.colors().inv_hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(metrics::SELECTION_BUTTON_GAP)
        .h(metrics::SELECTION_BUTTON_HEIGHT)
        .px(metrics::SELECTION_BUTTON_PADDING_X)
        .rounded(metrics::SELECTION_BUTTON_RADIUS)
        .when(interactive, |button| {
            button.cursor_pointer().hover(move |style| style.bg(hover))
        })
}

fn action_button(
    item: Item,
    in_trash: bool,
    labelled: bool,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let command = item.command;
    let label = env.t(command.label_key());
    let show_label = labelled && !icon_only(command, in_trash);
    let button = bar_button(
        SharedString::from(format!("bar-{}", command.id())),
        env,
        item.enabled,
    )
    .child(Icon::new(command.icon()).size(metrics::ICON_SIZE_SMALL))
    .when(show_label, |button| button.child(label.clone()))
    .when(!show_label, |button| {
        button.tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
    });
    if !item.enabled {
        return button
            .opacity(metrics::DISABLED_OPACITY)
            .cursor_default()
            .into_any_element();
    }
    let drive = drive.clone();
    button
        .on_click(move |_, _, cx: &mut App| {
            drive.update(cx, |drive, cx| drive.run(command, cx));
        })
        .into_any_element()
}
