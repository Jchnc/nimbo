//! The lock screen: what the window shows in place of the whole file manager
//! while the active account is locked. It reveals nothing of the account but
//! who it belongs to, and the email only when the account's settings allow it.

use std::time::Instant;

use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, ElementId, Entity, FontWeight,
    MouseButton, Subscription, Task, Window, div, px,
};
use nimbo_core::AccountId;

use super::window_controls::{WindowControls, drag_region};
use crate::accounts::{Account, AccountsModel};
use crate::assets::IconName;
use crate::lock::policy::{attempts_before_wipe, format_wait, shake_offset};
use crate::lock::{Attempt, BiometricKind, Entry, Failure, LockModel, Password, Phase, Work};
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Avatar, Button, Icon, IconButton, Menu, TextField};
use crate::ui::metrics;

pub struct LockScreen {
    lock: Entity<LockModel>,
    accounts: Entity<AccountsModel>,
    input: Entity<InputState>,
    /// The typed password is shown instead of dots.
    revealed: bool,
    /// The "forgot your password" confirmation replaces the form.
    forgot: bool,
    /// The list of other accounts is open under the card.
    switcher_open: bool,
    /// The account and lock the field and the biometric prompt were last set
    /// up for; a different one starts the screen over.
    session: Option<(AccountId, u64)>,
    /// Wrong passwords already shaken for, so a new lock does not replay them.
    shaken: u64,
    /// The system asks for less motion.
    reduced_motion: bool,
    /// Redraws once a second while the wait before the next try counts down.
    countdown: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl LockScreen {
    pub fn new(
        lock: Entity<LockModel>,
        accounts: Entity<AccountsModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.env().t("lock.password_placeholder");
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(placeholder)
        });
        let subscriptions =
            vec![
                cx.observe(&lock, |_, _, cx| cx.notify()),
                cx.observe(&accounts, |_, _, cx| cx.notify()),
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => this.submit(window, cx),
                        InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    }
                }),
            ];
        Self {
            lock,
            accounts,
            input,
            revealed: false,
            forgot: false,
            switcher_open: false,
            session: None,
            shaken: 0,
            reduced_motion: false,
            countdown: None,
            _subscriptions: subscriptions,
        }
    }

    /// The account on screen, when it is locked.
    fn locked_account(&self, cx: &App) -> Option<Account> {
        let account = self.accounts.read(cx).active()?.clone();
        (self.lock.read(cx).phase(&account.id) == Phase::Locked).then_some(account)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.locked_account(cx) else {
            return;
        };
        let text = self.input.read(cx).value();
        if text.is_empty() {
            return;
        }
        let password = Password::new(text.to_string());
        self.lock.update(cx, |lock, cx| {
            lock.unlock_with_password(account.id, password, cx);
        });
        // The text now lives with the backend; the field starts over.
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn unlock_with_biometric(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.locked_account(cx) else {
            return;
        };
        self.lock
            .update(cx, |lock, cx| lock.unlock_with_biometric(account.id, cx));
    }

    fn toggle_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revealed = !self.revealed;
        let masked = !self.revealed;
        self.input
            .update(cx, |input, cx| input.set_masked(masked, window, cx));
        cx.notify();
    }

    fn set_forgot(&mut self, forgot: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.forgot = forgot;
        self.switcher_open = false;
        if !forgot {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn wipe(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.locked_account(cx) else {
            return;
        };
        self.lock.update(cx, |lock, cx| lock.reset(account.id, cx));
    }

    /// Starts the screen over when the account or the lock changed: an empty
    /// field with the keyboard in it, and the biometric prompt where the
    /// account has one.
    fn begin_session(
        &mut self,
        account: &AccountId,
        entry: &Entry,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let key = (account.clone(), entry.serial);
        if self.session.as_ref() == Some(&key) {
            return;
        }
        self.session = Some(key);
        self.revealed = false;
        self.forgot = false;
        self.switcher_open = false;
        self.shaken = entry.shakes;
        self.reduced_motion = nimbo_platform::prefers_reduced_motion();
        let prompt = entry.biometric_available && !entry.attempt.is_busy();
        let account = account.clone();
        cx.defer_in(window, move |this, window, cx| {
            this.input.update(cx, |input, cx| {
                input.set_masked(true, window, cx);
                input.set_value("", window, cx);
                input.focus(window, cx);
            });
            if prompt {
                this.lock
                    .update(cx, |lock, cx| lock.unlock_with_biometric(account, cx));
            }
        });
    }

    /// Keeps the screen redrawing once a second while a wait is running.
    fn keep_counting(&mut self, cx: &mut Context<Self>) {
        if self.countdown.is_some() {
            return;
        }
        self.countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(metrics::LOCK_COUNTDOWN_TICK)
                    .await;
                let waiting = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.is_waiting(cx)
                    })
                    .unwrap_or(false);
                if !waiting {
                    this.update(cx, |this, _| this.countdown = None).ok();
                    break;
                }
            }
        }));
    }

    fn is_waiting(&self, cx: &App) -> bool {
        self.locked_account(cx).is_some_and(|account| {
            self.lock
                .read(cx)
                .entry(&account.id)
                .is_some_and(|entry| entry.wait_left(Instant::now()).is_some())
        })
    }
}

