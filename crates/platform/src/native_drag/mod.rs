//! Dragging files out of the app into other applications (the desktop,
//! Windows Explorer) without writing them to disk first.
//!
//! The caller describes what is dragged with a [`DragProvider`]: a list of
//! [`DragItem`]s and, for each file, a [`ContentReader`] that produces its
//! bytes when the drop target asks for them. On Windows the drag is a native
//! OLE drag of *virtual files* (`FileGroupDescriptorW` plus one `IStream` per
//! file), so the target pulls the data as it copies and nothing is staged.
//! Other systems report [`Error::DragUnsupported`].

use std::io::{self, SeekFrom};
use std::sync::Arc;

use crate::Result;

#[cfg(windows)]
#[allow(unsafe_code)] // COM and Win32 FFI; each unsafe block states its invariant.
mod descriptor;
#[cfg(windows)]
#[allow(unsafe_code)] // COM and Win32 FFI; each unsafe block states its invariant.
mod object;
#[cfg(windows)]
#[allow(unsafe_code)] // COM and Win32 FFI; each unsafe block states its invariant.
mod ole;
#[cfg(windows)]
#[allow(unsafe_code)] // COM and Win32 FFI; each unsafe block states its invariant.
mod source;
#[cfg(windows)]
#[allow(unsafe_code)] // COM and Win32 FFI; each unsafe block states its invariant.
mod stream;

/// Whether this build can start a drag out of the window.
pub const fn is_supported() -> bool {
    cfg!(windows)
}

/// Longest relative path, in UTF-16 units, a drop target can be told about.
pub const MAX_PATH_UNITS: usize = 259;

/// What an entry of a drag is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A file with a known size, when the source knows it up front.
    File {
        size: Option<u64>,
    },
    Folder,
}

/// One entry offered to the drop target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragItem {
    /// Path relative to the drop location, with `/` between components.
    pub path: String,
    pub kind: ItemKind,
    /// Last modification, in seconds since the Unix epoch.
    pub modified_unix: Option<i64>,
}

/// The bytes of one file, read as the drop target consumes them.
///
/// Methods block; the platform calls them on its own thread, never on the UI
/// thread.
pub trait ContentReader: Send {
    /// Reads at most `buf.len()` bytes; `Ok(0)` means the end of the file.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;

    /// Moves the read position. Targets rarely seek, so an implementation
    /// may restart its transfer from the new offset.
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64>;

    /// The size of the file, which may require fetching it.
    fn size(&mut self) -> io::Result<u64>;
}

/// What is being dragged and where its bytes come from.
pub trait DragProvider: Send + Sync + 'static {
    /// The entries to offer, parents before their children. Called once, on
    /// the drag thread, when the target first asks for the list; it may take
    /// a moment (listing folders) but the drag does not start before it
    /// returns.
    fn items(&self) -> io::Result<Vec<DragItem>>;

    /// Opens the contents of the file at `index` of [`items`](Self::items).
    fn open(&self, index: usize) -> io::Result<Box<dyn ContentReader>>;
}

/// How a drag ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragEnd {
    /// The target accepted the drop.
    Dropped,
    /// Released over nothing that accepts files, or cancelled with Esc.
    Cancelled,
}

/// Starts a native drag of what `provider` describes from the current mouse
/// position, while the left button is held.
///
/// Returns at once: the drag runs on its own thread and `finished` is called
/// there when it ends, with the outcome. Must be called while the left mouse
/// button is down, normally from the mouse-move that left the window.
pub fn start_drag(
    provider: Arc<dyn DragProvider>,
    finished: impl FnOnce(Result<DragEnd>) + Send + 'static,
) -> Result<()> {
    #[cfg(windows)]
    {
        ole::start(provider, Box::new(finished))
    }
    #[cfg(not(windows))]
    {
        let _ = (provider, finished);
        Err(crate::Error::DragUnsupported)
    }
}
