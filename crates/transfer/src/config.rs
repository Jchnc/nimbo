//! Engine settings resolved from the user configuration.

use std::time::Duration;

use nimbo_config::{Export, Transfers};

const MIB: u64 = 1024 * 1024;

/// How often ranged-download progress is written to the store.
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(1);

/// Granularity Google requires for resumable-upload chunks: 256 KiB.
pub const CHUNK_UNIT: u64 = 256 * 1024;

/// Size of one resumable-upload chunk, always a non-zero multiple of
/// [`CHUNK_UNIT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSize(u64);

impl ChunkSize {
    /// Converts the `chunk_size_mb` setting, rounding down to a multiple of
    /// 256 KiB (but never below one unit).
    pub fn from_mib(mib: u32) -> Self {
        Self::from_bytes(u64::from(mib) * MIB)
    }

    /// Rounds `bytes` down to a multiple of 256 KiB, with a minimum of one unit.
    pub fn from_bytes(bytes: u64) -> Self {
        Self((bytes / CHUNK_UNIT).max(1) * CHUNK_UNIT)
    }

    /// The size in bytes.
    pub fn bytes(self) -> u64 {
        self.0
    }
}

/// Settings of a [`TransferManager`](crate::TransferManager).
///
/// Fields are public so tests can use sizes below one MiB.
#[derive(Debug, Clone)]
pub struct ManagerConfig {
    /// Transfers running at the same time (at least 1).
    pub max_concurrent: usize,
    pub chunk_size: ChunkSize,
    /// Files up to this size use a single multipart request.
    pub simple_upload_max: u64,
    /// Files from this size are downloaded in parallel ranges.
    pub parallel_download_min: u64,
    /// Number of ranges of a parallel download.
    pub parallel_download_parts: usize,
    /// Minimum time between saves of a download's per-range progress.
    pub checkpoint_interval: Duration,
    /// Width of the moving window the transfer speed is averaged over.
    pub speed_window: Duration,
    /// Minimum time between published progress snapshots.
    pub progress_interval: Duration,
    /// Export formats for Google-native files.
    pub export: Export,
}

impl ManagerConfig {
    /// Derives the settings from the user configuration.
    ///
    /// `progress_interval` is how often the UI wants progress updates.
    pub fn from_config(
        transfers: &Transfers,
        export: &Export,
        progress_interval: Duration,
    ) -> Self {
        Self {
            max_concurrent: usize::try_from(transfers.max_concurrent)
                .unwrap_or(1)
                .max(1),
            chunk_size: ChunkSize::from_mib(transfers.chunk_size_mb),
            simple_upload_max: u64::from(transfers.simple_upload_max_mb) * MIB,
            parallel_download_min: u64::from(transfers.parallel_download_min_mb) * MIB,
            parallel_download_parts: usize::try_from(transfers.parallel_download_parts)
                .unwrap_or(1)
                .max(1),
            checkpoint_interval: CHECKPOINT_INTERVAL,
            speed_window: Duration::from_secs(u64::from(transfers.speed_window_s.max(1))),
            progress_interval,
            export: export.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_size_rounds_down_to_a_unit_multiple() {
        assert_eq!(ChunkSize::from_mib(64).bytes(), 64 * MIB);
        assert_eq!(ChunkSize::from_bytes(MIB + 1).bytes(), MIB);
        assert_eq!(
            ChunkSize::from_bytes(CHUNK_UNIT * 3 - 1).bytes(),
            CHUNK_UNIT * 2
        );
    }

    #[test]
    fn chunk_size_has_a_one_unit_floor() {
        assert_eq!(ChunkSize::from_bytes(0).bytes(), CHUNK_UNIT);
        assert_eq!(ChunkSize::from_bytes(CHUNK_UNIT - 1).bytes(), CHUNK_UNIT);
        assert_eq!(ChunkSize::from_mib(0).bytes(), CHUNK_UNIT);
    }
}
