use std::collections::{BTreeMap, HashSet};

use crate::error::{Error, Result, parse_toml};

/// Context name whose bindings apply everywhere (no key context).
const GLOBAL_CONTEXT: &str = "global";

/// Modifier names accepted in keystrokes. `secondary` is Cmd on macOS, Ctrl elsewhere.
const MODIFIERS: [&str; 5] = ["ctrl", "alt", "shift", "cmd", "secondary"];

/// An action bound to one or more keystrokes in an optional key context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Key context the binding is scoped to; `None` means global.
    pub context: Option<String>,
    pub action: String,
    /// Keystrokes in GPUI syntax, such as `secondary-shift-n`.
    pub keystrokes: Vec<String>,
}

/// Action to keystroke mapping from `assets/keymap.toml`.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Keymap {
    /// Parses and validates a keymap; `source_name` labels errors.
    pub fn from_toml(source_name: &str, source: &str) -> Result<Self> {
        let contexts: BTreeMap<String, BTreeMap<String, Vec<String>>> =
            parse_toml(source_name, source)?;
        let mut bindings = Vec::new();
        for (context, actions) in contexts {
            let mut used = HashSet::new();
            for (action, keystrokes) in actions {
                for keystroke in &keystrokes {
                    let key = format!("{context}.{action}");
                    validate_keystroke(&key, keystroke)?;
                    if !used.insert(keystroke.clone()) {
                        return Err(Error::invalid(
                            key,
                            format!("`{keystroke}` is already bound in context `{context}`"),
                        ));
                    }
                }
                bindings.push(Binding {
                    context: (context != GLOBAL_CONTEXT).then(|| context.clone()),
                    action,
                    keystrokes,
                });
            }
        }
        Ok(Self { bindings })
    }

    /// All bindings, ordered by context then action.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Keystrokes bound to `action`, if any.
    pub fn keystrokes(&self, action: &str) -> Option<&[String]> {
        self.bindings
            .iter()
            .find(|binding| binding.action == action)
            .map(|binding| binding.keystrokes.as_slice())
    }
}

fn validate_keystroke(key: &str, keystroke: &str) -> Result<()> {
    let mut parts: Vec<&str> = keystroke.split('-').collect();
    // A trailing empty part after a separator means the key itself is `-`.
    let key_name = match parts.pop() {
        Some("") if parts.last().is_some_and(|p| p.is_empty()) => {
            parts.pop();
            "-"
        }
        Some(name) => name,
        None => "",
    };
    if key_name.is_empty() {
        return Err(Error::invalid(key, format!("`{keystroke}` has no key")));
    }
    match parts.iter().find(|part| !MODIFIERS.contains(part)) {
        Some(bad) => Err(Error::invalid(
            key,
            format!("`{keystroke}` has unknown modifier `{bad}`"),
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedded;

    #[test]
    fn embedded_keymap_parses() {
        let keymap = embedded::keymap().unwrap();
        assert_eq!(
            keymap.keystrokes("new_folder").unwrap(),
            ["secondary-shift-n"]
        );
        let go_up = keymap
            .bindings()
            .iter()
            .find(|b| b.action == "go_up")
            .unwrap();
        assert_eq!(go_up.context.as_deref(), Some("list"));
        let refresh = keymap
            .bindings()
            .iter()
            .find(|b| b.action == "refresh")
            .unwrap();
        assert_eq!(refresh.context, None);
    }

    #[test]
    fn rejects_bad_keystrokes_and_duplicates() {
        assert!(Keymap::from_toml("t", "[global]\na = [\"hyper-k\"]").is_err());
        assert!(Keymap::from_toml("t", "[global]\na = [\"ctrl-\"]").is_err());
        assert!(Keymap::from_toml("t", "[global]\na = [\"f5\"]\nb = [\"f5\"]").is_err());
        assert!(Keymap::from_toml("t", "[global]\na = [\"ctrl--\"]").is_ok());
    }
}
