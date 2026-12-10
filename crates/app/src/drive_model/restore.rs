//! Returning to where the account was left: the last view and the unfolded
//! sidebar folders, checked against the cache before they are used.

use gpui_kit::Context;
use nimbo_cache::CacheDb;
use nimbo_config::AccountState;
use nimbo_core::{FileId, View};

use super::DriveModel;
use crate::navigation::History;
use crate::services::Services;
use crate::state_map::{view_from_saved, view_to_saved};
use crate::state_store::StateStore;

/// The saved place after validation.
pub(super) struct Place {
    view: View,
    expanded: Vec<FileId>,
}

/// Whether the cache knows `id` as a folder that can be opened.
fn is_open_folder(db: &CacheDb, id: &str) -> bool {
    db.get(&FileId::new(id))
        .ok()
        .flatten()
        .is_some_and(|entry| entry.is_folder() && !entry.trashed)
}

/// Resolves `saved` against the cache. Blocking: run it through
/// [`CacheDb::call`].
pub(super) fn read_place(db: &CacheDb, saved: &AccountState) -> Place {
    let view = view_from_saved(saved.view_to_open(|id| is_open_folder(db, id)));
    let expanded = saved
        .existing_expanded(|id| is_open_folder(db, id))
        .into_iter()
        .map(FileId::new)
        .collect();
    Place { view, expanded }
}

impl DriveModel {
    /// Reads the saved place of the attached account and opens it when it
    /// arrives; until then the listing is not loaded, so My Drive never
    /// flashes by on the way.
    pub(super) fn restore_place(&mut self, saved: AccountState, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        self.restoring = true;
        let session = self.session;
        let db = account.db().clone();
        let read = cx
            .global::<Services>()
            .spawn(async move { db.call(move |db| Ok(read_place(db, &saved))).await });
        cx.spawn(async move |this, cx| {
            let place = read.await.ok().and_then(Result::ok);
            this.update(cx, |this, cx| this.place_restored(session, place, cx))
                .ok();
        })
        .detach();
    }

    fn place_restored(&mut self, session: u64, place: Option<Place>, cx: &mut Context<Self>) {
        // The account changed, or the user already went somewhere.
        if session != self.session || !self.restoring {
            return;
        }
        self.restoring = false;
        if let Some(Place { view, expanded }) = place {
            self.history = History::new(view);
            self.sidebar.restore(expanded);
        }
        self.reload(cx);
        self.remember_place(cx);
        cx.notify();
    }

    /// Records where the account is, for the next launch.
    pub(super) fn remember_place(&self, cx: &mut Context<Self>) {
        // Until the saved place is checked, the view is only a placeholder.
        if self.restoring {
            return;
        }
        let Some(account) = &self.account else { return };
        let id = account.id().as_str().to_owned();
        let mut expanded: Vec<String> = self
            .sidebar
            .expanded()
            .iter()
            .map(|folder| folder.as_str().to_owned())
            .collect();
        expanded.sort();
        let place = AccountState {
            view: view_to_saved(self.view()),
            expanded,
        };
        StateStore::update(cx, |state| {
            state.accounts.insert(id, place);
        });
    }
}

#[cfg(test)]
mod tests {
    use nimbo_config::SavedView;
    use nimbo_core::{FOLDER_MIME, FileEntry};

    use super::*;

    fn db_with(folders: &[(&str, bool)]) -> (tempfile::TempDir, CacheDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        let entries: Vec<FileEntry> = folders
            .iter()
            .map(|(id, trashed)| {
                let mut entry = FileEntry::new(*id, *id, FOLDER_MIME);
                entry.trashed = *trashed;
                entry
            })
            .collect();
        db.upsert_files(&entries).unwrap();
        (dir, db)
    }

    fn saved(view: SavedView, expanded: &[&str]) -> AccountState {
        AccountState {
            view,
            expanded: expanded.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    #[test]
    fn a_cached_folder_is_reopened_with_its_unfolded_parents() {
        let (_dir, db) = db_with(&[("a", false), ("b", false)]);
        let place = read_place(
            &db,
            &saved(SavedView::Folder("b".into()), &["a", "gone", "b"]),
        );
        assert_eq!(place.view, View::Folder(FileId::new("b")));
        assert_eq!(place.expanded, [FileId::new("a"), FileId::new("b")]);
    }

    #[test]
    fn a_missing_or_trashed_folder_falls_back_to_my_drive() {
        let (_dir, db) = db_with(&[("old", true)]);
        for id in ["old", "never-cached"] {
            let place = read_place(&db, &saved(SavedView::Folder(id.into()), &["old"]));
            assert_eq!(place.view, View::MyDriveRoot, "{id}");
            assert!(place.expanded.is_empty());
        }
    }

    #[test]
    fn special_views_are_kept() {
        let (_dir, db) = db_with(&[]);
        let place = read_place(&db, &saved(SavedView::Starred, &[]));
        assert_eq!(place.view, View::Starred);
    }
}
