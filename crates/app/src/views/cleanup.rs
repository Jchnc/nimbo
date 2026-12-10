//! The "free up space" view: the files that take the most room, and the
//! files that exist more than once, with what trashing them would free.
//!
//! It draws its own list instead of the file table: the lines are not all
//! entries (a group of duplicates has a title), the columns differ and the
//! only action is trashing, after a confirmation.

use std::ops::Range;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, UniformListScrollHandle, Window, div, px, uniform_list,
};
use jiff::Zoned;
use nimbo_config::ViewMode;
use nimbo_core::FileEntry;

use super::empty_state::message;
use super::file_row::{cell, press_handler, toggle_handler};
use super::selection_bar::bar_button;
use super::skeleton::list_skeleton;
use super::toast::{action_toast, load_error_toast};
use crate::assets::IconName;
use crate::cleanup::{self, CleanupTab, Group, Line};
use crate::drive_model::{DriveEvent, DriveModel, Status};
use crate::format::{bytes_label, modified_label};
use crate::state::ShellState;
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Button, Checkbox, FileIcon, FileIconSize, Icon, Segmented};
use crate::ui::metrics;

/// The content of the free-up-space view.
pub struct CleanupView {
    drive: Entity<DriveModel>,
    scroll: UniformListScrollHandle,
}

impl CleanupView {
    pub fn new(
        shell: &Entity<ShellState>,
        drive: Entity<DriveModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&drive, |this, _, event, _| {
            if matches!(event, DriveEvent::Navigated) {
                this.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
            }
        })
        .detach();
        Self {
            drive,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// The tabs, what the list adds up to and, for duplicates, the button
    /// that ticks the copies to remove.
    fn toolbar(&self, tab: CleanupTab, entries: &[FileEntry], env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let i18n = &env.i18n;
        let tabs = {
            let (largest, duplicates) = (self.drive.clone(), self.drive.clone());
            Segmented::new("cleanup-tabs")
                .segment(
                    env.t("cleanup.tab_largest"),
                    tab == CleanupTab::Largest,
                    move |_, _, cx| {
                        largest.update(cx, |drive, cx| {
                            drive.set_cleanup_tab(CleanupTab::Largest, cx)
                        });
                    },
                )
                .segment(
                    env.t("cleanup.tab_duplicates"),
                    tab == CleanupTab::Duplicates,
                    move |_, _, cx| {
                        duplicates.update(cx, |drive, cx| {
                            drive.set_cleanup_tab(CleanupTab::Duplicates, cx)
                        });
                    },
                )
        };
        let summary = match (tab, entries.is_empty()) {
            (_, true) => None,
            (CleanupTab::Largest, false) => Some(i18n.plural_with(
                "cleanup.largest_summary",
                entries.len() as u64,
                &[("size", &bytes_label(i18n, cleanup::total_size(entries)))],
            )),
            (CleanupTab::Duplicates, false) => {
                let groups = cleanup::groups(entries).len() as u64;
                Some(format!(
                    "{} · {}",
                    i18n.plural_with("cleanup.groups", groups, &[]),
                    env.t_with(
                        "cleanup.duplicates_summary",
                        &[("size", &bytes_label(i18n, cleanup::reclaimable(entries)))],
                    )
                ))
            }
        };
        let select_copies = (tab == CleanupTab::Duplicates && !entries.is_empty()).then(|| {
            let drive = self.drive.clone();
            let hint = env.t("cleanup.select_copies_hint");
            div()
                .id("select-copies-hint")
                .flex_none()
                .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                .child(
                    Button::outline("select-copies", env.t("cleanup.select_copies")).on_click(
                        move |_, _, cx| {
                            drive.update(cx, |drive, cx| drive.select_extra_copies(cx));
                        },
                    ),
                )
        });
        // The summary gets a line of its own: beside the tabs it would be cut
        // short in a narrow window.
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(metrics::CLEANUP_SUMMARY_GAP)
            .py(metrics::CLEANUP_TOOLBAR_PADDING_Y)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(metrics::CLEANUP_TOOLBAR_GAP)
                    .child(tabs)
                    .children(select_copies),
            )
            .children(summary.map(|summary| {
                div()
                    .truncate()
                    .text_size(metrics::FONT_SIZE_SMALL)
                    .text_color(colors.text2)
                    .child(summary)
            }))
    }

