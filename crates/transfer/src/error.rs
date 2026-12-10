//! Error types of the transfer engine.

use std::error::Error;
use std::io;
use std::path::PathBuf;

use nimbo_drive_api::DriveError;

use crate::store::{TransferId, TransferStatus};

/// Failure of a transfer or of a manager command.
#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    /// A Drive API call failed.
    #[error(transparent)]
    Drive(#[from] DriveError),
    /// A local file operation failed.
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The MD5 reported by Drive differs from the one computed locally.
    #[error("MD5 mismatch: Drive has {expected}, local data is {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    /// Drive kept failing until the retry budget ran out.
    #[error("gave up after {attempts} attempts: {reason}")]
    RetriesExhausted { attempts: u32, reason: String },
    /// Drive answered in a way the protocol does not allow.
    #[error("unexpected response from Drive: {0}")]
    Protocol(String),
    /// A Google-native file cannot be exported in the configured format.
    #[error("cannot export {mime_type} as \"{format}\"")]
    UnsupportedExport { mime_type: String, format: String },
    /// The item cannot be transferred at all, e.g. a folder download.
    #[error("{0}")]
    Unsupported(String),
    /// The session store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// No transfer has this id.
    #[error("unknown transfer {0}")]
    UnknownTransfer(TransferId),
    /// The command does not apply to the transfer's current state.
    #[error("transfer {id} cannot {action} while {status}")]
    InvalidState {
        id: TransferId,
        action: &'static str,
        status: TransferStatus,
    },
}

impl TransferError {
    /// A description for log files: local paths and file names are left out.
    ///
    /// The regular [`Display`](std::fmt::Display) text names the file, which is
    /// right for the transfers list but must not reach a log file.
    pub fn redacted(&self) -> String {
        match self {
            Self::Io { source, .. } => format!("i/o error: {}", source.kind()),
            Self::Unsupported(_) => "unsupported transfer".to_owned(),
            other => other.to_string(),
        }
    }

    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Failure reported by a [`SessionStore`](crate::SessionStore) implementation.
#[derive(Debug, thiserror::Error)]
#[error("transfer store: {0}")]
pub struct StoreError(#[source] Box<dyn Error + Send + Sync>);

impl StoreError {
    /// Wraps the backend's error.
    pub fn new(source: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self(source.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_errors_do_not_name_files() {
        let io = TransferError::io(
            "C:/Users/someone/Taxes 2025.pdf",
            io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert!(io.to_string().contains("Taxes"));
        assert!(!io.redacted().contains("Taxes"));
        assert!(!io.redacted().contains("someone"));

        let unsupported = TransferError::Unsupported("Taxes 2025.pdf is not a regular file".into());
        assert!(!unsupported.redacted().contains("Taxes"));

        let checksum = TransferError::ChecksumMismatch {
            expected: "a".into(),
            actual: "b".into(),
        };
        assert_eq!(checksum.redacted(), checksum.to_string());
    }
}
