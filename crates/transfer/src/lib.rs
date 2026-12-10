//! Transfer queue, resumable uploads, ranged downloads and session persistence.
//!
//! [`TransferManager`] owns a global queue with bounded concurrency. Uploads
//! larger than the simple-upload limit use a resumable session, downloads of
//! large files are split into parallel ranges, and Google-native files are
//! exported. Every transfer is mirrored into a [`SessionStore`] so it resumes
//! after a restart. The UI observes the queue through
//! [`TransferManager::subscribe`] (see [`event`]).

mod config;
mod content;
mod download;
mod error;
pub mod event;
mod job;
mod manager;
mod md5;
mod net;
mod progress;
mod queue;
mod store;
mod upload;

pub use config::{CHUNK_UNIT, ChunkSize, ManagerConfig};
pub use content::{ContentSource, ContentStream};
pub use download::numbered_name;
pub use error::{StoreError, TransferError};
pub use event::{QueueSnapshot, TransferEvent, TransferSnapshot};
pub use manager::TransferManager;
pub use store::{
    MemoryStore, SessionStore, TransferId, TransferKind, TransferRecord, TransferStatus,
};
