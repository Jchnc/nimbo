//! What follows the cursor while entries are dragged to a folder.

use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, Window, div};

use crate::theme::EnvExt;
use crate::ui::metrics;

/// A small label naming the entries being dragged.
pub struct DragPreview {
    label: String,
}

impl DragPreview {
    pub fn new(label: String) -> Self {
        Self { label }
    }
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.env().colors();
        div()
            .ml(metrics::DRAG_PREVIEW_OFFSET)
            .mt(metrics::DRAG_PREVIEW_OFFSET)
            .max_w(metrics::DRAG_PREVIEW_MAX_WIDTH)
            .px(metrics::DRAG_PREVIEW_PADDING_X)
            .py(metrics::DRAG_PREVIEW_PADDING_Y)
            .truncate()
            .border_1()
            .border_color(colors.accent_border)
            .rounded(metrics::RADIUS_MENU_ITEM)
            .bg(colors.panel)
            .shadow(colors.shadow.clone())
            .text_color(colors.text)
            .text_size(metrics::FONT_SIZE_BASE)
            .font_weight(FontWeight::MEDIUM)
            .child(self.label.clone())
    }
}
