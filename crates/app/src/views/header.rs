use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, FontWeight, IntoElement, Pixels, Window, canvas,
    deferred, div, px, relative,
};
use nimbo_config::ViewMode;
use nimbo_core::View;
use nimbo_platform::shortcut_label;

use super::close_on_outside_press;
use super::menus::FilterMenu;
use super::path_editor::PathEditor;
use super::window_controls::{WindowControls, drag_region};
use crate::assets::IconName;
use crate::drive_model::{Crumb, DriveEvent, DriveModel, Label};
use crate::path_bar;
use crate::state::{Popover, ShellState};
use crate::theme::{Env, EnvExt, save_view_mode};
use crate::transfers_model::TransfersModel;
use crate::ui::components::{
    CountBadge, FilterDot, Icon, IconButton, Kbd, Menu, MenuItem, Segmented,
};
use crate::ui::metrics;
use crate::ui::text::text_width;

const FOCUS_SEARCH_ACTION: &str = "focus_search";

/// Back and forward, location, search and the view controls.
pub struct Header {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    search: Entity<InputState>,
    /// The location as a text field, shown instead of the breadcrumb while open.
    path_editor: Entity<PathEditor>,
    /// Room the location had when last drawn; unknown before the first frame.
    location_width: Option<Pixels>,
}

impl Header {
    pub fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        list_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.env().t("header.search");
        let path_editor = cx.new(|cx| PathEditor::new(drive.clone(), list_focus, window, cx));
        cx.observe(&path_editor, |_, _, cx| cx.notify()).detach();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.observe(&TransfersModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        cx.subscribe_in(&drive, window, |this, _, event, window, cx| match event {
            DriveEvent::Navigated => this
                .search
                .update(cx, |search, cx| search.set_value("", window, cx)),
            DriveEvent::Revealed(_) => {}
            DriveEvent::SearchSet => {
                let text = this.drive.read(cx).search_text().to_owned();
                this.search
                    .update(cx, |search, cx| search.set_value(text, window, cx));
            }
        })
        .detach();
        cx.subscribe(
            &search,
            |this, search, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = search.read(cx).value().to_string();
                    this.drive
                        .update(cx, |drive, cx| drive.set_search(text, cx));
                }
                InputEvent::PressEnter { .. } => {
                    this.drive
                        .update(cx, |drive, cx| drive.search_everywhere(cx));
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        )
        .detach();
        Self {
            shell,
            drive,
            search,
            path_editor,
            location_width: None,
        }
    }

    /// Turns the breadcrumb into a text field holding the current path.
    pub fn edit_path(&self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.path_text(cx);
        self.path_editor
            .update(cx, |editor, cx| editor.open(text, window, cx));
    }

