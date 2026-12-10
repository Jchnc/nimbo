use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, Window, div, relative};
use nimbo_config::Theme;

use crate::theme::{EnvExt, apply_appearance, hsla};
use crate::ui::components::{Menu, ring};
use crate::ui::metrics;

/// The theme and accent picker that opens above the sidebar footer.
#[derive(IntoElement)]
pub struct AppearancePopover;

impl RenderOnce for AppearancePopover {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let palette = env.palette();
        let accent_name = env
            .catalog
            .accents()
            .get(&palette.accent_id)
            .map(|accent| env.t(&accent.name_key))
            .unwrap_or_default();

        let themes = env.catalog.themes().iter().map(|theme| {
            theme_card(
                theme,
                theme.id == palette.theme_id,
                env.t(&theme.name_key),
                cx,
            )
        });
        let swatches = env.catalog.accents().iter().map(|accent| {
            let selected = accent.id == palette.accent_id;
            let id = accent.id.clone();
            let theme_id = palette.theme_id.clone();
            div()
                .id(ElementId::from(format!("accent-{id}")))
                .size(metrics::SWATCH_SIZE)
                .rounded(metrics::RADIUS_FULL)
                .border(metrics::SWATCH_BORDER)
                .border_color(colors.panel)
                .bg(hsla(accent.colors(palette.kind).accent))
                .cursor_pointer()
                .shadow(if selected {
                    ring(metrics::RING_WIDTH_SELECTED, colors.text)
                } else {
                    ring(metrics::RING_WIDTH, colors.border)
                })
                .on_click(move |_, _, cx| apply_appearance(&theme_id, &id, cx))
        });

        Menu::new()
            .w(metrics::APPEARANCE_WIDTH)
            .p(metrics::APPEARANCE_PADDING)
            .gap(metrics::APPEARANCE_GAP)
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_BASE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(env.t("appearance.title")),
            )
            .child(
                div()
                    .grid()
                    .grid_cols(3)
                    .gap(metrics::THEME_GRID_GAP)
                    .children(themes),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::ACCENT_SECTION_GAP)
                    .child(
                        div()
                            .flex()
                            .whitespace_nowrap()
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .text_color(colors.text2)
                            .child(
                                div()
                                    .flex_none()
                                    .child(format!("{} · ", env.t("appearance.accent_label"))),
                            )
                            .child(div().flex_none().text_color(colors.text).child(accent_name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(metrics::SWATCH_GAP)
                            .children(swatches),
                    ),
            )
    }
}

/// A theme card: a miniature built from the theme's own colors, with the
/// current accent, and the theme's name.
fn theme_card(theme: &Theme, selected: bool, name: String, cx: &App) -> impl IntoElement {
    let env = cx.env();
    let colors = env.colors();
    let preview = theme.preview;
    let theme_id = theme.id.clone();
    let accent_id = env.palette().accent_id.clone();
    let line = |share: f32, color| {
        div()
            .h(metrics::THEME_PREVIEW_LINE_HEIGHT)
            .w(relative(share))
            .rounded(metrics::THEME_PREVIEW_LINE_RADIUS)
            .bg(color)
    };
    div()
        .id(ElementId::from(format!("theme-{}", theme.id)))
        .flex()
        .flex_col()
        .gap(metrics::THEME_CARD_GAP)
        .text_size(metrics::FONT_SIZE_SMALL)
        .text_color(if selected { colors.text } else { colors.text2 })
        .when(selected, |card| card.font_weight(FontWeight::MEDIUM))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .h(metrics::THEME_PREVIEW_HEIGHT)
                .rounded(metrics::RADIUS_CONTROL)
                .bg(hsla(preview.bg))
                .shadow(if selected {
                    ring(metrics::RING_WIDTH_SELECTED, colors.accent)
                } else {
                    ring(metrics::RING_WIDTH, colors.border)
                })
                .child(div().w(relative(metrics::THEME_PREVIEW_SIDEBAR_SHARE)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(metrics::THEME_PREVIEW_LINE_GAP)
                        .mt(metrics::THEME_PREVIEW_PANEL_MARGIN_TOP)
                        .p(metrics::THEME_PREVIEW_PANEL_PADDING)
                        .rounded_tl(metrics::THEME_PREVIEW_PANEL_RADIUS)
                        .rounded_br(metrics::RADIUS_CONTROL)
                        .bg(hsla(preview.panel))
                        .child(line(metrics::THEME_PREVIEW_LINE_LONG, hsla(preview.bar)))
                        .child(line(metrics::THEME_PREVIEW_LINE_SHORT, colors.accent)),
                ),
        )
        .child(name)
        .on_click(move |_, _, cx| apply_appearance(&theme_id, &accent_id, cx))
}
