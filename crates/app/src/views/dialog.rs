//! The modal dialog over the window: the host that decides which dialog is
//! up, the shared frame, and the plain message dialogs.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, IntoElement, MouseButton,
    SharedString, Window, deferred, div, px,
};

use super::{
    command_palette, confirm_dialog, move_dialog, new_folder_dialog, rename_dialog, share_dialog,
};
use crate::accounts::AccountsModel;
use crate::drive_model::DriveModel;
use crate::state::{Dialog, ShellState, SignInFailure};
use crate::theme::EnvExt;
use crate::ui::components::{Button, Menu};
use crate::ui::metrics;

/// Shows whichever dialog the shell state asks for. Dialogs that hold input
/// state are views created when they open and dropped when they close.
pub struct DialogHost {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
    drive: Entity<DriveModel>,
    /// The file list's focus, which dialogs hand the keyboard back to.
    list_focus: FocusHandle,
    open: Option<(Dialog, Option<AnyView>)>,
}

impl DialogHost {
    pub fn new(
        shell: Entity<ShellState>,
        accounts: Entity<AccountsModel>,
        drive: Entity<DriveModel>,
        list_focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        Self {
            shell,
            accounts,
            drive,
            list_focus,
            open: None,
        }
    }

    /// The view of a dialog with state of its own; `None` for message dialogs.
    fn build(
        &self,
        dialog: &Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyView> {
        let (shell, drive) = (self.shell.clone(), self.drive.clone());
        Some(match dialog {
            Dialog::SessionExpired { .. } | Dialog::SignInFailed(_) => return None,
            Dialog::Rename { id, name } => {
                rename_dialog::open(id.clone(), name.clone(), shell, drive, window, cx)
            }
            Dialog::NewFolder => new_folder_dialog::open(shell, drive, window, cx),
            Dialog::Move { ids } => move_dialog::open(ids.clone(), shell, drive, window, cx),
            Dialog::Share { id, name } => {
                share_dialog::open(id.clone(), name.clone(), shell, drive, window, cx)
            }
            Dialog::ConfirmDelete { ids, name } => {
                confirm_dialog::delete_forever(ids.clone(), name.clone(), shell, drive, window, cx)
            }
            Dialog::ConfirmEmptyTrash => confirm_dialog::empty_trash(shell, drive, window, cx),
            Dialog::CommandPalette => command_palette::open(
                shell,
                drive,
                self.accounts.clone(),
                self.list_focus.clone(),
                window,
                cx,
            ),
            Dialog::ConfirmTrash { ids, name, bytes } => {
                confirm_dialog::trash(ids.clone(), name.clone(), *bytes, shell, drive, window, cx)
            }
        })
    }
}

impl Render for DialogHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.shell.read(cx).dialog().cloned() else {
            self.open = None;
            return div().into_any_element();
        };
        if self.open.as_ref().map(|(open, _)| open) != Some(&dialog) {
            let view = self.build(&dialog, window, cx);
            self.open = Some((dialog.clone(), view));
        }
        let panel = match self.open.as_ref().and_then(|(_, view)| view.clone()) {
            Some(view) => view.into_any_element(),
            None => message_panel(&dialog, &self.shell, &self.accounts, cx),
        };
        let shell = self.shell.clone();
        let placement = match dialog {
            Dialog::CommandPalette => Placement::Top,
            _ => Placement::Center,
        };
        backdrop(
            panel,
            placement,
            move |cx| shell.update(cx, |shell, cx| shell.close_dialog(cx)),
            cx,
        )
    }
}

/// Where a dialog sits on the dimmed layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Center,
    /// Near the top edge, where the list below the input has room to grow.
    Top,
}

