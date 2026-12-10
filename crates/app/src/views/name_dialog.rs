//! A dialog with one text field and a confirm button, behind both "Rename"
//! and "New folder".

use std::rc::Rc;

use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, IntoElement, Window, div};

use super::dialog::{actions, caption, panel};
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::{Button, TextField};

/// Receives the confirmed name.
pub type SubmitHandler = Rc<dyn Fn(String, &mut App)>;

/// What a [`NameDialog`] asks for and does with the answer.
pub struct NameDialogConfig {
    /// i18n key of the title.
    pub title: &'static str,
    /// i18n key of the caption above the field.
    pub label: &'static str,
    /// i18n key of the confirm button.
    pub confirm: &'static str,
    /// Text the field starts with.
    pub initial: String,
    /// Called with the cleaned name when the user confirms; the dialog closes
    /// itself afterwards.
    pub submit: SubmitHandler,
}

pub struct NameDialog {
    config: NameDialogConfig,
    shell: Entity<ShellState>,
    input: Entity<InputState>,
}

impl NameDialog {
    /// Builds the dialog with the field focused and the name's stem selected,
    /// so typing replaces the name but keeps its extension.
    pub fn view(
        config: NameDialogConfig,
        shell: Entity<ShellState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = config.initial.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial.clone()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..stem_len(&initial), cx);
        });
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        Self {
            config,
            shell,
            input,
        }
    }

    fn name(&self, cx: &App) -> Option<String> {
        clean_name(self.input.read(cx).value().as_ref())
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.name(cx) else { return };
        (self.config.submit)(name, cx);
        self.close(cx);
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }
}

impl Render for NameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let valid = self.name(cx).is_some();
        panel(env.t(self.config.title))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(crate::ui::metrics::DIALOG_SECTION_GAP)
                    .child(caption(env.t(self.config.label), cx))
                    .child(TextField::new(&self.input)),
            )
            .child(actions([
                Button::outline("dialog-cancel", env.t("common.cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                Button::primary("dialog-confirm", env.t(self.config.confirm))
                    .disabled(!valid)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ]))
    }
}

/// The name to send to Drive: the text without surrounding blanks, or `None`
/// when nothing is left. Drive allows every other character, "/" included.
pub fn clean_name(text: &str) -> Option<String> {
    let name = text.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Length in bytes of the part of `name` before its extension; the whole name
/// when it has none. A leading dot (".gitignore") is not an extension.
pub fn stem_len(name: &str) -> usize {
    match name.rfind('.') {
        Some(0) | None => name.len(),
        Some(dot) if dot + 1 == name.len() => name.len(),
        Some(dot) => dot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed() {
        assert_eq!(clean_name("  report.pdf \n").as_deref(), Some("report.pdf"));
    }

    #[test]
    fn blank_names_are_rejected() {
        assert_eq!(clean_name(""), None);
        assert_eq!(clean_name(" \t "), None);
    }

    #[test]
    fn slashes_are_allowed() {
        assert_eq!(clean_name("a/b").as_deref(), Some("a/b"));
    }

    #[test]
    fn stem_stops_at_the_last_dot() {
        assert_eq!(stem_len("report.final.pdf"), "report.final".len());
        assert_eq!(stem_len("notes.txt"), 5);
    }

    #[test]
    fn names_without_an_extension_are_selected_whole() {
        assert_eq!(stem_len("Photos"), 6);
        assert_eq!(stem_len(".gitignore"), 10);
        assert_eq!(stem_len("trailing."), 9);
        assert_eq!(stem_len(""), 0);
    }

    #[test]
    fn stem_length_is_a_byte_offset() {
        assert_eq!(stem_len("canción.mp3"), "canción".len());
    }
}
