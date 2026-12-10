//! Window chrome drawn by the app: drag regions, the minimize / maximize /
//! close buttons and, with client-side decorations, resize borders.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, CursorStyle, Div, ElementId, Hsla, MouseButton, ResizeEdge, Window,
    WindowControlArea, div,
};
use nimbo_platform::Os;

use crate::assets::IconName;
use crate::theme::EnvExt;
use crate::ui::components::Icon;
use crate::ui::metrics;

/// An area that moves the window when dragged and toggles maximize on a
/// double click. Windows handles both natively through the hit test; other
/// systems are driven by the mouse handlers.
pub fn drag_region() -> Div {
    div().window_control_area(WindowControlArea::Drag).when(
        Os::current() != Os::Windows,
        |region| {
            region.on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
        },
    )
}

/// Minimize, maximize / restore and close, flush with the top-right corner.
/// Renders nothing where the OS draws its own controls.
#[derive(IntoElement)]
pub struct WindowControls;

impl RenderOnce for WindowControls {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        if env.os.uses_native_window_controls() {
            return div().into_any_element();
        }
        let colors = env.colors();
        let maximize_icon = if window.is_maximized() {
            IconName::WindowRestore
        } else {
            IconName::WindowMaximize
        };
        let native_hit_test = env.os == Os::Windows;
        let control = |id: &'static str,
                       area: WindowControlArea,
                       icon: IconName,
                       hover_bg: Hsla,
                       hover_fg: Option<Hsla>,
                       action: fn(&mut Window)| {
            div()
                .id(ElementId::from(id))
                .window_control_area(area)
                .flex()
                .items_center()
                .justify_center()
                .w(metrics::WINDOW_CONTROL_WIDTH)
                .h(metrics::WINDOW_CONTROL_HEIGHT)
                .text_color(colors.text2)
                .occlude()
                .hover(move |style| {
                    let style = style.bg(hover_bg);
                    match hover_fg {
                        Some(fg) => style.text_color(fg),
                        None => style,
                    }
                })
                .child(Icon::new(icon).size(metrics::ICON_SIZE_WINDOW))
                .when(!native_hit_test, |button| {
                    button.on_click(move |_, window, _| action(window))
                })
        };
        div()
            .flex()
            .flex_none()
            .self_start()
            .ml(metrics::WINDOW_CONTROLS_MARGIN_LEFT)
            .child(control(
                "window-minimize",
                WindowControlArea::Min,
                IconName::WindowMinimize,
                colors.hover,
                None,
                |window| window.minimize_window(),
            ))
            .child(control(
                "window-maximize",
                WindowControlArea::Max,
                maximize_icon,
                colors.hover,
                None,
                |window| window.zoom_window(),
            ))
            .child(control(
                "window-close",
                WindowControlArea::Close,
                IconName::WindowClose,
                colors.close_hover_bg,
                Some(colors.close_hover_fg),
                |window| window.remove_window(),
            ))
            .into_any_element()
    }
}

/// Invisible borders that resize the window, needed only where the app draws
/// the frame itself (Linux).
pub fn resize_borders() -> Vec<AnyElement> {
    if Os::current() != Os::Linux {
        return Vec::new();
    }
    let thickness = metrics::RESIZE_BORDER;
    let edges = [
        (ResizeEdge::Top, CursorStyle::ResizeUpDown),
        (ResizeEdge::Bottom, CursorStyle::ResizeUpDown),
        (ResizeEdge::Left, CursorStyle::ResizeLeftRight),
        (ResizeEdge::Right, CursorStyle::ResizeLeftRight),
        (ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight),
        (ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight),
        (ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft),
        (ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft),
    ];
    edges
        .into_iter()
        .map(|(edge, cursor)| {
            let border = div()
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, _| {
                    window.start_window_resize(edge)
                });
            let border = match edge {
                ResizeEdge::Top => border.top_0().left(thickness).right(thickness).h(thickness),
                ResizeEdge::Bottom => border
                    .bottom_0()
                    .left(thickness)
                    .right(thickness)
                    .h(thickness),
                ResizeEdge::Left => border
                    .left_0()
                    .top(thickness)
                    .bottom(thickness)
                    .w(thickness),
                ResizeEdge::Right => border
                    .right_0()
                    .top(thickness)
                    .bottom(thickness)
                    .w(thickness),
                ResizeEdge::TopLeft => border.top_0().left_0().size(thickness),
                ResizeEdge::TopRight => border.top_0().right_0().size(thickness),
                ResizeEdge::BottomLeft => border.bottom_0().left_0().size(thickness),
                ResizeEdge::BottomRight => border.bottom_0().right_0().size(thickness),
            };
            border.into_any_element()
        })
        .collect()
}
