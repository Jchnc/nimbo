//! The location as a text field: type a path or paste a Drive link, with the
//! matching folders offered below. It takes the place of the breadcrumb while
//! it is open.

use gpui_kit::component::input::{IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, IntoElement, MouseButton, Task, Window, deferred,
    div, relative,
};
use nimbo_core::{DriveLink, View};

use crate::actions::Dismiss;
use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::path_bar::{Destination, LocateError, PathLabels, Suggestion};
use crate::theme::EnvExt;
use crate::ui::components::{Icon, Menu, ring};
use crate::ui::metrics;

/// Titles of the views a path can start at, with their i18n keys.
const VIEW_LABELS: [(&str, View); 5] = [
    ("sidebar.recent", View::Recent),
    ("sidebar.starred", View::Starred),
    ("sidebar.shared_with_me", View::SharedWithMe),
    ("sidebar.shared_drives", View::SharedDrives),
    ("sidebar.trash", View::Trash),
];

/// What is going on while the field is open.
struct Edit {
    suggestions: Vec<Suggestion>,
    /// The suggestion the arrow keys are on.
    selected: Option<usize>,
    /// Why the last attempt to go somewhere failed.
    error: Option<LocateError>,
    /// Bumped by every lookup; an answer to an older one is ignored.
    revision: u64,
    /// The lookup in flight; dropping it abandons it.
    lookup: Option<Task<()>>,
}

pub struct PathEditor {
    drive: Entity<DriveModel>,
    input: Entity<InputState>,
    /// Where the keyboard focus goes when the field closes.
    list_focus: FocusHandle,
    edit: Option<Edit>,
}

impl PathEditor {
    pub fn new(
        drive: Entity<DriveModel>,
        list_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.env().t("path_bar.placeholder");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(window, cx),
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                // Switching to another window is not leaving the field.
                InputEvent::Blur if window.is_window_active() => this.close(false, window, cx),
                InputEvent::Blur => {}
                InputEvent::Focus => {}
            },
        )
        .detach();
        Self {
            drive,
            input,
            list_focus,
            edit: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.edit.is_some()
    }

    /// Opens the field showing `text`, all selected so typing replaces it.
    pub fn open(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.edit = Some(Edit {
            suggestions: Vec::new(),
            selected: None,
            error: None,
            revision: 0,
            lookup: None,
        });
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    /// Closes the field; `refocus` hands the keyboard back to the file list.
    fn close(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.take().is_none() {
            return;
        }
        if refocus {
            window.focus(&self.list_focus, cx);
        }
        cx.notify();
    }

    fn labels(cx: &gpui_kit::App) -> PathLabels {
        let env = cx.env();
        PathLabels {
            root: env.t("sidebar.my_drive"),
            views: VIEW_LABELS
                .iter()
                .map(|(key, view)| (env.t(key), view.clone()))
                .collect(),
        }
    }

    fn text(&self, cx: &gpui_kit::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The text changed: forget the last error and ask for new suggestions.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        edit.error = None;
        edit.selected = None;
        edit.revision += 1;
        edit.lookup = None;
        if text.trim().is_empty() || DriveLink::parse(&text).is_some() {
            edit.suggestions.clear();
            cx.notify();
            return;
        }
        let revision = edit.revision;
        let labels = Self::labels(cx);
        let found = self
            .drive
            .update(cx, |drive, cx| drive.suggest_folders(text, labels, cx));
        let lookup = cx.spawn_in(window, async move |this, cx| {
            let suggestions = found.await;
            this.update_in(cx, |this, _, cx| {
                if let Some(edit) = this.edit.as_mut().filter(|e| e.revision == revision) {
                    edit.suggestions = suggestions;
                    cx.notify();
                }
            })
            .ok();
        });
        if let Some(edit) = self.edit.as_mut() {
            edit.lookup = Some(lookup);
        }
        cx.notify();
    }

    /// Enter: goes to the highlighted suggestion, or to what was typed.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.edit.as_ref().and_then(|edit| {
            edit.selected
                .and_then(|index| edit.suggestions.get(index))
                .map(|suggestion| suggestion.completion.clone())
        });
        let text = chosen.unwrap_or_else(|| self.text(cx));
        self.go(text, window, cx);
    }

    /// Looks `text` up and, when it leads somewhere, goes there.
    fn go(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            self.close(true, window, cx);
            return;
        }
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        edit.revision += 1;
        let revision = edit.revision;
        let labels = Self::labels(cx);
        let located = self
            .drive
            .update(cx, |drive, cx| drive.locate(text, labels, cx));
        let drive = self.drive.clone();
        let lookup = cx.spawn_in(window, async move |this, cx| {
            let result = located.await;
            this.update_in(cx, |this, window, cx| {
                if this.edit.as_ref().is_none_or(|e| e.revision != revision) {
                    return;
                }
                match result {
                    Ok(destination) => {
                        this.close(true, window, cx);
                        arrive(&drive, destination, cx);
                    }
                    Err(error) => {
                        if let Some(edit) = this.edit.as_mut() {
                            edit.error = Some(error);
                            edit.suggestions.clear();
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        });
        if let Some(edit) = self.edit.as_mut() {
            edit.lookup = Some(lookup);
        }
    }

    /// Puts the highlighted suggestion (or the first) in the field.
    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        let Some(suggestion) = edit
            .suggestions
            .get(edit.selected.unwrap_or(0))
            .map(|suggestion| suggestion.completion.clone())
        else {
            return;
        };
        self.input
            .update(cx, |input, cx| input.set_value(suggestion, window, cx));
        self.typed(window, cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let count = edit.suggestions.len();
        if count == 0 {
            return;
        }
        edit.selected = Some(match (edit.selected, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        });
        cx.notify();
    }

    fn error_text(error: &LocateError, cx: &gpui_kit::App) -> String {
        let env = cx.env();
        match error {
            LocateError::NotFound(name) => env.t_with("path_bar.not_found", &[("name", name)]),
            LocateError::SharedDrive => env.t("path_bar.shared_drive"),
            LocateError::UnknownLink => env.t("path_bar.unknown_link"),
            LocateError::Offline => env.t("error.network"),
            LocateError::Empty => String::new(),
            LocateError::Failed(reason) => env.t_with("path_bar.failed", &[("reason", reason)]),
        }
    }

    fn suggestion_row(
        &self,
        index: usize,
        suggestion: &Suggestion,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.env().colors();
        let completion = suggestion.completion.clone();
        div()
            .id(("path-suggestion", index))
            .flex()
            .items_center()
            .gap(metrics::MENU_ITEM_GAP)
            .w_full()
            .h(metrics::MENU_ITEM_HEIGHT)
            .px(metrics::MENU_ITEM_PADDING_X)
            .rounded(metrics::RADIUS_MENU_ITEM)
            .cursor_pointer()
            .when(selected, |row| row.bg(colors.accent_soft))
            .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
            // Keep the keyboard focus in the field, or closing on blur would
            // swallow the click.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.go(completion.clone(), window, cx);
            }))
            .child(
                Icon::new(IconName::Folder)
                    .size(metrics::ICON_SIZE_SMALL)
                    .color(colors.text2),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(suggestion.name.clone()),
            )
            .into_any_element()
    }
}

