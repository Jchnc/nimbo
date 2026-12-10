use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, IntoElement, Window, deferred, div, relative,
};
use nimbo_config::ViewMode;
use nimbo_core::{FileFilter, View};
use nimbo_platform::shortcut_label;

use super::close_on_outside_press;
use super::menus::FilterMenu;
use super::window_controls::{WindowControls, drag_region};
use crate::assets::IconName;
use crate::drive_model::{Crumb, DriveEvent, DriveModel, Label};
use crate::state::{Popover, ShellState};
use crate::theme::{Env, EnvExt, save_view_mode};
use crate::transfers_model::TransfersModel;
use crate::ui::components::{Button, CountBadge, FilterDot, Icon, IconButton, Kbd, Segmented};
use crate::ui::metrics;

const FOCUS_SEARCH_ACTION: &str = "focus_search";

/// Back and forward, location, search and the view controls.
pub struct Header {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    search: Entity<InputState>,
}

impl Header {
    pub fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.env().t("header.search");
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
        }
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

    fn location(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors().clone();
        let drive = self.drive.read(cx);
        let resolve = |label: Label| match label {
            Label::Key(key) => env.t(key),
            Label::Text(text) => text,
            Label::SearchResults(query) => {
                env.t_with("header.search_results", &[("query", &query)])
            }
        };
        let title = resolve(drive.title());
        let trail: Vec<(Crumb, String)> = drive
            .breadcrumb()
            .into_iter()
            .map(|crumb| {
                let name = resolve(crumb.label.clone());
                (crumb, name)
            })
            .collect();

        let crumbs = trail
            .into_iter()
            .enumerate()
            .flat_map(|(index, (crumb, name))| {
                let view = crumb.view;
                let crumb = div()
                    .id(("crumb", index))
                    .flex()
                    .items_center()
                    .h(metrics::ICON_BUTTON_SIZE)
                    .px(metrics::BREADCRUMB_PADDING_X)
                    .rounded(metrics::RADIUS_CONTROL)
                    .text_color(colors.text2)
                    .cursor_pointer()
                    .occlude()
                    .hover(|style| style.bg(colors.hover).text_color(colors.text))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.drive
                            .update(cx, |drive, cx| drive.navigate(view.clone(), cx));
                    }))
                    .into_any_element();
                let separator = div().text_color(colors.text3).child("/").into_any_element();
                [crumb, separator]
            });

        div()
            .flex()
            .items_center()
            .gap(metrics::BREADCRUMB_GAP)
            .ml(metrics::BREADCRUMB_MARGIN_LEFT)
            .min_w_0()
            .children(crumbs)
            .child(
                div()
                    .px(metrics::BREADCRUMB_PADDING_X)
                    .text_size(metrics::FONT_SIZE_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(title),
            )
    }

    fn search_box(&self, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let shortcut = env
            .keymap
            .keystrokes(FOCUS_SEARCH_ACTION)
            .and_then(|keystrokes| keystrokes.first())
            .map(|keystroke| shortcut_label(env.os, keystroke));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::SEARCH_GAP)
            .w(metrics::SEARCH_WIDTH)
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

    /// "Empty trash", shown while the trash view has something in it.
    fn empty_trash_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let drive = self.drive.read(cx);
        if *drive.view() != View::Trash || drive.total() == 0 {
            return None;
        }
        let drive = self.drive.clone();
        Some(
            Button::outline("empty-trash", cx.env().t("header.empty_trash"))
                .icon(IconName::Trash, metrics::ICON_STROKE)
                .on_click(move |_, _, cx| {
                    drive.update(cx, |drive, cx| drive.request_empty_trash(cx))
                }),
        )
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
        let filtered = self.drive.read(cx).filter() != FileFilter::All;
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
            .child(self.view_switcher(cx))
            .child(filter)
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

impl Render for Header {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.history_buttons(cx))
            .child(self.location(cx))
            .child(div().flex_1())
            .children(self.empty_trash_button(cx))
            .child(self.search_box(cx.env()))
            .child(self.controls(cx))
            .child(WindowControls);
        if !has_window_controls {
            header = header.pr(metrics::PANEL_MARGIN_RIGHT);
        }
        header
    }
}
