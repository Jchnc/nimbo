//! What the path bar understands: typed paths such as `Mi unidad/Docs/2026`
//! and Drive links, resolved against the cache without touching the UI.
//!
//! Everything here is blocking and meant for [`CacheDb::call`](nimbo_cache::CacheDb::call).

use nimbo_cache::{CacheDb, ListOptions};
use nimbo_core::{
    DriveLink, FileEntry, FileFilter, FileId, SortDirection, SortKey, SortOrder, View,
};

use crate::navigation::open_target;

/// Separates the folders of a typed path.
pub const SEPARATOR: char = '/';

/// The names the user can type for the places that are not plain folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathLabels {
    /// My Drive, as the interface calls it.
    pub root: String,
    /// The other views by their titles, such as "Papelera".
    pub views: Vec<(String, View)>,
}

/// Where a path or link leads: a view and, for links to files, the entry to
/// highlight in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub view: View,
    pub select: Option<FileId>,
}

impl Destination {
    fn view(view: View) -> Self {
        Self { view, select: None }
    }
}

/// Why a typed path could not be followed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LocateError {
    #[error("nothing was typed")]
    Empty,
    #[error("no folder is named {0:?} there")]
    NotFound(String),
    #[error("paths inside shared drives cannot be typed")]
    SharedDrive,
    #[error("the link points at something that is not in this Drive")]
    UnknownLink,
    #[error("Drive could not be reached")]
    Offline,
    #[error("{0}")]
    Failed(String),
}

impl From<nimbo_cache::CacheError> for LocateError {
    fn from(error: nimbo_cache::CacheError) -> Self {
        Self::Failed(error.to_string())
    }
}

/// A folder the path bar proposes while typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub name: String,
    /// The whole input with this folder in place, ready to continue typing
    /// inside it.
    pub completion: String,
}

/// The folders of `text`: split at separators, trimmed, without empty parts.
pub fn segments(text: &str) -> Vec<&str> {
    text.split(SEPARATOR)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Where a path starts and the folders after that.
enum Anchor<'a> {
    /// Under My Drive; `named` when the path spelled the root out.
    Root {
        rest: Vec<&'a str>,
        named: bool,
    },
    View(View, Vec<&'a str>),
}

fn anchor<'a>(labels: &PathLabels, parts: Vec<&'a str>) -> Anchor<'a> {
    let Some((first, rest)) = parts.split_first() else {
        return Anchor::Root {
            rest: Vec::new(),
            named: false,
        };
    };
    if same_name(first, &labels.root) {
        return Anchor::Root {
            rest: rest.to_vec(),
            named: true,
        };
    }
    let view = labels
        .views
        .iter()
        .find(|(label, _)| same_name(first, label))
        .map(|(_, view)| view.clone());
    match view {
        Some(view) => Anchor::View(view, rest.to_vec()),
        None => Anchor::Root {
            rest: parts,
            named: false,
        },
    }
}

fn by_name() -> ListOptions {
    ListOptions {
        filter: FileFilter::Folders,
        sort: SortOrder::new(SortKey::Name, SortDirection::Ascending),
        ..ListOptions::default()
    }
}

fn subfolders(db: &CacheDb, view: &View) -> nimbo_cache::Result<Vec<FileEntry>> {
    db.list(view, &by_name())
}

/// The folder named `name` among `folders`, ignoring case; an exact match wins
/// over one that only differs in case.
fn pick<'a>(folders: &'a [FileEntry], name: &str) -> Option<&'a FileEntry> {
    folders
        .iter()
        .find(|folder| folder.name == name)
        .or_else(|| folders.iter().find(|folder| same_name(&folder.name, name)))
}

/// Follows `names` down from My Drive. Returns the view reached and the
/// folders' real names, which can differ from what was typed in case.
fn walk(db: &CacheDb, names: &[&str]) -> Result<(View, Vec<String>), LocateError> {
    let mut view = View::MyDriveRoot;
    let mut found = Vec::with_capacity(names.len());
    for name in names {
        let folders = subfolders(db, &view)?;
        let folder =
            pick(&folders, name).ok_or_else(|| LocateError::NotFound((*name).to_owned()))?;
        view = View::Folder(open_target(folder));
        found.push(folder.name.clone());
    }
    Ok((view, found))
}

