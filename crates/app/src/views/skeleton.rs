//! Loading placeholders: muted bars that pulse gently where content is about
//! to appear. Each one occupies the size of what replaces it, so nothing
//! moves when the content arrives. When they show is decided by
//! [`crate::loading`].

use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, DefiniteLength, Div, Pixels, div, pulsating_between, px, relative,
};
use nimbo_config::ViewMode;

use super::file_row::{cell, row_height};
use crate::geometry::GridLayout;
use crate::theme::{Colors, Env};
use crate::ui::metrics;

/// Makes `element` pulse, the way every skeleton does.
pub fn pulsing<E>(id: &'static str, element: E) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    element.with_animation(
        id,
        Animation::new(metrics::SKELETON_PULSE)
            .repeat()
            .with_easing(pulsating_between(
                metrics::SKELETON_PULSE_MIN,
                metrics::SKELETON_PULSE_MAX,
            )),
        |element, opacity| element.opacity(opacity),
    )
}

/// A bar of `width`, as high as a line of text is wide-set.
pub fn bar(colors: &Colors, width: impl Into<DefiniteLength>) -> Div {
    div()
        .flex_none()
        .h(metrics::SKELETON_BAR_HEIGHT)
        .w(width.into())
        .rounded(metrics::SKELETON_BAR_RADIUS)
        .bg(colors.muted)
}

/// The rows of the list, in the height of the view mode.
pub fn list_skeleton(env: &Env, mode: ViewMode) -> impl IntoElement + use<> {
    let colors = env.colors();
    let icon = match mode {
        ViewMode::Compact => metrics::FILE_ICON_COMPACT.size,
        ViewMode::Table | ViewMode::Grid => metrics::FILE_ICON_ROW.size,
    };
    let share = |share: f32| bar(colors, relative(share));
    let row = |index: usize| -> Div {
        let name_width = metrics::SKELETON_NAME_WIDTHS[index % metrics::SKELETON_NAME_WIDTHS.len()];
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(row_height(mode))
            .border_b_1()
            .border_color(colors.line)
            .child(cell(metrics::COLUMN_CHECK))
            .child(
                cell(metrics::COLUMN_NAME).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics::ROW_NAME_GAP)
                        .child(
                            div()
                                .flex_none()
                                .size(icon)
                                .rounded(metrics::SKELETON_ICON_RADIUS)
                                .bg(colors.muted),
                        )
                        .child(div().flex_1().child(share(name_width))),
                ),
            )
            .child(cell(metrics::COLUMN_MODIFIED).child(share(metrics::SKELETON_FIELD_SHARE)))
            .child(cell(metrics::COLUMN_TYPE).child(share(metrics::SKELETON_FIELD_SHARE)))
            .child(
                cell(metrics::COLUMN_SIZE).flex().justify_end().child(
                    div()
                        .w(relative(metrics::SKELETON_FIELD_SHARE))
                        .child(share(1.)),
                ),
            )
    };
    pulsing(
        "skeleton-list",
        div()
            .flex()
            .flex_col()
            .pr(metrics::SCROLLBAR_GUTTER)
            .children((0..metrics::SKELETON_ROWS).map(row)),
    )
}

/// The cards of the grid, laid out as `layout` lays out the real ones.
pub fn grid_skeleton(env: &Env, layout: GridLayout) -> impl IntoElement + use<> {
    let colors = env.colors();
    let card = || {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(metrics::GRID_CARD_GAP)
            .w(px(layout.card_width))
            .h(px(layout.card_height))
            .p(metrics::GRID_CARD_PADDING)
            .border_1()
            .border_color(colors.line)
            .rounded(metrics::GRID_CARD_RADIUS)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(metrics::GRID_CARD_PREVIEW)
                    .child(
                        div()
                            .size(metrics::FILE_ICON_GRID.size)
                            .rounded(metrics::SKELETON_ICON_RADIUS)
                            .bg(colors.muted),
                    ),
            )
            .child(bar(colors, relative(metrics::SKELETON_GRID_NAME_SHARE)))
    };
    let row = move |_| {
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(layout.gap))
            .px(px(layout.padding))
            .pt(px(layout.gap / 2.))
            .h(px(layout.row_height()))
            .children((0..layout.columns).map(|_| card()))
    };
    pulsing(
        "skeleton-grid",
        div()
            .flex()
            .flex_col()
            .pr(metrics::SCROLLBAR_GUTTER)
            .children((0..metrics::SKELETON_GRID_ROWS).map(row)),
    )
}

/// Rows of a folder tree: `count` placeholders of `height`, the first
/// indented by `indent`. The sidebar and the move dialog share it.
pub fn tree_skeleton(
    colors: &Colors,
    id: &'static str,
    count: usize,
    height: Pixels,
    indent: Pixels,
) -> impl IntoElement + use<> {
    let row = |index: usize| {
        let width = metrics::SKELETON_TREE_WIDTHS[index % metrics::SKELETON_TREE_WIDTHS.len()];
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(height)
            .pl(indent)
            .pr(metrics::NAV_ITEM_PADDING_X)
            .child(bar(colors, relative(width)))
    };
    pulsing(
        id,
        div()
            .flex()
            .flex_col()
            .flex_none()
            .children((0..count).map(row)),
    )
}

/// The people list of the share dialog while the permissions are read.
pub fn people_skeleton(colors: &Colors) -> impl IntoElement + use<> {
    let row = |_| {
        div()
            .flex()
            .items_center()
            .gap(metrics::SHARE_PERSON_GAP)
            .flex_none()
            .h(metrics::SHARE_PERSON_HEIGHT)
            .px(metrics::SHARE_ACCESS_PADDING)
            .child(
                div()
                    .flex_none()
                    .size(metrics::AVATAR_SIZE)
                    .rounded(metrics::RADIUS_FULL)
                    .bg(colors.muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bar(colors, relative(metrics::SKELETON_PERSON_NAME_SHARE))),
            )
            .child(bar(colors, metrics::SKELETON_PERSON_ROLE_WIDTH))
    };
    pulsing(
        "skeleton-people",
        div()
            .flex()
            .flex_col()
            .children((0..metrics::SKELETON_PERSON_ROWS).map(row)),
    )
}

/// Height of one line of small text, which a property value or the storage
/// summary occupies.
pub fn small_line() -> Pixels {
    metrics::FONT_SIZE_SMALL * metrics::LINE_HEIGHT
}

/// A bar standing for text of `width` in a line of small text. With
/// `visible` false it keeps the line's height and draws nothing.
pub fn text_bar(colors: &Colors, width: impl Into<DefiniteLength>, visible: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(small_line())
        .when(visible, |line| line.child(bar(colors, width)))
}
