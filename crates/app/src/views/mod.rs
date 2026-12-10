//! The screens and panels of the window.

mod account_menu;
mod appearance;
mod content;
mod details;
mod dialog;
mod drop_overlay;
mod empty_state;
mod file_row;
mod file_table;
mod header;
mod menus;
mod sidebar;
mod skeleton;
mod toast;
mod transfers;
mod welcome;
mod window_controls;

pub use content::Content;
pub use dialog::dialog_layer;
pub use header::Header;
pub use sidebar::Sidebar;
pub use welcome::Welcome;
pub use window_controls::resize_borders;

use gpui_kit::{App, Entity, MouseDownEvent, Window};

use crate::state::{Popover, ShellState};

/// A mouse-down-outside handler that closes `popover`.
///
/// Closing is deferred until the whole mouse-down has been dispatched, so a
/// press on the popover's own trigger can toggle it without the outside-click
/// close reopening it.
pub(crate) fn close_on_outside_press(
    shell: Entity<ShellState>,
    popover: Popover,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        let shell = shell.clone();
        cx.defer(move |cx| shell.update(cx, |shell, cx| shell.close_popover(popover, cx)));
    }
}
