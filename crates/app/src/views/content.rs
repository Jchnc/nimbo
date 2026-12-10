use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, FontWeight, Window, div, relative};
use nimbo_core::View;

use super::details::details_panel;
use crate::assets::IconName;
use crate::state::ShellState;
use crate::theme::{Colors, Env, EnvExt};
use crate::ui::components::Icon;
use crate::ui::metrics;

/// The panel holding the file list and the details column.
pub struct Content {
    shell: Entity<ShellState>,
}

impl Content {
    pub fn new(shell: Entity<ShellState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        Self { shell }
    }
}

fn column_header(env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let cell = |share: f32| div().w(relative(share)).px(metrics::TABLE_CELL_PADDING_X);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(metrics::TABLE_HEADER_HEIGHT)
        .border_b_1()
        .border_color(colors.border)
        .bg(colors.panel)
        .text_size(metrics::FONT_SIZE_SMALL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.text2)
        .child(cell(metrics::COLUMN_CHECK).child(checkbox(colors)))
        .child(cell(metrics::COLUMN_NAME).child(env.t("table.name")))
        .child(cell(metrics::COLUMN_MODIFIED).child(env.t("table.modified")))
        .child(cell(metrics::COLUMN_TYPE).child(env.t("table.type")))
        .child(
            cell(metrics::COLUMN_SIZE)
                .text_right()
                .child(env.t("table.size")),
        )
}

fn checkbox(colors: &Colors) -> impl IntoElement {
    div()
        .size(metrics::CHECKBOX_SIZE)
        .rounded(metrics::RADIUS_KBD)
        .border_1()
        .border_color(colors.text3)
}

fn empty_state(view: &View, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let title_key = match view {
        View::Trash => "empty.trash_title",
        _ => "empty.folder_title",
    };
    let text_key = if view.is_special() {
        "empty.special_text"
    } else {
        "empty.folder_text"
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics::EMPTY_GAP)
        .py(metrics::EMPTY_PADDING_Y)
        .px(metrics::EMPTY_PADDING_X)
        .text_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(metrics::EMPTY_ICON_BOX)
                .rounded(metrics::RADIUS_EMPTY_ICON)
                .bg(colors.muted)
                .text_color(colors.text2)
                .child(
                    Icon::new(IconName::Folder)
                        .size(metrics::ICON_SIZE_EMPTY)
                        .stroke(metrics::ICON_STROKE_EMPTY),
                ),
        )
        .child(
            div()
                .text_size(metrics::FONT_SIZE_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(env.t(title_key)),
        )
        .child(
            div()
                .max_w(metrics::EMPTY_TEXT_MAX_WIDTH)
                .text_size(metrics::FONT_SIZE_BASE)
                .text_color(colors.text2)
                .child(env.t(text_key)),
        )
}

impl Render for Content {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let state = self.shell.read(cx);
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .mr(metrics::PANEL_MARGIN_RIGHT)
            .mb(metrics::PANEL_MARGIN_BOTTOM)
            .border_1()
            .border_color(colors.border)
            .rounded(metrics::RADIUS_PANEL)
            .bg(colors.panel)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .px(metrics::TABLE_PADDING_X)
                    .child(column_header(env))
                    .child(empty_state(state.view(), env)),
            )
            .when(state.details_open(), |panel| {
                panel.child(details_panel(state, env))
            })
    }
}
