//! Dragging entries onto a folder to move them: what is dragged and where
//! it may be dropped.

use nimbo_core::{FileEntry, FileId};

use crate::sidebar_tree::SidebarFolder;

/// The entries being dragged out of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedEntries {
    pub ids: Vec<FileId>,
    /// Name of the entry when there is only one.
    pub name: Option<String>,
}

impl DraggedEntries {
    /// The drag of the row of `entry`: the whole selection when the row is
    /// part of it, otherwise only the row.
    pub fn from_row(entry: &FileEntry, selected: &[&FileEntry], in_selection: bool) -> Self {
        let entries: Vec<&FileEntry> = if in_selection {
            selected.to_vec()
        } else {
            vec![entry]
        };
        Self {
            name: match entries.as_slice() {
                [only] => Some(only.name.clone()),
                _ => None,
            },
            ids: entries.iter().map(|e| e.id.clone()).collect(),
        }
    }

    /// Whether dropping on `target` makes sense. `ancestors` are the folders
    /// containing `target`: a folder cannot move into itself or below itself.
    pub fn may_drop_on(&self, target: &FileId, ancestors: &[&FileId]) -> bool {
        !self.ids.contains(target) && !ancestors.iter().any(|a| self.ids.contains(a))
    }
}

/// The folders above the sidebar item at `index`, from the flat list with
/// depths the sidebar is drawn from.
pub fn sidebar_ancestors(folders: &[SidebarFolder], index: usize) -> Vec<&FileId> {
    let Some(folder) = folders.get(index) else {
        return Vec::new();
    };
    let mut depth = folder.depth;
    let mut ancestors = Vec::new();
    for above in folders[..index].iter().rev() {
        if depth == 0 {
            break;
        }
        if above.depth < depth {
            ancestors.push(&above.id);
            depth = above.depth;
        }
    }
    ancestors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> FileId {
        FileId::new(name)
    }

    fn drag(ids: &[&str]) -> DraggedEntries {
        DraggedEntries {
            ids: ids.iter().map(|i| id(i)).collect(),
            name: None,
        }
    }

    fn folder(name: &str, depth: usize) -> SidebarFolder {
        SidebarFolder {
            id: id(name),
            name: name.to_owned(),
            depth,
            expanded: false,
            expandable: true,
            loading: false,
        }
    }

    #[test]
    fn a_folder_cannot_be_dropped_on_itself() {
        assert!(!drag(&["a", "b"]).may_drop_on(&id("a"), &[]));
        assert!(drag(&["a", "b"]).may_drop_on(&id("c"), &[]));
    }

    #[test]
    fn a_folder_cannot_be_dropped_into_its_descendants() {
        let (a, x) = (id("a"), id("x"));
        assert!(!drag(&["a"]).may_drop_on(&id("deep"), &[&x, &a]));
        assert!(drag(&["b"]).may_drop_on(&id("deep"), &[&x, &a]));
    }

    #[test]
    fn dragging_a_selected_row_takes_the_whole_selection() {
        let a = FileEntry::new("a", "a.txt", "text/plain");
        let b = FileEntry::new("b", "b.txt", "text/plain");
        let both = DraggedEntries::from_row(&a, &[&a, &b], true);
        assert_eq!(both.ids, [id("a"), id("b")]);
        assert_eq!(both.name, None);
        let alone = DraggedEntries::from_row(&b, &[&a], false);
        assert_eq!(alone.ids, [id("b")]);
        assert_eq!(alone.name.as_deref(), Some("b.txt"));
    }

    #[test]
    fn sidebar_ancestors_follow_the_depth_chain() {
        let folders = [
            folder("docs", 0),
            folder("work", 0),
            folder("2026", 1),
            folder("q1", 2),
            folder("2025", 1),
            folder("music", 0),
        ];
        assert_eq!(sidebar_ancestors(&folders, 3), [&id("2026"), &id("work")]);
        assert_eq!(sidebar_ancestors(&folders, 4), [&id("work")]);
        assert!(sidebar_ancestors(&folders, 5).is_empty());
        assert!(sidebar_ancestors(&folders, 9).is_empty());
    }
}
