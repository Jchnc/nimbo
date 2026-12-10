//! Typed Drive API resources.

mod about;
mod change;
mod drive;
mod file;
mod permission;
mod serde_util;

pub use about::{About, StorageQuota, User};
pub use change::{Change, ChangeType, ChangesPage};
pub use drive::{DriveList, SharedDrive};
pub use file::{DriveFile, FILE_FIELDS, FilePage, Owner, ShortcutDetails};
pub(crate) use permission::PermissionPage;
pub use permission::{NewPermission, Permission, PermissionTarget, Role};