/// The wording of the biometric button and messages for this machine.
fn method_name(env: &Env, kind: Option<BiometricKind>) -> String {
    env.t(match kind {
        Some(BiometricKind::WindowsHello) => "lock.method.windows_hello",
        Some(BiometricKind::TouchId) => "lock.method.touch_id",
        Some(BiometricKind::Other) | None => "lock.method.other",
    })
}

/// What went wrong with the last try, as one or two lines for the card.
struct Problem {
    message: String,
    /// A second, quieter line, such as how many tries are left.
    hint: Option<String>,
}

fn problem(
    env: &Env,
    entry: &Entry,
    kind: Option<BiometricKind>,
    wipe_after: u32,
    now: Instant,
) -> Option<Problem> {
    let wait = entry
        .wait_left(now)
        .map(|left| env.t_with("lock.error.wait", &[("time", &format_wait(left))]));
    let (message, hint) = match entry.attempt {
        Attempt::Failed(Failure::WrongPassword) => {
            let remaining = attempts_before_wipe(entry.failed_attempts, wipe_after).map(|left| {
                env.i18n
                    .plural_with("lock.error.attempts_left", u64::from(left), &[])
            });
            match wait {
                Some(wait) => (wait, remaining),
                None => (env.t("lock.error.wrong_password"), remaining),
            }
        }
        Attempt::Failed(Failure::RetryLater) => (wait?, None),
        Attempt::Failed(Failure::BiometricCancelled) => {
            (env.t("lock.error.biometric_cancelled"), None)
        }
        Attempt::Failed(Failure::BiometricUnavailable) => (
            env.t_with(
                "lock.error.biometric_unavailable",
                &[("method", &method_name(env, kind))],
            ),
            None,
        ),
        Attempt::Failed(Failure::Other) => (env.t("lock.error.generic"), None),
        Attempt::Idle | Attempt::Checking | Attempt::Prompting => (wait?, None),
    };
    Some(Problem { message, hint })
}

impl Render for LockScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.env().colors().clone();
        let account = self.accounts.read(cx).active().cloned();
        let entry = account
            .as_ref()
            .and_then(|account| self.lock.read(cx).entry(&account.id).cloned());
        let body = match (account, entry) {
            (Some(account), Some(entry)) if entry.phase == Phase::Locked => {
                self.begin_session(&account.id, &entry, window, cx);
                if self.is_waiting(cx) {
                    self.keep_counting(cx);
                }
                self.card(&account, &entry, cx)
            }
            // The state is not known yet: nothing but the mark.
            _ => Menu::new()
                .items_center()
                .p(metrics::LOCK_CARD_PADDING)
                .w(metrics::LOCK_CARD_WIDTH)
                .rounded(metrics::RADIUS_PANEL)
                .child(mark(cx))
                .into_any_element(),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.bg)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    // A click anywhere puts the keyboard back in the field.
                    if !window.default_prevented() && !this.forgot {
                        this.input.update(cx, |input, cx| input.focus(window, cx));
                    }
                }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .h(metrics::HEADER_HEIGHT)
                    .child(
                        drag_region()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .right_0(),
                    )
                    .child(WindowControls),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .pb(metrics::HEADER_HEIGHT)
                    .child(body),
            )
    }
}

/// The Nimbo mark as the welcome screen draws it, in the accent color.
fn mark(cx: &App) -> impl IntoElement + use<> {
    let colors = cx.env().colors();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(metrics::WELCOME_LOGO_SIZE)
        .rounded(metrics::WELCOME_LOGO_RADIUS)
        .bg(colors.accent)
        .text_color(colors.on_accent)
        .child(
            Icon::new(IconName::Cloud)
                .size(metrics::WELCOME_LOGO_ICON_SIZE)
                .stroke(metrics::ICON_STROKE_LOGO),
        )
}