/// Follows the path in `text`.
///
/// A path starts at My Drive, spelled out (`Mi unidad/Docs`) or not
/// (`Docs`), or at the title of another view (`Papelera`). Names are matched
/// ignoring case.
pub fn resolve_path(
    db: &CacheDb,
    labels: &PathLabels,
    text: &str,
) -> Result<Destination, LocateError> {
    let parts = segments(text);
    if parts.is_empty() {
        return if text.contains(SEPARATOR) {
            Ok(Destination::view(View::MyDriveRoot))
        } else {
            Err(LocateError::Empty)
        };
    }
    match anchor(labels, parts) {
        Anchor::Root { rest, .. } => walk(db, &rest).map(|(view, _)| Destination::view(view)),
        Anchor::View(view, rest) if rest.is_empty() => Ok(Destination::view(view)),
        Anchor::View(View::SharedDrives, _) => Err(LocateError::SharedDrive),
        Anchor::View(_, rest) => Err(LocateError::NotFound(rest[0].to_owned())),
    }
}

/// The folders that can follow what has been typed, for the dropdown.
///
/// The last part of `text` is a prefix of the next folder's name unless the
/// text ends with a separator. Folders starting with it come first, then the
/// ones that merely contain it. Anything that cannot be resolved suggests
/// nothing.
pub fn suggest(
    db: &CacheDb,
    labels: &PathLabels,
    text: &str,
    limit: usize,
) -> Result<Vec<Suggestion>, LocateError> {
    let mut parts = segments(text);
    let prefix = if text.ends_with(SEPARATOR) {
        ""
    } else {
        parts.pop().unwrap_or_default()
    };
    let (view, named, parents) = match anchor(labels, parts) {
        Anchor::Root { rest, named } => match walk(db, &rest) {
            Ok((view, parents)) => (view, named, parents),
            Err(LocateError::NotFound(_) | LocateError::Empty) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        },
        Anchor::View(..) => return Ok(Vec::new()),
    };
    let join = |tail: &str| {
        let mut names: Vec<&str> = Vec::new();
        if named {
            names.push(&labels.root);
        }
        names.extend(parents.iter().map(String::as_str));
        names.push(tail);
        let mut completion = names.join(&SEPARATOR.to_string());
        completion.push(SEPARATOR);
        completion
    };

    let needle = prefix.to_lowercase();
    let mut starting = Vec::new();
    let mut containing = Vec::new();
    for folder in subfolders(db, &view)? {
        let name = folder.name.to_lowercase();
        if name.starts_with(&needle) {
            starting.push(folder.name);
        } else if name.contains(&needle) {
            containing.push(folder.name);
        }
    }
    let mut suggestions: Vec<Suggestion> = starting
        .into_iter()
        .chain(containing)
        .take(limit)
        .map(|name| Suggestion {
            completion: join(&name),
            name,
        })
        .collect();
    // Offer My Drive itself at the start of a path that has not named it yet.
    let at_start = !named && parents.is_empty() && !text.ends_with(SEPARATOR);
    if at_start
        && !needle.is_empty()
        && labels.root.to_lowercase().starts_with(&needle)
        && suggestions.len() < limit
    {
        suggestions.insert(
            0,
            Suggestion {
                name: labels.root.clone(),
                completion: format!("{}{SEPARATOR}", labels.root),
            },
        );
    }
    Ok(suggestions)
}

/// Where `link` leads according to the cache, or `None` when the cache does
/// not know the item and Drive has to be asked.
pub fn resolve_link(db: &CacheDb, link: &DriveLink) -> nimbo_cache::Result<Option<Destination>> {
    let id = match link {
        DriveLink::View(view) => return Ok(Some(Destination::view(view.clone()))),
        DriveLink::Folder(id) | DriveLink::File(id) | DriveLink::Item(id) => id,
    };
    match db.get(id)? {
        Some(entry) => destination_of(db, &entry).map(Some),
        None => Ok(None),
    }
}

/// A folder opens; anything else shows its parent with the entry selected.
pub fn destination_of(db: &CacheDb, entry: &FileEntry) -> nimbo_cache::Result<Destination> {
    let root = db.root_id()?;
    let place = |id: &FileId| {
        if root.as_ref() == Some(id) {
            View::MyDriveRoot
        } else {
            View::Folder(id.clone())
        }
    };
    if entry.is_folder() {
        return Ok(Destination::view(place(&open_target(entry))));
    }
    Ok(Destination {
        view: entry.parent_id.as_ref().map_or(View::MyDriveRoot, place),
        select: Some(entry.id.clone()),
    })
}

