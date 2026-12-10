//! The folder tree of the sidebar: expanding and folding folders, with the
//! subfolders of a folder read from the cache when it opens.

use gpui_kit::Context;
use nimbo_core::FileId;

use super::DriveModel;
use crate::services::Services;
use crate::snapshot;

impl DriveModel {
    /// Keeps the placeholder of the tree in step with the folders being read.
    pub(super) fn sync_tree_loader(&mut self, cx: &mut Context<Self>) {
        let loading = self.sidebar.is_loading();
        if loading && !self.tree_loader.is_loading() {
            self.tree_loader.begin(cx);
        } else if !loading && self.tree_loader.is_loading() {
            self.tree_loader.end(cx);
        }
    }

    /// Folds or unfolds the whole My Drive section.
    pub fn toggle_sidebar_section(&mut self, cx: &mut Context<Self>) {
        self.sidebar.toggle_section();
        cx.notify();
    }

    /// Expands or collapses a folder of the tree. Expanding shows what is
    /// known at once and reads the subfolders from the cache.
    pub fn toggle_sidebar_folder(&mut self, id: FileId, cx: &mut Context<Self>) {
        let expanding = self.sidebar.toggle(&id);
        self.remember_place(cx);
        self.sync_tree_loader(cx);
        cx.notify();
        if !expanding {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let db = account.db().clone();
        let folder = id.clone();
        let read = cx.global::<Services>().spawn(async move {
            db.call(move |db| snapshot::child_folders(db, &folder))
                .await
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = read.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                match result {
                    Ok(folders) => this.sidebar.loaded(id, folders),
                    Err(error) => {
                        tracing::warn!(%error, "could not read the subfolders");
                        this.sidebar.stop_loading(&id);
                    }
                }
                this.sync_tree_loader(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
