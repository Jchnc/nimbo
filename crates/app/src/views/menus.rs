use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Entity, Window, div};
use nimbo_core::{DatePreset, FileFilter, OwnerFilter, SortDirection, SortKey};

use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Icon, Menu, MenuItem, MenuSeparator, MenuTitle};
use crate::ui::metrics;

const SORT_OPTIONS: [(SortKey, &str); 4] = [
    (SortKey::Name, "sort.name"),
    (SortKey::Modified, "sort.modified"),
    (SortKey::Size, "sort.size"),
    (SortKey::Kind, "sort.type"),
];

const FILTER_OPTIONS: [(FileFilter, &str); 7] = [
    (FileFilter::All, "filter.all"),
    (FileFilter::Folders, "filter.folders"),
    (FileFilter::Videos, "filter.videos"),
    (FileFilter::Images, "filter.images"),
    (FileFilter::Audio, "filter.audio"),
    (FileFilter::Documents, "filter.documents"),
    (FileFilter::Archives, "filter.archives"),
];

const DATE_OPTIONS: [(DatePreset, &str); 4] = [
    (DatePreset::Today, "advanced_filter.today"),
    (DatePreset::Last7Days, "advanced_filter.last_7_days"),
    (DatePreset::Last30Days, "advanced_filter.last_30_days"),
    (DatePreset::ThisYear, "advanced_filter.this_year"),
];

const OWNER_OPTIONS: [(OwnerFilter, &str); 2] = [
    (OwnerFilter::Me, "advanced_filter.owner_me"),
    (OwnerFilter::Others, "advanced_filter.owner_others"),
];

/// The menu label of a file type.
pub fn type_label(filter: FileFilter) -> &'static str {
    FILTER_OPTIONS
        .iter()
        .find(|(candidate, _)| *candidate == filter)
        .map_or("filter.all", |(_, label)| label)
}

/// The label of a date preset.
pub fn date_label(preset: DatePreset) -> &'static str {
    DATE_OPTIONS
        .iter()
        .find(|(candidate, _)| *candidate == preset)
        .map_or("advanced_filter.today", |(_, label)| label)
}

/// "Sort by" menu of the grid toolbar (the table sorts from its column titles).
#[derive(IntoElement)]
pub struct SortMenu {
    drive: Entity<DriveModel>,
}

impl SortMenu {
    pub fn new(drive: Entity<DriveModel>) -> Self {
        Self { drive }
    }
}

impl RenderOnce for SortMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let sort = self.drive.read(cx).sort();
        let current = sort.key;
        let arrow = match sort.direction {
            SortDirection::Ascending => IconName::ArrowUp,
            SortDirection::Descending => IconName::ArrowDown,
        };
        let colors = env.colors();
        let items = SORT_OPTIONS.into_iter().map(|(key, label)| {
            let drive = self.drive.clone();
            MenuItem::new(label)
                .checkable(current == key)
                .child(div().flex_1().child(env.t(label)))
                .children((current == key).then(|| {
                    Icon::new(arrow)
                        .size(metrics::SORT_ARROW_SIZE)
                        .stroke(metrics::SORT_ARROW_STROKE)
                        .color(colors.text2)
                }))
                .on_click(move |_, _, cx| drive.update(cx, |drive, cx| drive.set_sort(key, cx)))
        });
        Menu::new()
            .child(MenuTitle::new(env.t("sort.title")))
            .children(items)
    }
}

/// "Show" menu of the header: the file type on the left, the modification
/// date, owner and search scope on the right.
#[derive(IntoElement)]
pub struct FilterMenu {
    drive: Entity<DriveModel>,
}

impl FilterMenu {
    pub fn new(drive: Entity<DriveModel>) -> Self {
        Self { drive }
    }

    fn type_column(&self, env: &Env, cx: &App) -> Div {
        let colors = env.colors();
        let model = self.drive.read(cx);
        let current = model.filter();
        let items = FILTER_OPTIONS.into_iter().map(|(filter, label)| {
            let drive = self.drive.clone();
            MenuItem::new(label)
                .checkable(current == filter)
                .child(div().flex_1().child(env.t(label)))
                .child(
                    div()
                        .font_family(metrics::FONT_MONO)
                        .text_size(metrics::FONT_SIZE_CAPTION)
                        .text_color(colors.text2)
                        .child(model.filter_count(filter).to_string()),
                )
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| drive.set_filter(filter, cx));
                })
        });
        column()
            .child(MenuTitle::new(env.t("filter.title")))
            .children(items)
    }

    fn refinement_column(&self, env: &Env, cx: &App) -> Div {
        let colors = env.colors();
        let model = self.drive.read(cx);
        let filters = model.filters();
        let modified = DATE_OPTIONS.into_iter().map(|(preset, label)| {
            let drive = self.drive.clone();
            let active = filters.modified == Some(preset);
            MenuItem::new(label)
                .checkable(active)
                .child(div().flex_1().child(env.t(label)))
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| {
                        drive.set_modified((!active).then_some(preset), cx)
                    });
                })
        });
        let owner = OWNER_OPTIONS.into_iter().map(|(owner, label)| {
            let drive = self.drive.clone();
            let active = filters.owner == Some(owner);
            MenuItem::new(label)
                .checkable(active)
                .child(div().flex_1().child(env.t(label)))
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| {
                        drive.set_owner((!active).then_some(owner), cx)
                    });
                })
        });
        let in_contents = model.in_contents();
        let contents = {
            let drive = self.drive.clone();
            MenuItem::new("advanced_filter.in_contents")
                .checkable(in_contents)
                .child(div().flex_1().child(env.t("advanced_filter.in_contents")))
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| drive.set_in_contents(!in_contents, cx));
                })
        };
        let clear =
            (model.filter() != FileFilter::All || model.has_advanced_filters()).then(|| {
                let drive = self.drive.clone();
                MenuItem::new("advanced_filter.clear")
                    .icon(IconName::X)
                    .child(div().flex_1().child(env.t("advanced_filter.clear")))
                    .on_click(move |_, _, cx| drive.update(cx, |drive, cx| drive.clear_filters(cx)))
            });
        column()
            .child(MenuTitle::new(env.t("advanced_filter.modified")))
            .children(modified)
            .child(MenuSeparator)
            .child(MenuTitle::new(env.t("advanced_filter.owner")))
            .children(owner)
            .child(MenuSeparator)
            .child(contents)
            .child(
                div()
                    .px(metrics::MENU_TITLE_PADDING_X)
                    .pb(metrics::MENU_TITLE_PADDING_BOTTOM)
                    .text_size(metrics::FONT_SIZE_CAPTION)
                    .text_color(colors.text3)
                    .child(env.t("advanced_filter.in_contents_hint")),
            )
            .children(clear.map(|clear| div().child(MenuSeparator).child(clear)))
    }
}

fn column() -> Div {
    div().flex().flex_col().w(metrics::FILTER_MENU_COLUMN_WIDTH)
}

impl RenderOnce for FilterMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let columns = div()
            .flex()
            .gap(metrics::FILTER_MENU_COLUMN_GAP)
            .child(self.type_column(env, cx))
            .child(self.refinement_column(env, cx));
        Menu::new().child(columns)
    }
}
