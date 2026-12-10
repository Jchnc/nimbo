//! Small stateless widgets styled from the active palette.

mod avatar;
mod badge;
mod button;
mod checkbox;
mod chip;
mod file_icon;
mod icon;
mod icon_button;
mod kbd;
mod menu;
mod segmented;
mod switch;
mod text_field;

pub use avatar::Avatar;
pub use badge::{CountBadge, FilterDot};
pub use button::Button;
pub use checkbox::Checkbox;
pub use chip::Chip;
pub use file_icon::{FileIcon, FileIconSize, folder_glyph, folder_icon};
pub use icon::Icon;
pub use icon_button::IconButton;
pub use kbd::Kbd;
pub use menu::{Menu, MenuItem, MenuSeparator, MenuTitle};
pub use segmented::Segmented;
pub use switch::Switch;
pub use text_field::TextField;

use std::rc::Rc;

use gpui_kit::{App, BoxShadow, ClickEvent, Hsla, MouseDownEvent, Pixels, Window, point, px};

/// Click callback shared by the interactive widgets.
pub(crate) type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Press callback, for toggles that must act on mouse down (see `Popover` handling).
pub(crate) type PressHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// A solid outline of `width` drawn outside an element without affecting its layout.
pub(crate) fn ring(width: Pixels, color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: width,
        inset: false,
    }]
}
