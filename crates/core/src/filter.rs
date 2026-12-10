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
    /// Every filter, in menu order.
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Folders,
        Self::Videos,
        Self::Images,
        Self::Audio,
        Self::Documents,
        Self::Archives,
    ];

    /// The single [`FileKind`] this filter selects, or `None` for [`FileFilter::All`].
    pub fn kind(self) -> Option<FileKind> {
        match self {
            Self::All => None,
            Self::Folders => Some(FileKind::Folder),
            Self::Videos => Some(FileKind::Video),
            Self::Images => Some(FileKind::Image),
            Self::Audio => Some(FileKind::Audio),
            Self::Documents => Some(FileKind::Doc),
            Self::Archives => Some(FileKind::Archive),
        }
    }

    /// Whether `entry` passes this filter.
    pub fn matches(self, entry: &FileEntry) -> bool {
        self.kind().is_none_or(|kind| entry.kind == kind)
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

    #[test]
    fn all_lists_every_filter_once() {
        assert_eq!(FileFilter::ALL[0], FileFilter::All);
        let kinds: Vec<_> = FileFilter::ALL.iter().filter_map(|f| f.kind()).collect();
        assert_eq!(kinds.len(), 6);
        assert_eq!(FileFilter::All.kind(), None);
    }
}
