//! Single-request multipart upload for small files.

use bytes::{BufMut, Bytes, BytesMut};
use nimbo_drive_api::model::{DriveFile, FILE_FIELDS};
use rand::RngExt;
use reqwest::header::CONTENT_TYPE;

use super::{complete, metadata};
use crate::error::TransferError;
use crate::job::{Job, Outcome};
use crate::md5::hex_of;
use crate::net::{network_error, upload_url};

pub(super) async fn run(job: &Job, length: u64) -> Result<Outcome, TransferError> {
    if job.pause_requested() {
        return Ok(Outcome::Paused);
    }
    let record = job.record()?;
    let data = tokio::fs::read(&record.local_path)
        .await
        .map_err(|source| TransferError::io(&record.local_path, source))?;
    let local_md5 = hex_of(&data);

    let boundary = format!("nimbo-{:032x}", rand::rng().random::<u128>());
    let content_type = format!("multipart/related; boundary={boundary}");
    let body = multipart_body(&boundary, &metadata(job)?, &data);
    let url = upload_url(
        &job.client,
        &["files"],
        &[
            ("uploadType", "multipart"),
            ("supportsAllDrives", "true"),
            ("fields", FILE_FIELDS),
        ],
    )?;

    let response = job
        .client
        .send_authorized(|http| {
            http.post(url.clone())
                .header(CONTENT_TYPE, content_type.as_str())
                .body(body.clone())
        })
        .await?;
    let bytes = response.bytes().await.map_err(network_error)?;
    let file: DriveFile = serde_json::from_slice(&bytes).map_err(|error| {
        TransferError::Protocol(format!("undecodable upload response: {error}"))
    })?;

    job.progress(length);
    complete(job, &file, &local_md5)
}

/// A `multipart/related` body: JSON metadata followed by the media.
fn multipart_body(boundary: &str, metadata: &[u8], media: &[u8]) -> Bytes {
    let mut body = BytesMut::with_capacity(metadata.len() + media.len() + 256);
    body.put_slice(
        format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes(),
    );
    body.put_slice(metadata);
    body.put_slice(
        format!("\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    body.put_slice(media);
    body.put_slice(format!("\r\n--{boundary}--").as_bytes());
    body.freeze()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_wraps_metadata_and_media() {
        let body = multipart_body("B", b"{}", b"data");
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.starts_with("--B\r\nContent-Type: application/json"));
        assert!(text.contains("\r\n\r\n{}\r\n--B\r\n"));
        assert!(text.ends_with("\r\n\r\ndata\r\n--B--"));
    }
}
