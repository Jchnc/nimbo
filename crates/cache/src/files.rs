//! Row mapping and write operations on the `files` table.

use std::collections::BTreeSet;

use jiff::Timestamp;
use nimbo_core::{FileEntry, FileId, FileKind};
use nimbo_drive_api::ChangeSet;
use nimbo_drive_api::model::ChangeType;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::state::{keys, set_in};
use crate::{CacheDb, Result, sql};

/// Summary of a [`CacheDb::apply_changes`] call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppliedChanges {
    /// Files inserted or updated.
    pub upserted: usize,
    /// Files removed from the cache.
    pub removed: usize,
    /// Folders whose listing may have changed: the old and new parent of every
    /// affected file.
    pub touched_folders: BTreeSet<FileId>,
}

impl AppliedChanges {
    /// Whether anything in the cache changed.
    pub fn is_empty(&self) -> bool {
        self.upserted == 0 && self.removed == 0
    }
}

fn conversion_error(
    idx: usize,
    ty: Type,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, ty, error.into())
}

fn timestamp(idx: usize, millis: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_millisecond(millis).map_err(|e| conversion_error(idx, Type::Integer, e))
}

/// Maps a row selected with [`sql::COLUMNS_RAW`] or [`sql::COLUMNS_RESOLVED`].
pub(crate) fn entry_from_row(row: &Row<'_>) -> rusqlite::Result<FileEntry> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let mime_type: String = row.get(2)?;
    let kind: String = row.get(16)?;
    let size: Option<i64> = row.get(4)?;
    let viewed: Option<i64> = row.get(7)?;

    let mut entry = FileEntry::new(id, name, mime_type);
    entry.kind = FileKind::from_name(&kind).unwrap_or(FileKind::Other);
    entry.parent_id = row.get::<_, Option<String>>(3)?.map(FileId::from);
    entry.size = size.and_then(|s| u64::try_from(s).ok());
    entry.md5 = row.get(5)?;
    entry.modified_time = timestamp(6, row.get(6)?)?;
    entry.viewed_by_me_time = viewed.map(|ms| timestamp(7, ms)).transpose()?;
    entry.owner_name = row.get(8)?;
    entry.owner_email = row.get(9)?;
    entry.starred = row.get(10)?;
    entry.trashed = row.get(11)?;
    entry.shared = row.get(12)?;
    entry.owned_by_me = row.get(13)?;
    entry.shortcut_target_id = row.get::<_, Option<String>>(14)?.map(FileId::from);
    entry.shortcut_target_mime = row.get(15)?;
    entry.thumbnail_link = row.get(17)?;
    entry.web_view_link = row.get(18)?;
    Ok(entry)
}

/// Kind persisted in `icon_kind`: a shortcut takes the kind of its target's
/// MIME type when Drive reported one, so filters work before the target is cached.
fn stored_kind(entry: &FileEntry) -> FileKind {
    match &entry.shortcut_target_mime {
        Some(mime) if entry.shortcut_target_id.is_some() => FileKind::classify(&entry.name, mime),
        _ => entry.kind,
    }
}

pub(crate) fn upsert_in(conn: &Connection, entries: &[FileEntry]) -> Result<()> {
    let mut stmt = conn.prepare_cached(sql::UPSERT_FILE)?;
    for entry in entries {
        stmt.execute(params![
            entry.id.as_str(),
            entry.name,
            entry.mime_type,
            entry.parent_id.as_ref().map(FileId::as_str),
            entry.size.map(|s| i64::try_from(s).unwrap_or(i64::MAX)),
            entry.md5,
            entry.modified_time.as_millisecond(),
            entry.viewed_by_me_time.map(Timestamp::as_millisecond),
            entry.owner_name,
            entry.owner_email,
            entry.starred,
            entry.trashed,
            entry.shared,
            entry.owned_by_me,
            entry.shortcut_target_id.as_ref().map(FileId::as_str),
            entry.shortcut_target_mime,
            stored_kind(entry).as_str(),
            entry.thumbnail_link,
            entry.web_view_link,
        ])?;
    }
    Ok(())
}

/// Loads the stored row without shortcut resolution.
pub(crate) fn get_raw_in(conn: &Connection, id: &FileId) -> Result<Option<FileEntry>> {
    let sql = format!("SELECT {} FROM files f WHERE f.id = ?1", sql::COLUMNS_RAW);
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([id.as_str()], entry_from_row)
        .optional()?)
}

fn parent_of(conn: &Connection, id: &str) -> Result<Option<FileId>> {
    let parent: Option<Option<String>> = conn
        .prepare_cached(sql::SELECT_PARENT)?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(parent.flatten().map(FileId::from))
}

