//! The bytes of a dragged file, fetched from Drive as the drop target reads.
//!
//! These readers block, so they only ever run on the thread of the native
//! drag, never on the UI thread or inside the services runtime.

use std::io::{self, SeekFrom};
use std::sync::Arc;

use bytes::Bytes;
use nimbo_core::FileId;
use nimbo_platform::ContentReader;
use nimbo_transfer::{ContentSource, ContentStream, TransferError};
use tokio::runtime::Handle;

use super::Report;
use crate::drive_model::LoadError;

/// The new position after `from`, given the current one and the file size.
fn target(from: SeekFrom, position: u64, size: u64) -> io::Result<u64> {
    let base = match from {
        SeekFrom::Start(offset) => return Ok(offset),
        SeekFrom::Current(_) => position,
        SeekFrom::End(_) => size,
    };
    let delta = match from {
        SeekFrom::Current(delta) | SeekFrom::End(delta) => delta,
        SeekFrom::Start(_) => 0,
    };
    base.checked_add_signed(delta)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))
}

/// Records why a fetch failed and turns it into the error the target sees.
fn failed(report: &Report, error: &TransferError) -> io::Error {
    report.read_failed(match error {
        TransferError::Drive(error) => LoadError::from(error),
        other => LoadError::Other(other.to_string()),
    });
    io::Error::other(error.to_string())
}

/// A regular file, streamed from Drive with a range request that restarts
/// when the target seeks.
pub(super) struct StreamReader {
    runtime: Handle,
    source: ContentSource,
    id: FileId,
    size: u64,
    position: u64,
    stream: Option<ContentStream>,
    report: Arc<Report>,
}

impl StreamReader {
    pub(super) fn new(
        runtime: Handle,
        source: ContentSource,
        id: FileId,
        size: u64,
        report: Arc<Report>,
    ) -> Self {
        Self {
            runtime,
            source,
            id,
            size,
            position: 0,
            stream: None,
            report,
        }
    }
}

impl ContentReader for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.size {
            return Ok(0);
        }
        let stream = match self.stream.as_mut() {
            Some(stream) => stream,
            None => {
                let opened = self
                    .runtime
                    .block_on(self.source.open(&self.id, self.position))
                    .map_err(|error| failed(&self.report, &error))?;
                self.stream.insert(opened)
            }
        };
        let read = self
            .runtime
            .block_on(stream.read(buf))
            .map_err(|error| failed(&self.report, &error))?;
        self.position = stream.position();
        Ok(read)
    }

    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = target(from, self.position, self.size)?;
        if position != self.position {
            self.stream = None;
            self.position = position;
        }
        Ok(position)
    }

    fn size(&mut self) -> io::Result<u64> {
        Ok(self.size)
    }
}

/// A Google-native document, exported whole on first use.
pub(super) struct ExportReader {
    runtime: Handle,
    source: ContentSource,
    id: FileId,
    mime_type: String,
    exported: Option<Bytes>,
    position: u64,
    report: Arc<Report>,
}

impl ExportReader {
    pub(super) fn new(
        runtime: Handle,
        source: ContentSource,
        id: FileId,
        mime_type: String,
        report: Arc<Report>,
    ) -> Self {
        Self {
            runtime,
            source,
            id,
            mime_type,
            exported: None,
            position: 0,
            report,
        }
    }

    fn bytes(&mut self) -> io::Result<&Bytes> {
        if self.exported.is_none() {
            let exported = self
                .runtime
                .block_on(self.source.export(&self.id, &self.mime_type))
                .map_err(|error| failed(&self.report, &error))?;
            self.exported = Some(exported);
        }
        self.exported
            .as_ref()
            .ok_or_else(|| io::Error::other("the export is missing"))
    }
}

impl ContentReader for ExportReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let position = self.position;
        let bytes = self.bytes()?;
        let start = usize::try_from(position).map_or(bytes.len(), |start| start.min(bytes.len()));
        let take = buf.len().min(bytes.len() - start);
        buf[..take].copy_from_slice(&bytes[start..start + take]);
        self.position += take as u64;
        Ok(take)
    }

    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let size = self.size()?;
        self.position = target(from, self.position, size)?;
        Ok(self.position)
    }

    fn size(&mut self) -> io::Result<u64> {
        Ok(self.bytes()?.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_targets_follow_the_origin() {
        assert_eq!(target(SeekFrom::Start(7), 3, 10).unwrap(), 7);
        assert_eq!(target(SeekFrom::Current(2), 3, 10).unwrap(), 5);
        assert_eq!(target(SeekFrom::Current(-3), 3, 10).unwrap(), 0);
        assert_eq!(target(SeekFrom::End(-4), 3, 10).unwrap(), 6);
        assert_eq!(target(SeekFrom::End(0), 3, 10).unwrap(), 10);
    }

    #[test]
    fn seeking_before_the_start_is_an_error() {
        assert!(target(SeekFrom::Current(-4), 3, 10).is_err());
        assert!(target(SeekFrom::End(-11), 0, 10).is_err());
    }
}
