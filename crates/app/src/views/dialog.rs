use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FontWeight, MouseButton, deferred, div};

use crate::accounts::AccountsModel;
use crate::state::{Dialog, ShellState, SignInFailure};
use crate::theme::EnvExt;
use crate::ui::components::{Button, Menu};
use crate::ui::metrics;

/// The modal dialog over the window, if one is open. Clicking the dimmed
/// backdrop dismisses it.
pub fn dialog_layer(
    shell: &Entity<ShellState>,
    accounts: &Entity<AccountsModel>,
    cx: &App,
) -> Option<AnyElement> {
    let dialog = shell.read(cx).dialog()?.clone();
    let env = cx.env();
    let colors = env.colors();
    let (title, text) = match &dialog {
        Dialog::SessionExpired { email } => (
            env.t("dialog.session_expired.title").to_owned(),
            env.t_with("dialog.session_expired.text", &[("email", email)]),
        ),
        Dialog::SignInFailed(failure) => {
            let key = match failure {
                SignInFailure::Denied => "dialog.sign_in_failed.denied",
                SignInFailure::TimedOut => "dialog.sign_in_failed.timed_out",
                SignInFailure::Other => "dialog.sign_in_failed.generic",
            };
            (
                env.t("dialog.sign_in_failed.title").to_owned(),
                env.t(key).to_owned(),
            )
        }
    };
    let close = {
        let shell = shell.clone();
        move |cx: &mut App| shell.update(cx, |shell, cx| shell.close_dialog(cx))
    };
    let action = match &dialog {
        Dialog::SessionExpired { .. } => {
            let accounts = accounts.clone();
            let close = close.clone();
            Button::primary("dialog-sign-in", env.t("dialog.session_expired.sign_in")).on_click(
                move |_, _, cx| {
                    close(cx);
                    accounts.update(cx, |accounts, cx| accounts.request_add(cx));
                },
            )
        }
        Dialog::SignInFailed(_) => {
            let close = close.clone();
            Button::outline("dialog-close", env.t("dialog.sign_in_failed.close"))
                .on_click(move |_, _, cx| close(cx))
        }
    };
    let panel = Menu::new()
        .w(metrics::DIALOG_WIDTH)
        .p(metrics::DIALOG_PADDING)
        .gap(metrics::DIALOG_GAP)
        .rounded(metrics::RADIUS_PANEL)
        .child(
            div()
                .text_size(metrics::FONT_SIZE_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(div().text_color(colors.text2).child(text))
        .child(
            div()
                .flex()
                .justify_end()
                .mt(metrics::DIALOG_ACTIONS_MARGIN_TOP)
                .child(action),
        );
    Some(
        deferred(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.backdrop)
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| close(cx))
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(panel),
                ),
        )
        .with_priority(10)
        .into_any_element(),
    )
}