impl LockScreen {
    /// The card in its current state: the form, the wipe confirmation or the
    /// wipe in progress.
    fn card(&mut self, account: &Account, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let content = match entry.work {
            Some(Work::Resetting) => self.wiping(cx),
            _ if self.forgot => self.forgot_card(entry, cx),
            _ => self.form(account, entry, cx),
        };
        let shake = !self.reduced_motion && entry.shakes > self.shaken;
        let id = ElementId::from(("lock-card", entry.shakes as usize));
        let card = div().relative().child(content);
        let card = if shake {
            card.with_animation(
                id,
                Animation::new(metrics::LOCK_SHAKE_DURATION),
                |card, progress| {
                    card.left(px(shake_offset(
                        progress,
                        metrics::LOCK_SHAKE_AMPLITUDE,
                        metrics::LOCK_SHAKE_SWINGS,
                    )))
                },
            )
            .into_any_element()
        } else {
            card.into_any_element()
        };
        let switcher = (!self.forgot && entry.work.is_none())
            .then(|| self.switcher(&account.id, cx))
            .flatten();
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(card)
            .children(switcher)
            .into_any_element()
    }

    fn surface() -> Menu {
        Menu::new()
            .items_center()
            .gap(metrics::LOCK_CARD_GAP)
            .w(metrics::LOCK_CARD_WIDTH)
            .p(metrics::LOCK_CARD_PADDING)
            .rounded(metrics::RADIUS_PANEL)
            .text_center()
    }

    /// The identity block, the unlock controls and the links.
    fn form(&mut self, account: &Account, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let (kind, settings) = {
            let lock = self.lock.read(cx);
            (lock.biometric_kind(), lock.settings(&account.id, cx))
        };
        let now = Instant::now();
        let waiting = entry.wait_left(now).is_some();
        let busy = entry.attempt.is_busy();
        let method = method_name(env, kind);
        let has_text = !self.input.read(cx).value().is_empty();
        let problem = problem(env, entry, kind, settings.wipe_after_failures, now);

        let identity = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(metrics::LOCK_IDENTITY_GAP)
            .child(
                Avatar::new(account.name.clone())
                    .photo(account.avatar_url.as_deref())
                    .lock(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .text_size(metrics::FONT_SIZE_HERO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(account.name.clone()),
                    )
                    .when(!settings.hide_email, |block| {
                        block.child(
                            div()
                                .text_size(metrics::FONT_SIZE_SMALL)
                                .text_color(colors.text2)
                                .child(account.email.clone()),
                        )
                    }),
            );

        let biometric = entry.biometric_available.then(|| {
            let label = if entry.attempt == Attempt::Prompting {
                env.t_with("lock.biometric_waiting", &[("method", &method)])
            } else {
                env.t_with("lock.unlock_with", &[("method", &method)])
            };
            full_width(
                Button::primary("lock-biometric", label)
                    .icon(IconName::Fingerprint, metrics::ICON_STROKE)
                    .disabled(busy)
                    .grow()
                    .on_click(cx.listener(|this, _, _, cx| this.unlock_with_biometric(cx))),
            )
        });

        let reveal = IconButton::new(
            "lock-reveal",
            if self.revealed {
                IconName::EyeOff
            } else {
                IconName::Eye
            },
        )
        .side(metrics::REVEAL_BUTTON_SIZE)
        .icon_size(metrics::ICON_SIZE_REVEAL)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_reveal(window, cx)));

        let unlock_label = if entry.attempt == Attempt::Checking {
            env.t("lock.checking")
        } else {
            env.t("lock.unlock")
        };
        let unlock = {
            let button = if biometric.is_some() {
                Button::outline("lock-unlock", unlock_label)
            } else {
                Button::primary("lock-unlock", unlock_label)
            };
            full_width(
                button
                    .disabled(busy || waiting || !has_text)
                    .grow()
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            )
        };

        let links = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(metrics::LOCK_LINKS_GAP)
            .child(link(
                "lock-forgot",
                env.t("lock.forgot"),
                colors,
                cx.listener(|this, _, window, cx| this.set_forgot(true, window, cx)),
            ))
            .when(self.other_accounts(cx) > 0, |links| {
                links.child(link(
                    "lock-switch",
                    env.t("lock.switch_account"),
                    colors,
                    cx.listener(|this, _, _, cx| {
                        this.switcher_open = !this.switcher_open;
                        cx.notify();
                    }),
                ))
            });

