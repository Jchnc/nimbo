//! The notices at the bottom left of the content panel: the load error with
//! its retry button, and the short note an action leaves behind.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Entity, Hsla, Pixels, div};

use crate::assets::IconName;
use crate::drive_model::{DriveModel, LoadError, Toast, ToastKind};
use crate::theme::Env;
use crate::ui::components::{Button, Icon};
use crate::ui::metrics;

/// The frame of a notice: icon, message and an optional trailing control.
fn notice(
    icon: IconName,
    icon_color: Hsla,
    message: String,
    action: Option<AnyElement>,
    bottom: Pixels,
    env: &Env,
) -> gpui_kit::Div {
    let colors = env.colors();
    div()
        .absolute()
        .left(metrics::TOAST_LEFT)
        .bottom(bottom)
        .flex()
        .items_center()
        .gap(metrics::TOAST_GAP)
        .max_w(metrics::TOAST_MAX_WIDTH)
        .py(metrics::TOAST_PADDING_Y)
        .pl(metrics::TOAST_PADDING_LEFT)
        .pr(if action.is_some() {
            metrics::TOAST_PADDING_RIGHT
        } else {
            metrics::TOAST_PADDING_LEFT
        })
        .border_1()
        .border_color(colors.border)
        .rounded(metrics::TOAST_RADIUS)
        .bg(colors.panel)
        .shadow(colors.shadow.clone())
        .occlude()
        .child(
            Icon::new(icon)
                .size(metrics::ICON_SIZE_TOAST)
                .color(icon_color),
        )
        .child(div().min_w_0().child(message))
        .children(action)
}

/// "Could not reach Google Drive" with a retry button.
pub fn load_error_toast(
    error: &LoadError,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let message = match error {
        LoadError::Network => env.t("error.network"),
        LoadError::Other(reason) => env.t_with("error.generic", &[("reason", reason)]),
    };
    let drive = drive.clone();
    let retry = Button::outline("load-retry", env.t("common.retry"))
        .on_click(move |_, _, cx| {
            drive.update(cx, |drive, cx| drive.refresh(cx));
        })
        .into_any_element();
    notice(
        IconName::CircleAlert,
        env.colors().danger,
        message,
        Some(retry),
        metrics::TOAST_BOTTOM,
        env,
    )
}

/// The outcome of an action, above the line of the selection bar: a confirmation, or why it was undone.
pub fn action_toast(toast: &Toast, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let (icon, color) = match toast.kind {
        ToastKind::Info => (IconName::CircleCheck, colors.success),
        ToastKind::Error => (IconName::CircleAlert, colors.danger),
    };
    notice(
        icon,
        color,
        toast.text.clone(),
        None,
        metrics::TOAST_ACTION_BOTTOM,
        env,
    )
}
