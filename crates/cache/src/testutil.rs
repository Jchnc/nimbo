//! Helpers shared by unit tests.

use jiff::Timestamp;
use nimbo_core::{FOLDER_MIME, FileEntry, FileId};
use tempfile::TempDir;

use crate::CacheDb;

pub(crate) fn open_temp() -> (TempDir, CacheDb) {
    let dir = tempfile::tempdir().unwrap();
    let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
    (dir, db)
}

pub(crate) fn secs(s: i64) -> Timestamp {
    Timestamp::from_second(s).unwrap()
}

pub(crate) fn folder(id: &str, name: &str, parent: Option<&str>) -> FileEntry {
    let mut entry = FileEntry::new(id, name, FOLDER_MIME);
    entry.parent_id = parent.map(FileId::from);
    entry.modified_time = secs(1);
    entry
}

pub(crate) fn file(
    id: &str,
    name: &str,
    parent: Option<&str>,
    size: u64,
    modified: i64,
) -> FileEntry {
    let mut entry = FileEntry::new(id, name, "application/octet-stream");
    entry.parent_id = parent.map(FileId::from);
    entry.size = Some(size);
    entry.modified_time = secs(modified);
    entry
}

pub(crate) fn names(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}
