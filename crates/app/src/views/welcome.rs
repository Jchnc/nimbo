use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, FontWeight, Window, div};

use super::window_controls::{WindowControls, drag_region};
use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::state::{Screen, ShellState};
use crate::theme::{Env, EnvExt};
use crate::ui::components::{Button, Icon, Menu};
use crate::ui::metrics;

/// The screen shown while no account is active: sign in, wait for the
/// browser, or explain that OAuth credentials are missing.
pub struct Welcome {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
}

impl Welcome {
    pub fn new(
        shell: Entity<ShellState>,
        accounts: Entity<AccountsModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        Self { shell, accounts }
    }

    fn brand(env: &Env) -> impl IntoElement {
        let colors = env.colors();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(metrics::WELCOME_BRAND_GAP)
            .child(
                div()
                    .flex()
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
                    ),
            )
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(env.meta.name.clone()),
            )
    }

    fn heading(env: &Env, title: String, text: String) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(metrics::WELCOME_TEXT_GAP)
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_HERO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_color(env.colors().text2).child(text))
    }

    fn body(&self, screen: Screen, cx: &mut Context<Self>) -> AnyElement {
        let env = cx.env();
        match screen {
            Screen::WaitingForBrowser => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(metrics::WELCOME_GAP)
                .child(
                    div()
                        .text_color(env.colors().text2)
                        .child(env.t("welcome.waiting")),
                )
                .child(
                    Button::outline("cancel-sign-in", env.t("welcome.cancel")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.accounts
                                .update(cx, |accounts, cx| accounts.request_cancel(cx));
                        }),
                    ),
                )
                .into_any_element(),
            Screen::MissingCredentials => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(metrics::WELCOME_GAP)
                .child(env.t("dialog.credentials_missing.text"))
                .child(
                    Button::outline(
                        "open-readme",
                        env.t("dialog.credentials_missing.open_readme"),
                    )
                    .on_click(|_, _, cx| open_setup_guide(cx)),
                )
                .into_any_element(),
            Screen::Welcome | Screen::Ready => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(metrics::WELCOME_GAP)
                .child(Self::heading(
                    env,
                    env.t("welcome.title"),
                    env.t("welcome.text"),
                ))
                .child(div().mt(metrics::WELCOME_BUTTON_MARGIN_TOP).child(
                    Button::primary("sign-in", env.t("welcome.sign_in")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.accounts
                                .update(cx, |accounts, cx| accounts.request_add(cx));
                        },
                    )),
                ))
                .into_any_element(),
        }
    }
}

fn open_setup_guide(cx: &mut gpui_kit::App) {
    let url = cx.env().meta.readme_setup_url.clone();
    cx.background_spawn(async move {
        if let Err(error) = nimbo_platform::open_url(&url) {
            tracing::warn!(%error, "could not open the setup guide");
        }
    })
    .detach();
}

impl Render for Welcome {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.shell.read(cx).screen();
        let body = self.body(screen, cx);
        let env = cx.env();
        let colors = env.colors();
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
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
                    .items_center()
                    .justify_center()
                    .pb(metrics::HEADER_HEIGHT)
                    .child(
                        Menu::new()
                            .items_center()
                            .gap(metrics::WELCOME_GAP)
                            .w(metrics::WELCOME_WIDTH)
                            .p(metrics::WELCOME_PADDING)
                            .rounded(metrics::RADIUS_PANEL)
                            .text_center()
                            .text_size(metrics::FONT_SIZE_BASE)
                            .text_color(colors.text)
                            .child(Self::brand(env))
                            .child(body),
                    ),
            )
    }
}
