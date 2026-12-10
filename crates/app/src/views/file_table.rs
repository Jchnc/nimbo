//! The file list: a sticky header over a virtualized body, drawn as a table,
//! a compact table or a grid of cards.
//!
//! Only the rows in view are built (`uniform_list`), so a folder of tens of
//! thousands of entries scrolls as smoothly as a short one. The grid
//! virtualizes whole rows of cards.

use std::ops::Range;

use gpui_kit::Focusable as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, MouseButton, ScrollStrategy,
    UniformListScrollHandle, Window, deferred, div, px, relative, uniform_list,
};
use jiff::Zoned;
use nimbo_config::ViewMode;
use nimbo_core::{FileFilter, FileId, OwnerFilter, SortDirection, SortKey, SortOrder, View};

use super::context_menu::context_menu;
use super::empty_state::empty_state;
use super::file_grid::{card_row, layout as grid_layout};
use super::file_row::{RowContext, RowState, cell, file_row, row_height};
use super::marquee::Marquee;
use super::menus::{SortMenu, date_label, type_label};
use super::selection_bar::selection_bar;
use super::skeleton::{grid_skeleton, list_skeleton};
use super::toast::{action_toast, load_error_toast};
use crate::actions::{
    CursorDown, CursorEnd, CursorHome, CursorLeft, CursorPageDown, CursorPageUp, CursorRight,
    CursorUp, DeleteForever, ExtendDown, ExtendEnd, ExtendHome, ExtendLeft, ExtendRight, ExtendUp,
    GoUp, OpenItem, RenameItem, SelectAll, TrashItems,
};
use crate::assets::IconName;
use crate::commands::Command;
use crate::dragging::DraggedEntries;
use crate::drive_model::{DriveEvent, DriveModel, Status};
use crate::geometry::Arrangement;
use crate::list_nav::Step;
use crate::loading::Phase;
use crate::state::{Popover, ShellState};
use crate::theme::{Colors, EnvExt};
use crate::ui::components::{Button, Checkbox, Chip, Icon};
use crate::ui::metrics;

/// The columns of the table that can be sorted, left to right.
const SORT_COLUMNS: [(SortKey, &str, metrics::Column); 4] = [
    (SortKey::Name, "table.name", metrics::COLUMN_NAME),
    (
        SortKey::Modified,
        "table.modified",
        metrics::COLUMN_MODIFIED,
    ),
    (SortKey::Kind, "table.type", metrics::COLUMN_TYPE),
    (SortKey::Size, "table.size", metrics::COLUMN_SIZE),
];

/// Width assumed for the list before it has been measured.
const FALLBACK_WIDTH: f32 = 720.;

/// The list of the open view, with its header, empty and loading states, the
/// selection bar, the context menu and the notices.
pub struct FileTable {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// The field that edits a name in its row.
    rename: Entity<InputState>,
    /// The entry the field was last prepared for.
    editing: Option<FileId>,
    /// Rubber-band selection, and the measured size of the list.
    marquee: Entity<Marquee>,
    /// The mode the list was last drawn in, to reset the scroll on a change.
    drawn_as: ViewMode,
}