    /// The open place as a typed path: `Mi unidad/Docs/2026`.
    fn path_text(&self, cx: &Context<Self>) -> String {
        let env = cx.env();
        let drive = self.drive.read(cx);
        if matches!(drive.title(), Label::SearchResults(_)) {
            return String::new();
        }
        drive
            .breadcrumb()
            .into_iter()
            .map(|crumb| label_text(env, crumb.label))
            .chain(std::iter::once(label_text(env, drive.title())))
            .collect::<Vec<_>>()
            .join(&path_bar::SEPARATOR.to_string())
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn history_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let drive = self.drive.read(cx);
        let (can_back, can_forward) = (drive.can_go_back(), drive.can_go_forward());
        div()
            .flex()
            .flex_none()
            .gap(metrics::HEADER_GAP)
            .child(
                IconButton::new("history-back", IconName::ChevronLeft)
                    .stroke(metrics::ICON_STROKE_CHEVRON)
                    .dimmed(!can_back)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.drive.update(cx, |drive, cx| drive.go_back(cx));
                    })),
            )
            .child(
                IconButton::new("history-forward", IconName::ChevronRight)
                    .stroke(metrics::ICON_STROKE_CHEVRON)
                    .dimmed(!can_forward)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.drive.update(cx, |drive, cx| drive.go_forward(cx));
                    })),
            )
    }

    fn location(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors().clone();
        let drive = self.drive.read(cx);
        let resolve = |label: Label| label_text(env, label);
        let title = resolve(drive.title());
        let mut trail: Vec<(Crumb, String)> = drive
            .breadcrumb()
            .into_iter()
            .map(|crumb| {
                let name = resolve(crumb.label.clone());
                (crumb, name)
            })
            .collect();

        let padding = 2. * f32::from(metrics::BREADCRUMB_PADDING_X);
        let measure = |text: &str, size, weight| f32::from(text_width(window, text, size, weight));
        let widths = PathWidths {
            crumbs: trail
                .iter()
                .map(|(_, name)| {
                    (measure(name, metrics::FONT_SIZE_BASE, FontWeight::NORMAL) + padding)
                        .min(f32::from(metrics::BREADCRUMB_CRUMB_MAX_WIDTH))
                })
                .collect(),
            fold: f32::from(metrics::ICON_BUTTON_SIZE),
            separator: measure("/", metrics::FONT_SIZE_BASE, FontWeight::NORMAL)
                + 2. * f32::from(metrics::BREADCRUMB_GAP),
            title: measure(&title, metrics::FONT_SIZE_TITLE, FontWeight::SEMIBOLD) + padding,
        };
        let fit = widths.fit(self.location_width.map_or(f32::INFINITY, f32::from));
        // Room for the title (and "…" before it) is claimed from the search box
        // before the title is cut short.
        let title_room = widths.title
            + if widths.crumbs.is_empty() {
                0.
            } else {
                widths.fold + widths.separator
            };
        let min_width = px(title_room).clamp(
            metrics::BREADCRUMB_MIN_WIDTH,
            metrics::BREADCRUMB_TITLE_MAX_WIDTH,
        );
        let tail = trail.split_off(trail.len() - fit.tail);
        let folded = trail.split_off(usize::from(fit.root));
        let shown_root = trail;

        let path_open = self.shell.read(cx).popover() == Some(Popover::Path);
        let separator = || {
            div()
                .flex_none()
                .text_color(colors.text3)
                .child("/")
                .into_any_element()
        };
        let crumb = |index: usize, (crumb, name): (Crumb, String), cx: &mut Context<Self>| {
            let view = crumb.view;
            div()
                .id(("crumb", index))
                .flex()
                .flex_none()
                .items_center()
                .max_w(metrics::BREADCRUMB_CRUMB_MAX_WIDTH)
                .h(metrics::ICON_BUTTON_SIZE)
                .px(metrics::BREADCRUMB_PADDING_X)
                .rounded(metrics::RADIUS_CONTROL)
                .text_size(metrics::FONT_SIZE_BASE)
                .text_color(colors.text2)
                .cursor_pointer()
                .occlude()
                .hover(|style| style.bg(colors.hover).text_color(colors.text))
                .child(truncated(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.drive
                        .update(cx, |drive, cx| drive.navigate(view.clone(), cx));
                }))
                .into_any_element()
        };

        let mut items = Vec::new();
        for (index, entry) in shown_root.into_iter().enumerate() {
            items.push(crumb(index, entry, cx));
            items.push(separator());
        }
        if !folded.is_empty() {
            items.push(self.folded_crumbs(folded, path_open).into_any_element());
            items.push(separator());
        }
        let first_tail = usize::from(fit.root) + 1;
        for (offset, entry) in tail.into_iter().enumerate() {
            items.push(crumb(first_tail + offset, entry, cx));
            items.push(separator());
        }

        let header = cx.entity();
        div()
            .id("location")
            .relative()
            .flex()
            .flex_1()
            .items_center()
            .gap(metrics::BREADCRUMB_GAP)
            .ml(metrics::BREADCRUMB_MARGIN_LEFT)
            .min_w(min_width)
            .overflow_hidden()
            .occlude()
            .cursor_text()
            .on_click(cx.listener(|this, _, window, cx| this.edit_path(window, cx)))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        header.update(cx, |header, cx| {
                            header.set_location_width(bounds.size.width, cx)
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(items)
            .child(
                div()
                    .min_w_0()
                    .px(metrics::BREADCRUMB_PADDING_X)
                    .text_size(metrics::FONT_SIZE_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(truncated(title)),
            )
    }

    fn location_or_editor(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.path_editor.read(cx).is_open() {
            return self.location(window, cx).into_any_element();
        }
        div()
            .flex()
            .flex_1()
            .items_center()
            .ml(metrics::BREADCRUMB_MARGIN_LEFT)
            .min_w(metrics::BREADCRUMB_MIN_WIDTH)
            .child(self.path_editor.clone())
            .into_any_element()
    }

    /// Remembers the room the location had, refitting the path when it changed.
    fn set_location_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        let changed = self
            .location_width
            .is_none_or(|known| (known - width).abs() > px(0.5));
        if changed {
            self.location_width = Some(width);
            cx.notify();
        }
    }

    /// "…" in place of the middle of a long path, listing the folded folders.
    fn folded_crumbs(&self, folded: Vec<(Crumb, String)>, open: bool) -> impl IntoElement {
        let shell = self.shell.clone();
        let toggle = IconButton::new("path-folded", IconName::Ellipsis)
            .selected(open)
            .on_press({
                let shell = shell.clone();
                move |_, _, cx| {
                    shell.update(cx, |shell, cx| shell.toggle_popover(Popover::Path, cx))
                }
            });
        let items = folded
            .into_iter()
            .enumerate()
            .map(|(index, (crumb, name))| {
                let (drive, shell) = (self.drive.clone(), self.shell.clone());
                MenuItem::new(("path-folder", index))
                    .icon(IconName::Folder)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(metrics::BREADCRUMB_MENU_MAX_WIDTH)
                            .child(truncated(name)),
                    )
                    .on_click(move |_, _, cx| {
                        shell.update(cx, |shell, cx| shell.close_popover(Popover::Path, cx));
                        drive.update(cx, |drive, cx| drive.navigate(crumb.view.clone(), cx));
                    })
            });
        let menu = Menu::new().children(items);
        div()
            .relative()
            .flex_none()
            .child(toggle)
            .when(open, |anchor| {
                anchor.child(deferred(
                    div()
                        .absolute()
                        .top(relative(1.))
                        .left_0()
                        .pt(metrics::MENU_OFFSET)
                        .on_mouse_down_out(close_on_outside_press(shell, Popover::Path))
                        .child(menu),
                ))
            })
    }

    /// `compact` shrinks the box to its minimum so the path field can grow.
    fn search_box(&self, env: &Env, compact: bool) -> impl IntoElement {
        let colors = env.colors();
        let shortcut = env
            .keymap
            .keystrokes(FOCUS_SEARCH_ACTION)
            .and_then(|keystrokes| keystrokes.first())
            .map(|keystroke| shortcut_label(env.os, keystroke));
        div()
            .flex()
            .items_center()
            .gap(metrics::SEARCH_GAP)
            .w(if compact {
                metrics::SEARCH_MIN_WIDTH
            } else {
                metrics::SEARCH_WIDTH
            })
            .min_w(metrics::SEARCH_MIN_WIDTH)
            .h(metrics::SEARCH_HEIGHT)
            .pl(metrics::SEARCH_PADDING_LEFT)
            .pr(metrics::SEARCH_PADDING_RIGHT)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.panel)
            .occlude()
            .child(
                Icon::new(IconName::Search)
                    .size(metrics::ICON_SIZE_SMALL)
                    .stroke(metrics::ICON_STROKE_HEADER)
                    .color(colors.text3),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0()
                        .text_size(metrics::FONT_SIZE_BASE),
                ),
            )
            .children(shortcut.map(Kbd::new))
    }

    /// A header button with the popover it opens, anchored below it.
    fn popover_button(
        &self,
        popover: Popover,
        open: bool,
        icon: IconName,
        badge: Option<AnyElement>,
        menu: impl IntoElement,
    ) -> impl IntoElement {
        let shell = self.shell.clone();
        let toggle = IconButton::new(format!("{popover:?}"), icon)
            .selected(open)
            .on_press({
                let shell = shell.clone();
                move |_, _, cx| shell.update(cx, |shell, cx| shell.toggle_popover(popover, cx))
            })
            .children(badge);
        div().relative().child(toggle).when(open, |anchor| {
            anchor.child(deferred(
                div()
                    .absolute()
                    .top(relative(1.))
                    .right_0()
                    .pt(metrics::MENU_OFFSET)
                    .on_mouse_down_out(close_on_outside_press(shell, popover))
                    .child(menu),
            ))
        })
    }

    /// Table, compact table and grid, remembered in the user's settings.
    fn view_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let current = self.shell.read(cx).view_mode();
        let modes = [
            (ViewMode::Table, IconName::List, "header.view_table"),
            (
                ViewMode::Compact,
                IconName::AlignJustify,
                "header.view_compact",
            ),
            (ViewMode::Grid, IconName::LayoutGrid, "header.view_grid"),
        ];
        modes.into_iter().fold(
            Segmented::new("view-mode"),
            |switcher, (mode, icon, key)| {
                let shell = self.shell.clone();
                switcher.icon_segment(icon, env.t(key), current == mode, move |_, _, cx| {
                    shell.update(cx, |shell, cx| shell.set_view_mode(mode, cx));
                    save_view_mode(mode, cx);
                })
            },
        )
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let drive = self.drive.read(cx);
        let filtered = drive.is_filtered();
        let listing = is_listing(drive.view());
        let state = self.shell.read(cx);
        let details_open = state.details_open();
        let pending = TransfersModel::global(cx).read(cx).pending();
        let open = state.popover();
        let filter = self.popover_button(
            Popover::Filter,
            open == Some(Popover::Filter),
            IconName::Funnel,
            filtered.then(|| FilterDot.into_any_element()),
            FilterMenu::new(self.drive.clone()),
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::HEADER_GAP)
            .when(listing, |bar| {
                bar.child(self.view_switcher(cx)).child(filter)
            })
            .child(
                IconButton::new("details", IconName::PanelRight)
                    .selected(details_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shell.update(cx, |shell, cx| shell.toggle_details(cx));
                    })),
            )
            .child(
                IconButton::new("transfers", IconName::ArrowUpDown)
                    .selected(open == Some(Popover::Transfers))
                    .on_press({
                        let shell = self.shell.clone();
                        move |_, _, cx| {
                            shell.update(cx, |shell, cx| {
                                shell.toggle_popover(Popover::Transfers, cx);
                            });
                        }
                    })
                    .children((pending > 0).then(|| CountBadge::new(pending).into_any_element())),
            )
    }
}

