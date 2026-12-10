//! The storage summary of the sidebar footer: a sentence ("165,9 GB de 2 TB
//! usados"), a bar split by kind of file and, on hover, the legend.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, Hsla, Pixels, Render, Window, div, px,
    relative,
};
use nimbo_core::{FileType, View};

use super::skeleton::{pulsing, text_bar};
use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::format::{storage_percent, storage_size, storage_usage};
use crate::loading::Phase;
use crate::state::Storage;
use crate::storage::{Segment, StorageCategory};
use crate::theme::{Colors, Env, EnvExt};
use crate::ui::components::Icon;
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

/// A bar split by category over a track standing for the free space.
fn usage_bar(segments: &[Segment], height: Pixels, colors: &Colors) -> impl IntoElement {
    div()
        .flex()
        .gap(metrics::STORAGE_SEGMENT_GAP)
        .h(height)
        .overflow_hidden()
        .rounded(metrics::RADIUS_FULL)
        .bg(colors.hover)
        .children(segments.iter().map(|segment| {
            div()
                .flex_none()
                .h_full()
                .w(relative(segment.fraction))
                .min_w(metrics::STORAGE_SEGMENT_MIN_WIDTH)
                .bg(category_color(segment.category, colors))
        }))
}

/// The summary and bar for the account's quota. While it is still being read
/// a placeholder of the same size stands in (blank until its skeleton is due,
/// so the footer does not move); `None` once it is known to be unavailable.
pub fn storage_block(model: &Entity<DriveModel>, cx: &App) -> Option<AnyElement> {
    let drive = model.read(cx);
    let phase = drive.quota_phase();
    match drive.quota() {
        Some(storage) if phase != Phase::Skeleton => Some(usage_block(storage, model, cx)),
        _ if phase == Phase::Idle => None,
        _ => Some(storage_skeleton(phase == Phase::Skeleton, cx)),
    }
}

/// The card of the footer, shared by the real block and its placeholder.
fn card() -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("storage")
        .flex()
        .flex_col()
        .gap(metrics::STORAGE_GAP)
        .px(metrics::STORAGE_PADDING_X)
        .py(metrics::STORAGE_PADDING_Y)
        .rounded(metrics::RADIUS_CONTROL)
        .text_size(metrics::FONT_SIZE_SMALL)
}

fn storage_skeleton(bars: bool, cx: &App) -> AnyElement {
    let colors = cx.env().colors();
    let track = div()
        .h(metrics::STORAGE_BAR_HEIGHT)
        .rounded(metrics::RADIUS_FULL)
        .when(bars, |track| track.bg(colors.muted));
    let content = card()
        .child(text_bar(
            colors,
            relative(metrics::SKELETON_STORAGE_TEXT_SHARE),
            bars,
        ))
        .child(track)
        .child(
            text_bar(colors, relative(metrics::SKELETON_STORAGE_LINK_SHARE), bars)
                .mt(metrics::STORAGE_LINK_MARGIN_TOP),
        );
    pulsing("skeleton-storage", content).into_any_element()
}

fn usage_block(storage: Storage, model: &Entity<DriveModel>, cx: &App) -> AnyElement {
    let drive = model.read(cx);
    let segments = drive.storage_segments();
    let env = cx.env();
    let colors = env.colors().clone();
    let summary = storage_usage(&env.i18n, storage);
    let legend = Legend::new(storage, &segments, cx);

    card()
        .text_color(colors.text2)
        .child(div().truncate().child(summary))
        .child(usage_bar(&segments, metrics::STORAGE_BAR_HEIGHT, &colors))
        .child(cleanup_link(model, env))
        .tooltip(move |_, cx| AnyView::from(cx.new(|_| legend.clone())))
        .into_any_element()
}

/// Opens the free-up-space view.
fn cleanup_link(model: &Entity<DriveModel>, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let (model, text, hover) = (model.clone(), colors.text2, colors.text);
    div()
        .id("storage-cleanup")
        .flex()
        .items_center()
        .gap(metrics::STORAGE_LINK_GAP)
        .mt(metrics::STORAGE_LINK_MARGIN_TOP)
        .cursor_pointer()
        .text_color(text)
        .hover(move |style| style.text_color(hover))
        .child(Icon::new(IconName::Sparkles).size(metrics::ICON_SIZE_SMALL))
        .child(env.t("cleanup.open_link"))
        .on_click(move |_, _, cx| {
            model.update(cx, |drive, cx| drive.navigate(View::Cleanup, cx));
        })
}

