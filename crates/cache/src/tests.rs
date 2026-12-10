//! Behavioural tests of the cache: writes, views, sorting, filters, search.

use std::time::Instant;

use nimbo_core::{
    FileEntry, FileFilter, FileId, FileKind, SortDirection, SortKey, SortOrder, View,
};
use nimbo_drive_api::ChangeSet;
use nimbo_drive_api::model::{Change, ChangeType, DriveFile};

use crate::testutil::{file, folder, names, open_temp, secs};
use crate::{CacheDb, ListOptions};

fn id(value: &str) -> FileId {
    FileId::new(value)
}

fn opts(sort: SortOrder) -> ListOptions {
    ListOptions {
        sort,
        ..ListOptions::default()
    }
}

fn by_name() -> SortOrder {
    SortOrder::new(SortKey::Name, SortDirection::Ascending)
}

/// A small tree:
///
/// ```text
/// root
/// ├── Docs/            (d)
/// │   └── Specs/       (s)
/// │       └── plan.pdf (p)
/// ├── Photos/          (ph)
/// ├── notes.txt
/// └── clip.mp4
/// ```
fn seeded() -> (tempfile::TempDir, CacheDb) {
    let (dir, db) = open_temp();
    db.set_state("root_id", "root").unwrap();
    let mut notes = file("n", "notes.txt", Some("root"), 10, 100);
    notes.mime_type = "text/plain".into();
    notes.kind = FileKind::Doc;
    let mut clip = file("c", "clip.mp4", Some("root"), 5_000, 300);
    clip.kind = FileKind::Video;
    let mut plan = file("p", "plan.pdf", Some("s"), 70, 50);
    plan.kind = FileKind::Doc;
    db.upsert_files(&[
        folder("d", "Docs", Some("root")),
        folder("s", "Specs", Some("d")),
        folder("ph", "Photos", Some("root")),
        notes,
        clip,
        plan,
    ])
    .unwrap();
    (dir, db)
}

#[test]
fn upsert_replaces_and_round_trips_every_field() {
    let (_dir, db) = open_temp();
    let mut entry = file("1", "a.png", Some("p"), 42, 1_000);
    entry.kind = FileKind::Image;
    entry.md5 = Some("abc".into());
    entry.viewed_by_me_time = Some(secs(2_000));
    entry.owner_name = Some("Ada".into());
    entry.owner_email = Some("ada@example.com".into());
    entry.starred = true;
    entry.shared = true;
    entry.owned_by_me = true;
    entry.thumbnail_link = Some("https://t".into());
    entry.web_view_link = Some("https://w".into());
    db.upsert_files(std::slice::from_ref(&entry)).unwrap();
    assert_eq!(db.get(&id("1")).unwrap(), Some(entry.clone()));

    entry.name = "b.png".into();
    db.upsert_files(&[entry]).unwrap();
    assert_eq!(db.file_count().unwrap(), 1);
    assert_eq!(db.get(&id("1")).unwrap().unwrap().name, "b.png");
    assert_eq!(db.get(&id("missing")).unwrap(), None);
}

#[test]
fn folder_view_hides_trashed_and_my_drive_uses_the_stored_root() {
    let (_dir, db) = seeded();
    db.set_trashed(&id("n"), true).unwrap();
    let root = db.list(&View::MyDriveRoot, &opts(by_name())).unwrap();
    assert_eq!(names(&root), ["Docs", "Photos", "clip.mp4"]);
    let docs = db
        .list(&View::Folder(id("d")), &ListOptions::default())
        .unwrap();
    assert_eq!(names(&docs), ["Specs"]);
}

