//! Read queries: listings per view, search, counts, breadcrumbs.
//!
//! # Shortcuts
//!
//! A Drive shortcut is listed under its own name and id, but presents its
//! target's kind, MIME type, size, checksum, thumbnail and browser link when
//! the target is cached (see [`sql::COLUMNS_RESOLVED`]). If the target is not
//! cached yet, the kind falls back to the MIME type Drive reported for it.
//! `shortcut_target_id` stays set so the UI can navigate to the target.

use std::collections::HashMap;

use nimbo_core::{FileEntry, FileFilter, FileId, SortOrder, View};
use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::files::entry_from_row;
use crate::state::{get_in, keys};
use crate::{CacheDb, Result, sql};

/// Number of entries the Recent view shows unless the caller says otherwise.
pub const DEFAULT_RECENT_LIMIT: u32 = 100;

/// A folder reduced to what building paths needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    pub id: FileId,
    pub name: String,
    pub parent_id: Option<FileId>,
}

/// How a listing is filtered and ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListOptions {
    pub filter: FileFilter,
    pub sort: SortOrder,
    /// Case-insensitive substring of the name; blank means no search.
    pub search: Option<String>,
    /// Maximum entries of [`View::Recent`], before filtering.
    pub recent_limit: u32,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            filter: FileFilter::All,
            sort: SortOrder::default(),
            search: None,
            recent_limit: DEFAULT_RECENT_LIMIT,
        }
    }
}

/// Incrementally assembled `SELECT` over `files` with numbered placeholders.
struct Select {
    clauses: Vec<String>,
    params: Vec<Value>,
    /// `ORDER BY ... LIMIT ...` tail; empty unless the view needs one.
    tail: String,
}

impl Select {
    fn new() -> Self {
        Self {
            clauses: Vec::new(),
            params: Vec::new(),
            tail: String::new(),
        }
    }

    /// Registers a parameter and returns its placeholder.
    fn bind(&mut self, value: impl Into<Value>) -> String {
        self.params.push(value.into());
        format!("?{}", self.params.len())
    }

    fn filter(&mut self, filter: FileFilter) {
        if let Some(kind) = filter.kind() {
            let p = self.bind(kind.as_str().to_owned());
            self.clauses.push(format!("{} = {p}", sql::KIND_RESOLVED));
        }
    }

    fn search(&mut self, search: Option<&str>) {
        let text = search.map(str::trim).filter(|s| !s.is_empty());
        if let Some(text) = text {
            let p = self.bind(text.to_lowercase());
            self.clauses
                .push(format!("{}(f.name, {p})", sql::CONTAINS_FN));
        }
    }

