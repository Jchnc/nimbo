use std::collections::HashSet;

use serde::Deserialize;

use crate::color::Rgba;
use crate::error::{Error, Result, parse_toml};

/// Whether a theme has a dark or a light surface. Selects the accent variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    Dark,
    Light,
}

/// Surface, text and status colors shared by every view.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeColors {
    pub bg: Rgba,
    pub panel: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub hover: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text2: Rgba,
    /// Decorative icons and placeholders only; not required to meet text contrast.
    pub text3: Rgba,
    pub inv: Rgba,
    pub on_inv: Rgba,
    pub inv_hover: Rgba,
    pub overlay: Rgba,
    /// Dims the window behind a dialog.
    pub backdrop: Rgba,
    /// Scrollbar thumb at rest and under the pointer.
    pub scrollbar_thumb: Rgba,
    pub scrollbar_thumb_hover: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
}

/// Background and foreground of a file-type icon.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileTypeColors {
    pub bg: Rgba,
    pub fg: Rgba,
}

/// Icon colors for each file family. Folders take the accent; plain text and
/// unrecognized files use `muted` / `text2`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileTypePalette {
    pub archive: FileTypeColors,
    pub video: FileTypeColors,
    pub audio: FileTypeColors,
    pub image: FileTypeColors,
    pub doc: FileTypeColors,
    pub pdf: FileTypeColors,
    /// Spreadsheets.
    pub sheet: FileTypeColors,
    /// Presentations.
    pub slides: FileTypeColors,
    pub code: FileTypeColors,
    /// Executables and installers.
    pub exec: FileTypeColors,
    pub font: FileTypeColors,
    /// Design files and 3D models.
    pub design: FileTypeColors,
}

impl FileTypePalette {
    /// Returns every `(family, colors)` pair, in a stable order.
    pub fn entries(&self) -> [(&'static str, FileTypeColors); 12] {
        [
            ("archive", self.archive),
            ("video", self.video),
            ("audio", self.audio),
            ("image", self.image),
            ("doc", self.doc),
            ("pdf", self.pdf),
            ("sheet", self.sheet),
            ("slides", self.slides),
            ("code", self.code),
            ("exec", self.exec),
            ("font", self.font),
            ("design", self.design),
        ]
    }
}

/// One layer of a box shadow.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowLayer {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
}

/// Colors of the window controls that differ from the regular palette.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowColors {
    pub close_hover_bg: Rgba,
    pub close_hover_fg: Rgba,
}

/// Colors of the miniature shown on the theme card in the appearance popover.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePreview {
    pub bg: Rgba,
    pub panel: Rgba,
    pub bar: Rgba,
}

/// A complete theme definition as stored in `assets/themes`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub id: String,
    /// i18n key of the display name.
    pub name_key: String,
    pub kind: ThemeKind,
    pub colors: ThemeColors,
    pub file_types: FileTypePalette,
    pub window: WindowColors,
    pub preview: ThemePreview,
    pub shadow: Vec<ShadowLayer>,
}

impl Theme {
    /// Parses a theme from TOML; `source_name` labels errors.
    pub fn from_toml(source_name: &str, source: &str) -> Result<Self> {
        parse_toml(source_name, source)
    }
}

/// The set of available themes.
#[derive(Debug, Clone)]
pub struct Themes(Vec<Theme>);

impl Themes {
    /// Builds the collection, rejecting duplicate ids.
    pub fn new(themes: Vec<Theme>) -> Result<Self> {
        let mut seen = HashSet::new();
        for theme in &themes {
            if !seen.insert(theme.id.as_str()) {
                return Err(Error::invalid(
                    "theme.id",
                    format!("duplicate theme `{}`", theme.id),
                ));
            }
        }
        Ok(Self(themes))
    }

    /// Looks a theme up by id.
    pub fn get(&self, id: &str) -> Option<&Theme> {
        self.0.iter().find(|theme| theme.id == id)
    }

    /// Iterates themes in definition order.
    pub fn iter(&self) -> impl Iterator<Item = &Theme> {
        self.0.iter()
    }
}
