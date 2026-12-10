//! The notice in the sidebar footer once an update has been downloaded:
//! which version is ready, its release notes and a restart into it.

use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, div};

use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::components::{Button, Icon};
use crate::ui::metrics;
use crate::updates_model::UpdatesModel;

/// The card, while an update waits for a restart.
pub fn update_card(cx: &App) -> Option<impl IntoElement + use<>> {
    let model = UpdatesModel::global(cx);
    let ready = model.read(cx).ready()?.clone();
    let env = cx.env();
    let colors = env.colors();
    let version = ready.version.to_string();
    let page = ready.page.clone();
    Some(
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(metrics::UPDATE_CARD_GAP)
            .p(metrics::UPDATE_CARD_PADDING)
            .rounded(metrics::RADIUS_CONTROL)
            .border_1()
            .border_color(colors.accent_border)
            .bg(colors.accent_soft)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(metrics::UPDATE_CARD_GAP)
                    .child(
                        Icon::new(IconName::RefreshCw)
                            .size(metrics::ICON_SIZE_SMALL)
                            .stroke(metrics::ICON_STROKE)
                            .color(colors.accent_text),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.text)
                                    .child(env.t("updates.ready")),
                            )
                            .child(
                                div()
                                    .id("update-notes")
                                    .text_size(metrics::FONT_SIZE_SMALL)
                                    .text_color(colors.text2)
                                    .cursor_pointer()
                                    .hover(|style| style.text_color(colors.accent_text))
                                    .child(env.t_with("updates.version", &[("version", &version)]))
                                    .on_click(move |_, _, _| {
                                        if let Err(error) = nimbo_platform::open_url(&page) {
                                            tracing::warn!(%error, "could not open the release notes");
                                        }
                                    }),
                            ),
                    ),
            )
            .child(
                Button::primary("restart-to-update", env.t("updates.restart"))
                    .grow()
                    .on_click(move |_, _, cx| {
                        model.update(cx, |model, cx| model.restart_to_update(cx));
                    }),
            ),
    )
}
