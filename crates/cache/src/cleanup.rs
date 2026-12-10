//! Listings for freeing space: what the account owns and has not trashed,
//! biggest first, and the files that exist more than once.
//!
//! Both read only owned, non-trashed files: others' files take no quota and
//! the trash is already on its way out. Folders and Google-native documents
//! have no size, and shortcuts carry none of their own, so none of them can
//! appear. Two files are duplicates when their MD5 checksum and size match.

use nimbo_core::FileEntry;
use rusqlite::params;

use crate::files::entry_from_row;
use crate::{CacheDb, Result, sql};

/// Files with the same content, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateGroup {
    pub md5: String,
    /// Bytes of each copy.
    pub size: u64,
    /// Every copy, at least two.
    pub files: Vec<FileEntry>,
}

impl DuplicateGroup {
    /// Bytes freed by keeping one copy and trashing the rest.
    pub fn reclaimable(&self) -> u64 {
        self.size * (self.files.len().saturating_sub(1) as u64)
    }
}

/// Owned, non-trashed files with content, the largest first. Folders and
/// Google-native documents have no size; the MIME test only guards a row
/// that carries one anyway.
const LARGEST: &str = "SELECT {columns} FROM files f \
WHERE f.owned_by_me = 1 AND f.trashed = 0 AND f.size > 0 \
AND f.mime_type NOT LIKE 'application/vnd.google-apps.%' AND f.shortcut_target_id IS NULL \
ORDER BY f.size DESC, f.name COLLATE NOCASE, f.id LIMIT ?1";

/// The copies of the `?1` groups that reclaim the most, group by group. A
/// group is every owned, non-trashed file sharing a checksum and size with at
/// least one other; Google-native documents have no checksum.
const DUPLICATES: &str = "SELECT {columns} FROM files f \
JOIN (SELECT md5, size, COUNT(*) AS copies FROM files \
      WHERE owned_by_me = 1 AND trashed = 0 AND md5 IS NOT NULL AND size > 0 \
      AND mime_type NOT LIKE 'application/vnd.google-apps.%' \
      GROUP BY md5, size HAVING COUNT(*) >= 2 \
      ORDER BY size * (COUNT(*) - 1) DESC, md5 LIMIT ?1) g \
ON f.md5 = g.md5 AND f.size = g.size \
WHERE f.owned_by_me = 1 AND f.trashed = 0 \
ORDER BY g.size * (g.copies - 1) DESC, g.md5, f.modified_time, f.name COLLATE NOCASE, f.id";

fn with_columns(statement: &str) -> String {
    statement.replace("{columns}", sql::COLUMNS_RAW)
}

impl CacheDb {
    /// The `limit` largest files the account owns, biggest first.
    pub fn largest_files(&self, limit: u32) -> Result<Vec<FileEntry>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(&with_columns(LARGEST))?;
            let rows = stmt.query_map(params![i64::from(limit)], entry_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// The `limit` groups of identical files that free the most space,
    /// biggest first.
    pub fn duplicate_groups(&self, limit: u32) -> Result<Vec<DuplicateGroup>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(&with_columns(DUPLICATES))?;
            let files = stmt
                .query_map(params![i64::from(limit)], entry_from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(group(files))
        })
    }
}

