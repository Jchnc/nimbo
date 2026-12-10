use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Focusable as _, Window, div};

use super::ring;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// A single-line text box for dialogs: bordered like the search box, with a
/// 2 px accent ring while the keyboard focus is inside it.
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
}

impl TextField {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
        }
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let focused = self
            .state
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx);
        div()
            .flex()
            .items_center()
            .w_full()
            .h(metrics::FIELD_HEIGHT)
            .px(metrics::FIELD_PADDING_X)
            .border_1()
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.panel)
            .border_color(if focused {
                colors.accent
            } else {
                colors.border
            })
            .when(focused, |field| {
                field.shadow(ring(metrics::FOCUS_RING_WIDTH, colors.accent))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.state)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0()
                        .text_size(metrics::FONT_SIZE_BASE),
                ),
            )
    }
}
