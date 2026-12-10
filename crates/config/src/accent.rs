use std::collections::HashSet;

use serde::Deserialize;

use crate::color::Rgba;
use crate::error::{Error, Result, parse_toml};
use crate::theme::ThemeKind;

/// Accent colors for one theme kind.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccentColors {
    pub accent: Rgba,
    pub accent_text: Rgba,
}

/// A selectable accent with a variant per theme kind.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accent {
    pub id: String,
    /// i18n key of the display name.
    pub name_key: String,
    pub dark: AccentColors,
    pub light: AccentColors,
}

impl Accent {
    /// Returns the variant used by themes of the given kind.
    pub fn colors(&self, kind: ThemeKind) -> AccentColors {
        match kind {
            ThemeKind::Dark => self.dark,
            ThemeKind::Light => self.light,
        }
    }
}

/// Rules deriving accent-dependent colors for one theme kind.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derivation {
    /// Text drawn on top of the accent.
    pub on_accent: Rgba,
    /// Alpha of the accent used for `accent_soft`.
    pub soft_alpha: f32,
    /// Alpha of the accent used for `accent_border`.
    pub border_alpha: f32,
}

/// Derivation rules for both theme kinds.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derived {
    pub dark: Derivation,
    pub light: Derivation,
}

impl Derived {
    /// Returns the rules for the given theme kind.
    pub fn for_kind(&self, kind: ThemeKind) -> Derivation {
        match kind {
            ThemeKind::Dark => self.dark,
            ThemeKind::Light => self.light,
        }
    }
}

/// The accent catalog from `assets/accents.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accents {
    pub derived: Derived,
    #[serde(rename = "accent")]
    items: Vec<Accent>,
}

impl Accents {
    /// Parses and validates the catalog; `source_name` labels errors.
    pub fn from_toml(source_name: &str, source: &str) -> Result<Self> {
        let accents: Self = parse_toml(source_name, source)?;
        accents.validate()?;
        Ok(accents)
    }

    /// Looks an accent up by id.
    pub fn get(&self, id: &str) -> Option<&Accent> {
        self.items.iter().find(|accent| accent.id == id)
    }

    /// Iterates accents in definition order.
    pub fn iter(&self) -> impl Iterator<Item = &Accent> {
        self.items.iter()
    }

    fn validate(&self) -> Result<()> {
        if self.items.is_empty() {
            return Err(Error::invalid("accent", "at least one accent is required"));
        }
        let mut seen = HashSet::new();
        for accent in &self.items {
            if !seen.insert(accent.id.as_str()) {
                return Err(Error::invalid(
                    "accent.id",
                    format!("duplicate accent `{}`", accent.id),
                ));
            }
        }
        for (kind, rules) in [("dark", self.derived.dark), ("light", self.derived.light)] {
            for (name, alpha) in [
                ("soft_alpha", rules.soft_alpha),
                ("border_alpha", rules.border_alpha),
            ] {
                if !(0.0..=1.0).contains(&alpha) {
                    return Err(Error::invalid(
                        format!("derived.{kind}.{name}"),
                        "must be between 0 and 1",
                    ));
                }
            }
        }
        Ok(())
    }
}
