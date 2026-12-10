//! Per-account SQLite metadata cache and incremental sync through the Changes API.
//!
//! [`CacheDb`] answers every listing the UI needs from local data;
//! [`SyncEngine`] keeps it current in the background and reports what changed
//! through [`SyncEvent`]s. Optimistic edits and the transfer queue persist in
//! the same database; [`CacheDb`] implements [`nimbo_transfer::SessionStore`].

mod cleanup;
mod crypto;
mod db;
mod error;
mod events;
mod files;
mod migrations;
mod queries;
mod session_store;
mod sql;
mod state;
mod sync;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod testutil;

pub use cleanup::DuplicateGroup;
pub use crypto::{DbFormat, ExportProgress, decrypt_in_place, encrypt_in_place};
pub use db::CacheDb;
pub use error::{CacheError, Result, SyncError};
pub use events::SyncEvent;
pub use files::AppliedChanges;
pub use queries::{DEFAULT_RECENT_LIMIT, FolderRow, ListOptions};
pub use state::keys as state_keys;
pub use sync::{SyncConfig, SyncEngine};
