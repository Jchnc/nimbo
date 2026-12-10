//! The database handle: connections, pragmas and the async bridge.

use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nimbo_vault::AccountKey;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OpenFlags};

use crate::crypto::unlock_connection;
use crate::migrations::migrate;
use crate::{CacheError, Result};

/// Milliseconds SQLite waits on a locked database before failing.
const BUSY_TIMEOUT_MS: u64 = 5_000;

/// Size of each connection's page cache in KiB (64 MiB).
///
/// Encrypted pages are decrypted on every read from disk, so a cache large
/// enough for a whole account keeps repeated scans (name search, the cleanup
/// queries, the folder list) at plain-database speed: measured with the
/// `bench_encryption` example, 3x to 6x slower without it, within noise with
/// it. SQLite allocates the cache lazily, so small accounts use far less.
const PAGE_CACHE_KIB: i64 = 64 * 1024;

/// Handle to one account's cache database.
///
/// Cloning is cheap and clones share the connections. The synchronous methods
/// block on SQLite, so async callers should go through [`CacheDb::call`],
/// which runs a closure on tokio's blocking pool.
///
/// # Threading model
///
/// Two connections in WAL mode: a writer and a read-only reader, each behind
/// its own mutex. UI queries on the reader never wait for a sync batch being
/// committed by the writer, yet both stay plain `rusqlite` connections with no
/// extra threads to manage.
#[derive(Clone)]
pub struct CacheDb {
    inner: Arc<Connections>,
}

#[derive(Debug)]
struct Connections {
    writer: Mutex<Connection>,
    reader: Mutex<Connection>,
}

impl fmt::Debug for CacheDb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CacheDb").finish_non_exhaustive()
    }
}

impl CacheDb {
    /// Opens (creating it if needed) the unencrypted database at `path` and migrates it.
    ///
    /// Parent directories are created. The caller builds the path, normally
    /// `<data_dir>/accounts/<id>/cache.db`. Equivalent to [`CacheDb::open_with_key`]
    /// without a key.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_key(path, None)
    }

    /// Opens (creating it if needed) the database at `path` and migrates it.
    ///
    /// With a `key` the file is an SQLCipher database encrypted with a key
    /// derived from it; the key is applied to the writer and the reader
    /// connection before anything else. Without one the database is plain.
    ///
    /// # Errors
    /// [`CacheError::WrongKey`] when the key does not open the file,
    /// [`CacheError::NotEncrypted`] when a key is given for a plain file and
    /// [`CacheError::KeyRequired`] when the file is encrypted and no key is given.
    pub fn open_with_key(path: &Path, key: Option<&AccountKey>) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut writer = Connection::open(path)?;
        unlock_connection(&writer, key, path)?;
        writer
            .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        writer.pragma_update(None, "synchronous", "NORMAL")?;
        configure(&writer)?;
        migrate(&mut writer)?;

        let reader = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        unlock_connection(&reader, key, path)?;
        configure(&reader)?;

        Ok(Self {
            inner: Arc::new(Connections {
                writer: Mutex::new(writer),
                reader: Mutex::new(reader),
            }),
        })
    }

    /// Runs `f` against this handle on the blocking thread pool.
    ///
    /// ```ignore
    /// let entries = db.call(move |db| db.list(&view, &options)).await?;
    /// ```
    pub async fn call<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&CacheDb) -> Result<T> + Send + 'static,
    {
        let db = self.clone();
        tokio::task::spawn_blocking(move || f(&db))
            .await
            .map_err(CacheError::from)?
    }

    /// Runs `f` on the read-only connection.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        f(&lock(&self.inner.reader))
    }

    /// Runs `f` on the writer connection.
    pub(crate) fn write<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        f(&mut lock(&self.inner.writer))
    }
}

/// Locks a connection mutex. A panic in another caller cannot leave SQLite in
/// an inconsistent state (statements are atomic), so poisoning is ignored.
fn lock(mutex: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Pragmas and SQL functions shared by both connections.
fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_millis(BUSY_TIMEOUT_MS))?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", -PAGE_CACHE_KIB)?;
    conn.create_scalar_function(
        crate::sql::CONTAINS_FN,
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let haystack = ctx.get_raw(0).as_str_or_null()?;
            let needle = ctx.get_raw(1).as_str()?;
            Ok(haystack.is_some_and(|text| text.to_lowercase().contains(needle)))
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_creates_directories_and_enables_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts").join("a").join("cache.db");
        let db = CacheDb::open(&path).unwrap();
        let mode: String = db
            .read(|conn| Ok(conn.pragma_query_value(None, "journal_mode", |r| r.get(0))?))
            .unwrap();
        assert_eq!(mode, "wal");
        CacheDb::open(&path).unwrap();
    }

    #[test]
    fn reader_is_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        let result = db.read(|conn| Ok(conn.execute("DELETE FROM files", [])?));
        assert!(result.is_err());
    }

    #[test]
    fn contains_is_unicode_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        let hit: bool = db
            .read(|conn| {
                Ok(conn.query_row(
                    "SELECT contains_ci('Canción Ñandú', 'ñandú')",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert!(hit);
    }

    #[tokio::test]
    async fn call_runs_on_the_blocking_pool() {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        let count = db
            .call(|db| db.read(|c| Ok(c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?)))
            .await
            .unwrap();
        assert_eq!(count, 1);
    }
}
