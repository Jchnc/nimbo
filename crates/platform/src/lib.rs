//! Operating system specifics: standard paths, window chrome, shortcut labels
//! and opening URLs. Platform conditionals are confined to this crate.

mod dirs;
mod error;
mod os;
mod shortcut;
mod url;

pub use dirs::AppDirs;
pub use error::{Error, Result};
pub use os::Os;
pub use shortcut::shortcut_label;
pub use url::open_url;
