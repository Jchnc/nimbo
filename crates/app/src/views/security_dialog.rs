//! The "Security and lock" dialog of one account: turning App Lock on with a
//! password, and, once it is on, its settings, changing the password and
//! turning it off.

use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, IntoElement, ScrollHandle, SharedString,
    Subscription, Window, div, relative,
};
use nimbo_core::AccountId;

use super::dialog::{DialogHost, actions, caption};
use crate::assets::IconName;
use crate::lock::model::Done;
use crate::lock::policy::{NewPasswordIssue, Strength, check_new_password, choices_with, strength};
use crate::lock::{BiometricKind, Failure, LockModel, Password, Phase, Work};
use crate::state::ShellState;
use crate::theme::{Colors, Env, EnvExt};
use crate::ui::components::{Button, Icon, Menu, Segmented, Switch, TextField};
use crate::ui::metrics;

/// Which screen of the dialog is up while App Lock is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Settings,
    ChangePassword,
    TurnOff,
}

/// What the last operation of the dialog reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notice {
    WrongPassword,
    RetryLater,
    Generic,
    BiometricFailed,
    PasswordChanged,
}

pub struct SecurityDialog {
    account: AccountId,
    shell: Entity<ShellState>,
    lock: Entity<LockModel>,
    page: Page,
    /// The first field: the new password, or the one to check.
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    current: Entity<InputState>,
    revealed: bool,
    use_biometric: bool,
    /// The user tried to go on, so problems with the fields show in red.
    attempted: bool,
    /// A call that is not a long operation is in flight.
    busy: bool,
    /// The fields are emptied at the next frame, which has a window for it.
    needs_clear: bool,
    /// The settings page scrolls when the window is short.
    scroll: ScrollHandle,
    notice: Option<Notice>,
    _subscriptions: Vec<Subscription>,
}

pub fn open(
    account: AccountId,
    shell: Entity<ShellState>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    cx.new(|cx| SecurityDialog::new(account, shell, window, cx))
        .into()
}

fn field(
    window: &mut Window,
    cx: &mut Context<SecurityDialog>,
    placeholder: String,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(placeholder)
    })
}

