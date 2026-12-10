use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, IntoElement, Window, deferred, div, relative,
};
use nimbo_core::{FileFilter, View};
use nimbo_platform::shortcut_label;

use super::close_on_outside_press;
use super::menus::{FilterMenu, SortMenu};
use super::window_controls::{WindowControls, drag_region};
use crate::assets::IconName;
use crate::state::{Popover, ShellEvent, ShellState, view_title_key};
use crate::theme::{Env, EnvExt};
use crate::ui::components::{CountBadge, FilterDot, Icon, IconButton, Kbd};
use crate::ui::metrics;

const FOCUS_SEARCH_ACTION: &str = "focus_search";

/// Back and forward, location, search and the view controls.
pub struct Header {
    shell: Entity<ShellState>,
    search: Entity<InputState>,
}

impl Header {
    pub fn new(shell: Entity<ShellState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.env().t("header.search");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        cx.subscribe_in(&shell, window, |this, _, event, window, cx| match event {
            ShellEvent::Navigated => this
                .search
                .update(cx, |search, cx| search.set_value("", window, cx)),
        })
        .detach();
        Self { shell, search }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn history_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.shell.read(cx);
        let (can_back, can_forward) = (state.can_go_back(), state.can_go_forward());
        div()
            .flex()
            .gap(metrics::HEADER_GAP)
            .child(
                IconButton::new("history-back", IconName::ChevronLeft)
                    .stroke(metrics::ICON_STROKE_CHEVRON)
                    .dimmed(!can_back)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shell.update(cx, |shell, cx| shell.go_back(cx));
                    })),
            )
            .child(
                IconButton::new("history-forward", IconName::ChevronRight)
                    .stroke(metrics::ICON_STROKE_CHEVRON)
                    .dimmed(!can_forward)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shell.update(cx, |shell, cx| shell.go_forward(cx));
                    })),
            )
    }

    fn location(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors().clone();
        let state = self.shell.read(cx);
        let title = match view_title_key(state.view()) {
            Some(key) => env.t(key),
            None => state
                .current_folder()
                .map(|folder| folder.name.clone())
                .unwrap_or_default(),
        };
        let my_drive = env.t("sidebar.my_drive");
        let trail: Vec<(View, String)> = state
            .trail(&my_drive)
            .into_iter()
            .map(|(view, name)| (view, name.to_owned()))
            .collect();

        let crumbs = trail
            .into_iter()
            .enumerate()
            .flat_map(|(index, (view, name))| {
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
                        this.shell
                            .update(cx, |shell, cx| shell.navigate(view.clone(), cx));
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

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.shell.read(cx);
        let filtered = state.filter() != FileFilter::All;
        let (details_open, pending) = (state.details_open(), state.pending_transfers());
        let open = state.popover();
        let sort = self.popover_button(
            Popover::Sort,
            open == Some(Popover::Sort),
            IconName::ListFilter,
            None,
            SortMenu::new(self.shell.clone()),
        );
        let filter = self.popover_button(
            Popover::Filter,
            open == Some(Popover::Filter),
            IconName::Funnel,
            filtered.then(|| FilterDot.into_any_element()),
            FilterMenu::new(self.shell.clone()),
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::HEADER_GAP)
            .child(sort)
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
            .child(self.search_box(cx.env()))
            .child(self.controls(cx))
            .child(WindowControls);
        if !has_window_controls {
            header = header.pr(metrics::PANEL_MARGIN_RIGHT);
        }
        header
    }
}
