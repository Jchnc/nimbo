//! The error notice at the bottom left of the content panel.

use gpui_kit::prelude::*;
use gpui_kit::{Entity, div};

use crate::assets::IconName;
use crate::drive_model::{DriveModel, LoadError};
use crate::theme::Env;
use crate::ui::components::{Button, Icon};
use crate::ui::metrics;

/// "Could not reach Google Drive" with a retry button.
pub fn load_error_toast(
    error: &LoadError,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let colors = env.colors();
    let message = match error {
        LoadError::Network => env.t("error.network"),
        LoadError::Other(reason) => env.t_with("error.generic", &[("reason", reason)]),
    };
    let drive = drive.clone();
    div()
        .absolute()
        .left(metrics::TOAST_LEFT)
        .bottom(metrics::TOAST_BOTTOM)
        .flex()
        .items_center()
        .gap(metrics::TOAST_GAP)
        .max_w(metrics::TOAST_MAX_WIDTH)
        .py(metrics::TOAST_PADDING_Y)
        .pl(metrics::TOAST_PADDING_LEFT)
        .pr(metrics::TOAST_PADDING_RIGHT)
        .border_1()
        .border_color(colors.border)
        .rounded(metrics::TOAST_RADIUS)
        .bg(colors.panel)
        .shadow(colors.shadow.clone())
        .occlude()
        .child(
            Icon::new(IconName::CircleAlert)
                .size(metrics::ICON_SIZE_TOAST)
                .color(colors.danger),
        )
        .child(div().min_w_0().child(message))
        .child(
            Button::outline("load-retry", env.t("common.retry")).on_click(move |_, _, cx| {
                drive.update(cx, |drive, cx| drive.refresh(cx));
            }),
        )
}
