//! Recreating a local directory tree in Drive.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use nimbo_core::FileId;
use nimbo_drive_api::DriveClient;

use super::file_name;
use crate::error::TransferError;

/// A file to upload and the Drive folder it belongs in.
#[derive(Debug)]
pub(crate) struct PlannedFile {
    pub path: PathBuf,
    pub parent: FileId,
}

/// Creates a Drive folder for `root` and for every directory below it, and
/// returns the files found, each with its folder's id.
///
/// Folders are created parents-first, one request at a time, in name order.
/// Symbolic links are not followed.
pub(crate) async fn mirror_tree(
    client: &DriveClient,
    root: &Path,
    parent: &FileId,
) -> Result<Vec<PlannedFile>, TransferError> {
    let top = client.folder_create(&file_name(root)?, parent).await?;
    let mut pending = VecDeque::from([(root.to_owned(), top.id)]);
    let mut files = Vec::new();

    while let Some((directory, folder)) = pending.pop_front() {
        for (name, path, is_dir) in list(&directory).await? {
            if is_dir {
                let created = client.folder_create(&name, &folder).await?;
                pending.push_back((path, created.id));
            } else {
                files.push(PlannedFile {
                    path,
                    parent: folder.clone(),
                });
            }
        }
    }
    Ok(files)
}

/// Sorted `(name, path, is_dir)` of the regular files and directories in `dir`.
async fn list(dir: &Path) -> Result<Vec<(String, PathBuf, bool)>, TransferError> {
    let io = |source| TransferError::io(dir, source);
    let mut entries = tokio::fs::read_dir(dir).await.map_err(io)?;
    let mut found = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(io)? {
        let kind = entry.file_type().await.map_err(io)?;
        if kind.is_dir() || kind.is_file() {
            found.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
                kind.is_dir(),
            ));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}