impl SecurityDialog {
    fn new(
        account: AccountId,
        shell: Entity<ShellState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let [first, second, third] = {
            let env = cx.env();
            [
                env.t("security.password"),
                env.t("security.password_repeat"),
                env.t("security.password_current"),
            ]
        };
        let lock = LockModel::global(cx);
        let password = field(window, cx, first);
        let repeat = field(window, cx, second);
        let current = field(window, cx, third);
        let mut subscriptions = vec![cx.observe(&lock, |_, _, cx| cx.notify())];
        for input in [&password, &repeat, &current] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.enter(cx),
                    InputEvent::Change => {
                        this.notice = None;
                        cx.notify();
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                },
            ));
        }
        let use_biometric = lock.read(cx).biometric_kind().is_some();
        password.update(cx, |input, cx| input.focus(window, cx));
        Self {
            account,
            shell,
            lock,
            page: Page::Settings,
            password,
            repeat,
            current,
            revealed: false,
            use_biometric,
            attempted: false,
            busy: false,
            needs_clear: false,
            scroll: ScrollHandle::new(),
            notice: None,
            _subscriptions: subscriptions,
        }
    }

    fn phase(&self, cx: &App) -> Phase {
        self.lock.read(cx).phase(&self.account)
    }

    fn text(&self, input: &Entity<InputState>, cx: &App) -> Password {
        Password::new(input.read(cx).value().to_string())
    }

    fn min_length(&self, cx: &App) -> u32 {
        self.lock
            .read(cx)
            .settings(&self.account, cx)
            .min_password_length
    }

    /// The issue with the new password and its repeat, if any.
    fn issue(&self, cx: &App) -> Option<NewPasswordIssue> {
        check_new_password(
            &self.text(&self.password, cx),
            &self.text(&self.repeat, cx),
            self.min_length(cx),
        )
        .err()
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.password, &self.repeat, &self.current] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.attempted = false;
        self.notice = None;
    }

    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(window, cx);
        self.page = page;
        let first = match page {
            Page::ChangePassword => self.current.clone(),
            Page::Settings | Page::TurnOff => self.password.clone(),
        };
        first.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn toggle_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revealed = !self.revealed;
        let masked = !self.revealed;
        for input in [&self.password, &self.repeat, &self.current] {
            input.update(cx, |input, cx| input.set_masked(masked, window, cx));
        }
        cx.notify();
    }

    /// Enter in a field does what the dialog's main button does.
    fn enter(&mut self, cx: &mut Context<Self>) {
        match (self.phase(cx), self.page) {
            (Phase::Disabled, _) => self.enable(cx),
            (Phase::Unlocked, Page::ChangePassword) => self.change_password(cx),
            (Phase::Unlocked, Page::TurnOff) => self.turn_off(cx),
            _ => {}
        }
    }

    /// The callback that reports an operation's outcome back to the dialog.
    /// A success shows `success` (if any) and moves to `next`, with the
    /// fields cleared; a failure stays where it is and says what went wrong.
    fn outcome(&self, cx: &Context<Self>, success: Option<Notice>, next: Option<Page>) -> Done {
        let weak = cx.weak_entity();
        Box::new(move |result, cx| {
            weak.update(cx, |this, cx| {
                this.busy = false;
                this.notice = match result {
                    Ok(()) => {
                        if let Some(page) = next {
                            this.page = page;
                            this.needs_clear = true;
                        }
                        success
                    }
                    Err(Failure::WrongPassword) => Some(Notice::WrongPassword),
                    Err(Failure::RetryLater) => Some(Notice::RetryLater),
                    Err(Failure::BiometricUnavailable | Failure::BiometricCancelled) => {
                        Some(Notice::BiometricFailed)
                    }
                    Err(Failure::Other) => Some(Notice::Generic),
                };
                cx.notify();
            })
            .ok();
        })
    }

    fn enable(&mut self, cx: &mut Context<Self>) {
        self.attempted = true;
        if self.issue(cx).is_some() {
            cx.notify();
            return;
        }
        let password = self.text(&self.password, cx);
        let account = self.account.clone();
        let biometric = self.use_biometric && self.lock.read(cx).biometric_kind().is_some();
        let done = self.outcome(cx, None, Some(Page::Settings));
        self.lock.update(cx, |lock, cx| {
            lock.enable(account, password, biometric, done, cx);
        });
        cx.notify();
    }

    fn change_password(&mut self, cx: &mut Context<Self>) {
        self.attempted = true;
        if self.issue(cx).is_some() || self.text(&self.current, cx).is_empty() {
            cx.notify();
            return;
        }
        let (current, new) = (self.text(&self.current, cx), self.text(&self.password, cx));
        let account = self.account.clone();
        let done = self.outcome(cx, Some(Notice::PasswordChanged), Some(Page::Settings));
        self.busy = true;
        self.lock.update(cx, |lock, cx| {
            lock.change_password(account, current, new, done, cx);
        });
        cx.notify();
    }

    fn turn_off(&mut self, cx: &mut Context<Self>) {
        let password = self.text(&self.password, cx);
        if password.is_empty() {
            return;
        }
        let account = self.account.clone();
        let done = self.outcome(cx, None, Some(Page::Settings));
        self.busy = true;
        self.lock.update(cx, |lock, cx| {
            lock.disable(account, password, done, cx);
        });
        cx.notify();
    }

    fn set_biometric(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let account = self.account.clone();
        let done = self.outcome(cx, None, None);
        self.busy = true;
        self.lock.update(cx, |lock, cx| {
            lock.set_biometric(account, enabled, done, cx);
        });
        cx.notify();
    }

    fn lock_now(&mut self, cx: &mut Context<Self>) {
        let account = self.account.clone();
        self.lock.update(cx, |lock, cx| {
            lock.lock(&account, cx);
        });
    }
}

fn method_name(env: &Env, kind: Option<BiometricKind>) -> String {
    env.t(match kind {
        Some(BiometricKind::WindowsHello) => "lock.method.windows_hello",
        Some(BiometricKind::TouchId) => "lock.method.touch_id",
        Some(BiometricKind::Other) | None => "lock.method.other",
    })
}

