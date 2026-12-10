use gpui_kit::prelude::*;
use gpui_kit::{FontWeight, div, px};

use crate::assets::IconName;
use crate::state::{ShellState, view_title_key};
use crate::theme::Env;
use crate::ui::components::Icon;
use crate::ui::metrics;

/// The details column for the current folder (nothing is selected yet).
pub fn details_panel(state: &ShellState, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let special = view_title_key(state.view());
    let title = match special {
        Some(key) => env.t(key),
        None => state
            .current_folder()
            .map(|folder| folder.name.clone())
            .unwrap_or_default(),
    };
    let subtitle = match special {
        Some(_) => env.t("details.view"),
        None => env.t("types.folder"),
    };
    let my_drive = env.t("sidebar.my_drive");
    let location = state
        .trail(&my_drive)
        .iter()
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(" / ");
    let location = if location.is_empty() {
        env.t("common.none")
    } else {
        location
    };
    let properties = [
        (env.t("details.items"), state.item_count().to_string()),
        (env.t("details.location"), location),
    ];

    let folder_preview = div()
        .relative()
        .size(metrics::ICON_SIZE_DETAILS_FOLDER)
        .child(
            Icon::new(IconName::Folder)
                .size(metrics::ICON_SIZE_DETAILS_FOLDER)
                .filled()
                .color(colors.accent_soft),
        )
        .child(
            div().absolute().top_0().left_0().child(
                Icon::new(IconName::Folder)
                    .size(metrics::ICON_SIZE_DETAILS_FOLDER)
                    .stroke(metrics::ICON_STROKE_DETAILS_FOLDER)
                    .color(colors.accent_text),
            ),
        );

    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(metrics::DETAILS_GAP)
        .w(px(env.config.layout.details_width as f32))
        .pt(metrics::DETAILS_PADDING_TOP)
        .px(metrics::DETAILS_PADDING_X)
        .pb(metrics::DETAILS_PADDING_BOTTOM)
        .border_l_1()
        .border_color(colors.border)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(metrics::DETAILS_PREVIEW_HEIGHT)
                .rounded(metrics::DETAILS_PREVIEW_RADIUS)
                .bg(colors.muted)
                .child(folder_preview),
        )
        .child(
            div()
                .child(
                    div()
                        .text_size(metrics::FONT_SIZE_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .mt(metrics::DETAILS_SUBTITLE_MARGIN_TOP)
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text2)
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(metrics::DETAILS_PROPS_GAP)
                .pt(metrics::DETAILS_PROPS_PADDING_TOP)
                .border_t_1()
                .border_color(colors.border)
                .text_size(metrics::FONT_SIZE_SMALL)
                .children(properties.map(|(key, value)| {
                    div()
                        .flex()
                        .justify_between()
                        .gap(metrics::DETAILS_PROP_GAP)
                        .child(div().text_color(colors.text2).child(key))
                        .child(div().text_right().child(value))
                })),
        )
}
