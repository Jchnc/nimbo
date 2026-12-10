use crate::FOLDER_MIME;
use crate::kind::{FileKind, extension};

const PDF_EXTENSIONS: &[&str] = &["pdf"];
const DOCUMENT_EXTENSIONS: &[&str] = &["doc", "docx", "dot", "dotx", "odt", "rtf", "pages"];
const TEXT_EXTENSIONS: &[&str] = &["txt", "md", "markdown", "log", "rst", "nfo"];
const SPREADSHEET_EXTENSIONS: &[&str] = &["xls", "xlsx", "xlsm", "ods", "csv", "tsv", "numbers"];
const PRESENTATION_EXTENSIONS: &[&str] = &["ppt", "pptx", "pps", "ppsx", "odp", "key"];
const CODE_EXTENSIONS: &[&str] = &[
    "rs", "js", "jsx", "mjs", "cjs", "ts", "tsx", "py", "rb", "go", "java", "kt", "c", "h", "cpp",
    "hpp", "cs", "php", "swift", "lua", "sh", "bash", "zsh", "ps1", "bat", "cmd", "json", "toml",
    "yaml", "yml", "xml", "html", "htm", "css", "scss", "sql", "ini", "conf", "ipynb", "vue",
    "svelte",
];
const EXECUTABLE_EXTENSIONS: &[&str] =
    &["exe", "msi", "dmg", "pkg", "apk", "deb", "rpm", "appimage"];
const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "woff", "woff2", "eot"];
const DESIGN_EXTENSIONS: &[&str] = &["psd", "ai", "fig", "sketch", "xd", "indd", "afdesign"];
const MODEL_EXTENSIONS: &[&str] = &[
    "blend", "obj", "stl", "fbx", "3ds", "dae", "glb", "gltf", "step", "stp", "dwg", "dxf",
];
const EXTRA_ARCHIVE_EXTENSIONS: &[&str] = &["zst", "iso"];

const SPREADSHEET_MIMES: &[&str] = &[
    "text/csv",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.oasis.opendocument.spreadsheet",
];
const PRESENTATION_MIMES: &[&str] = &[
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.presentation",
];
const DOCUMENT_MIMES: &[&str] = &[
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.oasis.opendocument.text",
    "application/rtf",
];
const CODE_MIMES: &[&str] = &[
    "text/html",
    "text/css",
    "text/javascript",
    "text/x-python",
    "text/x-shellscript",
    "text/xml",
    "application/json",
    "application/xml",
    "application/javascript",
    "application/x-sh",
    "application/x-yaml",
    "application/toml",
    "application/vnd.google-apps.script",
];
const EXECUTABLE_MIMES: &[&str] = &[
    "application/x-msdownload",
    "application/x-msdos-program",
    "application/x-msi",
    "application/x-apple-diskimage",
    "application/vnd.android.package-archive",
    "application/x-debian-package",
    "application/x-rpm",
];

/// Fine-grained file category used to pick an icon.
///
/// Unlike [`FileKind`], which drives filters, sorting and the cache, this is
/// presentation-only: it is derived on demand from the name and MIME type and
/// never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileType {
    Folder,
    Archive,
    Video,
    Audio,
    Image,
    Pdf,
    /// Word processor documents, including Google Docs and forms.
    Document,
    /// Plain text and markdown.
    Text,
    Spreadsheet,
    Presentation,
    Code,
    /// Executables and installers.
    Executable,
    Font,
    /// Design files such as Photoshop, Illustrator and Figma.
    Design,
    /// 3D models and CAD drawings.
    Model3d,
    Generic,
}

impl FileType {
    /// Classifies a file from its name and MIME type.
    ///
    /// Drive-native types come first, then the extension tables (uploads often
    /// carry a generic `application/octet-stream`), then the MIME type, and
    /// finally the coarser [`FileKind`].
    pub fn classify(name: &str, mime_type: &str) -> Self {
        if mime_type == FOLDER_MIME {
            return Self::Folder;
        }
        if mime_type.starts_with("application/vnd.google-apps.") {
            return Self::from_native(mime_type);
        }
        extension(name)
            .and_then(|ext| Self::from_extension(&ext))
            .or_else(|| Self::from_mime(&mime_type.to_ascii_lowercase()))
            .unwrap_or_else(|| Self::from_kind(FileKind::classify(name, mime_type)))
    }

    fn from_native(mime_type: &str) -> Self {
        match mime_type.strip_prefix("application/vnd.google-apps.") {
            Some("document" | "form") => Self::Document,
            Some("spreadsheet") => Self::Spreadsheet,
            Some("presentation") => Self::Presentation,
            Some("drawing") => Self::Design,
            Some("script") => Self::Code,
            _ => Self::Generic,
        }
    }

    fn from_extension(ext: &str) -> Option<Self> {
        [
            (PDF_EXTENSIONS, Self::Pdf),
            (DOCUMENT_EXTENSIONS, Self::Document),
            (TEXT_EXTENSIONS, Self::Text),
            (SPREADSHEET_EXTENSIONS, Self::Spreadsheet),
            (PRESENTATION_EXTENSIONS, Self::Presentation),
            (CODE_EXTENSIONS, Self::Code),
            (EXECUTABLE_EXTENSIONS, Self::Executable),
            (FONT_EXTENSIONS, Self::Font),
            (DESIGN_EXTENSIONS, Self::Design),
            (MODEL_EXTENSIONS, Self::Model3d),
            (EXTRA_ARCHIVE_EXTENSIONS, Self::Archive),
        ]
        .into_iter()
        .find_map(|(list, file_type)| list.contains(&ext).then_some(file_type))
    }

