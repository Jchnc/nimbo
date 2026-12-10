use crate::Os;

/// Modifiers in the order they are displayed.
#[derive(Debug, Default, Clone, Copy)]
struct Modifiers {
    control: bool,
    alt: bool,
    shift: bool,
    command: bool,
}

/// Formats a GPUI-style keystroke (`secondary-k`, `secondary-shift-n`, `f2`,
/// `alt-left`) as a label for `os`.
///
/// `secondary` is Command on macOS and Control elsewhere. macOS labels use the
/// glyphs in Apple order with no separators (`⌘K`, `⇧⌘N`); other systems use
/// words separated by spaces (`Ctrl K`, `Ctrl Shift N`).
///
/// Key names are neutral English (`Del`, `Esc`); translating them is the UI
/// layer's job. Unknown names are capitalised as-is.
pub fn shortcut_label(os: Os, keystroke: &str) -> String {
    let (modifiers, key) = parse(os, keystroke.trim());
    let key = key_label(os, key);
    match os {
        Os::MacOs => {
            let mut label = String::new();
            for (on, glyph) in [
                (modifiers.control, '⌃'),
                (modifiers.alt, '⌥'),
                (modifiers.shift, '⇧'),
                (modifiers.command, '⌘'),
            ] {
                if on {
                    label.push(glyph);
                }
            }
            label + &key
        }
        Os::Windows | Os::Linux => {
            let mut parts = Vec::new();
            for (on, name) in [
                (modifiers.control, "Ctrl"),
                (modifiers.alt, "Alt"),
                (modifiers.shift, "Shift"),
                (
                    modifiers.command,
                    if os == Os::Windows { "Win" } else { "Super" },
                ),
            ] {
                if on {
                    parts.push(name);
                }
            }
            parts.push(&key);
            parts.join(" ")
        }
    }
}

/// Splits `keystroke` into modifiers and the remaining key, which may itself
/// be `-`.
fn parse(os: Os, keystroke: &str) -> (Modifiers, &str) {
    let mut modifiers = Modifiers::default();
    let mut rest = keystroke;
    while let Some((head, tail)) = rest.split_once('-') {
        match head.to_ascii_lowercase().as_str() {
            "secondary" if os == Os::MacOs => modifiers.command = true,
            "secondary" => modifiers.control = true,
            "cmd" | "super" | "win" => modifiers.command = true,
            "ctrl" | "control" => modifiers.control = true,
            "alt" | "option" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            _ => break,
        }
        rest = tail;
    }
    (modifiers, rest)
}

fn key_label(os: Os, key: &str) -> String {
    let mac = os == Os::MacOs;
    let named = match key.to_ascii_lowercase().as_str() {
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "enter" | "return" => {
            if mac {
                "↩"
            } else {
                "Enter"
            }
        }
        "escape" | "esc" => {
            if mac {
                "⎋"
            } else {
                "Esc"
            }
        }
        "backspace" => {
            if mac {
                "⌫"
            } else {
                "Backspace"
            }
        }
        "delete" => {
            if mac {
                "⌦"
            } else {
                "Del"
            }
        }
        "tab" => {
            if mac {
                "⇥"
            } else {
                "Tab"
            }
        }
        "space" => "Space",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PgUp",
        "pagedown" => "PgDn",
        _ => return capitalize(key),
    };
    named.to_owned()
}

/// Uppercases the key (`k` -> `K`, `f2` -> `F2`); multi-letter names that are
/// not function keys get only their first letter capitalised.
fn capitalize(key: &str) -> String {
    let is_function_key = key
        .strip_prefix(['f', 'F'])
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if key.chars().count() == 1 || is_function_key {
        return key.to_uppercase();
    }
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_linux_use_words() {
        assert_eq!(shortcut_label(Os::Windows, "secondary-k"), "Ctrl K");
        assert_eq!(
            shortcut_label(Os::Linux, "secondary-shift-n"),
            "Ctrl Shift N"
        );
        assert_eq!(shortcut_label(Os::Windows, "f2"), "F2");
        assert_eq!(shortcut_label(Os::Linux, "alt-left"), "Alt ←");
        assert_eq!(shortcut_label(Os::Windows, "shift-delete"), "Shift Del");
        assert_eq!(shortcut_label(Os::Windows, "backspace"), "Backspace");
        assert_eq!(shortcut_label(Os::Windows, "escape"), "Esc");
    }

    #[test]
    fn macos_uses_glyphs() {
        assert_eq!(shortcut_label(Os::MacOs, "secondary-k"), "⌘K");
        assert_eq!(shortcut_label(Os::MacOs, "secondary-shift-n"), "⇧⌘N");
        assert_eq!(shortcut_label(Os::MacOs, "alt-right"), "⌥→");
        assert_eq!(shortcut_label(Os::MacOs, "ctrl-alt-shift-cmd-x"), "⌃⌥⇧⌘X");
        assert_eq!(shortcut_label(Os::MacOs, "delete"), "⌦");
        assert_eq!(shortcut_label(Os::MacOs, "f5"), "F5");
    }

    #[test]
    fn explicit_command_key_is_os_specific() {
        assert_eq!(shortcut_label(Os::Windows, "cmd-e"), "Win E");
        assert_eq!(shortcut_label(Os::Linux, "cmd-e"), "Super E");
    }

    #[test]
    fn dash_can_be_the_key() {
        assert_eq!(shortcut_label(Os::Windows, "secondary--"), "Ctrl -");
    }

    #[test]
    fn unknown_keys_are_capitalised() {
        assert_eq!(shortcut_label(Os::Linux, "insert"), "Insert");
        assert_eq!(shortcut_label(Os::Linux, "pagedown"), "PgDn");
    }
}
