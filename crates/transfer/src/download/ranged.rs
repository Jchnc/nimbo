//! Ranged download into a preallocated `.part` file, resumable per range.
//!
//! The file is split into contiguous ranges fetched concurrently. Progress of
//! each range is kept as JSON in the record's `session_uri` field (see
//! [`State`]), so an interrupted download continues from the bytes already on
//! disk.

use std::io::SeekFrom;
use std::sync::Mutex;
use std::time::Instant;

use futures::future::try_join_all;
use nimbo_drive_api::model::DriveFile;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT_ENCODING, RANGE};
use serde::{Deserialize, Serialize};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tracing::debug;
use url::Url;

use super::part_path;
use crate::error::TransferError;
use crate::job::{Job, Outcome};
use crate::md5::hash_file;
use crate::net::{api_url, network_error};
use crate::store::TransferRecord;

/// Bytes gathered in memory before they are written (and counted as done).
const WRITE_BUFFER: usize = 1024 * 1024;

/// One contiguous byte range: `start..end`, of which `done` bytes are stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Part {
    start: u64,
    end: u64,
    done: u64,
}

/// Resume state of a ranged download, stored as JSON in
/// `TransferRecord::session_uri`. It is discarded when the remote file's size
/// or MD5 no longer match, or when the `.part` file is missing or resized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    size: u64,
    md5: Option<String>,
    parts: Vec<Part>,
}

impl State {
    /// Splits `size` bytes into at most `count` equal ranges.
    fn plan(size: u64, md5: Option<String>, count: usize) -> Self {
        let count = u64::try_from(count).unwrap_or(1).clamp(1, size.max(1));
        let length = size.div_ceil(count).max(1);
        let parts = (0..count)
            .map(|index| Part {
                start: (index * length).min(size),
                end: ((index + 1) * length).min(size),
                done: 0,
            })
            .filter(|part| part.end > part.start)
            .collect();
        Self { size, md5, parts }
    }

    /// Whether this state describes the same remote file and a consistent
    /// partition of it.
    fn matches(&self, size: u64, md5: Option<&str>) -> bool {
        let mut expected_start = 0;
        let contiguous = self.parts.iter().all(|part| {
            let ok = part.start == expected_start
                && part.end > part.start
                && part.done <= part.end - part.start;
            expected_start = part.end;
            ok
        });
        self.size == size && self.md5.as_deref() == md5 && contiguous && expected_start == size
    }

    fn done(&self) -> u64 {
        self.parts.iter().map(|part| part.done).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Complete,
    Paused,
}

enum Streamed {
    Finished,
    Paused,
    /// The connection broke or the body ended early.
    Interrupted,
}

pub(super) async fn run(job: &Job, meta: DriveFile) -> Result<Outcome, TransferError> {
    let record = job.record()?;
    let size = meta
        .size
        .ok_or_else(|| TransferError::Protocol("Drive reported no size for the file".to_owned()))?;
    let part_file = part_path(&record.local_path);
    let state = prepare(job, &record, &part_file, size, meta.md5_checksum.clone()).await?;
    job.update(|record| record.total_bytes = size);
    job.progress(state.done());

    let url = api_url(
        &job.client,
        &["files", meta.id.as_str()],
        &[("alt", "media"), ("supportsAllDrives", "true")],
    )?;
    let ranges = Ranges {
        job,
        url,
        part_file: &part_file,
        size,
        state: Mutex::new(state),
        last_checkpoint: Mutex::new(Instant::now()),
    };
    ranges.checkpoint().await;

    let count = ranges.lock().parts.len();
    let ends = try_join_all((0..count).map(|index| ranges.fetch(index))).await?;
    if ends.contains(&End::Paused) {
        ranges.checkpoint().await;
        return Ok(Outcome::Paused);
    }

    let md5_verified = verify(&part_file, meta.md5_checksum.as_deref()).await?;
    tokio::fs::rename(&part_file, &record.local_path)
        .await
        .map_err(|source| TransferError::io(&record.local_path, source))?;
    job.progress(size);
    Ok(Outcome::Done { md5_verified })
}

/// Reuses the saved state when it still fits, otherwise starts a fresh
/// preallocated `.part` file.
async fn prepare(
    job: &Job,
    record: &TransferRecord,
    part_file: &std::path::Path,
    size: u64,
    md5: Option<String>,
) -> Result<State, TransferError> {
    let saved = record
        .session_uri
        .as_deref()
        .and_then(|json| serde_json::from_str::<State>(json).ok())
        .filter(|state| state.matches(size, md5.as_deref()));
    if let Some(state) = saved {
        let on_disk = tokio::fs::metadata(part_file).await.map(|meta| meta.len());
        if on_disk.is_ok_and(|length| length == size) {
            debug!(id = %job.id, done = state.done(), "resuming ranged download");
            return Ok(state);
        }
    }
    let io = |source| TransferError::io(part_file, source);
    let file = File::create(part_file).await.map_err(io)?;
    file.set_len(size).await.map_err(io)?;
    let count = if size >= job.config.parallel_download_min {
        job.config.parallel_download_parts
    } else {
        1
    };
    Ok(State::plan(size, md5, count))
}

/// Compares the finished file with Drive's MD5, if it reported one.
async fn verify(
    part_file: &std::path::Path,
    expected: Option<&str>,
) -> Result<bool, TransferError> {
    let Some(expected) = expected else {
        return Ok(false);
    };
    let path = part_file.to_owned();
    let actual = tokio::task::spawn_blocking(move || hash_file(&path))
        .await
        .map_err(|error| TransferError::io(part_file, std::io::Error::other(error)))?
        .map_err(|source| TransferError::io(part_file, source))?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(true)
    } else {
        Err(TransferError::ChecksumMismatch {
            expected: expected.to_owned(),
            actual,
        })
    }
}

