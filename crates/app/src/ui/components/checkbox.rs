use gpui_kit::prelude::*;
use gpui_kit::{App, Window, div};

use super::Icon;
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// The square selection checkbox of the file table. Stateless: the caller
/// owns the checked state and the click handling.
#[derive(IntoElement)]
pub struct Checkbox {
    checked: bool,
}

impl Checkbox {
    pub fn new(checked: bool) -> Self {
        Self { checked }
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(metrics::CHECKBOX_SIZE)
            .rounded(metrics::RADIUS_KBD)
            .border_1()
            .border_color(if self.checked {
                colors.accent
            } else {
                colors.text3
            })
            .when(self.checked, |boxed| {
                boxed.bg(colors.accent).text_color(colors.on_accent).child(
                    Icon::new(IconName::Check)
                        .size(metrics::ICON_SIZE_CHECKBOX)
                        .stroke(metrics::ICON_STROKE_CHECK),
                )
            })
    }
}
