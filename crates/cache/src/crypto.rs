//! SQLCipher keying and in-place conversion between plain and encrypted databases.
//!
//! The account key is never handed to SQLCipher as a passphrase. A purpose
//! key derived from it ([`KeyPurpose::Cache`]) is passed as a raw 256-bit key
//! (`PRAGMA key = "x'<hex>'"`), which makes SQLCipher skip its own PBKDF2
//! stretching: the key already has full entropy, so stretching only costs time.

use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nimbo_vault::{AccountKey, KeyPurpose};
use rusqlite::types::Value;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use zeroize::Zeroizing;

use crate::{CacheError, Result};

/// Header every plain SQLite database starts with. Encrypted databases start
/// with a random salt instead.
const PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";
/// How often the progress callback polls the size of the file being written.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// Schema name of the destination while exporting.
const EXPORT_SCHEMA: &str = "exported";
/// Suffix of the file the converted database is written to before it replaces the original.
const EXPORT_SUFFIX: &str = "export.tmp";

/// What a database file looks like on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbFormat {
    /// No file, or an empty one: a database created now starts plain unless a key is given.
    Missing,
    /// An unencrypted SQLite database.
    Plain,
    /// Not a plain database: encrypted (or damaged).
    Encrypted,
}

impl DbFormat {
    /// Inspects the first bytes of the file at `path`.
    pub fn of(path: &Path) -> Result<Self> {
        let mut header = [0u8; 16];
        let read = match fs::File::open(path) {
            Ok(mut file) => read_up_to(&mut file, &mut header)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error.into()),
        };
        Ok(match read {
            0 => Self::Missing,
            16 if &header == PLAIN_HEADER => Self::Plain,
            _ => Self::Encrypted,
        })
    }
}

fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Progress of an in-place conversion, in database pages.
///
/// The count is approximate while the work runs (it follows the size of the
/// file being written) and reaches `total` when it finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportProgress {
    pub done: u64,
    pub total: u64,
}

/// The `PRAGMA key` statement for `key`, kept in a buffer that is wiped on drop.
fn key_pragma(key: &AccountKey) -> Result<Zeroizing<String>> {
    Ok(Zeroizing::new(format!(
        "PRAGMA key = \"{}\";",
        raw_key_literal(key)?.as_str()
    )))
}

/// The `x'<64 hex digits>'` literal SQLCipher reads as a raw key.
fn raw_key_literal(key: &AccountKey) -> Result<Zeroizing<String>> {
    let derived = key.derive(KeyPurpose::Cache)?;
    let mut literal = Zeroizing::new(String::with_capacity(2 + 64 + 1));
    literal.push_str("x'");
    for byte in derived.iter() {
        // Writing to a String cannot fail.
        let _ = write!(literal, "{byte:02x}");
    }
    literal.push('\'');
    Ok(literal)
}

/// Applies `key` (when any) and checks that the database can be read with it.
///
/// Must run before any other statement on the connection.
pub(crate) fn unlock_connection(
    conn: &Connection,
    key: Option<&AccountKey>,
    path: &Path,
) -> Result<()> {
    if let Some(key) = key {
        // SQLCipher prints decryption failures to stderr by default; they are reported as errors here.
        conn.execute_batch("PRAGMA cipher_log_level = NONE;")?;
        conn.execute_batch(&key_pragma(key)?)?;
    }
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })
    .map(drop)
    .map_err(|error| classify(error, key.is_some(), path))
}

/// Turns SQLite's "not a database" into the more specific key errors.
fn classify(error: rusqlite::Error, keyed: bool, path: &Path) -> CacheError {
    let not_a_database = matches!(
        &error,
        rusqlite::Error::SqliteFailure(failure, _) if failure.code == ErrorCode::NotADatabase
    );
    if !not_a_database {
        return error.into();
    }
    match (DbFormat::of(path), keyed) {
        (Ok(DbFormat::Plain), true) => CacheError::NotEncrypted,
        (Ok(DbFormat::Encrypted), true) => CacheError::WrongKey,
        (Ok(DbFormat::Encrypted), false) => CacheError::KeyRequired,
        _ => CacheError::NotADatabase,
    }
}

