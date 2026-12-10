mod common;

use common::harness;
use futures::TryStreamExt;
use nimbo_core::{FOLDER_MIME, FileEntry, FileId};
use nimbo_drive_api::model::{NewPermission, Role};
use nimbo_drive_api::{DriveError, FileUpdate, ListParams};
use serde_json::json;
use wiremock::matchers::{body_json, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, ResponseTemplate};

fn file(id: &str, name: &str) -> serde_json::Value {
    json!({ "id": id, "name": name, "mimeType": "text/plain" })
}

#[tokio::test]
async fn lists_all_pages() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param_is_missing("pageToken"))
        .and(query_param("pageSize", "2"))
        .and(query_param("q", "'root' in parents and trashed=false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "p2",
            "files": [file("1", "a"), file("2", "b")]
        })))
        .expect(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("pageToken", "p2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "p3",
            "files": [file("3", "c")]
        })))
        .expect(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("pageToken", "p3"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "files": [file("4", "d")] })),
        )
        .expect(1)
        .mount(&h.server)
        .await;

    let pages: Vec<_> = h
        .client
        .files_list(ListParams::children(&FileId::new("root")))
        .try_collect()
        .await
        .unwrap();

    let ids: Vec<_> = pages
        .iter()
        .flat_map(|page| &page.files)
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ids, ["1", "2", "3", "4"]);
}

#[tokio::test]
async fn search_query_is_escaped() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param(
            "q",
            r"name contains 'it\'s a \\ test' and trashed=false",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "files": [] })))
        .expect(1)
        .mount(&h.server)
        .await;

    let page = h
        .client
        .files_list_page(&ListParams::search(r"it's a \ test"), None)
        .await
        .unwrap();

    assert!(page.files.is_empty());
}

#[tokio::test]
async fn recent_orders_by_view_time() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(query_param("orderBy", "viewedByMeTime desc"))
        .and(query_param("q", "trashed=false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "files": [] })))
        .expect(1)
        .mount(&h.server)
        .await;

    h.client
        .files_list_page(&ListParams::recent(), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn shared_drive_listing_sets_corpora() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("corpora", "drive"))
        .and(query_param("driveId", "d1"))
        .and(query_param("includeItemsFromAllDrives", "true"))
        .and(query_param("supportsAllDrives", "true"))
        .and(query_param("q", "'d1' in parents and trashed=false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "files": [] })))
        .expect(1)
        .mount(&h.server)
        .await;

    h.client
        .files_list_page(&ListParams::shared_drive_root(&"d1".into()), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn converts_files_to_entries() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [
                {
                    "id": "f1", "name": "Photos", "mimeType": FOLDER_MIME,
                    "parents": ["root"], "modifiedTime": "2024-05-01T10:00:00.000Z"
                },
                {
                    "id": "f2", "name": "clip.mp4", "mimeType": "video/mp4",
                    "parents": ["f1"], "size": "1048576", "md5Checksum": "abc123",
                    "modifiedTime": "2024-05-02T10:00:00.000Z",
                    "viewedByMeTime": "2024-05-03T10:00:00.000Z",
                    "owners": [{ "displayName": "Ada", "emailAddress": "ada@example.com" }],
                    "ownedByMe": true, "starred": true, "shared": true,
                    "thumbnailLink": "https://t/1", "webViewLink": "https://w/1"
                },
                {
                    "id": "f3", "name": "Link", "mimeType": "application/vnd.google-apps.shortcut",
                    "shortcutDetails": { "targetId": "f2", "targetMimeType": "video/mp4" }
                }
            ]
        })))
        .mount(&h.server)
        .await;

    let page = h
        .client
        .files_list_page(&ListParams::default(), None)
        .await
        .unwrap();
    let mut entries: Vec<FileEntry> = page.files.iter().cloned().map(Into::into).collect();
    let shortcut = entries.pop().unwrap();
    let video = entries.pop().unwrap();
    let folder = entries.pop().unwrap();

    assert!(folder.is_folder());
    assert_eq!(folder.parent_id, Some(FileId::new("root")));
    assert_eq!(folder.modified_time.to_string(), "2024-05-01T10:00:00Z");

    assert_eq!(video.size, Some(1_048_576));
    assert_eq!(video.md5.as_deref(), Some("abc123"));
    assert_eq!(video.owner_email.as_deref(), Some("ada@example.com"));
    assert!(video.starred && video.shared && !video.trashed);
    assert!(video.viewed_by_me_time.is_some());
    assert!(video.owned_by_me);
    assert_eq!(video.thumbnail_link.as_deref(), Some("https://t/1"));
    assert_eq!(video.web_view_link.as_deref(), Some("https://w/1"));

    assert!(shortcut.is_shortcut());
    assert_eq!(shortcut.shortcut_target_id, Some(FileId::new("f2")));
    assert_eq!(shortcut.shortcut_target_mime.as_deref(), Some("video/mp4"));
}

