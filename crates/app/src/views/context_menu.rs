//! The menu that opens on right-click of a row.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, anchored, deferred, div};
use nimbo_core::View;

use super::close_on_outside_press;
use crate::commands::{self, Command};
use crate::drive_model::DriveModel;
use crate::state::{Popover, ShellState};
use crate::theme::EnvExt;
use crate::ui::components::{Menu, MenuItem, MenuSeparator};
use crate::ui::metrics;

/// The context menu for the current selection, placed at the point where it
/// was opened. `None` while the menu is closed or nothing is selected.
pub fn context_menu(
    shell: &Entity<ShellState>,
    drive: &Entity<DriveModel>,
    cx: &App,
) -> Option<AnyElement> {
    let state = shell.read(cx);
    if state.popover() != Some(Popover::Context) {
        return None;
    }
    let model = drive.read(cx);
    let selected = model.selected();
    if selected.is_empty() {
        return None;
    }
    let env = cx.env();
    let all_starred = selected.iter().all(|entry| entry.starred);
    let groups = commands::menu(selected.len(), *model.view() == View::Trash, all_starred);

    let mut menu = Menu::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            menu = menu.child(MenuSeparator);
        }
        for command in group {
            menu = menu.child(menu_item(command, shell, drive, env.t(command.label_key())));
        }
    }
    Some(
        deferred(
            anchored()
                .position(state.context_position())
                .snap_to_window_with_margin(metrics::CONTEXT_MENU_MARGIN)
                .child(
                    div()
                        .on_mouse_down_out(close_on_outside_press(shell.clone(), Popover::Context))
                        .child(menu),
                ),
        )
        .with_priority(1)
        .into_any_element(),
    )
}

fn menu_item(
    command: Command,
    shell: &Entity<ShellState>,
    drive: &Entity<DriveModel>,
    label: String,
) -> MenuItem {
    let (shell, drive) = (shell.clone(), drive.clone());
    let item = MenuItem::new(gpui_kit::SharedString::from(format!(
        "context-{}",
        command.id()
    )))
    .icon(command.icon())
    .child(label)
    .on_click(move |_, _, cx| {
        shell.update(cx, |shell, cx| shell.close_popover(Popover::Context, cx));
        drive.update(cx, |drive, cx| drive.run(command, cx));
    });
    if command.is_destructive() {
        item.danger()
    } else {
        item
    }
}
