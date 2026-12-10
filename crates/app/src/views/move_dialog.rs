//! "Move to…": a lazily loaded tree of the account's folders. Folders are
//! read from the cache off the UI thread when they are first opened.

use std::collections::HashSet;

use gpui_kit::AppContext as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, MouseButton,
    ScrollHandle, Window, div,
};
use nimbo_cache::{CacheDb, ListOptions};
use nimbo_core::{FileFilter, FileId, SortDirection, SortKey, SortOrder, View};

use super::dialog::{DialogHost, actions, panel};
use super::skeleton::tree_skeleton;
use crate::account_services::ActiveAccount;
use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::folder_tree::{Folder, FolderTree, Row};
use crate::loading::{Loader, Phase};
use crate::navigation::open_target;
use crate::services::Services;
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::{Button, Icon, folder_glyph};
use crate::ui::metrics;

/// Drive's alias for My Drive, for caches that have not stored its id yet.
const ROOT_ALIAS: &str = "root";

struct MoveDialog {
    ids: Vec<FileId>,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    /// `None` until the account's folders have been read.
    tree: Option<FolderTree>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Skeleton timing of the folders being read.
    loader: Loader,
}

/// What the first read of the cache finds out.
struct Start {
    tree: FolderTree,
    /// Folders to show open, with their subfolders.
    levels: Vec<(FileId, Vec<Folder>)>,
}

pub fn open(
    ids: Vec<FileId>,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    cx.new(|cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut dialog = MoveDialog {
            ids,
            shell,
            drive,
            tree: None,
            focus,
            scroll: ScrollHandle::new(),
            loader: Loader::new(&cx.env().config.loading),
        };
        dialog.start(cx);
        dialog
    })
    .into()
}