#[tokio::test]
async fn about_parses_limited_and_unlimited_quota() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .and(query_param(
            "fields",
            "user(displayName,emailAddress,photoLink),\
             storageQuota(limit,usage,usageInDrive,usageInDriveTrash)",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "user": {
                "displayName": "Ada", "emailAddress": "ada@example.com",
                "photoLink": "https://p/1"
            },
            "storageQuota": {
                "limit": "16106127360", "usage": "5000",
                "usageInDrive": "4000", "usageInDriveTrash": "100"
            }
        })))
        .up_to_n_times(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "user": { "displayName": "Org" },
            "storageQuota": { "usage": "42" }
        })))
        .mount(&h.server)
        .await;

    let limited = h.client.about().await.unwrap();
    assert_eq!(
        limited.user.email_address.as_deref(),
        Some("ada@example.com")
    );
    assert_eq!(limited.storage_quota.limit, Some(16_106_127_360));
    assert_eq!(limited.storage_quota.usage_in_drive_trash, Some(100));

    let unlimited = h.client.about().await.unwrap();
    assert_eq!(unlimited.storage_quota.limit, None);
    assert_eq!(unlimited.storage_quota.usage, Some(42));
}

#[tokio::test]
async fn changes_follow_pages_and_report_removals() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes/startPageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "startPageToken": "100" })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes"))
        .and(query_param("pageToken", "100"))
        .and(query_param("includeRemoved", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "101",
            "changes": [{
                "changeType": "file", "removed": false, "fileId": "a",
                "time": "2024-05-01T10:00:00.000Z", "file": file("a", "kept.txt")
            }]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes"))
        .and(query_param("pageToken", "101"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "newStartPageToken": "102",
            "changes": [{ "changeType": "file", "removed": true, "fileId": "b" }]
        })))
        .mount(&h.server)
        .await;

    let token = h.client.changes_start_page_token(None).await.unwrap();
    let set = h.client.changes_list(&token).await.unwrap();

    assert_eq!(set.new_start_page_token, "102");
    assert_eq!(set.changes.len(), 2);
    assert!(!set.changes[0].removed);
    assert_eq!(
        set.changes[0].file.as_ref().map(|f| f.name.as_str()),
        Some("kept.txt")
    );
    assert!(set.changes[1].removed);
    assert_eq!(set.changes[1].file_id, Some(FileId::new("b")));
    assert!(set.changes[1].file.is_none());
}

#[tokio::test]
async fn changes_without_any_token_is_an_error() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/changes"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "changes": [] })))
        .mount(&h.server)
        .await;

    let error = h.client.changes_list("1").await.unwrap_err();

    assert!(matches!(error, DriveError::MissingField(_)));
}

