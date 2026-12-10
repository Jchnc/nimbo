//! Recognizing the links that Google Drive and the Google editors hand out.

use crate::{FileId, View};

/// Hosts whose links name Drive items.
const HOSTS: [&str; 3] = [
    "drive.google.com",
    "docs.google.com",
    "drive.usercontent.google.com",
];

/// Editors on `docs.google.com` whose `/d/<id>` links name a file.
const EDITORS: [&str; 6] = [
    "document",
    "spreadsheets",
    "presentation",
    "forms",
    "drawings",
    "file",
];

/// What a Drive link points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriveLink {
    Folder(FileId),
    File(FileId),
    /// An id whose link does not say whether it is a folder or a file.
    Item(FileId),
    /// One of Drive's own places, such as the trash.
    View(View),
}

impl DriveLink {
    /// Reads `text` as a Drive link, or `None` when it is something else.
    ///
    /// The scheme is optional and so are the `/u/<n>` account segments, so
    /// both `https://drive.google.com/drive/u/1/folders/<id>` and
    /// `drive.google.com/drive/folders/<id>` are understood.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let rest = strip_scheme(text);
        let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        if !HOSTS.contains(&host) {
            return None;
        }
        let tail = tail.split('#').next().unwrap_or_default();
        let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
        let segments = path_segments(path);
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();

        let query_id = || query_value(query, "id").map(FileId::new);
        match segments.as_slice() {
            ["drive", "folders", id, ..] if is_id(id) => Some(Self::Folder(FileId::new(*id))),
            ["drive"] | ["drive", "my-drive"] => Some(Self::View(View::MyDriveRoot)),
            ["drive", "recent"] => Some(Self::View(View::Recent)),
            ["drive", "starred"] => Some(Self::View(View::Starred)),
            ["drive", "shared-with-me"] => Some(Self::View(View::SharedWithMe)),
            ["drive", "shared-drives"] => Some(Self::View(View::SharedDrives)),
            ["drive", "trash"] => Some(Self::View(View::Trash)),
            ["file", "d", id, ..] if is_id(id) => Some(Self::File(FileId::new(*id))),
            [editor, "d", id, ..] if EDITORS.contains(editor) && is_id(id) => {
                Some(Self::File(FileId::new(*id)))
            }
            ["open"] => query_id().map(Self::Item),
            ["uc"] => query_id().map(Self::File),
            ["folderview"] => query_id().map(Self::Folder),
            _ => None,
        }
    }
}

fn strip_scheme(text: &str) -> &str {
    for scheme in ["https://", "http://"] {
        if text.len() >= scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme) {
            return &text[scheme.len()..];
        }
    }
    text
}

/// The segments of `path` without the `/u/<n>` account selector, which can
/// sit after any prefix (`/drive/u/1/…`, `/document/u/0/d/…`), and without
/// the `mobile` marker of phone links.
fn path_segments(path: &str) -> Vec<String> {
    let raw: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let mut segments = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        let segment = raw[index];
        let selects_account = segment == "u"
            && raw
                .get(index + 1)
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if selects_account {
            index += 2;
            continue;
        }
        if segment != "mobile" {
            // Keywords are lowercase; ids are case sensitive and keep their case.
            segments.push(segment.to_owned());
        }
        index += 1;
    }
    segments
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, value)| *name == key && is_id(value))
        .map(|(_, value)| value)
}

