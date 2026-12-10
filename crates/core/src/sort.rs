use std::cmp::Ordering;

use crate::{FileEntry, FileKind};

/// Column the listing is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortKey {
    Name,
    Modified,
    Size,
    Kind,
}

/// Direction of a sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    /// The opposite direction.
    pub fn toggled(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// A sort key with its direction. Folders always come first regardless of both.
///
/// The default is "Modified, newest first".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SortOrder {
    pub key: SortKey,
    pub direction: SortDirection,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self {
            key: SortKey::Modified,
            direction: SortDirection::Descending,
        }
    }
}

impl SortOrder {
    /// Creates a sort order.
    pub fn new(key: SortKey, direction: SortDirection) -> Self {
        Self { key, direction }
    }

    /// Compares two entries: folders first, then by key and direction, with a
    /// natural case-insensitive name comparison as the final tie-breaker.
    pub fn compare(&self, a: &FileEntry, b: &FileEntry) -> Ordering {
        b.is_folder().cmp(&a.is_folder()).then_with(|| {
            let by_key = match self.key {
                SortKey::Name => natural_cmp(&a.name, &b.name),
                SortKey::Modified => a.modified_time.cmp(&b.modified_time),
                SortKey::Size => a.size.unwrap_or(0).cmp(&b.size.unwrap_or(0)),
                SortKey::Kind => kind_rank(a.kind)
                    .cmp(&kind_rank(b.kind))
                    .then_with(|| a.extension_label().cmp(&b.extension_label())),
            };
            let by_key = match self.direction {
                SortDirection::Ascending => by_key,
                SortDirection::Descending => by_key.reverse(),
            };
            by_key.then_with(|| natural_cmp(&a.name, &b.name))
        })
    }

    /// Sorts `entries` in place (stable).
    pub fn sort(&self, entries: &mut [FileEntry]) {
        entries.sort_by(|a, b| self.compare(a, b));
    }
}

fn kind_rank(kind: FileKind) -> u8 {
    match kind {
        FileKind::Folder => 0,
        FileKind::Archive => 1,
        FileKind::Video => 2,
        FileKind::Audio => 3,
        FileKind::Image => 4,
        FileKind::Doc => 5,
        FileKind::Other => 6,
    }
}

/// Case-insensitive comparison that orders digit runs by numeric value
/// (`file2` < `file10`).
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().flat_map(char::to_lowercase).peekable();
    let mut b = b.chars().flat_map(char::to_lowercase).peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run_a = take_digits(&mut a);
                let run_b = take_digits(&mut b);
                let (run_a, run_b) = (run_a.trim_start_matches('0'), run_b.trim_start_matches('0'));
                let order = run_a.len().cmp(&run_b.len()).then_with(|| run_a.cmp(run_b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_digits(chars: &mut std::iter::Peekable<impl Iterator<Item = char>>) -> String {
    let mut digits = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        digits.push(c);
    }
    digits
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::FOLDER_MIME;

    fn file(name: &str, size: u64, secs: i64) -> FileEntry {
        let mut entry = FileEntry::new(name, name, "application/octet-stream");
        entry.size = Some(size);
        entry.modified_time = Timestamp::from_second(secs).unwrap();
        entry
    }

    fn folder(name: &str, secs: i64) -> FileEntry {
        let mut entry = FileEntry::new(name, name, FOLDER_MIME);
        entry.modified_time = Timestamp::from_second(secs).unwrap();
        entry
    }

    fn names(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn default_is_newest_first_with_folders_on_top() {
        let mut list = vec![file("old", 1, 10), folder("dir", 1), file("new", 1, 20)];
        SortOrder::default().sort(&mut list);
        assert_eq!(names(&list), ["dir", "new", "old"]);
    }

    #[test]
    fn folders_stay_first_when_descending() {
        let mut list = vec![file("a", 1, 1), folder("b", 1), folder("a", 1)];
        SortOrder::new(SortKey::Name, SortDirection::Descending).sort(&mut list);
        assert_eq!(names(&list), ["b", "a", "a"]);
        assert!(list[0].is_folder() && list[1].is_folder() && !list[2].is_folder());
    }

    #[test]
    fn sorts_by_size_with_missing_as_zero() {
        let mut list = vec![file("big", 900, 1), folder("dir", 1), file("small", 5, 1)];
        SortOrder::new(SortKey::Size, SortDirection::Ascending).sort(&mut list);
        assert_eq!(names(&list), ["dir", "small", "big"]);
    }

    #[test]
    fn name_sort_is_natural_and_case_insensitive() {
        let mut list = vec![
            file("file10", 1, 1),
            file("File2", 1, 1),
            file("apple", 1, 1),
            file("file02a", 1, 1),
        ];
        SortOrder::new(SortKey::Name, SortDirection::Ascending).sort(&mut list);
        assert_eq!(names(&list), ["apple", "File2", "file02a", "file10"]);
    }

    #[test]
    fn kind_sort_groups_by_kind_then_label() {
        let mut list = vec![
            FileEntry::new("1", "b.pdf", ""),
            FileEntry::new("2", "a.mp4", ""),
            FileEntry::new("3", "c.zip", ""),
            FileEntry::new("4", "d.mkv", ""),
        ];
        SortOrder::new(SortKey::Kind, SortDirection::Ascending).sort(&mut list);
        assert_eq!(names(&list), ["c.zip", "d.mkv", "a.mp4", "b.pdf"]);
    }

    #[test]
    fn toggling_direction() {
        assert_eq!(
            SortDirection::Ascending.toggled(),
            SortDirection::Descending
        );
    }
}
