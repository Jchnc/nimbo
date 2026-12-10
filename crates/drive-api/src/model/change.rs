//! The `Change` resource.

use jiff::Timestamp;
use nimbo_core::{DriveId, FileId};
use serde::Deserialize;

use super::file::DriveFile;

/// Kind of resource a change refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeType {
    File,
    Drive,
    #[serde(other)]
    Unknown,
}

/// A modification to a file or shared drive.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub change_type: Option<ChangeType>,
    /// Whether the item was deleted or the user lost access to it.
    #[serde(default)]
    pub removed: bool,
    pub file_id: Option<FileId>,
    pub drive_id: Option<DriveId>,
    pub time: Option<Timestamp>,
    /// New state of the file; absent when [`removed`](Self::removed).
    pub file: Option<DriveFile>,
}

/// One page of a `changes.list` response.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangesPage {
    #[serde(default)]
    pub changes: Vec<Change>,
    /// Present while more pages remain.
    pub next_page_token: Option<String>,
    /// Present on the last page; store it to resume later.
    pub new_start_page_token: Option<String>,
}