/// The tile and title at the top of the dialog.
fn header(env: &Env, subtitle: String) -> impl IntoElement {
    let colors = env.colors();
    div()
        .flex()
        .items_center()
        .gap(metrics::SECURITY_HEADER_GAP)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(metrics::SECURITY_HEADER_ICON_SIZE)
                .rounded(metrics::SECURITY_HEADER_ICON_RADIUS)
                .bg(colors.accent_soft)
                .text_color(colors.accent_text)
                .child(
                    Icon::new(IconName::ShieldCheck)
                        .size(metrics::ICON_SIZE_SECURITY_HEADER)
                        .stroke(metrics::ICON_STROKE),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(metrics::FONT_SIZE_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(env.t("security.title")),
                )
                .child(
                    div()
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text2)
                        .child(subtitle),
                ),
        )
}

fn surface() -> Menu {
    Menu::new()
        .w(metrics::SECURITY_WIDTH)
        .p(metrics::DIALOG_PADDING)
        .gap(metrics::SECURITY_SECTION_GAP)
        .rounded(metrics::RADIUS_PANEL)
}

/// A line of small secondary text.
fn note(text: impl Into<SharedString>, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .text_size(metrics::FONT_SIZE_SMALL)
        .text_color(color)
        .child(text.into())
}

/// A bordered group whose rows are separated by hairlines.
fn group(colors: &Colors, rows: Vec<AnyElement>) -> impl IntoElement {
    let last = rows.len().saturating_sub(1);
    div()
        .flex()
        .flex_col()
        // Keeps its full height so the page scrolls; clipping its own rows to
        // fit would hide the last settings.
        .flex_none()
        .border_1()
        .border_color(colors.border)
        .rounded(metrics::RADIUS_CONTROL)
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .px(metrics::SECURITY_GROUP_PADDING)
                .py(metrics::SECURITY_ROW_PADDING_Y)
                .when(index < last, |row| {
                    row.border_b_1().border_color(colors.border)
                })
                .child(row)
        }))
}

/// One setting: a title with a line of explanation, and its control.
fn row(
    colors: &Colors,
    title: String,
    text: Option<String>,
    control: impl IntoElement,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(metrics::SECURITY_ROW_GAP)
        .min_h(metrics::SECURITY_ROW_MIN_HEIGHT)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(text.map(|text| {
                    div()
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text2)
                        .child(text)
                })),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A setting whose control is too wide to sit beside its text: the control
/// goes below it.
fn stacked_row(
    colors: &Colors,
    title: String,
    text: Option<String>,
    control: impl IntoElement,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(metrics::SECURITY_FIELDS_GAP)
        .child(
            div()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(text.map(|text| {
                    div()
                        .text_size(metrics::FONT_SIZE_SMALL)
                        .text_color(colors.text2)
                        .child(text)
                })),
        )
        .child(control)
        .into_any_element()
}

/// Four segments and a word for how strong a new password looks.
fn strength_meter(password: &str, env: &Env) -> impl IntoElement {
    let colors = env.colors();
    let strength = strength(password);
    let tone = match strength {
        Strength::Weak => colors.danger,
        Strength::Fair => colors.text3,
        Strength::Good => colors.accent,
        Strength::Strong => colors.success,
    };
    let shown = !password.is_empty();
    div()
        .flex()
        .items_center()
        .gap(metrics::STRENGTH_ROW_GAP)
        .child(
            div()
                .flex()
                .flex_1()
                .gap(metrics::STRENGTH_SEGMENT_GAP)
                .children((0..Strength::LEVELS).map(|index| {
                    div()
                        .flex_1()
                        .h(metrics::STRENGTH_SEGMENT_HEIGHT)
                        .rounded(metrics::RADIUS_FULL)
                        .bg(if shown && index < strength.level() {
                            tone
                        } else {
                            colors.muted
                        })
                })),
        )
        .child(
            div()
                .flex_none()
                .min_w(relative(0.3))
                .text_size(metrics::FONT_SIZE_SMALL)
                .text_color(if shown { tone } else { colors.text3 })
                .child(if shown {
                    env.t_with(
                        "lock.strength.label",
                        &[("level", &env.t(strength.label_key()))],
                    )
                } else {
                    String::new()
                }),
        )
}

