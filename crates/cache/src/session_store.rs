//! Persistence of the transfer queue: [`CacheDb`] as the transfer engine's
//! [`SessionStore`], backed by the `transfers` table.
//!
//! Ids are allocated by the transfer manager, which resumes numbering after
//! the highest restored one, so the table never generates ids itself.

use std::path::PathBuf;

use futures::future::BoxFuture;
use jiff::Timestamp;
use nimbo_core::FileId;
use nimbo_transfer::{
    SessionStore, StoreError, TransferId, TransferKind, TransferRecord, TransferStatus,
};
use rusqlite::types::Type;
use rusqlite::{Row, params};

use crate::{CacheDb, CacheError, Result, sql};

impl SessionStore for CacheDb {
    fn load_all(&self) -> BoxFuture<'_, std::result::Result<Vec<TransferRecord>, StoreError>> {
        Box::pin(async move {
            self.call(CacheDb::load_transfers)
                .await
                .map_err(StoreError::new)
        })
    }

    fn save<'a>(
        &'a self,
        record: &'a TransferRecord,
    ) -> BoxFuture<'a, std::result::Result<(), StoreError>> {
        Box::pin(async move {
            let record = record.clone();
            self.call(move |db| db.save_transfer(&record))
                .await
                .map_err(StoreError::new)
        })
    }

    fn remove(&self, id: TransferId) -> BoxFuture<'_, std::result::Result<(), StoreError>> {
        Box::pin(async move {
            self.call(move |db| db.remove_transfer(id))
                .await
                .map_err(StoreError::new)
        })
    }
}

impl CacheDb {
    fn load_transfers(&self) -> Result<Vec<TransferRecord>> {
        self.read(|conn| {
            let sql = format!(
                "SELECT {} FROM transfers ORDER BY id",
                sql::TRANSFER_COLUMNS
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let rows = stmt.query_map([], record_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    fn save_transfer(&self, record: &TransferRecord) -> Result<()> {
        let path = record
            .local_path
            .to_str()
            .ok_or_else(|| CacheError::NonUtf8Path(record.local_path.clone()))?;
        let id = to_sql_int(record.id.0)?;
        let total_bytes = to_sql_int(record.total_bytes)?;
        let done_bytes = to_sql_int(record.done_bytes)?;
        self.write(|conn| {
            conn.prepare_cached(sql::UPSERT_TRANSFER)?.execute(params![
                id,
                record.kind.as_str(),
                path,
                record.remote_parent_id.as_ref().map(FileId::as_str),
                record.remote_file_id.as_ref().map(FileId::as_str),
                record.name,
                total_bytes,
                done_bytes,
                record.session_uri,
                record.status.as_str(),
                record.error,
                record.created_at.as_millisecond(),
                record.updated_at.as_millisecond(),
            ])?;
            Ok(())
        })
    }

    fn remove_transfer(&self, id: TransferId) -> Result<()> {
        let id = to_sql_int(id.0)?;
        self.write(|conn| {
            conn.prepare_cached(sql::DELETE_TRANSFER)?.execute([id])?;
            Ok(())
        })
    }
}

fn to_sql_int(value: u64) -> Result<i64> {
    i64::try_from(value)
        .map_err(|_| CacheError::Corrupt(format!("{value} does not fit a SQLite integer")))
}

fn conversion_error(idx: usize, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, message.into())
}

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<TransferRecord> {
    let kind: String = row.get(1)?;
    let status: String = row.get(9)?;
    let count = |idx: usize| -> rusqlite::Result<u64> {
        let value: Option<i64> = row.get(idx)?;
        u64::try_from(value.unwrap_or(0))
            .map_err(|_| conversion_error(idx, "negative byte count".to_owned()))
    };
    let timestamp = |idx: usize| -> rusqlite::Result<Timestamp> {
        Timestamp::from_millisecond(row.get(idx)?).map_err(|e| conversion_error(idx, e.to_string()))
    };
    Ok(TransferRecord {
        id: TransferId(count(0)?),
        kind: TransferKind::parse(&kind)
            .ok_or_else(|| conversion_error(1, format!("unknown transfer kind {kind:?}")))?,
        local_path: PathBuf::from(row.get::<_, String>(2)?),
        remote_parent_id: row.get::<_, Option<String>>(3)?.map(FileId::from),
        remote_file_id: row.get::<_, Option<String>>(4)?.map(FileId::from),
        name: row.get(5)?,
        total_bytes: count(6)?,
        done_bytes: count(7)?,
        session_uri: row.get(8)?,
        status: TransferStatus::parse(&status)
            .ok_or_else(|| conversion_error(9, format!("unknown transfer status {status:?}")))?,
        error: row.get(10)?,
        created_at: timestamp(11)?,
        updated_at: timestamp(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{open_temp, secs};

    fn record(id: u64) -> TransferRecord {
        TransferRecord {
            id: TransferId(id),
            kind: TransferKind::Download,
            local_path: PathBuf::from("C:/data/big.iso"),
            remote_parent_id: Some(FileId::new("folder")),
            remote_file_id: Some(FileId::new("file")),
            name: "big.iso".to_owned(),
            total_bytes: 1 << 33,
            done_bytes: 12_345,
            session_uri: Some(r#"{"parts":[[0,100],[200,300]]}"#.to_owned()),
            status: TransferStatus::Error,
            error: Some("disk full".to_owned()),
            created_at: Timestamp::from_millisecond(1_700_000_000_123).unwrap(),
            updated_at: Timestamp::from_millisecond(1_700_000_999_456).unwrap(),
        }
    }

    fn minimal(id: u64) -> TransferRecord {
        TransferRecord {
            kind: TransferKind::Upload,
            remote_parent_id: None,
            remote_file_id: None,
            total_bytes: 0,
            done_bytes: 0,
            session_uri: None,
            status: TransferStatus::Queued,
            error: None,
            created_at: secs(1),
            updated_at: secs(1),
            ..record(id)
        }
    }

    #[tokio::test]
    async fn round_trips_every_field() {
        let (_dir, db) = open_temp();
        for original in [record(7), minimal(8)] {
            db.save(&original).await.unwrap();
        }
        assert_eq!(db.load_all().await.unwrap(), [record(7), minimal(8)]);
    }

    #[tokio::test]
    async fn save_replaces_the_row_with_the_same_id() {
        let (_dir, db) = open_temp();
        db.save(&minimal(3)).await.unwrap();
        db.save(&minimal(4)).await.unwrap();

        let mut updated = record(3);
        updated.created_at = secs(1);
        db.save(&updated).await.unwrap();

        let stored = db.load_all().await.unwrap();
        assert_eq!(stored, [updated, minimal(4)]);
    }

    #[tokio::test]
    async fn remove_deletes_and_tolerates_unknown_ids() {
        let (_dir, db) = open_temp();
        db.save(&minimal(1)).await.unwrap();
        db.save(&minimal(2)).await.unwrap();
        db.remove(TransferId(1)).await.unwrap();
        db.remove(TransferId(99)).await.unwrap();
        assert_eq!(db.load_all().await.unwrap(), [minimal(2)]);
    }

    #[tokio::test]
    async fn ids_beyond_sqlite_integers_are_rejected() {
        let (_dir, db) = open_temp();
        assert!(db.save(&minimal(u64::MAX)).await.is_err());
    }
}
