//! The `About` resource.

use serde::Deserialize;

use super::serde_util::opt_u64;

/// Account information and storage quota from `about.get`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub user: User,
    pub storage_quota: StorageQuota,
}

/// The signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub display_name: Option<String>,
    pub email_address: Option<String>,
    pub photo_link: Option<String>,
}

/// Storage usage in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageQuota {
    /// Total allowance; `None` for unlimited storage.
    #[serde(default, deserialize_with = "opt_u64")]
    pub limit: Option<u64>,
    #[serde(default, deserialize_with = "opt_u64")]
    pub usage: Option<u64>,
    #[serde(default, deserialize_with = "opt_u64")]
    pub usage_in_drive: Option<u64>,
    #[serde(default, deserialize_with = "opt_u64")]
    pub usage_in_drive_trash: Option<u64>,
}