/// Splits `files`, ordered so that copies are adjacent, into groups.
fn group(files: Vec<FileEntry>) -> Vec<DuplicateGroup> {
    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for file in files {
        let (Some(md5), Some(size)) = (file.md5.clone(), file.size) else {
            continue;
        };
        match groups.last_mut() {
            Some(last) if last.md5 == md5 && last.size == size => last.files.push(file),
            _ => groups.push(DuplicateGroup {
                md5,
                size,
                files: vec![file],
            }),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{file, folder, names, open_temp};

    fn stored(id: &str, name: &str, size: u64, md5: Option<&str>, modified: i64) -> FileEntry {
        let mut entry = file(id, name, Some("root"), size, modified);
        entry.md5 = md5.map(str::to_owned);
        entry.owned_by_me = true;
        entry
    }

    fn db_with(entries: &[FileEntry]) -> (tempfile::TempDir, CacheDb) {
        let (dir, db) = open_temp();
        db.upsert_files(entries).unwrap();
        (dir, db)
    }

    #[test]
    fn largest_files_come_biggest_first_and_respect_the_limit() {
        let (_dir, db) = db_with(&[
            stored("a", "small.bin", 10, None, 1),
            stored("b", "huge.bin", 9_000, None, 1),
            stored("c", "medium.bin", 500, None, 1),
        ]);
        assert_eq!(
            names(&db.largest_files(10).unwrap()),
            ["huge.bin", "medium.bin", "small.bin"]
        );
        assert_eq!(
            names(&db.largest_files(2).unwrap()),
            ["huge.bin", "medium.bin"]
        );
    }

    #[test]
    fn largest_files_skip_what_cannot_be_freed() {
        let mut trashed = stored("t", "trashed.bin", 7_000, None, 1);
        trashed.trashed = true;
        let mut theirs = stored("o", "theirs.bin", 8_000, None, 1);
        theirs.owned_by_me = false;
        let mut link = stored("l", "link", 6_000, None, 1);
        link.shortcut_target_id = Some("a".into());
        let mut empty = stored("e", "empty.bin", 0, None, 1);
        empty.size = Some(0);
        let mut native = stored("n", "doc", 5_000, None, 1);
        native.mime_type = "application/vnd.google-apps.document".into();
        let (_dir, db) = db_with(&[
            stored("a", "kept.bin", 10, None, 1),
            trashed,
            theirs,
            link,
            empty,
            native,
            folder("d", "dir", Some("root")),
        ]);
        assert_eq!(names(&db.largest_files(10).unwrap()), ["kept.bin"]);
    }

    #[test]
    fn identical_files_form_a_group_with_the_oldest_first() {
        let (_dir, db) = db_with(&[
            stored("new", "copy.bin", 100, Some("m1"), 300),
            stored("old", "orig.bin", 100, Some("m1"), 100),
            stored("mid", "mid.bin", 100, Some("m1"), 200),
            stored("solo", "alone.bin", 100, Some("m2"), 100),
        ]);
        let groups = db.duplicate_groups(10).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(names(&groups[0].files), ["orig.bin", "mid.bin", "copy.bin"]);
        assert_eq!(groups[0].md5, "m1");
        assert_eq!(groups[0].size, 100);
        assert_eq!(groups[0].reclaimable(), 200);
    }

    #[test]
    fn same_checksum_with_another_size_is_not_a_duplicate() {
        let (_dir, db) = db_with(&[
            stored("a", "a.bin", 100, Some("m"), 1),
            stored("b", "b.bin", 101, Some("m"), 1),
        ]);
        assert!(db.duplicate_groups(10).unwrap().is_empty());
    }

    #[test]
    fn groups_are_ordered_by_what_they_reclaim() {
        let (_dir, db) = db_with(&[
            stored("a1", "a1", 10, Some("a"), 1),
            stored("a2", "a2", 10, Some("a"), 1),
            stored("a3", "a3", 10, Some("a"), 1),
            stored("b1", "b1", 500, Some("b"), 1),
            stored("b2", "b2", 500, Some("b"), 1),
            stored("c1", "c1", 5, Some("c"), 1),
            stored("c2", "c2", 5, Some("c"), 1),
        ]);
        let groups = db.duplicate_groups(10).unwrap();
        let order: Vec<_> = groups
            .iter()
            .map(|g| (g.md5.as_str(), g.reclaimable()))
            .collect();
        assert_eq!(order, [("b", 500), ("a", 20), ("c", 5)]);
        let limited = db.duplicate_groups(1).unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].md5, "b");
        assert_eq!(limited[0].files.len(), 2);
    }

    #[test]
    fn duplicates_ignore_trashed_foreign_native_and_empty_files() {
        let mut trashed = stored("t", "t.bin", 100, Some("m"), 1);
        trashed.trashed = true;
        let mut theirs = stored("o", "o.bin", 100, Some("m"), 1);
        theirs.owned_by_me = false;
        let mut native = stored("g", "doc", 100, Some("m"), 1);
        native.mime_type = "application/vnd.google-apps.document".into();
        let empty_a = stored("e1", "e1", 0, Some("z"), 1);
        let empty_b = stored("e2", "e2", 0, Some("z"), 1);
        let (_dir, db) = db_with(&[
            stored("a", "a.bin", 100, Some("m"), 1),
            trashed,
            theirs,
            native,
            empty_a,
            empty_b,
        ]);
        assert!(db.duplicate_groups(10).unwrap().is_empty());
    }

    #[test]
    fn the_queries_use_the_partial_indexes() {
        let (_dir, db) = open_temp();
        let plan = |statement: &str| -> String {
            db.read(|conn| {
                let mut stmt =
                    conn.prepare(&format!("EXPLAIN QUERY PLAN {}", with_columns(statement)))?;
                let params = rusqlite::params_from_iter(std::iter::repeat_n(
                    rusqlite::types::Value::Integer(1),
                    stmt.parameter_count(),
                ));
                let rows = stmt
                    .query_map(params, |row| row.get::<_, String>(3))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows.join("; "))
            })
            .unwrap()
        };
        assert!(
            plan(LARGEST).contains("idx_files_owned_size"),
            "{}",
            plan(LARGEST)
        );
        assert!(
            plan(DUPLICATES).contains("idx_files_owned_md5"),
            "{}",
            plan(DUPLICATES)
        );
    }
}
