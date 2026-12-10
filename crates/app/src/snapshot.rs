//! One consistent read of everything the content area shows for a view: the
//! listing, its filter counts, the folder's own entry and path, and the
//! sidebar tree. Computed off the UI thread and applied in one step, so the
//! panels never disagree with each other.

use std::collections::HashMap;
use std::sync::Arc;

use nimbo_cache::{CacheDb, ListOptions};
use nimbo_core::{FileEntry, FileFilter, FileId, SortDirection, SortKey, SortOrder, View};

use crate::listing::{filter_and_sort, search_and_count};
use crate::navigation::open_target;
use crate::sidebar_tree::{Listing, Node};

/// What to load: the view and how it is filtered, searched and ordered.
#[derive(Debug, Clone)]
pub struct Request {
    pub view: View,
    pub filter: FileFilter,
    pub sort: SortOrder,
    /// Name filter typed in the search box.
    pub search: String,
    /// Whole-drive query submitted with Enter; replaces the view's listing.
    pub everywhere: Option<String>,
    pub recent_limit: u32,
    /// Folders expanded in the sidebar, whose subfolders the snapshot carries.
    pub open_folders: Vec<FileId>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub entries: Arc<Vec<FileEntry>>,
    /// Entries per filter, for the search of the request (the filter itself
    /// is not applied, so every menu entry shows its own count).
    pub counts: HashMap<FileFilter, usize>,
    /// The open folder, when the view is one.
    pub current: Option<FileEntry>,
    /// Folders above `current`, outermost first, without My Drive's root.
    pub trail: Vec<FileEntry>,
    /// `None` for listings that do not come from the cache, which leave the
    /// sidebar as it was.
    pub sidebar: Option<Listing>,
    pub initial_sync_done: bool,
    /// My Drive's root folder, once known.
    pub root_id: Option<FileId>,
}

impl Snapshot {
    /// Number of entries before the type filter.
    pub fn total(&self) -> usize {
        self.counts.get(&FileFilter::All).copied().unwrap_or(0)
    }

    /// Builds a snapshot from a listing fetched from the API: everything the
    /// cache would do in SQL happens here instead.
    pub fn from_remote(
        all: Vec<FileEntry>,
        request: &Request,
        current: Option<FileEntry>,
        trail: Vec<FileEntry>,
        initial_sync_done: bool,
    ) -> Self {
        // A whole-drive query was already matched by the server.
        let local_search = if request.everywhere.is_some() {
            ""
        } else {
            &request.search
        };
        let (matching, counts) = search_and_count(all, local_search);
        let entries = filter_and_sort(matching, request.filter, request.sort);
        Self {
            entries: Arc::new(entries),
            counts,
            current,
            trail,
            sidebar: None,
            initial_sync_done,
            root_id: None,
        }
    }
}

/// Reads the snapshot of `request` from the cache. Blocking: run it on the
/// cache's blocking pool through [`CacheDb::call`].
pub fn load_cached(db: &CacheDb, request: &Request) -> nimbo_cache::Result<Snapshot> {
    let options = ListOptions {
        filter: request.filter,
        sort: request.sort,
        search: Some(request.search.clone()),
        recent_limit: request.recent_limit,
    };
    let (entries, counts) = match &request.everywhere {
        Some(query) => {
            let all = db.search_all(query, FileFilter::All, request.sort)?;
            let (all, counts) = search_and_count(all, "");
            (filter_and_sort(all, request.filter, request.sort), counts)
        }
        None => (
            db.list(&request.view, &options)?,
            db.filter_counts(&request.view, &options)?,
        ),
    };

    let (current, trail) = match &request.view {
        View::Folder(id) => (db.get(id)?, db.ancestors(id)?),
        _ => (None, Vec::new()),
    };

    let mut wanted: Vec<FileId> = Vec::new();
    if current.is_some() {
        wanted.extend(trail.iter().map(|folder| folder.id.clone()));
        wanted.extend(current.iter().map(|folder| folder.id.clone()));
    }
    for id in &request.open_folders {
        if !wanted.contains(id) {
            wanted.push(id.clone());
        }
    }
    let sidebar = sidebar_listing(db, &wanted)?;

    Ok(Snapshot {
        entries: Arc::new(entries),
        counts,
        current,
        trail,
        sidebar: Some(sidebar),
        initial_sync_done: db.is_initial_sync_done()?,
        root_id: db.root_id()?,
    })
}

fn node_of(folder: &FileEntry) -> Node {
    Node {
        id: open_target(folder),
        name: folder.name.clone(),
    }
}

/// Reads the folders under My Drive and the subfolders of `wanted`, by name.
fn sidebar_listing(db: &CacheDb, wanted: &[FileId]) -> nimbo_cache::Result<Listing> {
    let roots = db.root_folders()?.iter().map(node_of).collect();
    let mut children = HashMap::new();
    for id in wanted {
        children.insert(id.clone(), child_folders(db, id)?);
    }
    Ok(Listing { roots, children })
}

/// The subfolders of `id`, by name, as the sidebar lists them.
pub fn child_folders(db: &CacheDb, id: &FileId) -> nimbo_cache::Result<Vec<Node>> {
    let options = ListOptions {
        filter: FileFilter::Folders,
        sort: SortOrder::new(SortKey::Name, SortDirection::Ascending),
        ..ListOptions::default()
    };
    let folders = db.list(&View::Folder(id.clone()), &options)?;
    Ok(folders.iter().map(node_of).collect())
}

#[cfg(test)]
mod tests {
    use nimbo_core::FOLDER_MIME;

    use super::*;

    fn folder(id: &str) -> FileEntry {
        FileEntry::new(id, id, FOLDER_MIME)
    }

    #[test]
    fn shortcuts_point_at_their_target() {
        let mut link = folder("link");
        link.shortcut_target_id = Some(FileId::new("target"));
        let node = node_of(&link);
        assert_eq!(node.id, FileId::new("target"));
        assert_eq!(node.name, "link");
    }

    #[test]
    fn remote_listing_is_filtered_counted_and_sorted() {
        let request = Request {
            view: View::SharedDrives,
            filter: FileFilter::Folders,
            sort: SortOrder::default(),
            search: "a".into(),
            everywhere: None,
            recent_limit: 100,
            open_folders: Vec::new(),
        };
        let all = vec![
            folder("alpha"),
            folder("beta"),
            FileEntry::new("f", "data.csv", "text/csv"),
            folder("zulu"),
        ];
        let snapshot = Snapshot::from_remote(all, &request, None, Vec::new(), false);
        let names: Vec<_> = snapshot.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["alpha", "beta"]);
        assert_eq!(snapshot.total(), 4 - 1);
    }
}
