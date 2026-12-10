use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, FontWeight, SharedString, Window, div};

use super::{ClickHandler, Icon};
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Outline,
}

/// A text button: the accent-filled call to action or a bordered secondary one.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<(IconName, f32)>,
    variant: Variant,
    grow: bool,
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

    pub fn icon(mut self, icon: IconName, stroke: f32) -> Self {
        self.icon = Some((icon, stroke));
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
        let primary = self.variant == Variant::Primary;
        let (height, radius, gap) = if primary {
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
            .px(if primary {
                metrics::BUTTON_PADDING_X
            } else {
                metrics::OUTLINE_BUTTON_PADDING_X
            })
            .rounded(radius)
            .text_size(metrics::FONT_SIZE_BASE)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .occlude()
            .when(self.grow, |button| button.flex_1())
            .when(primary, |button| {
                button.bg(colors.accent).text_color(colors.on_accent)
            })
            .when(!primary, |button| {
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
            .when_some(handler, |button, handler| {
                button.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
