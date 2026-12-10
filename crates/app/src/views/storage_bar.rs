//! The storage summary of the sidebar footer: a sentence ("165,9 GB de 2 TB
//! usados"), a bar split by kind of file and, on hover, the legend.

use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Hsla, Render, Window, div, relative};
use nimbo_core::FileType;

use crate::drive_model::DriveModel;
use crate::format::{storage_size, storage_usage};
use crate::state::Storage;
use crate::storage::{Segment, StorageCategory};
use crate::theme::{Colors, EnvExt};
use crate::ui::metrics;

/// The color of a category: the file-type icon colors, so the bar matches
/// the icons of the list, and a neutral for everything else.
fn category_color(category: StorageCategory, colors: &Colors) -> Hsla {
    let tint = |file_type| colors.file_types.of(file_type).fg;
    match category {
        StorageCategory::Video => tint(FileType::Video),
        StorageCategory::Images => tint(FileType::Image),
        StorageCategory::Audio => tint(FileType::Audio),
        StorageCategory::Documents => tint(FileType::Document),
        StorageCategory::Archives => tint(FileType::Archive),
        StorageCategory::Other => colors.text2,
    }
}

/// The summary and bar for the account's quota; `None` while it is unknown.
pub fn storage_block(drive: &DriveModel, cx: &App) -> Option<impl IntoElement> {
    let storage = drive.quota()?;
    let segments = drive.storage_segments();
    let env = cx.env();
    let colors = env.colors().clone();
    let summary = storage_usage(&env.i18n, storage);
    let tooltip = Legend::new(storage, &segments, cx);

    let bar = div()
        .flex()
        .gap(metrics::STORAGE_SEGMENT_GAP)
        .h(metrics::STORAGE_BAR_HEIGHT)
        .overflow_hidden()
        .rounded(metrics::RADIUS_FULL)
        .bg(colors.hover)
        .children(segments.iter().map(|segment| {
            div()
                .flex_none()
                .h_full()
                .w(relative(segment.fraction))
                .min_w(metrics::STORAGE_SEGMENT_MIN_WIDTH)
                .bg(category_color(segment.category, &colors))
        }));

    Some(
        div()
            .id("storage")
            .flex()
            .flex_col()
            .gap(metrics::STORAGE_GAP)
            .px(metrics::STORAGE_PADDING_X)
            .py(metrics::STORAGE_PADDING_Y)
            .rounded(metrics::RADIUS_CONTROL)
            .text_size(metrics::FONT_SIZE_SMALL)
            .text_color(colors.text2)
            .child(div().truncate().child(summary))
            .child(bar)
            .tooltip(move |_, cx| AnyView::from(cx.new(|_| tooltip.clone()))),
    )
}

/// One line of the legend.
#[derive(Debug, Clone)]
struct Row {
    color: Hsla,
    label: String,
    size: String,
}

/// The hover card with the breakdown by kind.
#[derive(Debug, Clone)]
struct Legend {
    title: String,
    colors: Colors,
    rows: Vec<Row>,
}

impl Legend {
    fn new(storage: Storage, segments: &[Segment], cx: &App) -> Self {
        let env = cx.env();
        let colors = env.colors().clone();
        let mut rows: Vec<Row> = segments
            .iter()
            .map(|segment| Row {
                color: category_color(segment.category, &colors),
                label: env.t(segment.category.label_key()),
                size: storage_size(&env.i18n, segment.bytes),
            })
            .collect();
        if let Some(total) = storage.total {
            rows.push(Row {
                color: colors.border,
                label: env.t("storage.free"),
                size: storage_size(&env.i18n, total.saturating_sub(storage.used)),
            });
        }
        Self {
            title: env.t("storage.title"),
            colors,
            rows,
        }
    }
}

impl Render for Legend {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &self.colors;
        div()
            .flex()
            .flex_col()
            .gap(metrics::STORAGE_TOOLTIP_GAP)
            .w(metrics::STORAGE_TOOLTIP_WIDTH)
            .p(metrics::STORAGE_TOOLTIP_PADDING)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_MENU)
            .bg(colors.panel)
            .text_color(colors.text)
            .text_size(metrics::FONT_SIZE_SMALL)
            .shadow(colors.shadow.clone())
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_BASE)
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::STORAGE_TOOLTIP_ROW_GAP)
                    .children(self.rows.iter().map(|row| {
                        div()
                            .flex()
                            .items_center()
                            .gap(metrics::STORAGE_TOOLTIP_GAP)
                            .child(
                                div()
                                    .flex_none()
                                    .size(metrics::STORAGE_DOT_SIZE)
                                    .rounded(metrics::RADIUS_FULL)
                                    .bg(row.color),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(row.label.clone()))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(colors.text2)
                                    .font_family(metrics::FONT_MONO)
                                    .child(row.size.clone()),
                            )
                    })),
            )
    }
}
