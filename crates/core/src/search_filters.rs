//! The filters of an advanced search beyond the file type: when an entry was
//! last modified and who owns it.

use jiff::{Timestamp, ToSpan, Zoned};

use crate::FileEntry;

/// A period ending now, for "modified" filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DatePreset {
    Today,
    Last7Days,
    Last30Days,
    ThisYear,
}

impl DatePreset {
    /// Every preset, shortest period first.
    pub const ALL: [Self; 4] = [
        Self::Today,
        Self::Last7Days,
        Self::Last30Days,
        Self::ThisYear,
    ];

    /// The start of the period as seen from `now`: midnight for today and
    /// New Year's Day for this year, both in `now`'s time zone; for the
    /// rolling periods, that many days before `now`.
    pub fn start(self, now: &Zoned) -> Timestamp {
        let start = match self {
            Self::Today => now.start_of_day(),
            Self::Last7Days => now.checked_sub(7.days()),
            Self::Last30Days => now.checked_sub(30.days()),
            Self::ThisYear => jiff::civil::date(now.year(), 1, 1).to_zoned(now.time_zone().clone()),
        };
        start.map_or(Timestamp::UNIX_EPOCH, |start| start.timestamp())
    }
}

/// Whose files to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnerFilter {
    /// Owned by the signed-in account.
    Me,
    /// Owned by anyone else.
    Others,
}

/// The filters the user picked, before time is taken into account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryFilters {
    pub modified: Option<DatePreset>,
    pub owner: Option<OwnerFilter>,
}

impl EntryFilters {
    pub fn is_empty(&self) -> bool {
        self.modified.is_none() && self.owner.is_none()
    }

    /// Fixes the periods against `now`, so one listing is judged consistently.
    pub fn resolve(&self, now: &Zoned) -> ResolvedFilters {
        ResolvedFilters {
            modified_after: self.modified.map(|preset| preset.start(now)),
            owner: self.owner,
        }
    }
}

/// [`EntryFilters`] with their periods turned into points in time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolvedFilters {
    /// Only entries modified at or after this moment.
    pub modified_after: Option<Timestamp>,
    pub owner: Option<OwnerFilter>,
}

impl ResolvedFilters {
    pub fn is_empty(&self) -> bool {
        self.modified_after.is_none() && self.owner.is_none()
    }

    pub fn matches(&self, entry: &FileEntry) -> bool {
        let recent = self
            .modified_after
            .is_none_or(|start| entry.modified_time >= start);
        let owned = match self.owner {
            None => true,
            Some(OwnerFilter::Me) => entry.owned_by_me,
            Some(OwnerFilter::Others) => !entry.owned_by_me,
        };
        recent && owned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoned(text: &str) -> Zoned {
        text.parse().expect("valid zoned timestamp")
    }

    fn entry(modified: &str, mine: bool) -> FileEntry {
        let mut entry = FileEntry::new("1", "a.txt", "text/plain");
        entry.modified_time = zoned(modified).timestamp();
        entry.owned_by_me = mine;
        entry
    }

    #[test]
    fn today_starts_at_local_midnight() {
        let now = zoned("2026-12-10T19:41:00[Europe/Madrid]");
        assert_eq!(
            DatePreset::Today.start(&now),
            zoned("2026-12-10T00:00:00[Europe/Madrid]").timestamp()
        );
    }

    #[test]
    fn rolling_periods_count_back_from_now() {
        let now = zoned("2026-12-10T19:41:00[Europe/Madrid]");
        assert_eq!(
            DatePreset::Last7Days.start(&now),
            zoned("2026-12-03T19:41:00[Europe/Madrid]").timestamp()
        );
        assert_eq!(
            DatePreset::Last30Days.start(&now),
            zoned("2026-11-10T19:41:00[Europe/Madrid]").timestamp()
        );
    }

    #[test]
    fn this_year_starts_on_new_years_day() {
        let now = zoned("2026-12-10T19:41:00[Asia/Tokyo]");
        assert_eq!(
            DatePreset::ThisYear.start(&now),
            zoned("2026-01-01T00:00:00[Asia/Tokyo]").timestamp()
        );
    }

    #[test]
    fn no_filters_match_everything() {
        let resolved = EntryFilters::default().resolve(&zoned("2026-12-10T12:00:00[UTC]"));
        assert!(resolved.is_empty());
        assert!(resolved.matches(&entry("2001-01-01T00:00:00[UTC]", false)));
    }

    #[test]
    fn modified_filter_keeps_recent_entries() {
        let filters = EntryFilters {
            modified: Some(DatePreset::Last7Days),
            owner: None,
        };
        let resolved = filters.resolve(&zoned("2026-12-10T12:00:00[UTC]"));
        assert!(resolved.matches(&entry("2026-12-08T12:00:00[UTC]", true)));
        assert!(!resolved.matches(&entry("2026-12-01T12:00:00[UTC]", true)));
    }

    #[test]
    fn owner_filter_splits_mine_from_the_rest() {
        let now = zoned("2026-12-10T12:00:00[UTC]");
        let mine = entry("2026-12-09T12:00:00[UTC]", true);
        let theirs = entry("2026-12-09T12:00:00[UTC]", false);
        let me = EntryFilters {
            owner: Some(OwnerFilter::Me),
            ..EntryFilters::default()
        }
        .resolve(&now);
        assert!(me.matches(&mine) && !me.matches(&theirs));
        let others = EntryFilters {
            owner: Some(OwnerFilter::Others),
            ..EntryFilters::default()
        }
        .resolve(&now);
        assert!(!others.matches(&mine) && others.matches(&theirs));
    }
}
