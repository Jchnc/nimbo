use gpui_kit::Refineable as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, StyleRefinement, Window, div,
};

use super::{ClickHandler, Icon};
use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::metrics;

/// The shared surface of every menu and popover: bordered, rounded, shadowed.
/// Padding and width set by the caller replace the defaults.
#[derive(IntoElement)]
pub struct Menu {
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl Menu {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }
}

impl Styled for Menu {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Menu {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Menu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let mut surface = div()
            .flex()
            .flex_col()
            .min_w(metrics::MENU_MIN_WIDTH)
            .p(metrics::MENU_PADDING)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_MENU)
            .bg(colors.panel)
            .text_color(colors.text)
            .text_size(metrics::FONT_SIZE_BASE)
            .shadow(colors.shadow.clone())
            .occlude();
        surface.style().refine(&self.style);
        surface.children(self.children)
    }
}

/// A section heading inside a menu, such as "Sort by".
#[derive(IntoElement)]
pub struct MenuTitle {
    label: SharedString,
}

impl MenuTitle {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl RenderOnce for MenuTitle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .pt(metrics::MENU_TITLE_PADDING_TOP)
            .px(metrics::MENU_TITLE_PADDING_X)
            .pb(metrics::MENU_TITLE_PADDING_BOTTOM)
            .text_size(metrics::FONT_SIZE_CAPTION)
            .text_color(cx.env().colors().text2)
            .child(self.label)
    }
}

/// A one pixel rule between groups of menu items.
#[derive(IntoElement)]
pub struct MenuSeparator;

impl RenderOnce for MenuSeparator {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .h(gpui_kit::px(1.))
            .my(metrics::MENU_SEPARATOR_MARGIN_Y)
            .bg(cx.env().colors().border)
    }
}

/// One selectable row of a menu.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    icon: Option<IconName>,
    check: Option<bool>,
    danger: bool,
    height: gpui_kit::Pixels,
    on_click: Option<ClickHandler>,
    children: Vec<AnyElement>,
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            check: None,
            danger: false,
            height: metrics::MENU_ITEM_HEIGHT,
            on_click: None,
            children: Vec::new(),
        }
    }

    /// A leading icon.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Reserves the check column, marked when `checked`.
    pub fn checkable(mut self, checked: bool) -> Self {
        self.check = Some(checked);
        self
    }

    /// Uses the danger color for destructive actions.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn height(mut self, height: gpui_kit::Pixels) -> Self {
        self.height = height;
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

impl ParentElement for MenuItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let handler = self.on_click;
        div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(metrics::MENU_ITEM_GAP)
            .w_full()
            .h(self.height)
            .px(metrics::MENU_ITEM_PADDING_X)
            .rounded(metrics::RADIUS_MENU_ITEM)
            .cursor_pointer()
            .text_color(if self.danger {
                colors.danger
            } else {
                colors.text
            })
            .hover(|style| style.bg(colors.hover))
            .when_some(self.check, |item, checked| {
                item.child(
                    div()
                        .flex_none()
                        .w(metrics::MENU_CHECK_WIDTH)
                        .text_color(colors.accent_text)
                        .when(checked, |slot| {
                            slot.child(
                                Icon::new(IconName::Check)
                                    .size(metrics::ICON_SIZE_CHECK)
                                    .stroke(metrics::ICON_STROKE_CHECK),
                            )
                        }),
                )
            })
            .when_some(self.icon, |item, icon| {
                item.child(Icon::new(icon).size(metrics::ICON_SIZE_SMALL))
            })
            .children(self.children)
            .when_some(handler, |item, handler| {
                item.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