    fn where_sql(&self) -> String {
        self.clauses
            .iter()
            .map(|clause| format!("({clause})"))
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    fn list_sql(&self) -> String {
        format!(
            "SELECT {} FROM files f {} WHERE {} {}",
            sql::COLUMNS_RESOLVED,
            sql::JOIN_TARGET,
            self.where_sql(),
            self.tail
        )
    }

    fn count_sql(&self) -> String {
        format!(
            "SELECT kind, COUNT(*) FROM (SELECT {} AS kind FROM files f {} WHERE {} {}) \
             GROUP BY kind",
            sql::KIND_RESOLVED,
            sql::JOIN_TARGET,
            self.where_sql(),
            self.tail
        )
    }
}

/// Builds the selection for `view`, or `None` when the view is empty by
/// construction (shared drives are not cached; the root is not known yet).
fn view_select(conn: &Connection, view: &View, recent_limit: u32) -> Result<Option<Select>> {
    let mut select = Select::new();
    match view {
        View::Folder(id) => {
            // `CHILDREN_OF` names its parameter `?1`, so the folder is bound first.
            select.bind(id.as_str().to_owned());
            select.clauses.push(sql::CHILDREN_OF.to_owned());
        }
        View::MyDriveRoot => {
            let Some(root) = get_in(conn, keys::ROOT_ID)? else {
                return Ok(None);
            };
            select.bind(root);
            select.clauses.push(sql::CHILDREN_OF.to_owned());
        }
        View::Recent => {
            select.clauses.push(sql::VIEW_RECENT.to_owned());
            let p = select.bind(i64::from(recent_limit));
            select.tail = format!("ORDER BY f.viewed_by_me_time DESC LIMIT {p}");
        }
        View::Starred => select.clauses.push(sql::VIEW_STARRED.to_owned()),
        View::SharedWithMe => select.clauses.push(sql::VIEW_SHARED_WITH_ME.to_owned()),
        View::Trash => select.clauses.push(sql::VIEW_TRASH.to_owned()),
        // The cleanup view is assembled by `cleanup`, not selected with filters.
        View::SharedDrives | View::Cleanup => return Ok(None),
    }
    Ok(Some(select))
}

fn run_list(conn: &Connection, select: &Select, sort: SortOrder) -> Result<Vec<FileEntry>> {
    let mut stmt = conn.prepare_cached(&select.list_sql())?;
    let mut entries = stmt
        .query_map(params_from_iter(&select.params), entry_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    sort.sort(&mut entries);
    Ok(entries)
}

impl CacheDb {
    /// Lists `view`: folders first, then per `options.sort`.
    ///
    /// Folder and My Drive listings hide trashed items (unless the folder is
    /// itself trashed). Recent keeps the `recent_limit` most recently viewed
    /// items, then applies the requested sort. Shared with me is
    /// `shared && !owned_by_me`. Trash shows only top-level trashed items.
    /// Shared drives are not cached and yield an empty list.
    ///
    /// Filtering and searching run in SQL; the final ordering uses
    /// [`SortOrder::sort`] so it is identical to the UI's own comparison
    /// (natural, case-insensitive names), which SQLite collations cannot express.
    pub fn list(&self, view: &View, options: &ListOptions) -> Result<Vec<FileEntry>> {
        self.read(|conn| {
            let Some(mut select) = view_select(conn, view, options.recent_limit)? else {
                return Ok(Vec::new());
            };
            select.filter(options.filter);
            select.search(options.search.as_deref());
            run_list(conn, &select, options.sort)
        })
    }

    /// Whole-drive search over non-trashed items, matching `query` anywhere
    /// in the name. A blank query matches nothing.
    pub fn search_all(
        &self,
        query: &str,
        filter: FileFilter,
        sort: SortOrder,
    ) -> Result<Vec<FileEntry>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        self.read(|conn| {
            let mut select = Select::new();
            select.clauses.push(sql::VIEW_EVERYTHING.to_owned());
            select.filter(filter);
            select.search(Some(query));
            run_list(conn, &select, sort)
        })
    }

    /// Item count per filter for `view` with `options.search` applied, for the
    /// filter menu. `options.filter` and `options.sort` are ignored. Every
    /// filter is present; [`FileFilter::All`] is the total.
    pub fn filter_counts(
        &self,
        view: &View,
        options: &ListOptions,
    ) -> Result<HashMap<FileFilter, usize>> {
        let mut counts: HashMap<FileFilter, usize> =
            FileFilter::ALL.iter().map(|&f| (f, 0)).collect();
        self.read(|conn| {
            let Some(mut select) = view_select(conn, view, options.recent_limit)? else {
                return Ok(());
            };
            select.search(options.search.as_deref());
            let mut stmt = conn.prepare_cached(&select.count_sql())?;
            let rows = stmt.query_map(params_from_iter(&select.params), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (kind, count) = row?;
                let count = usize::try_from(count).unwrap_or(0);
                *counts.entry(FileFilter::All).or_default() += count;
                if let Some(filter) = FileFilter::ALL
                    .iter()
                    .find(|f| f.kind().is_some_and(|k| k.as_str() == kind))
                {
                    *counts.entry(*filter).or_default() += count;
                }
            }
            Ok(())
        })?;
        Ok(counts)
    }

    /// Every folder that is not in the trash, unordered, for searching by
    /// name and path without reading whole entries.
    pub fn folder_rows(&self) -> Result<Vec<FolderRow>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, name, parent_id FROM files WHERE mime_type = ?1 AND trashed = 0",
            )?;
            let rows = stmt.query_map([nimbo_core::FOLDER_MIME], |row| {
                let id: String = row.get(0)?;
                let parent: Option<String> = row.get(2)?;
                Ok(FolderRow {
                    id: FileId::new(id),
                    name: row.get(1)?,
                    parent_id: parent.map(FileId::new),
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Number of visible children of `folder`, for the details panel.
    pub fn child_count(&self, folder: &FileId) -> Result<usize> {
        self.read(|conn| {
            let sql = format!("SELECT COUNT(*) FROM files f WHERE {}", sql::CHILDREN_OF);
            let count: i64 = conn
                .prepare_cached(&sql)?
                .query_row([folder.as_str()], |row| row.get(0))?;
            Ok(usize::try_from(count).unwrap_or(0))
        })
    }

    /// Folders containing `file`, outermost first, ending with its parent.
    ///
    /// Stops below My Drive's root (the root itself is not included, the UI
    /// prepends it) or at the first ancestor that is not cached. Used for the
    /// breadcrumb and the "Location" property.
    pub fn ancestors(&self, file: &FileId) -> Result<Vec<FileEntry>> {
        self.read(|conn| {
            let root = get_in(conn, keys::ROOT_ID)?.unwrap_or_default();
            let sql = format!(
                "{} SELECT {} FROM up JOIN files f ON f.id = up.id WHERE up.id <> ?2 ORDER BY up.depth DESC",
                sql::ANCESTORS_CTE,
                sql::COLUMNS_RAW
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let rows = stmt.query_map([file.as_str(), root.as_str()], entry_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Folders directly under My Drive's root, by name, for the sidebar.
    pub fn root_folders(&self) -> Result<Vec<FileEntry>> {
        let options = ListOptions {
            filter: FileFilter::Folders,
            sort: SortOrder::new(
                nimbo_core::SortKey::Name,
                nimbo_core::SortDirection::Ascending,
            ),
            ..ListOptions::default()
        };
        self.list(&View::MyDriveRoot, &options)
    }

    /// Bytes of the files owned by the account that are not in the trash,
    /// per kind. Google-native documents have no size and count as zero;
    /// kinds without any bytes are absent.
    pub fn storage_by_kind(&self) -> Result<HashMap<nimbo_core::FileKind, u64>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(sql::STORAGE_BY_KIND)?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut totals = HashMap::new();
            for row in rows {
                let (kind, bytes) = row?;
                let kind =
                    nimbo_core::FileKind::from_name(&kind).unwrap_or(nimbo_core::FileKind::Other);
                let bytes = u64::try_from(bytes).unwrap_or(0);
                if bytes > 0 {
                    *totals.entry(kind).or_default() += bytes;
                }
            }
            Ok(totals)
        })
    }

    /// One entry, with shortcut resolution as in [`list`](Self::list).
    pub fn get(&self, id: &FileId) -> Result<Option<FileEntry>> {
        use rusqlite::OptionalExtension;
        self.read(|conn| {
            let sql = format!(
                "SELECT {} FROM files f {} WHERE f.id = ?1",
                sql::COLUMNS_RESOLVED,
                sql::JOIN_TARGET
            );
            Ok(conn
                .prepare_cached(&sql)?
                .query_row([id.as_str()], entry_from_row)
                .optional()?)
        })
    }
}