/// Encrypts the plain database at `path` with `key`, replacing it atomically.
///
/// The data is exported with `sqlcipher_export` into a sibling temp file; the
/// original stays untouched and valid until that file is complete, verified and
/// renamed over it, so an interruption at any point leaves a usable database.
/// A temp file left by an earlier interruption is discarded.
///
/// Every connection to `path` must be closed first (on Windows the final
/// rename fails otherwise, and the original is kept). The work is blocking and
/// proportional to the database size; run it on a worker thread. `progress` is
/// called from a helper thread roughly every 100 ms and once more with
/// `done == total` at the end.
///
/// # Errors
/// [`CacheError::KeyRequired`] when the database is already encrypted.
pub fn encrypt_in_place(
    path: &Path,
    key: &AccountKey,
    progress: impl FnMut(ExportProgress) + Send,
) -> Result<()> {
    convert(path, None, Some(key), progress)
}

/// Decrypts the database at `path` with `key` back to a plain one, replacing it
/// atomically. Same guarantees and requirements as [`encrypt_in_place`].
///
/// # Errors
/// [`CacheError::WrongKey`] when `key` does not open the database; the file is untouched.
pub fn decrypt_in_place(
    path: &Path,
    key: &AccountKey,
    progress: impl FnMut(ExportProgress) + Send,
) -> Result<()> {
    convert(path, Some(key), None, progress)
}

fn convert(
    path: &Path,
    from: Option<&AccountKey>,
    to: Option<&AccountKey>,
    mut progress: impl FnMut(ExportProgress) + Send,
) -> Result<()> {
    let temp = export_path(path);
    remove_database_files(&temp)?;

    let result = export(path, &temp, from, to, &mut progress).and_then(|()| {
        // The source is quiescent and checkpointed, so its WAL holds nothing to lose.
        // Removing it also protects the new file from a stale log.
        remove_wal_files(path)?;
        fs::rename(&temp, path)?;
        Ok(())
    });
    if result.is_err() {
        let _ = remove_database_files(&temp);
    }
    result
}

/// Writes the converted copy of `path` to `temp` and verifies it.
fn export(
    path: &Path,
    temp: &Path,
    from: Option<&AccountKey>,
    to: Option<&AccountKey>,
    progress: &mut (impl FnMut(ExportProgress) + Send),
) -> Result<()> {
    if DbFormat::of(path)? == DbFormat::Missing {
        return Err(CacheError::Io(std::io::ErrorKind::NotFound.into()));
    }
    // CREATE is needed for the attached destination to be created; the source exists.
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    unlock_connection(&conn, from, path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // Fold the WAL into the main file so the export sees everything and nothing is left behind.
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;

    let page_size = pragma_count(&conn, "page_size")?;
    let total = pragma_count(&conn, "page_count")?;
    let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

    let target_key = match to {
        Some(key) => raw_key_literal(key)?,
        None => Zeroizing::new(String::new()),
    };
    let temp_str = temp
        .to_str()
        .ok_or_else(|| CacheError::NonUtf8Path(temp.to_owned()))?;
    conn.execute(
        &format!("ATTACH DATABASE ?1 AS {EXPORT_SCHEMA} KEY ?2"),
        rusqlite::params![temp_str, target_key.as_str()],
    )?;

    let finished = AtomicBool::new(false);
    let exported = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            watch_progress(temp, page_size, total, &finished, &mut *progress);
        });
        let exported = conn
            .execute_batch(&format!("SELECT sqlcipher_export('{EXPORT_SCHEMA}');"))
            .and_then(|()| {
                // sqlcipher_export does not carry the schema version the migrations rely on.
                conn.execute_batch(&format!(
                    "PRAGMA {EXPORT_SCHEMA}.user_version = {user_version};"
                ))
            })
            .and_then(|()| conn.execute_batch(&format!("DETACH DATABASE {EXPORT_SCHEMA};")));
        finished.store(true, Ordering::Release);
        let _ = watcher.join();
        exported
    });
    exported?;
    conn.close().map_err(|(_, error)| error)?;

    verify(temp, to, user_version)?;
    // Windows refuses to flush a handle opened read-only.
    fs::OpenOptions::new().write(true).open(temp)?.sync_all()?;
    Ok(())
}

