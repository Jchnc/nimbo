//! The two glyphs that stand for a file: the folder icon and the colored
//! tag with the extension.

use gpui_kit::prelude::*;
use gpui_kit::{FontWeight, Pixels, SharedString, div};
use nimbo_core::FileKind;

use super::Icon;
use crate::assets::IconName;
use crate::theme::Colors;
use crate::ui::metrics;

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

/// How big a file-type tag is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagSize {
    /// In a table row.
    Row,
    /// In the details panel preview.
    Large,
}

/// The tag showing a file's extension, colored by its family.
pub fn type_tag(
    colors: &Colors,
    kind: FileKind,
    label: impl Into<SharedString>,
    size: TagSize,
) -> impl IntoElement {
    let tag = colors.tags.of(kind);
    let (width, height, radius, font) = match size {
        TagSize::Row => (
            metrics::TAG_WIDTH,
            metrics::TAG_HEIGHT,
            metrics::TAG_RADIUS,
            metrics::TAG_FONT_SIZE,
        ),
        TagSize::Large => (
            metrics::TAG_LARGE_WIDTH,
            metrics::TAG_LARGE_HEIGHT,
            metrics::TAG_LARGE_RADIUS,
            metrics::TAG_LARGE_FONT_SIZE,
        ),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(width)
        .h(height)
        .rounded(radius)
        .bg(tag.bg)
        .text_color(tag.fg)
        .font_family(metrics::FONT_MONO)
        .text_size(font)
        .font_weight(FontWeight::MEDIUM)
        .overflow_hidden()
        .child(label.into())
}