/// Goes to `destination` once the path bar has closed.
fn arrive(drive: &Entity<DriveModel>, destination: Destination, cx: &mut gpui_kit::App) {
    drive.update(cx, |drive, cx| drive.go_to(destination, cx));
}

impl Render for PathEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.env().colors().clone();
        let Some(edit) = self.edit.as_ref() else {
            return div().into_any_element();
        };
        let failed = edit.error.as_ref();
        let outline = if failed.is_some() {
            colors.danger
        } else {
            colors.accent
        };
        let field = div()
            .flex()
            .items_center()
            .gap(metrics::SEARCH_GAP)
            .w_full()
            .h(metrics::SEARCH_HEIGHT)
            .pl(metrics::SEARCH_PADDING_LEFT)
            .pr(metrics::SEARCH_PADDING_RIGHT)
            .border_1()
            .border_color(outline)
            .shadow(ring(metrics::FOCUS_RING_WIDTH, outline))
            .rounded(metrics::RADIUS_CONTROL)
            .bg(colors.panel)
            // The text input lets these bindings through, since a single line
            // has no use for them; here they drive the suggestions.
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close(true, window, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| this.complete(window, cx)))
            .child(
                Icon::new(if failed.is_some() {
                    IconName::CircleAlert
                } else {
                    IconName::Folder
                })
                .size(metrics::ICON_SIZE_SMALL)
                .stroke(metrics::ICON_STROKE_HEADER)
                .color(if failed.is_some() {
                    colors.danger
                } else {
                    colors.text3
                }),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0()
                        .text_size(metrics::FONT_SIZE_BASE),
                ),
            );

        let dropdown = if let Some(error) = failed {
            Some(
                Menu::new()
                    .p(metrics::PATH_ERROR_PADDING)
                    .text_color(colors.danger)
                    .child(Self::error_text(error, cx))
                    .into_any_element(),
            )
        } else if !edit.suggestions.is_empty() {
            let mut rows = Vec::with_capacity(edit.suggestions.len());
            for (index, suggestion) in edit.suggestions.iter().enumerate() {
                let selected = edit.selected == Some(index);
                rows.push(self.suggestion_row(index, suggestion, selected, cx));
            }
            Some(Menu::new().children(rows).into_any_element())
        } else {
            None
        };
        div()
            .relative()
            .w_full()
            .child(field)
            .children(dropdown.map(|menu| {
                deferred(
                    div()
                        .absolute()
                        .top(relative(1.))
                        .left_0()
                        .right_0()
                        .pt(metrics::MENU_OFFSET)
                        .child(menu),
                )
            }))
            .into_any_element()
    }
}