    fn from_mime(mime: &str) -> Option<Self> {
        let listed = [
            (SPREADSHEET_MIMES, Self::Spreadsheet),
            (PRESENTATION_MIMES, Self::Presentation),
            (DOCUMENT_MIMES, Self::Document),
            (CODE_MIMES, Self::Code),
            (EXECUTABLE_MIMES, Self::Executable),
        ]
        .into_iter()
        .find_map(|(list, file_type)| list.contains(&mime).then_some(file_type));
        listed.or_else(|| match mime {
            "application/pdf" => Some(Self::Pdf),
            "text/plain" | "text/markdown" => Some(Self::Text),
            _ if mime.starts_with("font/") || mime.starts_with("application/font-") => {
                Some(Self::Font)
            }
            _ => None,
        })
    }

    fn from_kind(kind: FileKind) -> Self {
        match kind {
            FileKind::Folder => Self::Folder,
            FileKind::Archive => Self::Archive,
            FileKind::Video => Self::Video,
            FileKind::Audio => Self::Audio,
            FileKind::Image => Self::Image,
            FileKind::Doc => Self::Document,
            FileKind::Other => Self::Generic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OCTET: &str = "application/octet-stream";

    #[test]
    fn classifies_by_extension() {
        let cases = [
            ("a.pdf", FileType::Pdf),
            ("a.DOCX", FileType::Document),
            ("notes.md", FileType::Text),
            ("budget.xlsx", FileType::Spreadsheet),
            ("data.csv", FileType::Spreadsheet),
            ("deck.pptx", FileType::Presentation),
            ("main.rs", FileType::Code),
            ("config.toml", FileType::Code),
            ("index.html", FileType::Code),
            ("setup.exe", FileType::Executable),
            ("app.apk", FileType::Executable),
            ("Geist.woff2", FileType::Font),
            ("logo.psd", FileType::Design),
            ("scene.blend", FileType::Model3d),
            ("backup.tar.gz", FileType::Archive),
            ("disk.iso", FileType::Archive),
            ("clip.mkv", FileType::Video),
            ("song.flac", FileType::Audio),
            ("photo.heic", FileType::Image),
            ("vector.svg", FileType::Image),
            ("blob.bin", FileType::Generic),
            ("README", FileType::Generic),
        ];
        for (name, expected) in cases {
            assert_eq!(FileType::classify(name, OCTET), expected, "{name}");
        }
    }

    #[test]
    fn classifies_by_mime_without_extension() {
        let cases = [
            ("application/pdf", FileType::Pdf),
            ("text/plain", FileType::Text),
            ("text/csv", FileType::Spreadsheet),
            (
                "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                FileType::Presentation,
            ),
            ("application/msword", FileType::Document),
            ("application/json", FileType::Code),
            ("application/x-msdownload", FileType::Executable),
            ("font/ttf", FileType::Font),
            ("video/mp4", FileType::Video),
            ("audio/mpeg", FileType::Audio),
            ("image/png", FileType::Image),
            ("application/zip", FileType::Archive),
            (OCTET, FileType::Generic),
        ];
        for (mime, expected) in cases {
            assert_eq!(FileType::classify("x", mime), expected, "{mime}");
        }
    }

    #[test]
    fn classifies_folders_and_native_types() {
        assert_eq!(FileType::classify("src.zip", FOLDER_MIME), FileType::Folder);
        let native = |suffix: &str| {
            FileType::classify("Untitled", &format!("application/vnd.google-apps.{suffix}"))
        };
        assert_eq!(native("document"), FileType::Document);
        assert_eq!(native("form"), FileType::Document);
        assert_eq!(native("spreadsheet"), FileType::Spreadsheet);
        assert_eq!(native("presentation"), FileType::Presentation);
        assert_eq!(native("drawing"), FileType::Design);
        assert_eq!(native("script"), FileType::Code);
        assert_eq!(native("shortcut"), FileType::Generic);
        assert_eq!(native("site"), FileType::Generic);
    }

    #[test]
    fn extension_wins_over_generic_mime_only() {
        assert_eq!(FileType::classify("a.rs", "text/plain"), FileType::Code);
        assert_eq!(
            FileType::classify("a.txt", "application/pdf"),
            FileType::Text
        );
    }

    #[test]
    fn refines_without_contradicting_the_kind() {
        let cases = [
            ("a.zip", FileKind::Archive, FileType::Archive),
            ("a.mp4", FileKind::Video, FileType::Video),
            ("a.mp3", FileKind::Audio, FileType::Audio),
            ("a.png", FileKind::Image, FileType::Image),
            ("a.pdf", FileKind::Doc, FileType::Pdf),
            ("a.md", FileKind::Doc, FileType::Text),
            ("a.docx", FileKind::Doc, FileType::Document),
        ];
        for (name, kind, file_type) in cases {
            assert_eq!(FileKind::classify(name, OCTET), kind, "{name}");
            assert_eq!(FileType::classify(name, OCTET), file_type, "{name}");
        }
    }
}