impl FileTable {
    pub fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rename = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(
            &rename,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let name = input.read(cx).value().to_string();
                    this.drive
                        .update(cx, |drive, cx| drive.finish_rename(name, cx));
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        // Enter also reaches the list as "open"; hand the focus
                        // back only after that has been dispatched.
                        let list = this.focus.clone();
                        window.defer(cx, move |window, cx| window.focus(&list, cx));
                    }
                }
                InputEvent::Change | InputEvent::Focus => {}
            },
        )
        .detach();
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&drive, |this, _, event, cx| match event {
            DriveEvent::Navigated => this.scroll.scroll_to_item(0, ScrollStrategy::Top),
            DriveEvent::Revealed(index) => {
                let mode = this.shell.read(cx).view_mode();
                let row = this.arrangement(mode, cx).row_of(*index);
                this.scroll.scroll_to_item(row, ScrollStrategy::Center);
                cx.notify();
            }
            DriveEvent::SearchSet => {}
        })
        .detach();
        let scroll = UniformListScrollHandle::new();
        let marquee = cx.new(|_| Marquee::new(drive.clone(), scroll.clone()));
        cx.observe(&marquee, |_, _, cx| cx.notify()).detach();
        let drawn_as = shell.read(cx).view_mode();
        Self {
            shell,
            drive,
            scroll,
            focus: cx.focus_handle(),
            rename,
            editing: None,
            marquee,
            drawn_as,
        }
    }

    /// The focus handle of the list; focusing it makes its shortcuts apply.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Prepares the name field when an edit starts: its text is the current
    /// name, selected, and it has the focus.
    fn sync_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drive = self.drive.read(cx);
        let renaming = drive.renaming().cloned();
        if renaming == self.editing {
            return;
        }
        self.editing = renaming.clone();
        let name = renaming.and_then(|id| {
            drive
                .entries()
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.name.clone())
        });
        let Some(name) = name else {
            return;
        };
        let input = self.rename.clone();
        // The field is only drawn once this render is done, and a field that is
        // not on screen cannot take the focus.
        window.on_next_frame(move |window, cx| {
            input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
    }

    /// How the entries are laid out in `mode`, at the width of the list.
    fn arrangement(&self, mode: ViewMode, cx: &gpui_kit::App) -> Arrangement {
        match mode {
            ViewMode::Table | ViewMode::Compact => Arrangement::Rows {
                height: f32::from(row_height(mode)),
            },
            ViewMode::Grid => {
                let width = self.marquee.read(cx).width().unwrap_or(FALLBACK_WIDTH);
                Arrangement::Grid(grid_layout(width - f32::from(metrics::SCROLLBAR_GUTTER)))
            }
        }
    }

    /// Moves the cursor (arrow keys) and keeps it in view.
    fn step(&mut self, step: Step, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        let mode = self.shell.read(cx).view_mode();
        let arrangement = self.arrangement(mode, cx);
        let visible = self.marquee.read(cx).height() / arrangement.row_height();
        let page = (visible.floor() as usize).max(1);
        let from = self
            .drive
            .read(cx)
            .selection()
            .cursor_index(self.drive.read(cx).entries());
        let moved = self.drive.update(cx, |drive, cx| {
            drive.move_cursor(step, extend, arrangement.columns(), page, cx)
        });
        if let Some(index) = moved {
            // Moving forward keeps the next row in view too, so the cursor never
            // ends up under the floating selection bar.
            let row =
                arrangement.row_of(index) + usize::from(from.is_none_or(|from| index >= from));
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// A column title that sorts by its column when clicked and flips the
    /// direction when it already does.
    fn sort_cell(
        &self,
        column: usize,
        sort: SortOrder,
        colors: &Colors,
        label: String,
    ) -> impl IntoElement {
        let (key, _, share) = SORT_COLUMNS[column];
        let active = sort.key == key;
        let right_aligned = key == SortKey::Size;
        let arrow = || {
            active.then(|| {
                let name = match sort.direction {
                    SortDirection::Ascending => IconName::ArrowUp,
                    SortDirection::Descending => IconName::ArrowDown,
                };
                Icon::new(name)
                    .size(metrics::SORT_ARROW_SIZE)
                    .stroke(metrics::SORT_ARROW_STROKE)
            })
        };
        let drive = self.drive.clone();
        let (text, text2, hover) = (colors.text, colors.text2, colors.muted);
        cell(share)
            .id(("sort-column", column))
            .flex()
            .items_center()
            .h_full()
            .gap(metrics::SORT_HEADER_GAP)
            .when(right_aligned, |cell| cell.justify_end())
            .cursor_pointer()
            .text_color(if active { text } else { text2 })
            .when(active, |cell| cell.font_weight(FontWeight::SEMIBOLD))
            .hover(move |style| style.bg(hover).text_color(text))
            .when(right_aligned, |cell| cell.children(arrow()))
            .child(label)
            .when(!right_aligned, |cell| cell.children(arrow()))
            .on_click(move |_, _, cx| drive.update(cx, |drive, cx| drive.set_sort(key, cx)))
    }

    fn select_all_checkbox(&self, all_selected: bool) -> impl IntoElement {
        let drive = self.drive.clone();
        div()
            .id("select-all")
            .child(Checkbox::new(all_selected))
            .on_click(move |_, _, cx| {
                drive.update(cx, |drive, cx| drive.toggle_all(cx));
            })
    }

    fn header_frame(colors: &Colors) -> gpui_kit::Div {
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
    }

    /// The column titles of the table modes.
    fn header(&self, cx: &gpui_kit::App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let (all_selected, sort) = {
            let drive = self.drive.read(cx);
            (drive.selection().is_all(drive.entries()), drive.sort())
        };
        Self::header_frame(colors)
            .child(cell(metrics::COLUMN_CHECK).child(self.select_all_checkbox(all_selected)))
            .children(
                SORT_COLUMNS
                    .iter()
                    .enumerate()
                    .map(|(column, (_, label, _))| {
                        self.sort_cell(column, sort, colors, env.t(label))
                    }),
            )
    }

    /// The strip above the grid, which has no column titles: select all, and
    /// the sort menu.
    fn grid_toolbar(&self, cx: &gpui_kit::App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let (all_selected, sort) = {
            let drive = self.drive.read(cx);
            (drive.selection().is_all(drive.entries()), drive.sort())
        };
        let open = self.shell.read(cx).popover() == Some(Popover::Sort);
        let key_label = SORT_COLUMNS
            .iter()
            .find(|(key, _, _)| *key == sort.key)
            .map(|(_, label, _)| env.t(label))
            .unwrap_or_default();
        let direction = match sort.direction {
            SortDirection::Ascending => IconName::ArrowUp,
            SortDirection::Descending => IconName::ArrowDown,
        };
        let shell = self.shell.clone();
        let (text, hover) = (colors.text, colors.muted);
        let button = div()
            .id("grid-sort")
            .flex()
            .items_center()
            .gap(metrics::SORT_HEADER_GAP)
            .h(metrics::GRID_SORT_HEIGHT)
            .px(metrics::GRID_SORT_PADDING_X)
            .rounded(metrics::RADIUS_CONTROL)
            .cursor_pointer()
            .occlude()
            .when(open, |button| button.bg(hover).text_color(text))
            .hover(move |style| style.bg(hover).text_color(text))
            .child(env.t("sort.title"))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(key_label),
            )
            .child(
                Icon::new(direction)
                    .size(metrics::SORT_ARROW_SIZE)
                    .stroke(metrics::SORT_ARROW_STROKE)
                    .color(colors.text),
            )
            .on_mouse_down(MouseButton::Left, {
                let shell = shell.clone();
                move |_, _, cx| {
                    shell.update(cx, |shell, cx| shell.toggle_popover(Popover::Sort, cx));
                }
            });
        Self::header_frame(colors)
            .gap(metrics::GRID_TOOLBAR_GAP)
            .child(
                cell(metrics::COLUMN_CHECK)
                    .flex_none()
                    .child(self.select_all_checkbox(all_selected)),
            )
            .child(div().relative().child(button).when(open, |anchor| {
                anchor.child(deferred(
                    div()
                        .absolute()
                        .top(relative(1.))
                        .left_0()
                        .pt(metrics::MENU_OFFSET)
                        .on_mouse_down_out(super::close_on_outside_press(shell, Popover::Sort))
                        .child(SortMenu::new(self.drive.clone())),
                ))
            }))
    }

    /// The items of `range` (rows, or rows of cards), followed by blank ones
    /// that keep the last entries clear of the floating selection bar.
    fn rows(
        &mut self,
        range: Range<usize>,
        mode: ViewMode,
        arrangement: Arrangement,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let env = cx.env();
        let drive = self.drive.read(cx);
        let entries = drive.entries();
        let selected_entries = drive.selected();
        let now = Zoned::now();
        let claim = self.marquee.read(cx).claim().clone();
        let ctx = RowContext {
            now: &now,
            env,
            drive: &self.drive,
            shell: &self.shell,
            droppable: *drive.view() != View::Trash,
            claim: &claim,
            mode,
        };
        let state_of = |entry: &nimbo_core::FileEntry| {
            let selected = drive.selection().contains(&entry.id);
            RowState {
                selected,
                rename: (drive.renaming() == Some(&entry.id)).then(|| self.rename.clone()),
                drag: DraggedEntries::from_row(entry, &selected_entries, selected),
            }
        };
        match arrangement {
            Arrangement::Rows { height } => range
                .map(|index| match entries.get(index) {
                    Some(entry) => file_row(index, entry, state_of(entry), &ctx),
                    None => div().h(px(height)).into_any_element(),
                })
                .collect(),
            Arrangement::Grid(layout) => range
                .map(|row| {
                    let first = row * layout.columns;
                    let end = (first + layout.columns).min(entries.len());
                    if first >= end {
                        return div().h(px(layout.row_height())).into_any_element();
                    }
                    let cards = entries[first..end]
                        .iter()
                        .map(|entry| (entry, state_of(entry)))
                        .collect();
                    card_row(&layout, first, cards, &ctx)
                })
                .collect(),
        }
    }
}

/// Blank items after the last one, covering `TABLE_PADDING_BOTTOM`.
fn spacer_rows(arrangement: &Arrangement) -> usize {
    (f32::from(metrics::TABLE_PADDING_BOTTOM) / arrangement.row_height()).ceil() as usize
}

impl Render for FileTable {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_rename(window, cx);
        let mode = self.shell.read(cx).view_mode();
        if mode != self.drawn_as {
            self.drawn_as = mode;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        let arrangement = self.arrangement(mode, cx);
        self.marquee
            .update(cx, |marquee, _| marquee.set_arrangement(arrangement));
        let list_width = self.marquee.read(cx).width();
        let list = self.list_frame(cx);
        let env = cx.env();
        let (count, status, view, narrowed, selected, phase) = {
            let drive = self.drive.read(cx);
            (
                drive.entries().len(),
                drive.status().clone(),
                drive.view().clone(),
                drive.is_narrowed(),
                drive.selection().len(),
                drive.listing_phase(),
            )
        };
        let skeleton_due = phase == Phase::Skeleton;
        let items = match arrangement {
            Arrangement::Rows { .. } => count,
            Arrangement::Grid(layout) => layout.row_count(count),
        };
        let body = if skeleton_due {
            match arrangement {
                Arrangement::Rows { .. } => list_skeleton(env, mode).into_any_element(),
                Arrangement::Grid(layout) => grid_skeleton(env, layout).into_any_element(),
            }
        } else if count > 0 {
            uniform_list(
                "file-rows",
                items + spacer_rows(&arrangement),
                cx.processor(move |this, range, _window, cx| {
                    this.rows(range, mode, arrangement, cx)
                }),
            )
            .track_scroll(&self.scroll)
            .pr(metrics::SCROLLBAR_GUTTER)
            .size_full()
            .into_any_element()
        } else {
            match &status {
                // The skeleton is not due yet: keep the space, draw nothing.
                Status::Loading if phase == Phase::Waiting => div().into_any_element(),
                Status::Loading => match arrangement {
                    Arrangement::Rows { .. } => list_skeleton(env, mode).into_any_element(),
                    Arrangement::Grid(layout) => grid_skeleton(env, layout).into_any_element(),
                },
                Status::Ready => empty_state(&view, narrowed, env),
                Status::Failed(_) => div().into_any_element(),
            }
        };
        let toast = self
            .drive
            .read(cx)
            .toast()
            .map(|toast| action_toast(toast, env));
        let marquee = self.marquee.clone();
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, {
                let marquee = marquee.clone();
                move |event, _, cx| marquee.update(cx, |marquee, cx| marquee.press(event, cx))
            })
            .child(body)
            .child(Marquee::tracker(&marquee))
            .children(marquee.read(cx).overlay(env.colors()))
            .children(
                (count > 0 && !skeleton_due)
                    .then(|| Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always)),
            );
        let header = match mode {
            ViewMode::Grid => self.grid_toolbar(cx).into_any_element(),
            ViewMode::Table | ViewMode::Compact => self.header(cx).into_any_element(),
        };
        list.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .px(metrics::TABLE_PADDING_X)
                .children(self.filter_chips(cx))
                .children(self.trash_notice(cx))
                .child(header)
                .child(body),
        )
        .children(match &status {
            Status::Failed(error) => Some(load_error_toast(error, &self.drive, env)),
            _ => None,
        })
        .children((selected > 0).then(|| {
            selection_bar(
                selected,
                view == View::Trash,
                &self.drive,
                list_width,
                window,
                env,
            )
        }))
        .children(toast)
        .children(context_menu(&self.shell, &self.drive, cx))
    }
}

