//! Filtering, searching, sorting and counting of entries that did not come
//! from the cache's SQL (shared drives, API search results).

use std::collections::HashMap;

use nimbo_core::{FileEntry, FileFilter, SortOrder};

/// Entries matching `search` (case-insensitive substring of the name; blank
/// matches everything), with the per-filter counts of that set.
pub fn search_and_count(
    entries: Vec<FileEntry>,
    search: &str,
) -> (Vec<FileEntry>, HashMap<FileFilter, usize>) {
    let needle = search.trim().to_lowercase();
    let matching: Vec<FileEntry> = entries
        .into_iter()
        .filter(|entry| needle.is_empty() || entry.name.to_lowercase().contains(&needle))
        .collect();
    let mut counts: HashMap<FileFilter, usize> = FileFilter::ALL.iter().map(|f| (*f, 0)).collect();
    for entry in &matching {
        *counts.entry(FileFilter::All).or_default() += 1;
        if let Some(filter) = FileFilter::ALL
            .iter()
            .find(|filter| filter.kind() == Some(entry.kind))
        {
            *counts.entry(*filter).or_default() += 1;
        }
    }
    (matching, counts)
}

/// Applies the type filter and the sort order.
pub fn filter_and_sort(
    mut entries: Vec<FileEntry>,
    filter: FileFilter,
    sort: SortOrder,
) -> Vec<FileEntry> {
    entries.retain(|entry| filter.matches(entry));
    sort.sort(&mut entries);
    entries
}

#[cfg(test)]
mod tests {
    use nimbo_core::{FOLDER_MIME, SortDirection, SortKey};

    use super::*;

    fn sample() -> Vec<FileEntry> {
        vec![
            FileEntry::new("1", "Notes.txt", "text/plain"),
            FileEntry::new("2", "Clip.mp4", "video/mp4"),
            FileEntry::new("3", "Notebooks", FOLDER_MIME),
            FileEntry::new("4", "b-roll.mp4", "video/mp4"),
        ]
    }

    #[test]
    fn search_is_case_insensitive_and_counts_by_kind() {
        let (matching, counts) = search_and_count(sample(), "NOTE");
        assert_eq!(matching.len(), 2);
        assert_eq!(counts[&FileFilter::All], 2);
        assert_eq!(counts[&FileFilter::Folders], 1);
        assert_eq!(counts[&FileFilter::Documents], 1);
        assert_eq!(counts[&FileFilter::Videos], 0);
    }

    #[test]
    fn blank_search_keeps_everything() {
        let (matching, counts) = search_and_count(sample(), "  ");
        assert_eq!(matching.len(), 4);
        assert_eq!(counts[&FileFilter::Videos], 2);
    }

    #[test]
    fn filter_then_sort_puts_folders_first() {
        let sort = SortOrder::new(SortKey::Name, SortDirection::Ascending);
        let all = filter_and_sort(sample(), FileFilter::All, sort);
        let names: Vec<_> = all.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Notebooks", "b-roll.mp4", "Clip.mp4", "Notes.txt"]);
        let videos = filter_and_sort(sample(), FileFilter::Videos, sort);
        assert_eq!(videos.len(), 2);
    }
}
