//! The folder tree of the "Move to…" dialog: which folders are loaded and
//! expanded, which one is picked, and which ones cannot be picked. Pure state;
//! loading the folders is the dialog's job.

use std::collections::{HashMap, HashSet};

use nimbo_core::FileId;

/// A folder as the tree lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: FileId,
    pub name: String,
}

/// One visible line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: FileId,
    /// `None` for the root, whose label the caller translates.
    pub name: Option<String>,
    pub depth: usize,
    pub expanded: bool,
    /// Children are being read.
    pub loading: bool,
    /// Whether the folder may have subfolders; unknown until it is loaded.
    pub expandable: bool,
    /// Moving here is not allowed.
    pub disabled: bool,
}

#[derive(Debug, Clone)]
pub struct FolderTree {
    root: FileId,
    children: HashMap<FileId, Vec<Folder>>,
    loading: HashSet<FileId>,
    expanded: HashSet<FileId>,
    selected: Option<FileId>,
    /// The items being moved; neither they nor anything below them is a target.
    moving: HashSet<FileId>,
    /// Folders that already hold every moved item, where moving is a no-op.
    current: HashSet<FileId>,
}

impl FolderTree {
    /// A tree rooted at `root`, expanded and waiting for its children.
    pub fn new(root: FileId, moving: HashSet<FileId>, current: HashSet<FileId>) -> Self {
        Self {
            expanded: HashSet::from([root.clone()]),
            loading: HashSet::from([root.clone()]),
            root,
            children: HashMap::new(),
            selected: None,
            moving,
            current,
        }
    }

    pub fn selected(&self) -> Option<&FileId> {
        self.selected.as_ref()
    }

    /// Stores the subfolders of `parent`, once read.
    pub fn loaded(&mut self, parent: FileId, folders: Vec<Folder>) {
        self.loading.remove(&parent);
        self.children.insert(parent, folders);
    }

    /// Marks `ids` as expanded, for opening the tree down to a location.
    pub fn expand_all(&mut self, ids: impl IntoIterator<Item = FileId>) {
        self.expanded.extend(ids);
    }

    /// Whether the children of some folder are being read.
    pub fn is_loading(&self) -> bool {
        !self.loading.is_empty()
    }

    /// Records that `id`'s children are being read.
    pub fn mark_loading(&mut self, id: FileId) {
        self.loading.insert(id);
    }

    /// Whether `id` can be picked as the destination.
    pub fn is_disabled(&self, id: &FileId) -> bool {
        self.moving.contains(id) || self.current.contains(id)
    }

