//! The "My Drive" tree of the sidebar: which folders are known, which are
//! expanded and which rows that makes visible. Pure state; the drive model
//! reads the folders from the cache and hands them over.

use std::collections::{HashMap, HashSet};

use nimbo_core::FileId;

/// A folder as the tree lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The folder to open (a shortcut's target, not the shortcut itself).
    pub id: FileId,
    pub name: String,
}

/// Folders read from the cache for one refresh of the tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// Folders directly under My Drive.
    pub roots: Vec<Node>,
    /// Subfolders of the folders that were asked for.
    pub children: HashMap<FileId, Vec<Node>>,
}

/// One visible line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarFolder {
    pub id: FileId,
    pub name: String,
    /// 0 for folders directly under My Drive.
    pub depth: usize,
    pub expanded: bool,
    /// Whether the folder may have subfolders; unknown until it is read.
    pub expandable: bool,
    /// Subfolders are being read and none are known yet.
    pub loading: bool,
}

/// What the sidebar remembers about the tree of one account.
#[derive(Debug, Clone)]
pub struct SidebarTree {
    roots: Vec<Node>,
    children: HashMap<FileId, Vec<Node>>,
    expanded: HashSet<FileId>,
    loading: HashSet<FileId>,
    /// The "My Drive" section itself, which can be folded away.
    section_open: bool,
    /// The open folder the path was last expanded for.
    followed: Option<FileId>,
}

impl Default for SidebarTree {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            children: HashMap::new(),
            expanded: HashSet::new(),
            loading: HashSet::new(),
            section_open: true,
            followed: None,
        }
    }
}

impl SidebarTree {
    pub fn section_open(&self) -> bool {
        self.section_open
    }

    pub fn toggle_section(&mut self) {
        self.section_open = !self.section_open;
    }

    /// The folders whose subfolders the next read must include.
    pub fn expanded(&self) -> Vec<FileId> {
        self.expanded.iter().cloned().collect()
    }

    /// Unfolds `ids`, as remembered from the previous launch.
    pub fn restore(&mut self, ids: impl IntoIterator<Item = FileId>) {
        self.expanded.extend(ids);
    }

    /// Whether the subfolders of some folder are being read.
    pub fn is_loading(&self) -> bool {
        !self.loading.is_empty()
    }

    /// Gives up reading the subfolders of `id`.
    pub fn stop_loading(&mut self, id: &FileId) {
        self.loading.remove(id);
    }

    /// Takes a fresh read of the cache. Folders that were not asked for keep
    /// what was known about them until they are opened again.
    pub fn apply(&mut self, listing: Listing) {
        self.roots = listing.roots;
        for (parent, folders) in listing.children {
            self.loading.remove(&parent);
            self.children.insert(parent, folders);
        }
    }

    /// Stores the subfolders of `parent`, once read on their own.
    pub fn loaded(&mut self, parent: FileId, folders: Vec<Node>) {
        self.loading.remove(&parent);
        self.children.insert(parent, folders);
    }

    /// Expands the path to a newly opened folder, once per location, so that
    /// collapsing an ancestor while staying in the folder sticks.
    pub fn follow(&mut self, current: Option<&FileId>, path: impl IntoIterator<Item = FileId>) {
        if self.followed.as_ref() == current {
            return;
        }
        self.followed = current.cloned();
        self.expanded.extend(path);
    }

    /// Expands or collapses `id`. Returns whether its subfolders must be read
    /// (always when expanding, so a stale list is corrected).
    pub fn toggle(&mut self, id: &FileId) -> bool {
        if self.expanded.remove(id) {
            return false;
        }
        self.expanded.insert(id.clone());
        self.loading.insert(id.clone());
        true
    }

    /// The visible rows, depth first; none while the section is folded.
    pub fn rows(&self) -> Vec<SidebarFolder> {
        let mut rows = Vec::new();
        if self.section_open {
            self.push(&mut rows, &self.roots, 0);
        }
        rows
    }

