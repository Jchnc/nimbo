//! Measuring text before it is laid out, for views that adapt to the room
//! they have.

use gpui_kit::{FontWeight, Pixels, Window};

use super::metrics;

/// The drawn width of `text` in the interface font.
pub fn text_width(window: &Window, text: &str, size: Pixels, weight: FontWeight) -> Pixels {
    let mut style = window.text_style();
    style.font_family = metrics::FONT_UI.into();
    style.font_weight = weight;
    let run = style.to_run(text.len());
    window
        .text_system()
        .shape_line(text.to_owned().into(), size, &[run], None)
        .width
}
