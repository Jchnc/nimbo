//! The application: window creation and the root view.

use anyhow::Result;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, FocusHandle, MouseButton, NavigationDirection, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, div, point, relative,
    size,
};
use nimbo_platform::Os;

use crate::accounts::AccountsModel;
use crate::actions::{
    self, Dismiss, EditPath, FocusSearch, GoBack, GoForward, LockNow, NewFolder, OpenPalette,
    Refresh, ToggleDetails,
};
use crate::assets::{self, Assets};
use crate::bootstrap::{self, Bootstrap};
use crate::drive_model::DriveModel;
use crate::lock::probe::input_probe;
use crate::lock::{self, LockEvent, LockModel};
use crate::services::Services;
use crate::session::Session;
use crate::state::{Dialog, Screen, ShellState};
use crate::state_map::sort_from_state;
use crate::state_store::{self, StateStore};
use crate::theme::{self, Env, EnvExt};
use crate::transfers_model::TransfersModel;
use crate::ui::metrics;
use crate::updates_model::UpdatesModel;
use crate::views::{Content, DialogHost, Header, LockScreen, Sidebar, Welcome, resize_borders};

/// Starts the application and blocks until the last window closes.
pub fn run() -> Result<()> {
    let Bootstrap { env, log_guard } = bootstrap::load()?;
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        if let Err(error) = start(env, cx) {
            tracing::error!(%error, "startup failed");
            cx.quit();
        }
    });
    drop(log_guard);
    Ok(())
}