#[cfg(test)]
mod tests {
    use nimbo_core::FOLDER_MIME;

    use super::*;

    fn labels() -> PathLabels {
        PathLabels {
            root: "Mi unidad".into(),
            views: vec![
                ("Papelera".into(), View::Trash),
                ("Unidades compartidas".into(), View::SharedDrives),
            ],
        }
    }

    fn folder(id: &str, name: &str, parent: &str) -> FileEntry {
        let mut entry = FileEntry::new(id, name, FOLDER_MIME);
        entry.parent_id = Some(FileId::new(parent));
        entry
    }

    /// Mi unidad / Storage Backup / Aucto, Mi unidad / Fotos / Año 2026.
    fn drive() -> (tempfile::TempDir, CacheDb) {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = CacheDb::open(&dir.path().join("cache.db")).expect("cache");
        db.set_state(nimbo_cache::state_keys::ROOT_ID, "root")
            .expect("root id");
        let mut file = FileEntry::new("f1", "notes.txt", "text/plain");
        file.parent_id = Some(FileId::new("backup"));
        db.upsert_files(&[
            folder("backup", "Storage Backup", "root"),
            folder("aucto", "Aucto", "backup"),
            folder("archive", "Archive", "backup"),
            folder("photos", "Fotos", "root"),
            folder("year", "Año 2026", "photos"),
            file,
        ])
        .expect("files");
        (dir, db)
    }

    #[test]
    fn segments_ignore_blanks_and_surrounding_spaces() {
        assert_eq!(
            segments(" /Mi unidad/ Docs //2026/ "),
            ["Mi unidad", "Docs", "2026"]
        );
        assert!(segments("  / ").is_empty());
    }

    #[test]
    fn resolves_a_full_path_ignoring_case() {
        let (_dir, db) = drive();
        let found = resolve_path(&db, &labels(), "mi UNIDAD/storage backup/AUCTO").expect("path");
        assert_eq!(found.view, View::Folder(FileId::new("aucto")));
        assert_eq!(found.select, None);
    }

    #[test]
    fn the_root_name_is_optional() {
        let (_dir, db) = drive();
        let found = resolve_path(&db, &labels(), "Storage Backup/Aucto/").expect("path");
        assert_eq!(found.view, View::Folder(FileId::new("aucto")));
    }

    #[test]
    fn the_root_alone_is_my_drive() {
        let (_dir, db) = drive();
        for text in ["Mi unidad", "mi unidad/", "/"] {
            assert_eq!(
                resolve_path(&db, &labels(), text).expect("root").view,
                View::MyDriveRoot,
                "{text:?}"
            );
        }
    }

    #[test]
    fn accented_names_match_without_regard_to_case() {
        let (_dir, db) = drive();
        let found = resolve_path(&db, &labels(), "fotos/AÑO 2026").expect("path");
        assert_eq!(found.view, View::Folder(FileId::new("year")));
    }

    #[test]
    fn a_missing_folder_is_named_in_the_error() {
        let (_dir, db) = drive();
        assert_eq!(
            resolve_path(&db, &labels(), "Mi unidad/Storage Backup/Nope/Deeper"),
            Err(LocateError::NotFound("Nope".into()))
        );
    }

    #[test]
    fn files_are_not_folders() {
        let (_dir, db) = drive();
        assert_eq!(
            resolve_path(&db, &labels(), "Storage Backup/notes.txt"),
            Err(LocateError::NotFound("notes.txt".into()))
        );
    }

    #[test]
    fn blank_text_is_an_error() {
        let (_dir, db) = drive();
        assert_eq!(resolve_path(&db, &labels(), "  "), Err(LocateError::Empty));
    }

    #[test]
    fn view_titles_lead_to_their_views() {
        let (_dir, db) = drive();
        assert_eq!(
            resolve_path(&db, &labels(), "papelera").expect("view").view,
            View::Trash
        );
        assert_eq!(
            resolve_path(&db, &labels(), "Unidades compartidas/Equipo"),
            Err(LocateError::SharedDrive)
        );
        assert_eq!(
            resolve_path(&db, &labels(), "Papelera/Algo"),
            Err(LocateError::NotFound("Algo".into()))
        );
    }