/// One category of the legend.
#[derive(Debug, Clone)]
struct Row {
    color: Hsla,
    /// Outlines the swatch of a color too close to the card to stand out.
    outline: Option<Hsla>,
    label: String,
    size: String,
}

/// The hover card: how much is used out of the quota, the bar again, and
/// the categories from largest to smallest, with the free space apart.
#[derive(Debug, Clone)]
struct Legend {
    colors: Colors,
    title: String,
    used: String,
    of_total: Option<String>,
    percent: Option<String>,
    segments: Vec<Segment>,
    rows: Vec<Row>,
    free: Option<Row>,
}

impl Legend {
    fn new(storage: Storage, segments: &[Segment], cx: &App) -> Self {
        let env = cx.env();
        let i18n = &env.i18n;
        let colors = env.colors().clone();
        let mut by_size = segments.to_vec();
        by_size.sort_by_key(|segment| std::cmp::Reverse(segment.bytes));
        let rows = by_size
            .iter()
            .map(|segment| Row {
                color: category_color(segment.category, &colors),
                outline: None,
                label: env.t(segment.category.label_key()),
                size: storage_size(i18n, segment.bytes),
            })
            .collect();
        let free = storage.total.map(|total| Row {
            color: colors.hover,
            outline: Some(colors.border),
            label: env.t("storage.free"),
            size: storage_size(i18n, total.saturating_sub(storage.used)),
        });
        Self {
            title: env.t("storage.title"),
            used: storage_size(i18n, storage.used),
            of_total: storage.total.map(|total| {
                env.t_with("storage.of_total", &[("total", &storage_size(i18n, total))])
            }),
            percent: storage_percent(i18n, storage),
            segments: segments.to_vec(),
            rows,
            free,
            colors,
        }
    }

    fn row(row: &Row, colors: &Colors) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(metrics::STORAGE_LEGEND_ROW_GAP)
            .h(metrics::STORAGE_LEGEND_ROW_HEIGHT)
            .child(
                div()
                    .flex_none()
                    .size(metrics::STORAGE_DOT_SIZE)
                    .rounded(metrics::STORAGE_DOT_RADIUS)
                    .bg(row.color)
                    .when_some(row.outline, |dot, outline| {
                        dot.border_1().border_color(outline)
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.text)
                    .child(row.label.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(colors.text2)
                    .child(row.size.clone()),
            )
    }
}

impl Render for Legend {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &self.colors;
        let rule = || div().h(px(1.)).bg(colors.border);
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .text_size(metrics::FONT_SIZE_CAPTION)
            .text_color(colors.text2)
            .child(self.title.clone())
            .children(self.percent.clone());
        let amount = div()
            .flex()
            .items_baseline()
            .gap(metrics::STORAGE_LEGEND_AMOUNT_GAP)
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(self.used.clone()),
            )
            .children(
                self.of_total
                    .clone()
                    .map(|total| div().text_color(colors.text2).child(total)),
            );
        div()
            .flex()
            .flex_col()
            .gap(metrics::STORAGE_LEGEND_SECTION_GAP)
            .w(metrics::STORAGE_TOOLTIP_WIDTH)
            .p(metrics::STORAGE_TOOLTIP_PADDING)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_MENU)
            .bg(colors.panel)
            .text_size(metrics::FONT_SIZE_SMALL)
            .shadow(colors.shadow.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::STORAGE_LEGEND_HEADING_GAP)
                    .child(heading)
                    .child(amount),
            )
            .child(usage_bar(
                &self.segments,
                metrics::STORAGE_LEGEND_BAR_HEIGHT,
                colors,
            ))
            .child(rule())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .children(self.rows.iter().map(|row| Self::row(row, colors))),
            )
            .when_some(self.free.as_ref(), |card, free| {
                card.child(rule()).child(Self::row(free, colors))
            })
    }
}