/// The dimmed layer over the window with `panel` placed on it. Clicking
/// outside the panel calls `close`.
///
/// The corner holding the window controls stays clear of the layer, so
/// minimize, maximize and close keep working while a dialog is up.
fn backdrop(
    panel: AnyElement,
    placement: Placement,
    close: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let env = cx.env();
    let dim = env.colors().backdrop;
    let controls = if env.os.uses_native_window_controls() {
        px(0.)
    } else {
        metrics::WINDOW_CONTROLS_WIDTH
    };
    let close: Rc<dyn Fn(&mut App)> = Rc::new(close);
    let layer = |close: Rc<dyn Fn(&mut App)>| {
        div()
            .absolute()
            .left_0()
            .bg(dim)
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| close(cx))
    };
    deferred(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .child(
                layer(close.clone())
                    .top_0()
                    .right(controls)
                    .h(metrics::WINDOW_CONTROL_HEIGHT),
            )
            .child(
                layer(close)
                    .top(metrics::WINDOW_CONTROL_HEIGHT)
                    .right_0()
                    .bottom_0(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .flex()
                    .justify_center()
                    .map(|stage| match placement {
                        Placement::Center => stage.items_center(),
                        Placement::Top => stage.items_start().pt(metrics::PALETTE_TOP_OFFSET),
                    })
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(panel),
                    ),
            ),
    )
    .with_priority(10)
    .into_any_element()
}

/// The shared surface of every dialog: the panel with its title on top.
/// Callers add the body and, last, [`actions`].
pub(super) fn panel(title: impl Into<SharedString>) -> Menu {
    Menu::new()
        .w(metrics::DIALOG_WIDTH)
        .p(metrics::DIALOG_PADDING)
        .gap(metrics::DIALOG_GAP)
        .rounded(metrics::RADIUS_PANEL)
        .child(
            div()
                .text_size(metrics::FONT_SIZE_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
}

/// The right-aligned button row at the bottom of a dialog.
pub(super) fn actions(buttons: impl IntoIterator<Item = Button>) -> impl IntoElement {
    div()
        .flex()
        .justify_end()
        .gap(metrics::DIALOG_ACTIONS_GAP)
        .mt(metrics::DIALOG_ACTIONS_MARGIN_TOP)
        .children(buttons)
}

/// A field caption above an input or a group of controls.
pub(super) fn caption(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_size(metrics::FONT_SIZE_SMALL)
        .text_color(cx.env().colors().text2)
        .child(text.into())
}

/// The dialogs that only show a message and one button.
fn message_panel(
    dialog: &Dialog,
    shell: &Entity<ShellState>,
    accounts: &Entity<AccountsModel>,
    cx: &App,
) -> AnyElement {
    let env = cx.env();
    let colors = env.colors();
    let (title, text) = match dialog {
        Dialog::SessionExpired { email } => (
            env.t("dialog.session_expired.title"),
            env.t_with("dialog.session_expired.text", &[("email", email)]),
        ),
        Dialog::SignInFailed(failure) => {
            let key = match failure {
                SignInFailure::Denied => "dialog.sign_in_failed.denied",
                SignInFailure::TimedOut => "dialog.sign_in_failed.timed_out",
                SignInFailure::Other => "dialog.sign_in_failed.generic",
            };
            (env.t("dialog.sign_in_failed.title"), env.t(key))
        }
        _ => return div().into_any_element(),
    };
    let close = {
        let shell = shell.clone();
        move |cx: &mut App| shell.update(cx, |shell, cx| shell.close_dialog(cx))
    };
    let action = match dialog {
        Dialog::SessionExpired { .. } => {
            let accounts = accounts.clone();
            Button::primary("dialog-sign-in", env.t("dialog.session_expired.sign_in")).on_click(
                move |_, _, cx| {
                    close(cx);
                    accounts.update(cx, |accounts, cx| accounts.request_add(cx));
                },
            )
        }
        _ => Button::outline("dialog-close", env.t("dialog.sign_in_failed.close"))
            .on_click(move |_, _, cx| close(cx)),
    };
    panel(title)
        .child(div().text_color(colors.text2).child(text))
        .child(actions([action]))
        .into_any_element()
}
