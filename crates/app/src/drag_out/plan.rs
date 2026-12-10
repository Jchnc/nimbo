//! What a drag out of the window offers: the files and folders picked, with
//! the contents of every folder, named the way they will be saved.

use std::collections::{HashMap, HashSet};

use futures::future::BoxFuture;
use nimbo_core::{FileEntry, FileId};
use nimbo_platform::{DragItem, ItemKind, MAX_PATH_UNITS};

/// MIME type of a Drive shortcut that did not resolve to its target.
const SHORTCUT_MIME: &str = "application/vnd.google-apps.shortcut";

/// Where the bytes of one file of the drag come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub id: FileId,
    pub mime_type: String,
}

/// The entries of a drag, in the order they are told to the drop target.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Planned {
    pub items: Vec<DragItem>,
    /// Parallel to `items`: the source of each file, `None` for folders.
    pub remotes: Vec<Option<Remote>>,
    /// Entries left out because Drive cannot serve them or their path is too
    /// long for the drop target.
    pub skipped: usize,
}

/// Why a drag could not be planned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("the drag carries more than {limit} files")]
    TooMany { limit: usize },
    #[error("{0}")]
    Listing(String),
    #[error("the file list took too long")]
    TimedOut,
    #[error("the drag was dropped before its files were listed")]
    Cancelled,
}

/// Lists the contents of folders.
pub trait Lister: Send + Sync {
    /// The visible children of `folder`.
    fn children<'a>(&'a self, folder: &'a FileId) -> BoxFuture<'a, Result<Vec<FileEntry>, String>>;
}

/// A folder entry waiting to be named and listed.
struct Pending {
    entry: FileEntry,
    /// Path of the folder holding it, empty at the top.
    dir: String,
}

