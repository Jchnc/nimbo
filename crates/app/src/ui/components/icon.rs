use gpui_kit::prelude::*;
use gpui_kit::{App, Hsla, Pixels, Window, svg};

use crate::assets::{IconName, IconStyle};
use crate::ui::metrics;

/// An SVG icon that takes the surrounding text color unless told otherwise.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: Pixels,
    stroke: f32,
    filled: bool,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: metrics::ICON_SIZE,
            stroke: metrics::ICON_STROKE,
            filled: false,
            color: None,
        }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn stroke(mut self, stroke: f32) -> Self {
        self.stroke = stroke;
        self
    }

    /// Draws the shape filled; combine with an outlined copy for fill and stroke colors.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = IconStyle {
            stroke: self.stroke,
            filled: self.filled,
        };
        svg()
            .path(self.name.path(style))
            .size(self.size)
            .flex_none()
            .text_color(self.color.unwrap_or_else(|| window.text_style().color))
    }
}
