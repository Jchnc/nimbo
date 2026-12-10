//! The placeholder rows shown while a folder with no cached content loads.

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, Div, div, pulsating_between, relative};

use super::file_row::cell;
use crate::theme::Env;
use crate::ui::metrics;

/// Eight muted rows whose opacity pulses gently.
pub fn skeleton(env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let bar = |share: f32| {
        div()
            .h(metrics::SKELETON_BAR_HEIGHT)
            .w(relative(share))
            .rounded(metrics::SKELETON_BAR_RADIUS)
            .bg(colors.muted)
    };
    let row = |index: usize| -> Div {
        let name_width = metrics::SKELETON_NAME_WIDTHS[index % metrics::SKELETON_NAME_WIDTHS.len()];
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(metrics::TABLE_ROW_HEIGHT)
            .border_b_1()
            .border_color(colors.line)
            .child(cell(metrics::COLUMN_CHECK))
            .child(
                cell(metrics::COLUMN_NAME).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics::ROW_NAME_GAP)
                        .child(
                            div()
                                .flex_none()
                                .w(metrics::SKELETON_TAG_BAR_WIDTH)
                                .h(metrics::TAG_HEIGHT)
                                .rounded(metrics::TAG_RADIUS)
                                .bg(colors.muted),
                        )
                        .child(div().flex_1().child(bar(name_width))),
                ),
            )
            .child(cell(metrics::COLUMN_MODIFIED).child(bar(metrics::SKELETON_FIELD_SHARE)))
            .child(cell(metrics::COLUMN_TYPE).child(bar(metrics::SKELETON_FIELD_SHARE)))
            .child(
                cell(metrics::COLUMN_SIZE).flex().justify_end().child(
                    div()
                        .w(relative(metrics::SKELETON_FIELD_SHARE))
                        .child(bar(1.)),
                ),
            )
    };
    div()
        .flex()
        .flex_col()
        .children((0..metrics::SKELETON_ROWS).map(row))
        .with_animation(
            "skeleton-pulse",
            Animation::new(metrics::SKELETON_PULSE)
                .repeat()
                .with_easing(pulsating_between(
                    metrics::SKELETON_PULSE_MIN,
                    metrics::SKELETON_PULSE_MAX,
                )),
            |element, opacity| element.opacity(opacity),
        )
}
