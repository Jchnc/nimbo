//! SQL text used by the cache. Statements are constants; the only runtime
//! assembly is joining these fragments and numbered placeholders.

/// Scalar function registered on every connection: `contains_ci(text, needle)`.
/// The needle must already be lowercase. Unlike `LIKE`, it folds case for all
/// of Unicode and treats `%` and `_` literally.
pub(crate) const CONTAINS_FN: &str = "contains_ci";

/// Columns of a stored row, in the order [`crate::files::entry_from_row`] reads them.
pub(crate) const COLUMNS_RAW: &str = "f.id, f.name, f.mime_type, f.parent_id, f.size, f.md5, \
f.modified_time, f.viewed_by_me_time, f.owner_name, f.owner_email, f.starred, f.trashed, \
f.shared, f.owned_by_me, f.shortcut_target_id, f.shortcut_target_mime, f.icon_kind, \
f.thumbnail_link, f.web_view_link";

/// Same columns as [`COLUMNS_RAW`], presenting a cached shortcut target's
/// mime type, size, checksum, kind, thumbnail and link in place of the
/// shortcut's own. Requires [`JOIN_TARGET`].
pub(crate) const COLUMNS_RESOLVED: &str = "f.id, f.name, \
COALESCE(t.mime_type, f.shortcut_target_mime, f.mime_type), f.parent_id, \
COALESCE(t.size, f.size), COALESCE(t.md5, f.md5), \
f.modified_time, f.viewed_by_me_time, f.owner_name, f.owner_email, f.starred, f.trashed, \
f.shared, f.owned_by_me, f.shortcut_target_id, f.shortcut_target_mime, \
COALESCE(t.icon_kind, f.icon_kind), \
COALESCE(t.thumbnail_link, f.thumbnail_link), COALESCE(t.web_view_link, f.web_view_link)";

/// Kind of a row after shortcut resolution; requires [`JOIN_TARGET`].
pub(crate) const KIND_RESOLVED: &str = "COALESCE(t.icon_kind, f.icon_kind)";

pub(crate) const JOIN_TARGET: &str = "LEFT JOIN files t ON t.id = f.shortcut_target_id";

pub(crate) const UPSERT_FILE: &str = "INSERT OR REPLACE INTO files (\
id, name, mime_type, parent_id, size, md5, modified_time, viewed_by_me_time, owner_name, \
owner_email, starred, trashed, shared, owned_by_me, shortcut_target_id, shortcut_target_mime, \
icon_kind, thumbnail_link, web_view_link) \
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)";

/// Deletes a file and every cached descendant. `?1` is the file id.
pub(crate) const DELETE_TREE: &str = "WITH RECURSIVE tree(id) AS (\
SELECT ?1 UNION SELECT f.id FROM files f JOIN tree ON f.parent_id = tree.id) \
DELETE FROM files WHERE id IN (SELECT id FROM tree)";

pub(crate) const SELECT_PARENT: &str = "SELECT parent_id FROM files WHERE id = ?1";

pub(crate) const COUNT_FILES: &str = "SELECT COUNT(*) FROM files";

pub(crate) const CLEAR_FILES: &str = "DELETE FROM files";

/// Ancestors of `?1`, nearest first, stopping at the root `?2`. The depth
/// bound (far beyond any real tree) makes a corrupt parent cycle terminate.
pub(crate) const ANCESTORS_CTE: &str = "WITH RECURSIVE up(id, depth) AS (\
SELECT parent_id, 1 FROM files WHERE id = ?1 AND parent_id IS NOT NULL \
UNION ALL \
SELECT f.parent_id, up.depth + 1 FROM up JOIN files f ON f.id = up.id \
WHERE f.parent_id IS NOT NULL AND up.id <> ?2 AND up.depth < 512)";

/// Visible children of `?1`: non-trashed, or all of them when the folder is
/// itself in the trash (so a trashed folder can be opened from the Trash view).
pub(crate) const CHILDREN_OF: &str = "f.parent_id = ?1 AND (f.trashed = 0 OR \
EXISTS (SELECT 1 FROM files p WHERE p.id = ?1 AND p.trashed = 1))";

/// Bytes per `icon_kind` over what the account owns and has not trashed.
pub(crate) const STORAGE_BY_KIND: &str = "SELECT icon_kind, COALESCE(SUM(size), 0) FROM files \nWHERE owned_by_me = 1 AND trashed = 0 AND size IS NOT NULL GROUP BY icon_kind";

pub(crate) const VIEW_RECENT: &str = "f.viewed_by_me_time IS NOT NULL AND f.trashed = 0";
pub(crate) const VIEW_STARRED: &str = "f.starred = 1 AND f.trashed = 0";
pub(crate) const VIEW_SHARED_WITH_ME: &str = "f.shared = 1 AND f.owned_by_me = 0 AND f.trashed = 0";
/// Top-level trashed items only: descendants of a trashed folder are hidden,
/// like in Drive's own Trash.
pub(crate) const VIEW_TRASH: &str = "f.trashed = 1 AND NOT EXISTS \
(SELECT 1 FROM files p WHERE p.id = f.parent_id AND p.trashed = 1)";
pub(crate) const VIEW_EVERYTHING: &str = "f.trashed = 0";

pub(crate) const GET_STATE: &str = "SELECT value FROM sync_state WHERE key = ?1";
pub(crate) const SET_STATE: &str = "INSERT INTO sync_state (key, value) VALUES (?1, ?2) \
     ON CONFLICT(key) DO UPDATE SET value = excluded.value";
pub(crate) const DELETE_STATE: &str = "DELETE FROM sync_state WHERE key = ?1";

pub(crate) const TRANSFER_COLUMNS: &str = "id, kind, local_path, remote_parent_id, \
remote_file_id, name, total_bytes, done_bytes, session_uri, status, error, created_at, updated_at";

/// Inserts a transfer under its own id, or overwrites the mutable columns of
/// the existing row. `created_at` is kept.
pub(crate) const UPSERT_TRANSFER: &str = "INSERT INTO transfers (id, kind, local_path, \
remote_parent_id, remote_file_id, name, total_bytes, done_bytes, session_uri, status, error, \
created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, local_path = excluded.local_path, \
remote_parent_id = excluded.remote_parent_id, remote_file_id = excluded.remote_file_id, \
name = excluded.name, total_bytes = excluded.total_bytes, done_bytes = excluded.done_bytes, \
session_uri = excluded.session_uri, status = excluded.status, error = excluded.error, \
updated_at = excluded.updated_at";

pub(crate) const DELETE_TRANSFER: &str = "DELETE FROM transfers WHERE id = ?1";
