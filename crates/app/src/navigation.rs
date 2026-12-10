//! Back and forward history and the parent-folder rule, free of UI and I/O.

use nimbo_core::{FileEntry, FileId, View};

/// Visited places of one account, browser style: visiting something new
/// discards the forward stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<T> {
    current: T,
    back: Vec<T>,
    forward: Vec<T>,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(current: T) -> Self {
        Self {
            current,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &T {
        &self.current
    }

    /// Moves to `next`; returns `false` (and changes nothing) when already there.
    pub fn visit(&mut self, next: T) -> bool {
        if next == self.current {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.current, next));
        self.forward.clear();
        true
    }

    /// Steps back and returns the place reached.
    pub fn back(&mut self) -> Option<&T> {
        let previous = self.back.pop()?;
        self.forward
            .push(std::mem::replace(&mut self.current, previous));
        Some(&self.current)
    }

    /// Steps forward and returns the place reached.
    pub fn forward(&mut self) -> Option<&T> {
        let next = self.forward.pop()?;
        self.back.push(std::mem::replace(&mut self.current, next));
        Some(&self.current)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

/// The view that "up one level" leads to from `current`, given the folders
/// above it (outermost first, My Drive's root excluded). `None` outside real
/// folders, where there is no parent.
pub fn parent_view(current: &View, ancestors: &[FileEntry]) -> Option<View> {
    match current {
        View::Folder(_) => Some(
            ancestors
                .last()
                .map_or(View::MyDriveRoot, |parent| View::Folder(parent.id.clone())),
        ),
        _ => None,
    }
}

/// Where opening `entry` leads: shortcuts open their target.
pub fn open_target(entry: &FileEntry) -> FileId {
    entry
        .shortcut_target_id
        .clone()
        .unwrap_or_else(|| entry.id.clone())
}

#[cfg(test)]
mod tests {
    use nimbo_core::FOLDER_MIME;

    use super::*;

    fn folder(id: &str) -> FileEntry {
        FileEntry::new(id, id, FOLDER_MIME)
    }

    #[test]
    fn walks_back_and_forward() {
        let mut history = History::new("a");
        assert!(history.visit("b"));
        assert!(history.visit("c"));
        assert_eq!(history.back(), Some(&"b"));
        assert_eq!(history.back(), Some(&"a"));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(&"b"));
        assert!(history.can_go_forward());
    }

    #[test]
    fn visiting_drops_the_forward_stack() {
        let mut history = History::new(1);
        history.visit(2);
        history.back();
        assert!(history.can_go_forward());
        history.visit(3);
        assert!(!history.can_go_forward());
        assert_eq!(history.back(), Some(&1));
    }

    #[test]
    fn revisiting_the_current_place_is_ignored() {
        let mut history = History::new("a");
        assert!(!history.visit("a"));
        assert!(!history.can_go_back());
    }

    #[test]
    fn parent_is_the_last_ancestor_or_my_drive() {
        let current = View::Folder(FileId::new("c"));
        let ancestors = [folder("a"), folder("b")];
        assert_eq!(
            parent_view(&current, &ancestors),
            Some(View::Folder(FileId::new("b")))
        );
        assert_eq!(parent_view(&current, &[]), Some(View::MyDriveRoot));
        assert_eq!(parent_view(&View::MyDriveRoot, &[]), None);
        assert_eq!(parent_view(&View::Trash, &[]), None);
    }

    #[test]
    fn shortcuts_open_their_target() {
        let mut link = FileEntry::new("link", "Link", FOLDER_MIME);
        assert_eq!(open_target(&link), FileId::new("link"));
        link.shortcut_target_id = Some(FileId::new("target"));
        assert_eq!(open_target(&link), FileId::new("target"));
    }
}
