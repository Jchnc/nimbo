//! "New folder": asks for a name and creates the folder in the open location.

use std::rc::Rc;

use gpui_kit::{AnyView, AppContext as _, Context, Entity, Window};

use super::dialog::DialogHost;
use super::name_dialog::{NameDialog, NameDialogConfig};
use crate::drive_model::DriveModel;
use crate::state::ShellState;
use crate::theme::EnvExt;

pub fn open(
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    let config = NameDialogConfig {
        title: "dialog.new_folder.title",
        label: "dialog.new_folder.label",
        confirm: "dialog.new_folder.confirm",
        initial: cx.env().t("dialog.new_folder.default_name"),
        submit: Rc::new(move |name, cx| {
            drive.update(cx, |drive, cx| drive.create_folder(name, cx));
        }),
    };
    cx.new(|cx| NameDialog::view(config, shell, window, cx))
        .into()
}
