use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Window, div};

use crate::theme::EnvExt;
use crate::ui::metrics;

/// A keyboard shortcut hint such as "Ctrl K".
#[derive(IntoElement)]
pub struct Kbd {
    label: SharedString,
}

impl Kbd {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        div()
            .flex_none()
            .px(metrics::KBD_PADDING_X)
            .py(metrics::KBD_PADDING_Y)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_KBD)
            .font_family(metrics::FONT_MONO)
            .text_size(metrics::FONT_SIZE_KBD)
            .text_color(colors.text2)
            .child(self.label)
    }
}