    fn names(suggestions: &[Suggestion]) -> Vec<&str> {
        suggestions.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn suggests_folders_by_prefix_then_by_substring() {
        let (_dir, db) = drive();
        let found = suggest(&db, &labels(), "Mi unidad/Storage Backup/a", 10).expect("suggest");
        assert_eq!(names(&found), ["Archive", "Aucto"]);
        let found = suggest(&db, &labels(), "Mi unidad/Storage Backup/ct", 10).expect("suggest");
        assert_eq!(names(&found), ["Aucto"]);
        assert_eq!(
            found[0].completion, "Mi unidad/Storage Backup/Aucto/",
            "the completion uses the real spelling and ends inside the folder"
        );
    }

    #[test]
    fn a_trailing_separator_lists_everything_inside() {
        let (_dir, db) = drive();
        let found = suggest(&db, &labels(), "mi unidad/", 10).expect("suggest");
        assert_eq!(names(&found), ["Fotos", "Storage Backup"]);
        assert_eq!(found[0].completion, "Mi unidad/Fotos/");
    }

    #[test]
    fn suggestions_keep_the_style_of_the_typed_path() {
        let (_dir, db) = drive();
        let found = suggest(&db, &labels(), "Storage Backup/", 10).expect("suggest");
        assert_eq!(found[0].completion, "Storage Backup/Archive/");
    }

    #[test]
    fn the_start_of_a_path_offers_my_drive_too() {
        let (_dir, db) = drive();
        let found = suggest(&db, &labels(), "mi", 10).expect("suggest");
        assert_eq!(found[0].name, "Mi unidad");
        assert_eq!(found[0].completion, "Mi unidad/");
    }

    #[test]
    fn suggestions_are_limited() {
        let (_dir, db) = drive();
        assert_eq!(
            suggest(&db, &labels(), "Mi unidad/", 1)
                .expect("suggest")
                .len(),
            1
        );
    }

    #[test]
    fn nothing_is_suggested_below_a_missing_folder() {
        let (_dir, db) = drive();
        assert!(
            suggest(&db, &labels(), "Mi unidad/Nope/", 10)
                .expect("suggest")
                .is_empty()
        );
    }

    #[test]
    fn a_folder_link_opens_the_folder() {
        let (_dir, db) = drive();
        let link = DriveLink::Folder(FileId::new("aucto"));
        assert_eq!(
            resolve_link(&db, &link).expect("link"),
            Some(Destination::view(View::Folder(FileId::new("aucto"))))
        );
    }

    #[test]
    fn a_file_link_opens_the_parent_with_the_file_selected() {
        let (_dir, db) = drive();
        let link = DriveLink::File(FileId::new("f1"));
        assert_eq!(
            resolve_link(&db, &link).expect("link"),
            Some(Destination {
                view: View::Folder(FileId::new("backup")),
                select: Some(FileId::new("f1")),
            })
        );
    }

    #[test]
    fn an_ambiguous_link_follows_what_the_item_turns_out_to_be() {
        let (_dir, db) = drive();
        let as_folder = resolve_link(&db, &DriveLink::Item(FileId::new("year"))).expect("link");
        assert_eq!(
            as_folder.map(|d| d.view),
            Some(View::Folder(FileId::new("year")))
        );
        let as_file = resolve_link(&db, &DriveLink::Item(FileId::new("f1"))).expect("link");
        assert_eq!(as_file.and_then(|d| d.select), Some(FileId::new("f1")));
    }

    #[test]
    fn links_to_the_root_and_to_places_open_those_views() {
        let (_dir, db) = drive();
        let mut file = FileEntry::new("root", "Mi unidad", FOLDER_MIME);
        file.parent_id = None;
        db.upsert_files(&[file]).expect("root entry");
        assert_eq!(
            resolve_link(&db, &DriveLink::Folder(FileId::new("root")))
                .expect("link")
                .map(|d| d.view),
            Some(View::MyDriveRoot)
        );
        assert_eq!(
            resolve_link(&db, &DriveLink::View(View::Trash))
                .expect("link")
                .map(|d| d.view),
            Some(View::Trash)
        );
    }

    #[test]
    fn unknown_ids_are_left_for_drive_to_answer() {
        let (_dir, db) = drive();
        let link = DriveLink::File(FileId::new("elsewhere"));
        assert_eq!(resolve_link(&db, &link).expect("link"), None);
    }
}
