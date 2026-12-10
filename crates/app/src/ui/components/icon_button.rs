use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, MouseButton, MouseDownEvent, Pixels, Window, div,
};

use super::{ClickHandler, Icon, PressHandler};
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// A square icon button for headers, footers and toolbars.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: IconName,
    stroke: f32,
    bordered: bool,
    selected: bool,
    dimmed: bool,
    on_click: Option<ClickHandler>,
    on_press: Option<PressHandler>,
    children: Vec<AnyElement>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName) -> Self {
        Self {
            id: id.into(),
            icon,
            stroke: metrics::ICON_STROKE_HEADER,
            bordered: false,
            selected: false,
            dimmed: false,
            on_click: None,
            on_press: None,
            children: Vec::new(),
        }
    }

    pub fn stroke(mut self, stroke: f32) -> Self {
        self.stroke = stroke;
        self
    }

    /// The larger variant with a border and panel background.
    pub fn bordered(mut self) -> Self {
        self.bordered = true;
        self
    }

    /// Shows the pressed look used while the button's menu or panel is open.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Fades the button, as the navigation arrows do without history.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }

    /// Acts on mouse down instead of on release, so that a button which
    /// toggles a popover works together with the popover's outside-click close.
    pub fn on_press(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_press = Some(std::rc::Rc::new(handler));
        self
    }

    fn size(&self) -> Pixels {
        if self.bordered {
            metrics::NEW_FOLDER_BUTTON_SIZE
        } else {
            metrics::ICON_BUTTON_SIZE
        }
    }
}

impl ParentElement for IconButton {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let size = self.size();
        let (radius, bordered, selected) = (
            if self.bordered {
                metrics::RADIUS_BUTTON
            } else {
                metrics::RADIUS_CONTROL
            },
            self.bordered,
            self.selected,
        );
        let (handler, press) = (self.on_click, self.on_press);
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(size)
            .min_w(size)
            .px(metrics::ICON_BUTTON_PADDING_X)
            .rounded(radius)
            .text_color(colors.text2)
            .cursor_pointer()
            .occlude()
            .when(bordered, |button| {
                button
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel)
                    .hover(|style| style.text_color(colors.text))
            })
            .when(!bordered, |button| {
                button
                    .when(selected, |button| {
                        button.bg(colors.hover).text_color(colors.text)
                    })
                    .hover(|style| style.bg(colors.hover).text_color(colors.text))
            })
            .when(self.dimmed, |button| {
                button.opacity(metrics::DISABLED_OPACITY)
            })
            .child(Icon::new(self.icon).stroke(self.stroke))
            .children(self.children)
            .when_some(press, |button, press| {
                button.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    press(event, window, cx);
                })
            })
            .when_some(handler, |button, handler| {
                button.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
