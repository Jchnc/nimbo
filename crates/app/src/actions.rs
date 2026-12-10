//! Key bindings: the keymap data file mapped onto GPUI actions.

use std::rc::Rc;

use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};
use nimbo_config::Keymap;

actions!(
    nimbo,
    [
        FocusSearch,
        EditPath,
        OpenPalette,
        ToggleDetails,
        GoBack,
        GoForward,
        Dismiss,
        Refresh,
        LockNow,
        SelectAll,
        OpenItem,
        GoUp,
        NewFolder,
        RenameItem,
        TrashItems,
        DeleteForever,
        CursorUp,
        CursorDown,
        CursorLeft,
        CursorRight,
        CursorHome,
        CursorEnd,
        CursorPageUp,
        CursorPageDown,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        ExtendHome,
        ExtendEnd
    ]
);

/// Registers every binding of `keymap` that has an implemented action.
/// Bindings for actions that do not exist yet are skipped.
pub fn bind_keys(keymap: &Keymap, cx: &mut App) {
    let mut bindings = Vec::new();
    for binding in keymap.bindings() {
        let Some(action) = action_named(&binding.action) else {
            tracing::debug!(action = %binding.action, "no handler yet, binding skipped");
            continue;
        };
        let context = match binding
            .context
            .as_deref()
            .map(KeyBindingContextPredicate::parse)
        {
            Some(Ok(predicate)) => Some(Rc::new(predicate)),
            Some(Err(error)) => {
                tracing::warn!(%error, action = %binding.action, "invalid key context");
                continue;
            }
            None => None,
        };
        for keystroke in &binding.keystrokes {
            match KeyBinding::load(
                keystroke,
                action.boxed_clone(),
                context.clone(),
                false,
                None,
                cx,
            ) {
                Ok(binding) => bindings.push(binding),
                Err(error) => tracing::warn!(%error, keystroke, "invalid keystroke"),
            }
        }
    }
    cx.bind_keys(bindings);
}

fn action_named(name: &str) -> Option<Box<dyn Action>> {
    Some(match name {
        "focus_search" => Box::new(FocusSearch),
        "edit_path" => Box::new(EditPath),
        "open_palette" => Box::new(OpenPalette),
        "toggle_details" => Box::new(ToggleDetails),
        "go_back" => Box::new(GoBack),
        "go_forward" => Box::new(GoForward),
        "dismiss" => Box::new(Dismiss),
        "refresh" => Box::new(Refresh),
        "lock_now" => Box::new(LockNow),
        "select_all" => Box::new(SelectAll),
        "open" => Box::new(OpenItem),
        "go_up" => Box::new(GoUp),
        "new_folder" => Box::new(NewFolder),
        "rename" => Box::new(RenameItem),
        "trash" => Box::new(TrashItems),
        "delete_permanently" => Box::new(DeleteForever),
        "cursor_up" => Box::new(CursorUp),
        "cursor_down" => Box::new(CursorDown),
        "cursor_left" => Box::new(CursorLeft),
        "cursor_right" => Box::new(CursorRight),
        "cursor_home" => Box::new(CursorHome),
        "cursor_end" => Box::new(CursorEnd),
        "cursor_page_up" => Box::new(CursorPageUp),
        "cursor_page_down" => Box::new(CursorPageDown),
        "extend_up" => Box::new(ExtendUp),
        "extend_down" => Box::new(ExtendDown),
        "extend_left" => Box::new(ExtendLeft),
        "extend_right" => Box::new(ExtendRight),
        "extend_home" => Box::new(ExtendHome),
        "extend_end" => Box::new(ExtendEnd),
        _ => return None,
    })
}
