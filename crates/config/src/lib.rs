//! Loading and validation of app metadata, user configuration, themes, accents, translations and key bindings.
//!
//! All data ships embedded in the binary (see [`embedded`]); the user's
//! `config.toml` and the optional `config.local.toml` overlay the defaults.

mod accent;
mod app_meta;
mod catalog;
mod color;
mod config;
pub mod embedded;
mod error;
mod i18n;
mod keymap;
mod palette;
mod session_state;
mod theme;
mod user_config;

pub use accent::{Accent, AccentColors, Accents, Derivation, Derived};
pub use app_meta::AppMeta;
pub use catalog::Catalog;
pub use color::{ColorParseError, Rgba};
pub use config::{
    Appearance, Auth, Config, Export, Layout, Loading, Lock, Logging, Navigation, OAuth, Runtime,
    StateSettings, SyncSettings, Transfers, Ui, Updates, ViewMode,
};
pub use error::{Error, Result};
pub use i18n::I18n;
pub use keymap::{Binding, Keymap};
pub use palette::Palette;
pub use session_state::{
    AccountState, LockPrefs, Rect, STATE_FILE, SavedView, SessionState, SortColumn, SortDir,
    SortState, WindowLimits, WindowState,
};
pub use theme::{
    FileTypeColors, FileTypePalette, ShadowLayer, Theme, ThemeColors, ThemeKind, ThemePreview,
    Themes, WindowColors,
};
pub use user_config::{save_appearance, save_view_mode};