impl MoveDialog {
    /// Reads the root, the moved items and the path to their location.
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(db) = active_db(cx) else { return };
        let ids = self.ids.clone();
        self.loader.begin(cx);
        let loaded = cx
            .global::<Services>()
            .spawn(async move { db.call(move |db| read_start(db, &ids)).await });
        cx.spawn(async move |this, cx| {
            let start = loaded.await.ok().and_then(Result::ok);
            this.update(cx, |this, cx| {
                if let Some(Start { mut tree, levels }) = start {
                    for (parent, folders) in levels {
                        tree.loaded(parent, folders);
                    }
                    this.tree = Some(tree);
                }
                this.loader.end(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_children(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(db) = active_db(cx) else { return };
        if let Some(tree) = &mut self.tree {
            tree.mark_loading(id.clone());
        }
        self.loader.begin(cx);
        let parent = id.clone();
        let loaded = cx
            .global::<Services>()
            .spawn(async move { db.call(move |db| read_subfolders(db, &parent)).await });
        cx.spawn(async move |this, cx| {
            let folders = match loaded.await {
                Ok(Ok(folders)) => folders,
                _ => Vec::new(),
            };
            this.update(cx, |this, cx| {
                if let Some(tree) = &mut this.tree {
                    tree.loaded(id, folders);
                    if !tree.is_loading() {
                        this.loader.end(cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn toggle(&mut self, id: &FileId, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        if tree.toggle(id) {
            self.load_children(id.clone(), cx);
        }
        cx.notify();
    }

    fn select(&mut self, id: &FileId, cx: &mut Context<Self>) {
        if let Some(tree) = &mut self.tree
            && tree.select(id)
        {
            cx.notify();
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.tree.as_ref().and_then(|tree| tree.selected()).cloned() else {
            return;
        };
        let ids = self.ids.clone();
        self.drive
            .update(cx, |drive, cx| drive.move_to(ids, target, cx));
        self.close(cx);
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        match event.keystroke.key.as_str() {
            "down" => tree.step(1),
            "up" => tree.step(-1),
            "left" => tree.collapse_or_ascend(),
            "right" => {
                let closed = tree.selected().cloned().filter(|id| {
                    tree.rows()
                        .iter()
                        .any(|row| &row.id == id && row.expandable && !row.expanded)
                });
                if let Some(id) = closed {
                    self.toggle(&id, cx);
                }
            }
            "enter" => return self.confirm(cx),
            _ => return,
        }
        if let Some(index) = self.selected_index() {
            self.scroll.scroll_to_item(index);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        let tree = self.tree.as_ref()?;
        let selected = tree.selected()?;
        tree.rows().iter().position(|row| &row.id == selected)
    }

    fn row(&self, index: usize, row: &Row, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let selected = self
            .tree
            .as_ref()
            .and_then(FolderTree::selected)
            .is_some_and(|id| id == &row.id);
        let name = match &row.name {
            Some(name) => name.clone(),
            None => env.t("sidebar.my_drive"),
        };
        let id = row.id.clone();
        let chevron = {
            let toggle = row.id.clone();
            let slot = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(metrics::TREE_CHEVRON_SIZE)
                .rounded(metrics::RADIUS_KBD);
            if row.expandable {
                slot.id(("tree-toggle", index))
                    .cursor_pointer()
                    .text_color(colors.text2)
                    .hover(|style| style.bg(colors.muted).text_color(colors.text))
                    .child(
                        Icon::new(if row.expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(metrics::TREE_CHEVRON_ICON_SIZE)
                        .stroke(metrics::ICON_STROKE_CHEVRON),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle(&toggle, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .into_any_element()
            } else {
                slot.into_any_element()
            }
        };
        div()
            .id(("tree-row", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::TREE_ROW_GAP)
            .w_full()
            .h(metrics::TREE_ROW_HEIGHT)
            .pl(metrics::TREE_INDENT * row.depth as f32 + metrics::MENU_ITEM_PADDING_X / 2.)
            .pr(metrics::MENU_ITEM_PADDING_X)
            .rounded(metrics::RADIUS_MENU_ITEM)
            .when(row.disabled, |item| item.opacity(metrics::DISABLED_OPACITY))
            .when(!row.disabled, |item| {
                item.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx)))
            })
            .when(selected, |item| item.bg(colors.accent_soft))
            .when(!selected && !row.disabled, |item| {
                item.hover(|style| style.bg(colors.hover))
            })
            .child(chevron)
            .child(folder_glyph(
                colors,
                metrics::FOLDER_GLYPH_HEIGHT,
                metrics::ICON_STROKE_ROW_FOLDER,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .when(selected, |label| label.text_color(colors.accent_text))
                    .child(name),
            )
    }
}

impl Render for MoveDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let rows: Vec<Row> = self.tree.as_ref().map(FolderTree::rows).unwrap_or_default();
        let can_move = self.tree.as_ref().and_then(FolderTree::selected).is_some();
        let skeleton = self.loader.phase() == Phase::Skeleton;
        let focused = self.focus.contains_focused(window, cx);
        let tree = div()
            .id("move-tree")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, _, cx| this.on_key(event, cx)))
            .flex()
            .flex_col()
            .h(metrics::TREE_HEIGHT)
            .p(metrics::TREE_PADDING)
            .border_1()
            .border_color(if focused {
                colors.accent
            } else {
                colors.border
            })
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.panel)
            .when(focused, |tree| {
                tree.shadow(crate::ui::components::ring(
                    metrics::FOCUS_RING_WIDTH,
                    colors.accent,
                ))
            })
            .child(
                div()
                    .id("move-tree-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows.iter().enumerate().flat_map(|(index, row)| {
                        let children = (row.loading && skeleton).then(|| {
                            tree_skeleton(
                                colors,
                                "skeleton-move-children",
                                metrics::SKELETON_TREE_ROWS,
                                metrics::TREE_ROW_HEIGHT,
                                metrics::TREE_INDENT * (row.depth + 1) as f32
                                    + metrics::TREE_CHEVRON_SIZE,
                            )
                            .into_any_element()
                        });
                        std::iter::once(self.row(index, row, cx).into_any_element()).chain(children)
                    }))
                    .when(self.tree.is_none() && skeleton, |list| {
                        list.child(tree_skeleton(
                            colors,
                            "skeleton-move-tree",
                            metrics::SKELETON_TREE_ROOT_ROWS,
                            metrics::TREE_ROW_HEIGHT,
                            metrics::TREE_CHEVRON_SIZE,
                        ))
                    }),
            );
        panel(env.t("dialog.move.title"))
            .child(tree)
            .child(actions([
                Button::outline("dialog-cancel", env.t("common.cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                Button::primary("dialog-confirm", env.t("dialog.move.confirm"))
                    .disabled(!can_move)
                    .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
            ]))
    }
}

fn active_db(cx: &App) -> Option<CacheDb> {
    cx.try_global::<ActiveAccount>()
        .map(|account| account.services.db().clone())
}

fn by_name() -> ListOptions {
    ListOptions {
        filter: FileFilter::Folders,
        sort: SortOrder::new(SortKey::Name, SortDirection::Ascending),
        ..ListOptions::default()
    }
}

fn folders(entries: Vec<nimbo_core::FileEntry>) -> Vec<Folder> {
    entries
        .iter()
        .map(|entry| Folder {
            id: open_target(entry),
            name: entry.name.clone(),
        })
        .collect()
}

fn read_subfolders(db: &CacheDb, parent: &FileId) -> nimbo_cache::Result<Vec<Folder>> {
    Ok(folders(db.list(&View::Folder(parent.clone()), &by_name())?))
}

/// Builds the tree for moving `ids` and reads the levels that lead to where
/// they are now, so the dialog opens with the current location in view.
fn read_start(db: &CacheDb, ids: &[FileId]) -> nimbo_cache::Result<Start> {
    let root = db.root_id()?.unwrap_or_else(|| FileId::new(ROOT_ALIAS));
    let mut parents = Vec::new();
    for id in ids {
        parents.push(db.get(id)?.and_then(|entry| entry.parent_id));
    }
    // Moving is a no-op only where every item already lives.
    let common = match parents.first() {
        Some(Some(first)) if parents.iter().all(|parent| parent.as_ref() == Some(first)) => {
            Some(first.clone())
        }
        _ => None,
    };
    let mut tree = FolderTree::new(
        root.clone(),
        ids.iter().cloned().collect::<HashSet<_>>(),
        common.iter().cloned().collect(),
    );
    let mut levels = vec![(root.clone(), folders(db.root_folders()?))];
    if let Some(parent) = common
        && parent != root
    {
        let mut path: Vec<FileId> = db.ancestors(&parent)?.into_iter().map(|f| f.id).collect();
        path.push(parent);
        tree.expand_all(path.iter().cloned());
        for folder in path {
            let children = read_subfolders(db, &folder)?;
            levels.push((folder, children));
        }
    }
    Ok(Start { tree, levels })
}
