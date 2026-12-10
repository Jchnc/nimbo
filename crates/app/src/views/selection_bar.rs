//! The floating bar over the list that offers actions for the selection.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, SharedString, div};

use crate::assets::IconName;
use crate::commands::{self, Command, Item};
use crate::drive_model::DriveModel;
use crate::theme::Env;
use crate::ui::components::Icon;
use crate::ui::metrics;

/// The bar for `count` selected entries, centered at the bottom of its
/// positioned parent.
pub fn selection_bar(
    count: usize,
    in_trash: bool,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let colors = env.colors();
    let label = env.i18n.plural_with("selection.count", count as u64, &[]);
    let buttons = commands::bar(count, in_trash)
        .into_iter()
        .map(|item| action_button(item, in_trash, drive, env));
    let clear = {
        let drive = drive.clone();
        bar_button("clear-selection", env, true)
            .child(Icon::new(IconName::X).size(metrics::ICON_SIZE_SMALL))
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
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics::SELECTION_BAR_GAP)
                .h(metrics::SELECTION_BAR_HEIGHT)
                .pl(metrics::SELECTION_BAR_PADDING_LEFT)
                .pr(metrics::SELECTION_BAR_PADDING_RIGHT)
                .rounded(metrics::SELECTION_BAR_RADIUS)
                .bg(colors.inv)
                .text_color(colors.on_inv)
                .shadow(colors.shadow.clone())
                .whitespace_nowrap()
                .occlude()
                .child(
                    div()
                        .mr(metrics::SELECTION_BAR_LABEL_MARGIN_RIGHT)
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
                .children(buttons)
                .child(
                    div()
                        .flex_none()
                        .w(gpui_kit::px(1.))
                        .h(metrics::SELECTION_SEPARATOR_HEIGHT)
                        .mx(metrics::SELECTION_SEPARATOR_MARGIN_X)
                        .bg(colors.inv_hover),
                )
                .child(clear),
        )
}

/// The frame shared by every button of the bar.
fn bar_button(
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
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let command = item.command;
    // The trash button is an icon alone, as in the design.
    let icon_only = command == Command::Trash && !in_trash;
    let button = bar_button(
        SharedString::from(format!("bar-{}", command.id())),
        env,
        item.enabled,
    )
    .child(Icon::new(command.icon()).size(metrics::ICON_SIZE_SMALL))
    .when(!icon_only, |button| {
        button.child(env.t(command.label_key()))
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
