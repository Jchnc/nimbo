//! The free-up-space view: which list it shows, and the actions that act on
//! several entries at once.

use gpui_kit::Context;
use nimbo_core::FileId;

use super::{DriveModel, Status};
use crate::cleanup::{CleanupTab, extra_copies, total_size};
use crate::state::Dialog;

impl DriveModel {
    /// The list the free-up-space view shows.
    pub fn cleanup_tab(&self) -> CleanupTab {
        self.cleanup_tab
    }

    /// Switches the free-up-space view to `tab`.
    pub fn set_cleanup_tab(&mut self, tab: CleanupTab, cx: &mut Context<Self>) {
        if self.cleanup_tab == tab {
            return;
        }
        self.cleanup_tab = tab;
        self.selection.clear();
        self.info = None;
        // The other list is not this one: show the loading state, not it.
        self.snapshot.entries = Default::default();
        self.snapshot.paths.clear();
        self.status = Status::Loading;
        self.reload(cx);
        cx.notify();
    }

    /// The folders above `id` in the free-up-space view, joined; empty when
    /// the file is in My Drive's root.
    pub fn cleanup_path(&self, id: &FileId) -> &str {
        self.snapshot.paths.get(id).map_or("", String::as_str)
    }

    /// Ticks every copy but the oldest of each group of duplicates.
    pub fn select_extra_copies(&mut self, cx: &mut Context<Self>) {
        let hits = extra_copies(&self.snapshot.entries);
        self.marquee_select(&Default::default(), &hits, cx);
    }

    /// Asks to move the selection to the trash, saying what that frees.
    pub fn request_cleanup_trash(&self, cx: &mut Context<Self>) {
        let selected = self.selected();
        let Some(first) = selected.first() else {
            return;
        };
        let dialog = Dialog::ConfirmTrash {
            ids: selected.iter().map(|entry| entry.id.clone()).collect(),
            name: first.name.clone(),
            bytes: total_size(selected.iter().copied()),
        };
        self.shell
            .update(cx, |shell, cx| shell.show_dialog(dialog, cx));
    }
}