#[test]
fn my_drive_is_empty_until_the_root_is_known() {
    let (_dir, db) = open_temp();
    db.upsert_files(&[file("1", "a", Some("root"), 1, 1)])
        .unwrap();
    assert!(
        db.list(&View::MyDriveRoot, &ListOptions::default())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn trashed_folder_can_still_be_opened() {
    let (_dir, db) = seeded();
    db.set_trashed(&id("s"), true).unwrap();
    db.set_trashed(&id("p"), true).unwrap();
    let inside = db
        .list(&View::Folder(id("s")), &ListOptions::default())
        .unwrap();
    assert_eq!(names(&inside), ["plan.pdf"]);
    assert_eq!(db.child_count(&id("s")).unwrap(), 1);
}

#[test]
fn trash_view_lists_only_top_level_trashed_items() {
    let (_dir, db) = seeded();
    db.set_trashed(&id("d"), true).unwrap();
    db.set_trashed(&id("s"), true).unwrap();
    db.set_trashed(&id("n"), true).unwrap();
    let trash = db.list(&View::Trash, &opts(by_name())).unwrap();
    assert_eq!(names(&trash), ["Docs", "notes.txt"]);
}

#[test]
fn recent_applies_the_limit_to_the_most_recently_viewed() {
    let (_dir, db) = open_temp();
    let mut rows = Vec::new();
    for n in 0..5 {
        let mut entry = file(&format!("{n}"), &format!("f{n}"), Some("root"), 1, 1);
        entry.viewed_by_me_time = Some(secs(100 + n));
        rows.push(entry);
    }
    rows.push(file("never", "never-viewed", Some("root"), 1, 1));
    db.upsert_files(&rows).unwrap();

    let options = ListOptions {
        recent_limit: 3,
        sort: by_name(),
        ..ListOptions::default()
    };
    let recent = db.list(&View::Recent, &options).unwrap();
    assert_eq!(names(&recent), ["f2", "f3", "f4"]);
}

#[test]
fn starred_and_shared_with_me_views() {
    let (_dir, db) = seeded();
    db.set_starred(&id("c"), true).unwrap();
    db.set_starred(&id("n"), true).unwrap();
    db.set_trashed(&id("n"), true).unwrap();
    assert_eq!(
        names(&db.list(&View::Starred, &ListOptions::default()).unwrap()),
        ["clip.mp4"]
    );

    let mut theirs = file("t", "theirs", Some("x"), 1, 1);
    theirs.shared = true;
    let mut mine = file("m", "mine-shared", Some("x"), 1, 1);
    mine.shared = true;
    mine.owned_by_me = true;
    db.upsert_files(&[theirs, mine, file("u", "unshared", Some("x"), 1, 1)])
        .unwrap();
    assert_eq!(
        names(
            &db.list(&View::SharedWithMe, &ListOptions::default())
                .unwrap()
        ),
        ["theirs"]
    );
}

#[test]
fn shared_drives_are_not_cached() {
    let (_dir, db) = seeded();
    assert!(
        db.list(&View::SharedDrives, &ListOptions::default())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn folders_come_first_under_every_sort() {
    let (_dir, db) = seeded();
    for key in [
        SortKey::Name,
        SortKey::Modified,
        SortKey::Size,
        SortKey::Kind,
    ] {
        for direction in [SortDirection::Ascending, SortDirection::Descending] {
            let sorted = db
                .list(&View::MyDriveRoot, &opts(SortOrder::new(key, direction)))
                .unwrap();
            let folders = sorted.iter().take_while(|e| e.is_folder()).count();
            assert_eq!(folders, 2, "{key:?} {direction:?}");
            assert!(sorted[folders..].iter().all(|e| !e.is_folder()));
        }
    }
}

#[test]
fn sort_orders_match_the_shared_comparison() {
    let (_dir, db) = seeded();
    let list = |key, direction| {
        names(
            &db.list(&View::MyDriveRoot, &opts(SortOrder::new(key, direction)))
                .unwrap(),
        )
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        list(SortKey::Modified, SortDirection::Descending),
        ["Docs", "Photos", "clip.mp4", "notes.txt"]
            .map(String::from)
            .to_vec()
    );
    assert_eq!(
        list(SortKey::Size, SortDirection::Ascending),
        ["Docs", "Photos", "notes.txt", "clip.mp4"]
            .map(String::from)
            .to_vec()
    );
}

#[test]
fn filter_and_counts_follow_the_current_folder() {
    let (_dir, db) = seeded();
    let view = View::MyDriveRoot;
    let videos = ListOptions {
        filter: FileFilter::Videos,
        ..ListOptions::default()
    };
    assert_eq!(names(&db.list(&view, &videos).unwrap()), ["clip.mp4"]);

    let counts = db.filter_counts(&view, &ListOptions::default()).unwrap();
    assert_eq!(counts[&FileFilter::All], 4);
    assert_eq!(counts[&FileFilter::Folders], 2);
    assert_eq!(counts[&FileFilter::Videos], 1);
    assert_eq!(counts[&FileFilter::Documents], 1);
    assert_eq!(counts[&FileFilter::Images], 0);

    let searched = ListOptions {
        search: Some("PHOTO".into()),
        // Ignored by `filter_counts`.
        filter: FileFilter::Videos,
        ..ListOptions::default()
    };
    let counts = db.filter_counts(&view, &searched).unwrap();
    assert_eq!(counts[&FileFilter::All], 1);
    assert_eq!(counts[&FileFilter::Folders], 1);
    assert_eq!(counts[&FileFilter::Videos], 0);
}

#[test]
fn counts_respect_the_recent_limit() {
    let (_dir, db) = open_temp();
    let rows: Vec<_> = (0..10)
        .map(|n| {
            let mut entry = file(&format!("{n}"), &format!("f{n}"), Some("r"), 1, 1);
            entry.viewed_by_me_time = Some(secs(n));
            entry
        })
        .collect();
    db.upsert_files(&rows).unwrap();
    let options = ListOptions {
        recent_limit: 4,
        ..ListOptions::default()
    };
    assert_eq!(
        db.filter_counts(&View::Recent, &options).unwrap()[&FileFilter::All],
        4
    );
}

#[test]
fn search_is_case_insensitive_substring_with_literal_wildcards() {
    let (_dir, db) = open_temp();
    db.upsert_files(&[
        file("1", "100% real.txt", Some("r"), 1, 1),
        file("2", "100 percent.txt", Some("r"), 1, 1),
        file("3", "a_b.txt", Some("r"), 1, 1),
        file("4", "axb.txt", Some("r"), 1, 1),
        file("5", "Canción.MP3", Some("r"), 1, 1),
        file("6", r"back\slash", Some("r"), 1, 1),
    ])
    .unwrap();
    let find = |text: &str| {
        let options = ListOptions {
            search: Some(text.into()),
            sort: by_name(),
            ..ListOptions::default()
        };
        names(&db.list(&View::Folder(id("r")), &options).unwrap())
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(find("%"), ["100% real.txt"]);
    assert_eq!(find("_"), ["a_b.txt"]);
    assert_eq!(find("a_b"), ["a_b.txt"]);
    assert_eq!(find("REAL"), ["100% real.txt"]);
    assert_eq!(find("canción"), ["Canción.MP3"]);
    assert_eq!(find(r"\"), [r"back\slash"]);
    assert_eq!(find("   ").len(), 6, "blank search matches everything");
}

#[test]
fn search_all_spans_folders_and_skips_trash() {
    let (_dir, db) = seeded();
    let hits = db.search_all("p", FileFilter::All, by_name()).unwrap();
    assert_eq!(names(&hits), ["Photos", "Specs", "clip.mp4", "plan.pdf"]);
    db.set_trashed(&id("p"), true).unwrap();
    let hits = db.search_all("plan", FileFilter::All, by_name()).unwrap();
    assert!(hits.is_empty());
    assert!(
        db.search_all("  ", FileFilter::All, by_name())
            .unwrap()
            .is_empty()
    );
    let docs = db.search_all("s", FileFilter::Folders, by_name()).unwrap();
    assert_eq!(names(&docs), ["Docs", "Photos", "Specs"]);
}

#[test]
fn ancestors_run_outermost_first_and_exclude_the_root() {
    let (_dir, db) = seeded();
    let chain = db.ancestors(&id("p")).unwrap();
    assert_eq!(names(&chain), ["Docs", "Specs"]);
    assert!(db.ancestors(&id("d")).unwrap().is_empty());
    assert!(db.ancestors(&id("missing")).unwrap().is_empty());
}

#[test]
fn ancestors_stop_at_an_uncached_parent_and_survive_cycles() {
    let (_dir, db) = open_temp();
    db.upsert_files(&[
        folder("a", "A", Some("gone")),
        file("f", "f", Some("a"), 1, 1),
        folder("x", "X", Some("y")),
        folder("y", "Y", Some("x")),
    ])
    .unwrap();
    assert_eq!(names(&db.ancestors(&id("f")).unwrap()), ["A"]);
    assert_eq!(db.ancestors(&id("x")).unwrap().len(), 512);
}

#[test]
fn root_folders_and_child_counts() {
    let (_dir, db) = seeded();
    assert_eq!(names(&db.root_folders().unwrap()), ["Docs", "Photos"]);
    assert_eq!(db.child_count(&id("root")).unwrap(), 4);
    assert_eq!(db.child_count(&id("ph")).unwrap(), 0);
}

#[test]
fn folder_rows_list_every_live_folder() {
    let (_dir, db) = seeded();
    let mut rows = db.folder_rows().unwrap();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Docs", "Photos", "Specs"]);
    let specs = rows.iter().find(|row| row.name == "Specs").unwrap();
    assert_eq!(specs.parent_id, Some(id("d")));
    db.set_trashed(&id("ph"), true).unwrap();
    assert_eq!(db.folder_rows().unwrap().len(), 2);
}

#[test]
fn shortcuts_present_their_cached_target() {
    let (_dir, db) = open_temp();
    let mut target = file("t", "movie.mkv", Some("far"), 9_000, 5);
    target.mime_type = "video/x-matroska".into();
    target.kind = FileKind::Video;
    target.md5 = Some("md5".into());
    target.web_view_link = Some("https://target".into());
    let mut link = FileEntry::new("l", "Link to movie", "application/vnd.google-apps.shortcut");
    link.parent_id = Some(id("r"));
    link.shortcut_target_id = Some(id("t"));
    link.shortcut_target_mime = Some("video/x-matroska".into());
    link.modified_time = secs(7);
    db.upsert_files(&[target, link.clone()]).unwrap();

    let listed = db
        .list(&View::Folder(id("r")), &ListOptions::default())
        .unwrap();
    let shown = &listed[0];
    assert_eq!(shown.id.as_str(), "l");
    assert_eq!(shown.name, "Link to movie");
    assert_eq!(shown.kind, FileKind::Video);
    assert_eq!(shown.mime_type, "video/x-matroska");
    assert_eq!(shown.size, Some(9_000));
    assert_eq!(shown.md5.as_deref(), Some("md5"));
    assert_eq!(shown.web_view_link.as_deref(), Some("https://target"));
    assert_eq!(shown.modified_time, secs(7));
    assert!(shown.is_shortcut());

    let videos = ListOptions {
        filter: FileFilter::Videos,
        ..ListOptions::default()
    };
    assert_eq!(db.list(&View::Folder(id("r")), &videos).unwrap().len(), 1);
}

#[test]
fn shortcut_to_an_uncached_folder_still_sorts_as_a_folder() {
    let (_dir, db) = open_temp();
    let mut link = FileEntry::new("l", "Shortcut", "application/vnd.google-apps.shortcut");
    link.parent_id = Some(id("r"));
    link.shortcut_target_id = Some(id("elsewhere"));
    link.shortcut_target_mime = Some(nimbo_core::FOLDER_MIME.into());
    db.upsert_files(&[link, file("f", "AAA", Some("r"), 1, 1)])
        .unwrap();
    let listed = db.list(&View::Folder(id("r")), &opts(by_name())).unwrap();
    assert_eq!(names(&listed), ["Shortcut", "AAA"]);
    assert!(listed[0].is_folder());
}

#[test]
fn optimistic_updates_return_the_previous_row_for_reverting() {
    let (_dir, db) = seeded();
    let before = db.get(&id("n")).unwrap().unwrap();

    let previous = db.rename_file(&id("n"), "notes.mp4").unwrap().unwrap();
    assert_eq!(previous, before);
    let renamed = db.get(&id("n")).unwrap().unwrap();
    assert_eq!(renamed.name, "notes.mp4");
    assert_eq!(renamed.kind, FileKind::Video, "extension drives the kind");

    db.move_file(&id("n"), &id("ph")).unwrap().unwrap();
    assert_eq!(
        names(
            &db.list(&View::Folder(id("ph")), &ListOptions::default())
                .unwrap()
        ),
        ["notes.mp4"]
    );

    db.upsert_files(&[previous]).unwrap();
    assert_eq!(db.get(&id("n")).unwrap().unwrap(), before);
    assert_eq!(db.set_starred(&id("ghost"), true).unwrap(), None);
}

#[test]
fn deleting_a_folder_removes_its_descendants() {
    let (_dir, db) = seeded();
    assert_eq!(db.delete_file(&id("d")).unwrap(), 3);
    assert!(db.get(&id("p")).unwrap().is_none());
    assert_eq!(db.file_count().unwrap(), 3);
    assert_eq!(db.delete_file(&id("d")).unwrap(), 0);
}

fn drive_file(id: &str, name: &str, parent: &str) -> DriveFile {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": name, "mimeType": "text/plain", "parents": [parent],
        "modifiedTime": "2024-01-01T00:00:00Z"
    }))
    .unwrap()
}

fn change(file: DriveFile) -> Change {
    Change {
        change_type: Some(ChangeType::File),
        removed: false,
        file_id: Some(file.id.clone()),
        drive_id: None,
        time: None,
        file: Some(file),
    }
}

fn removal(id: &str) -> Change {
    Change {
        change_type: Some(ChangeType::File),
        removed: true,
        file_id: Some(FileId::new(id)),
        drive_id: None,
        time: None,
        file: None,
    }
}

#[test]
fn changes_remove_move_trash_and_store_the_token() {
    let (_dir, db) = seeded();
    let mut trashed = drive_file("c", "clip.mp4", "root");
    trashed.trashed = true;
    let set = ChangeSet {
        changes: vec![
            removal("p"),
            change(drive_file("n", "notes.txt", "ph")),
            change(trashed),
            change(drive_file("new", "new.txt", "root")),
            Change {
                change_type: Some(ChangeType::Drive),
                removed: true,
                file_id: None,
                drive_id: None,
                time: None,
                file: None,
            },
        ],
        new_start_page_token: "next".into(),
    };
    let applied = db.apply_changes(&set).unwrap();

    assert_eq!(applied.upserted, 3);
    assert_eq!(applied.removed, 1);
    let touched: Vec<_> = applied.touched_folders.iter().map(FileId::as_str).collect();
    assert_eq!(touched, ["ph", "root", "s"]);

    assert!(db.get(&id("p")).unwrap().is_none());
    let root = db.list(&View::MyDriveRoot, &opts(by_name())).unwrap();
    assert_eq!(names(&root), ["Docs", "Photos", "new.txt"]);
    let photos = db
        .list(&View::Folder(id("ph")), &ListOptions::default())
        .unwrap();
    assert_eq!(names(&photos), ["notes.txt"]);
    assert_eq!(
        names(&db.list(&View::Trash, &ListOptions::default()).unwrap()),
        ["clip.mp4"]
    );
    assert_eq!(db.start_page_token().unwrap().as_deref(), Some("next"));
    assert!(db.last_sync_at().unwrap().is_some());
}

#[test]
fn a_change_without_metadata_deletes_the_file() {
    let (_dir, db) = seeded();
    let mut orphan = removal("n");
    orphan.removed = false;
    let set = ChangeSet {
        changes: vec![orphan],
        new_start_page_token: "t".into(),
    };
    let applied = db.apply_changes(&set).unwrap();
    assert_eq!(applied.removed, 1);
    assert!(db.get(&id("n")).unwrap().is_none());
}

/// 50 000 siblings must list well under the UI's frame budget.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "timing is only meaningful in release builds"
)]
fn listing_a_huge_folder_is_fast() {
    let (_dir, db) = open_temp();
    let rows: Vec<_> = (0..50_000)
        .map(|n| {
            let mut entry = file(
                &format!("id{n}"),
                &format!("file {n}.bin"),
                Some("big"),
                n,
                i64::try_from(n).unwrap(),
            );
            if n % 50 == 0 {
                entry.kind = FileKind::Image;
            }
            entry
        })
        .collect();
    db.upsert_files(&rows).unwrap();

    let view = View::Folder(id("big"));
    for sort in [
        SortOrder::default(),
        SortOrder::new(SortKey::Name, SortDirection::Ascending),
    ] {
        let started = Instant::now();
        let listed = db.list(&view, &opts(sort)).unwrap();
        let elapsed = started.elapsed();
        assert_eq!(listed.len(), 50_000);
        assert!(elapsed.as_millis() < 200, "{sort:?} took {elapsed:?}");
    }
    let started = Instant::now();
    let counts = db.filter_counts(&view, &ListOptions::default()).unwrap();
    assert_eq!(counts[&FileFilter::Images], 1_000);
    assert!(started.elapsed().as_millis() < 200);
}

#[test]
fn storage_by_kind_sums_owned_untrashed_files() {
    let (_dir, db) = open_temp();
    let owned = |id: &str, size: u64, kind: FileKind| {
        let mut entry = file(id, id, Some("root"), size, 1);
        entry.kind = kind;
        entry.owned_by_me = true;
        entry
    };
    let mut trashed = owned("t", 900, FileKind::Video);
    trashed.trashed = true;
    let mut foreign = owned("f", 800, FileKind::Video);
    foreign.owned_by_me = false;
    let mut folder = folder("d", "Docs", Some("root"));
    folder.owned_by_me = true;
    db.upsert_files(&[
        owned("v1", 100, FileKind::Video),
        owned("v2", 50, FileKind::Video),
        owned("i", 7, FileKind::Image),
        trashed,
        foreign,
        folder,
    ])
    .unwrap();
    let totals = db.storage_by_kind().unwrap();
    assert_eq!(totals.get(&FileKind::Video), Some(&150));
    assert_eq!(totals.get(&FileKind::Image), Some(&7));
    assert_eq!(totals.len(), 2);
}