    /// The column titles, which do not sort here.
    fn header(&self, all_selected: bool, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let drive = self.drive.clone();
        let title = |column: metrics::Column, key: &str| cell(column).child(env.t(key));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(metrics::TABLE_HEADER_HEIGHT)
            .pr(metrics::SCROLLBAR_GUTTER)
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .text_size(metrics::FONT_SIZE_SMALL)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text2)
            .child(
                cell(metrics::COLUMN_CHECK).child(
                    div()
                        .id("cleanup-select-all")
                        .child(Checkbox::new(all_selected))
                        .on_click(move |_, _, cx| {
                            drive.update(cx, |drive, cx| drive.toggle_all(cx));
                        }),
                ),
            )
            .child(title(metrics::CLEANUP_COLUMN_NAME, "table.name"))
            .child(title(metrics::CLEANUP_COLUMN_LOCATION, "cleanup.location"))
            .child(title(metrics::CLEANUP_COLUMN_MODIFIED, "table.modified"))
            .child(
                cell(metrics::COLUMN_SIZE)
                    .text_right()
                    .child(env.t("table.size")),
            )
    }

    /// The lines of `range`, then blank ones that keep the last entries
    /// clear of the floating selection bar.
    fn lines(
        &self,
        range: Range<usize>,
        tab: CleanupTab,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let env = cx.env();
        let drive = self.drive.read(cx);
        let entries = drive.entries();
        let lines = cleanup::lines(entries, tab);
        let now = Zoned::now();
        range
            .map(|position| match lines.get(position) {
                Some(Line::Header(group)) => group_header(position, group, env).into_any_element(),
                Some(Line::Entry(index)) => {
                    let entry = &entries[*index];
                    let selected = drive.selection().contains(&entry.id);
                    let path = drive.cleanup_path(&entry.id);
                    entry_row(*index, entry, path, selected, &now, &self.drive, env)
                        .into_any_element()
                }
                None => div().h(metrics::TABLE_ROW_HEIGHT).into_any_element(),
            })
            .collect()
    }

    /// The bar that offers to trash the selection, with what that frees.
    fn selection_bar(&self, count: usize, bytes: u64, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let noun = env.i18n.plural_with("selection.count", count as u64, &[]);
        let label = format!("{noun} · {}", bytes_label(&env.i18n, bytes));
        let trash = {
            let drive = self.drive.clone();
            let hint = env.t("cleanup.trash_hint");
            bar_button("cleanup-trash", env, true)
                .child(Icon::new(IconName::Trash).size(metrics::ICON_SIZE_SMALL))
                .child(env.t("cleanup.trash"))
                .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| drive.request_cleanup_trash(cx));
                })
        };
        let clear = {
            let drive = self.drive.clone();
            let tooltip = env.t("selection.clear");
            bar_button("cleanup-clear", env, true)
                .child(Icon::new(IconName::X).size(metrics::ICON_SIZE_SMALL))
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| {
                        drive.clear_selection(cx);
                    });
                })
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(metrics::SELECTION_BAR_BOTTOM)
            .flex()
            .justify_center()
            .px(metrics::SELECTION_BAR_INSET)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(metrics::SELECTION_BAR_GAP)
                    .h(metrics::SELECTION_BAR_HEIGHT)
                    .pl(metrics::SELECTION_BAR_PADDING_LEFT)
                    .pr(metrics::SELECTION_BAR_PADDING_RIGHT)
                    .rounded(metrics::SELECTION_BAR_RADIUS)
                    .bg(colors.inv)
                    .text_color(colors.on_inv)
                    .text_size(metrics::FONT_SIZE_BASE)
                    .shadow(colors.shadow.clone())
                    .whitespace_nowrap()
                    .occlude()
                    .child(
                        div()
                            .flex_none()
                            .mr(metrics::SELECTION_BAR_LABEL_MARGIN_RIGHT)
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .child(trash)
                    .child(
                        div()
                            .flex_none()
                            .w(px(1.))
                            .h(metrics::SELECTION_SEPARATOR_HEIGHT)
                            .mx(metrics::SELECTION_SEPARATOR_MARGIN_X)
                            .bg(colors.inv_hover),
                    )
                    .child(clear),
            )
    }
}

/// The title of a group of identical files.
fn group_header(position: usize, group: &Group, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let i18n = &env.i18n;
    let copies = env.t_with(
        "cleanup.copies_each",
        &[
            ("count", &i18n.format_count(group.copies as u64)),
            ("size", &bytes_label(i18n, group.size)),
        ],
    );
    let reclaim = env.t_with(
        "cleanup.group_reclaim",
        &[("size", &bytes_label(i18n, group.reclaimable()))],
    );
    div()
        .id(("cleanup-group", position))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(metrics::CLEANUP_GROUP_GAP)
        .h(metrics::TABLE_ROW_HEIGHT)
        .pr(metrics::TABLE_CELL_PADDING_X)
        .border_b_1()
        .border_color(colors.line)
        .bg(colors.muted)
        .text_size(metrics::FONT_SIZE_SMALL)
        .child(cell(metrics::COLUMN_CHECK))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(copies),
        )
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text2)
                .child(reclaim),
        )
}