/// Drive ids are made of letters, digits, `-` and `_`.
fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str) -> Option<DriveLink> {
        Some(DriveLink::Folder(FileId::new(id)))
    }

    fn file(id: &str) -> Option<DriveLink> {
        Some(DriveLink::File(FileId::new(id)))
    }

    #[test]
    fn reads_folder_links() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/drive/folders/1AbC_dEf-9"),
            folder("1AbC_dEf-9")
        );
        assert_eq!(
            DriveLink::parse("drive.google.com/drive/folders/1AbC?usp=sharing"),
            folder("1AbC")
        );
        assert_eq!(
            DriveLink::parse("  https://drive.google.com/drive/folders/1AbC/  "),
            folder("1AbC")
        );
    }

    #[test]
    fn skips_the_account_selector() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/drive/u/2/folders/1AbC"),
            folder("1AbC")
        );
        assert_eq!(
            DriveLink::parse("https://drive.google.com/file/u/0/d/1AbC/view"),
            file("1AbC")
        );
        assert_eq!(
            DriveLink::parse("https://docs.google.com/document/u/1/d/1AbC/edit"),
            file("1AbC")
        );
    }

    #[test]
    fn reads_phone_links() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/drive/mobile/folders/1AbC"),
            folder("1AbC")
        );
    }

    #[test]
    fn reads_file_links() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/file/d/1AbC/view?usp=sharing"),
            file("1AbC")
        );
        assert_eq!(
            DriveLink::parse("https://drive.google.com/uc?id=1AbC&export=download"),
            file("1AbC")
        );
    }

    #[test]
    fn reads_editor_links() {
        for editor in ["document", "spreadsheets", "presentation", "forms"] {
            let url = format!("https://docs.google.com/{editor}/d/1AbC/edit#gid=0");
            assert_eq!(DriveLink::parse(&url), file("1AbC"), "{url}");
        }
    }

    #[test]
    fn open_links_do_not_say_what_they_point_at() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/open?id=1AbC"),
            Some(DriveLink::Item(FileId::new("1AbC")))
        );
        assert_eq!(
            DriveLink::parse("https://drive.google.com/open?usp=x&id=1AbC"),
            Some(DriveLink::Item(FileId::new("1AbC")))
        );
        assert_eq!(DriveLink::parse("https://drive.google.com/open"), None);
    }

    #[test]
    fn reads_the_legacy_folder_view() {
        assert_eq!(
            DriveLink::parse("https://drive.google.com/folderview?id=1AbC&usp=sharing"),
            folder("1AbC")
        );
    }

    #[test]
    fn reads_drive_places() {
        let view = |link: &str| DriveLink::parse(link);
        assert_eq!(
            view("https://drive.google.com/drive/my-drive"),
            Some(DriveLink::View(View::MyDriveRoot))
        );
        assert_eq!(
            view("https://drive.google.com/drive/u/0/my-drive"),
            Some(DriveLink::View(View::MyDriveRoot))
        );
        assert_eq!(
            view("https://drive.google.com/drive/trash"),
            Some(DriveLink::View(View::Trash))
        );
        assert_eq!(
            view("https://drive.google.com/drive/shared-with-me"),
            Some(DriveLink::View(View::SharedWithMe))
        );
        assert_eq!(
            view("https://drive.google.com/drive/recent"),
            Some(DriveLink::View(View::Recent))
        );
        assert_eq!(
            view("https://drive.google.com/drive/starred"),
            Some(DriveLink::View(View::Starred))
        );
    }

    #[test]
    fn ignores_the_scheme_case_and_www() {
        assert_eq!(
            DriveLink::parse("HTTPS://Drive.Google.com/drive/folders/1AbC"),
            folder("1AbC")
        );
        assert_eq!(
            DriveLink::parse("http://www.drive.google.com/drive/folders/1AbC"),
            folder("1AbC")
        );
    }

    #[test]
    fn rejects_everything_else() {
        for text in [
            "",
            "Mi unidad/Storage Backup",
            "https://example.com/drive/folders/1AbC",
            "https://drive.google.com/drive/folders/",
            "https://drive.google.com/drive/search?q=cats",
            "https://drive.google.com/drive/folders/1Ab!C",
            "https://evildrive.google.com.example.org/file/d/1AbC",
            "folders/1AbC",
        ] {
            assert_eq!(DriveLink::parse(text), None, "{text:?}");
        }
    }
}
