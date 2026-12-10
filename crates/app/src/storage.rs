//! The storage bar of the sidebar: how the quota's usage splits by kind of
//! file. The cache knows the bytes of the files the account owns; Drive's
//! quota also counts Gmail, Photos and the trash, which show up as "Other".
//! Pure math; the model reads the cache and the sidebar draws the result.

use std::collections::HashMap;

use nimbo_core::FileKind;

use crate::state::Storage;

/// A slice of the storage bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StorageCategory {
    Video,
    Images,
    Audio,
    Documents,
    Archives,
    /// Other files plus whatever the quota counts that is not in the cache.
    Other,
}

impl StorageCategory {
    /// Legend order, which is also the order of the bar.
    pub const ALL: [Self; 6] = [
        Self::Video,
        Self::Images,
        Self::Audio,
        Self::Documents,
        Self::Archives,
        Self::Other,
    ];

    /// i18n key of the legend label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Video => "storage.video",
            Self::Images => "storage.images",
            Self::Audio => "storage.audio",
            Self::Documents => "storage.documents",
            Self::Archives => "storage.archives",
            Self::Other => "storage.other",
        }
    }

    fn of(kind: FileKind) -> Self {
        match kind {
            FileKind::Video => Self::Video,
            FileKind::Image => Self::Images,
            FileKind::Audio => Self::Audio,
            FileKind::Doc => Self::Documents,
            FileKind::Archive => Self::Archives,
            _ => Self::Other,
        }
    }
}

/// One category of the breakdown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub category: StorageCategory,
    pub bytes: u64,
    /// Share of the whole bar (the quota, or the usage when unlimited).
    pub fraction: f32,
}

/// Splits `storage.used` by category, in legend order, leaving out empty
/// categories.
///
/// `by_kind` holds the bytes of the owned files. When it adds up to more than
/// the quota reports (the cache can be ahead of the quota), it is scaled down
/// to fit; whatever the quota counts beyond it goes to
/// [`StorageCategory::Other`]. Fractions are relative to the quota's limit,
/// so the unused remainder of the bar is the track; with no limit the bar is
/// full.
pub fn segments(by_kind: &HashMap<FileKind, u64>, storage: Storage) -> Vec<Segment> {
    let mut bytes: HashMap<StorageCategory, u64> = HashMap::new();
    for (&kind, &count) in by_kind {
        *bytes.entry(StorageCategory::of(kind)).or_default() += count;
    }
    let known: u64 = bytes.values().sum();
    if known > storage.used && known > 0 {
        let scale = storage.used as f64 / known as f64;
        for value in bytes.values_mut() {
            *value = (*value as f64 * scale) as u64;
        }
    }
    let known: u64 = bytes.values().sum();
    *bytes.entry(StorageCategory::Other).or_default() += storage.used.saturating_sub(known);

    let whole = storage.total.unwrap_or(storage.used).max(1) as f64;
    StorageCategory::ALL
        .into_iter()
        .filter_map(|category| {
            let bytes = bytes.get(&category).copied().unwrap_or(0);
            (bytes > 0).then(|| Segment {
                category,
                bytes,
                fraction: (bytes as f64 / whole).clamp(0., 1.) as f32,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn bytes_of(segments: &[Segment], category: StorageCategory) -> u64 {
        segments
            .iter()
            .find(|s| s.category == category)
            .map_or(0, |s| s.bytes)
    }

    #[test]
    fn the_unexplained_usage_is_other() {
        let by_kind = HashMap::from([(FileKind::Video, 100 * GB), (FileKind::Image, 20 * GB)]);
        let storage = Storage {
            used: 160 * GB,
            total: Some(2000 * GB),
        };
        let segments = segments(&by_kind, storage);
        assert_eq!(bytes_of(&segments, StorageCategory::Video), 100 * GB);
        assert_eq!(bytes_of(&segments, StorageCategory::Images), 20 * GB);
        assert_eq!(bytes_of(&segments, StorageCategory::Other), 40 * GB);
        let order: Vec<_> = segments.iter().map(|s| s.category).collect();
        assert_eq!(
            order,
            [
                StorageCategory::Video,
                StorageCategory::Images,
                StorageCategory::Other
            ]
        );
        let video = segments[0].fraction;
        assert!((video - 0.05).abs() < 1e-6);
        let total: f32 = segments.iter().map(|s| s.fraction).sum();
        assert!((total - 0.08).abs() < 1e-4);
    }

    #[test]
    fn a_cache_ahead_of_the_quota_is_scaled_down() {
        let by_kind = HashMap::from([(FileKind::Video, 300 * GB), (FileKind::Audio, 100 * GB)]);
        let storage = Storage {
            used: 200 * GB,
            total: Some(1000 * GB),
        };
        let segments = segments(&by_kind, storage);
        let sum: u64 = segments.iter().map(|s| s.bytes).sum();
        assert!(sum <= storage.used && sum >= storage.used - 2);
        assert_eq!(bytes_of(&segments, StorageCategory::Video), 150 * GB);
        assert_eq!(bytes_of(&segments, StorageCategory::Audio), 50 * GB);
    }

    #[test]
    fn folders_and_unknown_kinds_count_as_other() {
        let by_kind = HashMap::from([(FileKind::Other, 5 * GB), (FileKind::Doc, 5 * GB)]);
        let storage = Storage {
            used: 10 * GB,
            total: Some(100 * GB),
        };
        let segments = segments(&by_kind, storage);
        assert_eq!(bytes_of(&segments, StorageCategory::Other), 5 * GB);
        assert_eq!(bytes_of(&segments, StorageCategory::Documents), 5 * GB);
    }

    #[test]
    fn without_a_limit_the_bar_is_full() {
        let by_kind = HashMap::from([(FileKind::Archive, 25 * GB)]);
        let storage = Storage {
            used: 100 * GB,
            total: None,
        };
        let total: f32 = segments(&by_kind, storage).iter().map(|s| s.fraction).sum();
        assert!((total - 1.0).abs() < 1e-4);
    }

    #[test]
    fn nothing_used_has_no_segments() {
        let storage = Storage {
            used: 0,
            total: Some(15 * GB),
        };
        assert!(segments(&HashMap::new(), storage).is_empty());
    }
}
