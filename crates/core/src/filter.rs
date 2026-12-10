use crate::{FileEntry, FileKind};

/// Type filter applied to the listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FileFilter {
    #[default]
    All,
    Folders,
    Videos,
    Images,
    Audio,
    Documents,
    Archives,
}

impl FileFilter {
    /// Whether `entry` passes this filter.
    pub fn matches(self, entry: &FileEntry) -> bool {
        match self {
            Self::All => true,
            Self::Folders => entry.kind == FileKind::Folder,
            Self::Videos => entry.kind == FileKind::Video,
            Self::Images => entry.kind == FileKind::Image,
            Self::Audio => entry.kind == FileKind::Audio,
            Self::Documents => entry.kind == FileKind::Doc,
            Self::Archives => entry.kind == FileKind::Archive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FOLDER_MIME;

    #[test]
    fn filters_by_kind() {
        let folder = FileEntry::new("1", "Dir", FOLDER_MIME);
        let video = FileEntry::new("2", "a.mp4", "video/mp4");
        let doc = FileEntry::new("3", "a.pdf", "application/pdf");
        assert!(FileFilter::All.matches(&folder));
        assert!(FileFilter::Folders.matches(&folder));
        assert!(!FileFilter::Folders.matches(&video));
        assert!(FileFilter::Videos.matches(&video));
        assert!(FileFilter::Documents.matches(&doc));
        assert!(!FileFilter::Archives.matches(&doc));
        assert!(!FileFilter::Images.matches(&video));
        assert!(!FileFilter::Audio.matches(&video));
    }
}
