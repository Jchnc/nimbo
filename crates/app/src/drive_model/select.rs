//! Selecting and opening entries, and the facts the details panel shows
//! about the selected one.

use std::collections::HashSet;

use gpui_kit::{AppContext as _, Context};
use nimbo_core::{FileEntry, FileId, View};

use super::{DriveModel, Location};
use crate::list_nav::{self, Step};
use crate::navigation::open_target;
use crate::selection::ClickMode;
use crate::services::Services;

/// What the details panel needs beyond the entry itself, loaded off the UI
/// thread for the single selected entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionInfo {
    pub id: FileId,
    pub location: Option<Location>,
    /// Children of a selected folder, when counted.
    pub items: Option<usize>,
}

impl DriveModel {
    /// Applies a click on the row at `index`.
    pub fn click(&mut self, index: usize, mode: ClickMode, cx: &mut Context<Self>) {
        self.selection.click(&self.snapshot.entries, index, mode);
        self.selection_changed(cx);
    }

    /// Moves the cursor by `step` (arrow keys); `extend` (Shift) grows the
    /// selection instead of replacing it. Returns the index to scroll into
    /// view.
    pub fn move_cursor(
        &mut self,
        step: Step,
        extend: bool,
        columns: usize,
        page: usize,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let entries = &self.snapshot.entries;
        let current = self.selection.cursor_index(entries);
        let index = list_nav::target(step, current, entries.len(), columns, page)?;
        self.selection.move_to(entries, index, extend);
        self.selection_changed(cx);
        Some(index)
    }

    /// Applies the live result of a marquee: `base` plus the entries at `hits`.
    pub fn marquee_select(
        &mut self,
        base: &HashSet<FileId>,
        hits: &[usize],
        cx: &mut Context<Self>,
    ) {
        self.selection
            .set_marquee(&self.snapshot.entries, base, hits);
        self.selection_changed(cx);
    }

    /// The header checkbox.
    pub fn toggle_all(&mut self, cx: &mut Context<Self>) {
        self.selection.toggle_all(&self.snapshot.entries);
        self.selection_changed(cx);
    }

    /// Ctrl+A.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection.select_all(&self.snapshot.entries);
        self.selection_changed(cx);
    }

    /// Esc; returns whether there was a selection to clear.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.selection.clear();
        if had {
            self.selection_changed(cx);
        }
        had
    }

    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_info(cx);
        cx.notify();
    }

    /// The selected entries, in listing order.
    pub fn selected(&self) -> Vec<&FileEntry> {
        self.selection.entries(&self.snapshot.entries)
    }

    /// Facts about the single selected entry, once loaded.
    pub fn info(&self) -> Option<&SelectionInfo> {
        self.info.as_ref()
    }

    /// Opens the entry at `index`: a folder in the app, a file in the browser.
    pub fn open_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.snapshot.entries.get(index).cloned() {
            self.open(&entry, cx);
        }
    }

    /// Enter: opens the selected entry when exactly one is selected.
    pub fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        let entry = match self.selected().as_slice() {
            [entry] => (*entry).clone(),
            _ => return,
        };
        self.open(&entry, cx);
    }

    pub(super) fn open(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        if entry.is_folder() {
            self.navigate(View::Folder(open_target(entry)), cx);
        } else if let Some(url) = entry.web_view_link.clone() {
            // Launching the browser is process I/O, so it leaves the UI thread.
            cx.background_spawn(async move {
                if let Err(error) = nimbo_platform::open_url(&url) {
                    tracing::warn!(%error, "could not open the file in the browser");
                }
            })
            .detach();
        }
    }

    /// Loads what the details panel shows for a single selected entry.
    pub(super) fn refresh_info(&mut self, cx: &mut Context<Self>) {
        if self.selection.len() != 1 {
            self.info = None;
            self.details_loader.end(cx);
            return;
        }
        let selected = self.selected();
        let [entry] = selected.as_slice() else {
            return;
        };
        let entry = (*entry).clone();
        if self.info.as_ref().is_some_and(|info| info.id == entry.id) {
            self.details_loader.end(cx);
            return;
        }
        self.info = None;
        if self.is_remote_view() {
            self.info = Some(self.remote_info(&entry));
            self.details_loader.end(cx);
            return;
        }
        let Some(account) = self.account.clone() else {
            self.details_loader.end(cx);
            return;
        };
        self.details_loader.begin(cx);
        let id = entry.id.clone();
        let folder = entry.is_folder().then(|| open_target(&entry));
        let loaded = cx.global::<Services>().spawn(async move {
            account
                .db()
                .call(move |db| {
                    let folders = db
                        .ancestors(&entry.id)?
                        .into_iter()
                        .map(|folder| folder.name)
                        .collect::<Vec<_>>();
                    let items = folder.map(|id| db.child_count(&id)).transpose()?;
                    Ok((folders, items))
                })
                .await
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = loaded.await else { return };
            this.update(cx, |this, cx| {
                let still_selected = matches!(this.selected().as_slice(), [e] if e.id == id);
                if !still_selected {
                    return;
                }
                match result {
                    Ok((folders, items)) => {
                        this.info = Some(SelectionInfo {
                            id,
                            location: Some(Location {
                                root: "sidebar.my_drive",
                                folders,
                            }),
                            items,
                        });
                        cx.notify();
                    }
                    Err(error) => tracing::warn!(%error, "could not read the entry details"),
                }
                this.details_loader.end(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Details of an entry of a shared drive, from what the listing already knows.
    fn remote_info(&self, entry: &FileEntry) -> SelectionInfo {
        let mut folders: Vec<String> = entry
            .parent_id
            .as_ref()
            .map(|parent| self.registry.trail(parent))
            .unwrap_or_default()
            .into_iter()
            .map(|folder| folder.name)
            .collect();
        if let Some(parent) = entry.parent_id.as_ref().and_then(|p| self.registry.get(p)) {
            folders.push(parent.name.clone());
        }
        SelectionInfo {
            id: entry.id.clone(),
            location: Some(Location {
                root: "sidebar.shared_drives",
                folders,
            }),
            items: None,
        }
    }
}
