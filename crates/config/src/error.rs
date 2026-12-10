use std::io;
use std::path::PathBuf;

use serde::de::DeserializeOwned;

/// Convenience alias for results returned by this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors produced while loading, validating or saving configuration data.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A TOML document is malformed or does not match the expected schema.
    #[error("failed to parse {what}: {source}")]
    Parse {
        what: String,
        #[source]
        source: toml::de::Error,
    },

    /// A value could not be written as TOML.
    #[error("failed to serialize {what}: {source}")]
    Serialize {
        what: String,
        #[source]
        source: toml::ser::Error,
    },

    /// A value is well-formed but not acceptable.
    #[error("invalid `{key}`: {reason}")]
    Invalid { key: String, reason: String },

    /// Reading or writing a file failed.
    #[error("I/O error on {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// An existing user file could not be edited in place.
    #[error("failed to edit {}: {source}", path.display())]
    Edit {
        path: PathBuf,
        #[source]
        source: toml_edit::TomlError,
    },
}

impl Error {
    pub(crate) fn invalid(key: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::Invalid {
            key: key.into(),
            reason: reason.into(),
        }
    }

    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Parses `source` as TOML into `T`, labelling failures with `what`.
pub(crate) fn parse_toml<T: DeserializeOwned>(what: &str, source: &str) -> Result<T> {
    toml::from_str(source).map_err(|source| Error::Parse {
        what: what.to_owned(),
        source,
    })
}
