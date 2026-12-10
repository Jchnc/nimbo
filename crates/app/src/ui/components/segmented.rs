use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, FontWeight, SharedString, Window, div};

use super::{ClickHandler, ring};
use crate::theme::EnvExt;
use crate::ui::metrics;

struct Segment {
    label: SharedString,
    selected: bool,
    on_click: ClickHandler,
}

/// A small group of mutually exclusive choices, such as a permission role.
/// Stateless: the caller says which segment is selected and handles clicks.
#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    segments: Vec<Segment>,
}

impl Segmented {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            segments: Vec::new(),
        }
    }

    pub fn segment(
        mut self,
        label: impl Into<SharedString>,
        selected: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.segments.push(Segment {
            label: label.into(),
            selected,
            on_click: std::rc::Rc::new(on_click),
        });
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let id = self.id;
        div()
            .flex()
            .flex_none()
            .p(metrics::SEGMENT_PADDING)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.muted)
            .children(
                self.segments
                    .into_iter()
                    .enumerate()
                    .map(|(index, segment)| {
                        let handler = segment.on_click;
                        div()
                            .id((id.clone(), index))
                            .flex()
                            .items_center()
                            .h(metrics::SEGMENT_HEIGHT)
                            .px(metrics::SEGMENT_PADDING_X)
                            .rounded(metrics::SEGMENT_RADIUS)
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .cursor_pointer()
                            .occlude()
                            .tab_index(0)
                            .focus_visible(|style| {
                                style.shadow(ring(metrics::FOCUS_RING_WIDTH, colors.accent))
                            })
                            .when(segment.selected, |item| {
                                item.bg(colors.panel)
                                    .text_color(colors.text)
                                    .font_weight(FontWeight::MEDIUM)
                            })
                            .when(!segment.selected, |item| {
                                item.text_color(colors.text2)
                                    .hover(|style| style.text_color(colors.text))
                            })
                            .child(segment.label)
                            .on_click(move |event, window, cx| handler(event, window, cx))
                    }),
            )
    }
}
