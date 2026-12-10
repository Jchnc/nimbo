//! Which listed entries are selected, and how clicks change that.

use std::collections::HashSet;

use nimbo_core::{FileEntry, FileId};

/// How a click combines with the current selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickMode {
    /// Plain click: the clicked entry becomes the only selected one.
    Replace,
    /// Ctrl/Cmd-click or the checkbox: flip the entry, keep the rest.
    Toggle,
    /// Shift-click: select from the anchor to the entry.
    Range,
}

/// A set of selected entry ids plus the anchor that ranges extend from.
///
/// Every operation takes the current listing, and the set never holds ids
/// that are not in it, so `len() == entries.len()` means "everything".
#[derive(Debug, Clone, Default)]
pub struct Selection {
    ids: HashSet<FileId>,
    anchor: Option<FileId>,
}

impl Selection {
    pub fn contains(&self, id: &FileId) -> bool {
        self.ids.contains(id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Removes everything; returns whether something was selected.
    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        let had = !self.ids.is_empty();
        self.ids.clear();
        had
    }

    /// Applies a click on `entries[index]`.
    pub fn click(&mut self, entries: &[FileEntry], index: usize, mode: ClickMode) {
        let Some(entry) = entries.get(index) else {
            return;
        };
        match mode {
            ClickMode::Replace => {
                self.ids.clear();
                self.ids.insert(entry.id.clone());
                self.anchor = Some(entry.id.clone());
            }
            ClickMode::Toggle => {
                if !self.ids.remove(&entry.id) {
                    self.ids.insert(entry.id.clone());
                }
                self.anchor = Some(entry.id.clone());
            }
            ClickMode::Range => {
                let from = self
                    .anchor
                    .as_ref()
                    .and_then(|anchor| entries.iter().position(|e| &e.id == anchor))
                    .unwrap_or(index);
                let (start, end) = (from.min(index), from.max(index));
                self.ids.clear();
                self.ids
                    .extend(entries[start..=end].iter().map(|e| e.id.clone()));
                // The anchor stays so a following shift-click pivots on it.
                self.anchor.get_or_insert_with(|| entry.id.clone());
            }
        }
    }

    pub fn select_all(&mut self, entries: &[FileEntry]) {
        self.ids = entries.iter().map(|e| e.id.clone()).collect();
        self.anchor = entries.first().map(|e| e.id.clone());
    }

    /// Whether every listed entry is selected (false for an empty listing).
    pub fn is_all(&self, entries: &[FileEntry]) -> bool {
        !entries.is_empty() && self.ids.len() == entries.len()
    }

    /// The header checkbox: selects everything, or clears when all is selected.
    pub fn toggle_all(&mut self, entries: &[FileEntry]) {
        if self.is_all(entries) {
            self.clear();
        } else {
            self.select_all(entries);
        }
    }

    /// Drops ids that left the listing; returns whether any did.
    pub fn retain_listed(&mut self, entries: &[FileEntry]) -> bool {
        if self.ids.is_empty() {
            return false;
        }
        let listed: HashSet<&FileId> = entries.iter().map(|e| &e.id).collect();
        let before = self.ids.len();
        self.ids.retain(|id| listed.contains(id));
        if self.anchor.as_ref().is_some_and(|a| !listed.contains(a)) {
            self.anchor = None;
        }
        self.ids.len() != before
    }

    /// The selected entries, in listing order.
    pub fn entries<'a>(&self, entries: &'a [FileEntry]) -> Vec<&'a FileEntry> {
        entries
            .iter()
            .filter(|e| self.ids.contains(&e.id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(n: usize) -> Vec<FileEntry> {
        (0..n)
            .map(|i| FileEntry::new(format!("id{i}"), format!("file{i}.txt"), "text/plain"))
            .collect()
    }

    fn ids(selection: &Selection, entries: &[FileEntry]) -> Vec<String> {
        selection
            .entries(entries)
            .iter()
            .map(|e| e.id.to_string())
            .collect()
    }

    #[test]
    fn plain_click_replaces() {
        let entries = listing(4);
        let mut selection = Selection::default();
        selection.click(&entries, 1, ClickMode::Replace);
        selection.click(&entries, 3, ClickMode::Replace);
        assert_eq!(ids(&selection, &entries), ["id3"]);
    }

    #[test]
    fn toggle_adds_and_removes() {
        let entries = listing(4);
        let mut selection = Selection::default();
        selection.click(&entries, 0, ClickMode::Toggle);
        selection.click(&entries, 2, ClickMode::Toggle);
        assert_eq!(ids(&selection, &entries), ["id0", "id2"]);
        selection.click(&entries, 0, ClickMode::Toggle);
        assert_eq!(ids(&selection, &entries), ["id2"]);
    }

    #[test]
    fn range_extends_from_the_anchor_in_either_direction() {
        let entries = listing(6);
        let mut selection = Selection::default();
        selection.click(&entries, 2, ClickMode::Replace);
        selection.click(&entries, 4, ClickMode::Range);
        assert_eq!(ids(&selection, &entries), ["id2", "id3", "id4"]);
        selection.click(&entries, 0, ClickMode::Range);
        assert_eq!(ids(&selection, &entries), ["id0", "id1", "id2"]);
    }

    #[test]
    fn range_without_anchor_selects_the_clicked_entry() {
        let entries = listing(3);
        let mut selection = Selection::default();
        selection.click(&entries, 1, ClickMode::Range);
        assert_eq!(ids(&selection, &entries), ["id1"]);
    }

    #[test]
    fn clicking_outside_the_listing_does_nothing() {
        let entries = listing(2);
        let mut selection = Selection::default();
        selection.click(&entries, 5, ClickMode::Replace);
        assert!(selection.is_empty());
    }

    #[test]
    fn header_checkbox_toggles_everything() {
        let entries = listing(3);
        let mut selection = Selection::default();
        selection.toggle_all(&entries);
        assert!(selection.is_all(&entries));
        selection.toggle_all(&entries);
        assert!(selection.is_empty());
        assert!(!selection.is_all(&[]));
    }

    #[test]
    fn refresh_drops_entries_that_disappeared() {
        let mut entries = listing(3);
        let mut selection = Selection::default();
        selection.select_all(&entries);
        entries.remove(1);
        assert!(selection.retain_listed(&entries));
        assert_eq!(ids(&selection, &entries), ["id0", "id2"]);
        assert!(!selection.retain_listed(&entries));
    }

    #[test]
    fn clear_reports_whether_anything_was_selected() {
        let entries = listing(1);
        let mut selection = Selection::default();
        assert!(!selection.clear());
        selection.click(&entries, 0, ClickMode::Replace);
        assert!(selection.clear());
    }
}
