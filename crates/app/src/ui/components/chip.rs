use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, Window, div};

use super::{ClickHandler, Icon};
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// A removable tag showing one active filter.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    label: SharedString,
    icon: Option<IconName>,
    on_remove: Option<ClickHandler>,
}

impl Chip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            on_remove: None,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Adds the cross that removes the filter.
    pub fn on_remove(
        mut self,
        handler: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_remove = Some(std::rc::Rc::new(handler));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let remove = self.on_remove.map(|handler| {
            div()
                .id((self.id.clone(), "remove"))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(metrics::CHIP_REMOVE_SIZE)
                .rounded(metrics::RADIUS_FULL)
                .cursor_pointer()
                .hover(|style| style.bg(colors.accent_border))
                .child(
                    Icon::new(IconName::X)
                        .size(metrics::CHIP_ICON_SIZE)
                        .stroke(metrics::ICON_STROKE),
                )
                .on_click(move |event, window, cx| handler(event, window, cx))
        });
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::CHIP_GAP)
            .h(metrics::CHIP_HEIGHT)
            .pl(metrics::CHIP_PADDING_X)
            .pr(if remove.is_some() {
                metrics::CHIP_REMOVE_INSET
            } else {
                metrics::CHIP_PADDING_X
            })
            .rounded(metrics::RADIUS_FULL)
            .border_1()
            .border_color(colors.accent_border)
            .bg(colors.accent_soft)
            .text_color(colors.accent_text)
            .text_size(metrics::FONT_SIZE_SMALL)
            .children(self.icon.map(|icon| {
                Icon::new(icon)
                    .size(metrics::CHIP_ICON_SIZE)
                    .stroke(metrics::ICON_STROKE)
            }))
            .child(div().whitespace_nowrap().child(self.label))
            .children(remove)
    }
}
