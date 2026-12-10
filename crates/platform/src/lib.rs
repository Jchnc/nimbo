//! Operating system specifics: standard paths, window chrome, shortcut labels
//! and opening URLs. Platform conditionals are confined to this crate.

pub mod biometric;
mod dirs;
mod error;
mod native_drag;
mod os;
mod reduced_motion;
mod session_events;
mod shortcut;
mod url;

pub use dirs::AppDirs;
pub use error::{Error, Result};
pub use native_drag::{
    ContentReader, DragEnd, DragItem, DragProvider, ItemKind, MAX_PATH_UNITS,
    is_supported as drag_out_supported, start_drag,
};
pub use os::Os;
pub use reduced_motion::prefers_reduced_motion;
pub use session_events::{
    SessionEvent, SessionWatcher, is_supported as session_events_supported, watch as watch_session,
};
pub use shortcut::shortcut_label;
pub use url::open_url;
