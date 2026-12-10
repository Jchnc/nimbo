//! Development aid: run the app against a prepared cache database instead of
//! a signed-in account. Set `NIMBO_FIXTURE_DB` to the path of a `cache.db`
//! (see `cargo run -p nimbo --example make_fixture`). Nothing is synced and
//! no request reaches Drive. Compiled into debug builds only.

use std::path::PathBuf;

use nimbo_core::AccountId;
use nimbo_drive_api::model::StorageQuota;

use crate::accounts::Account;

const ENV_VAR: &str = "NIMBO_FIXTURE_DB";
const TIB: u64 = 1 << 40;

/// The fixture database to open, when the variable names an existing file.
pub fn db_path() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(ENV_VAR)?);
    if path.is_file() {
        Some(path)
    } else {
        tracing::warn!(path = %path.display(), "{ENV_VAR} does not name a file; ignoring it");
        None
    }
}

/// The signed-in account the fixture pretends to be.
pub fn account() -> Account {
    Account {
        id: AccountId::new("fixture"),
        name: "Jhon D.".to_owned(),
        email: "jhon@gmail.com".to_owned(),
        avatar_url: None,
    }
}

/// A quota of 1.24 of 2 TB.
pub fn quota() -> StorageQuota {
    StorageQuota {
        limit: Some(2 * TIB),
        usage: Some(TIB * 124 / 100),
        usage_in_drive: None,
        usage_in_drive_trash: None,
    }
}

const LATENCY_VAR: &str = "NIMBO_DEBUG_LATENCY_MS";

/// Artificial delay added to every job on the services runtime, to look at
/// loading states that are normally too fast to see. Set `NIMBO_DEBUG_LATENCY_MS`
/// to a number of milliseconds.
pub fn latency() -> Option<std::time::Duration> {
    let millis = std::env::var(LATENCY_VAR).ok()?.trim().parse().ok()?;
    Some(std::time::Duration::from_millis(millis))
}
