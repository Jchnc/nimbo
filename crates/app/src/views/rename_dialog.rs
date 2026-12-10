//! "Rename" as a dialog, opened from the context menu.

use std::rc::Rc;

use gpui_kit::{AnyView, AppContext as _, Context, Entity, Window};
use nimbo_core::FileId;

use super::dialog::DialogHost;
use super::name_dialog::{NameDialog, NameDialogConfig};
use crate::drive_model::DriveModel;
use crate::state::ShellState;

pub fn open(
    id: FileId,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    let original = name.clone();
    let config = NameDialogConfig {
        title: "dialog.rename.title",
        label: "dialog.rename.label",
        confirm: "dialog.rename.confirm",
        initial: name,
        submit: Rc::new(move |new_name, cx| {
            if new_name != original {
                drive.update(cx, |drive, cx| drive.rename(id.clone(), new_name, cx));
            }
        }),
    };
    cx.new(|cx| NameDialog::view(config, shell, window, cx))
        .into()
}