impl SecurityDialog {
    fn reveal_button(&self, cx: &Context<Self>) -> impl IntoElement {
        crate::ui::components::IconButton::new(
            "security-reveal",
            if self.revealed {
                IconName::EyeOff
            } else {
                IconName::Eye
            },
        )
        .side(metrics::REVEAL_BUTTON_SIZE)
        .icon_size(metrics::ICON_SIZE_REVEAL)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_reveal(window, cx)))
    }

    fn notice_text(&self, env: &Env, cx: &App) -> Option<(String, bool)> {
        let kind = self.lock.read(cx).biometric_kind();
        Some(match self.notice? {
            Notice::WrongPassword => (env.t("security.error.wrong_password"), true),
            Notice::RetryLater => (env.t("security.error.wait"), true),
            Notice::Generic => (env.t("security.error.generic"), true),
            Notice::BiometricFailed => (
                env.t_with(
                    "security.biometric.failed",
                    &[("method", &method_name(env, kind))],
                ),
                true,
            ),
            Notice::PasswordChanged => (env.t("security.changed"), false),
        })
    }

    /// What is wrong with the new password, as text and whether to show it
    /// in red.
    fn issue_text(&self, env: &Env, cx: &App) -> (String, bool) {
        let minimum = self.min_length(cx);
        let hint = env.t_with("security.min_length", &[("count", &minimum.to_string())]);
        match self.issue(cx) {
            Some(NewPasswordIssue::TooShort { .. }) => (hint, self.attempted),
            Some(NewPasswordIssue::Mismatch) => (
                env.t("security.error.mismatch"),
                self.attempted || !self.repeat.read(cx).value().is_empty(),
            ),
            None => (hint, false),
        }
    }

    /// The two fields of a new password, its meter and what is wrong with it.
    fn new_password_fields(&self, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let typed = self.password.read(cx).value().to_string();
        let (text, red) = self.issue_text(env, cx);
        div()
            .flex()
            .flex_col()
            .gap(metrics::SECURITY_FIELDS_GAP)
            .child(TextField::new(&self.password).trailing(self.reveal_button(cx)))
            .child(TextField::new(&self.repeat))
            .child(strength_meter(&typed, env))
            .child(note(text, if red { colors.danger } else { colors.text2 }))
            .into_any_element()
    }

    fn notice_line(&self, env: &Env, cx: &App) -> Option<AnyElement> {
        let colors = env.colors();
        let (text, bad) = self.notice_text(env, cx)?;
        Some(note(text, if bad { colors.danger } else { colors.success }).into_any_element())
    }

    /// The form that turns App Lock on.
    fn enable_form(&self, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let kind = self.lock.read(cx).biometric_kind();
        let ready = self.issue(cx).is_none();
        let biometric = kind.map(|kind| {
            let method = method_name(env, Some(kind));
            let on = self.use_biometric;
            row(
                colors,
                env.t_with("security.biometric.title", &[("method", &method)]),
                Some(env.t("security.biometric.text")),
                Switch::new("security-biometric", on).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.use_biometric = !on;
                        cx.notify();
                    },
                )),
            )
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(metrics::SECURITY_SECTION_GAP)
            .child(note(env.t("security.intro"), colors.text2))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::SECURITY_FIELDS_GAP)
                    .child(caption(env.t("security.password"), cx))
                    .child(self.new_password_fields(cx)),
            )
            .children(biometric.map(|biometric| group(colors, vec![biometric])))
            .child(note(env.t("security.no_recovery"), colors.text2))
            .children(self.notice_line(env, cx));
        surface()
            .child(header(env, env.t("security.status_off")))
            .child(body)
            .child(actions([
                Button::outline("security-close", env.t("common.close"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                Button::primary("security-enable", env.t("security.enable"))
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, _, cx| this.enable(cx))),
            ]))
            .into_any_element()
    }

    /// The settings of an account that has App Lock on.
    fn settings(&self, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let (settings, kind, biometric_on) = {
            let lock = self.lock.read(cx);
            (
                lock.settings(&self.account, cx),
                lock.biometric_kind(),
                lock.entry(&self.account)
                    .is_some_and(|entry| entry.biometric_enabled),
            )
        };
        let account = self.account.clone();

        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(kind) = kind {
            let method = method_name(env, Some(kind));
            rows.push(row(
                colors,
                env.t_with("security.biometric.title", &[("method", &method)]),
                Some(env.t("security.biometric.text")),
                Switch::new("security-biometric", biometric_on)
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_biometric(!biometric_on, cx);
                    })),
            ));
        }

        let idle = {
            let mut segmented = Segmented::new("security-idle");
            for minutes in choices_with(settings.idle_minutes, &metrics::IDLE_MINUTES_CHOICES) {
                let account = account.clone();
                segmented = segmented.segment(
                    env.t_with("security.idle.minutes", &[("count", &minutes.to_string())]),
                    minutes == settings.idle_minutes,
                    cx.listener(move |this, _, _, cx| {
                        let account = account.clone();
                        this.lock.update(cx, |lock, cx| {
                            lock.update_prefs(
                                &account,
                                |prefs| prefs.idle_minutes = Some(minutes),
                                cx,
                            );
                        });
                    }),
                );
            }
            segmented
        };
        rows.push(stacked_row(
            colors,
            env.t("security.idle.title"),
            Some(env.t("security.idle.text")),
            idle,
        ));

        let toggle = |id: &'static str,
                      title: &str,
                      text: &str,
                      on: bool,
                      change: fn(&mut nimbo_config::LockPrefs, bool),
                      cx: &Context<Self>| {
            let account = account.clone();
            row(
                colors,
                env.t(title),
                Some(env.t(text)),
                Switch::new(id, on).on_click(cx.listener(move |this, _, _, cx| {
                    let account = account.clone();
                    this.lock.update(cx, |lock, cx| {
                        lock.update_prefs(&account, |prefs| change(prefs, !on), cx);
                    });
                })),
            )
        };
        rows.push(toggle(
            "security-os-lock",
            "security.options.os_lock",
            "security.options.os_lock_text",
            settings.lock_on_os_lock,
            |prefs, value| prefs.lock_on_os_lock = Some(value),
            cx,
        ));
        rows.push(toggle(
            "security-minimize",
            "security.options.minimize",
            "security.options.minimize_text",
            settings.lock_on_minimize,
            |prefs, value| prefs.lock_on_minimize = Some(value),
            cx,
        ));
        rows.push(toggle(
            "security-strict",
            "security.options.strict",
            "security.options.strict_text",
            settings.strict,
            |prefs, value| prefs.strict = Some(value),
            cx,
        ));
        rows.push(toggle(
            "security-hide-email",
            "security.options.hide_email",
            "security.options.hide_email_text",
            settings.hide_email,
            |prefs, value| prefs.hide_email = Some(value),
            cx,
        ));

        let wipe_on = settings.wipe_after_failures > 0;
        rows.push({
            let account = account.clone();
            row(
                colors,
                env.t("security.options.wipe"),
                Some(env.t("security.options.wipe_text")),
                Switch::new("security-wipe", wipe_on).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let account = account.clone();
                        let value = if wipe_on {
                            0
                        } else {
                            metrics::WIPE_FAILURES_CHOICES[1]
                        };
                        this.lock.update(cx, |lock, cx| {
                            lock.update_prefs(
                                &account,
                                |prefs| prefs.wipe_after_failures = Some(value),
                                cx,
                            );
                        });
                    },
                )),
            )
        });
        if wipe_on {
            let mut segmented = Segmented::new("security-wipe-count");
            for count in choices_with(
                settings.wipe_after_failures,
                &metrics::WIPE_FAILURES_CHOICES,
            ) {
                let account = account.clone();
                segmented = segmented.segment(
                    env.t_with(
                        "security.options.wipe_count",
                        &[("count", &count.to_string())],
                    ),
                    count == settings.wipe_after_failures,
                    cx.listener(move |this, _, _, cx| {
                        let account = account.clone();
                        this.lock.update(cx, |lock, cx| {
                            lock.update_prefs(
                                &account,
                                |prefs| prefs.wipe_after_failures = Some(count),
                                cx,
                            );
                        });
                    }),
                );
            }
            rows.push(
                div()
                    .flex()
                    .justify_end()
                    .py(metrics::SECURITY_ROW_PADDING_Y)
                    .child(segmented)
                    .into_any_element(),
            );
        }

        let account_actions = div()
            .flex()
            .gap(metrics::DIALOG_ACTIONS_GAP)
            .child(
                Button::outline("security-change", env.t("security.change_password")).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.go(Page::ChangePassword, window, cx);
                    }),
                ),
            )
            .child(
                Button::outline("security-off", env.t("security.disable")).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.go(Page::TurnOff, window, cx);
                    },
                )),
            );
        let content = div()
            .id("security-body")
            .flex()
            .flex_col()
            .gap(metrics::SECURITY_SECTION_GAP)
            .max_h(metrics::SECURITY_BODY_MAX_HEIGHT)
            .pr(metrics::SCROLLBAR_GUTTER)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(group(colors, rows))
            .child(account_actions)
            .child(note(env.t("security.no_recovery"), colors.text2))
            .children(self.notice_line(env, cx));
        // The scrollbar shows that more settings follow when the window is
        // too short for all of them.
        let body = div()
            .relative()
            .child(content)
            .child(Scrollbar::vertical(&self.scroll));
        surface()
            .child(header(env, env.t("security.status_on")))
            .child(body)
            .child(actions([
                Button::outline("security-lock-now", env.t("security.lock_now"))
                    .on_click(cx.listener(|this, _, _, cx| this.lock_now(cx))),
                Button::primary("security-done", env.t("common.close"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            ]))
            .into_any_element()
    }

    fn change_form(&self, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let ready = self.issue(cx).is_none() && !self.text(&self.current, cx).is_empty();
        let body = div()
            .flex()
            .flex_col()
            .gap(metrics::SECURITY_FIELDS_GAP)
            .child(TextField::new(&self.current))
            .child(caption(env.t("security.password_new"), cx))
            .child(self.new_password_fields(cx))
            .children(self.notice_line(env, cx));
        let _ = colors;
        surface()
            .child(header(env, env.t("security.change_title")))
            .child(body)
            .child(actions([
                Button::outline("security-back", env.t("security.back")).on_click(
                    cx.listener(|this, _, window, cx| this.go(Page::Settings, window, cx)),
                ),
                Button::primary("security-save", env.t("security.change_confirm"))
                    .disabled(!ready || self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.change_password(cx))),
            ]))
            .into_any_element()
    }

    fn turn_off_form(&self, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let ready = !self.text(&self.password, cx).is_empty() && !self.busy;
        surface()
            .child(header(env, env.t("security.disable_title")))
            .child(note(env.t("security.disable_text"), colors.text2))
            .child(TextField::new(&self.password).trailing(self.reveal_button(cx)))
            .children(self.notice_line(env, cx))
            .child(actions([
                Button::outline("security-back", env.t("common.cancel")).on_click(
                    cx.listener(|this, _, window, cx| this.go(Page::Settings, window, cx)),
                ),
                Button::danger("security-turn-off", env.t("security.disable_confirm"))
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, _, cx| this.turn_off(cx))),
            ]))
            .into_any_element()
    }

    /// The calm explanation and bar shown while the cache is rewritten.
    fn progress(&self, work: Work, cx: &Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let fraction = self.lock.read(cx).progress_fraction(&self.account);
        let (title, text) = match work {
            Work::Disabling => (
                "security.progress.disabling_title",
                "security.progress.disabling_text",
            ),
            Work::Enabling | Work::Resetting => (
                "security.progress.enabling_title",
                "security.progress.enabling_text",
            ),
        };
        let percent = (fraction * 100.0).round() as u32;
        surface()
            .child(header(env, env.t(title)))
            .child(note(env.t(text), colors.text2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics::LOCK_PROGRESS_GAP)
                    .child(
                        div()
                            .flex_1()
                            .h(metrics::LOCK_PROGRESS_HEIGHT)
                            .rounded(metrics::RADIUS_FULL)
                            .bg(colors.hover)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded(metrics::RADIUS_FULL)
                                    .bg(colors.accent),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(metrics::FONT_MONO)
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .text_color(colors.text2)
                            .child(env.t_with(
                                "security.progress.percent",
                                &[("percent", &percent.to_string())],
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SecurityDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.needs_clear) {
            for input in [&self.password, &self.repeat, &self.current] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.attempted = false;
            let first = self.password.clone();
            first.update(cx, |input, cx| input.focus(window, cx));
        }
        let entry = self.lock.read(cx).entry(&self.account).cloned();
        let element = match entry {
            Some(entry) if entry.work.is_some() => {
                let work = entry.work.unwrap_or(Work::Enabling);
                self.progress(work, cx)
            }
            Some(entry) if entry.phase == Phase::Unlocked => match self.page {
                Page::Settings => self.settings(cx),
                Page::ChangePassword => self.change_form(cx),
                Page::TurnOff => self.turn_off_form(cx),
            },
            Some(entry) if entry.phase == Phase::Disabled => {
                // A turned-off lock starts over at the first page.
                self.page = Page::Settings;
                self.enable_form(cx)
            }
            // Locked or still loading: nothing to configure.
            _ => div().into_any_element(),
        };
        div().id("security-dialog").child(element)
    }
}
