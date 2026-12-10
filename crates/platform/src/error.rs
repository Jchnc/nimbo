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
}

/// Result alias for platform operations.
pub type Result<T, E = Error> = std::result::Result<T, E>;
