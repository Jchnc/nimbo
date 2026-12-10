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
}

/// A folder of the sidebar tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarFolder {
    /// The folder to open (a shortcut's target, not the shortcut itself).
    pub id: FileId,
    pub name: String,
    /// 0 for folders directly under My Drive.
    pub depth: usize,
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
    pub sidebar: Option<Vec<SidebarFolder>>,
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

    let mut chain: Vec<FileId> = Vec::new();
    if current.is_some() {
        chain.extend(trail.iter().map(|folder| folder.id.clone()));
        chain.extend(current.iter().map(|folder| folder.id.clone()));
    }
    let folders_by_name = ListOptions {
        filter: FileFilter::Folders,
        sort: SortOrder::new(SortKey::Name, SortDirection::Ascending),
        ..ListOptions::default()
    };
    let mut children = HashMap::new();
    for id in &chain {
        let folders = db.list(&View::Folder(id.clone()), &folders_by_name)?;
        children.insert(id.clone(), folders);
    }
    let sidebar = build_sidebar(db.root_folders()?, &chain, &children);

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

/// Flattens the sidebar tree: the root folders, each followed by its
/// subfolders when it lies on `chain` (the path to the open folder).
pub fn build_sidebar(
    roots: Vec<FileEntry>,
    chain: &[FileId],
    children: &HashMap<FileId, Vec<FileEntry>>,
) -> Vec<SidebarFolder> {
    fn push(
        out: &mut Vec<SidebarFolder>,
        folders: &[FileEntry],
        depth: usize,
        chain: &[FileId],
        children: &HashMap<FileId, Vec<FileEntry>>,
    ) {
        for folder in folders {
            let id = open_target(folder);
            out.push(SidebarFolder {
                id: id.clone(),
                name: folder.name.clone(),
                depth,
            });
            if chain.contains(&id)
                && let Some(subfolders) = children.get(&id)
            {
                push(out, subfolders, depth + 1, chain, children);
            }
        }
    }
    let mut out = Vec::new();
    push(&mut out, &roots, 0, chain, children);
    out
}

#[cfg(test)]
mod tests {
    use nimbo_core::FOLDER_MIME;

    use super::*;

    fn folder(id: &str) -> FileEntry {
        FileEntry::new(id, id, FOLDER_MIME)
    }

    fn shown(sidebar: &[SidebarFolder]) -> Vec<(&str, usize)> {
        sidebar.iter().map(|f| (f.id.as_str(), f.depth)).collect()
    }

    #[test]
    fn expands_only_the_path_to_the_open_folder() {
        let roots = vec![folder("assets"), folder("projects"), folder("backups")];
        let children = HashMap::from([
            (
                FileId::new("projects"),
                vec![folder("games"), folder("portfolio")],
            ),
            (FileId::new("games"), vec![folder("levels")]),
        ]);
        let chain = [FileId::new("projects"), FileId::new("games")];
        let sidebar = build_sidebar(roots, &chain, &children);
        assert_eq!(
            shown(&sidebar),
            [
                ("assets", 0),
                ("projects", 0),
                ("games", 1),
                ("levels", 2),
                ("portfolio", 1),
                ("backups", 0),
            ]
        );
    }

    #[test]
    fn without_a_path_only_the_roots_show() {
        let roots = vec![folder("a"), folder("b")];
        let sidebar = build_sidebar(roots, &[], &HashMap::new());
        assert_eq!(shown(&sidebar), [("a", 0), ("b", 0)]);
    }

    #[test]
    fn shortcuts_point_at_their_target() {
        let mut link = folder("link");
        link.shortcut_target_id = Some(FileId::new("target"));
        let sidebar = build_sidebar(vec![link], &[], &HashMap::new());
        assert_eq!(sidebar[0].id, FileId::new("target"));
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
