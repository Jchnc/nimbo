use crate::accent::Accents;
use crate::embedded;
use crate::error::{Error, Result};
use crate::palette::Palette;
use crate::theme::Themes;

/// Every theme and accent available, able to resolve them into palettes.
#[derive(Debug, Clone)]
pub struct Catalog {
    themes: Themes,
    accents: Accents,
}

impl Catalog {
    /// Builds a catalog from already parsed parts.
    pub fn new(themes: Themes, accents: Accents) -> Self {
        Self { themes, accents }
    }

    /// Loads the themes and accents embedded in the binary.
    pub fn embedded() -> Result<Self> {
        Ok(Self::new(embedded::themes()?, embedded::accents()?))
    }

    /// The available themes.
    pub fn themes(&self) -> &Themes {
        &self.themes
    }

    /// The available accents.
    pub fn accents(&self) -> &Accents {
        &self.accents
    }

    /// Resolves a theme and accent pair into a palette.
    pub fn palette(&self, theme_id: &str, accent_id: &str) -> Result<Palette> {
        let theme = self.themes.get(theme_id).ok_or_else(|| {
            Error::invalid("appearance.theme", format!("unknown theme `{theme_id}`"))
        })?;
        let accent = self.accents.get(accent_id).ok_or_else(|| {
            Error::invalid("appearance.accent", format!("unknown accent `{accent_id}`"))
        })?;
        Ok(Palette::resolve(theme, accent, &self.accents.derived))
    }
}
