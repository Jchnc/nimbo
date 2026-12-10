//! Typed access to the `sync_state` key/value table.

use jiff::Timestamp;
use nimbo_core::FileId;
use rusqlite::{Connection, OptionalExtension};

use crate::{CacheDb, CacheError, Result, sql};

/// Keys stored in `sync_state`.
pub mod keys {
    /// Id of My Drive's root folder.
    pub const ROOT_ID: &str = "root_id";
    /// `changes.list` token to resume from.
    pub const START_PAGE_TOKEN: &str = "start_page_token";
    /// `"1"` once the first full listing has completed.
    pub const INITIAL_SYNC_DONE: &str = "initial_sync_done";
    /// RFC 3339 time of the last successful sync.
    pub const LAST_SYNC_AT: &str = "last_sync_at";
}

pub(crate) fn get_in(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(sql::GET_STATE)?
        .query_row([key], |row| row.get(0))
        .optional()?)
}

pub(crate) fn set_in(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.prepare_cached(sql::SET_STATE)?.execute([key, value])?;
    Ok(())
}

pub(crate) fn delete_in(conn: &Connection, key: &str) -> Result<()> {
    conn.prepare_cached(sql::DELETE_STATE)?.execute([key])?;
    Ok(())
}

impl CacheDb {
    /// Reads a raw `sync_state` value.
    pub fn state(&self, key: &str) -> Result<Option<String>> {
        self.read(|conn| get_in(conn, key))
    }

    /// Writes a raw `sync_state` value.
    pub fn set_state(&self, key: &str, value: &str) -> Result<()> {
        self.write(|conn| set_in(conn, key, value))
    }

    /// Id of My Drive's root folder, once known.
    pub fn root_id(&self) -> Result<Option<FileId>> {
        Ok(self.state(keys::ROOT_ID)?.map(FileId::from))
    }

    /// The stored `changes.list` token.
    pub fn start_page_token(&self) -> Result<Option<String>> {
        self.state(keys::START_PAGE_TOKEN)
    }

    /// Whether the first full listing has completed.
    pub fn is_initial_sync_done(&self) -> Result<bool> {
        Ok(self.state(keys::INITIAL_SYNC_DONE)?.as_deref() == Some("1"))
    }

    /// Time of the last successful sync, if any.
    pub fn last_sync_at(&self) -> Result<Option<Timestamp>> {
        self.state(keys::LAST_SYNC_AT)?
            .map(|text| {
                text.parse()
                    .map_err(|_| CacheError::Corrupt(format!("last_sync_at: {text}")))
            })
            .transpose()
    }

    /// Atomically records a finished initial sync: stores `token`, the
    /// completion flag and the sync time.
    pub fn finish_initial_sync(&self, token: &str) -> Result<()> {
        self.write(|conn| {
            let tx = conn.transaction()?;
            set_in(&tx, keys::START_PAGE_TOKEN, token)?;
            set_in(&tx, keys::INITIAL_SYNC_DONE, "1")?;
            set_in(&tx, keys::LAST_SYNC_AT, &Timestamp::now().to_string())?;
            Ok(tx.commit()?)
        })
    }

    /// Drops every cached file and the sync progress, keeping the root id.
    /// Used when Drive invalidates the stored change token.
    pub fn reset_sync(&self) -> Result<()> {
        self.write(|conn| {
            let tx = conn.transaction()?;
            tx.execute(sql::CLEAR_FILES, [])?;
            delete_in(&tx, keys::START_PAGE_TOKEN)?;
            delete_in(&tx, keys::INITIAL_SYNC_DONE)?;
            Ok(tx.commit()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::testutil::open_temp;

    #[test]
    fn round_trips_state() {
        let (_dir, db) = open_temp();
        assert_eq!(db.root_id().unwrap(), None);
        db.set_state("root_id", "r").unwrap();
        assert_eq!(db.root_id().unwrap().unwrap().as_str(), "r");
        db.set_state("root_id", "r2").unwrap();
        assert_eq!(db.root_id().unwrap().unwrap().as_str(), "r2");
    }

    #[test]
    fn finishing_initial_sync_sets_all_keys() {
        let (_dir, db) = open_temp();
        assert!(!db.is_initial_sync_done().unwrap());
        db.finish_initial_sync("tok").unwrap();
        assert!(db.is_initial_sync_done().unwrap());
        assert_eq!(db.start_page_token().unwrap().as_deref(), Some("tok"));
        assert!(db.last_sync_at().unwrap().is_some());
    }

    #[test]
    fn reset_keeps_root_but_drops_progress() {
        let (_dir, db) = open_temp();
        db.set_state("root_id", "r").unwrap();
        db.finish_initial_sync("tok").unwrap();
        db.reset_sync().unwrap();
        assert!(!db.is_initial_sync_done().unwrap());
        assert_eq!(db.start_page_token().unwrap(), None);
        assert!(db.root_id().unwrap().is_some());
    }
}