fn start(env: Env, cx: &mut App) -> Result<()> {
    gpui_kit::init(cx);
    assets::register_fonts(cx)?;
    let keymap = env.keymap.clone();
    let services = Services::new(&env)?;
    cx.set_global(env);
    cx.set_global(services);
    StateStore::install(cx);
    TransfersModel::install(cx);
    UpdatesModel::install(cx);
    theme::sync_component_theme(cx);
    actions::bind_keys(&keymap, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    gpui_kit::open_window(window_options(cx), cx, |window, cx| {
        cx.new(|cx| Shell::new(window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
    Ok(())
}

fn window_options(cx: &App) -> WindowOptions {
    let env = cx.env();
    let window_bounds = state_store::restored_window(cx).unwrap_or_else(|| {
        WindowBounds::Windowed(Bounds::centered(
            None,
            size(metrics::WINDOW_WIDTH, metrics::WINDOW_HEIGHT),
            cx,
        ))
    });
    WindowOptions {
        window_bounds: Some(window_bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(env.meta.name.clone().into()),
            appears_transparent: true,
            traffic_light_position: Some(point(
                metrics::TRAFFIC_LIGHTS_X,
                metrics::TRAFFIC_LIGHTS_Y,
            )),
        }),
        window_min_size: Some(size(metrics::WINDOW_MIN_WIDTH, metrics::WINDOW_MIN_HEIGHT)),
        window_decorations: (env.os == Os::Linux).then_some(WindowDecorations::Client),
        app_id: Some(env.meta.id.clone()),
        app_owns_titlebar_drag: env.os == Os::MacOs,
        ..WindowOptions::default()
    }
}

/// The root view: the file manager once an account is active, the welcome
/// screen otherwise, plus the app-wide key bindings.
struct Shell {
    shell: Entity<ShellState>,
    sidebar: Entity<Sidebar>,
    header: Entity<Header>,
    content: Entity<Content>,
    welcome: Entity<Welcome>,
    lock_screen: Entity<LockScreen>,
    lock: Entity<LockModel>,
    accounts: Entity<AccountsModel>,
    dialogs: Entity<DialogHost>,
    drive: Entity<DriveModel>,
    _session: Entity<Session>,
    focus: FocusHandle,
    _bounds: Subscription,
    _lock_events: Subscription,
    _visibility: Subscription,
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let layout = cx.env().config.layout.clone();
        let details_open = StateStore::get(cx)
            .details_open
            .unwrap_or(layout.details_open);
        let shell = cx.new(|_| ShellState::new(details_open).with_view_mode(layout.view_mode));
        let accounts = cx.new(|_| AccountsModel::default());
        let sort = StateStore::get(cx)
            .sort
            .map(sort_from_state)
            .unwrap_or_default();
        let loading = cx.env().config.loading.clone();
        let drive = cx.new(|_| DriveModel::new(shell.clone(), sort, &loading));
        let lock = LockModel::install(lock::default_service(cx), accounts.clone(), cx);
        let session = cx.new(|cx| {
            Session::new(
                shell.clone(),
                accounts.clone(),
                drive.clone(),
                lock.clone(),
                cx,
            )
        });

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&lock, |_, _, cx| cx.notify()).detach();
        cx.observe(&accounts, |_, _, cx| cx.notify()).detach();
        if cx.env().config.sync.sync_on_focus {
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.drive.read(cx).sync_now();
                }
            })
            .detach();
        }
        let bounds = cx.observe_window_bounds(window, |_, window, cx| {
            state_store::record_window(window, cx);
        });
        let lock_events = cx.subscribe(&lock, |this, _, event: &LockEvent, cx| {
            if matches!(event, LockEvent::Locked(_)) {
                this.forget_overlays(cx);
            }
        });
        // A minimized window counts as hidden; some accounts lock when that happens.
        let visibility = window.observe_window_visibility(|visibility, _, cx| {
            if !visibility.is_visible() {
                LockModel::global(cx).update(cx, |lock, cx| lock.window_hidden(cx));
            }
        });
        let lock_screen = cx.new(|cx| LockScreen::new(lock.clone(), accounts.clone(), window, cx));
        let content = cx.new(|cx| Content::new(shell.clone(), drive.clone(), window, cx));
        let list_focus = content.read(cx).list_focus(cx);
        let dialog_focus = list_focus.clone();
        Self {
            sidebar: cx.new(|cx| Sidebar::new(shell.clone(), accounts.clone(), drive.clone(), cx)),
            header: cx.new(|cx| Header::new(shell.clone(), drive.clone(), list_focus, window, cx)),
            content,
            welcome: cx.new(|cx| Welcome::new(shell.clone(), accounts.clone(), window, cx)),
            lock_screen,
            lock,
            dialogs: cx.new(|cx| {
                DialogHost::new(
                    shell.clone(),
                    accounts.clone(),
                    drive.clone(),
                    dialog_focus,
                    cx,
                )
            }),
            drive,
            accounts,
            _session: session,
            shell,
            focus,
            _bounds: bounds,
            _lock_events: lock_events,
            _visibility: visibility,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.env().colors();
        let ready = self.shell.read(cx).screen() == Screen::Ready;
        let gated = self.gated(cx);
        let activity = self.lock.read(cx).activity();
        div()
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                let mut refocus = false;
                let closed = this.shell.update(cx, |shell, cx| {
                    if shell.dialog().is_some() {
                        shell.close_dialog(cx);
                        refocus = true;
                        true
                    } else if shell.popover().is_some() {
                        shell.close_popovers(cx);
                        true
                    } else {
                        false
                    }
                });
                if refocus {
                    let list = this.content.read(cx).list_focus(cx);
                    window.focus(&list, cx);
                }
                if !closed {
                    let cancelled = this.drive.update(cx, |drive, cx| drive.cancel_rename(cx));
                    if cancelled {
                        let list = this.content.read(cx).list_focus(cx);
                        window.focus(&list, cx);
                    } else {
                        this.drive.update(cx, |drive, cx| {
                            drive.clear_selection(cx);
                        });
                    }
                }
                TransfersModel::global(cx).update(cx, |model, cx| model.dismiss_drag(cx));
            }))
            .on_action(cx.listener(|this, _: &NewFolder, _, cx| {
                if this.interactive(cx) {
                    this.drive
                        .update(cx, |drive, cx| drive.request_new_folder(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleDetails, _, cx| {
                this.shell.update(cx, |shell, cx| shell.toggle_details(cx));
            }))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| {
                this.drive.update(cx, |drive, cx| drive.go_back(cx));
            }))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| {
                this.drive.update(cx, |drive, cx| drive.go_forward(cx));
            }))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| {
                this.drive.update(cx, |drive, cx| drive.refresh(cx));
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.drive.update(cx, |drive, cx| drive.go_back(cx));
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.drive.update(cx, |drive, cx| drive.go_forward(cx));
                }),
            )
            .on_action(cx.listener(|this, _: &EditPath, window, cx| {
                if this.interactive(cx) {
                    this.header
                        .update(cx, |header, cx| header.edit_path(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                if !this.interactive(cx) {
                    return;
                }
                this.shell.update(cx, |shell, cx| {
                    if shell.dialog() == Some(&Dialog::CommandPalette) {
                        shell.close_dialog(cx);
                    } else if shell.dialog().is_none() {
                        shell.show_dialog(Dialog::CommandPalette, cx);
                    }
                });
            }))
            .on_action(cx.listener(|this, _: &LockNow, _, cx| {
                this.lock_now(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if !this.interactive(cx) {
                    return;
                }
                this.header
                    .update(cx, |header, cx| header.focus_search(window, cx));
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if window.default_prevented() {
                        return;
                    }
                    // The file list is where the keyboard shortcuts of the content live.
                    let gated_now = this.gated(cx);
                    if this.interactive(cx) {
                        let list = this.content.read(cx).list_focus(cx);
                        window.focus(&list, cx);
                    } else if !gated_now {
                        window.focus(&this.focus, cx);
                    }
                }),
            )
            .relative()
            .size_full()
            .bg(colors.bg)
            .text_color(colors.text)
            .font_family(metrics::FONT_UI)
            .text_size(metrics::FONT_SIZE_BASE)
            .line_height(relative(metrics::LINE_HEIGHT))
            .map(|root| {
                if gated {
                    root.child(self.lock_screen.clone())
                } else if ready {
                    root.flex().child(self.sidebar.clone()).child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(self.header.clone())
                            .child(self.content.clone()),
                    )
                } else {
                    root.child(self.welcome.clone())
                }
            })
            .child(input_probe(activity))
            .child(self.dialogs.clone())
            .children(resize_borders())
    }
}

impl Shell {
    /// Whether the active account is locked, or not known yet, so the lock
    /// screen takes the place of the file manager.
    fn gated(&self, cx: &App) -> bool {
        self.shell.read(cx).screen() == Screen::Ready
            && self
                .accounts
                .read(cx)
                .active_id()
                .is_some_and(|id| self.lock.read(cx).hides(id))
    }

    /// Whether the file manager is on screen and may be operated.
    fn interactive(&self, cx: &App) -> bool {
        self.shell.read(cx).screen() == Screen::Ready && !self.gated(cx)
    }

    /// Locks the active account, or opens its security settings when it has
    /// no lock yet.
    fn lock_now(&mut self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        self.lock.update(cx, |lock, cx| lock.lock_now(&shell, cx));
    }

    /// Forgets what the window said about the account that just locked: the
    /// open dialog, menus and notices, so none of it is there on return.
    fn forget_overlays(&mut self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| {
            shell.close_dialog(cx);
            shell.close_popovers(cx);
        });
        self.drive
            .update(cx, |drive, cx| drive.forget_transient(cx));
    }
}
