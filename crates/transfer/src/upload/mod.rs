//! Uploads: a multipart request for small files, a resumable session for
//! larger ones, and folder mirroring.

mod folder;
mod reader;
mod resumable;
mod simple;

use std::path::Path;

use bytes::Bytes;
use nimbo_drive_api::model::DriveFile;
use serde_json::json;

use crate::error::TransferError;
use crate::job::{Job, Outcome};

pub(crate) use folder::mirror_tree;

/// Runs an upload until it finishes or is paused.
pub(crate) async fn run(job: &Job) -> Result<Outcome, TransferError> {
    let record = job.record()?;
    let length = tokio::fs::metadata(&record.local_path)
        .await
        .map_err(|source| TransferError::io(&record.local_path, source))?
        .len();
    if length != record.total_bytes {
        // The file changed since it was queued: any saved session is stale.
        job.update(|record| {
            record.total_bytes = length;
            record.done_bytes = 0;
            record.session_uri = None;
        });
    }
    if length <= job.config.simple_upload_max {
        simple::run(job, length).await
    } else {
        resumable::run(job, length).await
    }
}

/// The display name of a local path.
pub(crate) fn file_name(path: &Path) -> Result<String, TransferError> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| TransferError::Unsupported(format!("{} has no file name", path.display())))
}

/// JSON metadata of the file to create.
fn metadata(job: &Job) -> Result<Bytes, TransferError> {
    let record = job.record()?;
    let mut body = json!({ "name": record.name });
    if let Some(parent) = &record.remote_parent_id {
        body["parents"] = json!([parent.as_str()]);
    }
    serde_json::to_vec(&body)
        .map(Bytes::from)
        .map_err(|error| TransferError::Protocol(error.to_string()))
}

/// Checks Drive's MD5 against `local_md5` and records the created file.
fn complete(job: &Job, file: &DriveFile, local_md5: &str) -> Result<Outcome, TransferError> {
    let md5_verified = match &file.md5_checksum {
        Some(remote) if !remote.eq_ignore_ascii_case(local_md5) => {
            return Err(TransferError::ChecksumMismatch {
                expected: remote.clone(),
                actual: local_md5.to_owned(),
            });
        }
        Some(_) => true,
        None => false,
    };
    job.update(|record| {
        record.remote_file_id = Some(file.id.clone());
        record.session_uri = None;
    });
    Ok(Outcome::Done { md5_verified })
}
