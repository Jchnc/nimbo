//! Error types of the cache and the sync engine.

use nimbo_drive_api::DriveError;

/// Failure of a cache operation.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    /// SQLite rejected a statement or could not open the database.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The schema could not be brought to the latest version.
    #[error("schema migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// The database directory could not be created.
    #[error("cannot prepare the cache directory: {0}")]
    Io(#[from] std::io::Error),
    /// A local path cannot be stored because it is not valid UTF-8.
    #[error("path is not valid UTF-8: {0:?}")]
    NonUtf8Path(std::path::PathBuf),
    /// The key does not open this database.
    #[error("the key does not open this database")]
    WrongKey,
    /// A key was given but the database is not encrypted.
    #[error("the database is not encrypted")]
    NotEncrypted,
    /// The database is encrypted and no key was given.
    #[error("the database is encrypted and needs a key")]
    KeyRequired,
    /// The file is not a SQLite database (damaged or foreign).
    #[error("the file is not a database")]
    NotADatabase,
    /// The account key could not be used.
    #[error("account key error: {0}")]
    Key(#[from] nimbo_vault::VaultError),
    /// A stored value could not be decoded.
    #[error("invalid cached data: {0}")]
    Corrupt(String),
    /// The blocking task running a database call did not complete.
    #[error("database task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// Result alias for cache operations.
pub type Result<T, E = CacheError> = std::result::Result<T, E>;

/// Failure of a sync run.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Cache(#[from] CacheError),
    #[error(transparent)]
    Drive(#[from] DriveError),
}
