use jiff::Timestamp;

use crate::{FileId, FileKind, FileType, extension_label};

/// A Drive file or folder as stored in the local cache.
#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub id: FileId,
    pub name: String,
    pub mime_type: String,
    pub parent_id: Option<FileId>,
    /// Size in bytes; absent for folders and Drive-native documents.
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub modified_time: Timestamp,
    pub viewed_by_me_time: Option<Timestamp>,
    pub owner_name: Option<String>,
    pub owner_email: Option<String>,
    pub starred: bool,
    pub trashed: bool,
    pub shared: bool,
    /// Whether the signed-in user owns the file.
    pub owned_by_me: bool,
    /// Target of a Drive shortcut, if this entry is one.
    pub shortcut_target_id: Option<FileId>,
    /// MIME type of the shortcut target, as reported by Drive.
    pub shortcut_target_mime: Option<String>,
    /// Short-lived URL of a server-generated thumbnail.
    pub thumbnail_link: Option<String>,
    /// URL that opens the file in the browser.
    pub web_view_link: Option<String>,
    pub kind: FileKind,
}

impl FileEntry {
    /// Creates an entry with the given identity; the kind is derived from the
    /// name and MIME type and every other field takes its empty value.
    pub fn new(
        id: impl Into<FileId>,
        name: impl Into<String>,
        mime_type: impl Into<String>,
    ) -> Self {
        let name = name.into();
        let mime_type = mime_type.into();
        let kind = FileKind::classify(&name, &mime_type);
        Self {
            id: id.into(),
            name,
            mime_type,
            parent_id: None,
            size: None,
            md5: None,
            modified_time: Timestamp::UNIX_EPOCH,
            viewed_by_me_time: None,
            owner_name: None,
            owner_email: None,
            starred: false,
            trashed: false,
            shared: false,
            owned_by_me: false,
            shortcut_target_id: None,
            shortcut_target_mime: None,
            thumbnail_link: None,
            web_view_link: None,
            kind,
        }
    }

    /// Whether this entry is a folder.
    pub fn is_folder(&self) -> bool {
        self.kind == FileKind::Folder
    }

    /// Whether this entry is a Drive shortcut.
    pub fn is_shortcut(&self) -> bool {
        self.shortcut_target_id.is_some()
    }

    /// The presentation type of this entry; a shortcut takes the type of its
    /// target when Drive reported the target's MIME type.
    pub fn file_type(&self) -> FileType {
        let mime = self
            .shortcut_target_mime
            .as_deref()
            .unwrap_or(&self.mime_type);
        FileType::classify(&self.name, mime)
    }

    /// Label for the file-type tag; see [`extension_label`].
    pub fn extension_label(&self) -> String {
        extension_label(&self.name, &self.mime_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FOLDER_MIME;

    #[test]
    fn new_derives_kind() {
        assert!(FileEntry::new("1", "Photos", FOLDER_MIME).is_folder());
        let file = FileEntry::new("2", "clip.mp4", "video/mp4");
        assert!(!file.is_folder());
        assert_eq!(file.kind, FileKind::Video);
        assert_eq!(file.extension_label(), "MP4");
    }

    #[test]
    fn shortcut_detection() {
        let mut entry = FileEntry::new("1", "Link", "application/vnd.google-apps.shortcut");
        assert!(!entry.is_shortcut());
        entry.shortcut_target_id = Some(FileId::new("2"));
        assert!(entry.is_shortcut());
    }
}
