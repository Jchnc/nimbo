//! Notices when an internal drag leaves the window, so the entries can be
//! handed to the operating system (see `DriveModel::leave_window`).

use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, DispatchPhase, Entity, MouseButton, MouseMoveEvent, MouseUpEvent, Point, canvas,
};

use crate::drive_model::DriveModel;

/// An invisible element that watches the pointer while an entry is dragged.
/// Placed once, anywhere in the window; draws nothing.
pub fn drag_out_watcher(drive: &Entity<DriveModel>) -> impl IntoElement {
    let drive = drive.clone();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let moved = drive.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || event.pressed_button != Some(MouseButton::Left)
                    || !cx.has_active_drag()
                {
                    return;
                }
                let inside =
                    Bounds::new(Point::default(), window.viewport_size()).contains(&event.position);
                if !inside {
                    moved.update(cx, |drive, cx| drive.leave_window(window, cx));
                }
            });
            let released = drive.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    released.update(cx, |drive, _| drive.end_drag_out());
                }
            });
        },
    )
    .absolute()
    .size_0()
}