    fn push(&self, rows: &mut Vec<SidebarFolder>, folders: &[Node], depth: usize) {
        for folder in folders {
            let expanded = self.expanded.contains(&folder.id);
            let known = self.children.get(&folder.id);
            rows.push(SidebarFolder {
                id: folder.id.clone(),
                name: folder.name.clone(),
                depth,
                expanded,
                expandable: known.is_none_or(|folders| !folders.is_empty()),
                loading: expanded && known.is_none() && self.loading.contains(&folder.id),
            });
            if expanded && let Some(subfolders) = known {
                self.push(rows, subfolders, depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> FileId {
        FileId::new(text)
    }

    fn node(text: &str) -> Node {
        Node {
            id: id(text),
            name: text.to_owned(),
        }
    }

    fn tree() -> SidebarTree {
        let mut tree = SidebarTree::default();
        tree.apply(Listing {
            roots: vec![node("assets"), node("projects"), node("backups")],
            children: HashMap::from([
                (id("projects"), vec![node("games"), node("portfolio")]),
                (id("games"), vec![node("levels")]),
            ]),
        });
        tree
    }

    fn shown(tree: &SidebarTree) -> Vec<(String, usize)> {
        tree.rows()
            .into_iter()
            .map(|row| (row.id.to_string(), row.depth))
            .collect()
    }

    fn rows(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
        pairs.iter().map(|(n, d)| ((*n).to_owned(), *d)).collect()
    }

    #[test]
    fn starts_with_only_the_roots() {
        assert_eq!(
            shown(&tree()),
            rows(&[("assets", 0), ("projects", 0), ("backups", 0)])
        );
    }

    #[test]
    fn expanding_shows_the_subfolders_below_their_parent() {
        let mut tree = tree();
        assert!(tree.toggle(&id("projects")));
        assert!(tree.toggle(&id("games")));
        assert_eq!(
            shown(&tree),
            rows(&[
                ("assets", 0),
                ("projects", 0),
                ("games", 1),
                ("levels", 2),
                ("portfolio", 1),
                ("backups", 0),
            ])
        );
    }

    #[test]
    fn collapsing_hides_everything_below_but_remembers_the_inner_state() {
        let mut tree = tree();
        tree.toggle(&id("projects"));
        tree.toggle(&id("games"));
        assert!(!tree.toggle(&id("projects")));
        assert_eq!(
            shown(&tree),
            rows(&[("assets", 0), ("projects", 0), ("backups", 0)])
        );
        tree.toggle(&id("projects"));
        assert!(tree.expanded().contains(&id("games")));
        assert_eq!(shown(&tree).len(), 6);
    }

    #[test]
    fn an_unread_folder_is_loading_and_a_known_empty_one_is_not_expandable() {
        let mut tree = tree();
        tree.toggle(&id("assets"));
        let row = tree.rows().remove(0);
        assert!(row.expanded && row.loading && row.expandable);
        tree.loaded(id("assets"), Vec::new());
        let row = tree.rows().remove(0);
        assert!(!row.loading && !row.expandable);
        let games = tree.rows().into_iter().find(|r| r.id == id("backups"));
        assert!(games.is_some_and(|row| row.expandable && !row.expanded));
    }

    #[test]
    fn follow_expands_the_path_once_per_location() {
        let mut tree = tree();
        let current = id("games");
        tree.follow(Some(&current), [id("projects"), id("games")]);
        assert_eq!(shown(&tree).len(), 6);
        // The user folds the parent while staying in the folder.
        tree.toggle(&id("projects"));
        tree.follow(Some(&current), [id("projects"), id("games")]);
        assert_eq!(shown(&tree).len(), 3);
        // Another location expands its own path.
        tree.follow(Some(&id("portfolio")), [id("projects"), id("portfolio")]);
        assert_eq!(shown(&tree).len(), 6);
    }

    #[test]
    fn refreshing_keeps_the_expansion_and_updates_the_folders() {
        let mut tree = tree();
        tree.toggle(&id("projects"));
        tree.apply(Listing {
            roots: vec![node("assets"), node("projects")],
            children: HashMap::from([(id("projects"), vec![node("games")])]),
        });
        assert_eq!(
            shown(&tree),
            rows(&[("assets", 0), ("projects", 0), ("games", 1)])
        );
    }

    #[test]
    fn folding_the_section_hides_the_tree_but_keeps_it() {
        let mut tree = tree();
        tree.toggle(&id("projects"));
        tree.toggle_section();
        assert!(tree.rows().is_empty());
        tree.toggle_section();
        assert_eq!(shown(&tree).len(), 5);
    }

    #[test]
    fn restored_folders_show_their_children_once_read() {
        let mut tree = tree();
        tree.restore([id("projects")]);
        assert_eq!(tree.expanded(), [id("projects")]);
        assert_eq!(shown(&tree).len(), 5);
    }

    #[test]
    fn asks_for_the_expanded_folders() {
        let mut tree = tree();
        tree.toggle(&id("projects"));
        assert_eq!(tree.expanded(), [id("projects")]);
    }
}
