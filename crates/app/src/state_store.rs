//! The state remembered between launches, kept in `state.toml`.
//!
//! The in-memory copy changes immediately. Writing is debounced, runs off the
//! UI thread, one write at a time, and is flushed when the app quits. What
//! the file may hold and how it is validated lives in
//! [`nimbo_config::SessionState`].

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Bounds, Global, Task, Window, WindowBounds, point, px, size};
use nimbo_config::{Rect, STATE_FILE, SessionState, WindowLimits, WindowState};

use crate::theme::{Env, EnvExt};
use crate::ui::metrics;

/// The state file of the fixture run, so a development session never touches
/// the state of the real accounts.
#[cfg(debug_assertions)]
const FIXTURE_STATE_FILE: &str = "state.fixture.toml";

pub struct StateStore {
    path: PathBuf,
    state: SessionState,
    debounce: Duration,
    /// Changes not yet on disk.
    dirty: bool,
    /// Waits out the quiet time, then writes. Replacing it restarts the wait.
    timer: Option<Task<()>>,
    /// The write in progress; the next write waits for it.
    writing: Option<Task<()>>,
}

impl Global for StateStore {}

impl StateStore {
    /// Reads the saved state and makes the store available to the whole app.
    /// An unreadable file is reported and replaced by the defaults.
    pub fn install(cx: &mut App) {
        let env = cx.env();
        let path = state_path(env);
        let debounce = Duration::from_millis(env.config.state.save_debounce_ms);
        let (state, error) = SessionState::load_or_default(&path);
        if let Some(error) = error {
            tracing::warn!(%error, path = %path.display(), "could not read the saved state, using the defaults");
        }
        cx.set_global(Self {
            path,
            state,
            debounce,
            dirty: false,
            timer: None,
            writing: None,
        });
        cx.on_app_quit(Self::flush).detach();
    }

    /// The state as it is now.
    pub fn get(cx: &App) -> &SessionState {
        &cx.global::<Self>().state
    }

    /// Applies `change` and, when it altered anything, schedules a write.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut SessionState)) {
        let store = cx.global_mut::<Self>();
        let before = store.state.clone();
        change(&mut store.state);
        if store.state == before {
            return;
        }
        store.dirty = true;
        let debounce = store.debounce;
        let timer = cx.spawn(async move |cx| {
            cx.background_executor().timer(debounce).await;
            cx.update(Self::write);
        });
        cx.global_mut::<Self>().timer = Some(timer);
    }

    /// Starts writing what changed, after the write in progress. The file is
    /// built and replaced on a background thread.
    fn write(cx: &mut App) {
        let store = cx.global_mut::<Self>();
        if !std::mem::take(&mut store.dirty) {
            return;
        }
        let (state, path) = (store.state.clone(), store.path.clone());
        let previous = store.writing.take();
        let task = cx.background_spawn(async move {
            if let Some(previous) = previous {
                previous.await;
            }
            if let Err(error) = state.save(&path) {
                tracing::warn!(%error, path = %path.display(), "could not save the state");
            }
        });
        cx.global_mut::<Self>().writing = Some(task);
    }

    /// Writes anything still pending and waits for the write to finish. Runs
    /// when the app quits, so the last change is not lost to the debounce.
    fn flush(cx: &mut App) -> impl Future<Output = ()> + use<> {
        let store = cx.global_mut::<Self>();
        store.timer = None;
        Self::write(cx);
        let writing = cx.global_mut::<Self>().writing.take();
        async move {
            if let Some(writing) = writing {
                writing.await;
            }
        }
    }
}

fn state_path(env: &Env) -> PathBuf {
    #[cfg(debug_assertions)]
    if crate::dev_fixture::db_path().is_some() {
        return env.dirs.config_dir().join(FIXTURE_STATE_FILE);
    }
    env.dirs.config_dir().join(STATE_FILE)
}

fn rect(bounds: Bounds<gpui_kit::Pixels>) -> Rect {
    Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

/// The window bounds to open with: the saved ones when they still fit the
/// displays, otherwise `None`.
pub fn restored_window(cx: &App) -> Option<WindowBounds> {
    let saved = StateStore::get(cx).window?;
    let displays: Vec<Rect> = cx
        .displays()
        .iter()
        .map(|display| rect(display.bounds()))
        .collect();
    let limits = WindowLimits {
        min_width: f32::from(metrics::WINDOW_MIN_WIDTH),
        min_height: f32::from(metrics::WINDOW_MIN_HEIGHT),
        min_visible: f32::from(metrics::WINDOW_MIN_VISIBLE),
    };
    let Some(valid) = saved.validated(&displays, limits) else {
        tracing::warn!("the saved window bounds do not fit the displays, using the defaults");
        return None;
    };
    let bounds = Bounds {
        origin: point(px(valid.x), px(valid.y)),
        size: size(px(valid.width), px(valid.height)),
    };
    Some(if valid.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    })
}

/// Remembers where the window is. Full screen counts as windowed: the
/// bounds are the ones to return to.
pub fn record_window(window: &Window, cx: &mut App) {
    let bounds = window.window_bounds();
    let maximized = matches!(bounds, WindowBounds::Maximized(_));
    let area = rect(bounds.get_bounds());
    StateStore::update(cx, |state| {
        state.window = Some(WindowState {
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            maximized,
        });
    });
}
