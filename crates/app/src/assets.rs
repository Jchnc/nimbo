//! Embedded fonts and icons, served to GPUI through an [`AssetSource`].

use std::borrow::Cow;

use anyhow::Result;
use gpui_kit::{App, AssetSource, SharedString};

const FONTS: [&[u8]; 5] = [
    include_bytes!("../../../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-Medium.ttf"),
];

/// The Nimbo mark, shown on the lock screen.
pub const BRAND_MARK: &str = "brand/nimbo-256.png";
const BRAND_MARK_BYTES: &[u8] = include_bytes!("../../../assets/brand/nimbo-256.png");

const ICON_PREFIX: &str = "icons/";
const ICON_EXTENSION: &str = ".svg";
const STROKE_ATTRIBUTE: &str = "stroke-width=\"2\"";

macro_rules! icons {
    ($($variant:ident => $file:literal),+ $(,)?) => {
        /// Every icon the UI can draw. Each one is a file in `assets/icons`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum IconName {
            $($variant),+
        }

        impl IconName {
            fn file_stem(self) -> &'static str {
                match self {
                    $(Self::$variant => $file),+
                }
            }
        }

        const ICONS: &[(&str, &str)] = &[
            $((
                $file,
                include_str!(concat!("../../../assets/icons/", $file, ".svg")),
            )),+
        ];
    };
}

icons! {
    AlignJustify => "align-justify",
    ArrowDown => "arrow-down",
    ArrowUp => "arrow-up",
    LayoutGrid => "layout-grid",
    List => "list",
    ArrowRight => "arrow-right",
    ArrowUpDown => "arrow-up-down",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    CircleAlert => "circle-alert",
    CircleCheck => "circle-check",
    Clock => "clock",
    Cloud => "cloud",
    CloudUpload => "cloud-upload",
    Download => "download",
    Ellipsis => "ellipsis",
    ExternalLink => "external-link",
    File => "file",
    Folder => "folder",
    FolderPlus => "folder-plus",
    Funnel => "funnel",
    HardDrive => "hard-drive",
    Link => "link",
    LogOut => "log-out",
    Palette => "palette",
    PanelRight => "panel-right",
    Pause => "pause",
    Pencil => "pencil",
    Play => "play",
    RefreshCw => "refresh-cw",
    RotateCcw => "rotate-ccw",
    Search => "search",
    Share => "share-2",
    Star => "star",
    Trash => "trash-2",
    Upload => "upload",
    UserPlus => "user-plus",
    Users => "users",
    WindowClose => "window-close",
    WindowMaximize => "window-maximize",
    WindowMinimize => "window-minimize",
    WindowRestore => "window-restore",
    ALargeSmall => "a-large-small",
    Archive => "archive",
    ArrowUpRight => "arrow-up-right",
    BookOpen => "book-open",
    Box => "box",
    CodeXml => "code-xml",
    Cpu => "cpu",
    Grid3x3 => "grid-3x3",
    Image => "image",
    Music => "music",
    PenTool => "pen-tool",
    Presentation => "presentation",
    TextAlignStart => "text-align-start",
    Type => "type",
    X => "x",
    Globe => "globe",
    Lock => "lock",
    Eye => "eye",
    EyeOff => "eye-off",
    Fingerprint => "fingerprint",
    ShieldCheck => "shield-check",
    Sparkles => "sparkles",
}

/// How an icon file is rendered. Encoded into the asset path so [`Assets`]
/// can rewrite the SVG on load.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconStyle {
    /// Stroke width in SVG user units, as in the design.
    pub stroke: f32,
    /// Draw the shape filled instead of outlined.
    pub filled: bool,
}

impl IconName {
    /// The asset path that renders this icon in `style`.
    pub fn path(self, style: IconStyle) -> SharedString {
        let fill = if style.filled { "&fill" } else { "" };
        format!(
            "{ICON_PREFIX}{}{ICON_EXTENSION}?stroke={}{fill}",
            self.file_stem(),
            style.stroke
        )
        .into()
    }
}

/// Serves the embedded icons, restyled on demand, and defers to the
/// component library's own assets for anything else.
#[derive(Debug, Clone, Copy)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_MARK {
            return Ok(Some(Cow::Borrowed(BRAND_MARK_BYTES)));
        }
        let (file, query) = path.split_once('?').unwrap_or((path, ""));
        let Some(stem) = file
            .strip_prefix(ICON_PREFIX)
            .and_then(|name| name.strip_suffix(ICON_EXTENSION))
        else {
            return gpui_kit::assets::Assets.load(path);
        };
        let Some((_, source)) = ICONS.iter().find(|(name, _)| *name == stem) else {
            return Ok(None);
        };
        Ok(Some(Cow::Owned(restyle(source, query).into_bytes())))
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

/// Applies the stroke width and fill requested in the asset query string.
fn restyle(source: &str, query: &str) -> String {
    let mut svg = source.to_owned();
    for option in query.split('&') {
        match option.split_once('=') {
            Some(("stroke", width)) => {
                svg = svg.replace(STROKE_ATTRIBUTE, &format!("stroke-width=\"{width}\""));
            }
            None if option == "fill" => {
                svg = svg
                    .replace("fill=\"none\"", "fill=\"currentColor\"")
                    .replace("stroke=\"currentColor\"", "stroke=\"none\"");
            }
            _ => {}
        }
    }
    svg
}

/// Registers the embedded Geist and Geist Mono faces with the text system.
pub fn register_fonts(cx: &App) -> Result<()> {
    let fonts = FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    cx.text_system().add_fonts(fonts)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restyles_stroke_width() {
        let svg = restyle("<svg stroke-width=\"2\"/>", "stroke=2.4");
        assert_eq!(svg, "<svg stroke-width=\"2.4\"/>");
    }

    #[test]
    fn fill_swaps_stroke_for_fill() {
        let svg = restyle(
            "<svg fill=\"none\" stroke=\"currentColor\"/>",
            "stroke=2&fill",
        );
        assert_eq!(svg, "<svg fill=\"currentColor\" stroke=\"none\"/>");
    }

    #[test]
    fn serves_embedded_icons_and_misses_unknown_ones() {
        let style = IconStyle {
            stroke: 2.0,
            filled: false,
        };
        let loaded = Assets.load(&IconName::Cloud.path(style)).unwrap();
        assert!(loaded.is_some());
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }
}
