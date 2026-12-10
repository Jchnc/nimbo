//! File-type icons.
//!
//! ```ignore
//! FileIcon::new(&entry).size(FileIconSize::Row)
//! ```
//!
//! # Contract
//!
//! - [`FileIcon`] draws the icon of a [`FileEntry`]. It is a square element of
//!   `FileIconSize`'s pixel size (see [`FileIconSize::pixels`]) that does not
//!   shrink in a flex row, so callers only position it. The default size is
//!   [`FileIconSize::Row`].
//! - [`FileIconSize::Compact`] (16px) is for dense tables, `Row` (24px) for the
//!   list, `Grid` (56px) for grid cards and `Details` (80px) for the details
//!   panel preview. Sizes are defined in `ui::metrics`.
//! - The type comes from [`FileEntry::file_type`]: a page with a folded corner,
//!   tinted per type with a Lucide glyph, or a folder in the accent color. A
//!   shared folder carries a users glyph, and a shortcut a small arrow badge in
//!   its corner.
//! - Colors are read from the active palette (`file_types` tokens), so the icon
//!   follows theme changes without any caller involvement.

use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, Window, div};
use nimbo_core::{FileEntry, FileType};

use super::Icon;
use crate::assets::IconName;
use crate::theme::{Colors, EnvExt};
use crate::ui::metrics::{self, FileIconSpec};

/// A folder with a soft accent fill and an accent outline, `size` wide.
pub fn folder_glyph(colors: &Colors, size: Pixels, stroke: f32) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .size(size)
        .child(
            Icon::new(IconName::Folder)
                .size(size)
                .filled()
                .color(colors.accent_soft),
        )
        .child(
            div().absolute().top_0().left_0().child(
                Icon::new(IconName::Folder)
                    .size(size)
                    .stroke(stroke)
                    .color(colors.accent_text),
            ),
        )
}

/// Where a file icon is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FileIconSize {
    /// Dense table rows.
    Compact,
    /// Rows of the list view.
    #[default]
    Row,
    /// Grid view cards.
    Grid,
    /// Preview in the details panel.
    Details,
}

impl FileIconSize {
    fn spec(self) -> FileIconSpec {
        match self {
            Self::Compact => metrics::FILE_ICON_COMPACT,
            Self::Row => metrics::FILE_ICON_ROW,
            Self::Grid => metrics::FILE_ICON_GRID,
            Self::Details => metrics::FILE_ICON_DETAILS,
        }
    }

    /// Side of the square icon.
    pub fn pixels(self) -> Pixels {
        self.spec().size
    }
}

/// The icon of a file or folder.
#[derive(IntoElement)]
pub struct FileIcon {
    file_type: FileType,
    shared: bool,
    shortcut: bool,
    size: FileIconSize,
}

impl FileIcon {
    pub fn new(entry: &FileEntry) -> Self {
        Self {
            file_type: entry.file_type(),
            shared: entry.shared,
            shortcut: entry.is_shortcut(),
            size: FileIconSize::default(),
        }
    }

    pub fn size(mut self, size: FileIconSize) -> Self {
        self.size = size;
        self
    }
}

/// The Lucide glyph drawn on the page of a file type, if it has one.
fn glyph(file_type: FileType) -> Option<IconName> {
    match file_type {
        FileType::Archive => Some(IconName::Archive),
        FileType::Video => Some(IconName::Play),
        FileType::Audio => Some(IconName::Music),
        FileType::Image => Some(IconName::Image),
        FileType::Pdf => Some(IconName::BookOpen),
        FileType::Document => Some(IconName::Type),
        FileType::Text => Some(IconName::TextAlignStart),
        FileType::Spreadsheet => Some(IconName::Grid3x3),
        FileType::Presentation => Some(IconName::Presentation),
        FileType::Code => Some(IconName::CodeXml),
        FileType::Executable => Some(IconName::Cpu),
        FileType::Font => Some(IconName::ALargeSmall),
        FileType::Design => Some(IconName::PenTool),
        FileType::Model3d => Some(IconName::Box),
        FileType::Folder | FileType::Generic => None,
    }
}

/// `glyph` drawn centered horizontally in a square of `size`, with its center
/// `center` of the way down.
fn centered_glyph(
    glyph: IconName,
    size: Pixels,
    spec: FileIconSpec,
    center: f32,
    color: gpui_kit::Hsla,
) -> impl IntoElement {
    let side = size * spec.glyph_share;
    div()
        .absolute()
        .left(size * 0.5 - side * 0.5)
        .top(size * center - side * 0.5)
        .child(
            Icon::new(glyph)
                .size(side)
                .stroke(spec.glyph_stroke)
                .color(color),
        )
}

impl RenderOnce for FileIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.env().colors();
        let spec = self.size.spec();
        let size = spec.size;
        let base = div().relative().flex_none().size(size);

        let body = if self.file_type == FileType::Folder {
            let mut folder = base.child(folder_glyph(colors, size, spec.outline_stroke));
            if self.shared {
                folder = folder.child(centered_glyph(
                    IconName::Users,
                    size,
                    spec,
                    metrics::FILE_ICON_FOLDER_GLYPH_CENTER,
                    colors.accent_text,
                ));
            }
            folder
        } else {
            let tint = colors.file_types.of(self.file_type);
            let mut page = base
                .child(Icon::new(IconName::File).size(size).filled().color(tint.bg))
                .child(
                    div().absolute().top_0().left_0().child(
                        Icon::new(IconName::File)
                            .size(size)
                            .stroke(spec.outline_stroke)
                            .color(tint.fg),
                    ),
                );
            if let Some(glyph) = glyph(self.file_type) {
                page = page.child(centered_glyph(
                    glyph,
                    size,
                    spec,
                    metrics::FILE_ICON_PAGE_GLYPH_CENTER,
                    tint.fg,
                ));
            }
            page
        };

        if !self.shortcut {
            return body;
        }
        let badge = size * metrics::FILE_ICON_BADGE_SHARE;
        let overhang = size * metrics::FILE_ICON_BADGE_OVERHANG;
        body.child(
            div()
                .absolute()
                .right(-overhang)
                .bottom(-overhang)
                .flex()
                .items_center()
                .justify_center()
                .size(badge)
                .rounded_full()
                .bg(colors.text)
                .child(
                    Icon::new(IconName::ArrowUpRight)
                        .size(badge * metrics::FILE_ICON_BADGE_GLYPH_SHARE)
                        .stroke(metrics::FILE_ICON_BADGE_STROKE)
                        .color(colors.bg),
                ),
        )
    }
}

/// The plain folder icon for places that have no entry, such as the folder
/// open in the details panel.
pub fn folder_icon(colors: &Colors, size: FileIconSize) -> impl IntoElement {
    folder_glyph(colors, size.pixels(), size.spec().outline_stroke)
}