struct Ranges<'a> {
    job: &'a Job,
    url: Url,
    part_file: &'a std::path::Path,
    size: u64,
    state: Mutex<State>,
    last_checkpoint: Mutex<Instant>,
}

impl Ranges<'_> {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Downloads range `index` to completion, reconnecting after failures.
    async fn fetch(&self, index: usize) -> Result<End, TransferError> {
        let io = |source| TransferError::io(self.part_file, source);
        let mut file = OpenOptions::new()
            .write(true)
            .open(self.part_file)
            .await
            .map_err(io)?;
        let max_attempts = self.job.client.retry_policy().max_attempts;
        let mut failures = 0;
        loop {
            let part = self.lock().parts[index].clone();
            if part.done >= part.end - part.start {
                return Ok(End::Complete);
            }
            if self.job.pause_requested() {
                return Ok(End::Paused);
            }
            file.seek(SeekFrom::Start(part.start + part.done))
                .await
                .map_err(io)?;
            match self.stream(index, &mut file, &part).await? {
                Streamed::Finished => return Ok(End::Complete),
                Streamed::Paused => return Ok(End::Paused),
                Streamed::Interrupted => {
                    if self.lock().parts[index].done > part.done {
                        failures = 0;
                    }
                    failures += 1;
                    if failures >= max_attempts {
                        return Err(TransferError::RetriesExhausted {
                            attempts: failures,
                            reason: "the download connection kept breaking".to_owned(),
                        });
                    }
                    self.job.client.backoff(failures, None).await;
                }
            }
        }
    }

    /// One request for the rest of `part`, written out as it arrives.
    async fn stream(
        &self,
        index: usize,
        file: &mut File,
        part: &Part,
    ) -> Result<Streamed, TransferError> {
        let from = part.start + part.done;
        let range = format!("bytes={from}-{}", part.end - 1);
        let mut response = self
            .job
            .client
            .send_authorized(|http| {
                http.get(self.url.clone())
                    .header(ACCEPT_ENCODING, "identity")
                    .header(RANGE, range.as_str())
            })
            .await?;
        let whole_file = from == 0 && part.end == self.size;
        if response.status() != StatusCode::PARTIAL_CONTENT && !whole_file {
            return Err(TransferError::Protocol(
                "the server ignored the Range header".to_owned(),
            ));
        }

        let mut remaining = part.end - from;
        let mut buffer = Vec::with_capacity(WRITE_BUFFER);
        loop {
            match response.chunk().await {
                Ok(Some(frame)) => {
                    let take = usize::try_from(remaining)
                        .map_or(frame.len(), |left| left.min(frame.len()));
                    buffer.extend_from_slice(&frame[..take]);
                    remaining -= take as u64;
                    if remaining == 0 {
                        self.flush(index, file, &mut buffer).await?;
                        return Ok(Streamed::Finished);
                    }
                    if self.job.pause_requested() {
                        self.flush(index, file, &mut buffer).await?;
                        return Ok(Streamed::Paused);
                    }
                    if buffer.len() >= WRITE_BUFFER {
                        self.flush(index, file, &mut buffer).await?;
                    }
                }
                Ok(None) => {
                    self.flush(index, file, &mut buffer).await?;
                    return Ok(Streamed::Interrupted);
                }
                Err(error) => {
                    debug!(error = %network_error(error), "download body failed");
                    self.flush(index, file, &mut buffer).await?;
                    return Ok(Streamed::Interrupted);
                }
            }
        }
    }

    /// Writes buffered bytes to disk, then counts them as done.
    async fn flush(
        &self,
        index: usize,
        file: &mut File,
        buffer: &mut Vec<u8>,
    ) -> Result<(), TransferError> {
        if buffer.is_empty() {
            return Ok(());
        }
        let io = |source| TransferError::io(self.part_file, source);
        file.write_all(buffer).await.map_err(io)?;
        file.flush().await.map_err(io)?;
        let written = buffer.len() as u64;
        buffer.clear();

        let done = {
            let mut state = self.lock();
            state.parts[index].done += written;
            state.done()
        };
        self.job.progress(done);
        if self.checkpoint_due() {
            self.checkpoint().await;
        }
        Ok(())
    }

    fn checkpoint_due(&self) -> bool {
        let mut last = self
            .last_checkpoint
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = last.elapsed() >= self.job.config.checkpoint_interval;
        if due {
            *last = Instant::now();
        }
        due
    }

    /// Saves the per-range progress to the store.
    async fn checkpoint(&self) {
        let json = serde_json::to_string(&*self.lock()).ok();
        self.job.update(|record| record.session_uri = json);
        self.job.persist().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_covers_the_file_without_gaps() {
        let state = State::plan(10, None, 4);
        let spans: Vec<_> = state.parts.iter().map(|p| (p.start, p.end)).collect();
        assert_eq!(spans, [(0, 3), (3, 6), (6, 9), (9, 10)]);
        assert!(state.matches(10, None));
    }

    #[test]
    fn plan_never_makes_empty_parts() {
        assert_eq!(State::plan(2, None, 4).parts.len(), 2);
        assert!(State::plan(0, None, 4).parts.is_empty());
    }

    #[test]
    fn stale_state_is_rejected() {
        let mut state = State::plan(10, Some("abc".to_owned()), 2);
        assert!(state.matches(10, Some("abc")));
        assert!(!state.matches(11, Some("abc")));
        assert!(!state.matches(10, Some("def")));
        state.parts[0].done = 99;
        assert!(!state.matches(10, Some("abc")));
    }
}
