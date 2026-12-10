//! Double-buffered chunk reader that hashes the file as it goes.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::mem;
use std::path::PathBuf;

use bytes::Bytes;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};

use crate::error::TransferError;
use crate::md5::PrefixMd5;

/// A slice of the file to send.
pub(super) struct Chunk {
    pub offset: u64,
    pub data: Bytes,
}

struct Handle {
    file: File,
    md5: PrefixMd5,
}

type ReadResult = io::Result<(Handle, Bytes)>;

enum Slot {
    Unopened,
    Idle(Handle),
    /// A chunk is being read on the blocking pool.
    Reading {
        offset: u64,
        task: JoinHandle<ReadResult>,
    },
    /// An earlier read failed and took the file handle with it.
    Failed,
}

/// Reads fixed-size chunks of one file; [`prefetch`](Self::prefetch) lets the
/// next chunk load from disk while the current one is on the wire.
pub(super) struct ChunkReader {
    path: PathBuf,
    chunk_size: u64,
    total: u64,
    slot: Slot,
}

impl ChunkReader {
    pub fn new(path: PathBuf, chunk_size: u64, total: u64) -> Self {
        Self {
            path,
            chunk_size,
            total,
            slot: Slot::Unopened,
        }
    }

    /// The chunk starting at `offset`, using the prefetched one if it matches.
    pub async fn chunk(&mut self, offset: u64) -> Result<Chunk, TransferError> {
        let (handle, ready) = self.reclaim().await?;
        if let Some(chunk) = ready.filter(|chunk| chunk.offset == offset) {
            self.slot = Slot::Idle(handle);
            return Ok(chunk);
        }
        let length = self.length_at(offset);
        let (handle, data) = self.run(move || read_chunk(handle, offset, length)).await?;
        self.slot = Slot::Idle(handle);
        Ok(Chunk { offset, data })
    }

    /// Starts reading the chunk at `offset` in the background.
    pub fn prefetch(&mut self, offset: u64) {
        match mem::replace(&mut self.slot, Slot::Failed) {
            Slot::Idle(handle) => {
                let length = self.length_at(offset);
                let task = spawn_blocking(move || read_chunk(handle, offset, length));
                self.slot = Slot::Reading { offset, task };
            }
            other => self.slot = other,
        }
    }

    /// Hex MD5 of the whole file, hashing whatever has not been read yet.
    pub async fn digest(&mut self) -> Result<String, TransferError> {
        let (mut handle, _) = self.reclaim().await?;
        let total = self.total;
        let (handle, digest) = self
            .run(move || {
                handle.md5.align(&mut handle.file, total)?;
                let digest = handle.md5.hex();
                Ok((handle, digest))
            })
            .await?;
        self.slot = Slot::Idle(handle);
        Ok(digest)
    }

    fn length_at(&self, offset: u64) -> usize {
        let length = self.chunk_size.min(self.total.saturating_sub(offset));
        usize::try_from(length).unwrap_or(usize::MAX)
    }

    /// Takes the file handle back, finishing any read in progress.
    async fn reclaim(&mut self) -> Result<(Handle, Option<Chunk>), TransferError> {
        match mem::replace(&mut self.slot, Slot::Failed) {
            Slot::Idle(handle) => Ok((handle, None)),
            Slot::Reading { offset, task } => {
                let (handle, data) = task
                    .await
                    .map_err(|error| self.join_error(error))?
                    .map_err(|source| TransferError::io(&self.path, source))?;
                Ok((handle, Some(Chunk { offset, data })))
            }
            Slot::Unopened => {
                let path = self.path.clone();
                let handle = self
                    .run(move || {
                        Ok(Handle {
                            file: File::open(&path)?,
                            md5: PrefixMd5::new(),
                        })
                    })
                    .await?;
                Ok((handle, None))
            }
            Slot::Failed => Err(TransferError::Protocol(
                "file reader is unusable after an earlier failure".to_owned(),
            )),
        }
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> Result<T, TransferError> {
        spawn_blocking(work)
            .await
            .map_err(|error| self.join_error(error))?
            .map_err(|source| TransferError::io(&self.path, source))
    }

    fn join_error(&self, error: JoinError) -> TransferError {
        TransferError::io(&self.path, io::Error::other(error))
    }
}

fn read_chunk(mut handle: Handle, offset: u64, length: usize) -> ReadResult {
    handle.md5.align(&mut handle.file, offset)?;
    handle.file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0; length];
    handle.file.read_exact(&mut buffer)?;
    handle.md5.update(&buffer);
    Ok((handle, Bytes::from(buffer)))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::md5::hex_of;

    fn sample() -> (tempfile::NamedTempFile, Vec<u8>) {
        let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&data).unwrap();
        (file, data)
    }

    #[tokio::test]
    async fn reads_in_order_with_prefetch() {
        let (file, data) = sample();
        let mut reader = ChunkReader::new(file.path().to_owned(), 400, 1000);
        let first = reader.chunk(0).await.unwrap();
        reader.prefetch(400);
        assert_eq!(first.data, &data[..400]);
        let second = reader.chunk(400).await.unwrap();
        assert_eq!(second.data, &data[400..800]);
        let last = reader.chunk(800).await.unwrap();
        assert_eq!(last.data.len(), 200);
        assert_eq!(reader.digest().await.unwrap(), hex_of(&data));
    }

    #[tokio::test]
    async fn discards_a_stale_prefetch_and_rewinds() {
        let (file, data) = sample();
        let mut reader = ChunkReader::new(file.path().to_owned(), 400, 1000);
        reader.chunk(0).await.unwrap();
        reader.prefetch(400);
        // The server only accepted 100 bytes: continue from there.
        let again = reader.chunk(100).await.unwrap();
        assert_eq!(again.data, &data[100..500]);
        assert_eq!(reader.digest().await.unwrap(), hex_of(&data));
    }

    #[tokio::test]
    async fn short_files_report_io_errors() {
        let (file, _) = sample();
        let mut reader = ChunkReader::new(file.path().to_owned(), 400, 2000);
        assert!(matches!(
            reader.chunk(1600).await,
            Err(TransferError::Io { .. })
        ));
    }
}
