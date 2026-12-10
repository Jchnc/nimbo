use std::path::PathBuf;

/// Errors raised by platform operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operating system did not provide a home directory.
    #[error("could not determine the user's home directory")]
    NoHomeDir,
    /// A directory could not be created.
    #[error("could not create directory {path}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// Only `http` and `https` URLs may be opened.
    #[error("refusing to open non-web URL {0:?}")]
    UnsupportedUrl(String),
    /// The system handler for URLs failed.
    #[error("could not open URL")]
    OpenUrl(#[source] std::io::Error),
    /// Dragging files out of the window is not available on this system.
    #[error("dragging files out of the window is not supported on this system")]
    DragUnsupported,
    /// Session events (lock, sleep) are not reported on this system.
    #[error("session events are not supported on this system")]
    SessionEventsUnsupported,
    /// The session watcher could not be started.
    #[error("could not watch the session: {0}")]
    SessionEvents(String),
    /// The system could not start or complete a drag.
    #[error("the drag failed: {0}")]
    Drag(String),
}

/// Result alias for platform operations.
pub type Result<T, E = Error> = std::result::Result<T, E>;
