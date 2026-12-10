//! The transfers popover and the ways uploads start: the native file dialog
//! and, through [`upload`], dropped files.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, App, ElementId, Entity, FontWeight, Hsla, PathPromptOptions,
    TextOverflow, div, relative,
};
use nimbo_transfer::{TransferId, TransferSnapshot, TransferStatus};

use super::close_on_outside_press;
use crate::assets::IconName;
use crate::state::{Popover, ShellState};
use crate::theme::{Colors, Env, EnvExt};
use crate::transfer_text::{header_summary, percent_label, status_text};
use crate::transfers_model::{BarMotion, TransfersModel, upload_destination};
use crate::ui::components::{Icon, IconButton, Menu};
use crate::ui::metrics;

/// Joins the parts of a transfer's status line.
const META_SEPARATOR: &str = "·";

/// Starts uploading `paths` (files and folders) to the folder the current
/// view stands for, and shows the transfers popover.
pub fn upload(shell: &Entity<ShellState>, paths: Vec<PathBuf>, cx: &mut App) {
    if paths.is_empty() {
        return;
    }
    let destination = upload_destination(shell.read(cx), cx.env());
    TransfersModel::global(cx).update(cx, |model, cx| model.upload(paths, destination, cx));
    shell.update(cx, |shell, cx| {
        if shell.popover() != Some(Popover::Transfers) {
            shell.toggle_popover(Popover::Transfers, cx);
        }
    });
}

/// Opens the native file dialog and uploads what the user picks.
///
/// Some platforms (Windows) cannot pick files and folders in one dialog. There
/// the dialog picks files, or folders when `folders` is set; elsewhere it
/// picks both and `folders` makes no difference.
pub fn choose_and_upload(shell: Entity<ShellState>, folders: bool, cx: &mut App) {
    let mixed = cx.can_select_mixed_files_and_dirs();
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: mixed || !folders,
        directories: mixed || folders,
        multiple: true,
        prompt: None,
    });
    cx.spawn(async move |cx| match chosen.await {
        Ok(Ok(Some(paths))) => {
            cx.update(|cx| upload(&shell, paths, cx));
        }
        Ok(Ok(None)) | Err(_) => {}
        Ok(Err(error)) => tracing::warn!(%error, "the file dialog failed"),
    })
    .detach();
}

/// The popover listing the transfers of the active account, anchored to the
/// top right corner of the content panel.
#[derive(IntoElement)]
pub struct TransfersPanel {
    shell: Entity<ShellState>,
    model: Entity<TransfersModel>,
}

impl TransfersPanel {
    pub fn new(shell: Entity<ShellState>, model: Entity<TransfersModel>) -> Self {
        Self { shell, model }
    }

    fn header(&self, summary: String, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let shell = self.shell.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::TRANSFERS_HEADER_GAP)
            .h(metrics::TRANSFERS_HEADER_HEIGHT)
            .pl(metrics::TRANSFERS_HEADER_PADDING_LEFT)
            .pr(metrics::TRANSFERS_HEADER_PADDING_RIGHT)
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(env.t("transfers.title")),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(metrics::FONT_SIZE_SMALL)
                    .text_color(colors.text2)
                    .child(summary),
            )
            .child(
                IconButton::new("transfers-close", IconName::X)
                    .side(metrics::TRANSFERS_CLOSE_SIZE)
                    .icon_size(metrics::ICON_SIZE_TRANSFER_CLOSE)
                    .stroke(metrics::ICON_STROKE_TRANSFER)
                    .on_click(move |_, _, cx| {
                        shell.update(cx, |shell, cx| {
                            shell.close_popover(Popover::Transfers, cx);
                        });
                    }),
            )
    }

    fn row(&self, transfer: &TransferSnapshot, bar: BarMotion, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let id = transfer.id;
        div()
            .id(("transfer", id.0 as usize))
            .flex()
            .flex_col()
            .gap(metrics::TRANSFER_GAP)
            .py(metrics::TRANSFER_PADDING_Y)
            .pl(metrics::TRANSFER_PADDING_LEFT)
            .pr(metrics::TRANSFER_PADDING_RIGHT)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics::TRANSFER_ROW_GAP)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_overflow(TextOverflow::Truncate("…".into()))
                            .whitespace_nowrap()
                            .font_weight(FontWeight::MEDIUM)
                            .child(transfer.name.clone()),
                    )
                    .children(percent_label(transfer).map(|percent| {
                        div()
                            .font_family(metrics::FONT_MONO)
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .text_color(colors.text2)
                            .child(percent)
                    }))
                    .child(self.action(transfer, colors)),
            )
            .child(progress_bar(transfer, bar, colors))
            .child(self.status_line(transfer, env))
    }

    /// The button at the end of a row: its icon shows the state and, where
    /// there is something to do, pressing it does that.
    fn action(&self, transfer: &TransferSnapshot, colors: &Colors) -> impl IntoElement {
        let id = transfer.id;
        let button = |name: &'static str, icon: IconName| {
            let model = self.model.clone();
            IconButton::new((name, id.0 as usize), icon)
                .side(metrics::TRANSFER_ACTION_SIZE)
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.press_action(id, cx));
                })
        };
        match transfer.status {
            TransferStatus::Active => button("pause", IconName::Pause)
                .icon_size(metrics::ICON_SIZE_TRANSFER_MEDIA)
                .filled()
                .into_any_element(),
            TransferStatus::Paused => button("resume", IconName::Play)
                .icon_size(metrics::ICON_SIZE_TRANSFER_MEDIA)
                .filled()
                .into_any_element(),
            TransferStatus::Error => button("retry", IconName::RotateCcw)
                .icon_size(metrics::ICON_SIZE_TRANSFER_STATE)
                .stroke(metrics::ICON_STROKE_TRANSFER)
                .into_any_element(),
            TransferStatus::Queued => state_mark(
                Icon::new(IconName::Clock)
                    .size(metrics::ICON_SIZE_TRANSFER_STATE)
                    .stroke(metrics::ICON_STROKE_TRANSFER)
                    .color(colors.text2),
            )
            .into_any_element(),
            TransferStatus::Done | TransferStatus::Canceled => state_mark(
                Icon::new(IconName::CircleCheck)
                    .size(metrics::ICON_SIZE_TRANSFER_DONE)
                    .stroke(metrics::ICON_STROKE_CHECK)
                    .color(colors.success),
            )
            .into_any_element(),
        }
    }

    fn status_line(&self, transfer: &TransferSnapshot, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let line = div()
            .flex()
            .flex_wrap()
            .gap_x(metrics::TRANSFER_STATUS_GAP)
            .text_size(metrics::FONT_SIZE_SMALL)
            .text_color(colors.text2);
        let text = status_text(&env.i18n, transfer);
        if transfer.status != TransferStatus::Error {
            return line.child(text);
        }
        let (model, id) = (self.model.clone(), transfer.id);
        line.child(format!("{text} {META_SEPARATOR}")).child(
            retry_link(id, env.t("transfers.retry"), colors).on_click(move |_, _, cx| {
                model.update(cx, |model, cx| model.retry(id, cx));
            }),
        )
    }

    fn empty(&self, env: &Env) -> impl IntoElement {
        div()
            .p(metrics::TRANSFERS_EMPTY_PADDING)
            .text_center()
            .text_size(metrics::FONT_SIZE_SMALL)
            .text_color(env.colors().text2)
            .child(env.t("transfers.empty"))
    }
}

