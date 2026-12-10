use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Window, div};
use nimbo_core::{FileFilter, SortDirection, SortKey};

use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::theme::EnvExt;
use crate::ui::components::{Icon, Menu, MenuItem, MenuTitle};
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

/// "Show" menu of the header, filtering the listing by file type.
#[derive(IntoElement)]
pub struct FilterMenu {
    drive: Entity<DriveModel>,
}

impl FilterMenu {
    pub fn new(drive: Entity<DriveModel>) -> Self {
        Self { drive }
    }
}

impl RenderOnce for FilterMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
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
        Menu::new()
            .child(MenuTitle::new(env.t("filter.title")))
            .children(items)
    }
}
