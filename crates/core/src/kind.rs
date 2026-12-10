use serde::{Deserialize, Serialize};

/// MIME type Drive uses for folders.
pub const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

/// Maximum length of an extension label, sized for the 28x20 file-type tag.
const MAX_LABEL_LEN: usize = 5;

/// Longest file extension considered real; longer suffixes are treated as part of the name.
const MAX_EXTENSION_LEN: usize = 8;

/// Label returned when nothing better can be derived.
const FALLBACK_LABEL: &str = "FILE";

/// Drive-native (Google protocol) MIME types with their tag label and kind.
const NATIVE_TYPES: &[(&str, &str, FileKind)] = &[
    ("application/vnd.google-apps.document", "DOC", FileKind::Doc),
    (
        "application/vnd.google-apps.spreadsheet",
        "SHEET",
        FileKind::Doc,
    ),
    (
        "application/vnd.google-apps.presentation",
        "SLIDE",
        FileKind::Doc,
    ),
    ("application/vnd.google-apps.drawing", "DRAW", FileKind::Doc),
    ("application/vnd.google-apps.form", "FORM", FileKind::Doc),
    (
        "application/vnd.google-apps.shortcut",
        "LINK",
        FileKind::Other,
    ),
];

const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz"];
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv"];
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus"];
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "heic", "tif", "tiff",
];
const DOC_EXTENSIONS: &[&str] = &["pdf", "md", "txt", "docx", "doc", "odt", "rtf"];

const ARCHIVE_MIMES: &[&str] = &[
    "application/zip",
    "application/x-zip-compressed",
    "application/vnd.rar",
    "application/x-rar-compressed",
    "application/x-7z-compressed",
    "application/x-tar",
    "application/gzip",
    "application/x-gzip",
];
const DOC_MIMES: &[&str] = &[
    "application/pdf",
    "text/plain",
    "text/markdown",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
];

/// Coarse file category that drives the type tag colour and the filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Folder,
    Archive,
    Video,
    Audio,
    Image,
    Doc,
    Other,
}

impl FileKind {
    /// Classifies a file from its name and MIME type.
    ///
    /// Drive-native types and known extensions win over the MIME type, because
    /// uploaded files frequently carry a generic `application/octet-stream`.
    pub fn classify(name: &str, mime_type: &str) -> Self {
        if mime_type == FOLDER_MIME {
            return Self::Folder;
        }
        if let Some((_, _, kind)) = native_type(mime_type) {
            return *kind;
        }
        extension(name)
            .and_then(|ext| Self::from_extension(&ext))
            .unwrap_or_else(|| Self::from_mime(mime_type))
    }

    /// Stable lowercase name, used for the cache `icon_kind` column.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Archive => "archive",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Image => "image",
            Self::Doc => "doc",
            Self::Other => "other",
        }
    }

    /// Inverse of [`FileKind::as_str`].
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Folder,
            Self::Archive,
            Self::Video,
            Self::Audio,
            Self::Image,
            Self::Doc,
            Self::Other,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }

    fn from_extension(ext: &str) -> Option<Self> {
        [
            (ARCHIVE_EXTENSIONS, Self::Archive),
            (VIDEO_EXTENSIONS, Self::Video),
            (AUDIO_EXTENSIONS, Self::Audio),
            (IMAGE_EXTENSIONS, Self::Image),
            (DOC_EXTENSIONS, Self::Doc),
        ]
        .into_iter()
        .find_map(|(list, kind)| list.contains(&ext).then_some(kind))
    }

    fn from_mime(mime_type: &str) -> Self {
        let mime = mime_type.to_ascii_lowercase();
        if mime.starts_with("video/") {
            Self::Video
        } else if mime.starts_with("audio/") {
            Self::Audio
        } else if mime.starts_with("image/") {
            Self::Image
        } else if ARCHIVE_MIMES.contains(&mime.as_str()) {
            Self::Archive
        } else if DOC_MIMES.contains(&mime.as_str()) {
            Self::Doc
        } else {
            Self::Other
        }
    }
}

/// Short uppercase label for the file-type tag, at most five characters.
///
/// Drive-native types use their table label (`DOC`, `SHEET`, ...), other files
/// use their extension (`MP4`, `FLAC`; `.tar.gz` becomes `TGZ`). Folders yield
/// an empty string because they are drawn as an icon. Files without a usable
/// extension fall back to `FILE`.
pub fn extension_label(name: &str, mime_type: &str) -> String {
    if mime_type == FOLDER_MIME {
        return String::new();
    }
    if let Some((_, label, _)) = native_type(mime_type) {
        return (*label).to_owned();
    }
    match extension(name) {
        Some(ext) => ext
            .chars()
            .take(MAX_LABEL_LEN)
            .collect::<String>()
            .to_uppercase(),
        None => FALLBACK_LABEL.to_owned(),
    }
}

