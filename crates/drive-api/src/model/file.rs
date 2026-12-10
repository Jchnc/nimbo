//! The `File` resource.

use jiff::Timestamp;
use nimbo_core::{FileEntry, FileId};
use serde::Deserialize;

use super::serde_util::opt_u64;

/// The `fields` selector requesting exactly what [`DriveFile`] models.
pub const FILE_FIELDS: &str = "id,name,mimeType,parents,size,md5Checksum,modifiedTime,\
viewedByMeTime,owners(displayName,emailAddress),ownedByMe,starred,trashed,shared,\
shortcutDetails(targetId,targetMimeType),thumbnailLink,webViewLink";

/// A Drive file or folder as returned with [`FILE_FIELDS`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveFile {
    pub id: FileId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub parents: Vec<FileId>,
    #[serde(default, deserialize_with = "opt_u64")]
    pub size: Option<u64>,
    pub md5_checksum: Option<String>,
    pub modified_time: Option<Timestamp>,
    pub viewed_by_me_time: Option<Timestamp>,
    #[serde(default)]
    pub owners: Vec<Owner>,
    #[serde(default)]
    pub owned_by_me: bool,
    #[serde(default)]
    pub starred: bool,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    pub shared: bool,
    pub shortcut_details: Option<ShortcutDetails>,
    pub thumbnail_link: Option<String>,
    pub web_view_link: Option<String>,
}

/// An owner of a file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    pub display_name: Option<String>,
    pub email_address: Option<String>,
}

/// Target of a shortcut; resolving it is left to the caller.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutDetails {
    pub target_id: FileId,
    pub target_mime_type: Option<String>,
}

/// One page of a `files.list` response.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePage {
    #[serde(default)]
    pub files: Vec<DriveFile>,
    /// Present while more pages remain.
    pub next_page_token: Option<String>,
}

impl From<DriveFile> for FileEntry {
    /// Missing timestamps fall back to the Unix epoch; only the first parent is kept.
    fn from(file: DriveFile) -> Self {
        let mut entry = Self::new(file.id, file.name, file.mime_type);
        entry.parent_id = file.parents.into_iter().next();
        entry.size = file.size;
        entry.md5 = file.md5_checksum;
        entry.modified_time = file.modified_time.unwrap_or(Timestamp::UNIX_EPOCH);
        entry.viewed_by_me_time = file.viewed_by_me_time;
        if let Some(owner) = file.owners.into_iter().next() {
            entry.owner_name = owner.display_name;
            entry.owner_email = owner.email_address;
        }
        entry.starred = file.starred;
        entry.trashed = file.trashed;
        entry.shared = file.shared;
        entry.owned_by_me = file.owned_by_me;
        if let Some(details) = file.shortcut_details {
            entry.shortcut_target_id = Some(details.target_id);
            entry.shortcut_target_mime = details.target_mime_type;
        }
        entry.thumbnail_link = file.thumbnail_link;
        entry.web_view_link = file.web_view_link;
        entry
    }
}