        Self::surface()
            .child(mark(cx))
            .child(identity)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .gap(metrics::LOCK_FORM_GAP)
                    .children(biometric)
                    .child(TextField::new(&self.input).trailing(reveal))
                    .children(problem.map(|problem| problem_line(problem, colors)))
                    .child(unlock),
            )
            .child(links)
            .into_any_element()
    }

    fn other_accounts(&self, cx: &App) -> usize {
        let accounts = self.accounts.read(cx);
        accounts
            .accounts()
            .iter()
            .filter(|account| Some(&account.id) != accounts.active_id())
            .count()
    }

    /// The other signed-in accounts, under the card.
    fn switcher(&mut self, active: &AccountId, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.switcher_open {
            return None;
        }
        let env = cx.env();
        let colors = env.colors();
        let lock = self.lock.read(cx);
        let rows: Vec<AnyElement> = self
            .accounts
            .read(cx)
            .accounts()
            .iter()
            .filter(|account| &account.id != active)
            .map(|account| {
                let id = account.id.clone();
                let locked = lock.is_locked(&account.id);
                let accounts = self.accounts.clone();
                div()
                    .id(ElementId::from(format!("lock-account-{}", account.id)))
                    .flex()
                    .items_center()
                    .gap(metrics::LOCK_SWITCHER_GAP)
                    .h(metrics::LOCK_SWITCHER_ROW_HEIGHT)
                    .px(metrics::LOCK_SWITCHER_GAP)
                    .rounded(metrics::RADIUS_CONTROL)
                    .cursor_pointer()
                    .hover(move |style| style.bg(colors.hover))
                    .on_click(move |_, _, cx| {
                        accounts.update(cx, |accounts, cx| accounts.request_switch(id.clone(), cx));
                    })
                    .child(
                        Avatar::new(account.name.clone())
                            .photo(account.avatar_url.as_deref())
                            .switcher(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(account.name.clone()),
                    )
                    .when(locked, |row| {
                        row.child(
                            Icon::new(IconName::Lock)
                                .size(metrics::ICON_SIZE_CHECK)
                                .color(colors.text2),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        Some(
            Menu::new()
                .w(metrics::LOCK_SWITCHER_WIDTH)
                .mt(metrics::LOCK_SWITCHER_MARGIN_TOP)
                .rounded(metrics::RADIUS_PANEL)
                .children(rows)
                .into_any_element(),
        )
    }

    /// Explains what forgetting the password costs and asks to go on.
    fn forgot_card(&mut self, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let failed = matches!(entry.attempt, Attempt::Failed(Failure::Other));
        Self::surface()
            .text_left()
            .items_start()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics::LOCK_FORM_GAP)
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .size(metrics::ICON_SIZE)
                            .color(colors.danger),
                    )
                    .child(
                        div()
                            .text_size(metrics::FONT_SIZE_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(env.t("lock.forgot_title")),
                    ),
            )
            .child(
                div()
                    .text_color(colors.text2)
                    .child(env.t("lock.forgot_text")),
            )
            .child(
                div()
                    .text_color(colors.text2)
                    .child(env.t("lock.forgot_reassure")),
            )
            .when(failed, |card| {
                card.child(
                    div()
                        .text_color(colors.danger)
                        .child(env.t("lock.error.wipe_failed")),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::LOCK_LINKS_GAP)
                    .w_full()
                    .child(full_width(
                        Button::danger("lock-forgot-confirm", env.t("lock.forgot_confirm"))
                            .grow()
                            .on_click(cx.listener(|this, _, _, cx| this.wipe(cx))),
                    ))
                    .child(full_width(
                        Button::outline("lock-forgot-cancel", env.t("common.cancel"))
                            .grow()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_forgot(false, window, cx)
                            })),
                    )),
            )
            .into_any_element()
    }

    fn wiping(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let env = cx.env();
        Self::surface()
            .child(mark(cx))
            .child(
                div()
                    .text_color(env.colors().text2)
                    .child(env.t("lock.wiping")),
            )
            .into_any_element()
    }
}

/// A button that spans the card.
fn full_width(button: Button) -> AnyElement {
    div().flex().w_full().child(button).into_any_element()
}

/// A text link in the accent color.
fn link(
    id: &'static str,
    label: String,
    colors: &crate::theme::Colors,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (color, hover) = (colors.accent_text, colors.text);
    div()
        .id(id)
        .cursor_pointer()
        .text_size(metrics::FONT_SIZE_SMALL)
        .text_color(color)
        .hover(move |style| style.text_color(hover))
        .on_click(on_click)
        .child(label)
}

/// The inline error under the field.
fn problem_line(problem: Problem, colors: &crate::theme::Colors) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(metrics::LOCK_ERROR_GAP)
        .text_size(metrics::FONT_SIZE_SMALL)
        .text_left()
        .child(
            div()
                .flex()
                .items_start()
                .gap(metrics::LOCK_ERROR_ICON_GAP)
                .text_color(colors.danger)
                .child(
                    div().flex_none().mt(metrics::LOCK_ERROR_ICON_NUDGE).child(
                        Icon::new(IconName::CircleAlert)
                            .size(metrics::ICON_SIZE_LOCK_ERROR)
                            .color(colors.danger),
                    ),
                )
                .child(div().flex_1().min_w_0().child(problem.message)),
        )
        .children(problem.hint.map(|hint| {
            div()
                .pl(metrics::ICON_SIZE_LOCK_ERROR + metrics::LOCK_ERROR_ICON_GAP)
                .text_color(colors.text2)
                .child(hint)
        }))
}