    /// Expands or collapses `id`. Returns whether its children must be read.
    pub fn toggle(&mut self, id: &FileId) -> bool {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.clone());
            return !self.children.contains_key(id) && !self.loading.contains(id);
        }
        false
    }

    /// Picks `id` unless it is not a valid destination.
    pub fn select(&mut self, id: &FileId) -> bool {
        if self.is_disabled(id) {
            return false;
        }
        self.selected = Some(id.clone());
        true
    }

    /// The visible rows, depth first. Items being moved are listed but not
    /// opened, so nothing below them shows up.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![self.row(&self.root, None, 0)];
        if self.expanded.contains(&self.root) {
            self.push_children(&self.root, 1, &mut rows);
        }
        rows
    }

    fn push_children(&self, parent: &FileId, depth: usize, rows: &mut Vec<Row>) {
        for folder in self.children.get(parent).into_iter().flatten() {
            let row = self.row(&folder.id, Some(folder.name.clone()), depth);
            let open = row.expanded;
            rows.push(row);
            if open {
                self.push_children(&folder.id, depth + 1, rows);
            }
        }
    }

    fn row(&self, id: &FileId, name: Option<String>, depth: usize) -> Row {
        let moving = self.moving.contains(id);
        let known_empty = self.children.get(id).is_some_and(Vec::is_empty);
        Row {
            id: id.clone(),
            name,
            depth,
            expanded: !moving && self.expanded.contains(id),
            loading: self.loading.contains(id),
            expandable: !moving && !known_empty,
            disabled: self.is_disabled(id),
        }
    }

    /// Moves the pick `step` rows down (or up when negative) among the rows
    /// that can be picked; starts from the top when nothing is picked.
    pub fn step(&mut self, step: isize) {
        let rows: Vec<Row> = self
            .rows()
            .into_iter()
            .filter(|row| !row.disabled)
            .collect();
        if rows.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_ref()
            .and_then(|id| rows.iter().position(|row| &row.id == id));
        let target = match at {
            Some(at) => at
                .saturating_add_signed(step)
                .min(rows.len().saturating_sub(1)),
            None if step < 0 => rows.len() - 1,
            None => 0,
        };
        self.selected = Some(rows[target].id.clone());
    }

    /// Left arrow: collapses the picked folder, or picks its parent when it
    /// is already collapsed.
    pub fn collapse_or_ascend(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if self.expanded.contains(&id) && !self.moving.contains(&id) {
            self.expanded.remove(&id);
            return;
        }
        let rows = self.rows();
        let Some(at) = rows.iter().position(|row| row.id == id) else {
            return;
        };
        let depth = rows[at].depth;
        if let Some(parent) = rows[..at].iter().rev().find(|row| row.depth + 1 == depth)
            && !parent.disabled
        {
            self.selected = Some(parent.id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> FileId {
        FileId::new(text)
    }

    fn folder(text: &str) -> Folder {
        Folder {
            id: id(text),
            name: text.to_owned(),
        }
    }

    /// root > a > a1, a2; root > b; moving `a`, which sits in root.
    fn tree() -> FolderTree {
        let mut tree = FolderTree::new(
            id("root"),
            HashSet::from([id("a")]),
            HashSet::from([id("root")]),
        );
        tree.loaded(id("root"), vec![folder("a"), folder("b")]);
        tree.loaded(id("a"), vec![folder("a1"), folder("a2")]);
        tree
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn starts_with_the_root_open() {
        let tree = FolderTree::new(id("root"), HashSet::new(), HashSet::new());
        let rows = tree.rows();
        assert_eq!(ids(&rows), ["root"]);
        assert!(rows[0].expanded && rows[0].loading);
    }

    #[test]
    fn the_current_location_and_the_moved_items_are_disabled() {
        let tree = tree();
        let rows = tree.rows();
        let disabled: Vec<_> = rows
            .iter()
            .filter(|r| r.disabled)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(disabled, ["root", "a"]);
        assert_eq!(ids(&rows), ["root", "a", "b"]);
    }

    #[test]
    fn nothing_below_a_moved_folder_shows() {
        let mut tree = tree();
        tree.expand_all([id("a")]);
        assert_eq!(ids(&tree.rows()), ["root", "a", "b"]);
        assert!(!tree.rows()[1].expandable);
    }

    #[test]
    fn disabled_folders_cannot_be_picked() {
        let mut tree = tree();
        assert!(!tree.select(&id("a")));
        assert!(!tree.select(&id("root")));
        assert!(tree.select(&id("b")));
        assert_eq!(tree.selected(), Some(&id("b")));
    }

    #[test]
    fn a_current_folder_can_still_be_opened_and_its_children_picked() {
        let mut tree = FolderTree::new(
            id("root"),
            HashSet::from([id("x")]),
            HashSet::from([id("b")]),
        );
        tree.loaded(id("root"), vec![folder("b")]);
        tree.loaded(id("b"), vec![folder("b1")]);
        tree.expand_all([id("b")]);
        assert_eq!(ids(&tree.rows()), ["root", "b", "b1"]);
        assert!(tree.select(&id("b1")));
    }

    #[test]
    fn toggling_asks_for_children_only_once() {
        let mut tree = tree();
        assert!(tree.toggle(&id("b")));
        tree.mark_loading(id("b"));
        assert!(!tree.toggle(&id("b")));
        assert!(!tree.toggle(&id("b")));
        tree.loaded(id("b"), Vec::new());
        assert!(!tree.toggle(&id("b")));
        assert!(
            !tree
                .rows()
                .iter()
                .find(|r| r.id == id("b"))
                .unwrap()
                .expandable
        );
    }

    #[test]
    fn collapsed_folders_hide_their_children() {
        let mut tree = tree();
        tree.expand_all([id("root")]);
        tree.toggle(&id("root"));
        assert_eq!(ids(&tree.rows()), ["root"]);
    }

    #[test]
    fn stepping_skips_disabled_rows() {
        let mut tree = tree();
        tree.step(1);
        assert_eq!(tree.selected(), Some(&id("b")));
        tree.step(1);
        assert_eq!(tree.selected(), Some(&id("b")));
        tree.step(-1);
        assert_eq!(tree.selected(), Some(&id("b")));
    }

    #[test]
    fn left_collapses_then_picks_the_parent() {
        let mut tree = FolderTree::new(id("root"), HashSet::new(), HashSet::new());
        tree.loaded(id("root"), vec![folder("a")]);
        tree.loaded(id("a"), vec![folder("a1")]);
        tree.expand_all([id("a")]);
        tree.select(&id("a1"));
        tree.collapse_or_ascend();
        assert_eq!(tree.selected(), Some(&id("a")));
        tree.collapse_or_ascend();
        assert_eq!(ids(&tree.rows()), ["root", "a"]);
        tree.collapse_or_ascend();
        assert_eq!(tree.selected(), Some(&id("root")));
    }
}