impl FileTable {
    /// Above the listing: one removable chip per active filter, and a note
    /// while Drive is still answering a search inside files.
    fn filter_chips(&self, cx: &gpui_kit::App) -> Option<impl IntoElement + use<>> {
        let drive = self.drive.read(cx);
        let filters = drive.filters();
        let type_filter = drive.filter();
        if type_filter == FileFilter::All && !drive.has_advanced_filters() {
            return None;
        }
        let env = cx.env();
        let colors = env.colors();
        let chip = |id: &'static str, label: String, icon: Option<IconName>| {
            let chip = Chip::new(id, label);
            match icon {
                Some(icon) => chip.icon(icon),
                None => chip,
            }
        };
        let mut chips = Vec::new();
        if type_filter != FileFilter::All {
            let model = self.drive.clone();
            chips.push(
                chip("chip-type", env.t(type_label(type_filter)), None)
                    .on_remove(move |_, _, cx| {
                        model.update(cx, |drive, cx| drive.set_filter(FileFilter::All, cx))
                    })
                    .into_any_element(),
            );
        }
        if let Some(preset) = filters.modified {
            let model = self.drive.clone();
            chips.push(
                chip(
                    "chip-modified",
                    env.t(date_label(preset)),
                    Some(IconName::Clock),
                )
                .on_remove(move |_, _, cx| {
                    model.update(cx, |drive, cx| drive.set_modified(None, cx))
                })
                .into_any_element(),
            );
        }
        if let Some(owner) = filters.owner {
            let label = match owner {
                OwnerFilter::Me => "advanced_filter.owner_chip_me",
                OwnerFilter::Others => "advanced_filter.owner_chip_others",
            };
            let model = self.drive.clone();
            chips.push(
                chip("chip-owner", env.t(label), Some(IconName::Users))
                    .on_remove(move |_, _, cx| {
                        model.update(cx, |drive, cx| drive.set_owner(None, cx))
                    })
                    .into_any_element(),
            );
        }
        if drive.in_contents() {
            let model = self.drive.clone();
            chips.push(
                chip(
                    "chip-contents",
                    env.t("advanced_filter.in_contents_chip"),
                    Some(IconName::Search),
                )
                .on_remove(move |_, _, cx| {
                    model.update(cx, |drive, cx| drive.set_in_contents(false, cx))
                })
                .into_any_element(),
            );
        }
        let model = self.drive.clone();
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(metrics::CHIPS_BAR_GAP)
                .mt(metrics::CHIPS_BAR_MARGIN_TOP)
                .mb(metrics::CHIPS_BAR_MARGIN_BOTTOM)
                .children(chips)
                .child(
                    div()
                        .id("clear-filters")
                        .cursor_pointer()
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.accent_text)
                        .hover(|style| style.underline())
                        .child(env.t("advanced_filter.clear"))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |drive, cx| drive.clear_filters(cx))
                        }),
                )
                .children(drive.contents_pending().then(|| {
                    div()
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text3)
                        .child(env.t("advanced_filter.searching"))
                })),
        )
    }

    /// Above a non-empty trash: how long items stay there, and "Empty trash".
    fn trash_notice(&self, cx: &gpui_kit::App) -> Option<impl IntoElement + use<>> {
        let drive = self.drive.read(cx);
        if *drive.view() != View::Trash || drive.total() == 0 {
            return None;
        }
        let env = cx.env();
        let colors = env.colors();
        let drive = self.drive.clone();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(metrics::TRASH_NOTICE_GAP)
                .mt(metrics::TRASH_NOTICE_MARGIN_TOP)
                .mb(metrics::TRASH_NOTICE_MARGIN_BOTTOM)
                .py(metrics::TRASH_NOTICE_PADDING_Y)
                .pl(metrics::TRASH_NOTICE_PADDING_X)
                .pr(metrics::TRASH_NOTICE_PADDING_Y)
                .rounded(metrics::RADIUS_CONTROL)
                .bg(colors.muted)
                .text_size(metrics::FONT_SIZE_SMALL)
                .text_color(colors.text2)
                .child(
                    Icon::new(IconName::CircleAlert)
                        .size(metrics::ICON_SIZE_SMALL)
                        .stroke(metrics::ICON_STROKE)
                        .color(colors.text3),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(env.t("table.trash_notice")),
                )
                .child(
                    Button::outline("empty-trash", env.t("table.empty_trash"))
                        .icon(IconName::Trash, metrics::ICON_STROKE)
                        .on_click(move |_, _, cx| {
                            drive.update(cx, |drive, cx| drive.request_empty_trash(cx))
                        }),
                ),
        )
    }
}

