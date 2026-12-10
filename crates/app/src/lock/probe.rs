//! Notices input anywhere in the window, for the idle timer.
//!
//! A mouse move over a popover or dialog never reaches the root view's own
//! handlers, because those layers occlude it. Listeners registered on the
//! window itself see every event, so the probe is an empty canvas that adds
//! them while it paints.

use gpui_kit::prelude::*;
use gpui_kit::{DispatchPhase, KeyDownEvent, MouseDownEvent, MouseMoveEvent, ScrollEvent, canvas};

use super::model::Activity;

/// An element that records every input the window receives on `activity`.
pub fn input_probe(activity: Activity) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let touch = |activity: &Activity| {
                let activity = activity.clone();
                move || activity.touch()
            };
            let on_move = touch(&activity);
            window.on_mouse_event(move |_: &MouseMoveEvent, _: DispatchPhase, _, _| on_move());
            let on_press = touch(&activity);
            window.on_mouse_event(move |_: &MouseDownEvent, _: DispatchPhase, _, _| on_press());
            let on_scroll = touch(&activity);
            window.on_mouse_event(move |_: &ScrollEvent, _: DispatchPhase, _, _| on_scroll());
            let on_key = touch(&activity);
            window.on_key_event(move |_: &KeyDownEvent, _: DispatchPhase, _, _| on_key());
        },
    )
    .absolute()
    .size_0()
}
