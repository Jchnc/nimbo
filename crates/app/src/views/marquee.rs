//! Rubber-band selection: press on empty space in the list and drag to
//! select what the rectangle touches.
//!
//! # The rule
//!
//! A left press starts a marquee unless it lands on a *drag handle*:
//!
//! - Table and compact rows: the icon and name are the handle (dragging them
//!   moves the entries); everywhere else on the row (checkbox, other columns,
//!   the blank part of the name column) starts a marquee, as in Windows
//!   Explorer's details view.
//! - Grid: a card is entirely a handle; the gaps, the margins and the space
//!   after the last row start a marquee.
//!
//! Dragging a selected handle moves the whole selection, dragging an
//! unselected one moves just that entry. The pointer must travel a few pixels
//! before a marquee begins, so a plain click still selects (on a row) or
//! clears the selection (on empty space). Ctrl or Shift adds to the selection
//! instead of replacing it. Near the top or bottom edge the list scrolls and
//! the rectangle keeps growing with it.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, Context, DispatchPhase, Entity, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Task, UniformListScrollHandle, canvas, div, point, px,
};
use nimbo_core::FileId;

use crate::drive_model::DriveModel;
use crate::geometry::{Arrangement, Rect, autoscroll_step, past_threshold};
use crate::theme::Colors;
use crate::ui::metrics;

/// What a left press landed on, as far as the marquee cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressTarget {
    /// Something that can be dragged away: the press is not a marquee.
    Handle,
    /// A row or card that is not a handle.
    Item,
}

/// Elements record here where a press landed. Presses bubble from the
/// innermost element out, so by the time the list sees one, the claim says
/// what was under the pointer.
#[derive(Clone, Default)]
pub struct PressClaim(Rc<Cell<Option<Press>>>);

/// Where a press happened and what it landed on.
type Press = (Point<Pixels>, PressTarget);

impl PressClaim {
    /// Records that the press at `position` landed on a `target`; a handle
    /// is not downgraded by the row around it.
    pub fn mark(&self, position: Point<Pixels>, target: PressTarget) {
        let keep = matches!(self.0.get(), Some((at, PressTarget::Handle)) if at == position);
        if !keep {
            self.0.set(Some((position, target)));
        }
    }

    /// What the press at `position` landed on, if anything claimed it.
    fn take(&self, position: Point<Pixels>) -> Option<PressTarget> {
        self.0
            .take()
            .filter(|(at, _)| *at == position)
            .map(|(_, target)| target)
    }
}

/// A press that may become a marquee.
struct Drag {
    /// Where the press happened, in window coordinates.
    start: Point<Pixels>,
    /// The press in the coordinates of the scrolled content, so the
    /// rectangle stays attached to the content while it scrolls.
    origin: (f32, f32),
    pointer: Point<Pixels>,
    /// Whether the pointer has travelled far enough for this to be a marquee.
    active: bool,
    /// What was selected before and stays selected (Ctrl / Shift).
    base: HashSet<FileId>,
    /// The entries under the rectangle at the last update.
    hits: Option<Vec<usize>>,
    /// A press on empty space that never became a marquee clears the selection.
    clears_selection: bool,
}

/// The marquee of the file list: its state, and the window-level listeners
/// that follow the pointer even outside the list.
pub struct Marquee {
    drive: Entity<DriveModel>,
    scroll: UniformListScrollHandle,
    claim: PressClaim,
    /// The list's area in window coordinates, from the last frame.
    bounds: Bounds<Pixels>,
    arrangement: Arrangement,
    drag: Option<Drag>,
    autoscroll: Option<Task<()>>,
}

impl Marquee {
    pub fn new(drive: Entity<DriveModel>, scroll: UniformListScrollHandle) -> Self {
        Self {
            drive,
            scroll,
            claim: PressClaim::default(),
            bounds: Bounds::default(),
            arrangement: Arrangement::Rows { height: 1. },
            drag: None,
            autoscroll: None,
        }
    }

    pub fn claim(&self) -> &PressClaim {
        &self.claim
    }

    /// Width of the list as last measured, once it has been.
    pub fn width(&self) -> Option<f32> {
        let width = f32::from(self.bounds.size.width);
        (width > 0.).then_some(width)
    }

    /// Height of the list as last measured.
    pub fn height(&self) -> f32 {
        f32::from(self.bounds.size.height)
    }

    /// Tells the marquee how the entries are laid out this frame.
    pub fn set_arrangement(&mut self, arrangement: Arrangement) {
        self.arrangement = arrangement;
    }

    /// Records the list's area; notifies when its size changed, since the
    /// grid's columns depend on it.
    fn set_bounds(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let resized = (bounds.size.width - self.bounds.size.width).abs() > px(0.5)
            || (bounds.size.height - self.bounds.size.height).abs() > px(0.5);
        self.bounds = bounds;
        if resized {
            cx.notify();
        }
    }

