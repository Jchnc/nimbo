//! Receiving files dragged in from the operating system: the drop handlers of
//! the content panel and the overlay shown while a drag is over it.

use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, ExternalPaths, FontWeight, div};

use super::transfers::upload;
use crate::assets::IconName;
use crate::state::ShellState;
use crate::theme::{Env, EnvExt};
use crate::transfers_model::{DragState, TransfersModel, upload_destination};
use crate::ui::components::{Button, Icon};
use crate::ui::metrics;

/// Makes `panel` a drop target for files from the operating system.
///
/// Dragging over it shows the overlay (see [`DropOverlay`]), dropping uploads
/// the files and folders, and leaving it hides the overlay again.
pub fn accept_file_drops<E: InteractiveElement>(
    panel: E,
    shell: Entity<ShellState>,
    model: Entity<TransfersModel>,
) -> E {
    let moved = model.clone();
    let dropped = model.clone();
    panel
        .on_drag_move::<ExternalPaths>(move |event, _, cx| {
            // Drag moves are reported for the whole window; only those over
            // the panel count.
            let over = event.bounds.contains(&event.event.position);
            moved.update(cx, |model, cx| {
                if over {
                    model.drag_entered(cx);
                } else {
                    model.drag_ended(cx);
                }
            });
        })
        .on_drop::<ExternalPaths>(move |dragged, _, cx| {
            let cancelled = dropped.read(cx).drag() == DragState::Dismissed;
            dropped.update(cx, |model, cx| model.drag_ended(cx));
            if !cancelled {
                upload(&shell, dragged.paths().to_vec(), cx);
            }
        })
        .on_file_drop_exit(move |_, _, cx| model.update(cx, |model, cx| model.drag_ended(cx)))
}

/// The layer announcing where a drop will upload to.
#[derive(IntoElement)]
pub struct DropOverlay {
    shell: Entity<ShellState>,
    model: Entity<TransfersModel>,
}

impl DropOverlay {
    pub fn new(shell: Entity<ShellState>, model: Entity<TransfersModel>) -> Self {
        Self { shell, model }
    }
}

/// Splits a "Drop to upload to {folder}" template around its placeholder so
/// the folder name can be styled on its own.
fn split_title(template: &str) -> (&str, &str) {
    template.split_once("{folder}").unwrap_or((template, ""))
}

fn title(env: &Env, folder: String) -> impl IntoElement {
    let template = env.t("drop.title");
    let (before, after) = split_title(&template);
    div()
        .flex()
        .flex_wrap()
        .justify_center()
        .text_size(metrics::FONT_SIZE_HERO)
        .font_weight(FontWeight::SEMIBOLD)
        .child(before.to_owned())
        .child(div().text_color(env.colors().accent_text).child(folder))
        .child(after.to_owned())
}

impl RenderOnce for DropOverlay {
    fn render(self, _window: &mut gpui_kit::Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let folder = upload_destination(self.shell.read(cx), env).label;
        let model = self.model;
        div()
            .absolute()
            .top(metrics::DROP_INSET)
            .right(metrics::DROP_INSET)
            .bottom(metrics::DROP_INSET)
            .left(metrics::DROP_INSET)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(metrics::DROP_GAP)
            .border(metrics::DROP_BORDER)
            .border_dashed()
            .border_color(colors.accent)
            .rounded(metrics::DROP_RADIUS)
            .bg(colors.overlay)
            .text_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(metrics::DROP_ICON_BOX)
                    .rounded(metrics::RADIUS_EMPTY_ICON)
                    .bg(colors.accent_soft)
                    .text_color(colors.accent_text)
                    .child(
                        Icon::new(IconName::CloudUpload)
                            .size(metrics::ICON_SIZE_DROP)
                            .stroke(metrics::ICON_STROKE_CHECK),
                    ),
            )
            .child(title(env, folder))
            .child(
                div()
                    .max_w(metrics::DROP_TEXT_MAX_WIDTH)
                    .text_size(metrics::FONT_SIZE_BASE)
                    .text_color(colors.text2)
                    .child(env.t("drop.text")),
            )
            .child(
                div().mt(metrics::DROP_BUTTON_MARGIN_TOP).child(
                    Button::outline("drop-cancel", env.t("drop.cancel")).on_click(
                        move |_, _, cx| model.update(cx, |model, cx| model.dismiss_drag(cx)),
                    ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_splits_around_the_folder() {
        assert_eq!(
            split_title("Suelta para subir a {folder}"),
            ("Suelta para subir a ", "")
        );
        assert_eq!(
            split_title("Upload to {folder} now"),
            ("Upload to ", " now")
        );
        assert_eq!(split_title("No placeholder"), ("No placeholder", ""));
    }
}
