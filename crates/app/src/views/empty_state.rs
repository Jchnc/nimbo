//! What the list shows instead of rows when there are none to show.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, FontWeight, div};
use nimbo_core::View;

use crate::assets::IconName;
use crate::theme::Env;
use crate::ui::components::Icon;
use crate::ui::metrics;

/// The empty state of `view`; `narrowed` when a search or filter is what
/// emptied it.
pub fn empty_state(view: &View, narrowed: bool, env: &Env) -> AnyElement {
    let colors = env.colors();
    if narrowed {
        return div()
            .py(metrics::NO_RESULTS_PADDING_Y)
            .px(metrics::EMPTY_PADDING_X)
            .text_center()
            .text_color(colors.text2)
            .child(env.t("empty.no_results"))
            .into_any_element();
    }
    let title_key = match view {
        View::Trash => "empty.trash_title",
        _ => "empty.folder_title",
    };
    let text_key = if view.is_special() {
        "empty.special_text"
    } else {
        "empty.folder_text"
    };
    message(title_key, text_key, env)
}

/// An icon over a title and a sentence, centered in the list.
pub fn message(title_key: &str, text_key: &str, env: &Env) -> AnyElement {
    let colors = env.colors();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics::EMPTY_GAP)
        .py(metrics::EMPTY_PADDING_Y)
        .px(metrics::EMPTY_PADDING_X)
        .text_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(metrics::EMPTY_ICON_BOX)
                .rounded(metrics::RADIUS_EMPTY_ICON)
                .bg(colors.muted)
                .text_color(colors.text2)
                .child(
                    Icon::new(IconName::Folder)
                        .size(metrics::ICON_SIZE_EMPTY)
                        .stroke(metrics::ICON_STROKE_EMPTY),
                ),
        )
        .child(
            div()
                .text_size(metrics::FONT_SIZE_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(env.t(title_key)),
        )
        .child(
            div()
                .max_w(metrics::EMPTY_TEXT_MAX_WIDTH)
                .text_size(metrics::FONT_SIZE_BASE)
                .text_color(colors.text2)
                .child(env.t(text_key)),
        )
        .into_any_element()
}