fn native_type(mime_type: &str) -> Option<&'static (&'static str, &'static str, FileKind)> {
    NATIVE_TYPES.iter().find(|(mime, ..)| *mime == mime_type)
}

/// Lowercase extension of `name`, with `.tar.gz` folded into `tgz`.
///
/// Returns `None` for names without a dot, dotfiles, trailing dots and
/// suffixes that are too long or not alphanumeric (e.g. `Report v1.2 final`).
pub(crate) fn extension(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if lower.ends_with(".tar.gz") {
        return Some("tgz".to_owned());
    }
    let (stem, ext) = lower.rsplit_once('.')?;
    let valid = !stem.is_empty()
        && !ext.is_empty()
        && ext.chars().count() <= MAX_EXTENSION_LEN
        && ext.chars().all(char::is_alphanumeric);
    valid.then(|| ext.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_extension_over_generic_mime() {
        let octet = "application/octet-stream";
        assert_eq!(FileKind::classify("a.zip", octet), FileKind::Archive);
        assert_eq!(FileKind::classify("a.MKV", octet), FileKind::Video);
        assert_eq!(FileKind::classify("a.flac", octet), FileKind::Audio);
        assert_eq!(FileKind::classify("a.png", octet), FileKind::Image);
        assert_eq!(FileKind::classify("a.md", octet), FileKind::Doc);
        assert_eq!(FileKind::classify("a.bin", octet), FileKind::Other);
    }

    #[test]
    fn classifies_by_mime_without_extension() {
        assert_eq!(FileKind::classify("clip", "video/mp4"), FileKind::Video);
        assert_eq!(FileKind::classify("song", "audio/mpeg"), FileKind::Audio);
        assert_eq!(FileKind::classify("pic", "image/png"), FileKind::Image);
        assert_eq!(
            FileKind::classify("x", "application/zip"),
            FileKind::Archive
        );
        assert_eq!(FileKind::classify("x", "application/pdf"), FileKind::Doc);
        assert_eq!(FileKind::classify("x", ""), FileKind::Other);
    }

    #[test]
    fn classifies_folders_and_native_types() {
        assert_eq!(FileKind::classify("src.zip", FOLDER_MIME), FileKind::Folder);
        let sheet = "application/vnd.google-apps.spreadsheet";
        assert_eq!(FileKind::classify("Budget", sheet), FileKind::Doc);
        let shortcut = "application/vnd.google-apps.shortcut";
        assert_eq!(FileKind::classify("Link", shortcut), FileKind::Other);
    }

    #[test]
    fn labels_use_extension() {
        let octet = "application/octet-stream";
        assert_eq!(extension_label("movie.mp4", octet), "MP4");
        assert_eq!(extension_label("track.FLAC", octet), "FLAC");
        assert_eq!(extension_label("server-backup.tar.gz", octet), "TGZ");
        assert_eq!(extension_label("a.tar.gz.bak", octet), "BAK");
        assert_eq!(extension_label("file.sqlite3x", octet), "SQLIT");
    }

    #[test]
    fn labels_fall_back() {
        let octet = "application/octet-stream";
        assert_eq!(extension_label("README", octet), "FILE");
        assert_eq!(extension_label(".gitignore", octet), "FILE");
        assert_eq!(extension_label("notes.", octet), "FILE");
        assert_eq!(extension_label("Report v1.2 final", octet), "FILE");
        assert_eq!(extension_label("docs", FOLDER_MIME), "");
    }

    #[test]
    fn labels_native_types() {
        let label =
            |suffix: &str| extension_label("x", &format!("application/vnd.google-apps.{suffix}"));
        assert_eq!(label("document"), "DOC");
        assert_eq!(label("spreadsheet"), "SHEET");
        assert_eq!(label("presentation"), "SLIDE");
        assert_eq!(label("drawing"), "DRAW");
        assert_eq!(label("form"), "FORM");
        assert!(
            NATIVE_TYPES
                .iter()
                .all(|(_, label, _)| label.len() <= MAX_LABEL_LEN)
        );
    }

    #[test]
    fn kind_name_round_trips() {
        for kind in [
            FileKind::Folder,
            FileKind::Archive,
            FileKind::Doc,
            FileKind::Other,
        ] {
            assert_eq!(FileKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(FileKind::from_name("nope"), None);
    }
}
