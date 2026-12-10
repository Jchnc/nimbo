use crate::FileId;

/// A navigation target in the content panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum View {
    Folder(FileId),
    MyDriveRoot,
    Recent,
    Starred,
    SharedWithMe,
    SharedDrives,
    Trash,
    /// Where to free space: the largest files and the duplicated ones.
    Cleanup,
}

impl View {
    /// Whether this is a virtual view (Recent, Starred, ...) rather than a
    /// real folder.
    pub fn is_special(&self) -> bool {
        !matches!(self, Self::Folder(_) | Self::MyDriveRoot)
    }

    /// Parent folder that uploads into this view should target.
    ///
    /// `None` means the My Drive root: special views have no folder of their
    /// own, so uploads fall back to the root.
    pub fn upload_parent(&self) -> Option<&FileId> {
        match self {
            Self::Folder(id) => Some(id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_views() {
        assert!(!View::MyDriveRoot.is_special());
        assert!(!View::Folder(FileId::new("f")).is_special());
        for view in [
            View::Recent,
            View::Starred,
            View::SharedWithMe,
            View::SharedDrives,
            View::Trash,
            View::Cleanup,
        ] {
            assert!(view.is_special());
        }
    }

    #[test]
    fn upload_target() {
        let id = FileId::new("f");
        assert_eq!(View::Folder(id.clone()).upload_parent(), Some(&id));
        assert_eq!(View::MyDriveRoot.upload_parent(), None);
        assert_eq!(View::Trash.upload_parent(), None);
    }
}