fn pragma_count(conn: &Connection, name: &str) -> Result<u64> {
    // SQLCipher answers some pragmas (`page_size`) as text on keyed connections.
    let value: Value = conn.pragma_query_value(None, name, |row| row.get(0))?;
    let count = match value {
        Value::Integer(n) => n,
        Value::Text(text) => text.trim().parse().unwrap_or(0),
        _ => 0,
    };
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Reopens the converted copy with its key and checks it is whole.
fn verify(temp: &Path, key: Option<&AccountKey>, user_version: i64) -> Result<()> {
    let conn = Connection::open_with_flags(
        temp,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    unlock_connection(&conn, key, temp)?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    conn.close().map_err(|(_, error)| error)?;
    if check != "ok" || version != user_version {
        return Err(CacheError::Corrupt(
            "the converted database failed verification".into(),
        ));
    }
    Ok(())
}

/// Reports progress until `finished` is set, then once more with the final count.
fn watch_progress(
    temp: &Path,
    page_size: u64,
    total: u64,
    finished: &AtomicBool,
    progress: &mut impl FnMut(ExportProgress),
) {
    let page_size = page_size.max(1);
    progress(ExportProgress { done: 0, total });
    while !finished.load(Ordering::Acquire) {
        std::thread::sleep(PROGRESS_INTERVAL);
        let written = fs::metadata(temp).map_or(0, |meta| meta.len() / page_size);
        // Leave the last page for the final report so `done == total` means finished.
        progress(ExportProgress {
            done: written.min(total.saturating_sub(1)),
            total,
        });
    }
    progress(ExportProgress { done: total, total });
}

fn export_path(path: &Path) -> PathBuf {
    sibling(path, EXPORT_SUFFIX)
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

/// Removes the `-wal` and `-shm` files of the database at `path`.
fn remove_wal_files(path: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm"] {
        remove_if_exists(&append(path, suffix))?;
    }
    Ok(())
}

/// Removes the database at `path` together with its journal files.
fn remove_database_files(path: &Path) -> Result<()> {
    remove_wal_files(path)?;
    remove_if_exists(&append(path, "-journal"))?;
    remove_if_exists(path)
}

fn append(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use nimbo_core::FileId;

    use super::*;
    use crate::migrations::STEPS;
    use crate::testutil::{file, folder};
    use crate::{CacheDb, CacheError};

    const SECRET_NAME: &str = "Tax return 2025 (confidential).pdf";

    fn path_in(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("cache.db")
    }

    fn seed(db: &CacheDb) {
        db.set_state("root_id", "root").unwrap();
        db.upsert_files(&[
            folder("d", "Docs", Some("root")),
            file("t", SECRET_NAME, Some("d"), 100, 5),
        ])
        .unwrap();
    }

    fn assert_seeded(db: &CacheDb) {
        assert_eq!(db.file_count().unwrap(), 2);
        assert_eq!(
            db.get(&FileId::new("t")).unwrap().unwrap().name,
            SECRET_NAME
        );
        assert_eq!(db.state("root_id").unwrap().as_deref(), Some("root"));
    }

    fn contains(path: &Path, needle: &str) -> bool {
        let bytes = fs::read(path).unwrap();
        bytes
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// Everything the files on disk could leak: the main file and the log.
    fn leaks(path: &Path, needle: &str) -> bool {
        let wal = append(path, "-wal");
        contains(path, needle) || (wal.exists() && contains(&wal, needle))
    }

    #[test]
    fn an_encrypted_database_round_trips_and_hides_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        {
            let db = CacheDb::open_with_key(&path, Some(&key)).unwrap();
            seed(&db);
            assert_seeded(&db);
        }
        assert_eq!(DbFormat::of(&path).unwrap(), DbFormat::Encrypted);
        assert!(!leaks(&path, SECRET_NAME), "file name found on disk");
        assert!(!leaks(&path, "Docs"));

        let db = CacheDb::open_with_key(&path, Some(&key)).unwrap();
        assert_seeded(&db);
    }

    #[test]
    fn data_written_while_open_never_reaches_disk_in_the_clear() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        let db = CacheDb::open_with_key(&path, Some(&key)).unwrap();
        seed(&db);
        // Still open: the log file may hold uncheckpointed pages.
        assert!(!leaks(&path, SECRET_NAME));
        drop(db);
    }

    #[test]
    fn the_wrong_key_and_a_missing_key_are_distinct_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        seed(&CacheDb::open_with_key(&path, Some(&key)).unwrap());

        let other = AccountKey::generate().unwrap();
        assert!(matches!(
            CacheDb::open_with_key(&path, Some(&other)),
            Err(CacheError::WrongKey)
        ));
        assert!(matches!(CacheDb::open(&path), Err(CacheError::KeyRequired)));
    }

    #[test]
    fn a_key_for_a_plain_database_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        let key = AccountKey::generate().unwrap();
        assert!(matches!(
            CacheDb::open_with_key(&path, Some(&key)),
            Err(CacheError::NotEncrypted)
        ));
    }

    #[test]
    fn garbage_is_not_a_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        fs::write(&path, vec![0x5a; 8192]).unwrap();
        assert!(matches!(
            CacheDb::open(&path),
            Err(CacheError::KeyRequired | CacheError::NotADatabase)
        ));
    }

    #[test]
    fn plain_databases_still_open_without_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        assert_eq!(DbFormat::of(&path).unwrap(), DbFormat::Plain);
        assert_seeded(&CacheDb::open(&path).unwrap());
    }

    #[test]
    fn encrypt_then_reopen_with_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        let key = AccountKey::generate().unwrap();

        encrypt_in_place(&path, &key, |_| {}).unwrap();

        assert_eq!(DbFormat::of(&path).unwrap(), DbFormat::Encrypted);
        assert!(!leaks(&path, SECRET_NAME));
        assert!(matches!(CacheDb::open(&path), Err(CacheError::KeyRequired)));
        assert_seeded(&CacheDb::open_with_key(&path, Some(&key)).unwrap());
        assert!(!export_path(&path).exists());
    }

    #[test]
    fn decrypt_restores_a_plain_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        seed(&CacheDb::open_with_key(&path, Some(&key)).unwrap());

        decrypt_in_place(&path, &key, |_| {}).unwrap();

        assert_eq!(DbFormat::of(&path).unwrap(), DbFormat::Plain);
        assert_seeded(&CacheDb::open(&path).unwrap());
    }

    #[test]
    fn decrypting_with_the_wrong_key_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        seed(&CacheDb::open_with_key(&path, Some(&key)).unwrap());

        let other = AccountKey::generate().unwrap();
        assert!(matches!(
            decrypt_in_place(&path, &other, |_| {}),
            Err(CacheError::WrongKey)
        ));
        assert!(!export_path(&path).exists());
        assert_seeded(&CacheDb::open_with_key(&path, Some(&key)).unwrap());
    }

    #[test]
    fn encrypting_an_encrypted_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        seed(&CacheDb::open_with_key(&path, Some(&key)).unwrap());
        assert!(matches!(
            encrypt_in_place(&path, &key, |_| {}),
            Err(CacheError::KeyRequired)
        ));
        assert_seeded(&CacheDb::open_with_key(&path, Some(&key)).unwrap());
    }

    #[test]
    fn an_interrupted_export_leaves_the_original_valid() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        let key = AccountKey::generate().unwrap();

        // The export step finished but the process died before the rename.
        let temp = export_path(&path);
        export(&path, &temp, None, Some(&key), &mut |_| {}).unwrap();
        assert!(temp.exists());
        assert_eq!(DbFormat::of(&path).unwrap(), DbFormat::Plain);
        assert_seeded(&CacheDb::open(&path).unwrap());

        // And a half-written temp file (the process died mid-export).
        fs::write(&temp, b"partial").unwrap();
        assert_seeded(&CacheDb::open(&path).unwrap());

        // The next run discards the leftover and completes.
        encrypt_in_place(&path, &key, |_| {}).unwrap();
        assert!(!temp.exists());
        assert_seeded(&CacheDb::open_with_key(&path, Some(&key)).unwrap());
    }

    #[test]
    fn a_failing_export_cleans_up_and_keeps_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        let before = fs::read(&path).unwrap();

        // Another connection keeps the file busy on a database that is not a database at all.
        let broken = dir.path().join("broken.db");
        fs::write(&broken, vec![7u8; 4096]).unwrap();
        let key = AccountKey::generate().unwrap();
        assert!(encrypt_in_place(&broken, &key, |_| {}).is_err());
        assert!(!export_path(&broken).exists());

        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn the_write_ahead_log_is_folded_in() {
        let dir = tempfile::tempdir().unwrap();
        let live = path_in(&dir);
        // Committed rows that exist only in the log, as after a crash or kill.
        let mut conn = Connection::open(&live).unwrap();
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))
            .unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        crate::migrations::migrate(&mut conn).unwrap();
        crate::files::upsert_in(&conn, &[file("t", SECRET_NAME, Some("root"), 1, 1)]).unwrap();
        let crashed = tempfile::tempdir().unwrap();
        let copy = path_in(&crashed);
        for suffix in ["", "-wal", "-shm"] {
            let from = append(&live, suffix);
            if from.exists() {
                fs::copy(&from, append(&copy, suffix)).unwrap();
            }
        }
        drop(conn);
        assert!(append(&copy, "-wal").exists(), "the copy must carry a log");

        let key = AccountKey::generate().unwrap();
        encrypt_in_place(&copy, &key, |_| {}).unwrap();

        assert!(!append(&copy, "-wal").exists());
        assert!(!append(&copy, "-shm").exists());
        let db = CacheDb::open_with_key(&copy, Some(&key)).unwrap();
        assert_eq!(
            db.get(&FileId::new("t")).unwrap().unwrap().name,
            SECRET_NAME
        );
    }

    #[test]
    fn progress_ends_with_everything_done() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        {
            let db = CacheDb::open(&path).unwrap();
            let entries: Vec<_> = (0..2_000)
                .map(|n| file(&format!("f{n}"), &format!("name {n}"), Some("root"), n, 1))
                .collect();
            db.upsert_files(&entries).unwrap();
        }
        let key = AccountKey::generate().unwrap();
        let seen = Mutex::new(Vec::new());
        encrypt_in_place(&path, &key, |p| seen.lock().unwrap().push(p)).unwrap();

        let seen = seen.into_inner().unwrap();
        let last = seen.last().unwrap();
        assert!(last.total > 0);
        assert_eq!(last.done, last.total);
        assert!(seen.windows(2).all(|pair| pair[0].done <= pair[1].done));
        assert!(seen.iter().all(|p| p.done <= p.total));
    }

    #[test]
    fn migrations_run_on_an_encrypted_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();

        // A database from before the last migration, already encrypted.
        {
            let mut conn = Connection::open(&path).unwrap();
            conn.execute_batch(&key_pragma(&key).unwrap()).unwrap();
            rusqlite_migration::Migrations::from_slice(&STEPS[..1])
                .to_latest(&mut conn)
                .unwrap();
        }
        let db = CacheDb::open_with_key(&path, Some(&key)).unwrap();
        let version: i64 = db
            .read(|conn| Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?))
            .unwrap();
        assert_eq!(version, STEPS.len() as i64);
    }

    #[test]
    fn the_schema_version_survives_a_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        seed(&CacheDb::open(&path).unwrap());
        let key = AccountKey::generate().unwrap();
        encrypt_in_place(&path, &key, |_| {}).unwrap();
        decrypt_in_place(&path, &key, |_| {}).unwrap();
        let db = CacheDb::open(&path).unwrap();
        let version: i64 = db
            .read(|conn| Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?))
            .unwrap();
        assert_eq!(version, STEPS.len() as i64);
    }

    #[test]
    fn the_reader_connection_also_needs_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        let key = AccountKey::generate().unwrap();
        let db = CacheDb::open_with_key(&path, Some(&key)).unwrap();
        seed(&db);
        // Reads go through the reader connection.
        assert_eq!(db.file_count().unwrap(), 2);
        let cipher: String = db
            .read(|conn| Ok(conn.pragma_query_value(None, "cipher_version", |r| r.get(0))?))
            .unwrap();
        assert!(!cipher.is_empty());
    }
}