    fn offset_y(&self) -> f32 {
        f32::from(self.scroll.0.borrow().base_handle.offset().y)
    }

    /// `position` in the coordinates of the scrolled content.
    fn to_content(&self, position: Point<Pixels>) -> (f32, f32) {
        (
            f32::from(position.x - self.bounds.origin.x),
            f32::from(position.y - self.bounds.origin.y) - self.offset_y(),
        )
    }

    /// A left press in the list.
    pub fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let target = self.claim.take(event.position);
        if target == Some(PressTarget::Handle) {
            return;
        }
        let additive = event.modifiers.secondary(cx) || event.modifiers.shift;
        let base = if additive {
            self.drive.read(cx).selection().ids().clone()
        } else {
            HashSet::new()
        };
        self.drag = Some(Drag {
            start: event.position,
            origin: self.to_content(event.position),
            pointer: event.position,
            active: false,
            base,
            hits: None,
            clears_selection: target.is_none() && !additive,
        });
        // The next paint registers the listeners that follow the pointer.
        cx.notify();
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // The button was released where we could not see it.
            self.finish(cx);
            return;
        }
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        drag.pointer = event.position;
        if !drag.active {
            let (a, b) = (drag.start, event.position);
            if !past_threshold(
                (f32::from(a.x), f32::from(a.y)),
                (f32::from(b.x), f32::from(b.y)),
            ) {
                return;
            }
            drag.active = true;
            self.autoscroll = Some(self.start_autoscroll(cx));
        }
        self.update_selection(cx);
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.autoscroll = None;
        let Some(drag) = self.drag.take() else {
            return;
        };
        if !drag.active && drag.clears_selection {
            self.drive.update(cx, |drive, cx| {
                drive.clear_selection(cx);
            });
        }
        cx.notify();
    }

    /// The rectangle of the marquee in content coordinates.
    fn content_rect(&self) -> Option<Rect> {
        let drag = self.drag.as_ref().filter(|drag| drag.active)?;
        Some(Rect::from_corners(
            drag.origin,
            self.to_content(drag.pointer),
        ))
    }

    /// Selects what the rectangle touches now.
    fn update_selection(&mut self, cx: &mut Context<Self>) {
        let Some(rect) = self.content_rect() else {
            return;
        };
        let count = self.drive.read(cx).entries().len();
        let hits = self.arrangement.hits(&rect, count);
        if let Some(drag) = self
            .drag
            .as_mut()
            .filter(|drag| drag.hits.as_ref() != Some(&hits))
        {
            let base = drag.base.clone();
            drag.hits = Some(hits.clone());
            self.drive
                .update(cx, |drive, cx| drive.marquee_select(&base, &hits, cx));
        }
        cx.notify();
    }

    /// Scrolls the list while the pointer is near its top or bottom edge,
    /// even when it is held still.
    fn start_autoscroll(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(metrics::MARQUEE_TICK).await;
                let alive = this.update(cx, |this, cx| this.autoscroll_tick(cx));
                if alive.is_err() {
                    break;
                }
            }
        })
    }

    fn autoscroll_tick(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.active) else {
            return;
        };
        let y = f32::from(drag.pointer.y - self.bounds.origin.y);
        let step = autoscroll_step(
            y,
            self.height(),
            metrics::MARQUEE_EDGE,
            metrics::MARQUEE_MAX_STEP,
        );
        if step == 0. {
            return;
        }
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let limit = f32::from(handle.max_offset().y).max(0.);
        let target = (f32::from(offset.y) - step).clamp(-limit, 0.);
        if (target - f32::from(offset.y)).abs() < f32::EPSILON {
            return;
        }
        handle.set_offset(point(offset.x, px(target)));
        self.update_selection(cx);
    }

    /// Follows the pointer for as long as a press is down, and measures the
    /// list. Placed over the list; draws nothing.
    pub fn tracker(entity: &Entity<Self>) -> impl IntoElement {
        let (measure, listen) = (entity.clone(), entity.clone());
        canvas(
            move |bounds, _, cx| measure.update(cx, |this, cx| this.set_bounds(bounds, cx)),
            move |_, (), window, cx| {
                if listen.read(cx).drag.is_none() {
                    return;
                }
                let moved = listen.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moved.update(cx, |this, cx| this.pointer_moved(event, cx));
                    }
                });
                let released = listen.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        released.update(cx, |this, cx| this.finish(cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The rectangle being drawn, in the list's own coordinates.
    pub fn overlay(&self, colors: &Colors) -> Option<impl IntoElement> {
        let rect = self.content_rect()?;
        let offset = self.offset_y();
        Some(
            div()
                .absolute()
                .left(px(rect.left))
                .top(px(rect.top + offset))
                .w(px(rect.right - rect.left))
                .h(px(rect.bottom - rect.top))
                .bg(colors.accent_soft)
                .border_1()
                .border_color(colors.accent_border)
                .rounded(metrics::RADIUS_KBD),
        )
    }
}
