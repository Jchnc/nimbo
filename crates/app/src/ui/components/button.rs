use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, FontWeight, SharedString, Window, div};

use super::{ClickHandler, Icon, ring};
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Outline,
    /// The filled call to action of a destructive confirmation.
    Danger,
}

/// A text button: the accent-filled call to action or a bordered secondary one.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<(IconName, f32)>,
    variant: Variant,
    grow: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            variant,
            grow: false,
            disabled: false,
            on_click: None,
        }
    }

    /// The accent-filled button, such as "Upload files".
    pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(id, label, Variant::Primary)
    }

    /// A bordered button for secondary actions such as "Cancel".
    pub fn outline(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(id, label, Variant::Outline)
    }

    /// The accent-red button that confirms an irreversible action.
    pub fn danger(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(id, label, Variant::Danger)
    }

    pub fn icon(mut self, icon: IconName, stroke: f32) -> Self {
        self.icon = Some((icon, stroke));
        self
    }

    /// Dims the button and ignores clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Fills the free width of a flex row.
    pub fn grow(mut self) -> Self {
        self.grow = true;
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

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let filled = self.variant != Variant::Outline;
        let fill = if self.variant == Variant::Danger {
            colors.danger
        } else {
            colors.accent
        };
        let label_color = if self.variant == Variant::Danger {
            colors.panel
        } else {
            colors.on_accent
        };
        let (height, radius, gap) = if filled {
            (
                metrics::UPLOAD_BUTTON_HEIGHT,
                metrics::RADIUS_BUTTON,
                metrics::UPLOAD_BUTTON_GAP,
            )
        } else {
            (
                metrics::OUTLINE_BUTTON_HEIGHT,
                metrics::RADIUS_CONTROL,
                metrics::UPLOAD_BUTTON_GAP,
            )
        };
        let handler = self.on_click;
        div()
            .id(self.id)
            .flex()
            .items_center()
            .justify_center()
            .gap(gap)
            .h(height)
            .px(if filled {
                metrics::BUTTON_PADDING_X
            } else {
                metrics::OUTLINE_BUTTON_PADDING_X
            })
            .rounded(radius)
            .text_size(metrics::FONT_SIZE_BASE)
            .font_weight(FontWeight::MEDIUM)
            .occlude()
            .tab_index(0)
            .focus_visible(|style| style.shadow(ring(metrics::FOCUS_RING_WIDTH, colors.accent)))
            .when(self.disabled, |button| {
                button.opacity(metrics::DISABLED_OPACITY)
            })
            .when(!self.disabled, |button| button.cursor_pointer())
            .when(self.grow, |button| button.flex_1())
            .when(filled, |button| button.bg(fill).text_color(label_color))
            .when(!filled, |button| {
                button
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel)
                    .text_color(colors.text)
                    .hover(|style| style.bg(colors.hover))
            })
            .when_some(self.icon, |button, (name, stroke)| {
                button.child(
                    Icon::new(name)
                        .size(metrics::ICON_SIZE_SMALL)
                        .stroke(stroke),
                )
            })
            .child(self.label)
            .when_some(handler.filter(|_| !self.disabled), |button, handler| {
                button.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