/// One file: checkbox, icon and name, folder, modified and size.
fn entry_row(
    index: usize,
    entry: &FileEntry,
    path: &str,
    selected: bool,
    now: &Zoned,
    drive: &Entity<DriveModel>,
    env: &Env,
) -> impl IntoElement {
    let colors = env.colors();
    let i18n = &env.i18n;
    let location = if path.is_empty() {
        env.t("sidebar.my_drive")
    } else {
        path.to_owned()
    };
    div()
        .id(("cleanup-row", index))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .h(metrics::TABLE_ROW_HEIGHT)
        .border_b_1()
        .border_color(colors.line)
        .text_size(metrics::FONT_SIZE_BASE)
        .when(selected, |row| row.bg(colors.accent_soft))
        .when(!selected, |row| row.hover(|style| style.bg(colors.muted)))
        .child(
            cell(metrics::COLUMN_CHECK).child(
                div()
                    .id(("cleanup-check", index))
                    .child(Checkbox::new(selected))
                    .on_click(toggle_handler(index, drive)),
            ),
        )
        .child(
            cell(metrics::CLEANUP_COLUMN_NAME).flex().child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(metrics::ROW_NAME_GAP)
                    .child(FileIcon::new(entry).size(FileIconSize::Row))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(entry.name.clone()),
                    ),
            ),
        )
        .child(
            cell(metrics::CLEANUP_COLUMN_LOCATION)
                .truncate()
                .text_color(colors.text2)
                .child(location),
        )
        .child(
            cell(metrics::CLEANUP_COLUMN_MODIFIED)
                .truncate()
                .text_color(colors.text2)
                .child(modified_label(i18n, entry.modified_time, now)),
        )
        .child(
            cell(metrics::COLUMN_SIZE)
                .text_right()
                .truncate()
                .font_family(metrics::FONT_MONO)
                .text_size(metrics::FONT_SIZE_SMALL)
                .text_color(colors.text2)
                .child(crate::format::size_column(i18n, entry)),
        )
        .on_click(press_handler(index, drive))
}

impl Render for CleanupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let (tab, status, entries, selected, bytes) = {
            let drive = self.drive.read(cx);
            let selected = drive.selected();
            (
                drive.cleanup_tab(),
                drive.status().clone(),
                drive.entries().clone(),
                selected.len(),
                cleanup::total_size(selected.iter().copied()),
            )
        };
        let all_selected = {
            let drive = self.drive.read(cx);
            drive.selection().is_all(&entries)
        };
        let line_count = cleanup::lines(&entries, tab).len();
        let spacers = (f32::from(metrics::TABLE_PADDING_BOTTOM)
            / f32::from(metrics::TABLE_ROW_HEIGHT))
        .ceil() as usize;
        let body = if line_count > 0 {
            uniform_list(
                "cleanup-lines",
                line_count + spacers,
                cx.processor(move |this, range, _window, cx| this.lines(range, tab, cx)),
            )
            .track_scroll(&self.scroll)
            .pr(metrics::SCROLLBAR_GUTTER)
            .size_full()
            .into_any_element()
        } else {
            match &status {
                Status::Loading => list_skeleton(env, ViewMode::Table).into_any_element(),
                Status::Ready => {
                    let (title, text) = match tab {
                        CleanupTab::Largest => {
                            ("cleanup.empty_largest_title", "cleanup.empty_largest_text")
                        }
                        CleanupTab::Duplicates => (
                            "cleanup.empty_duplicates_title",
                            "cleanup.empty_duplicates_text",
                        ),
                    };
                    message(title, text, env)
                }
                Status::Failed(_) => div().into_any_element(),
            }
        };
        let toast = self
            .drive
            .read(cx)
            .toast()
            .map(|toast| action_toast(toast, env));
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(metrics::TABLE_PADDING_X)
                    .child(self.toolbar(tab, &entries, env))
                    .child(self.header(all_selected, env))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(body)
                            .children((line_count > 0).then(|| {
                                Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always)
                            })),
                    ),
            )
            .children(match &status {
                Status::Failed(error) => Some(load_error_toast(error, &self.drive, env)),
                _ => None,
            })
            .children((selected > 0).then(|| self.selection_bar(selected, bytes, env)))
            .children(toast)
            .bg(colors.panel)
    }
}
