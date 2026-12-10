//! Persistence of the transfer queue (the `transfers` table).
//!
//! This is a plain store: the transfer engine owns the state machine and
//! decides when to call which method.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use nimbo_core::FileId;
use rusqlite::types::Type;
use rusqlite::{OptionalExtension, Row, params};

use crate::{CacheDb, CacheError, Result, sql};

/// Row identifier of a stored transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TransferId(pub i64);

/// Direction of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferKind {
    Upload,
    Download,
}

impl TransferKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Download => "download",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "upload" => Some(Self::Upload),
            "download" => Some(Self::Download),
            _ => None,
        }
    }
}

/// Lifecycle state of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferStatus {
    Queued,
    Active,
    Paused,
    Done,
    Error,
    Canceled,
}

impl TransferStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Error => "error",
            Self::Canceled => "canceled",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            Self::Queued,
            Self::Active,
            Self::Paused,
            Self::Done,
            Self::Error,
            Self::Canceled,
        ]
        .into_iter()
        .find(|status| status.as_str() == name)
    }
}

/// Values needed to enqueue a transfer. It starts as [`TransferStatus::Queued`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTransfer {
    pub kind: TransferKind,
    pub local_path: PathBuf,
    /// Destination folder of an upload.
    pub remote_parent_id: Option<FileId>,
    /// Source file of a download; for an upload, set once Drive created it.
    pub remote_file_id: Option<FileId>,
    pub name: String,
    pub total_bytes: Option<u64>,
}

/// A stored transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRecord {
    pub id: TransferId,
    pub kind: TransferKind,
    pub local_path: PathBuf,
    pub remote_parent_id: Option<FileId>,
    pub remote_file_id: Option<FileId>,
    pub name: String,
    pub total_bytes: Option<u64>,
    pub done_bytes: u64,
    /// Resumable-upload session URL; treat as a credential and never log it.
    pub session_uri: Option<String>,
    pub status: TransferStatus,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

fn conversion_error(idx: usize, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, message.into())
}

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<TransferRecord> {
    let kind: String = row.get(1)?;
    let status: String = row.get(9)?;
    let timestamp = |idx: usize| -> rusqlite::Result<Timestamp> {
        Timestamp::from_millisecond(row.get(idx)?).map_err(|e| conversion_error(idx, e.to_string()))
    };
    let count = |idx: usize| -> rusqlite::Result<Option<u64>> {
        Ok(row
            .get::<_, Option<i64>>(idx)?
            .and_then(|n| u64::try_from(n).ok()))
    };
    Ok(TransferRecord {
        id: TransferId(row.get(0)?),
        kind: TransferKind::from_name(&kind)
            .ok_or_else(|| conversion_error(1, format!("unknown transfer kind {kind:?}")))?,
        local_path: PathBuf::from(row.get::<_, String>(2)?),
        remote_parent_id: row.get::<_, Option<String>>(3)?.map(FileId::from),
        remote_file_id: row.get::<_, Option<String>>(4)?.map(FileId::from),
        name: row.get(5)?,
        total_bytes: count(6)?,
        done_bytes: count(7)?.unwrap_or(0),
        session_uri: row.get(8)?,
        status: TransferStatus::from_name(&status)
            .ok_or_else(|| conversion_error(9, format!("unknown transfer status {status:?}")))?,
        error: row.get(10)?,
        created_at: timestamp(11)?,
        updated_at: timestamp(12)?,
    })
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| CacheError::NonUtf8Path(path.to_owned()))
}