/// Plans a drag of `roots`.
///
/// `name_of` is the name an entry is saved under (`None` when it cannot be
/// saved at all, such as a form). `max_files` bounds the files, counting
/// those inside folders. `cancelled` is polled between folders.
pub async fn plan(
    roots: &[FileEntry],
    lister: &dyn Lister,
    name_of: &(dyn Fn(&FileEntry) -> Option<String> + Sync),
    max_files: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Planned, PlanError> {
    let mut planned = Planned::default();
    let mut used: HashMap<String, HashSet<String>> = HashMap::new();
    let mut listed: HashSet<FileId> = HashSet::new();
    let mut files = 0;
    // Depth first with the stack reversed, so every folder is followed by its
    // contents and siblings keep their order.
    let mut stack: Vec<Pending> = roots
        .iter()
        .rev()
        .map(|entry| Pending {
            entry: entry.clone(),
            dir: String::new(),
        })
        .collect();

    while let Some(Pending { entry, dir }) = stack.pop() {
        if cancelled() {
            return Err(PlanError::Cancelled);
        }
        let Some(name) = name_of(&entry) else {
            planned.skipped += 1;
            continue;
        };
        let name = unique_name(used.entry(dir.clone()).or_default(), &name);
        let path = if dir.is_empty() {
            name
        } else {
            format!("{dir}/{name}")
        };
        if path.encode_utf16().count() > MAX_PATH_UNITS {
            planned.skipped += 1;
            continue;
        }
        let modified_unix = Some(entry.modified_time.as_second());

        if entry.is_folder() {
            // A shortcut to a folder is not followed, and a folder is listed once.
            if entry.is_shortcut() || !listed.insert(entry.id.clone()) {
                planned.skipped += 1;
                continue;
            }
            planned.items.push(DragItem {
                path: path.clone(),
                kind: ItemKind::Folder,
                modified_unix,
            });
            planned.remotes.push(None);
            let children = lister
                .children(&entry.id)
                .await
                .map_err(PlanError::Listing)?;
            stack.extend(children.into_iter().rev().map(|entry| Pending {
                entry,
                dir: path.clone(),
            }));
        } else {
            let Some(remote) = remote_of(&entry) else {
                planned.skipped += 1;
                continue;
            };
            files += 1;
            if files > max_files {
                return Err(PlanError::TooMany { limit: max_files });
            }
            let exported = nimbo_transfer::ContentSource::is_exported(&remote.mime_type);
            planned.items.push(DragItem {
                path,
                // Exports have no size until Drive has produced them.
                kind: ItemKind::File {
                    size: if exported { None } else { entry.size },
                },
                modified_unix,
            });
            planned.remotes.push(Some(remote));
        }
    }
    Ok(planned)
}

/// Where the content of `entry` is fetched from, following a shortcut to its
/// target. `None` for entries Drive has no content for.
fn remote_of(entry: &FileEntry) -> Option<Remote> {
    if entry.mime_type == SHORTCUT_MIME {
        return None;
    }
    Some(Remote {
        id: entry
            .shortcut_target_id
            .clone()
            .unwrap_or_else(|| entry.id.clone()),
        mime_type: entry.mime_type.clone(),
    })
}

/// `name`, or `name (2)`, `name (3)`... when the folder already holds one
/// that differs only by case, which Windows treats as the same file.
fn unique_name(used: &mut HashSet<String>, name: &str) -> String {
    let mut attempt = 0;
    loop {
        let candidate = nimbo_transfer::numbered_name(name, attempt);
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use nimbo_core::FOLDER_MIME;

    use super::*;

    struct Tree(HashMap<String, Vec<FileEntry>>);

    impl Lister for Tree {
        fn children<'a>(
            &'a self,
            folder: &'a FileId,
        ) -> BoxFuture<'a, Result<Vec<FileEntry>, String>> {
            Box::pin(async move {
                self.0
                    .get(folder.as_str())
                    .cloned()
                    .ok_or_else(|| format!("no folder {folder}"))
            })
        }
    }

    fn folder(id: &str, name: &str) -> FileEntry {
        FileEntry::new(id, name, FOLDER_MIME)
    }

    fn file(id: &str, name: &str, size: u64) -> FileEntry {
        let mut entry = FileEntry::new(id, name, "application/octet-stream");
        entry.size = Some(size);
        entry
    }

    fn name_of(entry: &FileEntry) -> Option<String> {
        (!entry.name.contains('!')).then(|| entry.name.clone())
    }

    async fn run(roots: &[FileEntry], tree: &Tree, max: usize) -> Result<Planned, PlanError> {
        plan(roots, tree, &name_of, max, &|| false).await
    }

    fn paths(planned: &Planned) -> Vec<&str> {
        planned
            .items
            .iter()
            .map(|item| item.path.as_str())
            .collect()
    }

    #[tokio::test]
    async fn folders_list_their_contents_after_themselves() {
        let tree = Tree(HashMap::from([
            (
                "d".to_owned(),
                vec![file("a", "a.txt", 3), folder("s", "sub")],
            ),
            ("s".to_owned(), vec![file("b", "b.txt", 5)]),
        ]));
        let roots = [folder("d", "docs"), file("z", "z.txt", 1)];

        let planned = run(&roots, &tree, 10).await.unwrap();

        assert_eq!(
            paths(&planned),
            ["docs", "docs/a.txt", "docs/sub", "docs/sub/b.txt", "z.txt"]
        );
        assert_eq!(planned.items[0].kind, ItemKind::Folder);
        assert_eq!(planned.items[1].kind, ItemKind::File { size: Some(3) });
        assert!(planned.remotes[0].is_none());
        assert_eq!(planned.remotes[3].as_ref().unwrap().id, FileId::new("b"));
        assert_eq!(planned.skipped, 0);
    }

    #[tokio::test]
    async fn siblings_with_the_same_name_are_numbered() {
        let tree = Tree(HashMap::new());
        let roots = [
            file("1", "photo.jpg", 1),
            file("2", "Photo.jpg", 1),
            file("3", "photo.jpg", 1),
        ];

        let planned = run(&roots, &tree, 10).await.unwrap();

        assert_eq!(
            paths(&planned),
            ["photo.jpg", "Photo (1).jpg", "photo (2).jpg"]
        );
    }

    #[tokio::test]
    async fn unsavable_entries_and_long_paths_are_skipped_not_fatal() {
        let tree = Tree(HashMap::new());
        let long = "n".repeat(MAX_PATH_UNITS + 1);
        let roots = [
            file("1", "form!", 1),
            file("2", &long, 1),
            file("3", "ok.txt", 1),
        ];

        let planned = run(&roots, &tree, 10).await.unwrap();

        assert_eq!(paths(&planned), ["ok.txt"]);
        assert_eq!(planned.skipped, 2);
    }

    #[tokio::test]
    async fn native_documents_have_no_size_and_shortcuts_use_their_target() {
        let tree = Tree(HashMap::new());
        let mut doc = FileEntry::new("g", "Plan", "application/vnd.google-apps.document");
        doc.size = Some(99);
        let mut link = file("l", "link.bin", 7);
        link.shortcut_target_id = Some(FileId::new("target"));
        let dead = FileEntry::new("x", "dead", SHORTCUT_MIME);

        let planned = run(&[doc, link, dead], &tree, 10).await.unwrap();

        assert_eq!(planned.items[0].kind, ItemKind::File { size: None });
        assert_eq!(
            planned.remotes[1].as_ref().unwrap().id,
            FileId::new("target")
        );
        assert_eq!(planned.skipped, 1);
    }

    #[tokio::test]
    async fn too_many_files_fail_the_plan() {
        let tree = Tree(HashMap::from([(
            "d".to_owned(),
            vec![file("a", "a", 1), file("b", "b", 1), file("c", "c", 1)],
        )]));

        let error = run(&[folder("d", "d")], &tree, 2).await.unwrap_err();

        assert_eq!(error, PlanError::TooMany { limit: 2 });
    }

    #[tokio::test]
    async fn a_failed_listing_fails_the_plan() {
        let tree = Tree(HashMap::new());
        let error = run(&[folder("d", "d")], &tree, 2).await.unwrap_err();
        assert!(matches!(error, PlanError::Listing(_)));
    }

    #[tokio::test]
    async fn cancelling_stops_the_walk() {
        let tree = Tree(HashMap::new());
        let error = plan(&[file("a", "a", 1)], &tree, &name_of, 5, &|| true)
            .await
            .unwrap_err();
        assert_eq!(error, PlanError::Cancelled);
    }
}