/// A non-interactive state glyph, sized like the row's action button.
fn state_mark(icon: Icon) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(metrics::TRANSFER_ACTION_SIZE)
        .child(icon)
}

fn retry_link(id: TransferId, label: String, colors: &Colors) -> gpui_kit::Stateful<gpui_kit::Div> {
    let hover = colors.accent_text;
    div()
        .id(("retry-link", id.0 as usize))
        .cursor_pointer()
        .text_color(colors.accent_text)
        .hover(move |style| style.text_color(hover).underline())
        .child(label)
}

fn bar_color(status: TransferStatus, colors: &Colors) -> Hsla {
    match status {
        TransferStatus::Done => colors.success,
        TransferStatus::Paused => colors.text3,
        TransferStatus::Error => colors.danger,
        TransferStatus::Active | TransferStatus::Queued | TransferStatus::Canceled => colors.accent,
    }
}

/// The progress track and its fill, which glides to each new value.
fn progress_bar(transfer: &TransferSnapshot, bar: BarMotion, colors: &Colors) -> impl IntoElement {
    let fill = div()
        .h_full()
        .rounded(metrics::RADIUS_FULL)
        .bg(bar_color(transfer.status, colors));
    let fill = if (bar.to - bar.from).abs() > f32::EPSILON {
        let (from, to) = (bar.from, bar.to);
        fill.with_animation(
            ElementId::from(format!("bar-{}-{}", transfer.id.0, bar.generation)),
            Animation::new(metrics::TRANSFER_BAR_ANIMATION),
            move |fill, progress| fill.w(relative(from + (to - from) * progress)),
        )
        .into_any_element()
    } else {
        fill.w(relative(bar.to)).into_any_element()
    };
    div()
        .h(metrics::TRANSFER_BAR_HEIGHT)
        .rounded(metrics::RADIUS_FULL)
        .bg(colors.hover)
        .overflow_hidden()
        .child(fill)
}

impl RenderOnce for TransfersPanel {
    fn render(self, _window: &mut gpui_kit::Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let model = self.model.read(cx);
        let summary = header_summary(&env.i18n, model.queue());
        let rows: Vec<_> = model
            .listed()
            .map(|transfer| {
                let bar = model.bar(transfer.id).unwrap_or(BarMotion {
                    from: 0.0,
                    to: 0.0,
                    generation: 0,
                });
                self.row(transfer, bar, env).into_any_element()
            })
            .collect();
        let list = div()
            .id("transfers-list")
            .max_h(metrics::TRANSFERS_LIST_MAX_HEIGHT)
            .overflow_y_scroll()
            .py(metrics::TRANSFERS_LIST_PADDING_Y)
            .when(rows.is_empty(), |list| list.child(self.empty(env)))
            .children(rows);
        div()
            .absolute()
            .top(metrics::TRANSFERS_TOP)
            .right(metrics::TRANSFERS_RIGHT)
            .on_mouse_down_out(close_on_outside_press(
                self.shell.clone(),
                Popover::Transfers,
            ))
            .child(
                Menu::new()
                    .w(metrics::TRANSFERS_WIDTH)
                    .p_0()
                    .rounded(metrics::RADIUS_PANEL)
                    .overflow_hidden()
                    .child(self.header(summary, env))
                    .child(list),
            )
    }
}
