//! Confirmations of irreversible actions: deleting items forever and
//! emptying the trash. The primary button is red and is never the default.

use gpui_kit::AppContext as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, Context, Entity, FocusHandle, IntoElement, Window, div};
use nimbo_core::FileId;

use super::dialog::{DialogHost, actions, panel};
use crate::drive_model::DriveModel;
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::Button;

/// What is being confirmed.
enum Action {
    DeleteForever { ids: Vec<FileId>, name: String },
    EmptyTrash,
}

struct ConfirmDialog {
    action: Action,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    /// Holds the keyboard focus so Esc and Tab work from the first moment.
    focus: FocusHandle,
}

pub fn delete_forever(
    ids: Vec<FileId>,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    open(
        Action::DeleteForever { ids, name },
        shell,
        drive,
        window,
        cx,
    )
}

pub fn empty_trash(
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    open(Action::EmptyTrash, shell, drive, window, cx)
}

fn open(
    action: Action,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    cx.new(|cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        ConfirmDialog {
            action,
            shell,
            drive,
            focus,
        }
    })
    .into()
}

impl ConfirmDialog {
    fn confirm(&mut self, cx: &mut Context<Self>) {
        match &self.action {
            Action::DeleteForever { ids, .. } => {
                let ids = ids.clone();
                self.drive
                    .update(cx, |drive, cx| drive.delete_forever(ids, cx));
            }
            Action::EmptyTrash => self.drive.update(cx, |drive, cx| drive.empty_trash(cx)),
        }
        self.close(cx);
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let (title, text, confirm) = match &self.action {
            Action::DeleteForever { ids, name } => {
                let text = env.i18n.plural_with(
                    "dialog.delete_forever.text",
                    ids.len() as u64,
                    &[("name", name)],
                );
                (
                    env.t("dialog.delete_forever.title"),
                    text,
                    env.t("dialog.delete_forever.confirm"),
                )
            }
            Action::EmptyTrash => (
                env.t("dialog.delete_forever.empty_trash_title"),
                env.t("dialog.delete_forever.empty_trash_text"),
                env.t("dialog.delete_forever.empty_trash_confirm"),
            ),
        };
        div().id("confirm-dialog").track_focus(&self.focus).child(
            panel(title)
                .child(div().text_color(colors.text2).child(text))
                .child(actions([
                    Button::outline("dialog-cancel", env.t("common.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    Button::danger("dialog-confirm", confirm)
                        .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
                ])),
        )
    }
}