impl FileTable {
    /// The arrow, Home, End and Page keys, with and without Shift.
    fn movement_actions(&self, list: gpui_kit::Div, cx: &mut Context<Self>) -> gpui_kit::Div {
        macro_rules! moves {
            ($list:expr, $($action:ident => ($step:expr, $extend:expr)),+ $(,)?) => {
                $list$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.step($step, $extend, window, cx);
                })))+
            };
        }
        moves!(list,
            CursorUp => (Step::Up, false),
            CursorDown => (Step::Down, false),
            CursorLeft => (Step::Left, false),
            CursorRight => (Step::Right, false),
            CursorHome => (Step::Home, false),
            CursorEnd => (Step::End, false),
            CursorPageUp => (Step::PageUp, false),
            CursorPageDown => (Step::PageDown, false),
            ExtendUp => (Step::Up, true),
            ExtendDown => (Step::Down, true),
            ExtendLeft => (Step::Left, true),
            ExtendRight => (Step::Right, true),
            ExtendHome => (Step::Home, true),
            ExtendEnd => (Step::End, true),
        )
    }
}

impl FileTable {
    /// The list's frame: its key context and the actions it handles.
    fn list_frame(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let list = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .key_context("list")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.drive.update(cx, |drive, cx| drive.select_all(cx));
            }))
            .on_action(cx.listener(|this, _: &OpenItem, window, cx| {
                if this.rename.read(cx).focus_handle(cx).is_focused(window) {
                    return;
                }
                this.drive.update(cx, |drive, cx| drive.open_selected(cx));
            }))
            .on_action(cx.listener(|this, _: &GoUp, _, cx| {
                this.drive.update(cx, |drive, cx| drive.go_up(cx));
            }))
            .on_action(cx.listener(|this, _: &RenameItem, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::RenameInline, cx));
            }))
            .on_action(cx.listener(|this, _: &TrashItems, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::Trash, cx));
            }))
            .on_action(cx.listener(|this, _: &DeleteForever, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.run(Command::DeleteForever, cx));
            }));
        self.movement_actions(list, cx)
    }
}
