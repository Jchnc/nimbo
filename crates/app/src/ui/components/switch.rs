use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Window, div};

use super::ClickHandler;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// An on/off toggle. Stateless: the caller owns the value and flips it in the
/// click handler.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            disabled: false,
            on_click: None,
        }
    }

    /// Dims the switch and ignores clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let handler = self.on_click.filter(|_| !self.disabled);
        let track = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .w(metrics::SWITCH_WIDTH)
            .h(metrics::SWITCH_HEIGHT)
            .p(metrics::SWITCH_INSET)
            .rounded(metrics::RADIUS_FULL)
            .border_1()
            .border_color(if self.on {
                colors.accent
            } else {
                colors.border
            })
            .bg(if self.on { colors.accent } else { colors.muted })
            .when(self.disabled, |track| {
                track.opacity(metrics::DISABLED_OPACITY)
            })
            .when(!self.disabled, |track| track.cursor_pointer())
            .when(self.on, |track| track.justify_end())
            .child(
                div()
                    .size(metrics::SWITCH_KNOB)
                    .rounded(metrics::RADIUS_FULL)
                    .bg(if self.on {
                        colors.on_accent
                    } else {
                        colors.text3
                    }),
            );
        match handler {
            Some(handler) => track
                .on_click(move |event, window, cx| handler(event, window, cx))
                .into_any_element(),
            None => track.into_any_element(),
        }
    }
}
