//! Shared drives, the one part of Drive the cache does not index.
//!
//! The drive roots come from `drives.list` and their contents from
//! `files.list` on demand; nothing is cached, and sync, search and the
//! sidebar tree do not cover them. A [`Registry`] remembers the folders seen
//! so a shared folder can be recognised, titled and traced back to its drive.

use std::collections::{HashMap, HashSet};
use std::pin::pin;

use futures::TryStreamExt;
use nimbo_core::{DriveId, FOLDER_MIME, FileEntry, FileId};
use nimbo_drive_api::{DriveClient, DriveError, ListParams, ListScope, SearchSpec};

/// Upper bound when walking up a folder chain, against cyclic data.
const MAX_TRAIL_DEPTH: usize = 64;

/// Folders of shared drives that have been listed so far.
#[derive(Debug, Default)]
pub struct Registry {
    folders: HashMap<FileId, FileEntry>,
    drive_roots: HashSet<FileId>,
}

impl Registry {
    pub fn clear(&mut self) {
        self.folders.clear();
        self.drive_roots.clear();
    }

    /// Whether `id` is a folder inside a shared drive (or a drive root).
    pub fn contains(&self, id: &FileId) -> bool {
        self.folders.contains_key(id)
    }

    pub fn get(&self, id: &FileId) -> Option<&FileEntry> {
        self.folders.get(id)
    }

    pub fn is_drive_root(&self, id: &FileId) -> bool {
        self.drive_roots.contains(id)
    }

    pub fn record_drives(&mut self, drives: &[FileEntry]) {
        for drive in drives {
            self.drive_roots.insert(drive.id.clone());
            self.folders.insert(drive.id.clone(), drive.clone());
        }
    }

    /// Remembers the folders among `entries`, the children of a shared folder.
    pub fn record_children(&mut self, entries: &[FileEntry]) {
        for folder in entries.iter().filter(|entry| entry.is_folder()) {
            self.folders.insert(folder.id.clone(), folder.clone());
        }
    }

    /// The folders above `id`, outermost (the drive root) first. Stops at the
    /// first one not seen.
    pub fn trail(&self, id: &FileId) -> Vec<FileEntry> {
        let mut chain = Vec::new();
        let mut next = self.folders.get(id).and_then(|f| f.parent_id.as_ref());
        while let Some(folder) = next.and_then(|parent| self.folders.get(parent)) {
            if chain.len() >= MAX_TRAIL_DEPTH {
                break;
            }
            chain.push(folder.clone());
            next = folder.parent_id.as_ref();
        }
        chain.reverse();
        chain
    }
}

/// Every shared drive the account can see, as folder entries.
pub async fn list_drives(client: &DriveClient) -> Result<Vec<FileEntry>, DriveError> {
    let drives = client.drives_list().await?;
    Ok(drives
        .into_iter()
        .map(|drive| FileEntry::new(drive.id.as_str(), drive.name, FOLDER_MIME))
        .collect())
}

/// The children of a folder inside a shared drive; `drive_root` selects the
/// listing that Drive requires for a drive's top level.
pub async fn list_folder(
    client: &DriveClient,
    folder: &FileId,
    drive_root: bool,
) -> Result<Vec<FileEntry>, DriveError> {
    let params = if drive_root {
        ListParams::shared_drive_root(&DriveId::new(folder.as_str()))
    } else {
        ListParams {
            scope: ListScope::AllDrives,
            ..ListParams::children(folder)
        }
    };
    collect(client, params).await
}

/// Name search straight from the API, for when the cache is not complete yet.
pub async fn search(client: &DriveClient, spec: &SearchSpec) -> Result<Vec<FileEntry>, DriveError> {
    collect(client, ListParams::advanced_search(spec)).await
}

async fn collect(client: &DriveClient, params: ListParams) -> Result<Vec<FileEntry>, DriveError> {
    let mut pages = pin!(client.files_list(params));
    let mut entries = Vec::new();
    while let Some(page) = pages.try_next().await? {
        entries.extend(page.files.into_iter().map(FileEntry::from));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str, parent: Option<&str>) -> FileEntry {
        let mut entry = FileEntry::new(id, id, FOLDER_MIME);
        entry.parent_id = parent.map(FileId::new);
        entry
    }

    #[test]
    fn traces_a_folder_back_to_its_drive() {
        let mut registry = Registry::default();
        registry.record_drives(&[folder("drive", None)]);
        registry.record_children(&[folder("a", Some("drive"))]);
        registry.record_children(&[folder("b", Some("a"))]);
        let trail: Vec<_> = registry
            .trail(&FileId::new("b"))
            .into_iter()
            .map(|f| f.id.to_string())
            .collect();
        assert_eq!(trail, ["drive", "a"]);
        assert!(registry.is_drive_root(&FileId::new("drive")));
        assert!(!registry.is_drive_root(&FileId::new("a")));
    }

    #[test]
    fn only_folders_are_remembered() {
        let mut registry = Registry::default();
        registry.record_children(&[FileEntry::new("f", "f.txt", "text/plain")]);
        assert!(!registry.contains(&FileId::new("f")));
    }

    #[test]
    fn a_cycle_does_not_loop_forever() {
        let mut registry = Registry::default();
        registry.record_children(&[folder("a", Some("b")), folder("b", Some("a"))]);
        assert!(registry.trail(&FileId::new("a")).len() <= MAX_TRAIL_DEPTH);
    }
}
