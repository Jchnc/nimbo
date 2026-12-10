use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, FontWeight, div, px};
use jiff::Zoned;
use nimbo_core::FileEntry;

use super::skeleton::{pulsing, text_bar};
use crate::drive_model::{DriveModel, Label, Location, Status};
use crate::format::{bytes_label, modified_label, size_column, type_label};
use crate::loading::Phase;
use crate::state::view_title_key;
use crate::theme::Env;
use crate::ui::components::{FileIcon, FileIconSize, folder_icon};
use crate::ui::metrics;

/// What the panel shows: a preview, a title with subtitle and properties.
struct PanelContent {
    preview: AnyElement,
    title: String,
    subtitle: String,
    properties: Vec<(String, Prop)>,
}

/// The value of a property: its text, or a placeholder while it is read.
enum Prop {
    Text(String),
    /// Being read; the bar is drawn once the skeleton is due.
    Pending {
        bar: bool,
    },
}

impl Prop {
    /// The text, unless a placeholder is called for by `phase`.
    fn of(phase: Phase, text: String) -> Self {
        match phase {
            Phase::Skeleton => Self::Pending { bar: true },
            Phase::Waiting => Self::Pending { bar: false },
            Phase::Idle => Self::Text(text),
        }
    }
}

/// The details column: the open folder when nothing is selected, otherwise
/// the selected entry or a summary of several.
pub fn details_panel(drive: &DriveModel, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let selected = drive.selected();
    let content = match selected.as_slice() {
        [] => folder_content(drive, env),
        [entry] => entry_content(entry, drive, env),
        many => summary_content(many, env),
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(metrics::DETAILS_GAP)
        .w(px(env.config.layout.details_width as f32))
        .pt(metrics::DETAILS_PADDING_TOP)
        .px(metrics::DETAILS_PADDING_X)
        .pb(metrics::DETAILS_PADDING_BOTTOM)
        .border_l_1()
        .border_color(colors.border)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(metrics::DETAILS_PREVIEW_HEIGHT)
                .rounded(metrics::DETAILS_PREVIEW_RADIUS)
                .bg(colors.muted)
                .child(content.preview),
        )
        .child(
            div()
                .child(
                    div()
                        .text_size(metrics::FONT_SIZE_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_normal()
                        .child(content.title),
                )
                .child(
                    div()
                        .mt(metrics::DETAILS_SUBTITLE_MARGIN_TOP)
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text2)
                        .child(content.subtitle),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(metrics::DETAILS_PROPS_GAP)
                .pt(metrics::DETAILS_PROPS_PADDING_TOP)
                .border_t_1()
                .border_color(colors.border)
                .text_size(metrics::FONT_SIZE_SMALL)
                .children(content.properties.into_iter().map(|(key, value)| {
                    let value = match value {
                        Prop::Text(text) => div()
                            .min_w_0()
                            .text_right()
                            .whitespace_normal()
                            .child(text)
                            .into_any_element(),
                        Prop::Pending { bar } => pulsing(
                            "details-value",
                            text_bar(colors, metrics::SKELETON_VALUE_WIDTH, bar),
                        )
                        .into_any_element(),
                    };
                    div()
                        .flex()
                        .justify_between()
                        .gap(metrics::DETAILS_PROP_GAP)
                        .child(div().flex_none().text_color(colors.text2).child(key))
                        .child(value)
                })),
        )
}

fn folder_preview(env: &Env) -> AnyElement {
    folder_icon(env.colors(), FileIconSize::Details).into_any_element()
}

/// Nothing selected: the open folder or special view.
fn folder_content(drive: &DriveModel, env: &Env) -> PanelContent {
    let special = view_title_key(drive.view()).is_some();
    // Old numbers stay while the next folder is awaited, unless there are none.
    let nothing_yet = drive.status() == &Status::Loading;
    let listing = match (drive.listing_phase(), nothing_yet) {
        (Phase::Skeleton, _) | (Phase::Idle, true) => Phase::Skeleton,
        (Phase::Waiting, true) => Phase::Waiting,
        (Phase::Waiting | Phase::Idle, false) => Phase::Idle,
    };
    let title = match drive.title() {
        Label::Key(key) => env.t(key),
        Label::Text(text) => text,
        Label::SearchResults(query) => env.t_with("header.search_results", &[("query", &query)]),
    };
    let subtitle = if special {
        env.t("details.view")
    } else {
        env.t("types.folder")
    };
    PanelContent {
        preview: folder_preview(env),
        title,
        subtitle,
        properties: vec![
            (
                env.t("details.items"),
                Prop::of(listing, drive.total().to_string()),
            ),
            (
                env.t("details.location"),
                Prop::of(listing, location_text(drive.location().as_ref(), env)),
            ),
        ],
    }
}

/// One entry selected.
fn entry_content(entry: &FileEntry, drive: &DriveModel, env: &Env) -> PanelContent {
    let info = drive.info().filter(|info| info.id == entry.id);
    let location = location_text(info.and_then(|info| info.location.as_ref()), env);
    let modified = modified_label(&env.i18n, entry.modified_time, &Zoned::now());
    let owner = owner_text(entry, env);
    let text = Prop::Text;
    let read = drive.details_phase();
    let properties = if entry.is_folder() {
        let items = info
            .and_then(|info| info.items)
            .map_or_else(|| env.t("common.none"), |items| items.to_string());
        vec![
            (env.t("details.items"), Prop::of(read, items)),
            (env.t("details.modified"), text(modified)),
            (env.t("details.owner"), text(owner)),
            (env.t("details.location"), Prop::of(read, location)),
        ]
    } else {
        vec![
            (env.t("details.size"), text(size_column(&env.i18n, entry))),
            (env.t("details.modified"), text(modified)),
            (env.t("details.owner"), text(owner)),
            (env.t("details.location"), Prop::of(read, location)),
            (
                env.t("details.md5"),
                text(entry.md5.clone().unwrap_or_else(|| env.t("common.none"))),
            ),
        ]
    };
    let preview = FileIcon::new(entry)
        .size(FileIconSize::Details)
        .into_any_element();
    PanelContent {
        preview,
        title: entry.name.clone(),
        subtitle: type_label(&env.i18n, entry),
        properties,
    }
}

/// Several entries selected.
fn summary_content(entries: &[&FileEntry], env: &Env) -> PanelContent {
    let folders = entries.iter().filter(|entry| entry.is_folder()).count();
    let files = entries.len() - folders;
    let size: u64 = entries
        .iter()
        .filter(|entry| !entry.is_folder())
        .filter_map(|entry| entry.size)
        .sum();
    PanelContent {
        preview: stacked_preview(entries),
        title: env
            .i18n
            .plural_with("details.item_count", entries.len() as u64, &[]),
        subtitle: env.t("details.selection"),
        properties: vec![
            (
                env.t("details.files_size"),
                Prop::Text(bytes_label(&env.i18n, size)),
            ),
            (env.t("details.folders"), Prop::Text(folders.to_string())),
            (env.t("details.files"), Prop::Text(files.to_string())),
        ],
    }
}

fn owner_text(entry: &FileEntry, env: &Env) -> String {
    if entry.owned_by_me {
        return env.t("details.owner_me");
    }
    entry
        .owner_name
        .clone()
        .or_else(|| entry.owner_email.clone())
        .unwrap_or_else(|| env.t("common.none"))
}

/// "My Drive / Projects", or a dash when unknown.
fn location_text(location: Option<&Location>, env: &Env) -> String {
    match location {
        Some(location) => std::iter::once(env.t(location.root))
            .chain(location.folders.iter().cloned())
            .collect::<Vec<_>>()
            .join(" / "),
        None => env.t("common.none"),
    }
}

/// The icons of the first selected entries, fanned out with the first on top.
fn stacked_preview(entries: &[&FileEntry]) -> AnyElement {
    let shown = &entries[..entries.len().min(metrics::DETAILS_STACK_MAX)];
    let icon = FileIconSize::Details.pixels();
    let width = icon + metrics::DETAILS_STACK_OFFSET * (shown.len() - 1) as f32;
    div()
        .relative()
        .flex_none()
        .w(width)
        .h(icon)
        .children(shown.iter().enumerate().rev().map(|(index, entry)| {
            div()
                .absolute()
                .top_0()
                .left(metrics::DETAILS_STACK_OFFSET * index as f32)
                .child(FileIcon::new(entry).size(FileIconSize::Details))
        }))
        .into_any_element()
}