/// Whether `view` is a file listing, the only kind search, view modes and
/// filters apply to; the free-up-space view has its own list.
fn is_listing(view: &View) -> bool {
    !matches!(view, View::Cleanup)
}

/// How wide each part of the location is drawn, in pixels.
struct PathWidths {
    /// Every crumb of the breadcrumb, root first.
    crumbs: Vec<f32>,
    /// The "…" button standing for folded crumbs.
    fold: f32,
    /// A separator with the gaps on both sides of it.
    separator: f32,
    title: f32,
}

/// Which crumbs stay visible: the root or not, and how many of the parents
/// closest to the open folder. Everything in between folds behind "…".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PathFit {
    root: bool,
    tail: usize,
}

impl PathWidths {
    /// The fullest path that fits in `available`: the whole trail, else the
    /// root and as many close parents as fit, else just "…" and the title.
    fn fit(&self, available: f32) -> PathFit {
        let count = self.crumbs.len();
        if count == 0 {
            return PathFit {
                root: false,
                tail: 0,
            };
        }
        let step = |width: f32| width + self.separator;
        let whole = self.crumbs.iter().copied().map(step).sum::<f32>() + self.title;
        if whole <= available {
            return PathFit {
                root: true,
                tail: count - 1,
            };
        }
        let base = step(self.crumbs[0]) + step(self.fold) + self.title;
        (0..count - 1)
            .rev()
            .map(|tail| {
                let parents: f32 = self.crumbs[count - tail..].iter().copied().map(step).sum();
                (tail, base + parents)
            })
            .find(|&(_, width)| width <= available)
            .map_or(
                PathFit {
                    root: false,
                    tail: 0,
                },
                |(tail, _)| PathFit { root: true, tail },
            )
    }
}

