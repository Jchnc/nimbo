use gpui_kit::prelude::*;
use gpui_kit::{App, Window, div};

use super::ring;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// Pending-transfers counter pinned to the corner of a header button.
#[derive(IntoElement)]
pub struct CountBadge {
    count: usize,
}

impl CountBadge {
    pub fn new(count: usize) -> Self {
        Self { count }
    }
}

impl RenderOnce for CountBadge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        div()
            .absolute()
            .top(metrics::COUNT_BADGE_TOP)
            .right(metrics::COUNT_BADGE_RIGHT)
            .flex()
            .items_center()
            .justify_center()
            .h(metrics::COUNT_BADGE_SIZE)
            .min_w(metrics::COUNT_BADGE_SIZE)
            .px(metrics::COUNT_BADGE_PADDING_X)
            .rounded(metrics::RADIUS_FULL)
            .bg(colors.accent)
            .text_color(colors.on_accent)
            .text_size(metrics::FONT_SIZE_BADGE)
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .child(self.count.to_string())
    }
}

/// Marks a header button whose action has an active filter.
#[derive(IntoElement)]
pub struct FilterDot;

impl RenderOnce for FilterDot {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        div()
            .absolute()
            .top(metrics::DOT_OFFSET)
            .right(metrics::DOT_OFFSET)
            .size(metrics::DOT_SIZE)
            .rounded(metrics::RADIUS_FULL)
            .bg(colors.accent)
            .shadow(ring(metrics::DOT_RING, colors.bg))
    }
}
