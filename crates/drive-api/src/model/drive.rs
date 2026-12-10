//! The shared `Drive` resource.

use nimbo_core::DriveId;
use serde::Deserialize;

/// A shared drive. Its id doubles as the id of its root folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedDrive {
    pub id: DriveId,
    #[serde(default)]
    pub name: String,
}

/// One page of a `drives.list` response.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveList {
    #[serde(default)]
    pub drives: Vec<SharedDrive>,
    pub next_page_token: Option<String>,
}