fn to_sql_int(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl CacheDb {
    /// Stores a new queued transfer and returns its id.
    pub fn insert_transfer(&self, transfer: &NewTransfer) -> Result<TransferId> {
        let path = utf8(&transfer.local_path)?;
        self.write(|conn| {
            conn.prepare_cached(sql::INSERT_TRANSFER)?.execute(params![
                transfer.kind.as_str(),
                path,
                transfer.remote_parent_id.as_ref().map(FileId::as_str),
                transfer.remote_file_id.as_ref().map(FileId::as_str),
                transfer.name,
                transfer.total_bytes.map(to_sql_int),
                TransferStatus::Queued.as_str(),
                Timestamp::now().as_millisecond(),
            ])?;
            Ok(TransferId(conn.last_insert_rowid()))
        })
    }

    /// Loads one transfer.
    pub fn transfer(&self, id: TransferId) -> Result<Option<TransferRecord>> {
        self.read(|conn| {
            let sql = format!(
                "SELECT {} FROM transfers WHERE id = ?1",
                sql::TRANSFER_COLUMNS
            );
            Ok(conn
                .prepare_cached(&sql)?
                .query_row([id.0], record_from_row)
                .optional()?)
        })
    }

    /// Records progress. A `session_uri` of `None` keeps the stored one.
    pub fn update_transfer_progress(
        &self,
        id: TransferId,
        done_bytes: u64,
        session_uri: Option<&str>,
    ) -> Result<()> {
        self.write(|conn| {
            conn.prepare_cached(sql::UPDATE_TRANSFER_PROGRESS)?
                .execute(params![
                    id.0,
                    to_sql_int(done_bytes),
                    session_uri,
                    Timestamp::now().as_millisecond()
                ])?;
            Ok(())
        })
    }

    /// Sets the status, replacing the stored error message with `error`.
    pub fn set_transfer_status(
        &self,
        id: TransferId,
        status: TransferStatus,
        error: Option<&str>,
    ) -> Result<()> {
        self.write(|conn| {
            conn.prepare_cached(sql::UPDATE_TRANSFER_STATUS)?
                .execute(params![
                    id.0,
                    status.as_str(),
                    error,
                    Timestamp::now().as_millisecond()
                ])?;
            Ok(())
        })
    }

    /// Records the Drive id of the file an upload created.
    pub fn set_transfer_remote_file(&self, id: TransferId, file: &FileId) -> Result<()> {
        self.write(|conn| {
            conn.prepare_cached(sql::UPDATE_TRANSFER_REMOTE_FILE)?
                .execute(params![
                    id.0,
                    file.as_str(),
                    Timestamp::now().as_millisecond()
                ])?;
            Ok(())
        })
    }

    /// Transfers that are neither `done` nor `canceled`, oldest first. Failed
    /// ones are included so the user can retry them after a restart.
    pub fn list_unfinished_transfers(&self) -> Result<Vec<TransferRecord>> {
        self.read(|conn| {
            let sql = format!(
                "SELECT {} FROM transfers WHERE status NOT IN (?1, ?2) ORDER BY id",
                sql::TRANSFER_COLUMNS
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let rows = stmt.query_map(
                [
                    TransferStatus::Done.as_str(),
                    TransferStatus::Canceled.as_str(),
                ],
                record_from_row,
            )?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Removes a transfer record.
    pub fn delete_transfer(&self, id: TransferId) -> Result<()> {
        self.write(|conn| {
            conn.prepare_cached(sql::DELETE_TRANSFER)?.execute([id.0])?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::open_temp;

    fn upload() -> NewTransfer {
        NewTransfer {
            kind: TransferKind::Upload,
            local_path: PathBuf::from("C:/data/big.iso"),
            remote_parent_id: Some(FileId::new("folder")),
            remote_file_id: None,
            name: "big.iso".into(),
            total_bytes: Some(1 << 33),
        }
    }

    #[test]
    fn insert_then_read_back() {
        let (_dir, db) = open_temp();
        let id = db.insert_transfer(&upload()).unwrap();
        let record = db.transfer(id).unwrap().unwrap();
        assert_eq!(record.status, TransferStatus::Queued);
        assert_eq!(record.kind, TransferKind::Upload);
        assert_eq!(record.total_bytes, Some(1 << 33));
        assert_eq!(record.done_bytes, 0);
        assert_eq!(record.local_path, PathBuf::from("C:/data/big.iso"));
        assert_eq!(record.created_at, record.updated_at);
    }

    #[test]
    fn progress_keeps_session_uri_when_none() {
        let (_dir, db) = open_temp();
        let id = db.insert_transfer(&upload()).unwrap();
        db.update_transfer_progress(id, 100, Some("https://session/1"))
            .unwrap();
        db.update_transfer_progress(id, 200, None).unwrap();
        let record = db.transfer(id).unwrap().unwrap();
        assert_eq!(record.done_bytes, 200);
        assert_eq!(record.session_uri.as_deref(), Some("https://session/1"));
    }

    #[test]
    fn unfinished_excludes_done_and_canceled() {
        let (_dir, db) = open_temp();
        let ids: Vec<_> = (0..5)
            .map(|_| db.insert_transfer(&upload()).unwrap())
            .collect();
        db.set_transfer_status(ids[0], TransferStatus::Done, None)
            .unwrap();
        db.set_transfer_status(ids[1], TransferStatus::Canceled, None)
            .unwrap();
        db.set_transfer_status(ids[2], TransferStatus::Error, Some("boom"))
            .unwrap();
        db.set_transfer_status(ids[3], TransferStatus::Paused, None)
            .unwrap();

        let unfinished = db.list_unfinished_transfers().unwrap();
        let got: Vec<_> = unfinished.iter().map(|t| t.id).collect();
        assert_eq!(got, [ids[2], ids[3], ids[4]]);
        assert_eq!(unfinished[0].error.as_deref(), Some("boom"));
    }

    #[test]
    fn status_change_clears_error_and_delete_removes() {
        let (_dir, db) = open_temp();
        let id = db.insert_transfer(&upload()).unwrap();
        db.set_transfer_status(id, TransferStatus::Error, Some("x"))
            .unwrap();
        db.set_transfer_status(id, TransferStatus::Active, None)
            .unwrap();
        assert_eq!(db.transfer(id).unwrap().unwrap().error, None);
        db.set_transfer_remote_file(id, &FileId::new("new"))
            .unwrap();
        assert_eq!(
            db.transfer(id).unwrap().unwrap().remote_file_id,
            Some(FileId::new("new"))
        );
        db.delete_transfer(id).unwrap();
        assert!(db.transfer(id).unwrap().is_none());
    }
}
