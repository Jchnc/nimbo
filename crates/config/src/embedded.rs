//! Assets compiled into the binary.

use crate::accent::Accents;
use crate::app_meta::AppMeta;
use crate::error::{Error, Result};
use crate::i18n::I18n;
use crate::keymap::Keymap;
use crate::theme::{Theme, Themes};

const APP: &str = include_str!("../../../assets/app.toml");
const DEFAULT_CONFIG: &str = include_str!("../../../assets/default-config.toml");
const ACCENTS: &str = include_str!("../../../assets/accents.toml");
const KEYMAP: &str = include_str!("../../../assets/keymap.toml");

const THEMES: [(&str, &str); 3] = [
    (
        "themes/oscuro.toml",
        include_str!("../../../assets/themes/oscuro.toml"),
    ),
    (
        "themes/medianoche.toml",
        include_str!("../../../assets/themes/medianoche.toml"),
    ),
    (
        "themes/claro.toml",
        include_str!("../../../assets/themes/claro.toml"),
    ),
];

/// Language ids paired with their translation files. The first is the default.
const LANGUAGES: [(&str, &str); 2] = [
    ("es", include_str!("../../../assets/i18n/es.toml")),
    ("en", include_str!("../../../assets/i18n/en.toml")),
];

/// Source of the embedded default configuration.
pub fn default_config_source() -> &'static str {
    DEFAULT_CONFIG
}

/// Loads the embedded application metadata.
pub fn app_meta() -> Result<AppMeta> {
    AppMeta::from_toml("app.toml", APP)
}

/// Loads the embedded themes.
pub fn themes() -> Result<Themes> {
    let themes = THEMES
        .iter()
        .map(|(name, source)| Theme::from_toml(name, source))
        .collect::<Result<Vec<_>>>()?;
    Themes::new(themes)
}

/// Loads the embedded accent catalog.
pub fn accents() -> Result<Accents> {
    Accents::from_toml("accents.toml", ACCENTS)
}

/// Loads the embedded key bindings.
pub fn keymap() -> Result<Keymap> {
    Keymap::from_toml("keymap.toml", KEYMAP)
}

/// Ids of the embedded languages, default first.
pub fn languages() -> impl Iterator<Item = &'static str> {
    LANGUAGES.iter().map(|(id, _)| *id)
}

/// Loads the embedded translations for `language`.
pub fn i18n(language: &str) -> Result<I18n> {
    let (id, source) = LANGUAGES
        .iter()
        .find(|(id, _)| *id == language)
        .ok_or_else(|| {
            Error::invalid(
                "appearance.language",
                format!("unknown language `{language}`"),
            )
        })?;
    I18n::from_toml(&format!("i18n/{id}.toml"), source)
}