#[tokio::test]
async fn creates_a_folder() {
    let h = harness().await;
    Mock::given(method("POST"))
        .and(path("/drive/v3/files"))
        .and(body_json(json!({
            "name": "New", "mimeType": FOLDER_MIME, "parents": ["root"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "n1", "name": "New", "mimeType": FOLDER_MIME
        })))
        .expect(1)
        .mount(&h.server)
        .await;

    let folder = h.client.folder_create("New", &"root".into()).await.unwrap();

    assert!(FileEntry::from(folder).is_folder());
}

#[tokio::test]
async fn updates_name_and_parents() {
    let h = harness().await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/f1"))
        .and(query_param("addParents", "new1,new2"))
        .and(query_param("removeParents", "old"))
        .and(body_json(json!({ "name": "Renamed", "trashed": false })))
        .respond_with(ResponseTemplate::new(200).set_body_json(file("f1", "Renamed")))
        .expect(1)
        .mount(&h.server)
        .await;

    let update = FileUpdate {
        name: Some("Renamed".into()),
        trashed: Some(false),
        add_parents: vec!["new1".into(), "new2".into()],
        remove_parents: vec!["old".into()],
        ..FileUpdate::default()
    };
    let updated = h.client.file_update(&"f1".into(), &update).await.unwrap();

    assert_eq!(updated.name, "Renamed");
}

#[tokio::test]
async fn deletes_files_and_empties_trash() {
    let h = harness().await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/trash"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&h.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/f1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&h.server)
        .await;

    h.client.file_delete(&"f1".into()).await.unwrap();
    h.client.empty_trash().await.unwrap();
}

#[tokio::test]
async fn creates_permissions() {
    let h = harness().await;
    Mock::given(method("POST"))
        .and(path("/drive/v3/files/f1/permissions"))
        .and(body_json(json!({
            "type": "anyone", "role": "reader", "allowFileDiscovery": false
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "anyoneWithLink", "type": "anyone", "role": "reader"
        })))
        .expect(1)
        .mount(&h.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/drive/v3/files/f1/permissions"))
        .and(body_json(json!({
            "type": "user", "role": "writer", "emailAddress": "bob@example.com"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "p2", "type": "user", "role": "writer", "emailAddress": "bob@example.com"
        })))
        .expect(1)
        .mount(&h.server)
        .await;

    let link = h
        .client
        .permission_create(&"f1".into(), &NewPermission::anyone(Role::Reader))
        .await
        .unwrap();
    let user = h
        .client
        .permission_create(
            &"f1".into(),
            &NewPermission::user("bob@example.com", Role::Writer),
        )
        .await
        .unwrap();

    assert_eq!(link.kind, "anyone");
    assert_eq!(user.role, "writer");
}

#[tokio::test]
async fn lists_and_deletes_permissions() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/f1/permissions"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "n",
            "permissions": [{
                "id": "p1", "type": "user", "role": "owner",
                "emailAddress": "me@example.com", "displayName": "Me"
            }]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/f1/permissions"))
        .and(query_param("pageToken", "n"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "permissions": [{ "id": "anyoneWithLink", "type": "anyone", "role": "reader" }]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/f1/permissions/anyoneWithLink"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&h.server)
        .await;

    let all = h.client.permissions_list(&"f1".into()).await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].display_name.as_deref(), Some("Me"));
    assert_eq!(all[0].granted_role(), None);
    assert!(all[1].is_anyone());
    assert_eq!(all[1].granted_role(), Some(Role::Reader));
    h.client
        .permission_delete(&"f1".into(), "anyoneWithLink")
        .await
        .unwrap();
}

#[tokio::test]
async fn lists_shared_drives_across_pages() {
    let h = harness().await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/drives"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "nextPageToken": "n",
            "drives": [{ "id": "d1", "name": "Team A" }]
        })))
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/drives"))
        .and(query_param("pageToken", "n"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "drives": [{ "id": "d2", "name": "Team B" }]
        })))
        .mount(&h.server)
        .await;

    let drives = h.client.drives_list().await.unwrap();

    let names: Vec<_> = drives.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Team A", "Team B"]);
}
