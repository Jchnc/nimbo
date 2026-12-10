//! The "free up space" view: its two lists and how duplicates are grouped.
//!
//! Both lists are plain entry listings. The duplicates list is ordered so
//! that copies are adjacent, which is all that is needed to find the groups
//! again at draw time: a run of entries with the same checksum and size.

use nimbo_core::FileEntry;

/// Which list the view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CleanupTab {
    /// The files that take the most space, biggest first.
    #[default]
    Largest,
    /// Identical files, group by group.
    Duplicates,
}

/// A run of identical files in the duplicates list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// Index of the first copy in the listing.
    pub start: usize,
    pub copies: usize,
    /// Bytes of each copy.
    pub size: u64,
}

impl Group {
    /// Bytes freed by keeping one copy.
    pub fn reclaimable(&self) -> u64 {
        self.size * (self.copies.saturating_sub(1) as u64)
    }
}

/// What one line of the list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The title of a group of duplicates.
    Header(Group),
    /// The entry at this index of the listing.
    Entry(usize),
}

fn same_content(a: &FileEntry, b: &FileEntry) -> bool {
    a.md5.is_some() && a.md5 == b.md5 && a.size == b.size
}

/// The groups of `entries`, in listing order.
pub fn groups(entries: &[FileEntry]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match groups.last_mut() {
            Some(last) if same_content(&entries[last.start], entry) => last.copies += 1,
            _ => groups.push(Group {
                start: index,
                copies: 1,
                size: entry.size.unwrap_or(0),
            }),
        }
    }
    groups
}

/// The lines of the list for `tab`: the entries, with a header before each
/// group of duplicates.
pub fn lines(entries: &[FileEntry], tab: CleanupTab) -> Vec<Line> {
    match tab {
        CleanupTab::Largest => (0..entries.len()).map(Line::Entry).collect(),
        CleanupTab::Duplicates => groups(entries)
            .into_iter()
            .flat_map(|group| {
                std::iter::once(Line::Header(group))
                    .chain((group.start..group.start + group.copies).map(Line::Entry))
            })
            .collect(),
    }
}

/// Indexes of every copy but the first (the oldest) of each group: what to
/// tick to keep one of each.
pub fn extra_copies(entries: &[FileEntry]) -> Vec<usize> {
    groups(entries)
        .into_iter()
        .flat_map(|group| group.start + 1..group.start + group.copies)
        .collect()
}

/// Bytes freed by keeping one copy of every group.
pub fn reclaimable(entries: &[FileEntry]) -> u64 {
    groups(entries).iter().map(Group::reclaimable).sum()
}

/// Bytes of all `entries`.
pub fn total_size<'a>(entries: impl IntoIterator<Item = &'a FileEntry>) -> u64 {
    entries
        .into_iter()
        .map(|entry| entry.size.unwrap_or(0))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, md5: &str, size: u64) -> FileEntry {
        let mut entry = FileEntry::new(id, id, "application/octet-stream");
        entry.md5 = Some(md5.to_owned());
        entry.size = Some(size);
        entry
    }

    fn sample() -> Vec<FileEntry> {
        vec![
            entry("a1", "a", 100),
            entry("a2", "a", 100),
            entry("a3", "a", 100),
            entry("b1", "b", 40),
            entry("b2", "b", 40),
        ]
    }

    #[test]
    fn copies_are_grouped_while_adjacent() {
        let found = groups(&sample());
        assert_eq!(
            found,
            [
                Group {
                    start: 0,
                    copies: 3,
                    size: 100
                },
                Group {
                    start: 3,
                    copies: 2,
                    size: 40
                },
            ]
        );
        assert_eq!(found[0].reclaimable(), 200);
        assert_eq!(found[1].reclaimable(), 40);
    }

    #[test]
    fn a_checksum_with_another_size_starts_a_new_group() {
        let entries = [entry("x", "m", 1), entry("y", "m", 2)];
        assert_eq!(groups(&entries).len(), 2);
    }

    #[test]
    fn duplicates_get_a_header_per_group() {
        let lines = lines(&sample(), CleanupTab::Duplicates);
        assert_eq!(lines.len(), 5 + 2);
        assert!(matches!(lines[0], Line::Header(Group { copies: 3, .. })));
        assert_eq!(lines[1], Line::Entry(0));
        assert!(matches!(lines[4], Line::Header(Group { copies: 2, .. })));
        assert_eq!(lines[6], Line::Entry(4));
    }

    #[test]
    fn the_largest_list_has_no_headers() {
        let lines = lines(&sample(), CleanupTab::Largest);
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|line| matches!(line, Line::Entry(_))));
    }

    #[test]
    fn extra_copies_keep_the_first_of_each_group() {
        assert_eq!(extra_copies(&sample()), [1, 2, 4]);
        assert!(extra_copies(&[]).is_empty());
    }

    #[test]
    fn totals_add_up() {
        let entries = sample();
        assert_eq!(reclaimable(&entries), 240);
        assert_eq!(total_size(&entries), 380);
        assert_eq!(total_size(&[]), 0);
    }
}