fn label_text(env: &Env, label: Label) -> String {
    match label {
        Label::Key(key) => env.t(key),
        Label::Text(text) => text,
        Label::SearchResults(query) => env.t_with("header.search_results", &[("query", &query)]),
    }
}

/// A single line of text cut short with an ellipsis when it does not fit.
fn truncated(text: String) -> impl IntoElement {
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(text)
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let has_window_controls = !env.os.uses_native_window_controls();
        let mut header = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::HEADER_GAP)
            .h(metrics::HEADER_HEIGHT)
            .child(
                drag_region()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0(),
            )
            // The toolbar takes what the window controls leave, so a narrow
            // window squeezes the toolbar and never pushes the controls away.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(metrics::HEADER_GAP)
                    .child(self.history_buttons(cx))
                    .child(self.location_or_editor(window, cx))
                    .when(is_listing(self.drive.read(cx).view()), |bar| {
                        bar.child(self.search_box(cx.env(), self.path_editor.read(cx).is_open()))
                    })
                    .child(self.controls(cx)),
            )
            .child(WindowControls);
        if !has_window_controls {
            header = header.pr(metrics::PANEL_MARGIN_RIGHT);
        }
        header
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(crumbs: &[f32]) -> PathWidths {
        PathWidths {
            crumbs: crumbs.to_vec(),
            fold: 20.,
            separator: 10.,
            title: 100.,
        }
    }

    #[test]
    fn a_path_that_fits_is_shown_whole() {
        let path = widths(&[60., 80., 80.]);
        assert_eq!(
            path.fit(400.),
            PathFit {
                root: true,
                tail: 2
            }
        );
    }

    #[test]
    fn a_narrow_path_folds_the_parents_farthest_from_the_open_folder() {
        let path = widths(&[60., 80., 80., 80.]);
        // Root, "…" and the title take 70 + 30 + 100; each parent adds 90.
        assert_eq!(
            path.fit(290.),
            PathFit {
                root: true,
                tail: 1
            }
        );
        assert_eq!(
            path.fit(380.),
            PathFit {
                root: true,
                tail: 2
            }
        );
    }

    #[test]
    fn without_room_for_the_root_only_the_fold_and_title_remain() {
        let path = widths(&[60., 80.]);
        assert_eq!(
            path.fit(150.),
            PathFit {
                root: false,
                tail: 0
            }
        );
    }

    #[test]
    fn views_without_a_trail_show_only_their_title() {
        assert_eq!(
            widths(&[]).fit(10.),
            PathFit {
                root: false,
                tail: 0
            }
        );
    }
}