impl CacheDb {
    /// Inserts or replaces `entries` in one transaction.
    pub fn upsert_files(&self, entries: &[FileEntry]) -> Result<()> {
        self.write(|conn| {
            let tx = conn.transaction()?;
            upsert_in(&tx, entries)?;
            Ok(tx.commit()?)
        })
    }

    /// Removes a file and every cached descendant. Returns how many rows went.
    pub fn delete_file(&self, id: &FileId) -> Result<usize> {
        self.write(|conn| {
            Ok(conn
                .prepare_cached(sql::DELETE_TREE)?
                .execute([id.as_str()])?)
        })
    }

    /// Applies a `changes.list` result and stores its resume token and the
    /// sync time, all in one transaction.
    ///
    /// Removed files (and files whose change carries no metadata) are deleted
    /// with their descendants; everything else is upserted. Shared-drive
    /// changes are ignored.
    pub fn apply_changes(&self, set: &ChangeSet) -> Result<AppliedChanges> {
        self.write(|conn| {
            let tx = conn.transaction()?;
            let mut applied = AppliedChanges::default();
            for change in &set.changes {
                if change.change_type == Some(ChangeType::Drive) {
                    continue;
                }
                let Some(id) = change
                    .file_id
                    .as_ref()
                    .or(change.file.as_ref().map(|f| &f.id))
                else {
                    continue;
                };
                applied.touched_folders.extend(parent_of(&tx, id.as_str())?);
                match change.file.as_ref().filter(|_| !change.removed) {
                    Some(file) => {
                        let entry = FileEntry::from(file.clone());
                        applied.touched_folders.extend(entry.parent_id.clone());
                        upsert_in(&tx, std::slice::from_ref(&entry))?;
                        applied.upserted += 1;
                    }
                    None => {
                        let deleted = tx
                            .prepare_cached(sql::DELETE_TREE)?
                            .execute([id.as_str()])?;
                        applied.removed += usize::from(deleted > 0);
                    }
                }
            }
            set_in(&tx, keys::START_PAGE_TOKEN, &set.new_start_page_token)?;
            set_in(&tx, keys::LAST_SYNC_AT, &Timestamp::now().to_string())?;
            tx.commit()?;
            Ok(applied)
        })
    }

    /// Applies `edit` to the stored row of `id` and returns the row as it was,
    /// or `None` (and does nothing) if `id` is not cached.
    ///
    /// The returned snapshot is the raw stored row: pass it to
    /// [`upsert_files`](Self::upsert_files) to revert an optimistic update.
    pub fn update_file(
        &self,
        id: &FileId,
        edit: impl FnOnce(&mut FileEntry),
    ) -> Result<Option<FileEntry>> {
        self.write(|conn| {
            let tx = conn.transaction()?;
            let Some(previous) = get_raw_in(&tx, id)? else {
                return Ok(None);
            };
            let mut updated = previous.clone();
            edit(&mut updated);
            upsert_in(&tx, std::slice::from_ref(&updated))?;
            tx.commit()?;
            Ok(Some(previous))
        })
    }

    /// Moves a file to or from the trash. Returns the previous row.
    pub fn set_trashed(&self, id: &FileId, trashed: bool) -> Result<Option<FileEntry>> {
        self.update_file(id, |entry| entry.trashed = trashed)
    }

    /// Stars or unstars a file. Returns the previous row.
    pub fn set_starred(&self, id: &FileId, starred: bool) -> Result<Option<FileEntry>> {
        self.update_file(id, |entry| entry.starred = starred)
    }

    /// Renames a file, reclassifying it by its new extension. Returns the previous row.
    pub fn rename_file(&self, id: &FileId, name: &str) -> Result<Option<FileEntry>> {
        self.update_file(id, |entry| {
            entry.name = name.to_owned();
            let mime = entry
                .shortcut_target_mime
                .as_deref()
                .unwrap_or(&entry.mime_type);
            entry.kind = FileKind::classify(name, mime);
        })
    }

    /// Moves a file under `parent`. Returns the previous row.
    pub fn move_file(&self, id: &FileId, parent: &FileId) -> Result<Option<FileEntry>> {
        self.update_file(id, |entry| entry.parent_id = Some(parent.clone()))
    }

    /// Number of cached files.
    pub fn file_count(&self) -> Result<u64> {
        self.read(|conn| {
            let count: i64 = conn.query_row(sql::COUNT_FILES, [], |row| row.get(0))?;
            Ok(u64::try_from(count).unwrap_or(0))
        })
    }
}
