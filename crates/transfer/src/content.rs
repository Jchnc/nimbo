//! Reading remote content on demand, without a transfer record or a local
//! file: the bytes of a file from any offset, and exports of Google-native
//! documents. This is what serves files dragged out of the window.

use bytes::Bytes;
use nimbo_config::Export;
use nimbo_core::FileId;
use nimbo_drive_api::DriveClient;
use reqwest::header::{ACCEPT_ENCODING, RANGE};
use reqwest::{Response, StatusCode};
use tracing::debug;
use url::Url;

use crate::download::{is_native, local_name, target_for};
use crate::error::TransferError;
use crate::net::{api_url, network_error};

/// Opens streams over Drive files. Cheap to clone.
#[derive(Debug, Clone)]
pub struct ContentSource {
    client: DriveClient,
    export: Export,
}

impl ContentSource {
    pub(crate) fn new(client: DriveClient, export: Export) -> Self {
        Self { client, export }
    }

    /// Whether `mime_type` is a Google-native document, which is exported
    /// (and so has no size up front) instead of downloaded.
    pub fn is_exported(mime_type: &str) -> bool {
        is_native(mime_type)
    }

    /// The name a file is saved under: safe for the file system, with the
    /// configured export extension added to Google-native documents.
    pub fn file_name(&self, name: &str, mime_type: &str) -> Result<String, TransferError> {
        local_name(name, mime_type, &self.export)
    }

    /// Streams the bytes of the regular file `id` from `offset` to its end.
    pub async fn open(&self, id: &FileId, offset: u64) -> Result<ContentStream, TransferError> {
        let url = api_url(
            &self.client,
            &["files", id.as_str()],
            &[("alt", "media"), ("supportsAllDrives", "true")],
        )?;
        let stream = ContentStream {
            client: self.client.clone(),
            url,
            position: offset,
            response: None,
            chunk: Bytes::new(),
        };
        stream.connect().await
    }

    /// The Google-native document `id` exported in the configured format.
    /// Drive limits exports to 10 MB, so they are read whole.
    pub async fn export(&self, id: &FileId, mime_type: &str) -> Result<Bytes, TransferError> {
        let target = target_for(mime_type, &self.export)?;
        let url = api_url(
            &self.client,
            &["files", id.as_str(), "export"],
            &[("mimeType", target.mime)],
        )?;
        let response = self
            .client
            .send_authorized(|http| http.get(url.clone()).header(ACCEPT_ENCODING, "identity"))
            .await?;
        response.bytes().await.map_err(network_error)
    }
}

/// A forward-only stream of one file's bytes that reconnects where it left
/// off when the connection breaks.
#[derive(Debug)]
pub struct ContentStream {
    client: DriveClient,
    url: Url,
    /// Offset of the next byte to read.
    position: u64,
    /// `None` once the end of the file was reached.
    response: Option<Response>,
    /// Bytes received but not yet handed out.
    chunk: Bytes,
}

impl ContentStream {
    /// Offset of the next byte [`read`](Self::read) returns.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Fills `buf` with the next bytes; `Ok(0)` is the end of the file.
    pub async fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransferError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let max_attempts = self.client.retry_policy().max_attempts;
        let mut failures = 0;
        while self.chunk.is_empty() {
            let Some(response) = self.response.as_mut() else {
                return Ok(0);
            };
            match response.chunk().await {
                Ok(Some(frame)) => self.chunk = frame,
                Ok(None) => self.response = None,
                Err(error) => {
                    failures += 1;
                    debug!(error = %network_error(error), failures, "download stream broke");
                    if failures >= max_attempts {
                        return Err(TransferError::RetriesExhausted {
                            attempts: failures,
                            reason: "the download connection kept breaking".to_owned(),
                        });
                    }
                    self.client.backoff(failures, None).await;
                    self.reconnect().await?;
                }
            }
        }
        let take = buf.len().min(self.chunk.len());
        buf[..take].copy_from_slice(&self.chunk.split_to(take));
        self.position += take as u64;
        Ok(take)
    }

    async fn reconnect(&mut self) -> Result<(), TransferError> {
        self.response = self.request().await?;
        Ok(())
    }

    async fn connect(mut self) -> Result<Self, TransferError> {
        self.reconnect().await?;
        Ok(self)
    }

    /// Requests the file from the current position; `None` when that is
    /// already past its end.
    async fn request(&self) -> Result<Option<Response>, TransferError> {
        let from = self.position;
        let response = self
            .client
            .send_authorized(|http| {
                let request = http
                    .get(self.url.clone())
                    .header(ACCEPT_ENCODING, "identity");
                if from > 0 {
                    request.header(RANGE, format!("bytes={from}-"))
                } else {
                    request
                }
            })
            .await;
        match response {
            Ok(response) if from > 0 && response.status() != StatusCode::PARTIAL_CONTENT => Err(
                TransferError::Protocol("the server ignored the Range header".to_owned()),
            ),
            Ok(response) => Ok(Some(response)),
            Err(nimbo_drive_api::DriveError::Http { status: 416, .. }) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
